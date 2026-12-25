import { toLlvmType, type Diagnostic, type Expr, type IType, type Program, type Stmt, type SymbolEntry } from './types';

interface FnSig {
  name: string;
  params: IType[];
  returnType: IType;
  line: number;
}

interface VarInfo {
  type: IType;
  origin: 'inferred' | 'explicit';
  scope: string;
}

function isInt(t: IType): boolean {
  return t === 'int32' || t === 'int64';
}

function isFloat(t: IType): boolean {
  return t === 'float32' || t === 'float64';
}

function isNumeric(t: IType): boolean {
  return isInt(t) || isFloat(t);
}

function promoteNumeric(a: IType, b: IType): IType {
  if (a === 'float64' || b === 'float64') return 'float64';
  if (a === 'float32' || b === 'float32') return 'float32';
  if (a === 'int64' || b === 'int64') return 'int64';
  return 'int32';
}

function isAssignable(target: IType, value: IType): boolean {
  if (target === value) return true;
  if (isInt(target) && isInt(value)) return true;
  if (target === 'float64' && (isFloat(value) || isInt(value))) return true;
  if (target === 'float32' && (value === 'float32' || isInt(value))) return true;
  return false;
}

export function typeCheck(ast: Program): { symbols: SymbolEntry[]; diagnostics: Diagnostic[] } {
  const diagnostics: Diagnostic[] = [];
  const symbols: SymbolEntry[] = [];
  const functions = new Map<string, FnSig>();
  const scopes: Array<Map<string, VarInfo>> = [new Map()];
  const scopeNames: string[] = ['main'];
  let currentReturnType: IType = 'void';

  const currentScopeName = () => scopeNames[scopeNames.length - 1];

  const lookupVar = (name: string): VarInfo | undefined => {
    for (let i = scopes.length - 1; i >= 0; i--) {
      const hit = scopes[i].get(name);
      if (hit) return hit;
    }
    return undefined;
  };

  // Pass 1: register top-level function signatures so mutual/forward calls work
  for (const stmt of ast.statements) {
    if (stmt.kind === 'fn') {
      if (functions.has(stmt.name)) {
        diagnostics.push({
          severity: 'error',
          phase: 'typecheck',
          message: `Duplicate function definition "${stmt.name}".`,
          line: stmt.line,
          col: stmt.col,
        });
        continue;
      }
      functions.set(stmt.name, {
        name: stmt.name,
        params: stmt.params.map((p) => p.type),
        returnType: stmt.returnType,
        line: stmt.line,
      });
      symbols.push({
        name: `${stmt.name}(${stmt.params.map((p) => p.type).join(', ')})`,
        scope: 'global',
        category: 'function',
        iType: `fn -> ${stmt.returnType}`,
        llvmType: toLlvmType(stmt.returnType),
        origin: stmt.returnType === 'void' && stmt.params.every((p) => !p.explicit) ? 'inferred' : 'explicit',
        line: stmt.line,
      });
    }
  }

  const checkExpr = (expr: Expr): IType => {
    switch (expr.kind) {
      case 'int':
        expr.inferredType = 'int64';
        return 'int64';
      case 'float':
        expr.inferredType = 'float64';
        return 'float64';
      case 'bool':
        expr.inferredType = 'bool';
        return 'bool';
      case 'string':
        expr.inferredType = 'str';
        return 'str';
      case 'interp':
        for (const part of expr.parts) {
          if (part.kind === 'expr') checkExpr(part.expr);
        }
        expr.inferredType = 'str';
        return 'str';
      case 'ident': {
        const info = lookupVar(expr.name);
        if (!info) {
          diagnostics.push({
            severity: 'error',
            phase: 'typecheck',
            message: `Undefined variable "${expr.name}".`,
            line: expr.line,
            col: expr.col,
            hint: `Assign it first, e.g. ${expr.name} = ...`,
          });
          expr.inferredType = 'int64';
          return 'int64';
        }
        expr.inferredType = info.type;
        return info.type;
      }
      case 'unary': {
        const operandT = checkExpr(expr.operand);
        if (expr.op === '-') {
          if (!isNumeric(operandT)) {
            diagnostics.push({
              severity: 'error',
              phase: 'typecheck',
              message: `Unary "-" requires a numeric operand, got ${operandT}.`,
              line: expr.line,
              col: expr.col,
            });
          }
          expr.inferredType = operandT;
          return operandT;
        }
        if (operandT !== 'bool') {
          diagnostics.push({
            severity: 'error',
            phase: 'typecheck',
            message: `"not" requires a bool operand, got ${operandT}.`,
            line: expr.line,
            col: expr.col,
          });
        }
        expr.inferredType = 'bool';
        return 'bool';
      }
      case 'binary': {
        const lt = checkExpr(expr.left);
        const rt = checkExpr(expr.right);
        if (expr.op === 'and' || expr.op === 'or') {
          if (lt !== 'bool' || rt !== 'bool') {
            diagnostics.push({
              severity: 'error',
              phase: 'typecheck',
              message: `Logical "${expr.op}" requires bool operands, got ${lt} and ${rt}.`,
              line: expr.line,
              col: expr.col,
            });
          }
          expr.inferredType = 'bool';
          return 'bool';
        }
        if (['==', '!=', '<', '<=', '>', '>='].includes(expr.op)) {
          if (!isAssignable(lt, rt) && !isAssignable(rt, lt)) {
            diagnostics.push({
              severity: 'error',
              phase: 'typecheck',
              message: `Cannot compare ${lt} with ${rt} using "${expr.op}".`,
              line: expr.line,
              col: expr.col,
            });
          }
          expr.inferredType = 'bool';
          return 'bool';
        }
        if (expr.op === '+' && lt === 'str' && rt === 'str') {
          expr.inferredType = 'str';
          return 'str';
        }
        if (!isNumeric(lt) || !isNumeric(rt)) {
          diagnostics.push({
            severity: 'error',
            phase: 'typecheck',
            message: `Operator "${expr.op}" requires numeric operands, got ${lt} and ${rt}.`,
            line: expr.line,
            col: expr.col,
          });
          expr.inferredType = 'int64';
          return 'int64';
        }
        const res = promoteNumeric(lt, rt);
        expr.inferredType = res;
        return res;
      }
      case 'call': {
        const sig = functions.get(expr.callee);
        if (!sig) {
          diagnostics.push({
            severity: 'error',
            phase: 'typecheck',
            message: `Unknown function "${expr.callee}".`,
            line: expr.line,
            col: expr.col,
          });
          expr.inferredType = 'int64';
          return 'int64';
        }
        if (expr.args.length !== sig.params.length) {
          diagnostics.push({
            severity: 'error',
            phase: 'typecheck',
            message: `Function "${expr.callee}" expects ${sig.params.length} argument(s), got ${expr.args.length}.`,
            line: expr.line,
            col: expr.col,
          });
        }
        expr.args.forEach((arg, idx) => {
          const argT = checkExpr(arg);
          const expected = sig.params[idx];
          if (expected && !isAssignable(expected, argT)) {
            diagnostics.push({
              severity: 'error',
              phase: 'typecheck',
              message: `Argument ${idx + 1} to "${expr.callee}" expects ${expected}, got ${argT}.`,
              line: arg.line,
              col: arg.col,
            });
          }
        });
        expr.inferredType = sig.returnType;
        return sig.returnType;
      }
    }
  };

  const checkStmt = (stmt: Stmt): void => {
    switch (stmt.kind) {
      case 'var': {
        const valT = checkExpr(stmt.value);
        const existing = lookupVar(stmt.name);

        if (stmt.annotation) {
          if (!isAssignable(stmt.annotation, valT)) {
            diagnostics.push({
              severity: 'error',
              phase: 'typecheck',
              message: `Cannot assign ${valT} to "${stmt.name}" declared as ${stmt.annotation}.`,
              line: stmt.line,
              col: stmt.col,
              hint: `Provide a ${stmt.annotation} value or change the type annotation.`,
            });
          }
          scopes[scopes.length - 1].set(stmt.name, {
            type: stmt.annotation,
            origin: 'explicit',
            scope: currentScopeName(),
          });
          stmt.isReassign = Boolean(existing);
          if (!existing) {
            symbols.push({
              name: stmt.name,
              scope: currentScopeName(),
              category: 'variable',
              iType: stmt.annotation,
              llvmType: toLlvmType(stmt.annotation),
              origin: 'explicit',
              line: stmt.line,
            });
          }
        } else if (existing) {
          stmt.isReassign = true;
          if (!isAssignable(existing.type, valT)) {
            diagnostics.push({
              severity: 'error',
              phase: 'typecheck',
              message: `Cannot reassign "${stmt.name}" (${existing.type}) with value of type ${valT}.`,
              line: stmt.line,
              col: stmt.col,
            });
          }
        } else {
          scopes[scopes.length - 1].set(stmt.name, {
            type: valT,
            origin: 'inferred',
            scope: currentScopeName(),
          });
          symbols.push({
            name: stmt.name,
            scope: currentScopeName(),
            category: 'variable',
            iType: valT,
            llvmType: toLlvmType(valT),
            origin: 'inferred',
            line: stmt.line,
          });
        }
        break;
      }
      case 'say':
        checkExpr(stmt.expr);
        break;
      case 'return': {
        if (!stmt.expr) {
          if (currentReturnType !== 'void') {
            diagnostics.push({
              severity: 'error',
              phase: 'typecheck',
              message: `Expected return value of type ${currentReturnType}.`,
              line: stmt.line,
              col: stmt.col,
            });
          }
          break;
        }
        const rt = checkExpr(stmt.expr);
        if (currentReturnType === 'void' && currentScopeName() !== 'main') {
          diagnostics.push({
            severity: 'error',
            phase: 'typecheck',
            message: `Function "${currentScopeName()}" does not declare a return type.`,
            line: stmt.line,
            col: stmt.col,
            hint: `Add "-> ${rt}" to the function signature.`,
          });
        } else if (currentScopeName() !== 'main' && !isAssignable(currentReturnType, rt)) {
          diagnostics.push({
            severity: 'error',
            phase: 'typecheck',
            message: `Return type mismatch: expected ${currentReturnType}, got ${rt}.`,
            line: stmt.line,
            col: stmt.col,
          });
        }
        break;
      }
      case 'fn': {
        const prevRet = currentReturnType;
        currentReturnType = stmt.returnType;
        scopes.push(new Map());
        scopeNames.push(stmt.name);
        for (const p of stmt.params) {
          scopes[scopes.length - 1].set(p.name, {
            type: p.type,
            origin: p.explicit ? 'explicit' : 'inferred',
            scope: stmt.name,
          });
          symbols.push({
            name: p.name,
            scope: stmt.name,
            category: 'param',
            iType: p.type,
            llvmType: toLlvmType(p.type),
            origin: p.explicit ? 'explicit' : 'inferred',
            line: p.line,
          });
        }
        for (const s of stmt.body) checkStmt(s);
        scopes.pop();
        scopeNames.pop();
        currentReturnType = prevRet;
        break;
      }
      case 'if': {
        const condT = checkExpr(stmt.condition);
        if (condT !== 'bool') {
          diagnostics.push({
            severity: 'error',
            phase: 'typecheck',
            message: `if condition must be bool, got ${condT}.`,
            line: stmt.condition.line,
            col: stmt.condition.col,
          });
        }
        stmt.thenBody.forEach(checkStmt);
        for (const el of stmt.elifs) {
          const elT = checkExpr(el.condition);
          if (elT !== 'bool') {
            diagnostics.push({
              severity: 'error',
              phase: 'typecheck',
              message: `else if condition must be bool, got ${elT}.`,
              line: el.condition.line,
              col: el.condition.col,
            });
          }
          el.body.forEach(checkStmt);
        }
        stmt.elseBody.forEach(checkStmt);
        break;
      }
      case 'while': {
        const condT = checkExpr(stmt.condition);
        if (condT !== 'bool') {
          diagnostics.push({
            severity: 'error',
            phase: 'typecheck',
            message: `while condition must be bool, got ${condT}.`,
            line: stmt.condition.line,
            col: stmt.condition.col,
          });
        }
        stmt.body.forEach(checkStmt);
        break;
      }
      case 'for': {
        const sT = checkExpr(stmt.start);
        const eT = checkExpr(stmt.end);
        if (!isInt(sT) || !isInt(eT)) {
          diagnostics.push({
            severity: 'error',
            phase: 'typecheck',
            message: `for range bounds must be integers, got ${sT}..${eT}.`,
            line: stmt.line,
            col: stmt.col,
          });
        }
        const loopScope = new Map<string, VarInfo>();
        loopScope.set(stmt.variable, { type: 'int64', origin: 'inferred', scope: currentScopeName() });
        symbols.push({
          name: stmt.variable,
          scope: currentScopeName(),
          category: 'variable',
          iType: 'int64',
          llvmType: 'i64',
          origin: 'inferred',
          line: stmt.line,
        });
        scopes.push(loopScope);
        stmt.body.forEach(checkStmt);
        scopes.pop();
        break;
      }
      case 'expr':
        checkExpr(stmt.expr);
        break;
    }
  };

  for (const stmt of ast.statements) {
    checkStmt(stmt);
  }

  return { symbols, diagnostics };
}
