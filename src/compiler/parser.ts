import { tokenize } from './lexer';
import type { Diagnostic, Expr, IType, Param, Program, Stmt, Token, TokenKind } from './types';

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
      if (stmt) {
        statements.push(stmt);
      } else {
        this.syncToLine();
      }
      this.skipNewlines();
    }
    return { kind: 'program', statements };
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
    if (tok.kind === 'RETURN') return this.parseReturn();
    if (tok.kind === 'IF') return this.parseIf();
    if (tok.kind === 'WHILE') return this.parseWhile();
    if (tok.kind === 'FOR') return this.parseFor();

    // Variable declaration with annotation: name: type = expr
    if (tok.kind === 'IDENT' && this.peek(1).kind === 'COLON') {
      return this.parseTypedVar();
    }

    // Variable assignment: name = expr
    if (tok.kind === 'IDENT' && this.peek(1).kind === 'EQ') {
      const nameTok = this.advance();
      this.advance(); // '='
      const value = this.parseExpr();
      if (!value) return null;
      this.match('NEWLINE');
      return {
        kind: 'var',
        name: nameTok.lexeme,
        value,
        isReassign: false,
        line: nameTok.line,
        col: nameTok.col,
      };
    }

    const expr = this.parseExpr();
    if (!expr) return null;
    this.match('NEWLINE');
    return { kind: 'expr', expr, line: tok.line, col: tok.col };
  }

  private parseTypedVar(): Stmt | null {
    const nameTok = this.advance();
    this.advance(); // ':'
    const typeTok = this.expect('TYPE', 'Expected type name after ":"', 'Supported types: int32, int64, float32, float64, bool, str.');
    if (!typeTok) return null;
    if (!this.expect('EQ', 'Expected "=" after type annotation')) return null;
    const value = this.parseExpr();
    if (!value) return null;
    this.match('NEWLINE');
    return {
      kind: 'var',
      name: nameTok.lexeme,
      annotation: typeTok.lexeme as IType,
      value,
      isReassign: false,
      line: nameTok.line,
      col: nameTok.col,
    };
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
          const tTok = this.expect('TYPE', 'Expected parameter type');
          if (tTok) {
            pType = tTok.lexeme as IType;
            explicit = true;
          }
        }
        params.push({ name: pTok.lexeme, type: pType, explicit, line: pTok.line, col: pTok.col });
      } while (this.match('COMMA'));
    }

    this.expect('RPAREN', 'Expected ")" after parameter list');
    let returnType: IType = 'void';
    if (this.match('ARROW')) {
      const retTypeTok = this.expect('TYPE', 'Expected return type after "->"');
      if (retTypeTok) returnType = retTypeTok.lexeme as IType;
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
        this.advance(); // else
        this.advance(); // if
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

    return {
      kind: 'if',
      condition,
      thenBody,
      elifs,
      elseBody,
      line: ifTok.line,
      col: ifTok.col,
    };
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
    return {
      kind: 'for',
      variable: varTok.lexeme,
      start,
      end,
      inclusive,
      body,
      line: fTok.line,
      col: fTok.col,
    };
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
    return this.parsePrimary();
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
          if (subExpr) {
            parts.push({ kind: 'expr', expr: subExpr });
          }
        }
      }
      return { kind: 'interp', parts, line: tok.line, col: tok.col };
    }

    if (tok.kind === 'IDENT') {
      this.advance();
      if (this.match('LPAREN')) {
        const args: Expr[] = [];
        if (this.peek().kind !== 'RPAREN') {
          do {
            const arg = this.parseExpr();
            if (!arg) break;
            args.push(arg);
          } while (this.match('COMMA'));
        }
        this.expect('RPAREN', 'Expected ")" after function arguments');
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
