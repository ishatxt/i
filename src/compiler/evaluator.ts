import type { Expr, Program, RunResult, Stmt } from './types';

type RuntimeVal = number | string | boolean | null;

class ReturnSignal {
  constructor(public value: RuntimeVal) {}
}

const MAX_STEPS = 50_000;

export function evaluate(ast: Program): RunResult {
  const output: string[] = [];
  const functions = new Map<string, Extract<Stmt, { kind: 'fn' }>>();
  const scopes: Array<Map<string, RuntimeVal>> = [new Map()];
  let steps = 0;

  const tick = () => {
    steps += 1;
    if (steps > MAX_STEPS) {
      throw new Error(`Execution limit exceeded (${MAX_STEPS.toLocaleString()} steps). Check for infinite loops.`);
    }
  };

  for (const stmt of ast.statements) {
    if (stmt.kind === 'fn') {
      functions.set(stmt.name, stmt);
    }
  }

  const lookup = (name: string): RuntimeVal => {
    for (let i = scopes.length - 1; i >= 0; i--) {
      if (scopes[i].has(name)) return scopes[i].get(name) ?? null;
    }
    throw new Error(`Undefined variable "${name}"`);
  };

  const assign = (name: string, value: RuntimeVal, forceLocal: boolean): void => {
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
    return v;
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
        return expr.parts
          .map((p) => (p.kind === 'text' ? p.value : formatVal(evalExpr(p.expr))))
          .join('');
      case 'ident':
        return lookup(expr.name);
      case 'unary': {
        const val = evalExpr(expr.operand);
        if (expr.op === '-') return -Number(val);
        return !Boolean(val);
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
        const fn = functions.get(expr.callee);
        if (!fn) throw new Error(`Unknown function "${expr.callee}"`);
        const argVals = expr.args.map(evalExpr);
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
      case 'var': {
        const val = evalExpr(stmt.value);
        const coerced =
          (stmt.annotation === 'int32' || stmt.annotation === 'int64') && typeof val === 'number'
            ? Math.trunc(val)
            : val;
        assign(stmt.name, coerced, Boolean(stmt.annotation));
        break;
      }
      case 'say': {
        output.push(formatVal(evalExpr(stmt.expr)));
        break;
      }
      case 'return': {
        throw new ReturnSignal(stmt.expr ? evalExpr(stmt.expr) : null);
      }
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
      case 'fn':
        break;
    }
  };

  try {
    for (const stmt of ast.statements) {
      if (stmt.kind !== 'fn') execStmt(stmt);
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
