import {
  formatType,
  isFloatType,
  isIntType,
  isNumericType,
  toLlvmType,
  typeEquals,
  type Diagnostic,
  type Expr,
  type GroupField,
  type IType,
  type Program,
  type Stmt,
  type SymbolEntry,
} from './types';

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

function promoteNumeric(a: IType, b: IType): IType {
  if (a === 'float64' || b === 'float64') return 'float64';
  if (a === 'float32' || b === 'float32') return 'float32';
  if (a === 'int64' || b === 'int64') return 'int64';
  return 'int32';
}

function isAssignable(target: IType, value: IType): boolean {
  if (typeEquals(target, value)) return true;
  if (isIntType(target) && isIntType(value)) return true;
  if (target === 'float64' && (isFloatType(value) || isIntType(value))) return true;
  if (target === 'float32' && (value === 'float32' || isIntType(value))) return true;
  return false;
}

export function typeCheck(ast: Program): { symbols: SymbolEntry[]; diagnostics: Diagnostic[] } {
  const diagnostics: Diagnostic[] = [];
  const symbols: SymbolEntry[] = [];
  const functions = new Map<string, FnSig>();
  const groups = new Map<string, GroupField[]>();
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

  // Pass 1: register groups and functions
  for (const stmt of ast.statements) {
    if (stmt.kind === 'group') {
      if (groups.has(stmt.name)) {
        diagnostics.push({
          severity: 'error',
          phase: 'typecheck',
          message: `Duplicate group definition "${stmt.name}".`,
          line: stmt.line,
          col: stmt.col,
        });
        continue;
      }
      groups.set(stmt.name, stmt.fields);
      symbols.push({
        name: stmt.name,
        scope: 'global',
        category: 'group',
        iType: `group { ${stmt.fields.map((f) => `${f.name}: ${formatType(f.type)}`).join(', ')} }`,
        llvmType: `%${stmt.name}`,
        origin: 'explicit',
        line: stmt.line,
      });
    } else if (stmt.kind === 'fn') {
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
        name: `${stmt.name}(${stmt.params.map((p) => formatType(p.type)).join(', ')})`,
        scope: 'global',
        category: 'function',
        iType: `fn -> ${formatType(stmt.returnType)}`,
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
      case 'list': {
        if (expr.items.length === 0) {
          const t: IType = { kind: 'list', elem: 'int64' };
          expr.inferredType = t;
          return t;
        }
        let elemT = checkExpr(expr.items[0]);
        for (let i = 1; i < expr.items.length; i++) {
          const itemT = checkExpr(expr.items[i]);
          if (isNumericType(elemT) && isNumericType(itemT)) {
            elemT = promoteNumeric(elemT, itemT);
          } else if (!typeEquals(elemT, itemT)) {
            diagnostics.push({
              severity: 'error',
              phase: 'typecheck',
              message: `List elements must share a type (expected ${formatType(elemT)}, got ${formatType(itemT)}).`,
              line: expr.items[i].line,
              col: expr.items[i].col,
            });
          }
        }
        const t: IType = { kind: 'list', elem: elemT };
        expr.inferredType = t;
        return t;
      }
      case 'index': {
        const targetT = checkExpr(expr.target);
        const idxT = checkExpr(expr.index);
        if (!isIntType(idxT)) {
          diagnostics.push({
            severity: 'error',
            phase: 'typecheck',
            message: `Index must be an integer, got ${formatType(idxT)}.`,
            line: expr.index.line,
            col: expr.index.col,
          });
        }
        if (targetT === 'mem') {
          expr.inferredType = 'int64';
          return 'int64';
        }
        if (typeof targetT === 'object' && targetT.kind === 'list') {
          expr.inferredType = targetT.elem;
          return targetT.elem;
        }
        diagnostics.push({
          severity: 'error',
          phase: 'typecheck',
          message: `Type ${formatType(targetT)} cannot be indexed.`,
          line: expr.line,
          col: expr.col,
        });
        expr.inferredType = 'int64';
        return 'int64';
      }
      case 'field': {
        const targetT = checkExpr(expr.target);
        if (typeof targetT === 'object' && targetT.kind === 'list' && expr.field === 'len') {
          expr.inferredType = 'int64';
          return 'int64';
        }
        if (typeof targetT === 'object' && targetT.kind === 'group') {
          const fields = groups.get(targetT.name) ?? [];
          const hit = fields.find((f) => f.name === expr.field);
          if (!hit) {
            diagnostics.push({
              severity: 'error',
              phase: 'typecheck',
              message: `Group "${targetT.name}" has no field "${expr.field}".`,
              line: expr.line,
              col: expr.col,
            });
            expr.inferredType = 'int64';
            return 'int64';
          }
          expr.inferredType = hit.type;
          return hit.type;
        }
        diagnostics.push({
          severity: 'error',
          phase: 'typecheck',
          message: `Type ${formatType(targetT)} has no field "${expr.field}".`,
          line: expr.line,
          col: expr.col,
        });
        expr.inferredType = 'int64';
        return 'int64';
      }
      case 'method': {
        const targetT = checkExpr(expr.target);
        if (typeof targetT === 'object' && targetT.kind === 'list' && expr.name === 'add') {
          if (expr.args.length !== 1) {
            diagnostics.push({
              severity: 'error',
              phase: 'typecheck',
              message: `list.add() expects 1 argument, got ${expr.args.length}.`,
              line: expr.line,
              col: expr.col,
            });
          } else {
            const argT = checkExpr(expr.args[0]);
            if (!isAssignable(targetT.elem, argT)) {
              diagnostics.push({
                severity: 'error',
                phase: 'typecheck',
                message: `Cannot add ${formatType(argT)} to list<${formatType(targetT.elem)}>.`,
                line: expr.args[0].line,
                col: expr.args[0].col,
              });
            }
          }
          expr.inferredType = 'void';
          return 'void';
        }
        diagnostics.push({
          severity: 'error',
          phase: 'typecheck',
          message: `Type ${formatType(targetT)} has no method "${expr.name}()".`,
          line: expr.line,
          col: expr.col,
        });
        expr.inferredType = 'void';
        return 'void';
      }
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
          if (!isNumericType(operandT)) {
            diagnostics.push({
              severity: 'error',
              phase: 'typecheck',
              message: `Unary "-" requires a numeric operand, got ${formatType(operandT)}.`,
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
            message: `"not" requires a bool operand, got ${formatType(operandT)}.`,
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
              message: `Logical "${expr.op}" requires bool operands, got ${formatType(lt)} and ${formatType(rt)}.`,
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
              message: `Cannot compare ${formatType(lt)} with ${formatType(rt)} using "${expr.op}".`,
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
        if (!isNumericType(lt) || !isNumericType(rt)) {
          diagnostics.push({
            severity: 'error',
            phase: 'typecheck',
            message: `Operator "${expr.op}" requires numeric operands, got ${formatType(lt)} and ${formatType(rt)}.`,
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
        // Group constructor: Player(name: "Alex", hp: 100, speed: 5.5)
        const groupFields = groups.get(expr.callee);
        if (groupFields) {
          if (expr.args.length !== groupFields.length) {
            diagnostics.push({
              severity: 'error',
              phase: 'typecheck',
              message: `Group "${expr.callee}" expects ${groupFields.length} field(s), got ${expr.args.length}.`,
              line: expr.line,
              col: expr.col,
            });
          }
          expr.args.forEach((arg, idx) => {
            const argT = checkExpr(arg.value);
            const expectedField = arg.name
              ? groupFields.find((f) => f.name === arg.name)
              : groupFields[idx];
            if (!expectedField) {
              diagnostics.push({
                severity: 'error',
                phase: 'typecheck',
                message: `Unknown field "${arg.name ?? idx}" in group "${expr.callee}".`,
                line: arg.value.line,
                col: arg.value.col,
              });
            } else if (!isAssignable(expectedField.type, argT)) {
              diagnostics.push({
                severity: 'error',
                phase: 'typecheck',
                message: `Field "${expectedField.name}" of "${expr.callee}" expects ${formatType(expectedField.type)}, got ${formatType(argT)}.`,
                line: arg.value.line,
                col: arg.value.col,
              });
            }
          });
          const gt: IType = { kind: 'group', name: expr.callee };
          expr.inferredType = gt;
          return gt;
        }

        const sig = functions.get(expr.callee);
        if (!sig) {
          diagnostics.push({
            severity: 'error',
            phase: 'typecheck',
            message: `Unknown function or group "${expr.callee}".`,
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
          const argT = checkExpr(arg.value);
          const expected = sig.params[idx];
          if (expected && !isAssignable(expected, argT)) {
            diagnostics.push({
              severity: 'error',
              phase: 'typecheck',
              message: `Argument ${idx + 1} to "${expr.callee}" expects ${formatType(expected)}, got ${formatType(argT)}.`,
              line: arg.value.line,
              col: arg.value.col,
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
      case 'group':
        break;
      case 'var': {
        const valT = checkExpr(stmt.value);
        const existing = lookupVar(stmt.name);
        if (stmt.annotation) {
          if (!isAssignable(stmt.annotation, valT)) {
            diagnostics.push({
              severity: 'error',
              phase: 'typecheck',
              message: `Cannot assign ${formatType(valT)} to "${stmt.name}" declared as ${formatType(stmt.annotation)}.`,
              line: stmt.line,
              col: stmt.col,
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
              iType: formatType(stmt.annotation),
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
              message: `Cannot reassign "${stmt.name}" (${formatType(existing.type)}) with ${formatType(valT)}.`,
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
            iType: formatType(valT),
            llvmType: toLlvmType(valT),
            origin: 'inferred',
            line: stmt.line,
          });
        }
        break;
      }
      case 'assign': {
        const valT = checkExpr(stmt.value);
        let targetT: IType = 'int64';
        if (stmt.target.kind === 'ident') {
          const info = lookupVar(stmt.target.name);
          if (!info) {
            diagnostics.push({
              severity: 'error',
              phase: 'typecheck',
              message: `Undefined variable "${stmt.target.name}".`,
              line: stmt.line,
              col: stmt.col,
            });
          } else {
            targetT = info.type;
          }
        } else if (stmt.target.kind === 'field') {
          const objT = checkExpr(stmt.target.target);
          if (typeof objT === 'object' && objT.kind === 'group') {
            const hit = (groups.get(objT.name) ?? []).find((f) => f.name === (stmt.target as { field: string }).field);
            if (!hit) {
              diagnostics.push({
                severity: 'error',
                phase: 'typecheck',
                message: `Group "${objT.name}" has no field "${stmt.target.field}".`,
                line: stmt.line,
                col: stmt.col,
              });
            } else {
              targetT = hit.type;
            }
          } else {
            diagnostics.push({
              severity: 'error',
              phase: 'typecheck',
              message: `Cannot assign field "${stmt.target.field}" on ${formatType(objT)}.`,
              line: stmt.line,
              col: stmt.col,
            });
          }
        } else if (stmt.target.kind === 'index') {
          const objT = checkExpr(stmt.target.target);
          const idxT = checkExpr(stmt.target.index);
          if (!isIntType(idxT)) {
            diagnostics.push({
              severity: 'error',
              phase: 'typecheck',
              message: `Index must be an integer, got ${formatType(idxT)}.`,
              line: stmt.target.index.line,
              col: stmt.target.index.col,
            });
          }
          if (objT === 'mem') {
            targetT = 'int64';
          } else if (typeof objT === 'object' && objT.kind === 'list') {
            targetT = objT.elem;
          } else {
            diagnostics.push({
              severity: 'error',
              phase: 'typecheck',
              message: `Type ${formatType(objT)} is not index-assignable.`,
              line: stmt.line,
              col: stmt.col,
            });
          }
        }
        if (stmt.op !== '=' && (!isNumericType(targetT) || !isNumericType(valT))) {
          diagnostics.push({
            severity: 'error',
            phase: 'typecheck',
            message: `Compound operator "${stmt.op}" requires numeric types, got ${formatType(targetT)} and ${formatType(valT)}.`,
            line: stmt.line,
            col: stmt.col,
          });
        } else if (!isAssignable(targetT, valT)) {
          diagnostics.push({
            severity: 'error',
            phase: 'typecheck',
            message: `Cannot assign ${formatType(valT)} to ${formatType(targetT)}.`,
            line: stmt.line,
            col: stmt.col,
          });
        }
        break;
      }
      case 'memory': {
        const sizeT = checkExpr(stmt.size);
        if (!isIntType(sizeT)) {
          diagnostics.push({
            severity: 'error',
            phase: 'typecheck',
            message: `Memory block size must be an integer, got ${formatType(sizeT)}.`,
            line: stmt.size.line,
            col: stmt.size.col,
          });
        }
        symbols.push({
          name: stmt.name,
          scope: currentScopeName(),
          category: 'memory',
          iType: 'memory (raw bytes)',
          llvmType: 'ptr',
          origin: 'explicit',
          line: stmt.line,
        });
        const memScope = new Map<string, VarInfo>();
        memScope.set(stmt.name, { type: 'mem', origin: 'explicit', scope: currentScopeName() });
        scopes.push(memScope);
        stmt.body.forEach(checkStmt);
        scopes.pop();
        break;
      }
      case 'repeat': {
        const iterT = checkExpr(stmt.iterable);
        let itemT: IType = 'int64';
        if (typeof iterT === 'object' && iterT.kind === 'list') {
          itemT = iterT.elem;
        } else {
          diagnostics.push({
            severity: 'error',
            phase: 'typecheck',
            message: `repeat requires a list, got ${formatType(iterT)}.`,
            line: stmt.iterable.line,
            col: stmt.iterable.col,
          });
        }
        symbols.push({
          name: stmt.variable,
          scope: currentScopeName(),
          category: 'variable',
          iType: formatType(itemT),
          llvmType: toLlvmType(itemT),
          origin: 'inferred',
          line: stmt.line,
        });
        const loopScope = new Map<string, VarInfo>();
        loopScope.set(stmt.variable, { type: itemT, origin: 'inferred', scope: currentScopeName() });
        scopes.push(loopScope);
        stmt.body.forEach(checkStmt);
        scopes.pop();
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
              message: `Expected return value of type ${formatType(currentReturnType)}.`,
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
          });
        } else if (currentScopeName() !== 'main' && !isAssignable(currentReturnType, rt)) {
          diagnostics.push({
            severity: 'error',
            phase: 'typecheck',
            message: `Return type mismatch: expected ${formatType(currentReturnType)}, got ${formatType(rt)}.`,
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
            iType: formatType(p.type),
            llvmType: toLlvmType(p.type),
            origin: p.explicit ? 'explicit' : 'inferred',
            line: p.line,
          });
        }
        stmt.body.forEach(checkStmt);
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
            message: `if condition must be bool, got ${formatType(condT)}.`,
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
              message: `else if condition must be bool, got ${formatType(elT)}.`,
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
            message: `while condition must be bool, got ${formatType(condT)}.`,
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
        if (!isIntType(sT) || !isIntType(eT)) {
          diagnostics.push({
            severity: 'error',
            phase: 'typecheck',
            message: `for range bounds must be integers, got ${formatType(sT)}..${formatType(eT)}.`,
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

  ast.statements.forEach(checkStmt);
  return { symbols, diagnostics };
}
