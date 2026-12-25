import { toLlvmType, type Expr, type IType, type Program, type Stmt } from './types';

function escapeLlvmString(str: string): { escaped: string; byteLen: number } {
  let escaped = '';
  let byteLen = 0;
  for (let i = 0; i < str.length; i++) {
    const code = str.charCodeAt(i);
    if (code === 10) {
      escaped += '\\0A';
      byteLen += 1;
    } else if (code === 9) {
      escaped += '\\09';
      byteLen += 1;
    } else if (code === 34) {
      escaped += '\\22';
      byteLen += 1;
    } else if (code === 92) {
      escaped += '\\5C';
      byteLen += 1;
    } else if (code >= 32 && code <= 126) {
      escaped += str[i];
      byteLen += 1;
    } else {
      const hex = code.toString(16).toUpperCase().padStart(2, '0');
      escaped += `\\${hex}`;
      byteLen += 1;
    }
  }
  escaped += '\\00';
  byteLen += 1;
  return { escaped, byteLen };
}

function fmtFloat(n: number): string {
  const s = n.toString();
  return s.includes('.') || s.includes('e') || s.includes('E') ? s : `${s}.0`;
}

interface VarSlot {
  ptr: string;
  type: IType;
}

class LlvmCodegen {
  private globals: string[] = [];
  private functions: string[] = [];
  private bodyLines: string[] = [];
  private strCounter = 0;
  private regCounter = 0;
  private labelCounter = 0;
  private scopes: Array<Map<string, VarSlot>> = [];
  private fnReturns = new Map<string, IType>();
  private fnParams = new Map<string, IType[]>();
  private blockTerminated = false;

  private nextReg(): string {
    const r = `%t${this.regCounter}`;
    this.regCounter += 1;
    return r;
  }

  private nextLabel(prefix: string): string {
    const l = `${prefix}.${this.labelCounter}`;
    this.labelCounter += 1;
    return l;
  }

  private emit(line: string): void {
    this.bodyLines.push(`  ${line}`);
  }

  private emitLabel(label: string): void {
    this.bodyLines.push(`${label}:`);
    this.blockTerminated = false;
  }

  private internString(value: string, prefix = '.str'): { name: string; byteLen: number } {
    const name = `@${prefix}.${this.strCounter}`;
    this.strCounter += 1;
    const { escaped, byteLen } = escapeLlvmString(value);
    this.globals.push(`${name} = private unnamed_addr constant [${byteLen} x i8] c"${escaped}", align 1`);
    return { name, byteLen };
  }

  private lookupVar(name: string): VarSlot | undefined {
    for (let i = this.scopes.length - 1; i >= 0; i--) {
      const hit = this.scopes[i].get(name);
      if (hit) return hit;
    }
    return undefined;
  }

  private coerce(valReg: string, fromType: IType, toType: IType): string {
    if (fromType === toType) return valReg;
    const r = this.nextReg();
    if (fromType === 'int64' && toType === 'int32') {
      this.emit(`${r} = trunc i64 ${valReg} to i32`);
      return r;
    }
    if (fromType === 'int32' && toType === 'int64') {
      this.emit(`${r} = sext i32 ${valReg} to i64`);
      return r;
    }
    if ((fromType === 'int64' || fromType === 'int32') && (toType === 'float64' || toType === 'float32')) {
      this.emit(`${r} = sitofp ${toLlvmType(fromType)} ${valReg} to ${toLlvmType(toType)}`);
      return r;
    }
    if (fromType === 'float64' && toType === 'float32') {
      this.emit(`${r} = fptrunc double ${valReg} to float`);
      return r;
    }
    if (fromType === 'float32' && toType === 'float64') {
      this.emit(`${r} = fpext float ${valReg} to double`);
      return r;
    }
    return valReg;
  }

  private emitExpr(expr: Expr): { reg: string; type: IType } {
    switch (expr.kind) {
      case 'int':
        return { reg: `${expr.value}`, type: 'int64' };
      case 'float':
        return { reg: fmtFloat(expr.value), type: 'float64' };
      case 'bool':
        return { reg: expr.value ? '1' : '0', type: 'bool' };
      case 'string': {
        const { name } = this.internString(expr.value);
        return { reg: name, type: 'str' };
      }
      case 'interp': {
        const { name } = this.internString(expr.parts.map((p) => (p.kind === 'text' ? p.value : '{...}')).join(''));
        return { reg: name, type: 'str' };
      }
      case 'ident': {
        const slot = this.lookupVar(expr.name);
        if (!slot) return { reg: '0', type: 'int64' };
        const r = this.nextReg();
        const lt = toLlvmType(slot.type);
        this.emit(`${r} = load ${lt}, ptr ${slot.ptr}`);
        return { reg: r, type: slot.type };
      }
      case 'unary': {
        const inner = this.emitExpr(expr.operand);
        const r = this.nextReg();
        if (expr.op === '-') {
          if (inner.type === 'float64' || inner.type === 'float32') {
            this.emit(`${r} = fneg ${toLlvmType(inner.type)} ${inner.reg}`);
          } else {
            this.emit(`${r} = sub ${toLlvmType(inner.type)} 0, ${inner.reg}`);
          }
          return { reg: r, type: inner.type };
        }
        this.emit(`${r} = xor i1 ${inner.reg}, true`);
        return { reg: r, type: 'bool' };
      }
      case 'binary': {
        const left = this.emitExpr(expr.left);
        const right = this.emitExpr(expr.right);
        if (expr.op === 'and' || expr.op === 'or') {
          const r = this.nextReg();
          this.emit(`${r} = ${expr.op} i1 ${left.reg}, ${right.reg}`);
          return { reg: r, type: 'bool' };
        }
        let targetType: IType = 'int64';
        if (left.type === 'float64' || right.type === 'float64') targetType = 'float64';
        else if (left.type === 'float32' || right.type === 'float32') targetType = 'float32';
        else if (left.type === 'int32' && right.type === 'int32') targetType = 'int32';

        const lv = this.coerce(left.reg, left.type, targetType);
        const rv = this.coerce(right.reg, right.type, targetType);
        const lt = toLlvmType(targetType);
        const isF = targetType === 'float64' || targetType === 'float32';
        const r = this.nextReg();

        if (['==', '!=', '<', '<=', '>', '>='].includes(expr.op)) {
          if (isF) {
            const fpred: Record<string, string> = {
              '==': 'oeq',
              '!=': 'one',
              '<': 'olt',
              '<=': 'ole',
              '>': 'ogt',
              '>=': 'oge',
            };
            this.emit(`${r} = fcmp ${fpred[expr.op]} ${lt} ${lv}, ${rv}`);
          } else {
            const ipred: Record<string, string> = {
              '==': 'eq',
              '!=': 'ne',
              '<': 'slt',
              '<=': 'sle',
              '>': 'sgt',
              '>=': 'sge',
            };
            this.emit(`${r} = icmp ${ipred[expr.op]} ${lt} ${lv}, ${rv}`);
          }
          return { reg: r, type: 'bool' };
        }

        const opMap: Record<string, string> = isF
          ? { '+': 'fadd', '-': 'fsub', '*': 'fmul', '/': 'fdiv', '%': 'frem' }
          : { '+': 'add', '-': 'sub', '*': 'mul', '/': 'sdiv', '%': 'srem' };
        const instr = opMap[expr.op] ?? 'add';
        this.emit(`${r} = ${instr} ${lt} ${lv}, ${rv}`);
        return { reg: r, type: targetType };
      }
      case 'call': {
        const retType = this.fnReturns.get(expr.callee) ?? 'void';
        const paramTypes = this.fnParams.get(expr.callee) ?? [];
        const renderedArgs = expr.args.map((arg, idx) => {
          const val = this.emitExpr(arg);
          const expected = paramTypes[idx] ?? val.type;
          const coerced = this.coerce(val.reg, val.type, expected);
          return `${toLlvmType(expected)} ${coerced}`;
        });
        if (retType === 'void') {
          this.emit(`call void @${expr.callee}(${renderedArgs.join(', ')})`);
          return { reg: '', type: 'void' };
        }
        const r = this.nextReg();
        this.emit(`${r} = call ${toLlvmType(retType)} @${expr.callee}(${renderedArgs.join(', ')})`);
        return { reg: r, type: retType };
      }
    }
  }

  private emitSay(expr: Expr): void {
    if (expr.kind === 'interp') {
      let fmt = '';
      const printfArgs: string[] = [];
      for (const part of expr.parts) {
        if (part.kind === 'text') {
          fmt += part.value.replace(/%/g, '%%');
        } else {
          const val = this.emitExpr(part.expr);
          if (val.type === 'str') {
            fmt += '%s';
            printfArgs.push(`ptr ${val.reg}`);
          } else if (val.type === 'int32') {
            fmt += '%d';
            printfArgs.push(`i32 ${val.reg}`);
          } else if (val.type === 'int64') {
            fmt += '%lld';
            printfArgs.push(`i64 ${val.reg}`);
          } else if (val.type === 'float32') {
            fmt += '%g';
            const ext = this.nextReg();
            this.emit(`${ext} = fpext float ${val.reg} to double`);
            printfArgs.push(`double ${ext}`);
          } else if (val.type === 'float64') {
            fmt += '%g';
            printfArgs.push(`double ${val.reg}`);
          } else if (val.type === 'bool') {
            fmt += '%s';
            const tStr = this.internString('true', '.bool_t').name;
            const fStr = this.internString('false', '.bool_f').name;
            const sel = this.nextReg();
            this.emit(`${sel} = select i1 ${val.reg}, ptr ${tStr}, ptr ${fStr}`);
            printfArgs.push(`ptr ${sel}`);
          }
        }
      }
      fmt += '\n';
      const { name } = this.internString(fmt, '.fmt');
      const r = this.nextReg();
      const argsList = printfArgs.length > 0 ? `, ${printfArgs.join(', ')}` : '';
      this.emit(`${r} = call i32 (ptr, ...) @printf(ptr ${name}${argsList})`);
      return;
    }

    const val = this.emitExpr(expr);
    let fmt = '%s\n';
    let argStr = '';
    if (val.type === 'str') {
      fmt = '%s\n';
      argStr = `, ptr ${val.reg}`;
    } else if (val.type === 'int32') {
      fmt = '%d\n';
      argStr = `, i32 ${val.reg}`;
    } else if (val.type === 'int64') {
      fmt = '%lld\n';
      argStr = `, i64 ${val.reg}`;
    } else if (val.type === 'float32') {
      fmt = '%g\n';
      const ext = this.nextReg();
      this.emit(`${ext} = fpext float ${val.reg} to double`);
      argStr = `, double ${ext}`;
    } else if (val.type === 'float64') {
      fmt = '%g\n';
      argStr = `, double ${val.reg}`;
    } else if (val.type === 'bool') {
      fmt = '%s\n';
      const tStr = this.internString('true', '.bool_t').name;
      const fStr = this.internString('false', '.bool_f').name;
      const sel = this.nextReg();
      this.emit(`${sel} = select i1 ${val.reg}, ptr ${tStr}, ptr ${fStr}`);
      argStr = `, ptr ${sel}`;
    }
    const { name } = this.internString(fmt, '.fmt');
    const r = this.nextReg();
    this.emit(`${r} = call i32 (ptr, ...) @printf(ptr ${name}${argStr})`);
  }

  private emitStmt(stmt: Stmt): void {
    if (this.blockTerminated) return;
    switch (stmt.kind) {
      case 'var': {
        const val = this.emitExpr(stmt.value);
        const existing = this.lookupVar(stmt.name);
        if (existing && !stmt.annotation) {
          const coerced = this.coerce(val.reg, val.type, existing.type);
          this.emit(`store ${toLlvmType(existing.type)} ${coerced}, ptr ${existing.ptr}`);
          return;
        }
        const targetType = stmt.annotation ?? val.type;
        const coerced = this.coerce(val.reg, val.type, targetType);
        const slot = existing ?? { ptr: this.nextReg(), type: targetType };
        if (!existing) {
          this.emit(`${slot.ptr} = alloca ${toLlvmType(targetType)}`);
          this.scopes[this.scopes.length - 1].set(stmt.name, slot);
        }
        this.emit(`store ${toLlvmType(targetType)} ${coerced}, ptr ${slot.ptr}`);
        break;
      }
      case 'say':
        this.emitSay(stmt.expr);
        break;
      case 'return':
        if (stmt.expr) {
          const val = this.emitExpr(stmt.expr);
          this.emit(`ret ${toLlvmType(val.type)} ${val.reg}`);
        } else {
          this.emit('ret void');
        }
        this.blockTerminated = true;
        break;
      case 'if': {
        const endLbl = this.nextLabel('if.end');
        const branches: Array<{ condition: Expr; body: Stmt[] }> = [
          { condition: stmt.condition, body: stmt.thenBody },
          ...stmt.elifs,
        ];
        for (let i = 0; i < branches.length; i++) {
          const br = branches[i];
          const cond = this.emitExpr(br.condition);
          const thenLbl = this.nextLabel('if.then');
          const nextLbl = i === branches.length - 1 && stmt.elseBody.length === 0 ? endLbl : this.nextLabel('if.next');
          this.emit(`br i1 ${cond.reg}, label %${thenLbl}, label %${nextLbl}`);
          this.emitLabel(thenLbl);
          br.body.forEach((s) => this.emitStmt(s));
          if (!this.blockTerminated) this.emit(`br label %${endLbl}`);
          if (nextLbl !== endLbl) this.emitLabel(nextLbl);
        }
        if (stmt.elseBody.length > 0) {
          stmt.elseBody.forEach((s) => this.emitStmt(s));
          if (!this.blockTerminated) this.emit(`br label %${endLbl}`);
        }
        this.emitLabel(endLbl);
        break;
      }
      case 'while': {
        const condLbl = this.nextLabel('while.cond');
        const bodyLbl = this.nextLabel('while.body');
        const endLbl = this.nextLabel('while.end');
        this.emit(`br label %${condLbl}`);
        this.emitLabel(condLbl);
        const cond = this.emitExpr(stmt.condition);
        this.emit(`br i1 ${cond.reg}, label %${bodyLbl}, label %${endLbl}`);
        this.emitLabel(bodyLbl);
        stmt.body.forEach((s) => this.emitStmt(s));
        if (!this.blockTerminated) this.emit(`br label %${condLbl}`);
        this.emitLabel(endLbl);
        break;
      }
      case 'for': {
        const startVal = this.emitExpr(stmt.start);
        const endVal = this.emitExpr(stmt.end);
        const ptr = this.nextReg();
        this.emit(`${ptr} = alloca i64`);
        this.emit(`store i64 ${this.coerce(startVal.reg, startVal.type, 'int64')}, ptr ${ptr}`);
        const condLbl = this.nextLabel('for.cond');
        const bodyLbl = this.nextLabel('for.body');
        const stepLbl = this.nextLabel('for.step');
        const endLbl = this.nextLabel('for.end');
        this.emit(`br label %${condLbl}`);
        this.emitLabel(condLbl);
        const cur = this.nextReg();
        this.emit(`${cur} = load i64, ptr ${ptr}`);
        const cmp = this.nextReg();
        const pred = stmt.inclusive ? 'sle' : 'slt';
        this.emit(`${cmp} = icmp ${pred} i64 ${cur}, ${this.coerce(endVal.reg, endVal.type, 'int64')}`);
        this.emit(`br i1 ${cmp}, label %${bodyLbl}, label %${endLbl}`);
        this.emitLabel(bodyLbl);
        this.scopes.push(new Map([[stmt.variable, { ptr, type: 'int64' }]]));
        stmt.body.forEach((s) => this.emitStmt(s));
        this.scopes.pop();
        if (!this.blockTerminated) this.emit(`br label %${stepLbl}`);
        this.emitLabel(stepLbl);
        const cur2 = this.nextReg();
        this.emit(`${cur2} = load i64, ptr ${ptr}`);
        const next = this.nextReg();
        this.emit(`${next} = add i64 ${cur2}, 1`);
        this.emit(`store i64 ${next}, ptr ${ptr}`);
        this.emit(`br label %${condLbl}`);
        this.emitLabel(endLbl);
        break;
      }
      case 'expr':
        this.emitExpr(stmt.expr);
        break;
      case 'fn':
        break;
    }
  }

  public generate(ast: Program): string {
    // Register function signatures first
    for (const stmt of ast.statements) {
      if (stmt.kind === 'fn') {
        this.fnReturns.set(stmt.name, stmt.returnType);
        this.fnParams.set(
          stmt.name,
          stmt.params.map((p) => p.type),
        );
      }
    }

    // Emit user functions
    for (const stmt of ast.statements) {
      if (stmt.kind !== 'fn') continue;
      this.bodyLines = [];
      this.regCounter = 0;
      this.labelCounter = 0;
      this.blockTerminated = false;
      this.scopes = [new Map()];

      const paramSig = stmt.params.map((p) => `${toLlvmType(p.type)} %${p.name}.arg`).join(', ');
      for (const p of stmt.params) {
        const slot = this.nextReg();
        this.emit(`${slot} = alloca ${toLlvmType(p.type)}`);
        this.emit(`store ${toLlvmType(p.type)} %${p.name}.arg, ptr ${slot}`);
        this.scopes[0].set(p.name, { ptr: slot, type: p.type });
      }

      for (const s of stmt.body) {
        this.emitStmt(s);
      }

      if (!this.blockTerminated) {
        if (stmt.returnType === 'void') this.emit('ret void');
        else if (stmt.returnType === 'float64' || stmt.returnType === 'float32') this.emit(`ret ${toLlvmType(stmt.returnType)} 0.0`);
        else if (stmt.returnType === 'str') this.emit('ret ptr null');
        else this.emit(`ret ${toLlvmType(stmt.returnType)} 0`);
      }

      this.functions.push(
        `define ${toLlvmType(stmt.returnType)} @${stmt.name}(${paramSig}) {\nentry:\n${this.bodyLines.join('\n')}\n}`,
      );
    }

    // Emit @main
    this.bodyLines = [];
    this.regCounter = 0;
    this.labelCounter = 0;
    this.blockTerminated = false;
    this.scopes = [new Map()];

    for (const stmt of ast.statements) {
      if (stmt.kind !== 'fn') {
        this.emitStmt(stmt);
      }
    }
    if (!this.blockTerminated) {
      this.emit('ret i32 0');
    }

    const lines: string[] = [
      '; ModuleID = "i_lang_module"',
      '; Generated by I v0.1 compiler (opaque pointers enabled)',
      '; Build natively with: clang -O3 output.ll -o program',
      '',
      'declare i32 @printf(ptr nocapture readonly, ...)',
      '',
    ];

    if (this.globals.length > 0) {
      lines.push(...this.globals, '');
    }

    if (this.functions.length > 0) {
      lines.push(...this.functions.map((f) => `${f}\n`));
    }

    lines.push(`define i32 @main() {\nentry:\n${this.bodyLines.join('\n')}\n}`);
    return lines.join('\n');
  }
}

export function generateLlvmIr(ast: Program): string {
  const gen = new LlvmCodegen();
  return gen.generate(ast);
}
