export type IType = 'int32' | 'int64' | 'float32' | 'float64' | 'bool' | 'str' | 'void';

export type TokenKind =
  | 'INT'
  | 'FLOAT'
  | 'STRING'
  | 'INTERP_STRING'
  | 'BOOL'
  | 'IDENT'
  | 'TYPE'
  | 'SAY'
  | 'DEFINE'
  | 'RETURN'
  | 'IF'
  | 'ELSE'
  | 'ELIF'
  | 'WHILE'
  | 'FOR'
  | 'IN'
  | 'AND'
  | 'OR'
  | 'NOT'
  | 'PLUS'
  | 'MINUS'
  | 'STAR'
  | 'SLASH'
  | 'PERCENT'
  | 'EQ'
  | 'EQEQ'
  | 'NEQ'
  | 'LT'
  | 'LTE'
  | 'GT'
  | 'GTE'
  | 'COLON'
  | 'COMMA'
  | 'ARROW'
  | 'DOTDOT'
  | 'DOTDOTEQ'
  | 'LPAREN'
  | 'RPAREN'
  | 'NEWLINE'
  | 'INDENT'
  | 'DEDENT'
  | 'EOF';

export interface InterpSegment {
  kind: 'text' | 'expr';
  value: string;
}

export interface Token {
  kind: TokenKind;
  lexeme: string;
  line: number;
  col: number;
  segments?: InterpSegment[];
}

export interface Diagnostic {
  severity: 'error' | 'warning';
  phase: 'lexer' | 'parser' | 'typecheck' | 'runtime';
  message: string;
  line: number;
  col: number;
  hint?: string;
}

export type Expr =
  | { kind: 'int'; value: number; line: number; col: number; inferredType?: IType }
  | { kind: 'float'; value: number; line: number; col: number; inferredType?: IType }
  | { kind: 'bool'; value: boolean; line: number; col: number; inferredType?: IType }
  | { kind: 'string'; value: string; line: number; col: number; inferredType?: IType }
  | { kind: 'interp'; parts: Array<{ kind: 'text'; value: string } | { kind: 'expr'; expr: Expr }>; line: number; col: number; inferredType?: IType }
  | { kind: 'ident'; name: string; line: number; col: number; inferredType?: IType }
  | { kind: 'unary'; op: '-' | 'not'; operand: Expr; line: number; col: number; inferredType?: IType }
  | { kind: 'binary'; op: string; left: Expr; right: Expr; line: number; col: number; inferredType?: IType }
  | { kind: 'call'; callee: string; args: Expr[]; line: number; col: number; inferredType?: IType };

export interface Param {
  name: string;
  type: IType;
  explicit: boolean;
  line: number;
  col: number;
}

export type Stmt =
  | { kind: 'var'; name: string; annotation?: IType; value: Expr; isReassign: boolean; line: number; col: number }
  | { kind: 'say'; expr: Expr; line: number; col: number }
  | { kind: 'return'; expr?: Expr; line: number; col: number }
  | { kind: 'fn'; name: string; params: Param[]; returnType: IType; body: Stmt[]; line: number; col: number }
  | { kind: 'if'; condition: Expr; thenBody: Stmt[]; elifs: Array<{ condition: Expr; body: Stmt[] }>; elseBody: Stmt[]; line: number; col: number }
  | { kind: 'while'; condition: Expr; body: Stmt[]; line: number; col: number }
  | { kind: 'for'; variable: string; start: Expr; end: Expr; inclusive: boolean; body: Stmt[]; line: number; col: number }
  | { kind: 'expr'; expr: Expr; line: number; col: number };

export interface Program {
  kind: 'program';
  statements: Stmt[];
}

export interface SymbolEntry {
  name: string;
  scope: string;
  category: 'variable' | 'param' | 'function';
  iType: string;
  llvmType: string;
  origin: 'inferred' | 'explicit';
  line: number;
}

export interface CompileResult {
  source: string;
  tokens: Token[];
  ast: Program | null;
  symbols: SymbolEntry[];
  llvmIr: string;
  diagnostics: Diagnostic[];
  ok: boolean;
  stats: {
    tokens: number;
    statements: number;
    irLines: number;
    symbols: number;
  };
}

export interface RunResult {
  output: string[];
  exitCode: number;
  steps: number;
  error?: string;
}

export function toLlvmType(t: IType): string {
  switch (t) {
    case 'int32':
      return 'i32';
    case 'int64':
      return 'i64';
    case 'float32':
      return 'float';
    case 'float64':
      return 'double';
    case 'bool':
      return 'i1';
    case 'str':
      return 'ptr';
    case 'void':
      return 'void';
  }
}
