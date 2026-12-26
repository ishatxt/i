use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use crate::ast::{AssignTarget, Diagnostic, Expr, ExprKind, GroupField, InterpPart, Program, Stmt, StmtKind, Type};

struct FnSig {
    params: Vec<Type>,
    return_type: Type,
}

fn is_assignable(target: &Type, value: &Type) -> bool {
    if target == value { return true; }
    if target.is_int() && value.is_int() { return true; }
    if *target == Type::Float64 && (value.is_float() || value.is_int()) { return true; }
    if *target == Type::Float32 && (*value == Type::Float32 || value.is_int()) { return true; }
    if *target == Type::RawPtr && matches!(value, Type::RawPtr | Type::Ptr(_) | Type::Mem | Type::Str) { return true; }
    if matches!(target, Type::Ptr(_)) && *value == Type::RawPtr { return true; }
    false
}

fn promote(a: &Type, b: &Type) -> Type {
    if *a == Type::Float64 || *b == Type::Float64 { return Type::Float64; }
    if *a == Type::Float32 || *b == Type::Float32 { return Type::Float32; }
    if *a == Type::Int64 || *b == Type::Int64 { return Type::Int64; }
    Type::Int32
}

struct Checker {
    fns: HashMap<String, FnSig>,
    groups: HashMap<String, Vec<GroupField>>,
    scopes: Vec<HashMap<String, Type>>,
    current_ret: Type,
    in_fn: bool,
    diags: Vec<Diagnostic>,
}

impl Checker {
    fn lookup(&self, name: &str) -> Option<Type> {
        for scope in self.scopes.iter().rev() {
            if let Some(t) = scope.get(name) {
                return Some(t.clone());
            }
        }
        None
    }

    fn check_expr(&mut self, expr: &Expr) -> Type {
        match &expr.kind {
            ExprKind::Int(_) => Type::Int64,
            ExprKind::Float(_) => Type::Float64,
            ExprKind::Bool(_) => Type::Bool,
            ExprKind::Null => Type::RawPtr,
            ExprKind::Str(_) => Type::Str,
            ExprKind::Interp(parts) => {
                for part in parts {
                    if let InterpPart::Expr(e) = part { self.check_expr(e); }
                }
                Type::Str
            }
            ExprKind::List(items) => {
                if items.is_empty() {
                    return Type::List(Box::new(Type::Int64));
                }
                let mut elem = self.check_expr(&items[0]);
                for item in &items[1..] {
                    let it = self.check_expr(item);
                    if elem.is_numeric() && it.is_numeric() {
                        elem = promote(&elem, &it);
                    } else if elem != it {
                        self.diags.push(Diagnostic::error(
                            item.line,
                            item.col,
                            format!("list element mismatch: expected {}, got {}", elem.display_name(), it.display_name()),
                        ));
                    }
                }
                Type::List(Box::new(elem))
            }
            ExprKind::Index { target, index } => {
                let tt = self.check_expr(target);
                let it = self.check_expr(index);
                if !it.is_int() {
                    self.diags.push(Diagnostic::error(index.line, index.col, "index must be an integer"));
                }
                match tt {
                    Type::Mem | Type::RawPtr => Type::Int64,
                    Type::List(elem) | Type::Ptr(elem) => *elem,
                    other => {
                        self.diags.push(Diagnostic::error(expr.line, expr.col, format!("cannot index type {}", other.display_name())));
                        Type::Int64
                    }
                }
            }
            ExprKind::Field { target, field } => {
                let tt = self.check_expr(target);
                match tt {
                    Type::List(_) if field == "len" => Type::Int64,
                    Type::Group(name) => {
                        let found = self.groups.get(&name).and_then(|fs| fs.iter().find(|f| &f.name == field)).map(|f| f.ty.clone());
                        match found {
                            Some(t) => t,
                            None => {
                                self.diags.push(Diagnostic::error(expr.line, expr.col, format!("group '{name}' has no field '{field}'")));
                                Type::Int64
                            }
                        }
                    }
                    other => {
                        self.diags.push(Diagnostic::error(expr.line, expr.col, format!("type {} has no field '{field}'", other.display_name())));
                        Type::Int64
                    }
                }
            }
            ExprKind::Method { target, name, args } => {
                let tt = self.check_expr(target);
                if let Type::List(elem) = tt {
                    if name == "add" && args.len() == 1 {
                        let at = self.check_expr(&args[0]);
                        if !is_assignable(&elem, &at) {
                            self.diags.push(Diagnostic::error(args[0].line, args[0].col, format!("cannot add {} to list<{}>", at.display_name(), elem.display_name())));
                        }
                        return Type::Void;
                    }
                }
                self.diags.push(Diagnostic::error(expr.line, expr.col, format!("unknown method '{name}()'")));
                Type::Void
            }
            ExprKind::Ident(name) => match self.lookup(name) {
                Some(t) => t,
                None => {
                    self.diags.push(Diagnostic::error(expr.line, expr.col, format!("undefined variable '{name}'")));
                    Type::Int64
                }
            },
            ExprKind::Unary { op, operand } => {
                let t = self.check_expr(operand);
                if op == "-" { t } else { Type::Bool }
            }
            ExprKind::Binary { op, left, right } => {
                let lt = self.check_expr(left);
                let rt = self.check_expr(right);
                match op.as_str() {
                    "and" | "or" | "==" | "!=" | "<" | "<=" | ">" | ">=" => Type::Bool,
                    _ if lt.is_numeric() && rt.is_numeric() => promote(&lt, &rt),
                    _ => {
                        self.diags.push(Diagnostic::error(expr.line, expr.col, format!("operator '{op}' does not support {} and {}", lt.display_name(), rt.display_name())));
                        Type::Int64
                    }
                }
            }
            ExprKind::Call { callee, args } => {
                if let Some(fields) = self.groups.get(callee).cloned() {
                    if fields.len() != args.len() {
                        self.diags.push(Diagnostic::error(expr.line, expr.col, format!("group '{callee}' expects {} field(s), got {}", fields.len(), args.len())));
                    }
                    for (idx, arg) in args.iter().enumerate() {
                        let got = self.check_expr(&arg.value);
                        let expected = match &arg.name {
                            Some(n) => fields.iter().find(|f| &f.name == n),
                            None => fields.get(idx),
                        };
                        match expected {
                            Some(f) if is_assignable(&f.ty, &got) => {}
                            Some(f) => self.diags.push(Diagnostic::error(arg.value.line, arg.value.col, format!("field '{}' expects {}, got {}", f.name, f.ty.display_name(), got.display_name()))),
                            None => self.diags.push(Diagnostic::error(arg.value.line, arg.value.col, format!("unknown field in group '{callee}'"))),
                        }
                    }
                    return Type::Group(callee.clone());
                }
                if callee == "write_file" {
                    if args.len() != 2 {
                        self.diags.push(Diagnostic::error(expr.line, expr.col, format!("write_file() expects 2 arguments (path, text), got {}", args.len())));
                    }
                    for (idx, arg) in args.iter().enumerate() {
                        let got = self.check_expr(&arg.value);
                        if got != Type::Str {
                            let label = if idx == 0 { "path" } else { "text" };
                            self.diags.push(Diagnostic::error(arg.value.line, arg.value.col, format!("write_file() {label} must be str, got {}", got.display_name())));
                        }
                    }
                    return Type::Void;
                }
                if callee == "read_file" {
                    if args.len() != 1 {
                        self.diags.push(Diagnostic::error(expr.line, expr.col, format!("read_file() expects 1 argument (path), got {}", args.len())));
                    }
                    if let Some(arg) = args.first() {
                        let got = self.check_expr(&arg.value);
                        if got != Type::Str {
                            self.diags.push(Diagnostic::error(arg.value.line, arg.value.col, format!("read_file() path must be str, got {}", got.display_name())));
                        }
                    }
                    return Type::Str;
                }
                let sig = self.fns.get(callee).map(|s| (s.params.clone(), s.return_type.clone()));
                match sig {
                    Some((params, ret)) => {
                        if params.len() != args.len() {
                            self.diags.push(Diagnostic::error(expr.line, expr.col, format!("function '{callee}' expects {} argument(s), got {}", params.len(), args.len())));
                        }
                        for (arg, expected) in args.iter().zip(params.iter()) {
                            let got = self.check_expr(&arg.value);
                            if !is_assignable(expected, &got) {
                                self.diags.push(Diagnostic::error(arg.value.line, arg.value.col, format!("argument mismatch: expected {}, got {}", expected.display_name(), got.display_name())));
                            }
                        }
                        ret
                    }
                    None => {
                        self.diags.push(Diagnostic::error(expr.line, expr.col, format!("unknown function or group '{callee}'")));
                        Type::Int64
                    }
                }
            }
            ExprKind::Ask(prompt) => {
                self.check_expr(prompt);
                Type::Str
            }
            ExprKind::AddressOf(target) => {
                let inner = self.check_expr(target);
                if !matches!(target.kind, ExprKind::Ident(_) | ExprKind::Field { .. } | ExprKind::Index { .. } | ExprKind::ValueAt(_)) {
                    self.diags.push(Diagnostic::error(target.line, target.col, "cannot take address of a temporary value"));
                    return Type::RawPtr;
                }
                if inner == Type::Mem {
                    Type::RawPtr
                } else {
                    Type::Ptr(Box::new(inner))
                }
            }
            ExprKind::ValueAt(ptr_expr) => {
                let pt = self.check_expr(ptr_expr);
                match pt {
                    Type::Ptr(inner) => *inner,
                    Type::RawPtr | Type::Mem => Type::Int64,
                    other => {
                        self.diags.push(Diagnostic::error(ptr_expr.line, ptr_expr.col, format!("cannot read 'value at' non-pointer type {}", other.display_name())));
                        Type::Int64
                    }
                }
            }
        }
    }

    fn check_stmt(&mut self, stmt: &Stmt) {
        match &stmt.kind {
            StmtKind::Group { .. } | StmtKind::Use(_) | StmtKind::Link(_) | StmtKind::External { .. } => {}
            StmtKind::Var { name, annotation, value } => {
                let got = self.check_expr(value);
                if let Some(target) = annotation {
                    if !is_assignable(target, &got) {
                        self.diags.push(Diagnostic::error(stmt.line, stmt.col, format!("cannot assign {} to '{name}' declared as {}", got.display_name(), target.display_name())));
                    }
                    self.scopes.last_mut().unwrap().insert(name.clone(), target.clone());
                } else if let Some(existing) = self.lookup(name) {
                    if !is_assignable(&existing, &got) {
                        self.diags.push(Diagnostic::error(stmt.line, stmt.col, format!("cannot reassign '{name}' ({}) with {}", existing.display_name(), got.display_name())));
                    }
                } else {
                    self.scopes.last_mut().unwrap().insert(name.clone(), got);
                }
            }
            StmtKind::Assign { target, op, value } => {
                let rhs = self.check_expr(value);
                let target_ty = match target {
                    AssignTarget::Ident(name) => self.lookup(name).unwrap_or(Type::Int64),
                    AssignTarget::Field { target, field } => {
                        let ot = self.check_expr(target);
                        if let Type::Group(gname) = ot {
                            self.groups.get(&gname).and_then(|fs| fs.iter().find(|f| &f.name == field)).map(|f| f.ty.clone()).unwrap_or(Type::Int64)
                        } else {
                            self.diags.push(Diagnostic::error(stmt.line, stmt.col, format!("cannot assign field '{field}' on {}", ot.display_name())));
                            Type::Int64
                        }
                    }
                    AssignTarget::Index { target, index } => {
                        let ot = self.check_expr(target);
                        self.check_expr(index);
                        match ot {
                            Type::Mem | Type::RawPtr => Type::Int64,
                            Type::List(elem) | Type::Ptr(elem) => *elem,
                            _ => Type::Int64,
                        }
                    }
                    AssignTarget::ValueAt(ptr_expr) => {
                        let pt = self.check_expr(ptr_expr);
                        match pt {
                            Type::Ptr(inner) => *inner,
                            Type::RawPtr | Type::Mem => Type::Int64,
                            other => {
                                self.diags.push(Diagnostic::error(ptr_expr.line, ptr_expr.col, format!("cannot assign 'value at' non-pointer type {}", other.display_name())));
                                Type::Int64
                            }
                        }
                    }
                };
                if op != "=" && (!target_ty.is_numeric() || !rhs.is_numeric()) {
                    self.diags.push(Diagnostic::error(stmt.line, stmt.col, format!("compound operator '{op}' requires numeric types")));
                } else if !is_assignable(&target_ty, &rhs) {
                    self.diags.push(Diagnostic::error(stmt.line, stmt.col, format!("cannot assign {} to {}", rhs.display_name(), target_ty.display_name())));
                }
            }
            StmtKind::Memory { size, name, body } => {
                let st = self.check_expr(size);
                if !st.is_int() {
                    self.diags.push(Diagnostic::error(size.line, size.col, "memory size must be an integer"));
                }
                let mut scope = HashMap::new();
                scope.insert(name.clone(), Type::Mem);
                self.scopes.push(scope);
                for s in body { self.check_stmt(s); }
                self.scopes.pop();
            }
            StmtKind::Repeat { variable, iterable, body } => {
                let it = self.check_expr(iterable);
                let elem = match it {
                    Type::List(e) => *e,
                    other => {
                        self.diags.push(Diagnostic::error(iterable.line, iterable.col, format!("repeat requires a list, got {}", other.display_name())));
                        Type::Int64
                    }
                };
                let mut scope = HashMap::new();
                scope.insert(variable.clone(), elem);
                self.scopes.push(scope);
                for s in body { self.check_stmt(s); }
                self.scopes.pop();
            }
            StmtKind::Say(e) | StmtKind::Expr(e) => { self.check_expr(e); }
            StmtKind::Return(opt) => match opt {
                None if self.current_ret != Type::Void => self.diags.push(Diagnostic::error(stmt.line, stmt.col, "missing return value")),
                Some(e) if self.in_fn => {
                    let got = self.check_expr(e);
                    if !is_assignable(&self.current_ret, &got) {
                        self.diags.push(Diagnostic::error(stmt.line, stmt.col, format!("return mismatch: expected {}, got {}", self.current_ret.display_name(), got.display_name())));
                    }
                }
                _ => {}
            },
            StmtKind::Fn { params, return_type, body, .. } => {
                let prev_ret = self.current_ret.clone();
                let prev_fn = self.in_fn;
                self.current_ret = return_type.clone();
                self.in_fn = true;
                let mut scope = HashMap::new();
                for p in params { scope.insert(p.name.clone(), p.ty.clone()); }
                self.scopes.push(scope);
                for s in body { self.check_stmt(s); }
                self.scopes.pop();
                self.current_ret = prev_ret;
                self.in_fn = prev_fn;
            }
            StmtKind::If { condition, then_body, elifs, else_body } => {
                self.check_expr(condition);
                for s in then_body { self.check_stmt(s); }
                for (c, b) in elifs {
                    self.check_expr(c);
                    for s in b { self.check_stmt(s); }
                }
                for s in else_body { self.check_stmt(s); }
            }
            StmtKind::While { condition, body } => {
                self.check_expr(condition);
                for s in body { self.check_stmt(s); }
            }
            StmtKind::For { variable, start, end, body, .. } => {
                self.check_expr(start);
                self.check_expr(end);
                let mut scope = HashMap::new();
                scope.insert(variable.clone(), Type::Int64);
                self.scopes.push(scope);
                for s in body { self.check_stmt(s); }
                self.scopes.pop();
            }
        }
    }
}

pub fn check(program: &Program) -> Result<(), Vec<Diagnostic>> {
    let mut checker = Checker {
        fns: HashMap::new(),
        groups: HashMap::new(),
        scopes: vec![HashMap::new()],
        current_ret: Type::Void,
        in_fn: false,
        diags: Vec::new(),
    };

    for stmt in &program.statements {
        match &stmt.kind {
            StmtKind::Group { name, fields } => { checker.groups.insert(name.clone(), fields.clone()); }
            StmtKind::Fn { name, params, return_type, .. }
            | StmtKind::External { name, params, return_type } => {
                checker.fns.insert(name.clone(), FnSig { params: params.iter().map(|p| p.ty.clone()).collect(), return_type: return_type.clone() });
            }
            _ => {}
        }
    }

    for stmt in &program.statements { checker.check_stmt(stmt); }
    if checker.diags.is_empty() { Ok(()) } else { Err(checker.diags) }
}

struct Slot {
    ptr: String,
    ty: Type,
}

struct Emitter {
    type_defs: Vec<String>,
    globals: Vec<String>,
    functions: Vec<String>,
    body: Vec<String>,
    scopes: Vec<HashMap<String, Slot>>,
    mem_cleanup: Vec<String>,
    groups: HashMap<String, Vec<GroupField>>,
    fn_sigs: HashMap<String, (Vec<Type>, Type)>,
    current_ret: Type,
    in_main: bool,
    str_id: usize,
    reg_id: usize,
    lbl_id: usize,
    terminated: bool,
    uses_list: bool,
    uses_malloc: bool,
    uses_memory: bool,
    uses_ask: bool,
    uses_file_io: bool,
}

fn escape_llvm(s: &str) -> (String, usize) {
    let mut out = String::new();
    let mut len = 0;
    for b in s.bytes() {
        match b {
            b'\n' => { out.push_str("\\0A"); len += 1; }
            b'\t' => { out.push_str("\\09"); len += 1; }
            b'"'  => { out.push_str("\\22"); len += 1; }
            b'\\' => { out.push_str("\\5C"); len += 1; }
            32..=126 => { out.push(b as char); len += 1; }
            other => { let _ = write!(out, "\\{other:02X}"); len += 1; }
        }
    }
    out.push_str("\\00");
    (out, len + 1)
}

impl Emitter {
    fn next_reg(&mut self) -> String {
        let r = format!("%t{}", self.reg_id);
        self.reg_id += 1;
        r
    }

    fn next_lbl(&mut self, prefix: &str) -> String {
        let l = format!("{prefix}.{}", self.lbl_id);
        self.lbl_id += 1;
        l
    }

    fn intern(&mut self, text: &str, prefix: &str) -> String {
        let name = format!("@{prefix}.{}", self.str_id);
        self.str_id += 1;
        let (escaped, len) = escape_llvm(text);
        self.globals.push(format!("{name} = private unnamed_addr constant [{len} x i8] c\"{escaped}\", align 1"));
        name
    }

    fn lookup(&self, name: &str) -> Option<(String, Type)> {
        for s in self.scopes.iter().rev() {
            if let Some(slot) = s.get(name) {
                return Some((slot.ptr.clone(), slot.ty.clone()));
            }
        }
        None
    }

    fn coerce(&mut self, reg: String, from: &Type, to: &Type) -> String {
        if from == to { return reg; }
        let r = self.next_reg();
        let line = match (from, to) {
            (Type::Int64, Type::Int32) => format!("{r} = trunc i64 {reg} to i32"),
            (Type::Int32, Type::Int64) => format!("{r} = sext i32 {reg} to i64"),
            (f, t) if f.is_int() && t.is_float() => format!("{r} = sitofp {} {reg} to {}", f.llvm_name(), t.llvm_name()),
            (Type::Float64, Type::Float32) => format!("{r} = fptrunc double {reg} to float"),
            (Type::Float32, Type::Float64) => format!("{r} = fpext float {reg} to double"),
            _ => return reg,
        };
        self.body.push(format!("  {line}"));
        r
    }

    fn emit_list_add(&mut self, list_ptr: &str, elem_ty: &Type, val_reg: String, val_ty: &Type) {
        self.uses_list = true;
        self.uses_malloc = true;
        let elem_llvm = elem_ty.llvm_name();
        let elem_size = elem_ty.byte_size();
        let cv = self.coerce(val_reg, val_ty, elem_ty);

        let data_pp = self.next_reg();
        let len_p = self.next_reg();
        let cap_p = self.next_reg();
        self.body.push(format!("  {data_pp} = getelementptr inbounds %IList, ptr {list_ptr}, i32 0, i32 0"));
        self.body.push(format!("  {len_p} = getelementptr inbounds %IList, ptr {list_ptr}, i32 0, i32 1"));
        self.body.push(format!("  {cap_p} = getelementptr inbounds %IList, ptr {list_ptr}, i32 0, i32 2"));

        let len = self.next_reg();
        let cap = self.next_reg();
        let need_grow = self.next_reg();
        self.body.push(format!("  {len} = load i64, ptr {len_p}"));
        self.body.push(format!("  {cap} = load i64, ptr {cap_p}"));
        self.body.push(format!("  {need_grow} = icmp sge i64 {len}, {cap}"));

        let grow_lbl = self.next_lbl("list.grow");
        let store_lbl = self.next_lbl("list.store");
        self.body.push(format!("  br i1 {need_grow}, label %{grow_lbl}, label %{store_lbl}"));

        self.body.push(format!("{grow_lbl}:"));
        let is_zero = self.next_reg();
        let doubled = self.next_reg();
        let new_cap = self.next_reg();
        let new_bytes = self.next_reg();
        let old_data = self.next_reg();
        let new_data = self.next_reg();
        self.body.push(format!("  {is_zero} = icmp eq i64 {cap}, 0"));
        self.body.push(format!("  {doubled} = mul i64 {cap}, 2"));
        self.body.push(format!("  {new_cap} = select i1 {is_zero}, i64 4, i64 {doubled}"));
        self.body.push(format!("  {new_bytes} = mul i64 {new_cap}, {elem_size}"));
        self.body.push(format!("  {old_data} = load ptr, ptr {data_pp}"));
        self.body.push(format!("  {new_data} = call ptr @realloc(ptr {old_data}, i64 {new_bytes})"));
        self.body.push(format!("  store ptr {new_data}, ptr {data_pp}"));
        self.body.push(format!("  store i64 {new_cap}, ptr {cap_p}"));
        self.body.push(format!("  br label %{store_lbl}"));

        self.body.push(format!("{store_lbl}:"));
        let cur_data = self.next_reg();
        let slot_ptr = self.next_reg();
        let next_len = self.next_reg();
        self.body.push(format!("  {cur_data} = load ptr, ptr {data_pp}"));
        self.body.push(format!("  {slot_ptr} = getelementptr inbounds {elem_llvm}, ptr {cur_data}, i64 {len}"));
        self.body.push(format!("  store {elem_llvm} {cv}, ptr {slot_ptr}"));
        self.body.push(format!("  {next_len} = add i64 {len}, 1"));
        self.body.push(format!("  store i64 {next_len}, ptr {len_p}"));
    }

    fn emit_expr_ptr(&mut self, expr: &Expr) -> Option<(String, Type, bool)> {
        match &expr.kind {
            ExprKind::Ident(name) => self.lookup(name).map(|(p, t)| (p, t, false)),
            ExprKind::Field { target, field } => {
                let (base_ptr, base_ty, _) = self.emit_expr_ptr(target)?;
                if let Type::Group(gname) = base_ty {
                    let fields = self.groups.get(&gname)?.clone();
                    let (idx, f) = fields.iter().enumerate().find(|(_, f)| &f.name == field)?;
                    let gep = self.next_reg();
                    self.body.push(format!("  {gep} = getelementptr inbounds %{gname}, ptr {base_ptr}, i32 0, i32 {idx}"));
                    return Some((gep, f.ty.clone(), false));
                }
                None
            }
            ExprKind::ValueAt(ptr_expr) => {
                let (p_reg, pt) = self.emit_expr(ptr_expr);
                match pt {
                    Type::Ptr(inner) => Some((p_reg, *inner, false)),
                    Type::RawPtr | Type::Mem => Some((p_reg, Type::Int64, true)),
                    _ => None,
                }
            }
            ExprKind::Index { target, index } => {
                let (iv, it) = self.emit_expr(index);
                let idx64 = self.coerce(iv, &it, &Type::Int64);
                let (base_ptr, base_ty, _) = self.emit_expr_ptr(target)?;
                match base_ty {
                    Type::Mem | Type::RawPtr => {
                        let raw_ptr = self.next_reg();
                        let gep = self.next_reg();
                        self.body.push(format!("  {raw_ptr} = load ptr, ptr {base_ptr}"));
                        self.body.push(format!("  {gep} = getelementptr inbounds i8, ptr {raw_ptr}, i64 {idx64}"));
                        Some((gep, Type::Int64, true))
                    }
                    Type::Ptr(elem) => {
                        let raw_ptr = self.next_reg();
                        let gep = self.next_reg();
                        self.body.push(format!("  {raw_ptr} = load ptr, ptr {base_ptr}"));
                        self.body.push(format!("  {gep} = getelementptr inbounds {}, ptr {raw_ptr}, i64 {idx64}", elem.llvm_name()));
                        Some((gep, *elem, false))
                    }
                    Type::List(elem) => {
                        let list_ptr = self.next_reg();
                        let data_pp = self.next_reg();
                        let data = self.next_reg();
                        let gep = self.next_reg();
                        self.body.push(format!("  {list_ptr} = load ptr, ptr {base_ptr}"));
                        self.body.push(format!("  {data_pp} = getelementptr inbounds %IList, ptr {list_ptr}, i32 0, i32 0"));
                        self.body.push(format!("  {data} = load ptr, ptr {data_pp}"));
                        self.body.push(format!("  {gep} = getelementptr inbounds {}, ptr {data}, i64 {idx64}", elem.llvm_name()));
                        Some((gep, *elem, false))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn infer_list_elem(&self, items: &[Expr]) -> Type {
        let Some(first) = items.first() else { return Type::Int64; };
        match &first.kind {
            ExprKind::Float(_) => Type::Float64,
            ExprKind::Bool(_) => Type::Bool,
            ExprKind::Str(_) | ExprKind::Interp(_) => Type::Str,
            ExprKind::Ident(n) => self.lookup(n).map(|(_, t)| t).unwrap_or(Type::Int64),
            ExprKind::Call { callee, .. } if self.groups.contains_key(callee) => Type::Group(callee.clone()),
            _ => Type::Int64,
        }
    }

    fn emit_expr(&mut self, expr: &Expr) -> (String, Type) {
        match &expr.kind {
            ExprKind::Int(v) => (v.to_string(), Type::Int64),
            ExprKind::Float(v) => {
                let s = format!("{v}");
                let lit = if s.contains('.') {
                    s
                } else if let Some(idx) = s.find('e') {
                    format!("{}.0{}", &s[..idx], &s[idx..])
                } else {
                    format!("{s}.0")
                };
                (lit, Type::Float64)
            }
            ExprKind::Bool(b) => (if *b { "1" } else { "0" }.to_string(), Type::Bool),
            ExprKind::Null => ("null".to_string(), Type::RawPtr),
            ExprKind::Str(s) => (self.intern(s, ".str"), Type::Str),
            ExprKind::Interp(_) => (self.intern("<interp>", ".str"), Type::Str),
            ExprKind::List(items) => {
                self.uses_list = true;
                self.uses_malloc = true;
                let elem_ty = self.infer_list_elem(items);
                let init_cap = items.len().max(4) as i64;
                let elem_size = elem_ty.byte_size();
                let header = self.next_reg();
                let data = self.next_reg();
                let f0 = self.next_reg();
                let f1 = self.next_reg();
                let f2 = self.next_reg();
                self.body.push(format!("  {header} = call ptr @malloc(i64 24)"));
                self.body.push(format!("  {data} = call ptr @malloc(i64 {})", init_cap * elem_size));
                self.body.push(format!("  {f0} = getelementptr inbounds %IList, ptr {header}, i32 0, i32 0"));
                self.body.push(format!("  store ptr {data}, ptr {f0}"));
                self.body.push(format!("  {f1} = getelementptr inbounds %IList, ptr {header}, i32 0, i32 1"));
                self.body.push(format!("  store i64 0, ptr {f1}"));
                self.body.push(format!("  {f2} = getelementptr inbounds %IList, ptr {header}, i32 0, i32 2"));
                self.body.push(format!("  store i64 {init_cap}, ptr {f2}"));
                for item in items {
                    let (vr, vt) = self.emit_expr(item);
                    self.emit_list_add(&header, &elem_ty, vr, &vt);
                }
                (header, Type::List(Box::new(elem_ty)))
            }
            ExprKind::Index { .. } => {
                let Some((ptr, ty, is_byte)) = self.emit_expr_ptr(expr) else {
                    return ("0".to_string(), Type::Int64);
                };
                if is_byte {
                    let raw = self.next_reg();
                    let ext = self.next_reg();
                    self.body.push(format!("  {raw} = load i8, ptr {ptr}"));
                    self.body.push(format!("  {ext} = zext i8 {raw} to i64"));
                    return (ext, Type::Int64);
                }
                let r = self.next_reg();
                self.body.push(format!("  {r} = load {}, ptr {ptr}", ty.llvm_name()));
                (r, ty)
            }
            ExprKind::Field { target, field } => {
                if field == "len" {
                    if let Some((bp, Type::List(_), _)) = self.emit_expr_ptr(target) {
                        self.uses_list = true;
                        let list_ptr = self.next_reg();
                        let len_p = self.next_reg();
                        let len = self.next_reg();
                        self.body.push(format!("  {list_ptr} = load ptr, ptr {bp}"));
                        self.body.push(format!("  {len_p} = getelementptr inbounds %IList, ptr {list_ptr}, i32 0, i32 1"));
                        self.body.push(format!("  {len} = load i64, ptr {len_p}"));
                        return (len, Type::Int64);
                    }
                }
                let Some((ptr, ty, _)) = self.emit_expr_ptr(expr) else {
                    return ("0".to_string(), Type::Int64);
                };
                let r = self.next_reg();
                self.body.push(format!("  {r} = load {}, ptr {ptr}", ty.llvm_name()));
                (r, ty)
            }
            ExprKind::Method { target, name, args } => {
                if name == "add" && args.len() == 1 {
                    if let Some((bp, Type::List(elem), _)) = self.emit_expr_ptr(target) {
                        let list_ptr = self.next_reg();
                        self.body.push(format!("  {list_ptr} = load ptr, ptr {bp}"));
                        let (vr, vt) = self.emit_expr(&args[0]);
                        self.emit_list_add(&list_ptr, &elem, vr, &vt);
                    }
                }
                (String::new(), Type::Void)
            }
            ExprKind::Ident(name) => {
                let Some((ptr, ty)) = self.lookup(name) else {
                    return ("0".to_string(), Type::Int64);
                };
                let r = self.next_reg();
                self.body.push(format!("  {r} = load {}, ptr {ptr}", ty.llvm_name()));
                (r, ty)
            }
            ExprKind::Unary { op, operand } => {
                let (v, ty) = self.emit_expr(operand);
                let r = self.next_reg();
                if op == "-" {
                    if ty.is_float() { self.body.push(format!("  {r} = fneg {} {v}", ty.llvm_name())); }
                    else { self.body.push(format!("  {r} = sub {} 0, {v}", ty.llvm_name())); }
                    (r, ty)
                } else {
                    self.body.push(format!("  {r} = xor i1 {v}, true"));
                    (r, Type::Bool)
                }
            }
            ExprKind::Binary { op, left, right } => {
                let (lr, lt) = self.emit_expr(left);
                let (rr, rt) = self.emit_expr(right);
                if op == "and" || op == "or" {
                    let r = self.next_reg();
                    self.body.push(format!("  {r} = {op} i1 {lr}, {rr}"));
                    return (r, Type::Bool);
                }
                let ty = if lt == Type::Float64 || rt == Type::Float64 { Type::Float64 }
                else if lt == Type::Float32 || rt == Type::Float32 { Type::Float32 }
                else if lt == Type::Int32 && rt == Type::Int32 { Type::Int32 }
                else { Type::Int64 };
                let lv = self.coerce(lr, &lt, &ty);
                let rv = self.coerce(rr, &rt, &ty);
                let r = self.next_reg();
                if matches!(op.as_str(), "==" | "!=" | "<" | "<=" | ">" | ">=") {
                    let pred = match (ty.is_float(), op.as_str()) {
                        (true, "==") => "fcmp oeq", (true, "!=") => "fcmp one",
                        (true, "<") => "fcmp olt",  (true, "<=") => "fcmp ole",
                        (true, ">") => "fcmp ogt",  (true, ">=") => "fcmp oge",
                        (false, "==") => "icmp eq", (false, "!=") => "icmp ne",
                        (false, "<") => "icmp slt", (false, "<=") => "icmp sle",
                        (false, ">") => "icmp sgt", _ => "icmp sge",
                    };
                    self.body.push(format!("  {r} = {pred} {} {lv}, {rv}", ty.llvm_name()));
                    return (r, Type::Bool);
                }
                let instr = match (ty.is_float(), op.as_str()) {
                    (true, "+") => "fadd", (true, "-") => "fsub", (true, "*") => "fmul", (true, "/") => "fdiv", (true, "%") => "frem",
                    (false, "+") => "add", (false, "-") => "sub", (false, "*") => "mul", (false, "/") => "sdiv", _ => "srem",
                };
                self.body.push(format!("  {r} = {instr} {} {lv}, {rv}", ty.llvm_name()));
                (r, ty)
            }
            ExprKind::Call { callee, args } => {
                if let Some(fields) = self.groups.get(callee).cloned() {
                    let tmp = self.next_reg();
                    self.body.push(format!("  {tmp} = alloca %{callee}"));
                    for (idx, f) in fields.iter().enumerate() {
                        let arg = args.iter().find(|a| a.name.as_deref() == Some(f.name.as_str())).or_else(|| args.get(idx));
                        if let Some(a) = arg {
                            let (vr, vt) = self.emit_expr(&a.value);
                            let cv = self.coerce(vr, &vt, &f.ty);
                            let gep = self.next_reg();
                            self.body.push(format!("  {gep} = getelementptr inbounds %{callee}, ptr {tmp}, i32 0, i32 {idx}"));
                            self.body.push(format!("  store {} {cv}, ptr {gep}", f.ty.llvm_name()));
                        }
                    }
                    let loaded = self.next_reg();
                    self.body.push(format!("  {loaded} = load %{callee}, ptr {tmp}"));
                    return (loaded, Type::Group(callee.clone()));
                }
                if callee == "write_file" {
                    return self.emit_write_file(args);
                }
                if callee == "read_file" {
                    return self.emit_read_file(args);
                }
                let (params, ret) = self.fn_sigs.get(callee).cloned().unwrap_or((vec![], Type::Void));
                let mut rendered = Vec::new();
                for (i, arg) in args.iter().enumerate() {
                    let (v, ty) = self.emit_expr(&arg.value);
                    let target = params.get(i).cloned().unwrap_or_else(|| ty.clone());
                    let coerced = self.coerce(v, &ty, &target);
                    rendered.push(format!("{} {coerced}", target.llvm_name()));
                }
                if ret == Type::Void {
                    self.body.push(format!("  call void @{callee}({})", rendered.join(", ")));
                    (String::new(), Type::Void)
                } else {
                    let r = self.next_reg();
                    self.body.push(format!("  {r} = call {} @{callee}({})", ret.llvm_name(), rendered.join(", ")));
                    (r, ret)
                }
            }
            ExprKind::Ask(prompt) => self.emit_ask(prompt),
            ExprKind::AddressOf(target) => {
                let Some((ptr, ty, is_byte)) = self.emit_expr_ptr(target) else {
                    return ("null".to_string(), Type::RawPtr);
                };
                if is_byte || ty == Type::Mem {
                    (ptr, Type::RawPtr)
                } else {
                    (ptr, Type::Ptr(Box::new(ty)))
                }
            }
            ExprKind::ValueAt(ptr_expr) => {
                let (p_reg, pt) = self.emit_expr(ptr_expr);
                match pt {
                    Type::Ptr(inner) => {
                        let r = self.next_reg();
                        self.body.push(format!("  {r} = load {}, ptr {p_reg}", inner.llvm_name()));
                        (r, *inner)
                    }
                    Type::RawPtr | Type::Mem => {
                        let raw = self.next_reg();
                        let ext = self.next_reg();
                        self.body.push(format!("  {raw} = load i8, ptr {p_reg}"));
                        self.body.push(format!("  {ext} = zext i8 {raw} to i64"));
                        (ext, Type::Int64)
                    }
                    _ => ("0".to_string(), Type::Int64),
                }
            }
        }
    }

    fn emit_ask(&mut self, prompt: &Expr) -> (String, Type) {
        self.uses_ask = true;
        self.uses_malloc = true;

        self.emit_printf(prompt, false);
        let _fl = self.next_reg();
        self.body.push(format!("  {_fl} = call i32 @fflush(ptr null)"));

        let buf = self.next_reg();
        self.body.push(format!("  {buf} = call ptr @malloc(i64 1024)"));
        self.body.push(format!("  store i8 0, ptr {buf}"));

        let stdin_ptr = self.next_reg();
        let res_ptr = self.next_reg();
        let is_null = self.next_reg();
        let len_slot = self.next_reg();
        self.body.push(format!("  {stdin_ptr} = load ptr, ptr @stdin"));
        self.body.push(format!("  {res_ptr} = call ptr @fgets(ptr {buf}, i32 1024, ptr {stdin_ptr})"));
        self.body.push(format!("  {is_null} = icmp eq ptr {res_ptr}, null"));
        self.body.push(format!("  {len_slot} = alloca i64"));
        self.body.push(format!("  store i64 0, ptr {len_slot}"));

        let have_lbl = self.next_lbl("ask.have");
        let trim_cond = self.next_lbl("ask.trim.cond");
        let trim_check = self.next_lbl("ask.trim.check");
        let trim_body = self.next_lbl("ask.trim.body");
        let trim_end = self.next_lbl("ask.end");

        self.body.push(format!("  br i1 {is_null}, label %{trim_end}, label %{have_lbl}"));

        self.body.push(format!("{have_lbl}:"));
        let raw_len = self.next_reg();
        self.body.push(format!("  {raw_len} = call i64 @strlen(ptr {buf})"));
        self.body.push(format!("  store i64 {raw_len}, ptr {len_slot}"));
        self.body.push(format!("  br label %{trim_cond}"));

        self.body.push(format!("{trim_cond}:"));
        let cur_len = self.next_reg();
        let has_chars = self.next_reg();
        self.body.push(format!("  {cur_len} = load i64, ptr {len_slot}"));
        self.body.push(format!("  {has_chars} = icmp sgt i64 {cur_len}, 0"));
        self.body.push(format!("  br i1 {has_chars}, label %{trim_check}, label %{trim_end}"));

        self.body.push(format!("{trim_check}:"));
        let prev_idx = self.next_reg();
        let ch_ptr = self.next_reg();
        let ch = self.next_reg();
        let is_nl = self.next_reg();
        let is_cr = self.next_reg();
        let is_eol = self.next_reg();
        self.body.push(format!("  {prev_idx} = sub i64 {cur_len}, 1"));
        self.body.push(format!("  {ch_ptr} = getelementptr inbounds i8, ptr {buf}, i64 {prev_idx}"));
        self.body.push(format!("  {ch} = load i8, ptr {ch_ptr}"));
        self.body.push(format!("  {is_nl} = icmp eq i8 {ch}, 10"));
        self.body.push(format!("  {is_cr} = icmp eq i8 {ch}, 13"));
        self.body.push(format!("  {is_eol} = or i1 {is_nl}, {is_cr}"));
        self.body.push(format!("  br i1 {is_eol}, label %{trim_body}, label %{trim_end}"));

        self.body.push(format!("{trim_body}:"));
        self.body.push(format!("  store i8 0, ptr {ch_ptr}"));
        self.body.push(format!("  store i64 {prev_idx}, ptr {len_slot}"));
        self.body.push(format!("  br label %{trim_cond}"));

        self.body.push(format!("{trim_end}:"));
        (buf, Type::Str)
    }

    fn emit_write_file(&mut self, args: &[crate::ast::NamedArg]) -> (String, Type) {
        self.uses_file_io = true;
        let (path_reg, _) = self.emit_expr(&args[0].value);
        let (text_reg, _) = self.emit_expr(&args[1].value);
        let mode = self.intern("w", ".mode_w");

        let fp = self.next_reg();
        let is_null = self.next_reg();
        self.body.push(format!("  {fp} = call ptr @fopen(ptr {path_reg}, ptr {mode})"));
        self.body.push(format!("  {is_null} = icmp eq ptr {fp}, null"));

        let err_lbl = self.next_lbl("write.err");
        let ok_lbl = self.next_lbl("write.ok");
        self.body.push(format!("  br i1 {is_null}, label %{err_lbl}, label %{ok_lbl}"));

        self.body.push(format!("{err_lbl}:"));
        let err_fmt = self.intern("error: could not open file '%s' for writing\n", ".err");
        let err_call = self.next_reg();
        self.body.push(format!("  {err_call} = call i32 (ptr, ...) @printf(ptr {err_fmt}, ptr {path_reg})"));
        self.body.push("  call void @exit(i32 1)".to_string());
        self.body.push("  unreachable".to_string());

        self.body.push(format!("{ok_lbl}:"));
        let put_res = self.next_reg();
        let close_res = self.next_reg();
        self.body.push(format!("  {put_res} = call i32 @fputs(ptr {text_reg}, ptr {fp})"));
        self.body.push(format!("  {close_res} = call i32 @fclose(ptr {fp})"));
        (String::new(), Type::Void)
    }

    fn emit_read_file(&mut self, args: &[crate::ast::NamedArg]) -> (String, Type) {
        self.uses_file_io = true;
        self.uses_malloc = true;
        let (path_reg, _) = self.emit_expr(&args[0].value);
        let mode = self.intern("rb", ".mode_rb");

        let fp = self.next_reg();
        let is_null = self.next_reg();
        self.body.push(format!("  {fp} = call ptr @fopen(ptr {path_reg}, ptr {mode})"));
        self.body.push(format!("  {is_null} = icmp eq ptr {fp}, null"));

        let err_lbl = self.next_lbl("read.err");
        let ok_lbl = self.next_lbl("read.ok");
        self.body.push(format!("  br i1 {is_null}, label %{err_lbl}, label %{ok_lbl}"));

        self.body.push(format!("{err_lbl}:"));
        let err_fmt = self.intern("error: could not open file '%s' for reading\n", ".err");
        let err_call = self.next_reg();
        self.body.push(format!("  {err_call} = call i32 (ptr, ...) @printf(ptr {err_fmt}, ptr {path_reg})"));
        self.body.push("  call void @exit(i32 1)".to_string());
        self.body.push("  unreachable".to_string());

        self.body.push(format!("{ok_lbl}:"));
        let seek_end = self.next_reg();
        let raw_size = self.next_reg();
        let neg_size = self.next_reg();
        let file_size = self.next_reg();
        let seek_set = self.next_reg();
        let alloc_size = self.next_reg();
        let buf = self.next_reg();
        let buf_null = self.next_reg();
        self.body.push(format!("  {seek_end} = call i32 @fseek(ptr {fp}, i64 0, i32 2)"));
        self.body.push(format!("  {raw_size} = call i64 @ftell(ptr {fp})"));
        self.body.push(format!("  {neg_size} = icmp slt i64 {raw_size}, 0"));
        self.body.push(format!("  {file_size} = select i1 {neg_size}, i64 0, i64 {raw_size}"));
        self.body.push(format!("  {seek_set} = call i32 @fseek(ptr {fp}, i64 0, i32 0)"));
        self.body.push(format!("  {alloc_size} = add i64 {file_size}, 1"));
        self.body.push(format!("  {buf} = call ptr @malloc(i64 {alloc_size})"));
        self.body.push(format!("  {buf_null} = icmp eq ptr {buf}, null"));

        let oom_lbl = self.next_lbl("read.oom");
        let cont_lbl = self.next_lbl("read.cont");
        self.body.push(format!("  br i1 {buf_null}, label %{oom_lbl}, label %{cont_lbl}"));

        self.body.push(format!("{oom_lbl}:"));
        let oom_fmt = self.intern("error: out of memory reading file '%s'\n", ".err");
        let oom_call = self.next_reg();
        let oom_close = self.next_reg();
        self.body.push(format!("  {oom_call} = call i32 (ptr, ...) @printf(ptr {oom_fmt}, ptr {path_reg})"));
        self.body.push(format!("  {oom_close} = call i32 @fclose(ptr {fp})"));
        self.body.push("  call void @exit(i32 1)".to_string());
        self.body.push("  unreachable".to_string());

        self.body.push(format!("{cont_lbl}:"));
        let nread = self.next_reg();
        let end_ptr = self.next_reg();
        let close_res = self.next_reg();
        self.body.push(format!("  {nread} = call i64 @fread(ptr {buf}, i64 1, i64 {file_size}, ptr {fp})"));
        self.body.push(format!("  {end_ptr} = getelementptr inbounds i8, ptr {buf}, i64 {nread}"));
        self.body.push(format!("  store i8 0, ptr {end_ptr}"));
        self.body.push(format!("  {close_res} = call i32 @fclose(ptr {fp})"));
        (buf, Type::Str)
    }

    fn emit_printf(&mut self, expr: &Expr, add_newline: bool) {
        let mut fmt = String::new();
        let mut args = Vec::new();

        if let ExprKind::Interp(parts) = &expr.kind {
            for part in parts {
                match part {
                    InterpPart::Text(t) => fmt.push_str(&t.replace('%', "%%")),
                    InterpPart::Expr(e) => {
                        let (reg, ty) = self.emit_expr(e);
                        self.push_printf_arg(&mut fmt, &mut args, reg, &ty);
                    }
                }
            }
        } else {
            let (reg, ty) = self.emit_expr(expr);
            self.push_printf_arg(&mut fmt, &mut args, reg, &ty);
        }

        if add_newline {
            fmt.push('\n');
        }
        let fmt_global = self.intern(&fmt, ".fmt");
        let r = self.next_reg();
        if args.is_empty() {
            self.body.push(format!("  {r} = call i32 (ptr, ...) @printf(ptr {fmt_global})"));
        } else {
            self.body.push(format!("  {r} = call i32 (ptr, ...) @printf(ptr {fmt_global}, {})", args.join(", ")));
        }
    }

    fn emit_say(&mut self, expr: &Expr) {
        self.emit_printf(expr, true);
    }

    fn push_printf_arg(&mut self, fmt: &mut String, args: &mut Vec<String>, reg: String, ty: &Type) {
        match ty {
            Type::Str => { fmt.push_str("%s"); args.push(format!("ptr {reg}")); }
            Type::Int32 => { fmt.push_str("%d"); args.push(format!("i32 {reg}")); }
            Type::Int64 => { fmt.push_str("%lld"); args.push(format!("i64 {reg}")); }
            Type::Float32 => {
                fmt.push_str("%g");
                let ext = self.next_reg();
                self.body.push(format!("  {ext} = fpext float {reg} to double"));
                args.push(format!("double {ext}"));
            }
            Type::Float64 => { fmt.push_str("%g"); args.push(format!("double {reg}")); }
            Type::Bool => {
                fmt.push_str("%s");
                let t_str = self.intern("true", ".bool_t");
                let f_str = self.intern("false", ".bool_f");
                let sel = self.next_reg();
                self.body.push(format!("  {sel} = select i1 {reg}, ptr {t_str}, ptr {f_str}"));
                args.push(format!("ptr {sel}"));
            }
            _ => { fmt.push_str("%p"); args.push(format!("ptr {reg}")); }
        }
    }

    fn emit_cleanup_memory(&mut self) {
        let slots = self.mem_cleanup.clone();
        for slot in slots.iter().rev() {
            let p = self.next_reg();
            self.body.push(format!("  {p} = load ptr, ptr {slot}"));
            self.body.push(format!("  call void @free(ptr {p})"));
        }
    }

    fn emit_stmt(&mut self, stmt: &Stmt) {
        if self.terminated { return; }
        match &stmt.kind {
            StmtKind::Group { .. } | StmtKind::Fn { .. } | StmtKind::Use(_) | StmtKind::Link(_) | StmtKind::External { .. } => {}
            StmtKind::Var { name, annotation, value } => {
                let (v, vt) = self.emit_expr(value);
                if annotation.is_none() {
                    if let Some((ptr, existing_ty)) = self.lookup(name) {
                        let cv = self.coerce(v, &vt, &existing_ty);
                        self.body.push(format!("  store {} {cv}, ptr {ptr}", existing_ty.llvm_name()));
                        return;
                    }
                }
                let ty = annotation.clone().unwrap_or_else(|| vt.clone());
                let cv = self.coerce(v, &vt, &ty);
                let ptr = self.next_reg();
                self.body.push(format!("  {ptr} = alloca {}", ty.llvm_name()));
                self.body.push(format!("  store {} {cv}, ptr {ptr}", ty.llvm_name()));
                self.scopes.last_mut().unwrap().insert(name.clone(), Slot { ptr, ty });
            }
            StmtKind::Assign { target, op, value } => {
                let (rv, rt) = self.emit_expr(value);
                let ptr_info = match target {
                    AssignTarget::Ident(n) => self.lookup(n).map(|(p, t)| (p, t, false)),
                    AssignTarget::Field { target, field } => {
                        let e = Expr { kind: ExprKind::Field { target: Box::new(target.clone()), field: field.clone() }, line: stmt.line, col: stmt.col };
                        self.emit_expr_ptr(&e)
                    }
                    AssignTarget::Index { target, index } => {
                        let e = Expr { kind: ExprKind::Index { target: Box::new(target.clone()), index: Box::new(index.clone()) }, line: stmt.line, col: stmt.col };
                        self.emit_expr_ptr(&e)
                    }
                    AssignTarget::ValueAt(ptr_expr) => {
                        let (p_reg, pt) = self.emit_expr(ptr_expr);
                        match pt {
                            Type::Ptr(inner) => Some((p_reg, *inner, false)),
                            Type::RawPtr | Type::Mem => Some((p_reg, Type::Int64, true)),
                            _ => None,
                        }
                    }
                };
                let Some((ptr, ty, is_byte)) = ptr_info else { return; };
                if is_byte {
                    let next_v = if op == "=" {
                        self.coerce(rv, &rt, &Type::Int64)
                    } else {
                        let raw = self.next_reg();
                        let cur = self.next_reg();
                        let res = self.next_reg();
                        let cr = self.coerce(rv, &rt, &Type::Int64);
                        let instr = match op.as_str() { "+=" => "add", "-=" => "sub", "*=" => "mul", _ => "sdiv" };
                        self.body.push(format!("  {raw} = load i8, ptr {ptr}"));
                        self.body.push(format!("  {cur} = zext i8 {raw} to i64"));
                        self.body.push(format!("  {res} = {instr} i64 {cur}, {cr}"));
                        res
                    };
                    let b = self.next_reg();
                    self.body.push(format!("  {b} = trunc i64 {next_v} to i8"));
                    self.body.push(format!("  store i8 {b}, ptr {ptr}"));
                    return;
                }
                let lt = ty.llvm_name();
                if op == "=" {
                    let cv = self.coerce(rv, &rt, &ty);
                    self.body.push(format!("  store {lt} {cv}, ptr {ptr}"));
                    return;
                }
                let cur = self.next_reg();
                let res = self.next_reg();
                let cr = self.coerce(rv, &rt, &ty);
                let instr = match (ty.is_float(), op.as_str()) {
                    (true, "+=") => "fadd", (true, "-=") => "fsub", (true, "*=") => "fmul", (true, _) => "fdiv",
                    (false, "+=") => "add", (false, "-=") => "sub", (false, "*=") => "mul", (false, _) => "sdiv",
                };
                self.body.push(format!("  {cur} = load {lt}, ptr {ptr}"));
                self.body.push(format!("  {res} = {instr} {lt} {cur}, {cr}"));
                self.body.push(format!("  store {lt} {res}, ptr {ptr}"));
            }
            StmtKind::Memory { size, name, body } => {
                self.uses_memory = true;
                let (sv, st) = self.emit_expr(size);
                let s64 = self.coerce(sv, &st, &Type::Int64);
                let mem_ptr = self.next_reg();
                let slot = self.next_reg();
                self.body.push(format!("  {mem_ptr} = call ptr @calloc(i64 1, i64 {s64})"));
                self.body.push(format!("  {slot} = alloca ptr"));
                self.body.push(format!("  store ptr {mem_ptr}, ptr {slot}"));
                let mut scope = HashMap::new();
                scope.insert(name.clone(), Slot { ptr: slot.clone(), ty: Type::Mem });
                self.scopes.push(scope);
                self.mem_cleanup.push(slot.clone());
                for s in body { self.emit_stmt(s); }
                self.mem_cleanup.pop();
                self.scopes.pop();
                if !self.terminated {
                    let fp = self.next_reg();
                    self.body.push(format!("  {fp} = load ptr, ptr {slot}"));
                    self.body.push(format!("  call void @free(ptr {fp})"));
                }
            }
            StmtKind::Repeat { variable, iterable, body } => {
                self.uses_list = true;
                let (list_reg, list_ty) = self.emit_expr(iterable);
                let elem_ty = match list_ty {
                    Type::List(e) => *e,
                    _ => Type::Int64,
                };
                let elem_llvm = elem_ty.llvm_name();
                let idx_slot = self.next_reg();
                self.body.push(format!("  {idx_slot} = alloca i64"));
                self.body.push(format!("  store i64 0, ptr {idx_slot}"));
                let cond_lbl = self.next_lbl("repeat.cond");
                let body_lbl = self.next_lbl("repeat.body");
                let step_lbl = self.next_lbl("repeat.step");
                let end_lbl = self.next_lbl("repeat.end");
                self.body.push(format!("  br label %{cond_lbl}"));
                self.body.push(format!("{cond_lbl}:"));
                let idx = self.next_reg();
                let len_p = self.next_reg();
                let len = self.next_reg();
                let cmp = self.next_reg();
                self.body.push(format!("  {idx} = load i64, ptr {idx_slot}"));
                self.body.push(format!("  {len_p} = getelementptr inbounds %IList, ptr {list_reg}, i32 0, i32 1"));
                self.body.push(format!("  {len} = load i64, ptr {len_p}"));
                self.body.push(format!("  {cmp} = icmp slt i64 {idx}, {len}"));
                self.body.push(format!("  br i1 {cmp}, label %{body_lbl}, label %{end_lbl}"));
                self.body.push(format!("{body_lbl}:"));
                self.terminated = false;
                let data_pp = self.next_reg();
                let data_p = self.next_reg();
                let elem_p = self.next_reg();
                let elem_v = self.next_reg();
                let item_slot = self.next_reg();
                self.body.push(format!("  {data_pp} = getelementptr inbounds %IList, ptr {list_reg}, i32 0, i32 0"));
                self.body.push(format!("  {data_p} = load ptr, ptr {data_pp}"));
                self.body.push(format!("  {elem_p} = getelementptr inbounds {elem_llvm}, ptr {data_p}, i64 {idx}"));
                self.body.push(format!("  {elem_v} = load {elem_llvm}, ptr {elem_p}"));
                self.body.push(format!("  {item_slot} = alloca {elem_llvm}"));
                self.body.push(format!("  store {elem_llvm} {elem_v}, ptr {item_slot}"));
                let mut scope = HashMap::new();
                scope.insert(variable.clone(), Slot { ptr: item_slot, ty: elem_ty });
                self.scopes.push(scope);
                for s in body { self.emit_stmt(s); }
                self.scopes.pop();
                if !self.terminated { self.body.push(format!("  br label %{step_lbl}")); }
                self.body.push(format!("{step_lbl}:"));
                let c2 = self.next_reg();
                let n2 = self.next_reg();
                self.body.push(format!("  {c2} = load i64, ptr {idx_slot}"));
                self.body.push(format!("  {n2} = add i64 {c2}, 1"));
                self.body.push(format!("  store i64 {n2}, ptr {idx_slot}"));
                self.body.push(format!("  br label %{cond_lbl}"));
                self.body.push(format!("{end_lbl}:"));
                self.terminated = false;
            }
            StmtKind::Say(e) => self.emit_say(e),
            StmtKind::Return(opt) => {
                // Evaluate the return expression before freeing scoped memory to avoid use-after-free.
                let ret_val = opt.as_ref().map(|e| self.emit_expr(e));
                self.emit_cleanup_memory();
                if self.in_main {
                    self.body.push("  ret i32 0".to_string());
                } else {
                    match ret_val {
                        Some((v, ty)) => {
                            let target = self.current_ret.clone();
                            let cv = if target != Type::Void { self.coerce(v, &ty, &target) } else { v };
                            let rty = if target != Type::Void { target } else { ty };
                            self.body.push(format!("  ret {} {cv}", rty.llvm_name()));
                        }
                        None => self.body.push("  ret void".to_string()),
                    }
                }
                self.terminated = true;
            }
            StmtKind::If { condition, then_body, elifs, else_body } => {
                let end_lbl = self.next_lbl("if.end");
                let mut branches: Vec<(&Expr, &[Stmt])> = vec![(condition, then_body)];
                for (c, b) in elifs { branches.push((c, b)); }
                for (i, (cond, b)) in branches.iter().enumerate() {
                    let (cr, _) = self.emit_expr(cond);
                    let then_lbl = self.next_lbl("if.then");
                    let next_lbl = if i + 1 == branches.len() && else_body.is_empty() { end_lbl.clone() } else { self.next_lbl("if.next") };
                    self.body.push(format!("  br i1 {cr}, label %{then_lbl}, label %{next_lbl}"));
                    self.body.push(format!("{then_lbl}:"));
                    self.terminated = false;
                    for s in *b { self.emit_stmt(s); }
                    if !self.terminated { self.body.push(format!("  br label %{end_lbl}")); }
                    if next_lbl != end_lbl {
                        self.body.push(format!("{next_lbl}:"));
                        self.terminated = false;
                    }
                }
                if !else_body.is_empty() {
                    for s in else_body { self.emit_stmt(s); }
                    if !self.terminated { self.body.push(format!("  br label %{end_lbl}")); }
                }
                self.body.push(format!("{end_lbl}:"));
                self.terminated = false;
            }
            StmtKind::While { condition, body } => {
                let cond_lbl = self.next_lbl("while.cond");
                let body_lbl = self.next_lbl("while.body");
                let end_lbl = self.next_lbl("while.end");
                self.body.push(format!("  br label %{cond_lbl}"));
                self.body.push(format!("{cond_lbl}:"));
                self.terminated = false;
                let (cr, _) = self.emit_expr(condition);
                self.body.push(format!("  br i1 {cr}, label %{body_lbl}, label %{end_lbl}"));
                self.body.push(format!("{body_lbl}:"));
                self.terminated = false;
                for s in body { self.emit_stmt(s); }
                if !self.terminated { self.body.push(format!("  br label %{cond_lbl}")); }
                self.body.push(format!("{end_lbl}:"));
                self.terminated = false;
            }
            StmtKind::For { variable, start, end, inclusive, body } => {
                let (sv, st) = self.emit_expr(start);
                let (ev, et) = self.emit_expr(end);
                let sc = self.coerce(sv, &st, &Type::Int64);
                let ec = self.coerce(ev, &et, &Type::Int64);
                let ptr = self.next_reg();
                self.body.push(format!("  {ptr} = alloca i64"));
                self.body.push(format!("  store i64 {sc}, ptr {ptr}"));
                let cond_lbl = self.next_lbl("for.cond");
                let body_lbl = self.next_lbl("for.body");
                let step_lbl = self.next_lbl("for.step");
                let end_lbl = self.next_lbl("for.end");
                self.body.push(format!("  br label %{cond_lbl}"));
                self.body.push(format!("{cond_lbl}:"));
                let cur = self.next_reg();
                let cmp = self.next_reg();
                let pred = if *inclusive { "sle" } else { "slt" };
                self.body.push(format!("  {cur} = load i64, ptr {ptr}"));
                self.body.push(format!("  {cmp} = icmp {pred} i64 {cur}, {ec}"));
                self.body.push(format!("  br i1 {cmp}, label %{body_lbl}, label %{end_lbl}"));
                self.body.push(format!("{body_lbl}:"));
                self.terminated = false;
                let mut scope = HashMap::new();
                scope.insert(variable.clone(), Slot { ptr: ptr.clone(), ty: Type::Int64 });
                self.scopes.push(scope);
                for s in body { self.emit_stmt(s); }
                self.scopes.pop();
                if !self.terminated { self.body.push(format!("  br label %{step_lbl}")); }
                self.body.push(format!("{step_lbl}:"));
                let cur2 = self.next_reg();
                let next = self.next_reg();
                self.body.push(format!("  {cur2} = load i64, ptr {ptr}"));
                self.body.push(format!("  {next} = add i64 {cur2}, 1"));
                self.body.push(format!("  store i64 {next}, ptr {ptr}"));
                self.body.push(format!("  br label %{cond_lbl}"));
                self.body.push(format!("{end_lbl}:"));
                self.terminated = false;
            }
            StmtKind::Expr(e) => { self.emit_expr(e); }
        }
    }
}

pub fn emit_llvm_ir(program: &Program) -> String {
    let mut em = Emitter {
        type_defs: Vec::new(),
        globals: Vec::new(),
        functions: Vec::new(),
        body: Vec::new(),
        scopes: Vec::new(),
        mem_cleanup: Vec::new(),
        groups: HashMap::new(),
        fn_sigs: HashMap::new(),
        current_ret: Type::Void,
        in_main: false,
        str_id: 0,
        reg_id: 0,
        lbl_id: 0,
        terminated: false,
        uses_list: false,
        uses_malloc: false,
        uses_memory: false,
        uses_ask: false,
        uses_file_io: false,
    };

    let mut external_decls: Vec<(String, Vec<Type>, Type)> = Vec::new();
    for stmt in &program.statements {
        match &stmt.kind {
            StmtKind::Group { name, fields } => {
                em.groups.insert(name.clone(), fields.clone());
                let field_types = fields.iter().map(|f| f.ty.llvm_name()).collect::<Vec<_>>().join(", ");
                em.type_defs.push(format!("%{name} = type {{ {field_types} }}"));
            }
            StmtKind::Fn { name, params, return_type, .. } => {
                em.fn_sigs.insert(name.clone(), (params.iter().map(|p| p.ty.clone()).collect(), return_type.clone()));
            }
            StmtKind::External { name, params, return_type } => {
                let ptypes: Vec<Type> = params.iter().map(|p| p.ty.clone()).collect();
                em.fn_sigs.insert(name.clone(), (ptypes.clone(), return_type.clone()));
                external_decls.push((name.clone(), ptypes, return_type.clone()));
            }
            _ => {}
        }
    }

    for stmt in &program.statements {
        if let StmtKind::Fn { name, params, return_type, body } = &stmt.kind {
            em.body.clear();
            em.reg_id = 0;
            em.lbl_id = 0;
            em.terminated = false;
            em.current_ret = return_type.clone();
            em.in_main = false;
            em.scopes = vec![HashMap::new()];
            em.mem_cleanup.clear();
            let sig = params.iter().map(|p| format!("{} %{}.arg", p.ty.llvm_name(), p.name)).collect::<Vec<_>>().join(", ");
            for p in params {
                let slot = em.next_reg();
                em.body.push(format!("  {slot} = alloca {}", p.ty.llvm_name()));
                em.body.push(format!("  store {} %{}.arg, ptr {slot}", p.ty.llvm_name(), p.name));
                em.scopes[0].insert(p.name.clone(), Slot { ptr: slot, ty: p.ty.clone() });
            }
            for s in body { em.emit_stmt(s); }
            if !em.terminated {
                em.body.push(match return_type {
                    Type::Void => "  ret void".to_string(),
                    Type::Float32 | Type::Float64 => format!("  ret {} 0.0", return_type.llvm_name()),
                    Type::Str | Type::Mem | Type::RawPtr | Type::Ptr(_) | Type::List(_) => "  ret ptr null".to_string(),
                    _ => format!("  ret {} 0", return_type.llvm_name()),
                });
            }
            em.functions.push(format!("define {} @{name}({sig}) {{\nentry:\n{}\n}}", return_type.llvm_name(), em.body.join("\n")));
        }
    }

    em.body.clear();
    em.reg_id = 0;
    em.lbl_id = 0;
    em.terminated = false;
    em.current_ret = Type::Int32;
    em.in_main = true;
    em.scopes = vec![HashMap::new()];
    em.mem_cleanup.clear();
    for stmt in &program.statements {
        if !matches!(stmt.kind, StmtKind::Fn { .. } | StmtKind::Group { .. } | StmtKind::External { .. } | StmtKind::Link(_) | StmtKind::Use(_)) {
            em.emit_stmt(stmt);
        }
    }
    if !em.terminated { em.body.push("  ret i32 0".to_string()); }

    let mut out = String::new();
    let mut declared: HashSet<String> = HashSet::new();
    let _ = writeln!(out, "; ModuleID = \"i_lang_module\"");
    let _ = writeln!(out, "; Generated by I v0.4 compiler (opaque pointers enabled)");
    let _ = writeln!(out, "; Compile with: clang -O3 output.ll -o program");
    let _ = writeln!(out);
    if declared.insert("printf".to_string()) {
        let _ = writeln!(out, "declare i32 @printf(ptr, ...)");
    }
    if em.uses_malloc && declared.insert("malloc".to_string()) {
        let _ = writeln!(out, "declare ptr @malloc(i64)");
    }
    if em.uses_list && declared.insert("realloc".to_string()) {
        let _ = writeln!(out, "declare ptr @realloc(ptr, i64)");
    }
    if em.uses_memory {
        if declared.insert("calloc".to_string()) {
            let _ = writeln!(out, "declare ptr @calloc(i64, i64)");
        }
        if declared.insert("free".to_string()) {
            let _ = writeln!(out, "declare void @free(ptr)");
        }
    }
    if em.uses_ask {
        let _ = writeln!(out, "@stdin = external global ptr");
        if declared.insert("fgets".to_string()) {
            let _ = writeln!(out, "declare ptr @fgets(ptr, i32, ptr)");
        }
        if declared.insert("fflush".to_string()) {
            let _ = writeln!(out, "declare i32 @fflush(ptr)");
        }
        if declared.insert("strlen".to_string()) {
            let _ = writeln!(out, "declare i64 @strlen(ptr)");
        }
    }
    if em.uses_file_io {
        if declared.insert("fopen".to_string()) {
            let _ = writeln!(out, "declare ptr @fopen(ptr, ptr)");
        }
        if declared.insert("fputs".to_string()) {
            let _ = writeln!(out, "declare i32 @fputs(ptr, ptr)");
        }
        if declared.insert("fseek".to_string()) {
            let _ = writeln!(out, "declare i32 @fseek(ptr, i64, i32)");
        }
        if declared.insert("ftell".to_string()) {
            let _ = writeln!(out, "declare i64 @ftell(ptr)");
        }
        if declared.insert("fread".to_string()) {
            let _ = writeln!(out, "declare i64 @fread(ptr, i64, i64, ptr)");
        }
        if declared.insert("fclose".to_string()) {
            let _ = writeln!(out, "declare i32 @fclose(ptr)");
        }
        if declared.insert("exit".to_string()) {
            let _ = writeln!(out, "declare void @exit(i32)");
        }
    }
    for (name, ptypes, ret_ty) in external_decls {
        if declared.insert(name.clone()) {
            let args_sig = ptypes.iter().map(|t| t.llvm_name()).collect::<Vec<_>>().join(", ");
            let _ = writeln!(out, "declare {} @{name}({args_sig})", ret_ty.llvm_name());
        }
    }
    let _ = writeln!(out);
    if em.uses_list {
        let _ = writeln!(out, "%IList = type {{ ptr, i64, i64 }}");
    }
    for td in em.type_defs { let _ = writeln!(out, "{td}"); }
    let _ = writeln!(out);
    for g in em.globals { let _ = writeln!(out, "{g}"); }
    let _ = writeln!(out);
    for f in em.functions { let _ = writeln!(out, "{f}\n"); }
    let _ = writeln!(out, "define i32 @main() {{\nentry:\n{}\n}}", em.body.join("\n"));
    out
}
