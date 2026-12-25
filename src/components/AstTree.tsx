import { useState } from 'react';
import { ChevronDown, ChevronRight } from 'lucide-react';
import { formatType, type Expr, type Program, type Stmt } from '../compiler';

interface NodeProps {
  label: string;
  meta?: string;
  children?: React.ReactNode;
  defaultOpen?: boolean;
}

function TreeNode({ label, meta, children, defaultOpen = true }: NodeProps) {
  const [open, setOpen] = useState(defaultOpen);
  const hasChildren = Boolean(children);

  return (
    <div className="font-mono text-[13px] leading-6">
      <div className="flex items-center gap-1.5 py-0.5 hover:bg-slate-50 dark:hover:bg-slate-800/40 rounded px-1.5">
        {hasChildren ? (
          <button
            type="button"
            onClick={() => setOpen((o) => !o)}
            aria-label={open ? `Collapse ${label}` : `Expand ${label}`}
            className="text-slate-400 hover:text-slate-700 dark:hover:text-slate-200 p-0.5 focus-visible:outline-2 focus-visible:outline-blue-600 rounded"
          >
            {open ? <ChevronDown className="w-3.5 h-3.5" /> : <ChevronRight className="w-3.5 h-3.5" />}
          </button>
        ) : (
          <span className="w-4.5 shrink-0" />
        )}
        <span className="text-blue-700 dark:text-blue-400 font-medium">{label}</span>
        {meta && <span className="text-slate-500 dark:text-slate-400 text-xs">{meta}</span>}
      </div>
      {hasChildren && open && <div className="pl-5 border-l border-slate-200 dark:border-slate-800 ml-3">{children}</div>}
    </div>
  );
}

function fmtT(t: Expr['inferredType']): string {
  return t ? formatType(t) : '?';
}

function ExprNode({ expr }: { expr: Expr }) {
  switch (expr.kind) {
    case 'int':
      return <TreeNode label="Int" meta={`${expr.value} · ${fmtT(expr.inferredType)}`} />;
    case 'float':
      return <TreeNode label="Float" meta={`${expr.value} · ${fmtT(expr.inferredType)}`} />;
    case 'bool':
      return <TreeNode label="Bool" meta={`${expr.value} · bool`} />;
    case 'string':
      return <TreeNode label="String" meta={`"${expr.value}" · str`} />;
    case 'ident':
      return <TreeNode label="Ident" meta={`${expr.name} · ${fmtT(expr.inferredType)}`} />;
    case 'list':
      return (
        <TreeNode label="List" meta={`${expr.items.length} item(s) · ${fmtT(expr.inferredType)}`}>
          {expr.items.map((item, idx) => (
            <ExprNode key={idx} expr={item} />
          ))}
        </TreeNode>
      );
    case 'index':
      return (
        <TreeNode label="Index" meta={fmtT(expr.inferredType)}>
          <ExprNode expr={expr.target} />
          <ExprNode expr={expr.index} />
        </TreeNode>
      );
    case 'field':
      return (
        <TreeNode label="Field" meta={`.${expr.field} · ${fmtT(expr.inferredType)}`}>
          <ExprNode expr={expr.target} />
        </TreeNode>
      );
    case 'method':
      return (
        <TreeNode label="MethodCall" meta={`.${expr.name}(${expr.args.length}) · ${fmtT(expr.inferredType)}`}>
          <ExprNode expr={expr.target} />
          {expr.args.map((a, idx) => (
            <ExprNode key={idx} expr={a} />
          ))}
        </TreeNode>
      );
    case 'interp':
      return (
        <TreeNode label="InterpString" meta="str">
          {expr.parts.map((p, idx) =>
            p.kind === 'text' ? <TreeNode key={idx} label="Text" meta={`"${p.value}"`} /> : <ExprNode key={idx} expr={p.expr} />,
          )}
        </TreeNode>
      );
    case 'unary':
      return (
        <TreeNode label="Unary" meta={`${expr.op} · ${fmtT(expr.inferredType)}`}>
          <ExprNode expr={expr.operand} />
        </TreeNode>
      );
    case 'binary':
      return (
        <TreeNode label="Binary" meta={`${expr.op} · ${fmtT(expr.inferredType)}`}>
          <ExprNode expr={expr.left} />
          <ExprNode expr={expr.right} />
        </TreeNode>
      );
    case 'call':
      return (
        <TreeNode label="Call" meta={`${expr.callee}(${expr.args.length}) · ${fmtT(expr.inferredType)}`}>
          {expr.args.map((a, idx) => (
            <TreeNode key={idx} label={a.name ? `Arg(${a.name})` : `Arg[${idx}]`}>
              <ExprNode expr={a.value} />
            </TreeNode>
          ))}
        </TreeNode>
      );
  }
}

function StmtNode({ stmt }: { stmt: Stmt }) {
  switch (stmt.kind) {
    case 'var':
      return (
        <TreeNode
          label={stmt.isReassign ? 'Assign' : 'VarDecl'}
          meta={`${stmt.name}${stmt.annotation ? `: ${formatType(stmt.annotation)}` : ''} · line ${stmt.line}`}
        >
          <ExprNode expr={stmt.value} />
        </TreeNode>
      );
    case 'assign':
      return (
        <TreeNode label="AssignOp" meta={`${stmt.op} · line ${stmt.line}`}>
          <ExprNode expr={stmt.value} />
        </TreeNode>
      );
    case 'group':
      return (
        <TreeNode label="Group" meta={`${stmt.name} (${stmt.fields.length} fields)`}>
          {stmt.fields.map((f) => (
            <TreeNode key={f.name} label="FieldDef" meta={`${f.name}: ${formatType(f.type)}`} />
          ))}
        </TreeNode>
      );
    case 'memory':
      return (
        <TreeNode label="MemoryScope" meta={`as ${stmt.name} (auto-free) · line ${stmt.line}`}>
          <ExprNode expr={stmt.size} />
          {stmt.body.map((s, idx) => (
            <StmtNode key={idx} stmt={s} />
          ))}
        </TreeNode>
      );
    case 'repeat':
      return (
        <TreeNode label="Repeat" meta={`${stmt.variable} in list · line ${stmt.line}`}>
          <ExprNode expr={stmt.iterable} />
          {stmt.body.map((s, idx) => (
            <StmtNode key={idx} stmt={s} />
          ))}
        </TreeNode>
      );
    case 'say':
      return (
        <TreeNode label="Say" meta={`line ${stmt.line}`}>
          <ExprNode expr={stmt.expr} />
        </TreeNode>
      );
    case 'return':
      return (
        <TreeNode label="Return" meta={`line ${stmt.line}`}>
          {stmt.expr && <ExprNode expr={stmt.expr} />}
        </TreeNode>
      );
    case 'fn':
      return (
        <TreeNode
          label="Function"
          meta={`${stmt.name}(${stmt.params.map((p) => `${p.name}: ${formatType(p.type)}`).join(', ')}) -> ${formatType(stmt.returnType)}`}
        >
          {stmt.body.map((s, idx) => (
            <StmtNode key={idx} stmt={s} />
          ))}
        </TreeNode>
      );
    case 'if':
      return (
        <TreeNode label="If" meta={`line ${stmt.line}`}>
          <ExprNode expr={stmt.condition} />
          <TreeNode label="Then">
            {stmt.thenBody.map((s, idx) => (
              <StmtNode key={idx} stmt={s} />
            ))}
          </TreeNode>
          {stmt.elifs.map((el, i) => (
            <TreeNode key={i} label="ElseIf">
              <ExprNode expr={el.condition} />
              {el.body.map((s, idx) => (
                <StmtNode key={idx} stmt={s} />
              ))}
            </TreeNode>
          ))}
          {stmt.elseBody.length > 0 && (
            <TreeNode label="Else">
              {stmt.elseBody.map((s, idx) => (
                <StmtNode key={idx} stmt={s} />
              ))}
            </TreeNode>
          )}
        </TreeNode>
      );
    case 'while':
      return (
        <TreeNode label="While" meta={`line ${stmt.line}`}>
          <ExprNode expr={stmt.condition} />
          {stmt.body.map((s, idx) => (
            <StmtNode key={idx} stmt={s} />
          ))}
        </TreeNode>
      );
    case 'for':
      return (
        <TreeNode label="For" meta={`${stmt.variable} in range${stmt.inclusive ? ' (inclusive)' : ''}`}>
          <ExprNode expr={stmt.start} />
          <ExprNode expr={stmt.end} />
          {stmt.body.map((s, idx) => (
            <StmtNode key={idx} stmt={s} />
          ))}
        </TreeNode>
      );
    case 'expr':
      return (
        <TreeNode label="ExprStmt" meta={`line ${stmt.line}`}>
          <ExprNode expr={stmt.expr} />
        </TreeNode>
      );
  }
}

export function AstTree({ ast }: { ast: Program | null }) {
  if (!ast || ast.statements.length === 0) {
    return (
      <div className="p-6 text-sm text-slate-500 dark:text-slate-400">
        No AST nodes to display yet. Write valid I code and run it to inspect the syntax tree.
      </div>
    );
  }

  return (
    <div className="p-4 overflow-auto code-scroll flex-1 min-h-0">
      <TreeNode label="Program" meta={`${ast.statements.length} top-level statement(s)`}>
        {ast.statements.map((stmt, idx) => (
          <StmtNode key={idx} stmt={stmt} />
        ))}
      </TreeNode>
    </div>
  );
}
