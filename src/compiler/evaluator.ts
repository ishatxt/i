import type { Expr, Program, RunResult, Stmt } from './types';

interface MemBox {
  __mem: true;
  bytes: Uint8Array;
}

interface StructObj {
  __group: string;
  fields: Record<string, RuntimeVal>;
}

type RuntimeVal = number | string | boolean | null | RuntimeVal[] | StructObj | MemBox;

function isMemBox(v: RuntimeVal): v is MemBox {
  return Boolean(v && typeof v === 'object' && '__mem' in v);
}

function isStructObj(v: RuntimeVal): v is StructObj {
  return Boolean(v && typeof v === 'object' && '__group' in v);
}

class ReturnSignal {
  constructor(public value: RuntimeVal) {}
}

const MAX_STEPS = 250_000;

export function evaluate(ast: Program): RunResult {
  const output: string[] = [];
  const functions = new Map<string, Extract<Stmt, { kind: 'fn' }>>();
  const groups = new Map<string, Extract<Stmt, { kind: 'group' }>>();
  const scopes: Array<Map<string, RuntimeVal>> = [new Map()];
  let steps = 0;

  const tick = () => {
    steps += 1;
    if (steps > MAX_STEPS) {
      throw new Error(`Execution limit exceeded (${MAX_STEPS.toLocaleString()} steps). Check for infinite loops.`);
    }
  };

  for (const stmt of ast.statements) {
    if (stmt.kind === 'fn') functions.set(stmt.name, stmt);
    if (stmt.kind === 'group') groups.set(stmt.name, stmt);
  }

  const lookup = (name: string): RuntimeVal => {
    for (let i = scopes.length - 1; i >= 0; i--) {
      if (scopes[i].has(name)) return scopes[i].get(name) ?? null;
    }
    throw new Error(`Undefined variable "${name}"`);
  };

  const assignVar = (name: string, value: RuntimeVal, forceLocal: boolean): void => {
    if (!forceLocal) {
      for (let i = scopes.length - 1; i >= 0; i--) {
        if (scopes[i].has(name)) {
          scopes[i].set(name, value);
          return;
        }
      }
    }
    scopes[scopes.length - 1].set(name, value);
  };

  const formatVal = (v: RuntimeVal): string => {
    if (typeof v === 'boolean') return v ? 'true' : 'false';
    if (v === null) return '';
    if (typeof v === 'number') {
      if (Number.isInteger(v)) return `${v}`;
      return Number.parseFloat(v.toPrecision(12)).toString();
    }
    if (Array.isArray(v)) return `[${v.map(formatVal).join(', ')}]`;
    if (isStructObj(v)) return `${v.__group}(...)`;
    if (isMemBox(v)) return `<memory ${v.bytes.length}B>`;
    return v;
  };

  const applyCompound = (op: '=' | '+=' | '-=' | '*=' | '/=', current: RuntimeVal, rhs: RuntimeVal): RuntimeVal => {
    if (op === '=') return rhs;
    if (op === '+=') return Number(current) + Number(rhs);
    if (op === '-=') return Number(current) - Number(rhs);
    if (op === '*=') return Number(current) * Number(rhs);
    const rn = Number(rhs);
    if (rn === 0) throw new Error('Division by zero');
    return Number(current) / rn;
  };

  const evalExpr = (expr: Expr): RuntimeVal => {
    tick();
    switch (expr.kind) {
      case 'int':
      case 'float':
      case 'bool':
      case 'string':
        return expr.value;
      case 'interp':
        return expr.parts.map((p) => (p.kind === 'text' ? p.value : formatVal(evalExpr(p.expr)))).join('');
      case 'list':
        return expr.items.map(evalExpr);
      case 'index': {
        const target = evalExpr(expr.target);
        const idx = Math.trunc(Number(evalExpr(expr.index)));
        if (isMemBox(target)) {
          if (idx < 0 || idx >= target.bytes.length) throw new Error(`Memory index ${idx} out of bounds (size ${target.bytes.length})`);
          return target.bytes[idx];
        }
        if (Array.isArray(target)) {
          if (idx < 0 || idx >= target.length) throw new Error(`List index ${idx} out of bounds (len ${target.length})`);
          return target[idx];
        }
        throw new Error('Value is not indexable');
      }
      case 'field': {
        const target = evalExpr(expr.target);
        if (Array.isArray(target) && expr.field === 'len') return target.length;
        if (isStructObj(target)) {
          if (!(expr.field in target.fields)) throw new Error(`Group "${target.__group}" has no field "${expr.field}"`);
          return target.fields[expr.field];
        }
        throw new Error(`Value has no field "${expr.field}"`);
      }
      case 'method': {
        const target = evalExpr(expr.target);
        if (Array.isArray(target) && expr.name === 'add') {
          target.push(evalExpr(expr.args[0]));
          return null;
        }
        throw new Error(`Unknown method "${expr.name}"`);
      }
      case 'ident':
        return lookup(expr.name);
      case 'unary': {
        const val = evalExpr(expr.operand);
        return expr.op === '-' ? -Number(val) : !Boolean(val);
      }
      case 'binary': {
        if (expr.op === 'and') return Boolean(evalExpr(expr.left)) && Boolean(evalExpr(expr.right));
        if (expr.op === 'or') return Boolean(evalExpr(expr.left)) || Boolean(evalExpr(expr.right));
        const l = evalExpr(expr.left);
        const r = evalExpr(expr.right);
        if (expr.op === '+') {
          if (typeof l === 'string' || typeof r === 'string') return `${l}${r}`;
          return Number(l) + Number(r);
        }
        if (expr.op === '-') return Number(l) - Number(r);
        if (expr.op === '*') return Number(l) * Number(r);
        if (expr.op === '/') {
          const rn = Number(r);
          if (rn === 0) throw new Error('Division by zero');
          const res = Number(l) / rn;
          if (expr.inferredType === 'int64' || expr.inferredType === 'int32') return Math.trunc(res);
          return res;
        }
        if (expr.op === '%') {
          const rn = Number(r);
          if (rn === 0) throw new Error('Modulo by zero');
          return Number(l) % rn;
        }
        if (expr.op === '==') return l === r;
        if (expr.op === '!=') return l !== r;
        if (expr.op === '<') return Number(l) < Number(r);
        if (expr.op === '<=') return Number(l) <= Number(r);
        if (expr.op === '>') return Number(l) > Number(r);
        if (expr.op === '>=') return Number(l) >= Number(r);
        return null;
      }
      case 'call': {
        const group = groups.get(expr.callee);
        if (group) {
          const fields: Record<string, RuntimeVal> = {};
          group.fields.forEach((f, idx) => {
            const arg = expr.args.find((a) => a.name === f.name) ?? expr.args[idx];
            fields[f.name] = arg ? evalExpr(arg.value) : null;
          });
          return { __group: group.name, fields };
        }
        const fn = functions.get(expr.callee);
        if (!fn) throw new Error(`Unknown function "${expr.callee}"`);
        const argVals = expr.args.map((a) => evalExpr(a.value));
        const local = new Map<string, RuntimeVal>();
        fn.params.forEach((p, idx) => {
          local.set(p.name, argVals[idx] ?? null);
        });
        scopes.push(local);
        try {
          for (const s of fn.body) execStmt(s);
        } catch (sig) {
          if (sig instanceof ReturnSignal) {
            scopes.pop();
            return sig.value;
          }
          scopes.pop();
          throw sig;
        }
        scopes.pop();
        return null;
      }
    }
  };

  const execStmt = (stmt: Stmt): void => {
    tick();
    switch (stmt.kind) {
      case 'group':
      case 'fn':
        break;
      case 'var': {
        const val = evalExpr(stmt.value);
        const coerced =
          (stmt.annotation === 'int32' || stmt.annotation === 'int64') && typeof val === 'number'
            ? Math.trunc(val)
            : val;
        assignVar(stmt.name, coerced, Boolean(stmt.annotation));
        break;
      }
      case 'assign': {
        const rhs = evalExpr(stmt.value);
        if (stmt.target.kind === 'ident') {
          const cur = lookup(stmt.target.name);
          assignVar(stmt.target.name, applyCompound(stmt.op, cur, rhs), false);
        } else if (stmt.target.kind === 'field') {
          const obj = evalExpr(stmt.target.target);
          if (!isStructObj(obj)) throw new Error('Cannot assign field on non-group value');
          obj.fields[stmt.target.field] = applyCompound(stmt.op, obj.fields[stmt.target.field], rhs);
        } else {
          const obj = evalExpr(stmt.target.target);
          const idx = Math.trunc(Number(evalExpr(stmt.target.index)));
          if (isMemBox(obj)) {
            if (idx < 0 || idx >= obj.bytes.length) throw new Error(`Memory index ${idx} out of bounds`);
            const next = Number(applyCompound(stmt.op, obj.bytes[idx], rhs));
            obj.bytes[idx] = next & 0xff;
          } else if (Array.isArray(obj)) {
            if (idx < 0 || idx >= obj.length) throw new Error(`List index ${idx} out of bounds`);
            obj[idx] = applyCompound(stmt.op, obj[idx], rhs);
          } else {
            throw new Error('Value is not index-assignable');
          }
        }
        break;
      }
      case 'memory': {
        const size = Math.max(0, Math.trunc(Number(evalExpr(stmt.size))));
        if (size > 4_194_304) throw new Error('Memory block exceeds 4 MB browser sandbox limit.');
        const memScope = new Map<string, RuntimeVal>([[stmt.name, { __mem: true, bytes: new Uint8Array(size) }]]);
        scopes.push(memScope);
        try {
          stmt.body.forEach(execStmt);
        } finally {
          scopes.pop();
        }
        break;
      }
      case 'repeat': {
        const iterable = evalExpr(stmt.iterable);
        if (!Array.isArray(iterable)) throw new Error('repeat requires a list');
        const loopScope = new Map<string, RuntimeVal>();
        scopes.push(loopScope);
        for (const item of iterable) {
          loopScope.set(stmt.variable, item);
          stmt.body.forEach(execStmt);
        }
        scopes.pop();
        break;
      }
      case 'say':
        output.push(formatVal(evalExpr(stmt.expr)));
        break;
      case 'return':
        throw new ReturnSignal(stmt.expr ? evalExpr(stmt.expr) : null);
      case 'if': {
        if (Boolean(evalExpr(stmt.condition))) {
          stmt.thenBody.forEach(execStmt);
          return;
        }
        for (const el of stmt.elifs) {
          if (Boolean(evalExpr(el.condition))) {
            el.body.forEach(execStmt);
            return;
          }
        }
        stmt.elseBody.forEach(execStmt);
        break;
      }
      case 'while': {
        while (Boolean(evalExpr(stmt.condition))) {
          stmt.body.forEach(execStmt);
        }
        break;
      }
      case 'for': {
        const start = Math.trunc(Number(evalExpr(stmt.start)));
        const end = Math.trunc(Number(evalExpr(stmt.end)));
        const loopScope = new Map<string, RuntimeVal>();
        scopes.push(loopScope);
        for (let i = start; stmt.inclusive ? i <= end : i < end; i++) {
          loopScope.set(stmt.variable, i);
          stmt.body.forEach(execStmt);
        }
        scopes.pop();
        break;
      }
      case 'expr':
        evalExpr(stmt.expr);
        break;
    }
  };

  try {
    for (const stmt of ast.statements) {
      if (stmt.kind !== 'fn' && stmt.kind !== 'group') execStmt(stmt);
    }
    return { output, exitCode: 0, steps };
  } catch (err) {
    return {
      output,
      exitCode: 1,
      steps,
      error: err instanceof Error ? err.message : String(err),
    };
  }
}
