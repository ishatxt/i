import {
  isFloatType,
  isIntType,
  toLlvmType,
  typeByteSize,
  typeEquals,
  type Expr,
  type GroupField,
  type IType,
  type Program,
  type Stmt,
} from './types';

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
      escaped += `\\${code.toString(16).toUpperCase().padStart(2, '0')}`;
      byteLen += 1;
    }
  }
  escaped += '\\00';
  return { escaped, byteLen: byteLen + 1 };
}

function fmtFloat(n: number): string {
  const s = n.toString();
  return s.includes('.') || s.includes('e') || s.includes('E') ? s : `${s}.0`;
}

interface VarSlot {
  ptr: string;
  type: IType;
  isMemoryHandle?: boolean;
}

class LlvmCodegen {
  private typeDefs: string[] = [];
  private globals: string[] = [];
  private functions: string[] = [];
  private bodyLines: string[] = [];
  private strCounter = 0;
  private regCounter = 0;
  private labelCounter = 0;
  private scopes: Array<Map<string, VarSlot>> = [];
  private memoryCleanupStack: string[] = [];
  private groups = new Map<string, GroupField[]>();
  private fnReturns = new Map<string, IType>();
  private fnParams = new Map<string, IType[]>();
  private blockTerminated = false;
  private usesList = false;
  private usesMemory = false;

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

  private internString(value: string, prefix = '.str'): string {
    const name = `@${prefix}.${this.strCounter}`;
    this.strCounter += 1;
    const { escaped, byteLen } = escapeLlvmString(value);
    this.globals.push(`${name} = private unnamed_addr constant [${byteLen} x i8] c"${escaped}", align 1`);
    return name;
  }

  private lookupVar(name: string): VarSlot | undefined {
    for (let i = this.scopes.length - 1; i >= 0; i--) {
      const hit = this.scopes[i].get(name);
      if (hit) return hit;
    }
    return undefined;
  }

  private coerce(valReg: string, fromType: IType, toType: IType): string {
    if (typeEquals(fromType, toType)) return valReg;
    const r = this.nextReg();
    if (fromType === 'int64' && toType === 'int32') {
      this.emit(`${r} = trunc i64 ${valReg} to i32`);
      return r;
    }
    if (fromType === 'int32' && toType === 'int64') {
      this.emit(`${r} = sext i32 ${valReg} to i64`);
      return r;
    }
    if (isIntType(fromType) && isFloatType(toType)) {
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

  private emitListAdd(listPtr: string, elemType: IType, rawVal: { reg: string; type: IType }): void {
    this.usesList = true;
    const elemLlvm = toLlvmType(elemType);
    const elemSize = typeByteSize(elemType);
    const valReg = this.coerce(rawVal.reg, rawVal.type, elemType);

    const lenPtr = this.nextReg();
    const capPtr = this.nextReg();
    const dataPtrPtr = this.nextReg();
    this.emit(`${dataPtrPtr} = getelementptr inbounds %IList, ptr ${listPtr}, i32 0, i32 0`);
    this.emit(`${lenPtr} = getelementptr inbounds %IList, ptr ${listPtr}, i32 0, i32 1`);
    this.emit(`${capPtr} = getelementptr inbounds %IList, ptr ${listPtr}, i32 0, i32 2`);

    const len = this.nextReg();
    const cap = this.nextReg();
    const needGrow = this.nextReg();
    this.emit(`${len} = load i64, ptr ${lenPtr}`);
    this.emit(`${cap} = load i64, ptr ${capPtr}`);
    this.emit(`${needGrow} = icmp sge i64 ${len}, ${cap}`);

    const growLbl = this.nextLabel('list.grow');
    const storeLbl = this.nextLabel('list.store');
    this.emit(`br i1 ${needGrow}, label %${growLbl}, label %${storeLbl}`);

    this.emitLabel(growLbl);
    const isZero = this.nextReg();
    const doubled = this.nextReg();
    const newCap = this.nextReg();
    const newBytes = this.nextReg();
    const oldData = this.nextReg();
    const newData = this.nextReg();
    this.emit(`${isZero} = icmp eq i64 ${cap}, 0`);
    this.emit(`${doubled} = mul i64 ${cap}, 2`);
    this.emit(`${newCap} = select i1 ${isZero}, i64 4, i64 ${doubled}`);
    this.emit(`${newBytes} = mul i64 ${newCap}, ${elemSize}`);
    this.emit(`${oldData} = load ptr, ptr ${dataPtrPtr}`);
    this.emit(`${newData} = call ptr @realloc(ptr ${oldData}, i64 ${newBytes})`);
    this.emit(`store ptr ${newData}, ptr ${dataPtrPtr}`);
    this.emit(`store i64 ${newCap}, ptr ${capPtr}`);
    this.emit(`br label %${storeLbl}`);

    this.emitLabel(storeLbl);
    const curData = this.nextReg();
    const slotPtr = this.nextReg();
    const nextLen = this.nextReg();
    this.emit(`${curData} = load ptr, ptr ${dataPtrPtr}`);
    this.emit(`${slotPtr} = getelementptr inbounds ${elemLlvm}, ptr ${curData}, i64 ${len}`);
    this.emit(`store ${elemLlvm} ${valReg}, ptr ${slotPtr}`);
    this.emit(`${nextLen} = add i64 ${len}, 1`);
    this.emit(`store i64 ${nextLen}, ptr ${lenPtr}`);
  }

  private emitExprPtr(expr: Expr): { ptr: string; type: IType; isByte?: boolean } | null {
    if (expr.kind === 'ident') {
      const slot = this.lookupVar(expr.name);
      if (!slot) return null;
      return { ptr: slot.ptr, type: slot.type };
    }
    if (expr.kind === 'field') {
      const base = this.emitExprPtr(expr.target);
      if (!base || typeof base.type !== 'object' || base.type.kind !== 'group') return null;
      const fields = this.groups.get(base.type.name) ?? [];
      const idx = fields.findIndex((f) => f.name === expr.field);
      if (idx === -1) return null;
      const gep = this.nextReg();
      this.emit(`${gep} = getelementptr inbounds %${base.type.name}, ptr ${base.ptr}, i32 0, i32 ${idx}`);
      return { ptr: gep, type: fields[idx].type };
    }
    if (expr.kind === 'index') {
      const idxVal = this.emitExpr(expr.index);
      const idx64 = this.coerce(idxVal.reg, idxVal.type, 'int64');
      const targetSlot = this.emitExprPtr(expr.target);
      if (!targetSlot) return null;
      if (targetSlot.type === 'mem') {
        const memPtr = this.nextReg();
        this.emit(`${memPtr} = load ptr, ptr ${targetSlot.ptr}`);
        const gep = this.nextReg();
        this.emit(`${gep} = getelementptr inbounds i8, ptr ${memPtr}, i64 ${idx64}`);
        return { ptr: gep, type: 'int64', isByte: true };
      }
      if (typeof targetSlot.type === 'object' && targetSlot.type.kind === 'list') {
        const listPtr = this.nextReg();
        this.emit(`${listPtr} = load ptr, ptr ${targetSlot.ptr}`);
        const dataPtrPtr = this.nextReg();
        this.emit(`${dataPtrPtr} = getelementptr inbounds %IList, ptr ${listPtr}, i32 0, i32 0`);
        const data = this.nextReg();
        this.emit(`${data} = load ptr, ptr ${dataPtrPtr}`);
        const elemLlvm = toLlvmType(targetSlot.type.elem);
        const gep = this.nextReg();
        this.emit(`${gep} = getelementptr inbounds ${elemLlvm}, ptr ${data}, i64 ${idx64}`);
        return { ptr: gep, type: targetSlot.type.elem };
      }
    }
    return null;
  }

  private emitExpr(expr: Expr): { reg: string; type: IType } {
    switch (expr.kind) {
      case 'int':
        return { reg: `${expr.value}`, type: 'int64' };
      case 'float':
        return { reg: fmtFloat(expr.value), type: 'float64' };
      case 'bool':
        return { reg: expr.value ? '1' : '0', type: 'bool' };
      case 'string':
        return { reg: this.internString(expr.value), type: 'str' };
      case 'interp':
        return { reg: this.internString(expr.parts.map((p) => (p.kind === 'text' ? p.value : '{...}')).join('')), type: 'str' };
      case 'list': {
        this.usesList = true;
        const elemType =
          typeof expr.inferredType === 'object' && expr.inferredType.kind === 'list'
            ? expr.inferredType.elem
            : 'int64';
        const elemSize = typeByteSize(elemType);
        const initialCap = Math.max(4, expr.items.length);
        const headerPtr = this.nextReg();
        this.emit(`${headerPtr} = call ptr @malloc(i64 24)`);
        const dataPtr = this.nextReg();
        this.emit(`${dataPtr} = call ptr @malloc(i64 ${initialCap * elemSize})`);
        const f0 = this.nextReg();
        const f1 = this.nextReg();
        const f2 = this.nextReg();
        this.emit(`${f0} = getelementptr inbounds %IList, ptr ${headerPtr}, i32 0, i32 0`);
        this.emit(`store ptr ${dataPtr}, ptr ${f0}`);
        this.emit(`${f1} = getelementptr inbounds %IList, ptr ${headerPtr}, i32 0, i32 1`);
        this.emit(`store i64 0, ptr ${f1}`);
        this.emit(`${f2} = getelementptr inbounds %IList, ptr ${headerPtr}, i32 0, i32 2`);
        this.emit(`store i64 ${initialCap}, ptr ${f2}`);

        for (const item of expr.items) {
          const val = this.emitExpr(item);
          this.emitListAdd(headerPtr, elemType, val);
        }
        return { reg: headerPtr, type: { kind: 'list', elem: elemType } };
      }
      case 'index': {
        const ptrInfo = this.emitExprPtr(expr);
        if (!ptrInfo) return { reg: '0', type: 'int64' };
        if (ptrInfo.isByte) {
          const raw = this.nextReg();
          const ext = this.nextReg();
          this.emit(`${raw} = load i8, ptr ${ptrInfo.ptr}`);
          this.emit(`${ext} = zext i8 ${raw} to i64`);
          return { reg: ext, type: 'int64' };
        }
        const r = this.nextReg();
        this.emit(`${r} = load ${toLlvmType(ptrInfo.type)}, ptr ${ptrInfo.ptr}`);
        return { reg: r, type: ptrInfo.type };
      }
      case 'field': {
        // list.len
        if (expr.field === 'len') {
          const targetSlot = this.emitExprPtr(expr.target);
          if (targetSlot && typeof targetSlot.type === 'object' && targetSlot.type.kind === 'list') {
            this.usesList = true;
            const listPtr = this.nextReg();
            const lenPtr = this.nextReg();
            const len = this.nextReg();
            this.emit(`${listPtr} = load ptr, ptr ${targetSlot.ptr}`);
            this.emit(`${lenPtr} = getelementptr inbounds %IList, ptr ${listPtr}, i32 0, i32 1`);
            this.emit(`${len} = load i64, ptr ${lenPtr}`);
            return { reg: len, type: 'int64' };
          }
        }
        const fieldPtr = this.emitExprPtr(expr);
        if (!fieldPtr) return { reg: '0', type: 'int64' };
        const r = this.nextReg();
        this.emit(`${r} = load ${toLlvmType(fieldPtr.type)}, ptr ${fieldPtr.ptr}`);
        return { reg: r, type: fieldPtr.type };
      }
      case 'method': {
        if (expr.name === 'add' && expr.args.length === 1) {
          const targetSlot = this.emitExprPtr(expr.target);
          if (targetSlot && typeof targetSlot.type === 'object' && targetSlot.type.kind === 'list') {
            const listPtr = this.nextReg();
            this.emit(`${listPtr} = load ptr, ptr ${targetSlot.ptr}`);
            const val = this.emitExpr(expr.args[0]);
            this.emitListAdd(listPtr, targetSlot.type.elem, val);
          }
        }
        return { reg: '', type: 'void' };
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
          if (isFloatType(inner.type)) this.emit(`${r} = fneg ${toLlvmType(inner.type)} ${inner.reg}`);
          else this.emit(`${r} = sub ${toLlvmType(inner.type)} 0, ${inner.reg}`);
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
        const isF = isFloatType(targetType);
        const r = this.nextReg();

        if (['==', '!=', '<', '<=', '>', '>='].includes(expr.op)) {
          const pred = isF
            ? { '==': 'oeq', '!=': 'one', '<': 'olt', '<=': 'ole', '>': 'ogt', '>=': 'oge' }[expr.op]
            : { '==': 'eq', '!=': 'ne', '<': 'slt', '<=': 'sle', '>': 'sgt', '>=': 'sge' }[expr.op];
          this.emit(`${r} = ${isF ? 'fcmp' : 'icmp'} ${pred} ${lt} ${lv}, ${rv}`);
          return { reg: r, type: 'bool' };
        }

        const instr = isF
          ? { '+': 'fadd', '-': 'fsub', '*': 'fmul', '/': 'fdiv', '%': 'frem' }[expr.op]
          : { '+': 'add', '-': 'sub', '*': 'mul', '/': 'sdiv', '%': 'srem' }[expr.op];
        this.emit(`${r} = ${instr ?? 'add'} ${lt} ${lv}, ${rv}`);
        return { reg: r, type: targetType };
      }
      case 'call': {
        // Group constructor call
        const groupFields = this.groups.get(expr.callee);
        if (groupFields) {
          const tmpPtr = this.nextReg();
          this.emit(`${tmpPtr} = alloca %${expr.callee}`);
          groupFields.forEach((f, idx) => {
            const arg = expr.args.find((a) => a.name === f.name) ?? expr.args[idx];
            if (!arg) return;
            const val = this.emitExpr(arg.value);
            const coerced = this.coerce(val.reg, val.type, f.type);
            const gep = this.nextReg();
            this.emit(`${gep} = getelementptr inbounds %${expr.callee}, ptr ${tmpPtr}, i32 0, i32 ${idx}`);
            this.emit(`store ${toLlvmType(f.type)} ${coerced}, ptr ${gep}`);
          });
          const loaded = this.nextReg();
          this.emit(`${loaded} = load %${expr.callee}, ptr ${tmpPtr}`);
          return { reg: loaded, type: { kind: 'group', name: expr.callee } };
        }

        const retType = this.fnReturns.get(expr.callee) ?? 'void';
        const paramTypes = this.fnParams.get(expr.callee) ?? [];
        const renderedArgs = expr.args.map((arg, idx) => {
          const val = this.emitExpr(arg.value);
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

  private pushPrintfArg(fmtParts: string[], printfArgs: string[], val: { reg: string; type: IType }): void {
    if (val.type === 'str') {
      fmtParts.push('%s');
      printfArgs.push(`ptr ${val.reg}`);
    } else if (val.type === 'int32') {
      fmtParts.push('%d');
      printfArgs.push(`i32 ${val.reg}`);
    } else if (val.type === 'int64') {
      fmtParts.push('%lld');
      printfArgs.push(`i64 ${val.reg}`);
    } else if (val.type === 'float32') {
      fmtParts.push('%g');
      const ext = this.nextReg();
      this.emit(`${ext} = fpext float ${val.reg} to double`);
      printfArgs.push(`double ${ext}`);
    } else if (val.type === 'float64') {
      fmtParts.push('%g');
      printfArgs.push(`double ${val.reg}`);
    } else if (val.type === 'bool') {
      fmtParts.push('%s');
      const tStr = this.internString('true', '.bool_t');
      const fStr = this.internString('false', '.bool_f');
      const sel = this.nextReg();
      this.emit(`${sel} = select i1 ${val.reg}, ptr ${tStr}, ptr ${fStr}`);
      printfArgs.push(`ptr ${sel}`);
    } else {
      fmtParts.push('%p');
      printfArgs.push(`ptr ${val.reg}`);
    }
  }

  private emitSay(expr: Expr): void {
    const fmtParts: string[] = [];
    const printfArgs: string[] = [];

    if (expr.kind === 'interp') {
      for (const part of expr.parts) {
        if (part.kind === 'text') fmtParts.push(part.value.replace(/%/g, '%%'));
        else this.pushPrintfArg(fmtParts, printfArgs, this.emitExpr(part.expr));
      }
    } else {
      this.pushPrintfArg(fmtParts, printfArgs, this.emitExpr(expr));
    }

    const fmtName = this.internString(`${fmtParts.join('')}\n`, '.fmt');
    const r = this.nextReg();
    const argsList = printfArgs.length > 0 ? `, ${printfArgs.join(', ')}` : '';
    this.emit(`${r} = call i32 (ptr, ...) @printf(ptr ${fmtName}${argsList})`);
  }

  private emitCleanupMemory(): void {
    for (let i = this.memoryCleanupStack.length - 1; i >= 0; i--) {
      const memVarPtr = this.memoryCleanupStack[i];
      const rawPtr = this.nextReg();
      this.emit(`${rawPtr} = load ptr, ptr ${memVarPtr}`);
      this.emit(`call void @free(ptr ${rawPtr})`);
    }
  }

  private emitStmt(stmt: Stmt): void {
    if (this.blockTerminated) return;
    switch (stmt.kind) {
      case 'group':
        break;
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
      case 'assign': {
        const rhsVal = this.emitExpr(stmt.value);
        let ptrInfo: { ptr: string; type: IType; isByte?: boolean } | null = null;
        if (stmt.target.kind === 'ident') {
          const slot = this.lookupVar(stmt.target.name);
          if (slot) ptrInfo = { ptr: slot.ptr, type: slot.type };
        } else if (stmt.target.kind === 'field') {
          ptrInfo = this.emitExprPtr({ kind: 'field', target: stmt.target.target, field: stmt.target.field, line: stmt.line, col: stmt.col });
        } else {
          ptrInfo = this.emitExprPtr({ kind: 'index', target: stmt.target.target, index: stmt.target.index, line: stmt.line, col: stmt.col });
        }
        if (!ptrInfo) return;

        if (ptrInfo.isByte) {
          let nextVal = rhsVal.reg;
          if (stmt.op !== '=') {
            const raw = this.nextReg();
            const cur = this.nextReg();
            this.emit(`${raw} = load i8, ptr ${ptrInfo.ptr}`);
            this.emit(`${cur} = zext i8 ${raw} to i64`);
            const instr = { '+=': 'add', '-=': 'sub', '*=': 'mul', '/=': 'sdiv' }[stmt.op];
            const res = this.nextReg();
            this.emit(`${res} = ${instr} i64 ${cur}, ${this.coerce(rhsVal.reg, rhsVal.type, 'int64')}`);
            nextVal = res;
          } else {
            nextVal = this.coerce(rhsVal.reg, rhsVal.type, 'int64');
          }
          const b = this.nextReg();
          this.emit(`${b} = trunc i64 ${nextVal} to i8`);
          this.emit(`store i8 ${b}, ptr ${ptrInfo.ptr}`);
          return;
        }

        const lt = toLlvmType(ptrInfo.type);
        if (stmt.op === '=') {
          const coerced = this.coerce(rhsVal.reg, rhsVal.type, ptrInfo.type);
          this.emit(`store ${lt} ${coerced}, ptr ${ptrInfo.ptr}`);
          return;
        }
        const cur = this.nextReg();
        this.emit(`${cur} = load ${lt}, ptr ${ptrInfo.ptr}`);
        const coercedRhs = this.coerce(rhsVal.reg, rhsVal.type, ptrInfo.type);
        const isF = isFloatType(ptrInfo.type);
        const instr = isF
          ? { '+=': 'fadd', '-=': 'fsub', '*=': 'fmul', '/=': 'fdiv' }[stmt.op]
          : { '+=': 'add', '-=': 'sub', '*=': 'mul', '/=': 'sdiv' }[stmt.op];
        const res = this.nextReg();
        this.emit(`${res} = ${instr} ${lt} ${cur}, ${coercedRhs}`);
        this.emit(`store ${lt} ${res}, ptr ${ptrInfo.ptr}`);
        break;
      }
      case 'memory': {
        this.usesMemory = true;
        const sizeVal = this.emitExpr(stmt.size);
        const size64 = this.coerce(sizeVal.reg, sizeVal.type, 'int64');
        const memPtr = this.nextReg();
        const memSlot = this.nextReg();
        this.emit(`${memPtr} = call ptr @calloc(i64 1, i64 ${size64})`);
        this.emit(`${memSlot} = alloca ptr`);
        this.emit(`store ptr ${memPtr}, ptr ${memSlot}`);

        this.scopes.push(new Map([[stmt.name, { ptr: memSlot, type: 'mem', isMemoryHandle: true }]]));
        this.memoryCleanupStack.push(memSlot);
        stmt.body.forEach((s) => this.emitStmt(s));
        this.memoryCleanupStack.pop();
        this.scopes.pop();

        if (!this.blockTerminated) {
          const freePtr = this.nextReg();
          this.emit(`${freePtr} = load ptr, ptr ${memSlot}`);
          this.emit(`call void @free(ptr ${freePtr})`);
        }
        break;
      }
      case 'repeat': {
        this.usesList = true;
        const listVal = this.emitExpr(stmt.iterable);
        const elemType =
          typeof listVal.type === 'object' && listVal.type.kind === 'list'
            ? listVal.type.elem
            : 'int64';
        const elemLlvm = toLlvmType(elemType);

        const idxSlot = this.nextReg();
        this.emit(`${idxSlot} = alloca i64`);
        this.emit(`store i64 0, ptr ${idxSlot}`);

        const condLbl = this.nextLabel('repeat.cond');
        const bodyLbl = this.nextLabel('repeat.body');
        const stepLbl = this.nextLabel('repeat.step');
        const endLbl = this.nextLabel('repeat.end');
        this.emit(`br label %${condLbl}`);

        this.emitLabel(condLbl);
        const idx = this.nextReg();
        const lenPtr = this.nextReg();
        const len = this.nextReg();
        const cmp = this.nextReg();
        this.emit(`${idx} = load i64, ptr ${idxSlot}`);
        this.emit(`${lenPtr} = getelementptr inbounds %IList, ptr ${listVal.reg}, i32 0, i32 1`);
        this.emit(`${len} = load i64, ptr ${lenPtr}`);
        this.emit(`${cmp} = icmp slt i64 ${idx}, ${len}`);
        this.emit(`br i1 ${cmp}, label %${bodyLbl}, label %${endLbl}`);

        this.emitLabel(bodyLbl);
        const dataPtrPtr = this.nextReg();
        const dataPtr = this.nextReg();
        const elemPtr = this.nextReg();
        const elemVal = this.nextReg();
        const itemSlot = this.nextReg();
        this.emit(`${dataPtrPtr} = getelementptr inbounds %IList, ptr ${listVal.reg}, i32 0, i32 0`);
        this.emit(`${dataPtr} = load ptr, ptr ${dataPtrPtr}`);
        this.emit(`${elemPtr} = getelementptr inbounds ${elemLlvm}, ptr ${dataPtr}, i64 ${idx}`);
        this.emit(`${elemVal} = load ${elemLlvm}, ptr ${elemPtr}`);
        this.emit(`${itemSlot} = alloca ${elemLlvm}`);
        this.emit(`store ${elemLlvm} ${elemVal}, ptr ${itemSlot}`);

        this.scopes.push(new Map([[stmt.variable, { ptr: itemSlot, type: elemType }]]));
        stmt.body.forEach((s) => this.emitStmt(s));
        this.scopes.pop();

        if (!this.blockTerminated) this.emit(`br label %${stepLbl}`);
        this.emitLabel(stepLbl);
        const curIdx = this.nextReg();
        const nextIdx = this.nextReg();
        this.emit(`${curIdx} = load i64, ptr ${idxSlot}`);
        this.emit(`${nextIdx} = add i64 ${curIdx}, 1`);
        this.emit(`store i64 ${nextIdx}, ptr ${idxSlot}`);
        this.emit(`br label %${condLbl}`);
        this.emitLabel(endLbl);
        break;
      }
      case 'say':
        this.emitSay(stmt.expr);
        break;
      case 'return':
        this.emitCleanupMemory();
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
        const branches = [{ condition: stmt.condition, body: stmt.thenBody }, ...stmt.elifs];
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
    for (const stmt of ast.statements) {
      if (stmt.kind === 'group') {
        this.groups.set(stmt.name, stmt.fields);
        this.typeDefs.push(`%${stmt.name} = type { ${stmt.fields.map((f) => toLlvmType(f.type)).join(', ')} }`);
      } else if (stmt.kind === 'fn') {
        this.fnReturns.set(stmt.name, stmt.returnType);
        this.fnParams.set(stmt.name, stmt.params.map((p) => p.type));
      }
    }

    for (const stmt of ast.statements) {
      if (stmt.kind !== 'fn') continue;
      this.bodyLines = [];
      this.regCounter = 0;
      this.labelCounter = 0;
      this.blockTerminated = false;
      this.scopes = [new Map()];
      this.memoryCleanupStack = [];

      const paramSig = stmt.params.map((p) => `${toLlvmType(p.type)} %${p.name}.arg`).join(', ');
      for (const p of stmt.params) {
        const slot = this.nextReg();
        this.emit(`${slot} = alloca ${toLlvmType(p.type)}`);
        this.emit(`store ${toLlvmType(p.type)} %${p.name}.arg, ptr ${slot}`);
        this.scopes[0].set(p.name, { ptr: slot, type: p.type });
      }

      stmt.body.forEach((s) => this.emitStmt(s));

      if (!this.blockTerminated) {
        if (stmt.returnType === 'void') this.emit('ret void');
        else if (isFloatType(stmt.returnType)) this.emit(`ret ${toLlvmType(stmt.returnType)} 0.0`);
        else if (stmt.returnType === 'str' || stmt.returnType === 'mem' || (typeof stmt.returnType === 'object' && stmt.returnType.kind === 'list')) {
          this.emit('ret ptr null');
        } else {
          this.emit(`ret ${toLlvmType(stmt.returnType)} 0`);
        }
      }

      this.functions.push(
        `define ${toLlvmType(stmt.returnType)} @${stmt.name}(${paramSig}) {\nentry:\n${this.bodyLines.join('\n')}\n}`,
      );
    }

    this.bodyLines = [];
    this.regCounter = 0;
    this.labelCounter = 0;
    this.blockTerminated = false;
    this.scopes = [new Map()];
    this.memoryCleanupStack = [];

    for (const stmt of ast.statements) {
      if (stmt.kind !== 'fn' && stmt.kind !== 'group') {
        this.emitStmt(stmt);
      }
    }
    if (!this.blockTerminated) this.emit('ret i32 0');

    const lines: string[] = [
      '; ModuleID = "i_lang_module"',
      '; Generated by I v0.2 compiler (opaque pointers enabled)',
      '; Build natively with: clang -O3 output.ll -o program',
      '',
      'declare i32 @printf(ptr nocapture readonly, ...)',
    ];

    if (this.usesList) {
      lines.push('declare ptr @malloc(i64)');
      lines.push('declare ptr @realloc(ptr, i64)');
    }
    if (this.usesMemory) {
      lines.push('declare ptr @calloc(i64, i64)');
      lines.push('declare void @free(ptr)');
    }

    lines.push('');

    if (this.usesList) {
      lines.push('%IList = type { ptr, i64, i64 }');
    }
    if (this.typeDefs.length > 0) {
      lines.push(...this.typeDefs);
    }
    if (this.usesList || this.typeDefs.length > 0) {
      lines.push('');
    }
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
