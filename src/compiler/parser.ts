import { tokenize } from './lexer';
import type { Diagnostic, Expr, GroupField, IType, NamedArg, Param, Program, Stmt, Token, TokenKind } from './types';

class Parser {
  private pos = 0;
  public diagnostics: Diagnostic[] = [];

  constructor(private readonly tokens: Token[]) {}

  private peek(offset = 0): Token {
    return this.tokens[this.pos + offset] ?? this.tokens[this.tokens.length - 1];
  }

  private isAtEnd(): boolean {
    return this.peek().kind === 'EOF';
  }

  private match(...kinds: TokenKind[]): boolean {
    if (kinds.includes(this.peek().kind)) {
      this.pos += 1;
      return true;
    }
    return false;
  }

  private advance(): Token {
    const tok = this.peek();
    if (!this.isAtEnd()) this.pos += 1;
    return tok;
  }

  private expect(kind: TokenKind, message: string, hint?: string): Token | null {
    if (this.peek().kind === kind) return this.advance();
    const tok = this.peek();
    this.diagnostics.push({
      severity: 'error',
      phase: 'parser',
      message: `${message} (got ${tok.kind === 'EOF' ? 'end of file' : `"${tok.lexeme || tok.kind}"`}).`,
      line: tok.line,
      col: tok.col,
      hint,
    });
    return null;
  }

  private skipNewlines(): void {
    while (this.match('NEWLINE')) {
      // skip blank newlines
    }
  }

  private syncToLine(): void {
    while (!this.isAtEnd() && this.peek().kind !== 'NEWLINE' && this.peek().kind !== 'DEDENT') {
      this.advance();
    }
    this.match('NEWLINE');
  }

  public parseProgram(): Program {
    const statements: Stmt[] = [];
    this.skipNewlines();
    while (!this.isAtEnd()) {
      const stmt = this.parseStatement();
      if (stmt) statements.push(stmt);
      else this.syncToLine();
      this.skipNewlines();
    }
    return { kind: 'program', statements };
  }

  private parseType(): IType | null {
    const tok = this.peek();
    if (tok.kind === 'TYPE') {
      this.advance();
      return tok.lexeme as IType;
    }
    if (tok.kind === 'IDENT') {
      this.advance();
      return { kind: 'group', name: tok.lexeme };
    }
    this.diagnostics.push({
      severity: 'error',
      phase: 'parser',
      message: `Expected type name (got "${tok.lexeme || tok.kind}").`,
      line: tok.line,
      col: tok.col,
      hint: 'Use int32, int64, float32, float64, bool, str, or a group name.',
    });
    return null;
  }

  private parseBlock(): Stmt[] {
    this.expect('NEWLINE', 'Expected newline before indented block');
    this.skipNewlines();
    if (!this.match('INDENT')) {
      const tok = this.peek();
      this.diagnostics.push({
        severity: 'error',
        phase: 'parser',
        message: 'Expected an indented block.',
        line: tok.line,
        col: tok.col,
        hint: 'Indent statements inside this block with 4 spaces.',
      });
      return [];
    }
    const body: Stmt[] = [];
    this.skipNewlines();
    while (!this.isAtEnd() && this.peek().kind !== 'DEDENT') {
      const stmt = this.parseStatement();
      if (stmt) body.push(stmt);
      else this.syncToLine();
      this.skipNewlines();
    }
    this.match('DEDENT');
    return body;
  }

  private parseStatement(): Stmt | null {
    const tok = this.peek();

    if (tok.kind === 'SAY') return this.parseSay();
    if (tok.kind === 'DEFINE') return this.parseFunction();
    if (tok.kind === 'GROUP') return this.parseGroup();
    if (tok.kind === 'MEMORY') return this.parseMemory();
    if (tok.kind === 'RETURN') return this.parseReturn();
    if (tok.kind === 'IF') return this.parseIf();
    if (tok.kind === 'WHILE') return this.parseWhile();
    if (tok.kind === 'FOR') return this.parseFor();
    if (tok.kind === 'REPEAT') return this.parseRepeat();

    // Variable declaration with annotation: name: Type = expr
    if (tok.kind === 'IDENT' && this.peek(1).kind === 'COLON') {
      return this.parseTypedVar();
    }

    // Parse leading expression (covers expr statements, assignments, field/index assignments, compound assign)
    const lhs = this.parseExpr();
    if (!lhs) return null;

    const assignTok = this.peek();
    if (['EQ', 'PLUSEQ', 'MINUSEQ', 'STAREQ', 'SLASHEQ'].includes(assignTok.kind)) {
      this.advance();
      const op = assignTok.lexeme as '=' | '+=' | '-=' | '*=' | '/=';
      const value = this.parseExpr();
      if (!value) return null;
      this.match('NEWLINE');

      if (lhs.kind === 'ident') {
        if (op === '=') {
          return {
            kind: 'var',
            name: lhs.name,
            value,
            isReassign: false,
            line: lhs.line,
            col: lhs.col,
          };
        }
        return {
          kind: 'assign',
          target: { kind: 'ident', name: lhs.name },
          op,
          value,
          line: lhs.line,
          col: lhs.col,
        };
      }

      if (lhs.kind === 'field') {
        return {
          kind: 'assign',
          target: { kind: 'field', target: lhs.target, field: lhs.field },
          op,
          value,
          line: lhs.line,
          col: lhs.col,
        };
      }

      if (lhs.kind === 'index') {
        return {
          kind: 'assign',
          target: { kind: 'index', target: lhs.target, index: lhs.index },
          op,
          value,
          line: lhs.line,
          col: lhs.col,
        };
      }

      this.diagnostics.push({
        severity: 'error',
        phase: 'parser',
        message: 'Invalid assignment target.',
        line: assignTok.line,
        col: assignTok.col,
      });
      return null;
    }

    this.match('NEWLINE');
    return { kind: 'expr', expr: lhs, line: tok.line, col: tok.col };
  }

  private parseTypedVar(): Stmt | null {
    const nameTok = this.advance();
    this.advance(); // ':'
    const annotation = this.parseType();
    if (!annotation) return null;
    if (!this.expect('EQ', 'Expected "=" after type annotation')) return null;
    const value = this.parseExpr();
    if (!value) return null;
    this.match('NEWLINE');
    return {
      kind: 'var',
      name: nameTok.lexeme,
      annotation,
      value,
      isReassign: false,
      line: nameTok.line,
      col: nameTok.col,
    };
  }

  private parseGroup(): Stmt | null {
    const kw = this.advance();
    const nameTok = this.expect('IDENT', 'Expected group name after "group"');
    if (!nameTok) return null;
    this.expect('COLON', 'Expected ":" after group name');
    this.expect('NEWLINE', 'Expected newline before group fields');
    this.skipNewlines();
    if (!this.match('INDENT')) {
      const tok = this.peek();
      this.diagnostics.push({
        severity: 'error',
        phase: 'parser',
        message: 'Expected indented field declarations inside group.',
        line: tok.line,
        col: tok.col,
      });
      return null;
    }

    const fields: GroupField[] = [];
    this.skipNewlines();
    while (!this.isAtEnd() && this.peek().kind !== 'DEDENT') {
      const fTok = this.expect('IDENT', 'Expected field name inside group');
      if (!fTok) {
        this.syncToLine();
        continue;
      }
      if (!this.expect('COLON', 'Expected ":" after field name')) {
        this.syncToLine();
        continue;
      }
      const fType = this.parseType();
      if (fType) {
        fields.push({ name: fTok.lexeme, type: fType, line: fTok.line, col: fTok.col });
      }
      this.match('NEWLINE');
      this.skipNewlines();
    }
    this.match('DEDENT');

    return { kind: 'group', name: nameTok.lexeme, fields, line: kw.line, col: kw.col };
  }

  private parseMemory(): Stmt | null {
    const kw = this.advance();
    const size = this.parseExpr();
    if (!size) return null;
    this.expect('BYTES', 'Expected "bytes" after memory size');
    this.expect('AS', 'Expected "as" in memory block header');
    const nameTok = this.expect('IDENT', 'Expected memory handle name after "as"');
    if (!nameTok) return null;
    this.expect('COLON', 'Expected ":" to begin memory block');
    const body = this.parseBlock();
    return { kind: 'memory', size, name: nameTok.lexeme, body, line: kw.line, col: kw.col };
  }

  private parseRepeat(): Stmt | null {
    const kw = this.advance();
    const varTok = this.expect('IDENT', 'Expected item variable name after "repeat"');
    if (!varTok) return null;
    this.expect('IN', 'Expected "in" in repeat loop');
    const iterable = this.parseExpr();
    if (!iterable) return null;
    this.expect('COLON', 'Expected ":" after repeat iterable');
    const body = this.parseBlock();
    return { kind: 'repeat', variable: varTok.lexeme, iterable, body, line: kw.line, col: kw.col };
  }

  private parseSay(): Stmt | null {
    const sayTok = this.advance();
    const expr = this.parseExpr();
    if (!expr) return null;
    this.match('NEWLINE');
    return { kind: 'say', expr, line: sayTok.line, col: sayTok.col };
  }

  private parseReturn(): Stmt | null {
    const retTok = this.advance();
    if (this.peek().kind === 'NEWLINE' || this.peek().kind === 'EOF' || this.peek().kind === 'DEDENT') {
      this.match('NEWLINE');
      return { kind: 'return', line: retTok.line, col: retTok.col };
    }
    const expr = this.parseExpr();
    if (!expr) return null;
    this.match('NEWLINE');
    return { kind: 'return', expr, line: retTok.line, col: retTok.col };
  }

  private parseFunction(): Stmt | null {
    const defTok = this.advance();
    const nameTok = this.expect('IDENT', 'Expected function name after "define"');
    if (!nameTok) return null;
    if (!this.expect('LPAREN', 'Expected "(" after function name')) return null;

    const params: Param[] = [];
    if (this.peek().kind !== 'RPAREN') {
      do {
        const pTok = this.expect('IDENT', 'Expected parameter name');
        if (!pTok) break;
        let pType: IType = 'int64';
        let explicit = false;
        if (this.match('COLON')) {
          const parsedT = this.parseType();
          if (parsedT) {
            pType = parsedT;
            explicit = true;
          }
        }
        params.push({ name: pTok.lexeme, type: pType, explicit, line: pTok.line, col: pTok.col });
      } while (this.match('COMMA'));
    }

    this.expect('RPAREN', 'Expected ")" after parameter list');
    let returnType: IType = 'void';
    if (this.match('ARROW')) {
      const parsedRet = this.parseType();
      if (parsedRet) returnType = parsedRet;
    }
    this.expect('COLON', 'Expected ":" to begin function body');
    const body = this.parseBlock();

    return {
      kind: 'fn',
      name: nameTok.lexeme,
      params,
      returnType,
      body,
      line: defTok.line,
      col: defTok.col,
    };
  }

  private parseIf(): Stmt | null {
    const ifTok = this.advance();
    const condition = this.parseExpr();
    if (!condition) return null;
    this.expect('COLON', 'Expected ":" after if condition');
    const thenBody = this.parseBlock();

    const elifs: Array<{ condition: Expr; body: Stmt[] }> = [];
    let elseBody: Stmt[] = [];

    this.skipNewlines();
    while (this.peek().kind === 'ELIF' || (this.peek().kind === 'ELSE' && this.peek(1).kind === 'IF')) {
      if (this.match('ELIF')) {
        // consumed elif
      } else {
        this.advance();
        this.advance();
      }
      const cond = this.parseExpr();
      if (!cond) break;
      this.expect('COLON', 'Expected ":" after else if condition');
      elifs.push({ condition: cond, body: this.parseBlock() });
      this.skipNewlines();
    }

    if (this.match('ELSE')) {
      this.expect('COLON', 'Expected ":" after else');
      elseBody = this.parseBlock();
    }

    return { kind: 'if', condition, thenBody, elifs, elseBody, line: ifTok.line, col: ifTok.col };
  }

  private parseWhile(): Stmt | null {
    const wTok = this.advance();
    const condition = this.parseExpr();
    if (!condition) return null;
    this.expect('COLON', 'Expected ":" after while condition');
    const body = this.parseBlock();
    return { kind: 'while', condition, body, line: wTok.line, col: wTok.col };
  }

  private parseFor(): Stmt | null {
    const fTok = this.advance();
    const varTok = this.expect('IDENT', 'Expected loop variable name after "for"');
    if (!varTok) return null;
    if (!this.expect('IN', 'Expected "in" in for loop')) return null;
    const start = this.parseExpr();
    if (!start) return null;
    let inclusive = false;
    if (this.match('DOTDOTEQ')) inclusive = true;
    else if (!this.expect('DOTDOT', 'Expected ".." or "..=" in for range')) return null;
    const end = this.parseExpr();
    if (!end) return null;
    this.expect('COLON', 'Expected ":" after for range');
    const body = this.parseBlock();
    return { kind: 'for', variable: varTok.lexeme, start, end, inclusive, body, line: fTok.line, col: fTok.col };
  }

  private parseExpr(): Expr | null {
    return this.parseOr();
  }

  private parseOr(): Expr | null {
    let left = this.parseAnd();
    while (left && this.peek().kind === 'OR') {
      const op = this.advance();
      const right = this.parseAnd();
      if (!right) return null;
      left = { kind: 'binary', op: 'or', left, right, line: op.line, col: op.col };
    }
    return left;
  }

  private parseAnd(): Expr | null {
    let left = this.parseEquality();
    while (left && this.peek().kind === 'AND') {
      const op = this.advance();
      const right = this.parseEquality();
      if (!right) return null;
      left = { kind: 'binary', op: 'and', left, right, line: op.line, col: op.col };
    }
    return left;
  }

  private parseEquality(): Expr | null {
    let left = this.parseComparison();
    while (left && (this.peek().kind === 'EQEQ' || this.peek().kind === 'NEQ')) {
      const op = this.advance();
      const right = this.parseComparison();
      if (!right) return null;
      left = { kind: 'binary', op: op.lexeme, left, right, line: op.line, col: op.col };
    }
    return left;
  }

  private parseComparison(): Expr | null {
    let left = this.parseAdd();
    while (left && ['LT', 'LTE', 'GT', 'GTE'].includes(this.peek().kind)) {
      const op = this.advance();
      const right = this.parseAdd();
      if (!right) return null;
      left = { kind: 'binary', op: op.lexeme, left, right, line: op.line, col: op.col };
    }
    return left;
  }

  private parseAdd(): Expr | null {
    let left = this.parseMul();
    while (left && (this.peek().kind === 'PLUS' || this.peek().kind === 'MINUS')) {
      const op = this.advance();
      const right = this.parseMul();
      if (!right) return null;
      left = { kind: 'binary', op: op.lexeme, left, right, line: op.line, col: op.col };
    }
    return left;
  }

  private parseMul(): Expr | null {
    let left = this.parseUnary();
    while (left && ['STAR', 'SLASH', 'PERCENT'].includes(this.peek().kind)) {
      const op = this.advance();
      const right = this.parseUnary();
      if (!right) return null;
      left = { kind: 'binary', op: op.lexeme, left, right, line: op.line, col: op.col };
    }
    return left;
  }

  private parseUnary(): Expr | null {
    if (this.peek().kind === 'MINUS') {
      const tok = this.advance();
      const operand = this.parseUnary();
      if (!operand) return null;
      return { kind: 'unary', op: '-', operand, line: tok.line, col: tok.col };
    }
    if (this.peek().kind === 'NOT') {
      const tok = this.advance();
      const operand = this.parseUnary();
      if (!operand) return null;
      return { kind: 'unary', op: 'not', operand, line: tok.line, col: tok.col };
    }
    return this.parsePostfix();
  }

  private parsePostfix(): Expr | null {
    let expr = this.parsePrimary();
    while (expr) {
      if (this.peek().kind === 'DOT') {
        const dotTok = this.advance();
        const memberTok = this.expect('IDENT', 'Expected field or method name after "."');
        if (!memberTok) break;
        if (this.match('LPAREN')) {
          const args: Expr[] = [];
          if (this.peek().kind !== 'RPAREN') {
            do {
              const a = this.parseExpr();
              if (!a) break;
              args.push(a);
            } while (this.match('COMMA'));
          }
          this.expect('RPAREN', 'Expected ")" after method arguments');
          expr = { kind: 'method', target: expr, name: memberTok.lexeme, args, line: dotTok.line, col: dotTok.col };
        } else {
          expr = { kind: 'field', target: expr, field: memberTok.lexeme, line: dotTok.line, col: dotTok.col };
        }
        continue;
      }

      if (this.peek().kind === 'LBRACKET') {
        const brTok = this.advance();
        const index = this.parseExpr();
        if (!index) break;
        this.expect('RBRACKET', 'Expected "]" after index expression');
        expr = { kind: 'index', target: expr, index, line: brTok.line, col: brTok.col };
        continue;
      }

      break;
    }
    return expr;
  }

  private parsePrimary(): Expr | null {
    const tok = this.peek();

    if (tok.kind === 'INT') {
      this.advance();
      return { kind: 'int', value: Number.parseInt(tok.lexeme, 10), line: tok.line, col: tok.col };
    }

    if (tok.kind === 'FLOAT') {
      this.advance();
      return { kind: 'float', value: Number.parseFloat(tok.lexeme), line: tok.line, col: tok.col };
    }

    if (tok.kind === 'BOOL') {
      this.advance();
      return { kind: 'bool', value: tok.lexeme === 'true', line: tok.line, col: tok.col };
    }

    if (tok.kind === 'STRING') {
      this.advance();
      return { kind: 'string', value: tok.lexeme, line: tok.line, col: tok.col };
    }

    if (tok.kind === 'INTERP_STRING') {
      this.advance();
      const parts: Array<{ kind: 'text'; value: string } | { kind: 'expr'; expr: Expr }> = [];
      for (const seg of tok.segments ?? []) {
        if (seg.kind === 'text') {
          parts.push({ kind: 'text', value: seg.value });
        } else {
          const subLex = tokenize(seg.value);
          this.diagnostics.push(...subLex.diagnostics.map((d) => ({ ...d, line: tok.line, col: tok.col })));
          const subParser = new Parser(subLex.tokens);
          const subExpr = subParser.parseExpr();
          this.diagnostics.push(...subParser.diagnostics.map((d) => ({ ...d, line: tok.line, col: tok.col })));
          if (subExpr) parts.push({ kind: 'expr', expr: subExpr });
        }
      }
      return { kind: 'interp', parts, line: tok.line, col: tok.col };
    }

    if (tok.kind === 'LBRACKET') {
      this.advance();
      const items: Expr[] = [];
      if (this.peek().kind !== 'RBRACKET') {
        do {
          const item = this.parseExpr();
          if (!item) break;
          items.push(item);
        } while (this.match('COMMA'));
      }
      this.expect('RBRACKET', 'Expected closing "]" for list literal');
      return { kind: 'list', items, line: tok.line, col: tok.col };
    }

    if (tok.kind === 'IDENT') {
      this.advance();
      if (this.match('LPAREN')) {
        const args: NamedArg[] = [];
        if (this.peek().kind !== 'RPAREN') {
          do {
            if (this.peek().kind === 'IDENT' && this.peek(1).kind === 'COLON') {
              const nameTok = this.advance();
              this.advance(); // ':'
              const val = this.parseExpr();
              if (!val) break;
              args.push({ name: nameTok.lexeme, value: val });
            } else {
              const val = this.parseExpr();
              if (!val) break;
              args.push({ value: val });
            }
          } while (this.match('COMMA'));
        }
        this.expect('RPAREN', 'Expected ")" after call arguments');
        return { kind: 'call', callee: tok.lexeme, args, line: tok.line, col: tok.col };
      }
      return { kind: 'ident', name: tok.lexeme, line: tok.line, col: tok.col };
    }

    if (this.match('LPAREN')) {
      const inner = this.parseExpr();
      this.expect('RPAREN', 'Expected closing ")"');
      return inner;
    }

    this.diagnostics.push({
      severity: 'error',
      phase: 'parser',
      message: `Unexpected token "${tok.lexeme || tok.kind}" in expression.`,
      line: tok.line,
      col: tok.col,
    });
    return null;
  }
}

export function parse(tokens: Token[]): { ast: Program; diagnostics: Diagnostic[] } {
  const parser = new Parser(tokens);
  const ast = parser.parseProgram();
  return { ast, diagnostics: parser.diagnostics };
}
