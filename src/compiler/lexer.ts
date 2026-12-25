import type { Diagnostic, InterpSegment, Token, TokenKind } from './types';

const KEYWORDS: Record<string, TokenKind> = {
  say: 'SAY',
  define: 'DEFINE',
  fn: 'DEFINE',
  return: 'RETURN',
  give: 'RETURN',
  if: 'IF',
  else: 'ELSE',
  elif: 'ELIF',
  while: 'WHILE',
  for: 'FOR',
  in: 'IN',
  and: 'AND',
  or: 'OR',
  not: 'NOT',
  true: 'BOOL',
  false: 'BOOL',
  int32: 'TYPE',
  int64: 'TYPE',
  float32: 'TYPE',
  float64: 'TYPE',
  bool: 'TYPE',
  str: 'TYPE',
  void: 'TYPE',
};

function isDigit(ch: string): boolean {
  return ch >= '0' && ch <= '9';
}

function isIdentStart(ch: string): boolean {
  return (ch >= 'a' && ch <= 'z') || (ch >= 'A' && ch <= 'Z') || ch === '_';
}

function isIdentPart(ch: string): boolean {
  return isIdentStart(ch) || isDigit(ch);
}

function parseStringSegments(raw: string): { hasInterp: boolean; segments: InterpSegment[]; unclosedBrace: boolean } {
  const segments: InterpSegment[] = [];
  let hasInterp = false;
  let buf = '';
  let i = 0;

  while (i < raw.length) {
    const ch = raw[i];
    if (ch === '\\' && i + 1 < raw.length) {
      const next = raw[i + 1];
      if (next === 'n') buf += '\n';
      else if (next === 't') buf += '\t';
      else if (next === '"') buf += '"';
      else if (next === '\\') buf += '\\';
      else if (next === '{') buf += '{';
      else if (next === '}') buf += '}';
      else buf += next;
      i += 2;
      continue;
    }

    if (ch === '{') {
      const closeIdx = raw.indexOf('}', i + 1);
      if (closeIdx === -1) {
        return { hasInterp, segments, unclosedBrace: true };
      }
      const exprText = raw.slice(i + 1, closeIdx).trim();
      if (exprText.length > 0) {
        if (buf.length > 0) {
          segments.push({ kind: 'text', value: buf });
          buf = '';
        }
        segments.push({ kind: 'expr', value: exprText });
        hasInterp = true;
        i = closeIdx + 1;
        continue;
      }
    }

    buf += ch;
    i += 1;
  }

  if (buf.length > 0) {
    segments.push({ kind: 'text', value: buf });
  }

  return { hasInterp, segments, unclosedBrace: false };
}

export function tokenize(source: string): { tokens: Token[]; diagnostics: Diagnostic[] } {
  const tokens: Token[] = [];
  const diagnostics: Diagnostic[] = [];
  const lines = source.replace(/\r\n/g, '\n').replace(/\r/g, '\n').split('\n');
  const indentStack: number[] = [0];
  let parenDepth = 0;

  for (let lineIdx = 0; lineIdx < lines.length; lineIdx++) {
    const lineNum = lineIdx + 1;
    const lineText = lines[lineIdx];

    // Check blank or comment-only lines
    let firstNonSpace = 0;
    let indentWidth = 0;
    let mixedTabs = false;

    while (firstNonSpace < lineText.length && (lineText[firstNonSpace] === ' ' || lineText[firstNonSpace] === '\t')) {
      if (lineText[firstNonSpace] === '\t') {
        mixedTabs = true;
        indentWidth += 4;
      } else {
        indentWidth += 1;
      }
      firstNonSpace += 1;
    }

    if (firstNonSpace >= lineText.length || lineText[firstNonSpace] === '#') {
      continue;
    }

    if (mixedTabs) {
      diagnostics.push({
        severity: 'warning',
        phase: 'lexer',
        message: 'Tab character detected in indentation; normalized to 4 spaces.',
        line: lineNum,
        col: 1,
        hint: 'Use 4 spaces per indentation level for consistency.',
      });
    }

    if (parenDepth === 0) {
      const currentIndent = indentStack[indentStack.length - 1];
      if (indentWidth > currentIndent) {
        indentStack.push(indentWidth);
        tokens.push({ kind: 'INDENT', lexeme: '', line: lineNum, col: 1 });
      } else if (indentWidth < currentIndent) {
        while (indentStack.length > 1 && indentWidth < indentStack[indentStack.length - 1]) {
          indentStack.pop();
          tokens.push({ kind: 'DEDENT', lexeme: '', line: lineNum, col: 1 });
        }
        if (indentWidth !== indentStack[indentStack.length - 1]) {
          diagnostics.push({
            severity: 'error',
            phase: 'lexer',
            message: `Inconsistent indentation width (${indentWidth} spaces).`,
            line: lineNum,
            col: 1,
            hint: `Expected indentation to align with ${indentStack[indentStack.length - 1]} spaces.`,
          });
        }
      }
    }

    let i = firstNonSpace;
    while (i < lineText.length) {
      const ch = lineText[i];
      const col = i + 1;

      if (ch === ' ' || ch === '\t') {
        i += 1;
        continue;
      }

      if (ch === '#') {
        break;
      }

      // Numbers
      if (isDigit(ch)) {
        let end = i;
        while (end < lineText.length && isDigit(lineText[end])) end += 1;
        let isFloat = false;
        if (end < lineText.length && lineText[end] === '.' && end + 1 < lineText.length && isDigit(lineText[end + 1])) {
          isFloat = true;
          end += 1;
          while (end < lineText.length && isDigit(lineText[end])) end += 1;
        }
        tokens.push({
          kind: isFloat ? 'FLOAT' : 'INT',
          lexeme: lineText.slice(i, end),
          line: lineNum,
          col,
        });
        i = end;
        continue;
      }

      // Strings
      if (ch === '"') {
        let end = i + 1;
        let closed = false;
        while (end < lineText.length) {
          if (lineText[end] === '\\' && end + 1 < lineText.length) {
            end += 2;
            continue;
          }
          if (lineText[end] === '"') {
            closed = true;
            break;
          }
          end += 1;
        }
        if (!closed) {
          diagnostics.push({
            severity: 'error',
            phase: 'lexer',
            message: 'Unterminated string literal.',
            line: lineNum,
            col,
            hint: 'Add a closing double quote (") before the end of the line.',
          });
          break;
        }
        const inner = lineText.slice(i + 1, end);
        const parsed = parseStringSegments(inner);
        if (parsed.unclosedBrace) {
          diagnostics.push({
            severity: 'error',
            phase: 'lexer',
            message: 'Unclosed "{" inside interpolated string.',
            line: lineNum,
            col,
            hint: 'Close the expression with "}" or escape the brace as "\\{".',
          });
        }
        if (parsed.hasInterp) {
          tokens.push({
            kind: 'INTERP_STRING',
            lexeme: inner,
            line: lineNum,
            col,
            segments: parsed.segments,
          });
        } else {
          const textVal = parsed.segments.map((s) => s.value).join('');
          tokens.push({
            kind: 'STRING',
            lexeme: textVal,
            line: lineNum,
            col,
          });
        }
        i = end + 1;
        continue;
      }

      // Identifiers & keywords
      if (isIdentStart(ch)) {
        let end = i;
        while (end < lineText.length && isIdentPart(lineText[end])) end += 1;
        const word = lineText.slice(i, end);
        const kind = KEYWORDS[word] ?? 'IDENT';
        tokens.push({ kind, lexeme: word, line: lineNum, col });
        i = end;
        continue;
      }

      // Multi-char operators
      const two = lineText.slice(i, i + 2);
      const three = lineText.slice(i, i + 3);
      if (three === '..=') {
        tokens.push({ kind: 'DOTDOTEQ', lexeme: '..=', line: lineNum, col });
        i += 3;
        continue;
      }
      if (two === '..') {
        tokens.push({ kind: 'DOTDOT', lexeme: '..', line: lineNum, col });
        i += 2;
        continue;
      }
      if (two === '->') {
        tokens.push({ kind: 'ARROW', lexeme: '->', line: lineNum, col });
        i += 2;
        continue;
      }
      if (two === '==') {
        tokens.push({ kind: 'EQEQ', lexeme: '==', line: lineNum, col });
        i += 2;
        continue;
      }
      if (two === '!=') {
        tokens.push({ kind: 'NEQ', lexeme: '!=', line: lineNum, col });
        i += 2;
        continue;
      }
      if (two === '<=') {
        tokens.push({ kind: 'LTE', lexeme: '<=', line: lineNum, col });
        i += 2;
        continue;
      }
      if (two === '>=') {
        tokens.push({ kind: 'GTE', lexeme: '>=', line: lineNum, col });
        i += 2;
        continue;
      }

      // Single-char symbols
      const singles: Record<string, TokenKind> = {
        '+': 'PLUS',
        '-': 'MINUS',
        '*': 'STAR',
        '/': 'SLASH',
        '%': 'PERCENT',
        '=': 'EQ',
        '<': 'LT',
        '>': 'GT',
        ':': 'COLON',
        ',': 'COMMA',
        '(': 'LPAREN',
        ')': 'RPAREN',
      };

      const singleKind = singles[ch];
      if (singleKind) {
        if (singleKind === 'LPAREN') parenDepth += 1;
        if (singleKind === 'RPAREN' && parenDepth > 0) parenDepth -= 1;
        tokens.push({ kind: singleKind, lexeme: ch, line: lineNum, col });
        i += 1;
        continue;
      }

      diagnostics.push({
        severity: 'error',
        phase: 'lexer',
        message: `Unexpected character "${ch}".`,
        line: lineNum,
        col,
        hint: ch === ';' ? 'I does not use semicolons.' : ch === '{' || ch === '}' ? 'I uses indentation instead of curly braces.' : undefined,
      });
      i += 1;
    }

    if (parenDepth === 0) {
      tokens.push({ kind: 'NEWLINE', lexeme: '\\n', line: lineNum, col: lineText.length + 1 });
    }
  }

  while (indentStack.length > 1) {
    indentStack.pop();
    tokens.push({ kind: 'DEDENT', lexeme: '', line: lines.length, col: 1 });
  }

  tokens.push({ kind: 'EOF', lexeme: '', line: lines.length, col: 1 });
  return { tokens, diagnostics };
}
