export type HighlightKind = 'plain' | 'comment' | 'keyword' | 'type' | 'string' | 'number' | 'interp' | 'ident' | 'op';

export interface HighlightSegment {
  kind: HighlightKind;
  text: string;
}

const I_KEYWORDS = new Set([
  'say', 'define', 'fn', 'return', 'give', 'if', 'elif', 'else', 'while', 'for', 'repeat', 'in',
  'group', 'memory', 'bytes', 'as', 'and', 'or', 'not', 'true', 'false',
]);
const I_TYPES = new Set(['int32', 'int64', 'float32', 'float64', 'bool', 'str', 'void']);

const LLVM_KEYWORDS = new Set([
  'define', 'declare', 'entry', 'ret', 'alloca', 'store', 'load', 'call', 'br', 'label', 'type',
  'getelementptr', 'inbounds', 'zext', 'add', 'sub', 'mul', 'sdiv', 'srem', 'fadd', 'fsub', 'fmul', 'fdiv', 'frem', 'fneg',
  'icmp', 'fcmp', 'eq', 'ne', 'slt', 'sle', 'sgt', 'sge', 'oeq', 'one', 'olt', 'ole', 'ogt', 'oge',
  'and', 'or', 'xor', 'select', 'trunc', 'sext', 'sitofp', 'fptrunc', 'fpext',
  'private', 'unnamed_addr', 'constant', 'align', 'nocapture', 'readonly', 'to', 'null', 'true', 'false',
]);
const LLVM_TYPES = new Set(['i1', 'i8', 'i32', 'i64', 'float', 'double', 'void', 'ptr']);

const RUST_KEYWORDS = new Set([
  'pub', 'fn', 'struct', 'enum', 'impl', 'match', 'if', 'else', 'let', 'mut', 'for', 'in', 'while', 'loop',
  'return', 'mod', 'use', 'const', 'as', 'ref', 'self', 'Self', 'true', 'false', 'break', 'continue', 'Some', 'None', 'Ok', 'Err',
]);
const RUST_TYPES = new Set([
  'String', 'Vec', 'HashMap', 'Option', 'Result', 'Box', 'usize', 'u8', 'i64', 'f64', 'bool', 'char', 'str', 'Path', 'PathBuf', 'Type', 'Expr', 'Stmt', 'Program', 'Token', 'Diagnostic', 'GroupField', 'AssignTarget', 'NamedArg',
]);

export function highlightLine(line: string, lang: 'i' | 'llvm' | 'rust' | 'toml' | 'markdown' | 'yaml'): HighlightSegment[] {
  if (lang === 'markdown') return [{ kind: 'plain', text: line }];

  if (lang === 'yaml') {
    if (line.trimStart().startsWith('#')) return [{ kind: 'comment', text: line }];
    const colon = line.indexOf(':');
    if (colon !== -1 && !line.trimStart().startsWith('- run')) {
      return [
        { kind: 'keyword', text: line.slice(0, colon) },
        { kind: 'op', text: ':' },
        { kind: 'string', text: line.slice(colon + 1) },
      ];
    }
    return [{ kind: 'plain', text: line }];
  }

  if (lang === 'toml') {
    if (line.trimStart().startsWith('#')) return [{ kind: 'comment', text: line }];
    if (line.trimStart().startsWith('[')) return [{ kind: 'keyword', text: line }];
    const eq = line.indexOf('=');
    if (eq !== -1) {
      return [
        { kind: 'type', text: line.slice(0, eq) },
        { kind: 'op', text: '=' },
        { kind: 'string', text: line.slice(eq + 1) },
      ];
    }
    return [{ kind: 'plain', text: line }];
  }

  const keywords = lang === 'i' ? I_KEYWORDS : lang === 'llvm' ? LLVM_KEYWORDS : RUST_KEYWORDS;
  const types = lang === 'i' ? I_TYPES : lang === 'llvm' ? LLVM_TYPES : RUST_TYPES;
  const commentStart = lang === 'i' ? '#' : lang === 'llvm' ? ';' : '//';

  const out: HighlightSegment[] = [];
  let i = 0;

  while (i < line.length) {
    if (line.startsWith(commentStart, i)) {
      out.push({ kind: 'comment', text: line.slice(i) });
      break;
    }

    const ch = line[i];

    // Rust single-quoted char literals (prevents '"' from starting a string)
    if (lang === 'rust' && ch === "'") {
      let end = i + 1;
      if (line[end] === '\\' && end + 1 < line.length) end += 2;
      else if (end < line.length) end += 1;
      if (line[end] === "'") {
        end += 1;
        out.push({ kind: 'string', text: line.slice(i, end) });
        i = end;
        continue;
      }
    }

    // String literals
    if (ch === '"') {
      let end = i + 1;
      while (end < line.length) {
        if (line[end] === '\\' && end + 1 < line.length) {
          end += 2;
          continue;
        }
        if (line[end] === '"') {
          end += 1;
          break;
        }
        end += 1;
      }
      const str = line.slice(i, end);
      if (lang === 'i' && str.includes('{') && str.includes('}')) {
        let p = 0;
        while (p < str.length) {
          const open = str.indexOf('{', p);
          const close = open !== -1 ? str.indexOf('}', open + 1) : -1;
          if (open === -1 || close === -1) {
            out.push({ kind: 'string', text: str.slice(p) });
            break;
          }
          if (open > p) out.push({ kind: 'string', text: str.slice(p, open) });
          out.push({ kind: 'interp', text: str.slice(open, close + 1) });
          p = close + 1;
        }
      } else {
        out.push({ kind: 'string', text: str });
      }
      i = end;
      continue;
    }

    // LLVM @global / %reg
    if (lang === 'llvm' && (ch === '@' || ch === '%')) {
      let end = i + 1;
      while (end < line.length && /[A-Za-z0-9_.-]/.test(line[end])) end += 1;
      out.push({ kind: ch === '@' ? 'interp' : 'ident', text: line.slice(i, end) });
      i = end;
      continue;
    }

    // Numbers
    if (/[0-9]/.test(ch)) {
      let end = i;
      while (end < line.length && /[0-9.]/.test(line[end])) end += 1;
      out.push({ kind: 'number', text: line.slice(i, end) });
      i = end;
      continue;
    }

    // Words
    if (/[A-Za-z_]/.test(ch)) {
      let end = i;
      while (end < line.length && /[A-Za-z0-9_]/.test(line[end])) end += 1;
      const word = line.slice(i, end);
      if (keywords.has(word)) out.push({ kind: 'keyword', text: word });
      else if (types.has(word)) out.push({ kind: 'type', text: word });
      else out.push({ kind: 'plain', text: word });
      i = end;
      continue;
    }

    out.push({ kind: 'plain', text: ch });
    i += 1;
  }

  return out;
}

export function highlightClass(kind: HighlightKind): string {
  switch (kind) {
    case 'comment':
      return 'text-slate-400 dark:text-slate-500 italic';
    case 'keyword':
      return 'text-blue-700 dark:text-blue-400 font-medium';
    case 'type':
      return 'text-teal-700 dark:text-teal-400';
    case 'string':
      return 'text-emerald-700 dark:text-emerald-400';
    case 'interp':
      return 'text-amber-700 dark:text-amber-400 font-medium';
    case 'number':
      return 'text-indigo-700 dark:text-indigo-300';
    case 'ident':
      return 'text-slate-800 dark:text-slate-200';
    case 'op':
      return 'text-slate-500 dark:text-slate-400';
    default:
      return 'text-slate-900 dark:text-slate-100';
  }
}
