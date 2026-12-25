export type IType =
  | 'int32'
  | 'int64'
  | 'float32'
  | 'float64'
  | 'bool'
  | 'str'
  | 'void'
  | 'mem'
  | { kind: 'list'; elem: IType }
  | { kind: 'group'; name: string };

export function typeEquals(a: IType, b: IType): boolean {
  if (typeof a === 'string' && typeof b === 'string') return a === b;
  if (typeof a === 'object' && typeof b === 'object') {
    if (a.kind === 'list' && b.kind === 'list') return typeEquals(a.elem, b.elem);
    if (a.kind === 'group' && b.kind === 'group') return a.name === b.name;
  }
  return false;
}

export function formatType(t: IType): string {
  if (typeof t === 'string') return t;
  if (t.kind === 'list') return `list<${formatType(t.elem)}>`;
  return t.name;
}

export function isIntType(t: IType): boolean {
  return t === 'int32' || t === 'int64';
}

export function isFloatType(t: IType): boolean {
  return t === 'float32' || t === 'float64';
}

export function isNumericType(t: IType): boolean {
  return isIntType(t) || isFloatType(t);
}

export function toLlvmType(t: IType): string {
  if (typeof t === 'string') {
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
      case 'mem':
        return 'ptr';
      case 'void':
        return 'void';
    }
  }
  if (t.kind === 'list') return 'ptr';
  return `%${t.name}`;
}

export function typeByteSize(t: IType): number {
  if (typeof t === 'string') {
    switch (t) {
      case 'int32':
      case 'float32':
        return 4;
      case 'int64':
      case 'float64':
      case 'str':
      case 'mem':
        return 8;
      case 'bool':
        return 1;
      case 'void':
        return 0;
    }
  }
  return 8;
}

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
  | 'REPEAT'
  | 'IN'
  | 'GROUP'
  | 'MEMORY'
  | 'BYTES'
  | 'AS'
  | 'AND'
  | 'OR'
  | 'NOT'
  | 'PLUS'
  | 'MINUS'
  | 'STAR'
  | 'SLASH'
  | 'PERCENT'
  | 'EQ'
  | 'PLUSEQ'
  | 'MINUSEQ'
  | 'STAREQ'
  | 'SLASHEQ'
  | 'EQEQ'
  | 'NEQ'
  | 'LT'
  | 'LTE'
  | 'GT'
  | 'GTE'
  | 'COLON'
  | 'COMMA'
  | 'DOT'
  | 'ARROW'
  | 'DOTDOT'
  | 'DOTDOTEQ'
  | 'LPAREN'
  | 'RPAREN'
  | 'LBRACKET'
  | 'RBRACKET'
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

export interface NamedArg {
  name?: string;
  value: Expr;
}

export type Expr =
  | { kind: 'int'; value: number; line: number; col: number; inferredType?: IType }
  | { kind: 'float'; value: number; line: number; col: number; inferredType?: IType }
  | { kind: 'bool'; value: boolean; line: number; col: number; inferredType?: IType }
  | { kind: 'string'; value: string; line: number; col: number; inferredType?: IType }
  | { kind: 'interp'; parts: Array<{ kind: 'text'; value: string } | { kind: 'expr'; expr: Expr }>; line: number; col: number; inferredType?: IType }
  | { kind: 'ident'; name: string; line: number; col: number; inferredType?: IType }
  | { kind: 'list'; items: Expr[]; line: number; col: number; inferredType?: IType }
  | { kind: 'index'; target: Expr; index: Expr; line: number; col: number; inferredType?: IType }
  | { kind: 'field'; target: Expr; field: string; line: number; col: number; inferredType?: IType }
  | { kind: 'method'; target: Expr; name: string; args: Expr[]; line: number; col: number; inferredType?: IType }
  | { kind: 'unary'; op: '-' | 'not'; operand: Expr; line: number; col: number; inferredType?: IType }
  | { kind: 'binary'; op: string; left: Expr; right: Expr; line: number; col: number; inferredType?: IType }
  | { kind: 'call'; callee: string; args: NamedArg[]; line: number; col: number; inferredType?: IType };

export interface Param {
  name: string;
  type: IType;
  explicit: boolean;
  line: number;
  col: number;
}

export interface GroupField {
  name: string;
  type: IType;
  line: number;
  col: number;
}

export type AssignTarget =
  | { kind: 'ident'; name: string }
  | { kind: 'field'; target: Expr; field: string }
  | { kind: 'index'; target: Expr; index: Expr };

export type Stmt =
  | { kind: 'var'; name: string; annotation?: IType; value: Expr; isReassign: boolean; line: number; col: number }
  | { kind: 'assign'; target: AssignTarget; op: '=' | '+=' | '-=' | '*=' | '/='; value: Expr; line: number; col: number }
  | { kind: 'say'; expr: Expr; line: number; col: number }
  | { kind: 'return'; expr?: Expr; line: number; col: number }
  | { kind: 'fn'; name: string; params: Param[]; returnType: IType; body: Stmt[]; line: number; col: number }
  | { kind: 'group'; name: string; fields: GroupField[]; line: number; col: number }
  | { kind: 'memory'; size: Expr; name: string; body: Stmt[]; line: number; col: number }
  | { kind: 'if'; condition: Expr; thenBody: Stmt[]; elifs: Array<{ condition: Expr; body: Stmt[] }>; elseBody: Stmt[]; line: number; col: number }
  | { kind: 'while'; condition: Expr; body: Stmt[]; line: number; col: number }
  | { kind: 'for'; variable: string; start: Expr; end: Expr; inclusive: boolean; body: Stmt[]; line: number; col: number }
  | { kind: 'repeat'; variable: string; iterable: Expr; body: Stmt[]; line: number; col: number }
  | { kind: 'expr'; expr: Expr; line: number; col: number };

export interface Program {
  kind: 'program';
  statements: Stmt[];
}

export interface SymbolEntry {
  name: string;
  scope: string;
  category: 'variable' | 'param' | 'function' | 'group' | 'memory';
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
