import { useState } from 'react';
import { ChevronDown, ChevronRight } from 'lucide-react';
import type { Expr, Program, Stmt } from '../compiler';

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

function ExprNode({ expr }: { expr: Expr }) {
  switch (expr.kind) {
    case 'int':
      return <TreeNode label="Int" meta={`${expr.value} · ${expr.inferredType ?? 'int64'}`} />;
    case 'float':
      return <TreeNode label="Float" meta={`${expr.value} · ${expr.inferredType ?? 'float64'}`} />;
    case 'bool':
      return <TreeNode label="Bool" meta={`${expr.value} · bool`} />;
    case 'string':
      return <TreeNode label="String" meta={`"${expr.value}" · str`} />;
    case 'ident':
      return <TreeNode label="Ident" meta={`${expr.name} · ${expr.inferredType ?? '?'}`} />;
    case 'interp':
      return (
        <TreeNode label="InterpString" meta="str">
          {expr.parts.map((p, idx) =>
            p.kind === 'text' ? (
              <TreeNode key={idx} label="Text" meta={`"${p.value}"`} />
            ) : (
              <ExprNode key={idx} expr={p.expr} />
            ),
          )}
        </TreeNode>
      );
    case 'unary':
      return (
        <TreeNode label="Unary" meta={`${expr.op} · ${expr.inferredType ?? '?'}`}>
          <ExprNode expr={expr.operand} />
        </TreeNode>
      );
    case 'binary':
      return (
        <TreeNode label="Binary" meta={`${expr.op} · ${expr.inferredType ?? '?'}`}>
          <ExprNode expr={expr.left} />
          <ExprNode expr={expr.right} />
        </TreeNode>
      );
    case 'call':
      return (
        <TreeNode label="Call" meta={`${expr.callee}(${expr.args.length}) · ${expr.inferredType ?? '?'}`}>
          {expr.args.map((a, idx) => (
            <ExprNode key={idx} expr={a} />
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
          meta={`${stmt.name}${stmt.annotation ? `: ${stmt.annotation}` : ''} · line ${stmt.line}`}
        >
          <ExprNode expr={stmt.value} />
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
          meta={`${stmt.name}(${stmt.params.map((p) => `${p.name}: ${p.type}`).join(', ')}) -> ${stmt.returnType}`}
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
