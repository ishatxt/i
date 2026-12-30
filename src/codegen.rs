use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use crate::ast::{
    AssignOp, AssignTarget, BinaryOp, ChoiceVariant, DeriveTrait, Expr, ExprKind, FuzzParam,
    GroupField, InterpPart, MatchPattern, MockKind, NamedArg, Program, RepeatKind, Stmt, StmtKind,
    TaskStmt, Type, UnaryOp,
};
use crate::runtime_ir;
use crate::stdlib::{lookup_builtin, printf_spec, BuiltinKind, RuntimeDecls};
use crate::typecheck::promote_numeric;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompileMode {
    Normal,
    Test,
    Fuzz { runs: u64 },
    Wasm,
}

#[derive(Clone)]
struct Slot {
    ptr: String,
    ty: Type,
}

#[derive(Clone)]
struct MemGuard {
    ptr_reg: String,
    loop_depth: usize,
}

#[derive(Clone)]
struct LoopTarget {
    cond_lbl: String,
    end_lbl: String,
    depth: usize,
}

#[derive(Clone, Copy)]
struct MockGuard {
    kind: MockKind,
    loop_depth: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TestContext {
    None,
    Test,
    FuzzBody,
}

fn stmts_have_mock(stmts: &[Stmt], target: MockKind) -> bool {
    for s in stmts {
        match &s.kind {
            StmtKind::WithMock { kind, body } => {
                if *kind == target || stmts_have_mock(body, target) {
                    return true;
                }
            }
            StmtKind::If { then_body, else_ifs, else_body, .. } => {
                if stmts_have_mock(then_body, target)
                    || else_ifs.iter().any(|(_, b)| stmts_have_mock(b, target))
                    || stmts_have_mock(else_body, target)
                {
                    return true;
                }
            }
            StmtKind::While { body, .. }
            | StmtKind::Repeat { body, .. }
            | StmtKind::Memory { body, .. }
            | StmtKind::Fn { body, .. }
            | StmtKind::Test { body, .. }
            | StmtKind::Fuzz { body, .. } => {
                if stmts_have_mock(body, target) {
                    return true;
                }
            }
            StmtKind::Match { arms, .. } => {
                if arms.iter().any(|arm| stmts_have_mock(&arm.body, target)) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

struct Emitter {
    reg_id: usize,
    lbl_id: usize,
    str_id: usize,
    globals: Vec<String>,
    global_consts: HashMap<String, (String, Type)>,
    functions: Vec<String>,
    extra_types: Vec<String>,
    extra_functions: Vec<String>,
    entry_allocas: Vec<String>,
    body: Vec<String>,
    terminated: bool,
    scopes: Vec<HashMap<String, Slot>>,
    mem_stack: Vec<MemGuard>,
    mock_stack: Vec<MockGuard>,
    loop_stack: Vec<LoopTarget>,
    groups: HashMap<String, Vec<GroupField>>,
    group_derives: HashMap<String, Vec<DeriveTrait>>,
    choices: HashMap<String, Vec<ChoiceVariant>>,
    emitted_eq: HashSet<String>,
    emitted_show: HashSet<String>,
    emitted_json: HashSet<String>,
    fn_sigs: HashMap<String, (Vec<Type>, Type, bool)>,
    current_ret: Type,
    current_fn_name: String,
    fn_ensures: Vec<(Expr, usize)>,
    contracts_enabled: bool,
    in_main: bool,
    in_can_fail: bool,
    test_ctx: TestContext,
    decls: RuntimeDecls,
    uses_list: bool,
    uses_mock_files: bool,
    uses_mock_io: bool,
    uses_strdup: bool,
    uses_contains: bool,
    uses_starts_with: bool,
    uses_ends_with: bool,
    uses_trim: bool,
    uses_replace: bool,
    uses_split: bool,
    uses_match_pattern: bool,
    uses_json_escape: bool,
    uses_json_get: bool,
    uses_parallel: bool,
    target_windows: bool,
    task_count: usize,
    str_cache: HashMap<String, (String, usize)>,
}

impl Emitter {
    fn new(target_windows: bool, contracts_enabled: bool) -> Self {
        Self {
            reg_id: 0,
            lbl_id: 0,
            str_id: 0,
            globals: Vec::new(),
            global_consts: HashMap::new(),
            functions: Vec::new(),
            extra_types: Vec::new(),
            extra_functions: Vec::new(),
            entry_allocas: Vec::new(),
            body: Vec::new(),
            terminated: false,
            scopes: vec![HashMap::new()],
            mem_stack: Vec::new(),
            mock_stack: Vec::new(),
            loop_stack: Vec::new(),
            groups: HashMap::new(),
            group_derives: HashMap::new(),
            choices: HashMap::new(),
            emitted_eq: HashSet::new(),
            emitted_show: HashSet::new(),
            emitted_json: HashSet::new(),
            fn_sigs: HashMap::new(),
            current_ret: Type::Int32,
            current_fn_name: String::new(),
            fn_ensures: Vec::new(),
            contracts_enabled,
            in_main: true,
            in_can_fail: false,
            test_ctx: TestContext::None,
            decls: RuntimeDecls::new(),
            uses_list: false,
            uses_mock_files: false,
            uses_mock_io: false,
            uses_strdup: false,
            uses_contains: false,
            uses_starts_with: false,
            uses_ends_with: false,
            uses_trim: false,
            uses_replace: false,
            uses_split: false,
            uses_match_pattern: false,
            uses_json_escape: false,
            uses_json_get: false,
            uses_parallel: false,
            target_windows,
            task_count: 0,
            str_cache: HashMap::new(),
        }
    }

    fn llvm_type_align_rec(&self, ty: &Type, depth: usize) -> i64 {
        if depth > 16 {
            return 8;
        }
        match ty {
            Type::Void | Type::Bool | Type::Int8 | Type::UInt8 => 1,
            Type::Int16 => 2,
            Type::Int32 | Type::UInt32 | Type::Float32 => 4,
            Type::Int64
            | Type::UInt64
            | Type::Float64
            | Type::Str
            | Type::RawPtr
            | Type::Ptr(_)
            | Type::Mem
            | Type::List(_) => 8,
            Type::Group(name) => {
                if let Some(fields) = self.groups.get(name) {
                    fields
                        .iter()
                        .map(|f| self.llvm_type_align_rec(&f.ty, depth + 1))
                        .max()
                        .unwrap_or(1)
                } else if self.choices.contains_key(name) {
                    4
                } else {
                    8
                }
            }
        }
    }

    fn llvm_type_bytes_rec(&self, ty: &Type, depth: usize) -> i64 {
        if depth > 16 {
            return 8;
        }
        match ty {
            Type::Void => 0,
            Type::Bool | Type::Int8 | Type::UInt8 => 1,
            Type::Int16 => 2,
            Type::Int32 | Type::UInt32 | Type::Float32 => 4,
            Type::Int64
            | Type::UInt64
            | Type::Float64
            | Type::Str
            | Type::RawPtr
            | Type::Ptr(_)
            | Type::Mem => 8,
            Type::List(_) => 24,
            Type::Group(name) => {
                if let Some(fields) = self.groups.get(name) {
                    let mut size = 0i64;
                    let mut max_align = 1i64;
                    for f in fields {
                        let fs = self.llvm_type_bytes_rec(&f.ty, depth + 1);
                        let align = self.llvm_type_align_rec(&f.ty, depth + 1);
                        if align > max_align {
                            max_align = align;
                        }
                        if align > 1 && size % align != 0 {
                            size += align - (size % align);
                        }
                        size += fs;
                    }
                    if max_align > 1 && size % max_align != 0 {
                        size += max_align - (size % max_align);
                    }
                    size
                } else if let Some(variants) = self.choices.get(name) {
                    let max_payload = self.choice_payload_bytes_rec(variants, depth + 1);
                    if max_payload == 0 {
                        4
                    } else {
                        4 + max_payload
                    }
                } else {
                    8
                }
            }
        }
    }

    fn llvm_type_bytes(&self, ty: &Type) -> i64 {
        self.llvm_type_bytes_rec(ty, 0)
    }

    fn variant_field_offset(&self, fields: &[GroupField], target_idx: usize) -> i64 {
        let mut offset = 0i64;
        for (i, f) in fields.iter().enumerate() {
            let align = self.llvm_type_align_rec(&f.ty, 0);
            if align > 1 && offset % align != 0 {
                offset += align - (offset % align);
            }
            if i == target_idx {
                return offset;
            }
            offset += self.llvm_type_bytes_rec(&f.ty, 0);
        }
        offset
    }

    fn variant_payload_bytes_rec(&self, fields: &[GroupField], depth: usize) -> i64 {
        let mut size = 0i64;
        for f in fields {
            let align = self.llvm_type_align_rec(&f.ty, depth);
            if align > 1 && size % align != 0 {
                size += align - (size % align);
            }
            size += self.llvm_type_bytes_rec(&f.ty, depth);
        }
        size
    }

    fn choice_payload_bytes_rec(&self, variants: &[ChoiceVariant], depth: usize) -> i64 {
        variants
            .iter()
            .map(|v| self.variant_payload_bytes_rec(&v.fields, depth))
            .max()
            .unwrap_or(0)
    }

    fn choice_payload_bytes(&self, variants: &[ChoiceVariant]) -> i64 {
        self.choice_payload_bytes_rec(variants, 0)
    }

    fn emit_choice_init(&mut self, cname: &str, vname: &str, args: &[NamedArg]) -> (String, Type) {
        let sty = format!("%struct.{cname}");
        let slot = self.alloc_entry(&sty);
        self.emit(format!("store {sty} zeroinitializer, ptr {slot}"));
        let Some(variants) = self.choices.get(cname).cloned() else {
            let out = self.next_reg();
            self.emit(format!("{out} = load {sty}, ptr {slot}"));
            return (out, Type::Group(cname.to_string()));
        };
        let Some((tag_idx, variant)) = variants.iter().enumerate().find(|(_, v)| v.name == vname) else {
            let out = self.next_reg();
            self.emit(format!("{out} = load {sty}, ptr {slot}"));
            return (out, Type::Group(cname.to_string()));
        };
        let tag_p = self.next_reg();
        self.emit(format!("{tag_p} = getelementptr inbounds {sty}, ptr {slot}, i32 0, i32 0"));
        self.emit(format!("store i32 {tag_idx}, ptr {tag_p}"));

        if !variant.fields.is_empty() && !args.is_empty() {
            let payload_base = self.next_reg();
            self.emit(format!("{payload_base} = getelementptr inbounds {sty}, ptr {slot}, i32 0, i32 1"));
            for (idx, arg) in args.iter().enumerate() {
                let (v, vt) = self.emit_expr(&arg.value);
                let fi = match &arg.name {
                    Some(n) => variant.fields.iter().position(|f| &f.name == n),
                    None => Some(idx),
                };
                if let Some(fi) = fi {
                    if let Some(field) = variant.fields.get(fi) {
                        let cv = self.coerce(v, &vt, &field.ty);
                        let offset = self.variant_field_offset(&variant.fields, fi);
                        let fp = self.next_reg();
                        self.emit(format!("{fp} = getelementptr inbounds i8, ptr {payload_base}, i64 {offset}"));
                        self.emit(format!("store {} {cv}, ptr {fp}, align 1", field.ty.llvm_name()));
                    }
                }
            }
        }

        let out = self.next_reg();
        self.emit(format!("{out} = load {sty}, ptr {slot}"));
        (out, Type::Group(cname.to_string()))
    }

    fn emit_contract_check(&mut self, kind: &str, cond: &Expr, line: usize) {
        if !self.contracts_enabled {
            return;
        }
        let (cv, _) = self.emit_expr(cond);
        let ok_lbl = self.next_lbl("contract.ok");
        let fail_lbl = self.next_lbl("contract.fail");
        self.emit_cond_br(&cv, &ok_lbl, &fail_lbl);

        self.start_block(&fail_lbl);
        self.free_mem_from_depth(0);
        self.exit_mocks_from_depth(0);
        self.decls.declare_printf();
        self.decls.declare_exit();
        let fn_name = if self.current_fn_name.is_empty() {
            "<main>".to_string()
        } else {
            self.current_fn_name.clone()
        };
        let msg = format!("contract violation ({kind}) in '{fn_name}' at line {line}\n");
        let fmt = self.str_ptr(&msg);
        let c = self.next_reg();
        self.emit(format!("{c} = call i32 (ptr, ...) @printf(ptr {fmt})"));
        self.emit("call void @exit(i32 1)");
        self.emit("unreachable");
        self.terminated = true;

        self.start_block(&ok_lbl);
    }

    fn emit_all_ensures(&mut self, ret_val: Option<(&str, &Type)>) {
        if !self.contracts_enabled || self.fn_ensures.is_empty() {
            return;
        }
        let ensures = self.fn_ensures.clone();
        self.push_scope();
        if self.current_ret != Type::Void {
            let cur_ret = self.current_ret.clone();
            let slot = self.alloc_entry(&cur_ret.llvm_name());
            if let Some((vr, vt)) = ret_val {
                let cv = self.coerce(vr.to_string(), vt, &cur_ret);
                self.emit(format!("store {} {cv}, ptr {slot}", cur_ret.llvm_name()));
            } else {
                self.emit(format!(
                    "store {} {}, ptr {slot}",
                    cur_ret.llvm_name(),
                    Self::zero_value(&cur_ret)
                ));
            }
            if let Some(scope) = self.scopes.last_mut() {
                scope.insert("result".to_string(), Slot { ptr: slot, ty: cur_ret });
            }
        }
        for (cond, line) in ensures {
            self.emit_contract_check("ensure", &cond, line);
        }
        self.pop_scope();
    }

    fn fallible_ret_llvm(ret: &Type) -> String {
        if *ret == Type::Void {
            "{ i1, ptr }".to_string()
        } else {
            format!("{{ i1, {}, ptr }}", ret.llvm_name())
        }
    }

    fn is_fallible_expr(&self, expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::Call { callee, .. } => {
                if lookup_builtin(callee) == Some(BuiltinKind::JsonGet) {
                    return true;
                }
                self.fn_sigs
                    .get(callee)
                    .map(|(_, _, can_fail)| *can_fail)
                    .unwrap_or(false)
            }
            _ => false,
        }
    }

    fn emit_pack_ok(&mut self, ret: &Type, val: Option<(&str, &Type)>) -> String {
        let sty = Self::fallible_ret_llvm(ret);
        let r0 = self.next_reg();
        self.emit(format!("{r0} = insertvalue {sty} undef, i1 true, 0"));
        if *ret == Type::Void {
            let r1 = self.next_reg();
            self.emit(format!("{r1} = insertvalue {sty} {r0}, ptr null, 1"));
            r1
        } else {
            let v_llvm = match val {
                Some((vr, vt)) => self.coerce(vr.to_string(), vt, ret),
                None => Self::zero_value(ret).to_string(),
            };
            let r1 = self.next_reg();
            let r2 = self.next_reg();
            self.emit(format!(
                "{r1} = insertvalue {sty} {r0}, {} {v_llvm}, 1",
                ret.llvm_name()
            ));
            self.emit(format!("{r2} = insertvalue {sty} {r1}, ptr null, 2"));
            r2
        }
    }

    fn emit_pack_err(&mut self, ret: &Type, err_ptr: &str) -> String {
        let sty = Self::fallible_ret_llvm(ret);
        let r0 = self.next_reg();
        self.emit(format!("{r0} = insertvalue {sty} undef, i1 false, 0"));
        if *ret == Type::Void {
            let r1 = self.next_reg();
            self.emit(format!("{r1} = insertvalue {sty} {r0}, ptr {err_ptr}, 1"));
            r1
        } else {
            let zero = Self::zero_value(ret);
            let r1 = self.next_reg();
            let r2 = self.next_reg();
            self.emit(format!(
                "{r1} = insertvalue {sty} {r0}, {} {zero}, 1",
                ret.llvm_name()
            ));
            self.emit(format!("{r2} = insertvalue {sty} {r1}, ptr {err_ptr}, 2"));
            r2
        }
    }

    fn emit_call_raw(&mut self, callee: &str, args: &[crate::ast::NamedArg]) -> (String, Type, bool) {
        if lookup_builtin(callee) == Some(BuiltinKind::JsonGet) {
            self.uses_json_get = true;
            let (jv, _) = self.emit_expr(&args[0].value);
            let (kv, _) = self.emit_expr(&args[1].value);
            let r = self.next_reg();
            self.emit(format!("{r} = call {{ i1, ptr, ptr }} @__i_json_get(ptr {jv}, ptr {kv})"));
            return (r, Type::Str, true);
        }
        let (params, ret, can_fail) = self
            .fn_sigs
            .get(callee)
            .cloned()
            .unwrap_or((Vec::new(), Type::Void, false));
        let mut rendered = Vec::new();
        for (i, arg) in args.iter().enumerate() {
            let (v, vt) = self.emit_expr(&arg.value);
            let target = params.get(i).cloned().unwrap_or_else(|| vt.clone());
            let cv = self.coerce(v, &vt, &target);
            rendered.push(format!("{} {cv}", target.llvm_name()));
        }
        if can_fail {
            let sty = Self::fallible_ret_llvm(&ret);
            let r = self.next_reg();
            self.emit(format!("{r} = call {sty} @{callee}({})", rendered.join(", ")));
            (r, ret, true)
        } else if ret == Type::Void {
            self.emit(format!("call void @{callee}({})", rendered.join(", ")));
            (String::new(), Type::Void, false)
        } else {
            let r = self.next_reg();
            self.emit(format!(
                "{r} = call {} @{callee}({})",
                ret.llvm_name(),
                rendered.join(", ")
            ));
            (r, ret, false)
        }
    }

    fn emit_fallible_or(&mut self, callee: &str, args: &[crate::ast::NamedArg], fallback: &Expr) -> (String, Type) {
        let (packed, ret, can_fail) = self.emit_call_raw(callee, args);
        if !can_fail {
            return (packed, ret);
        }
        let sty = Self::fallible_ret_llvm(&ret);
        let ok = self.next_reg();
        self.emit(format!("{ok} = extractvalue {sty} {packed}, 0"));
        let ok_lbl = self.next_lbl("try_or.ok");
        let fb_lbl = self.next_lbl("try_or.fb");
        let end_lbl = self.next_lbl("try_or.end");

        if ret == Type::Void {
            self.emit_cond_br(&ok, &ok_lbl, &fb_lbl);
            self.start_block(&ok_lbl);
            self.emit_br(&end_lbl);
            self.start_block(&fb_lbl);
            self.emit_expr(fallback);
            self.emit_br(&end_lbl);
            self.start_block(&end_lbl);
            (String::new(), Type::Void)
        } else {
            let res_slot = self.alloc_entry(&ret.llvm_name());
            self.emit_cond_br(&ok, &ok_lbl, &fb_lbl);
            self.start_block(&ok_lbl);
            let val = self.next_reg();
            self.emit(format!("{val} = extractvalue {sty} {packed}, 1"));
            self.emit(format!("store {} {val}, ptr {res_slot}", ret.llvm_name()));
            self.emit_br(&end_lbl);
            self.start_block(&fb_lbl);
            let (fv, ft) = self.emit_expr(fallback);
            let fcv = self.coerce(fv, &ft, &ret);
            self.emit(format!("store {} {fcv}, ptr {res_slot}", ret.llvm_name()));
            self.emit_br(&end_lbl);
            self.start_block(&end_lbl);
            let out = self.next_reg();
            self.emit(format!("{out} = load {}, ptr {res_slot}", ret.llvm_name()));
            (out, ret)
        }
    }

    fn emit_fallible_try(&mut self, callee: &str, args: &[crate::ast::NamedArg], line: usize) -> (String, Type) {
        let (packed, ret, can_fail) = self.emit_call_raw(callee, args);
        if !can_fail {
            return (packed, ret);
        }
        let sty = Self::fallible_ret_llvm(&ret);
        let ok = self.next_reg();
        self.emit(format!("{ok} = extractvalue {sty} {packed}, 0"));
        let ok_lbl = self.next_lbl("try.ok");
        let err_lbl = self.next_lbl("try.err");
        self.emit_cond_br(&ok, &ok_lbl, &err_lbl);

        self.start_block(&err_lbl);
        let err_idx = if ret == Type::Void { 1 } else { 2 };
        let err_msg = self.next_reg();
        self.emit(format!("{err_msg} = extractvalue {sty} {packed}, {err_idx}"));
        self.free_mem_from_depth(0);
        self.exit_mocks_from_depth(0);
        if self.in_can_fail {
            let cur_ret = self.current_ret.clone();
            let repacked = self.emit_pack_err(&cur_ret, &err_msg);
            self.emit_ret(format!("ret {} {repacked}", Self::fallible_ret_llvm(&cur_ret)));
        } else if self.test_ctx != TestContext::None {
            self.decls.declare_printf();
            let fmt = self.str_ptr(&format!("    unexpected error at line {line}: %s\n"));
            let c = self.next_reg();
            self.emit(format!("{c} = call i32 (ptr, ...) @printf(ptr {fmt}, ptr {err_msg})"));
            self.emit_ret("ret i1 false".to_string());
        } else {
            self.decls.declare_printf();
            self.decls.declare_exit();
            let fmt = self.str_ptr("runtime error: %s\n");
            let c = self.next_reg();
            self.emit(format!("{c} = call i32 (ptr, ...) @printf(ptr {fmt}, ptr {err_msg})"));
            self.emit("call void @exit(i32 1)");
            self.emit("unreachable");
            self.terminated = true;
        }

        self.start_block(&ok_lbl);
        if ret == Type::Void {
            (String::new(), Type::Void)
        } else {
            let val = self.next_reg();
            self.emit(format!("{val} = extractvalue {sty} {packed}, 1"));
            (val, ret)
        }
    }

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

    /// Emits an `alloca` strictly inside the function's `entry:` block so loops never grow the stack.
    fn alloc_entry(&mut self, llvm_ty: &str) -> String {
        let r = self.next_reg();
        self.entry_allocas.push(format!("  {r} = alloca {llvm_ty}"));
        r
    }

    fn emit(&mut self, line: impl Into<String>) {
        if !self.terminated {
            self.body.push(format!("  {}", line.into()));
        }
    }

    fn start_block(&mut self, label: &str) {
        self.body.push(format!("{label}:"));
        self.terminated = false;
    }

    fn emit_br(&mut self, label: &str) {
        if !self.terminated {
            self.body.push(format!("  br label %{label}"));
            self.terminated = true;
        }
    }

    fn emit_cond_br(&mut self, cond: &str, t_lbl: &str, f_lbl: &str) {
        if !self.terminated {
            self.body.push(format!("  br i1 {cond}, label %{t_lbl}, label %{f_lbl}"));
            self.terminated = true;
        }
    }

    fn emit_ret(&mut self, line: String) {
        if !self.terminated {
            self.body.push(format!("  {line}"));
            self.terminated = true;
        }
    }

    fn intern_str(&mut self, s: &str) -> (String, usize) {
        if let Some(existing) = self.str_cache.get(s) {
            return existing.clone();
        }
        let name = format!("@.str.{}", self.str_id);
        self.str_id += 1;
        let mut escaped = String::new();
        for &b in s.as_bytes() {
            if b == b'\\' || b == b'"' || b < 0x20 || b >= 0x7f {
                let _ = write!(escaped, "\\{b:02X}");
            } else {
                escaped.push(b as char);
            }
        }
        escaped.push_str("\\00");
        let len = s.as_bytes().len() + 1;
        self.globals.push(format!(
            "{name} = private unnamed_addr constant [{len} x i8] c\"{escaped}\""
        ));
        self.str_cache.insert(s.to_string(), (name.clone(), len));
        (name, len)
    }

    fn str_ptr(&mut self, s: &str) -> String {
        let (name, len) = self.intern_str(s);
        let r = self.next_reg();
        self.emit(format!(
            "{r} = getelementptr inbounds [{len} x i8], ptr {name}, i64 0, i64 0"
        ));
        r
    }

    fn lookup(&self, name: &str) -> Option<Slot> {
        for scope in self.scopes.iter().rev() {
            if let Some(slot) = scope.get(name) {
                return Some(slot.clone());
            }
        }
        self.global_consts.get(name).map(|(g, ty)| Slot {
            ptr: g.clone(),
            ty: ty.clone(),
        })
    }

    fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }

    fn pop_scope(&mut self) {
        if self.scopes.len() > 1 {
            self.scopes.pop();
        }
    }

    fn free_mem_from_depth(&mut self, min_loop_depth: usize) {
        let guards: Vec<String> = self
            .mem_stack
            .iter()
            .rev()
            .filter(|g| g.loop_depth >= min_loop_depth)
            .map(|g| g.ptr_reg.clone())
            .collect();
        if !guards.is_empty() {
            self.decls.declare_free();
            for p in guards {
                self.emit(format!("call void @free(ptr {p})"));
            }
        }
    }

    fn exit_mocks_from_depth(&mut self, min_loop_depth: usize) {
        let guards: Vec<MockKind> = self
            .mock_stack
            .iter()
            .rev()
            .filter(|g| g.loop_depth >= min_loop_depth)
            .map(|g| g.kind)
            .collect();
        for kind in guards {
            match kind {
                MockKind::Files => self.emit("call void @__i_mock_files_exit()"),
                MockKind::Io => self.emit("call void @__i_mock_io_exit()"),
            }
        }
    }

    fn ensure_group_eq(&mut self, gname: &str) {
        if self.emitted_eq.contains(gname) {
            return;
        }
        self.emitted_eq.insert(gname.to_string());
        let fields = self.groups.get(gname).cloned().unwrap_or_default();

        // Save current function builder state.
        let saved_reg = self.reg_id;
        let saved_lbl = self.lbl_id;
        let saved_allocas = std::mem::take(&mut self.entry_allocas);
        let saved_body = std::mem::take(&mut self.body);
        let saved_term = self.terminated;

        self.reg_id = 0;
        self.lbl_id = 0;
        self.terminated = false;

        let sa = self.alloc_entry(&format!("%struct.{gname}"));
        let sb = self.alloc_entry(&format!("%struct.{gname}"));
        self.emit(format!("store %struct.{gname} %a, ptr {sa}"));
        self.emit(format!("store %struct.{gname} %b, ptr {sb}"));

        let no_lbl = self.next_lbl("eq.false");
        for (i, field) in fields.iter().enumerate() {
            let pa = self.next_reg();
            let pb = self.next_reg();
            let va = self.next_reg();
            let vb = self.next_reg();
            let fty = field.ty.llvm_name();
            self.emit(format!("{pa} = getelementptr inbounds %struct.{gname}, ptr {sa}, i32 0, i32 {i}"));
            self.emit(format!("{pb} = getelementptr inbounds %struct.{gname}, ptr {sb}, i32 0, i32 {i}"));
            self.emit(format!("{va} = load {fty}, ptr {pa}"));
            self.emit(format!("{vb} = load {fty}, ptr {pb}"));

            let cmp = match &field.ty {
                Type::Str => {
                    self.decls.declare_strcmp();
                    let diff = self.next_reg();
                    let eq = self.next_reg();
                    self.emit(format!("{diff} = call i32 @strcmp(ptr {va}, ptr {vb})"));
                    self.emit(format!("{eq} = icmp eq i32 {diff}, 0"));
                    eq
                }
                Type::Float32 | Type::Float64 => {
                    let eq = self.next_reg();
                    self.emit(format!("{eq} = fcmp oeq {fty} {va}, {vb}"));
                    eq
                }
                Type::Group(sub) => {
                    self.ensure_group_eq(sub);
                    let eq = self.next_reg();
                    self.emit(format!("{eq} = call i1 @__i_eq_{sub}(%struct.{sub} {va}, %struct.{sub} {vb})"));
                    eq
                }
                _ => {
                    let eq = self.next_reg();
                    self.emit(format!("{eq} = icmp eq {fty} {va}, {vb}"));
                    eq
                }
            };
            let next_lbl = self.next_lbl("eq.next");
            self.emit_cond_br(&cmp, &next_lbl, &no_lbl);
            self.start_block(&next_lbl);
        }
        self.emit_ret("ret i1 true".to_string());
        self.start_block(&no_lbl);
        self.emit_ret("ret i1 false".to_string());

        let mut lines = Vec::new();
        lines.push(format!(
            "define internal i1 @__i_eq_{gname}(%struct.{gname} %a, %struct.{gname} %b) {{"
        ));
        lines.push("entry:".to_string());
        lines.extend(self.entry_allocas.drain(..));
        lines.extend(self.body.drain(..));
        lines.push("}".to_string());
        self.extra_functions.push(lines.join("\n"));

        // Restore function builder state.
        self.reg_id = saved_reg;
        self.lbl_id = saved_lbl;
        self.entry_allocas = saved_allocas;
        self.body = saved_body;
        self.terminated = saved_term;
    }

    fn ensure_group_show(&mut self, gname: &str) {
        if self.emitted_show.contains(gname) {
            return;
        }
        self.emitted_show.insert(gname.to_string());
        let fields = self.groups.get(gname).cloned().unwrap_or_default();

        let saved_reg = self.reg_id;
        let saved_lbl = self.lbl_id;
        let saved_allocas = std::mem::take(&mut self.entry_allocas);
        let saved_body = std::mem::take(&mut self.body);
        let saved_term = self.terminated;

        self.reg_id = 0;
        self.lbl_id = 0;
        self.terminated = false;

        let sv = self.alloc_entry(&format!("%struct.{gname}"));
        self.emit(format!("store %struct.{gname} %v, ptr {sv}"));
        let mut acc = self.str_ptr(&format!("{gname}("));
        for (i, field) in fields.iter().enumerate() {
            let prefix = if i == 0 {
                format!("{}: ", field.name)
            } else {
                format!(", {}: ", field.name)
            };
            let pref_p = self.str_ptr(&prefix);
            acc = self.emit_str_concat(acc, pref_p);
            let fp = self.next_reg();
            let fv = self.next_reg();
            self.emit(format!("{fp} = getelementptr inbounds %struct.{gname}, ptr {sv}, i32 0, i32 {i}"));
            self.emit(format!("{fv} = load {}, ptr {fp}", field.ty.llvm_name()));
            let fs = self.emit_to_str(fv, &field.ty);
            acc = self.emit_str_concat(acc, fs);
        }
        let close = self.str_ptr(")");
        acc = self.emit_str_concat(acc, close);
        self.emit_ret(format!("ret ptr {acc}"));

        let mut lines = Vec::new();
        lines.push(format!("define internal ptr @__i_show_{gname}(%struct.{gname} %v) {{"));
        lines.push("entry:".to_string());
        lines.extend(self.entry_allocas.drain(..));
        lines.extend(self.body.drain(..));
        lines.push("}".to_string());
        self.extra_functions.push(lines.join("\n"));

        self.reg_id = saved_reg;
        self.lbl_id = saved_lbl;
        self.entry_allocas = saved_allocas;
        self.body = saved_body;
        self.terminated = saved_term;
    }

    fn ensure_group_json(&mut self, gname: &str) {
        if self.emitted_json.contains(gname) {
            return;
        }
        self.emitted_json.insert(gname.to_string());
        self.uses_json_escape = true;
        let fields = self.groups.get(gname).cloned().unwrap_or_default();

        let saved_reg = self.reg_id;
        let saved_lbl = self.lbl_id;
        let saved_allocas = std::mem::take(&mut self.entry_allocas);
        let saved_body = std::mem::take(&mut self.body);
        let saved_term = self.terminated;

        self.reg_id = 0;
        self.lbl_id = 0;
        self.terminated = false;

        let sv = self.alloc_entry(&format!("%struct.{gname}"));
        self.emit(format!("store %struct.{gname} %v, ptr {sv}"));
        let mut acc = self.str_ptr("{");
        for (i, field) in fields.iter().enumerate() {
            let key_hdr = if i == 0 {
                format!("\"{}\":", field.name)
            } else {
                format!(",\"{}\":", field.name)
            };
            let kh_p = self.str_ptr(&key_hdr);
            acc = self.emit_str_concat(acc, kh_p);
            let fp = self.next_reg();
            let fv = self.next_reg();
            self.emit(format!("{fp} = getelementptr inbounds %struct.{gname}, ptr {sv}, i32 0, i32 {i}"));
            self.emit(format!("{fv} = load {}, ptr {fp}", field.ty.llvm_name()));
            let fs = match &field.ty {
                Type::Str => {
                    let q1 = self.str_ptr("\"");
                    let esc = self.next_reg();
                    self.emit(format!("{esc} = call ptr @__i_json_escape(ptr {fv})"));
                    let q2 = self.str_ptr("\"");
                    let tmp = self.emit_str_concat(q1, esc);
                    self.emit_str_concat(tmp, q2)
                }
                Type::Group(sub) => {
                    self.ensure_group_json(sub);
                    let r = self.next_reg();
                    self.emit(format!("{r} = call ptr @__i_json_{sub}(%struct.{sub} {fv})"));
                    r
                }
                other => self.emit_to_str(fv, other),
            };
            acc = self.emit_str_concat(acc, fs);
        }
        let close = self.str_ptr("}");
        acc = self.emit_str_concat(acc, close);
        self.emit_ret(format!("ret ptr {acc}"));

        let mut lines = Vec::new();
        lines.push(format!("define internal ptr @__i_json_{gname}(%struct.{gname} %v) {{"));
        lines.push("entry:".to_string());
        lines.extend(self.entry_allocas.drain(..));
        lines.extend(self.body.drain(..));
        lines.push("}".to_string());
        self.extra_functions.push(lines.join("\n"));

        self.reg_id = saved_reg;
        self.lbl_id = saved_lbl;
        self.entry_allocas = saved_allocas;
        self.body = saved_body;
        self.terminated = saved_term;
    }

    fn coerce(&mut self, reg: String, from: &Type, to: &Type) -> String {
        if from == to {
            return reg;
        }
        if *from == Type::Void || *to == Type::Void {
            return reg;
        }
        if from.is_pointer_like() && to.is_pointer_like() {
            return reg;
        }
        let r = self.next_reg();
        let inst = match (from, to) {
            (f, t) if f.is_int() && t.is_int() => {
                if f.bit_width() > t.bit_width() {
                    format!("{r} = trunc {} {reg} to {}", f.llvm_name(), t.llvm_name())
                } else if f.bit_width() < t.bit_width() {
                    let op = if f.is_unsigned_int() { "zext" } else { "sext" };
                    format!("{r} = {op} {} {reg} to {}", f.llvm_name(), t.llvm_name())
                } else {
                    return reg;
                }
            }
            (f, t) if f.is_signed_int() && t.is_float() => {
                format!("{r} = sitofp {} {reg} to {}", f.llvm_name(), t.llvm_name())
            }
            (f, t) if f.is_unsigned_int() && t.is_float() => {
                format!("{r} = uitofp {} {reg} to {}", f.llvm_name(), t.llvm_name())
            }
            (f, t) if f.is_float() && t.is_signed_int() => {
                format!("{r} = fptosi {} {reg} to {}", f.llvm_name(), t.llvm_name())
            }
            (f, t) if f.is_float() && t.is_unsigned_int() => {
                format!("{r} = fptoui {} {reg} to {}", f.llvm_name(), t.llvm_name())
            }
            (Type::Float64, Type::Float32) => format!("{r} = fptrunc double {reg} to float"),
            (Type::Float32, Type::Float64) => format!("{r} = fpext float {reg} to double"),
            (Type::Bool, t) if t.is_int() => format!("{r} = zext i1 {reg} to {}", t.llvm_name()),
            (f, Type::Bool) if f.is_int() => format!("{r} = icmp ne {} {reg}, 0", f.llvm_name()),
            (f, t) if f.is_int() && t.is_pointer_like() => {
                format!("{r} = inttoptr {} {reg} to ptr", f.llvm_name())
            }
            (f, t) if f.is_pointer_like() && t.is_int() => {
                format!("{r} = ptrtoint ptr {reg} to {}", t.llvm_name())
            }
            _ => return reg,
        };
        self.emit(inst);
        r
    }

    fn zero_value(ty: &Type) -> &'static str {
        match ty {
            Type::Float32 | Type::Float64 => "0.0",
            Type::Bool => "false",
            Type::Str | Type::RawPtr | Type::Ptr(_) | Type::Mem => "null",
            Type::List(_) | Type::Group(_) => "zeroinitializer",
            _ => "0",
        }
    }

    fn emit_print_value(&mut self, val: String, ty: &Type, newline: bool) {
        self.decls.declare_printf();
        if self.uses_mock_io {
            let s = self.emit_to_str(val, ty);
            let md = self.next_reg();
            let is_m = self.next_reg();
            let mock_lbl = self.next_lbl("say.mock");
            let real_lbl = self.next_lbl("say.real");
            let end_lbl = self.next_lbl("say.end");
            self.emit(format!("{md} = load i64, ptr @__i_mio_depth"));
            self.emit(format!("{is_m} = icmp sgt i64 {md}, 0"));
            self.emit_cond_br(&is_m, &mock_lbl, &real_lbl);

            self.start_block(&mock_lbl);
            self.emit(format!("call void @__i_mock_io_append(ptr {s})"));
            if newline {
                let nl = self.str_ptr("\n");
                self.emit(format!("call void @__i_mock_io_append(ptr {nl})"));
            }
            self.emit_br(&end_lbl);

            self.start_block(&real_lbl);
            let fmt = self.str_ptr(if newline { "%s\n" } else { "%s" });
            let c = self.next_reg();
            self.emit(format!("{c} = call i32 (ptr, ...) @printf(ptr {fmt}, ptr {s})"));
            self.emit_br(&end_lbl);

            self.start_block(&end_lbl);
            return;
        }
        let suffix = if newline { "\n" } else { "" };
        match ty {
            Type::Group(gname) => {
                self.ensure_group_show(gname);
                let s = self.next_reg();
                self.emit(format!("{s} = call ptr @__i_show_{gname}(%struct.{gname} {val})"));
                let fmt = self.str_ptr(&format!("%s{suffix}"));
                let c = self.next_reg();
                self.emit(format!("{c} = call i32 (ptr, ...) @printf(ptr {fmt}, ptr {s})"));
            }
            Type::Bool => {
                let t_str = self.str_ptr(&format!("true{suffix}"));
                let f_str = self.str_ptr(&format!("false{suffix}"));
                let sel = self.next_reg();
                self.emit(format!("{sel} = select i1 {val}, ptr {t_str}, ptr {f_str}"));
                let fmt = self.str_ptr("%s");
                let c = self.next_reg();
                self.emit(format!("{c} = call i32 (ptr, ...) @printf(ptr {fmt}, ptr {sel})"));
            }
            Type::Int8 | Type::Int16 => {
                let ext = self.next_reg();
                self.emit(format!("{ext} = sext {} {val} to i32", ty.llvm_name()));
                let fmt = self.str_ptr(&format!("%d{suffix}"));
                let c = self.next_reg();
                self.emit(format!("{c} = call i32 (ptr, ...) @printf(ptr {fmt}, i32 {ext})"));
            }
            Type::UInt8 => {
                let ext = self.next_reg();
                self.emit(format!("{ext} = zext i8 {val} to i32"));
                let fmt = self.str_ptr(&format!("%u{suffix}"));
                let c = self.next_reg();
                self.emit(format!("{c} = call i32 (ptr, ...) @printf(ptr {fmt}, i32 {ext})"));
            }
            Type::Float32 => {
                let ext = self.next_reg();
                self.emit(format!("{ext} = fpext float {val} to double"));
                let fmt = self.str_ptr(&format!("%g{suffix}"));
                let c = self.next_reg();
                self.emit(format!("{c} = call i32 (ptr, ...) @printf(ptr {fmt}, double {ext})"));
            }
            Type::Str => {
                let fmt = self.str_ptr(&format!("%s{suffix}"));
                let c = self.next_reg();
                self.emit(format!("{c} = call i32 (ptr, ...) @printf(ptr {fmt}, ptr {val})"));
            }
            _ => {
                let spec = printf_spec(ty);
                let fmt = self.str_ptr(&format!("{spec}{suffix}"));
                let c = self.next_reg();
                self.emit(format!(
                    "{c} = call i32 (ptr, ...) @printf(ptr {fmt}, {} {val})",
                    ty.llvm_name()
                ));
            }
        }
    }

    fn emit_say(&mut self, expr: &Expr) {
        if let ExprKind::Interp(parts) = &expr.kind {
            for part in parts {
                match part {
                    InterpPart::Text(t) => {
                        if !t.is_empty() {
                            let p = self.str_ptr(t);
                            self.emit_print_value(p, &Type::Str, false);
                        }
                    }
                    InterpPart::Expr(e) => {
                        let (v, t) = self.emit_expr(e);
                        self.emit_print_value(v, &t, false);
                    }
                }
            }
            let nl = self.str_ptr("\n");
            self.emit_print_value(nl, &Type::Str, false);
        } else {
            let (v, t) = self.emit_expr(expr);
            self.emit_print_value(v, &t, true);
        }
    }

    fn emit_str_concat(&mut self, left: String, right: String) -> String {
        self.decls.declare_strlen();
        self.decls.declare_malloc();
        self.decls.declare_memcpy();
        let la = self.next_reg();
        let lb = self.next_reg();
        let sum = self.next_reg();
        let total = self.next_reg();
        let buf = self.next_reg();
        let tail = self.next_reg();
        let end = self.next_reg();
        self.emit(format!("{la} = call i64 @strlen(ptr {left})"));
        self.emit(format!("{lb} = call i64 @strlen(ptr {right})"));
        self.emit(format!("{sum} = add i64 {la}, {lb}"));
        self.emit(format!("{total} = add i64 {sum}, 1"));
        self.emit(format!("{buf} = call ptr @malloc(i64 {total})"));
        self.emit(format!("call ptr @memcpy(ptr {buf}, ptr {left}, i64 {la})"));
        self.emit(format!("{tail} = getelementptr inbounds i8, ptr {buf}, i64 {la}"));
        self.emit(format!("call ptr @memcpy(ptr {tail}, ptr {right}, i64 {lb})"));
        self.emit(format!("{end} = getelementptr inbounds i8, ptr {buf}, i64 {sum}"));
        self.emit(format!("store i8 0, ptr {end}"));
        buf
    }

    fn emit_interp_to_str(&mut self, parts: &[InterpPart]) -> String {
        let mut acc = self.str_ptr("");
        for part in parts {
            let chunk = match part {
                InterpPart::Text(t) => self.str_ptr(t),
                InterpPart::Expr(e) => {
                    let (v, t) = self.emit_expr(e);
                    self.emit_to_str(v, &t)
                }
            };
            acc = self.emit_str_concat(acc, chunk);
        }
        acc
    }

    fn emit_to_str(&mut self, val: String, ty: &Type) -> String {
        if *ty == Type::Str {
            return val;
        }
        if let Type::Group(gname) = ty {
            self.ensure_group_show(gname);
            let r = self.next_reg();
            self.emit(format!("{r} = call ptr @__i_show_{gname}(%struct.{gname} {val})"));
            return r;
        }
        if *ty == Type::Bool {
            let t_s = self.str_ptr("true");
            let f_s = self.str_ptr("false");
            let r = self.next_reg();
            self.emit(format!("{r} = select i1 {val}, ptr {t_s}, ptr {f_s}"));
            return r;
        }
        self.decls.declare_malloc();
        self.decls.declare_snprintf();
        let buf = self.next_reg();
        self.emit(format!("{buf} = call ptr @malloc(i64 64)"));
        match ty {
            Type::Int8 | Type::Int16 => {
                let ext = self.next_reg();
                self.emit(format!("{ext} = sext {} {val} to i32", ty.llvm_name()));
                let fmt = self.str_ptr("%d");
                let c = self.next_reg();
                self.emit(format!("{c} = call i32 (ptr, i64, ptr, ...) @snprintf(ptr {buf}, i64 64, ptr {fmt}, i32 {ext})"));
            }
            Type::UInt8 => {
                let ext = self.next_reg();
                self.emit(format!("{ext} = zext i8 {val} to i32"));
                let fmt = self.str_ptr("%u");
                let c = self.next_reg();
                self.emit(format!("{c} = call i32 (ptr, i64, ptr, ...) @snprintf(ptr {buf}, i64 64, ptr {fmt}, i32 {ext})"));
            }
            Type::Float32 => {
                let ext = self.next_reg();
                self.emit(format!("{ext} = fpext float {val} to double"));
                let fmt = self.str_ptr("%g");
                let c = self.next_reg();
                self.emit(format!("{c} = call i32 (ptr, i64, ptr, ...) @snprintf(ptr {buf}, i64 64, ptr {fmt}, double {ext})"));
            }
            _ => {
                let fmt = self.str_ptr(printf_spec(ty));
                let c = self.next_reg();
                self.emit(format!(
                    "{c} = call i32 (ptr, i64, ptr, ...) @snprintf(ptr {buf}, i64 64, ptr {fmt}, {} {val})",
                    ty.llvm_name()
                ));
            }
        }
        buf
    }

    /// Reads one line from stdin using portable ISO C `getchar()` (works on Linux, macOS, Windows).
    fn emit_ask(&mut self, prompt: &Expr) -> String {
        let (p_val, _) = self.emit_expr(prompt);
        self.emit_print_value(p_val, &Type::Str, false);
        self.decls.declare_fflush();
        self.decls.declare_malloc();
        self.decls.declare_realloc();
        self.decls.declare_getchar();
        let fc = self.next_reg();
        self.emit(format!("{fc} = call i32 @fflush(ptr null)"));

        let buf_slot = self.alloc_entry("ptr");
        let len_slot = self.alloc_entry("i64");
        let cap_slot = self.alloc_entry("i64");
        let init_buf = self.next_reg();
        self.emit(format!("{init_buf} = call ptr @malloc(i64 256)"));
        self.emit(format!("store ptr {init_buf}, ptr {buf_slot}"));
        self.emit(format!("store i64 0, ptr {len_slot}"));
        self.emit(format!("store i64 256, ptr {cap_slot}"));

        let loop_lbl = self.next_lbl("ask.loop");
        let check_cr = self.next_lbl("ask.cr");
        let store_lbl = self.next_lbl("ask.store");
        let grow_lbl = self.next_lbl("ask.grow");
        let write_lbl = self.next_lbl("ask.write");
        let done_lbl = self.next_lbl("ask.done");

        self.emit_br(&loop_lbl);
        self.start_block(&loop_lbl);
        let ch = self.next_reg();
        let is_eof = self.next_reg();
        let is_nl = self.next_reg();
        let is_stop = self.next_reg();
        self.emit(format!("{ch} = call i32 @getchar()"));
        self.emit(format!("{is_eof} = icmp eq i32 {ch}, -1"));
        self.emit(format!("{is_nl} = icmp eq i32 {ch}, 10"));
        self.emit(format!("{is_stop} = or i1 {is_eof}, {is_nl}"));
        self.emit_cond_br(&is_stop, &done_lbl, &check_cr);

        self.start_block(&check_cr);
        let is_cr = self.next_reg();
        self.emit(format!("{is_cr} = icmp eq i32 {ch}, 13"));
        self.emit_cond_br(&is_cr, &loop_lbl, &store_lbl);

        self.start_block(&store_lbl);
        let cur_len = self.next_reg();
        let cur_cap = self.next_reg();
        let need_len = self.next_reg();
        let need_grow = self.next_reg();
        self.emit(format!("{cur_len} = load i64, ptr {len_slot}"));
        self.emit(format!("{cur_cap} = load i64, ptr {cap_slot}"));
        self.emit(format!("{need_len} = add i64 {cur_len}, 2"));
        self.emit(format!("{need_grow} = icmp sge i64 {need_len}, {cur_cap}"));
        self.emit_cond_br(&need_grow, &grow_lbl, &write_lbl);

        self.start_block(&grow_lbl);
        let old_b = self.next_reg();
        let new_cap = self.next_reg();
        let new_b = self.next_reg();
        self.emit(format!("{old_b} = load ptr, ptr {buf_slot}"));
        self.emit(format!("{new_cap} = mul i64 {cur_cap}, 2"));
        self.emit(format!("{new_b} = call ptr @realloc(ptr {old_b}, i64 {new_cap})"));
        self.emit(format!("store ptr {new_b}, ptr {buf_slot}"));
        self.emit(format!("store i64 {new_cap}, ptr {cap_slot}"));
        self.emit_br(&write_lbl);

        self.start_block(&write_lbl);
        let active_b = self.next_reg();
        let dst = self.next_reg();
        let byte = self.next_reg();
        let next_len = self.next_reg();
        self.emit(format!("{active_b} = load ptr, ptr {buf_slot}"));
        self.emit(format!("{dst} = getelementptr inbounds i8, ptr {active_b}, i64 {cur_len}"));
        self.emit(format!("{byte} = trunc i32 {ch} to i8"));
        self.emit(format!("store i8 {byte}, ptr {dst}"));
        self.emit(format!("{next_len} = add i64 {cur_len}, 1"));
        self.emit(format!("store i64 {next_len}, ptr {len_slot}"));
        self.emit_br(&loop_lbl);

        self.start_block(&done_lbl);
        let final_b = self.next_reg();
        let final_len = self.next_reg();
        let nul_p = self.next_reg();
        self.emit(format!("{final_b} = load ptr, ptr {buf_slot}"));
        self.emit(format!("{final_len} = load i64, ptr {len_slot}"));
        self.emit(format!("{nul_p} = getelementptr inbounds i8, ptr {final_b}, i64 {final_len}"));
        self.emit(format!("store i8 0, ptr {nul_p}"));
        final_b
    }

    fn emit_bounds_check(&mut self, idx: &str, len: &str, msg: &str) {
        self.decls.declare_printf();
        self.decls.declare_exit();
        let neg = self.next_reg();
        let high = self.next_reg();
        let oob = self.next_reg();
        let fail_lbl = self.next_lbl("bounds.fail");
        let ok_lbl = self.next_lbl("bounds.ok");
        self.emit(format!("{neg} = icmp slt i64 {idx}, 0"));
        self.emit(format!("{high} = icmp sge i64 {idx}, {len}"));
        self.emit(format!("{oob} = or i1 {neg}, {high}"));
        self.emit_cond_br(&oob, &fail_lbl, &ok_lbl);

        self.start_block(&fail_lbl);
        let fmt = self.str_ptr(msg);
        let c = self.next_reg();
        self.emit(format!("{c} = call i32 (ptr, ...) @printf(ptr {fmt}, i64 {idx}, i64 {len})"));
        self.emit("call void @exit(i32 1)");
        self.emit("unreachable");
        self.terminated = true;

        self.start_block(&ok_lbl);
    }

    fn emit_list_add(&mut self, list_slot: &str, elem_ty: &Type, val: String, val_ty: &Type) {
        self.uses_list = true;
        self.decls.declare_malloc();
        self.decls.declare_realloc();
        let cv = self.coerce(val, val_ty, elem_ty);
        let elem_size = elem_ty.byte_size(&self.groups).max(1);
        let data_pp = self.next_reg();
        let len_p = self.next_reg();
        let cap_p = self.next_reg();
        self.emit(format!("{data_pp} = getelementptr inbounds %struct.IList, ptr {list_slot}, i32 0, i32 0"));
        self.emit(format!("{len_p} = getelementptr inbounds %struct.IList, ptr {list_slot}, i32 0, i32 1"));
        self.emit(format!("{cap_p} = getelementptr inbounds %struct.IList, ptr {list_slot}, i32 0, i32 2"));
        let cur_len = self.next_reg();
        let cur_cap = self.next_reg();
        let full = self.next_reg();
        self.emit(format!("{cur_len} = load i64, ptr {len_p}"));
        self.emit(format!("{cur_cap} = load i64, ptr {cap_p}"));
        self.emit(format!("{full} = icmp sge i64 {cur_len}, {cur_cap}"));

        let grow_lbl = self.next_lbl("list.grow");
        let push_lbl = self.next_lbl("list.push");
        self.emit_cond_br(&full, &grow_lbl, &push_lbl);

        self.start_block(&grow_lbl);
        let is_zero = self.next_reg();
        let doubled = self.next_reg();
        let new_cap = self.next_reg();
        let bytes = self.next_reg();
        let alloc_first = self.next_lbl("list.alloc");
        let realloc_lbl = self.next_lbl("list.realloc");
        self.emit(format!("{is_zero} = icmp eq i64 {cur_cap}, 0"));
        self.emit(format!("{doubled} = mul i64 {cur_cap}, 2"));
        self.emit(format!("{new_cap} = select i1 {is_zero}, i64 8, i64 {doubled}"));
        self.emit(format!("{bytes} = mul i64 {new_cap}, {elem_size}"));
        self.emit_cond_br(&is_zero, &alloc_first, &realloc_lbl);

        self.start_block(&alloc_first);
        let fresh = self.next_reg();
        self.emit(format!("{fresh} = call ptr @malloc(i64 {bytes})"));
        self.emit(format!("store ptr {fresh}, ptr {data_pp}"));
        self.emit(format!("store i64 {new_cap}, ptr {cap_p}"));
        self.emit_br(&push_lbl);

        self.start_block(&realloc_lbl);
        let old_p = self.next_reg();
        let grown = self.next_reg();
        self.emit(format!("{old_p} = load ptr, ptr {data_pp}"));
        self.emit(format!("{grown} = call ptr @realloc(ptr {old_p}, i64 {bytes})"));
        self.emit(format!("store ptr {grown}, ptr {data_pp}"));
        self.emit(format!("store i64 {new_cap}, ptr {cap_p}"));
        self.emit_br(&push_lbl);

        self.start_block(&push_lbl);
        let data_p = self.next_reg();
        let slot_p = self.next_reg();
        let new_len = self.next_reg();
        self.emit(format!("{data_p} = load ptr, ptr {data_pp}"));
        self.emit(format!(
            "{slot_p} = getelementptr inbounds {}, ptr {data_p}, i64 {cur_len}",
            elem_ty.llvm_name()
        ));
        self.emit(format!("store {} {cv}, ptr {slot_p}", elem_ty.llvm_name()));
        self.emit(format!("{new_len} = add i64 {cur_len}, 1"));
        self.emit(format!("store i64 {new_len}, ptr {len_p}"));
    }

    fn emit_lvalue_ptr(&mut self, expr: &Expr) -> Option<(String, Type, bool)> {
        match &expr.kind {
            ExprKind::Ident(name) => self.lookup(name).map(|s| (s.ptr, s.ty, false)),
            ExprKind::Field { target, field } => {
                let (base_ptr, base_ty, _) = self.emit_lvalue_ptr(target)?;
                if let Type::Group(gname) = base_ty {
                    let fields = self.groups.get(&gname)?.clone();
                    let idx = fields.iter().position(|f| &f.name == field)?;
                    let fty = fields[idx].ty.clone();
                    let gep = self.next_reg();
                    self.emit(format!(
                        "{gep} = getelementptr inbounds %struct.{gname}, ptr {base_ptr}, i32 0, i32 {idx}"
                    ));
                    Some((gep, fty, false))
                } else {
                    None
                }
            }
            ExprKind::Index { target, index } => {
                let (idx_v, idx_t) = self.emit_expr(index);
                let idx64 = self.coerce(idx_v, &idx_t, &Type::Int64);
                let (t_val, t_ty) = self.emit_expr_or_slot(target);
                match t_ty {
                    Type::List(elem) => {
                        let data_pp = self.next_reg();
                        let len_p = self.next_reg();
                        let len_v = self.next_reg();
                        self.emit(format!("{data_pp} = getelementptr inbounds %struct.IList, ptr {t_val}, i32 0, i32 0"));
                        self.emit(format!("{len_p} = getelementptr inbounds %struct.IList, ptr {t_val}, i32 0, i32 1"));
                        self.emit(format!("{len_v} = load i64, ptr {len_p}"));
                        self.emit_bounds_check(
                            &idx64,
                            &len_v,
                            "runtime error: list index %lld out of bounds (length %lld)\n",
                        );
                        let data_p = self.next_reg();
                        let elem_p = self.next_reg();
                        self.emit(format!("{data_p} = load ptr, ptr {data_pp}"));
                        self.emit(format!(
                            "{elem_p} = getelementptr inbounds {}, ptr {data_p}, i64 {idx64}",
                            elem.llvm_name()
                        ));
                        Some((elem_p, *elem, false))
                    }
                    Type::Ptr(elem) => {
                        let elem_p = self.next_reg();
                        self.emit(format!(
                            "{elem_p} = getelementptr inbounds {}, ptr {t_val}, i64 {idx64}",
                            elem.llvm_name()
                        ));
                        Some((elem_p, *elem, false))
                    }
                    Type::RawPtr | Type::Mem => {
                        let byte_p = self.next_reg();
                        self.emit(format!(
                            "{byte_p} = getelementptr inbounds i8, ptr {t_val}, i64 {idx64}"
                        ));
                        Some((byte_p, Type::Int64, true))
                    }
                    _ => None,
                }
            }
            ExprKind::ValueAt(ptr_expr) => {
                let (p, pt) = self.emit_expr(ptr_expr);
                match pt {
                    Type::Ptr(inner) => Some((p, *inner, false)),
                    Type::RawPtr | Type::Mem => Some((p, Type::Int64, true)),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Returns a pointer to a List slot (avoiding copying the struct) or the value itself.
    fn emit_expr_or_slot(&mut self, expr: &Expr) -> (String, Type) {
        if let ExprKind::Ident(name) = &expr.kind {
            if let Some(slot) = self.lookup(name) {
                if matches!(slot.ty, Type::List(_)) {
                    return (slot.ptr, slot.ty);
                }
            }
        }
        let (v, t) = self.emit_expr(expr);
        if matches!(t, Type::List(_)) {
            let tmp = self.alloc_entry("%struct.IList");
            self.emit(format!("store %struct.IList {v}, ptr {tmp}"));
            (tmp, t)
        } else {
            (v, t)
        }
    }

    fn emit_binary_op(&mut self, op: &BinaryOp, lv: String, lt: &Type, rv: String, rt: &Type) -> (String, Type) {
        if matches!(op, BinaryOp::Add) && *lt == Type::Str && *rt == Type::Str {
            return (self.emit_str_concat(lv, rv), Type::Str);
        }
        if matches!(op, BinaryOp::Eq | BinaryOp::Neq) && *lt == Type::Str && *rt == Type::Str {
            self.decls.declare_strcmp();
            let diff = self.next_reg();
            let r = self.next_reg();
            let pred = if matches!(op, BinaryOp::Eq) { "eq" } else { "ne" };
            self.emit(format!("{diff} = call i32 @strcmp(ptr {lv}, ptr {rv})"));
            self.emit(format!("{r} = icmp {pred} i32 {diff}, 0"));
            return (r, Type::Bool);
        }
        if matches!(op, BinaryOp::Eq | BinaryOp::Neq) {
            if let (Type::Group(ga), Type::Group(gb)) = (lt, rt) {
                if ga == gb {
                    self.ensure_group_eq(ga);
                    let eq = self.next_reg();
                    self.emit(format!("{eq} = call i1 @__i_eq_{ga}(%struct.{ga} {lv}, %struct.{ga} {rv})"));
                    if matches!(op, BinaryOp::Eq) {
                        return (eq, Type::Bool);
                    }
                    let neq = self.next_reg();
                    self.emit(format!("{neq} = xor i1 {eq}, true"));
                    return (neq, Type::Bool);
                }
            }
        }
        if matches!(op, BinaryOp::Eq | BinaryOp::Neq) && lt.is_pointer_like() && rt.is_pointer_like() {
            let r = self.next_reg();
            let pred = if matches!(op, BinaryOp::Eq) { "eq" } else { "ne" };
            self.emit(format!("{r} = icmp {pred} ptr {lv}, {rv}"));
            return (r, Type::Bool);
        }
        let common = promote_numeric(lt, rt);
        let l = self.coerce(lv, lt, &common);
        let r = self.coerce(rv, rt, &common);
        let out = self.next_reg();
        let is_float = common.is_float();
        let is_unsigned = common.is_unsigned_int();
        let llvm_ty = common.llvm_name();

        let (inst, res_ty) = match op {
            BinaryOp::Add => (format!("{} {llvm_ty} {l}, {r}", if is_float { "fadd" } else { "add" }), common),
            BinaryOp::Sub => (format!("{} {llvm_ty} {l}, {r}", if is_float { "fsub" } else { "sub" }), common),
            BinaryOp::Mul => (format!("{} {llvm_ty} {l}, {r}", if is_float { "fmul" } else { "mul" }), common),
            BinaryOp::Div => {
                let op_name = if is_float { "fdiv" } else if is_unsigned { "udiv" } else { "sdiv" };
                (format!("{op_name} {llvm_ty} {l}, {r}"), common)
            }
            BinaryOp::Mod => {
                let op_name = if is_float { "frem" } else if is_unsigned { "urem" } else { "srem" };
                (format!("{op_name} {llvm_ty} {l}, {r}"), common)
            }
            BinaryOp::Eq => {
                let line = if is_float { format!("fcmp oeq {llvm_ty} {l}, {r}") } else { format!("icmp eq {llvm_ty} {l}, {r}") };
                (line, Type::Bool)
            }
            BinaryOp::Neq => {
                let line = if is_float { format!("fcmp one {llvm_ty} {l}, {r}") } else { format!("icmp ne {llvm_ty} {l}, {r}") };
                (line, Type::Bool)
            }
            BinaryOp::Lt => {
                let line = if is_float { format!("fcmp olt {llvm_ty} {l}, {r}") } else if is_unsigned { format!("icmp ult {llvm_ty} {l}, {r}") } else { format!("icmp slt {llvm_ty} {l}, {r}") };
                (line, Type::Bool)
            }
            BinaryOp::Lte => {
                let line = if is_float { format!("fcmp ole {llvm_ty} {l}, {r}") } else if is_unsigned { format!("icmp ule {llvm_ty} {l}, {r}") } else { format!("icmp sle {llvm_ty} {l}, {r}") };
                (line, Type::Bool)
            }
            BinaryOp::Gt => {
                let line = if is_float { format!("fcmp ogt {llvm_ty} {l}, {r}") } else if is_unsigned { format!("icmp ugt {llvm_ty} {l}, {r}") } else { format!("icmp sgt {llvm_ty} {l}, {r}") };
                (line, Type::Bool)
            }
            BinaryOp::Gte => {
                let line = if is_float { format!("fcmp oge {llvm_ty} {l}, {r}") } else if is_unsigned { format!("icmp uge {llvm_ty} {l}, {r}") } else { format!("icmp sge {llvm_ty} {l}, {r}") };
                (line, Type::Bool)
            }
            BinaryOp::And | BinaryOp::Or => ("add i1 0, 0".to_string(), Type::Bool),
        };
        self.emit(format!("{out} = {inst}"));
        (out, res_ty)
    }

    fn emit_expr(&mut self, expr: &Expr) -> (String, Type) {
        match &expr.kind {
            ExprKind::Int(v) => (v.to_string(), Type::Int64),
            ExprKind::Float(f) => {
                let s = if f.fract() == 0.0 && f.abs() < 1e15 {
                    format!("{f:.1}")
                } else {
                    format!("{f:?}")
                };
                (s, Type::Float64)
            }
            ExprKind::Bool(b) => (if *b { "true" } else { "false" }.to_string(), Type::Bool),
            ExprKind::Null => ("null".to_string(), Type::RawPtr),
            ExprKind::Str(s) => (self.str_ptr(s), Type::Str),
            ExprKind::Interp(parts) => (self.emit_interp_to_str(parts), Type::Str),
            ExprKind::Sizeof(ty) => (self.llvm_type_bytes(ty).to_string(), Type::Int64),
            ExprKind::Ident(name) | ExprKind::Move(name) => {
                if let Some(slot) = self.lookup(name) {
                    let r = self.next_reg();
                    self.emit(format!("{r} = load {}, ptr {}", slot.ty.llvm_name(), slot.ptr));
                    (r, slot.ty)
                } else {
                    ("0".to_string(), Type::Int64)
                }
            }
            ExprKind::List(items) => {
                self.uses_list = true;
                let list_slot = self.alloc_entry("%struct.IList");
                self.emit(format!("store %struct.IList zeroinitializer, ptr {list_slot}"));
                let mut elem_ty = Type::Int64;
                let mut vals = Vec::new();
                for item in items {
                    let (v, t) = self.emit_expr(item);
                    if vals.is_empty() {
                        elem_ty = t.clone();
                    } else if elem_ty.is_numeric() && t.is_numeric() {
                        elem_ty = promote_numeric(&elem_ty, &t);
                    }
                    vals.push((v, t));
                }
                for (v, t) in vals {
                    self.emit_list_add(&list_slot, &elem_ty, v, &t);
                }
                let out = self.next_reg();
                self.emit(format!("{out} = load %struct.IList, ptr {list_slot}"));
                (out, Type::List(Box::new(elem_ty)))
            }
            ExprKind::Unary { op, operand } => {
                let (v, t) = self.emit_expr(operand);
                let r = self.next_reg();
                match op {
                    UnaryOp::Neg => {
                        if t.is_float() {
                            self.emit(format!("{r} = fneg {} {v}", t.llvm_name()));
                        } else {
                            self.emit(format!("{r} = sub {} 0, {v}", t.llvm_name()));
                        }
                        (r, t)
                    }
                    UnaryOp::Not => {
                        self.emit(format!("{r} = xor i1 {v}, true"));
                        (r, Type::Bool)
                    }
                }
            }
            ExprKind::Binary { op: BinaryOp::And, left, right } => {
                let res_slot = self.alloc_entry("i1");
                let (lv, _) = self.emit_expr(left);
                let rhs_lbl = self.next_lbl("and.rhs");
                let short_lbl = self.next_lbl("and.short");
                let end_lbl = self.next_lbl("and.end");
                self.emit_cond_br(&lv, &rhs_lbl, &short_lbl);

                self.start_block(&short_lbl);
                self.emit(format!("store i1 false, ptr {res_slot}"));
                self.emit_br(&end_lbl);

                self.start_block(&rhs_lbl);
                let (rv, _) = self.emit_expr(right);
                self.emit(format!("store i1 {rv}, ptr {res_slot}"));
                self.emit_br(&end_lbl);

                self.start_block(&end_lbl);
                let out = self.next_reg();
                self.emit(format!("{out} = load i1, ptr {res_slot}"));
                (out, Type::Bool)
            }
            ExprKind::Binary { op: BinaryOp::Or, left, right } => {
                if self.is_fallible_expr(left) {
                    if let ExprKind::Call { callee, args } = &left.kind {
                        return self.emit_fallible_or(callee, args, right);
                    }
                }
                let res_slot = self.alloc_entry("i1");
                let (lv, _) = self.emit_expr(left);
                let short_lbl = self.next_lbl("or.short");
                let rhs_lbl = self.next_lbl("or.rhs");
                let end_lbl = self.next_lbl("or.end");
                self.emit_cond_br(&lv, &short_lbl, &rhs_lbl);

                self.start_block(&short_lbl);
                self.emit(format!("store i1 true, ptr {res_slot}"));
                self.emit_br(&end_lbl);

                self.start_block(&rhs_lbl);
                let (rv, _) = self.emit_expr(right);
                self.emit(format!("store i1 {rv}, ptr {res_slot}"));
                self.emit_br(&end_lbl);

                self.start_block(&end_lbl);
                let out = self.next_reg();
                self.emit(format!("{out} = load i1, ptr {res_slot}"));
                (out, Type::Bool)
            }
            ExprKind::Binary { op, left, right } => {
                let (lv, lt) = self.emit_expr(left);
                let (rv, rt) = self.emit_expr(right);
                self.emit_binary_op(op, lv, &lt, rv, &rt)
            }
            ExprKind::Cast { expr: inner, target } => {
                let (v, ft) = self.emit_expr(inner);
                let r = self.coerce(v, &ft, target);
                (r, target.clone())
            }
            ExprKind::Ask(prompt) => (self.emit_ask(prompt), Type::Str),
            ExprKind::AddressOf(target) => {
                if let Some((ptr, ty, _)) = self.emit_lvalue_ptr(target) {
                    if ty == Type::Mem {
                        (ptr, Type::RawPtr)
                    } else {
                        (ptr, Type::Ptr(Box::new(ty)))
                    }
                } else {
                    ("null".to_string(), Type::RawPtr)
                }
            }
            ExprKind::ValueAt(ptr_expr) => {
                let (p, pt) = self.emit_expr(ptr_expr);
                match pt {
                    Type::Ptr(inner) => {
                        let r = self.next_reg();
                        self.emit(format!("{r} = load {}, ptr {p}", inner.llvm_name()));
                        (r, *inner)
                    }
                    Type::RawPtr | Type::Mem => {
                        let b = self.next_reg();
                        let z = self.next_reg();
                        self.emit(format!("{b} = load i8, ptr {p}"));
                        self.emit(format!("{z} = zext i8 {b} to i64"));
                        (z, Type::Int64)
                    }
                    _ => ("0".to_string(), Type::Int64),
                }
            }
            ExprKind::Index { .. } => {
                if let Some((ptr, ty, is_byte)) = self.emit_lvalue_ptr(expr) {
                    if is_byte {
                        let b = self.next_reg();
                        let z = self.next_reg();
                        self.emit(format!("{b} = load i8, ptr {ptr}"));
                        self.emit(format!("{z} = zext i8 {b} to i64"));
                        (z, Type::Int64)
                    } else {
                        let r = self.next_reg();
                        self.emit(format!("{r} = load {}, ptr {ptr}", ty.llvm_name()));
                        (r, ty)
                    }
                } else {
                    ("0".to_string(), Type::Int64)
                }
            }
            ExprKind::ChoiceInit { choice_name, variant, args } => {
                self.emit_choice_init(choice_name, variant, args)
            }
            ExprKind::Field { target, field } => {
                if let ExprKind::Ident(cname) = &target.kind {
                    if self.lookup(cname).is_none() && self.choices.contains_key(cname) {
                        return self.emit_choice_init(cname, field, &[]);
                    }
                }
                let (t_val, t_ty) = self.emit_expr_or_slot(target);
                match t_ty {
                    Type::List(_) if field == "len" => {
                        let len_p = self.next_reg();
                        let len_v = self.next_reg();
                        self.emit(format!("{len_p} = getelementptr inbounds %struct.IList, ptr {t_val}, i32 0, i32 1"));
                        self.emit(format!("{len_v} = load i64, ptr {len_p}"));
                        (len_v, Type::Int64)
                    }
                    Type::Str if field == "len" => {
                        self.decls.declare_strlen();
                        let len_v = self.next_reg();
                        self.emit(format!("{len_v} = call i64 @strlen(ptr {t_val})"));
                        (len_v, Type::Int64)
                    }
                    Type::Group(gname) => {
                        if let Some(fields) = self.groups.get(&gname).cloned() {
                            if let Some(idx) = fields.iter().position(|f| &f.name == field) {
                                let fty = fields[idx].ty.clone();
                                let tmp = self.alloc_entry(&format!("%struct.{gname}"));
                                self.emit(format!("store %struct.{gname} {t_val}, ptr {tmp}"));
                                let gep = self.next_reg();
                                let out = self.next_reg();
                                self.emit(format!(
                                    "{gep} = getelementptr inbounds %struct.{gname}, ptr {tmp}, i32 0, i32 {idx}"
                                ));
                                self.emit(format!("{out} = load {}, ptr {gep}", fty.llvm_name()));
                                return (out, fty);
                            }
                        }
                        ("0".to_string(), Type::Int64)
                    }
                    _ => ("0".to_string(), Type::Int64),
                }
            }
            ExprKind::Method { target, name, args } => {
                if let ExprKind::Ident(cname) = &target.kind {
                    if self.lookup(cname).is_none() && self.choices.contains_key(cname) {
                        let named: Vec<NamedArg> = args
                            .iter()
                            .cloned()
                            .map(|value| NamedArg { name: None, value })
                            .collect();
                        return self.emit_choice_init(cname, name, &named);
                    }
                }
                if let Some((list_slot, Type::List(elem), _)) = self.emit_lvalue_ptr(target) {
                    if name == "add" && !args.is_empty() {
                        let (v, t) = self.emit_expr(&args[0]);
                        self.emit_list_add(&list_slot, &elem, v, &t);
                        return (String::new(), Type::Void);
                    }
                    if name == "pop" {
                        let data_pp = self.next_reg();
                        let len_p = self.next_reg();
                        let cur_len = self.next_reg();
                        self.emit(format!("{data_pp} = getelementptr inbounds %struct.IList, ptr {list_slot}, i32 0, i32 0"));
                        self.emit(format!("{len_p} = getelementptr inbounds %struct.IList, ptr {list_slot}, i32 0, i32 1"));
                        self.emit(format!("{cur_len} = load i64, ptr {len_p}"));
                        let new_len = self.next_reg();
                        self.emit(format!("{new_len} = sub i64 {cur_len}, 1"));
                        self.emit_bounds_check(
                            &new_len,
                            &cur_len,
                            "runtime error: cannot pop from empty list (index %lld, length %lld)\n",
                        );
                        self.emit(format!("store i64 {new_len}, ptr {len_p}"));
                        let data_p = self.next_reg();
                        let elem_p = self.next_reg();
                        let val = self.next_reg();
                        self.emit(format!("{data_p} = load ptr, ptr {data_pp}"));
                        self.emit(format!(
                            "{elem_p} = getelementptr inbounds {}, ptr {data_p}, i64 {new_len}",
                            elem.llvm_name()
                        ));
                        self.emit(format!("{val} = load {}, ptr {elem_p}", elem.llvm_name()));
                        return (val, *elem);
                    }
                }
                (String::new(), Type::Void)
            }
            ExprKind::Try(inner) => {
                if let ExprKind::Call { callee, args } = &inner.kind {
                    self.emit_fallible_try(callee, args, inner.span.line)
                } else {
                    self.emit_expr(inner)
                }
            }
            ExprKind::Call { callee, args } => {
                // Group constructor
                if let Some(fields) = self.groups.get(callee).cloned() {
                    let slot = self.alloc_entry(&format!("%struct.{callee}"));
                    self.emit(format!("store %struct.{callee} zeroinitializer, ptr {slot}"));
                    for (idx, arg) in args.iter().enumerate() {
                        let (v, vt) = self.emit_expr(&arg.value);
                        let fi = match &arg.name {
                            Some(n) => fields.iter().position(|f| &f.name == n),
                            None => Some(idx),
                        };
                        if let Some(fi) = fi {
                            if let Some(field) = fields.get(fi) {
                                let cv = self.coerce(v, &vt, &field.ty);
                                let gep = self.next_reg();
                                self.emit(format!(
                                    "{gep} = getelementptr inbounds %struct.{callee}, ptr {slot}, i32 0, i32 {fi}"
                                ));
                                self.emit(format!("store {} {cv}, ptr {gep}", field.ty.llvm_name()));
                            }
                        }
                    }
                    let out = self.next_reg();
                    self.emit(format!("{out} = load %struct.{callee}, ptr {slot}"));
                    return (out, Type::Group(callee.clone()));
                }

                // Built-ins
                if let Some(builtin) = lookup_builtin(callee) {
                    return self.emit_builtin(builtin, args);
                }

                // User or external C function call
                let (val, ret, _can_fail) = self.emit_call_raw(callee, args);
                (val, ret)
            }
        }
    }

    fn emit_builtin(&mut self, builtin: BuiltinKind, args: &[crate::ast::NamedArg]) -> (String, Type) {
        match builtin {
            BuiltinKind::WriteFile | BuiltinKind::AppendFile => {
                self.decls.declare_fopen();
                self.decls.declare_fputs();
                self.decls.declare_fclose();
                let is_append = matches!(builtin, BuiltinKind::AppendFile);
                let mode_str = if is_append { "a" } else { "w" };
                let (path_v, _) = self.emit_expr(&args[0].value);
                let (text_v, _) = self.emit_expr(&args[1].value);
                let res_slot = self.alloc_entry("i1");
                let real_lbl = self.next_lbl("file.real");
                let ok_lbl = self.next_lbl("file.ok");
                let err_lbl = self.next_lbl("file.err");
                let end_lbl = self.next_lbl("file.end");

                if self.uses_mock_files {
                    let md = self.next_reg();
                    let is_m = self.next_reg();
                    let mock_lbl = self.next_lbl("file.mock");
                    self.emit(format!("{md} = load i64, ptr @__i_mf_depth"));
                    self.emit(format!("{is_m} = icmp sgt i64 {md}, 0"));
                    self.emit_cond_br(&is_m, &mock_lbl, &real_lbl);

                    self.start_block(&mock_lbl);
                    let mr = self.next_reg();
                    let app = if is_append { "true" } else { "false" };
                    self.emit(format!("{mr} = call i1 @__i_mock_file_write(ptr {path_v}, ptr {text_v}, i1 {app})"));
                    self.emit(format!("store i1 {mr}, ptr {res_slot}"));
                    self.emit_br(&end_lbl);
                    self.start_block(&real_lbl);
                }

                let mode = self.str_ptr(mode_str);
                let fp = self.next_reg();
                let is_null = self.next_reg();
                self.emit(format!("{fp} = call ptr @fopen(ptr {path_v}, ptr {mode})"));
                self.emit(format!("{is_null} = icmp eq ptr {fp}, null"));
                self.emit_cond_br(&is_null, &err_lbl, &ok_lbl);

                self.start_block(&err_lbl);
                self.emit(format!("store i1 false, ptr {res_slot}"));
                self.emit_br(&end_lbl);

                self.start_block(&ok_lbl);
                let p = self.next_reg();
                let c = self.next_reg();
                self.emit(format!("{p} = call i32 @fputs(ptr {text_v}, ptr {fp})"));
                self.emit(format!("{c} = call i32 @fclose(ptr {fp})"));
                self.emit(format!("store i1 true, ptr {res_slot}"));
                self.emit_br(&end_lbl);

                self.start_block(&end_lbl);
                let out = self.next_reg();
                self.emit(format!("{out} = load i1, ptr {res_slot}"));
                (out, Type::Bool)
            }
            BuiltinKind::ReadFile => {
                self.decls.declare_fopen();
                self.decls.declare_fseek();
                self.decls.declare_ftell();
                self.decls.declare_fread();
                self.decls.declare_fclose();
                self.decls.declare_malloc();
                self.decls.declare_printf();
                self.decls.declare_exit();
                let (path_v, _) = self.emit_expr(&args[0].value);
                let res_slot = self.alloc_entry("ptr");
                let real_lbl = self.next_lbl("read.real");
                let fail_lbl = self.next_lbl("read.fail");
                let ok_lbl = self.next_lbl("read.ok");
                let end_lbl = self.next_lbl("read.end");

                if self.uses_mock_files {
                    let md = self.next_reg();
                    let is_m = self.next_reg();
                    let mock_lbl = self.next_lbl("read.mock");
                    let mock_ok = self.next_lbl("read.mock_ok");
                    self.emit(format!("{md} = load i64, ptr @__i_mf_depth"));
                    self.emit(format!("{is_m} = icmp sgt i64 {md}, 0"));
                    self.emit_cond_br(&is_m, &mock_lbl, &real_lbl);

                    self.start_block(&mock_lbl);
                    let mp = self.next_reg();
                    let m_null = self.next_reg();
                    self.emit(format!("{mp} = call ptr @__i_mock_file_read(ptr {path_v})"));
                    self.emit(format!("{m_null} = icmp eq ptr {mp}, null"));
                    self.emit_cond_br(&m_null, &fail_lbl, &mock_ok);

                    self.start_block(&mock_ok);
                    self.emit(format!("store ptr {mp}, ptr {res_slot}"));
                    self.emit_br(&end_lbl);
                    self.start_block(&real_lbl);
                }

                let mode = self.str_ptr("rb");
                let fp = self.next_reg();
                let is_null = self.next_reg();
                self.emit(format!("{fp} = call ptr @fopen(ptr {path_v}, ptr {mode})"));
                self.emit(format!("{is_null} = icmp eq ptr {fp}, null"));
                self.emit_cond_br(&is_null, &fail_lbl, &ok_lbl);

                self.start_block(&fail_lbl);
                let fmt = self.str_ptr("runtime error: could not open file '%s'\n");
                let e = self.next_reg();
                self.emit(format!("{e} = call i32 (ptr, ...) @printf(ptr {fmt}, ptr {path_v})"));
                self.emit("call void @exit(i32 1)");
                self.emit("unreachable");
                self.terminated = true;

                self.start_block(&ok_lbl);
                let s1 = self.next_reg();
                let fsize = self.next_reg();
                let s2 = self.next_reg();
                let alloc_sz = self.next_reg();
                let buf = self.next_reg();
                let nread = self.next_reg();
                let nul_p = self.next_reg();
                let cl = self.next_reg();
                self.emit(format!("{s1} = call i32 @fseek(ptr {fp}, i64 0, i32 2)"));
                self.emit(format!("{fsize} = call i64 @ftell(ptr {fp})"));
                self.emit(format!("{s2} = call i32 @fseek(ptr {fp}, i64 0, i32 0)"));
                self.emit(format!("{alloc_sz} = add i64 {fsize}, 1"));
                self.emit(format!("{buf} = call ptr @malloc(i64 {alloc_sz})"));
                self.emit(format!("{nread} = call i64 @fread(ptr {buf}, i64 1, i64 {fsize}, ptr {fp})"));
                self.emit(format!("{nul_p} = getelementptr inbounds i8, ptr {buf}, i64 {nread}"));
                self.emit(format!("store i8 0, ptr {nul_p}"));
                self.emit(format!("{cl} = call i32 @fclose(ptr {fp})"));
                self.emit(format!("store ptr {buf}, ptr {res_slot}"));
                self.emit_br(&end_lbl);

                self.start_block(&end_lbl);
                let out = self.next_reg();
                self.emit(format!("{out} = load ptr, ptr {res_slot}"));
                (out, Type::Str)
            }
            BuiltinKind::FileExists => {
                self.decls.declare_fopen();
                self.decls.declare_fclose();
                let (path_v, _) = self.emit_expr(&args[0].value);
                let res_slot = self.alloc_entry("i1");
                let real_lbl = self.next_lbl("exists.real");
                let ok_lbl = self.next_lbl("exists.yes");
                let no_lbl = self.next_lbl("exists.no");
                let end_lbl = self.next_lbl("exists.end");

                if self.uses_mock_files {
                    let md = self.next_reg();
                    let is_m = self.next_reg();
                    let mock_lbl = self.next_lbl("exists.mock");
                    self.emit(format!("{md} = load i64, ptr @__i_mf_depth"));
                    self.emit(format!("{is_m} = icmp sgt i64 {md}, 0"));
                    self.emit_cond_br(&is_m, &mock_lbl, &real_lbl);

                    self.start_block(&mock_lbl);
                    let mr = self.next_reg();
                    self.emit(format!("{mr} = call i1 @__i_mock_file_exists(ptr {path_v})"));
                    self.emit(format!("store i1 {mr}, ptr {res_slot}"));
                    self.emit_br(&end_lbl);
                    self.start_block(&real_lbl);
                }

                let mode = self.str_ptr("rb");
                let fp = self.next_reg();
                let is_null = self.next_reg();
                self.emit(format!("{fp} = call ptr @fopen(ptr {path_v}, ptr {mode})"));
                self.emit(format!("{is_null} = icmp eq ptr {fp}, null"));
                self.emit_cond_br(&is_null, &no_lbl, &ok_lbl);

                self.start_block(&no_lbl);
                self.emit(format!("store i1 false, ptr {res_slot}"));
                self.emit_br(&end_lbl);

                self.start_block(&ok_lbl);
                let cl = self.next_reg();
                self.emit(format!("{cl} = call i32 @fclose(ptr {fp})"));
                self.emit(format!("store i1 true, ptr {res_slot}"));
                self.emit_br(&end_lbl);

                self.start_block(&end_lbl);
                let out = self.next_reg();
                self.emit(format!("{out} = load i1, ptr {res_slot}"));
                (out, Type::Bool)
            }
            BuiltinKind::ToInt => {
                let (v, t) = self.emit_expr(&args[0].value);
                if t == Type::Str {
                    self.decls.declare_strtoll();
                    let r = self.next_reg();
                    self.emit(format!("{r} = call i64 @strtoll(ptr {v}, ptr null, i32 10)"));
                    (r, Type::Int64)
                } else {
                    (self.coerce(v, &t, &Type::Int64), Type::Int64)
                }
            }
            BuiltinKind::ToFloat => {
                let (v, t) = self.emit_expr(&args[0].value);
                if t == Type::Str {
                    self.decls.declare_strtod();
                    let r = self.next_reg();
                    self.emit(format!("{r} = call double @strtod(ptr {v}, ptr null)"));
                    (r, Type::Float64)
                } else {
                    (self.coerce(v, &t, &Type::Float64), Type::Float64)
                }
            }
            BuiltinKind::ToStr => {
                let (v, t) = self.emit_expr(&args[0].value);
                (self.emit_to_str(v, &t), Type::Str)
            }
            BuiltinKind::Abs => {
                let (v, t) = self.emit_expr(&args[0].value);
                if t.is_unsigned_int() {
                    return (v, t);
                }
                let neg = self.next_reg();
                let is_neg = self.next_reg();
                let res = self.next_reg();
                if t.is_float() {
                    self.emit(format!("{neg} = fneg {} {v}", t.llvm_name()));
                    self.emit(format!("{is_neg} = fcmp olt {} {v}, 0.0", t.llvm_name()));
                } else {
                    self.emit(format!("{neg} = sub {} 0, {v}", t.llvm_name()));
                    self.emit(format!("{is_neg} = icmp slt {} {v}, 0", t.llvm_name()));
                }
                self.emit(format!("{res} = select i1 {is_neg}, {} {neg}, {} {v}", t.llvm_name(), t.llvm_name()));
                (res, t)
            }
            BuiltinKind::Min | BuiltinKind::Max => {
                let (av, at) = self.emit_expr(&args[0].value);
                let (bv, bt) = self.emit_expr(&args[1].value);
                let common = promote_numeric(&at, &bt);
                let a = self.coerce(av, &at, &common);
                let b = self.coerce(bv, &bt, &common);
                let cmp = self.next_reg();
                let res = self.next_reg();
                let want_min = matches!(builtin, BuiltinKind::Min);
                let cond = if common.is_float() {
                    let p = if want_min { "olt" } else { "ogt" };
                    format!("fcmp {p} {} {a}, {b}", common.llvm_name())
                } else if common.is_unsigned_int() {
                    let p = if want_min { "ult" } else { "ugt" };
                    format!("icmp {p} {} {a}, {b}", common.llvm_name())
                } else {
                    let p = if want_min { "slt" } else { "sgt" };
                    format!("icmp {p} {} {a}, {b}", common.llvm_name())
                };
                self.emit(format!("{cmp} = {cond}"));
                self.emit(format!("{res} = select i1 {cmp}, {} {a}, {} {b}", common.llvm_name(), common.llvm_name()));
                (res, common)
            }
            BuiltinKind::Exit => {
                self.decls.declare_exit();
                let (v, t) = self.emit_expr(&args[0].value);
                let c32 = self.coerce(v, &t, &Type::Int32);
                self.emit(format!("call void @exit(i32 {c32})"));
                self.emit("unreachable");
                self.terminated = true;
                (String::new(), Type::Void)
            }
            BuiltinKind::TimeMs => {
                self.decls.declare_time();
                let secs = self.next_reg();
                let ms = self.next_reg();
                self.emit(format!("{secs} = call i64 @time(ptr null)"));
                self.emit(format!("{ms} = mul i64 {secs}, 1000"));
                (ms, Type::Int64)
            }
            BuiltinKind::MockOutput => {
                self.uses_mock_io = true;
                self.uses_strdup = true;
                let r = self.next_reg();
                self.emit(format!("{r} = call ptr @__i_mock_io_get()"));
                (r, Type::Str)
            }
            BuiltinKind::ToJson => {
                let (v, t) = self.emit_expr(&args[0].value);
                match t {
                    Type::Group(ref gname) => {
                        self.ensure_group_json(gname);
                        let r = self.next_reg();
                        self.emit(format!("{r} = call ptr @__i_json_{gname}(%struct.{gname} {v})"));
                        (r, Type::Str)
                    }
                    Type::Str => {
                        self.uses_json_escape = true;
                        let q1 = self.str_ptr("\"");
                        let esc = self.next_reg();
                        self.emit(format!("{esc} = call ptr @__i_json_escape(ptr {v})"));
                        let q2 = self.str_ptr("\"");
                        let tmp = self.emit_str_concat(q1, esc);
                        (self.emit_str_concat(tmp, q2), Type::Str)
                    }
                    _ => (self.emit_to_str(v, &t), Type::Str),
                }
            }
            BuiltinKind::Contains => {
                self.uses_contains = true;
                let (s, _) = self.emit_expr(&args[0].value);
                let (sub, _) = self.emit_expr(&args[1].value);
                let r = self.next_reg();
                self.emit(format!("{r} = call i1 @__i_str_contains(ptr {s}, ptr {sub})"));
                (r, Type::Bool)
            }
            BuiltinKind::StartsWith => {
                self.uses_starts_with = true;
                let (s, _) = self.emit_expr(&args[0].value);
                let (pre, _) = self.emit_expr(&args[1].value);
                let r = self.next_reg();
                self.emit(format!("{r} = call i1 @__i_str_starts_with(ptr {s}, ptr {pre})"));
                (r, Type::Bool)
            }
            BuiltinKind::EndsWith => {
                self.uses_ends_with = true;
                let (s, _) = self.emit_expr(&args[0].value);
                let (suf, _) = self.emit_expr(&args[1].value);
                let r = self.next_reg();
                self.emit(format!("{r} = call i1 @__i_str_ends_with(ptr {s}, ptr {suf})"));
                (r, Type::Bool)
            }
            BuiltinKind::Trim => {
                self.uses_trim = true;
                let (s, _) = self.emit_expr(&args[0].value);
                let r = self.next_reg();
                self.emit(format!("{r} = call ptr @__i_str_trim(ptr {s})"));
                (r, Type::Str)
            }
            BuiltinKind::Replace => {
                self.uses_replace = true;
                self.uses_strdup = true;
                let (s, _) = self.emit_expr(&args[0].value);
                let (old, _) = self.emit_expr(&args[1].value);
                let (new, _) = self.emit_expr(&args[2].value);
                let r = self.next_reg();
                self.emit(format!("{r} = call ptr @__i_str_replace(ptr {s}, ptr {old}, ptr {new})"));
                (r, Type::Str)
            }
            BuiltinKind::Split => {
                self.uses_split = true;
                self.uses_strdup = true;
                self.uses_list = true;
                let (s, _) = self.emit_expr(&args[0].value);
                let (d, _) = self.emit_expr(&args[1].value);
                let r = self.next_reg();
                self.emit(format!("{r} = call %struct.IList @__i_str_split(ptr {s}, ptr {d})"));
                (r, Type::List(Box::new(Type::Str)))
            }
            BuiltinKind::MatchPattern => {
                self.uses_match_pattern = true;
                let (t, _) = self.emit_expr(&args[0].value);
                let (p, _) = self.emit_expr(&args[1].value);
                let r = self.next_reg();
                self.emit(format!("{r} = call i1 @__i_match_pattern(ptr {t}, ptr {p})"));
                (r, Type::Bool)
            }
            BuiltinKind::JsonGet => {
                let (r, ty, _) = self.emit_call_raw("json_get", args);
                (r, ty)
            }
        }
    }

    fn emit_stmt(&mut self, stmt: &Stmt) {
        if self.terminated {
            return;
        }
        match &stmt.kind {
            StmtKind::Use(_)
            | StmtKind::Link(_)
            | StmtKind::External { .. }
            | StmtKind::Group { .. }
            | StmtKind::Choice { .. }
            | StmtKind::Ensure(_)
            | StmtKind::Fn { .. }
            | StmtKind::Test { .. }
            | StmtKind::Fuzz { .. } => {}
            StmtKind::Require(cond) => {
                self.emit_contract_check("require", cond, stmt.span.line);
            }
            StmtKind::Match { scrutinee, arms } => {
                let (s_val, s_ty) = self.emit_expr(scrutinee);
                let Type::Group(cname) = s_ty else {
                    return;
                };
                let Some(variants) = self.choices.get(&cname).cloned() else {
                    return;
                };
                let sty = format!("%struct.{cname}");
                let mslot = self.alloc_entry(&sty);
                self.emit(format!("store {sty} {s_val}, ptr {mslot}"));
                let tag_p = self.next_reg();
                let tag_v = self.next_reg();
                self.emit(format!("{tag_p} = getelementptr inbounds {sty}, ptr {mslot}, i32 0, i32 0"));
                self.emit(format!("{tag_v} = load i32, ptr {tag_p}"));

                let end_lbl = self.next_lbl("match.end");
                let mut arm_lbls: Vec<String> = Vec::with_capacity(arms.len());
                let mut switch_cases: Vec<(usize, String)> = Vec::new();
                let mut default_lbl: Option<String> = None;

                for arm in arms {
                    let lbl = self.next_lbl("match.arm");
                    match &arm.pattern {
                        MatchPattern::Wildcard => {
                            if default_lbl.is_none() {
                                default_lbl = Some(lbl.clone());
                            }
                        }
                        MatchPattern::Variant { name: vname, .. } => {
                            if let Some(tag_idx) = variants.iter().position(|v| &v.name == vname) {
                                switch_cases.push((tag_idx, lbl.clone()));
                            }
                        }
                    }
                    arm_lbls.push(lbl);
                }

                let has_explicit_default = default_lbl.is_some();
                let def_lbl = default_lbl.unwrap_or_else(|| self.next_lbl("match.unreachable"));
                let mut sw = format!("switch i32 {tag_v}, label %{def_lbl} [");
                for (tag_idx, lbl) in &switch_cases {
                    sw.push_str(&format!(" i32 {tag_idx}, label %{lbl}"));
                }
                sw.push_str(" ]");
                self.emit(sw);
                self.terminated = true;

                for (arm, lbl) in arms.iter().zip(arm_lbls.iter()) {
                    self.start_block(lbl);
                    self.push_scope();
                    if let MatchPattern::Variant { name: vname, bindings } = &arm.pattern {
                        if let Some(variant) = variants.iter().find(|v| &v.name == vname) {
                            if !variant.fields.is_empty() && !bindings.is_empty() {
                                let payload_base = self.next_reg();
                                self.emit(format!(
                                    "{payload_base} = getelementptr inbounds {sty}, ptr {mslot}, i32 0, i32 1"
                                ));
                                for (fi, bname) in bindings.iter().enumerate() {
                                    if let Some(field) = variant.fields.get(fi) {
                                        let offset = self.variant_field_offset(&variant.fields, fi);
                                        let fp = self.next_reg();
                                        let fv = self.next_reg();
                                        let fty_llvm = field.ty.llvm_name();
                                        self.emit(format!(
                                            "{fp} = getelementptr inbounds i8, ptr {payload_base}, i64 {offset}"
                                        ));
                                        self.emit(format!("{fv} = load {fty_llvm}, ptr {fp}, align 1"));
                                        let bslot = self.alloc_entry(&fty_llvm);
                                        self.emit(format!("store {fty_llvm} {fv}, ptr {bslot}"));
                                        if let Some(scope) = self.scopes.last_mut() {
                                            scope.insert(
                                                bname.clone(),
                                                Slot { ptr: bslot, ty: field.ty.clone() },
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                    for s in &arm.body {
                        self.emit_stmt(s);
                    }
                    self.pop_scope();
                    self.emit_br(&end_lbl);
                }

                if !has_explicit_default {
                    self.start_block(&def_lbl);
                    self.emit("unreachable");
                    self.terminated = true;
                }

                self.start_block(&end_lbl);
            }
            StmtKind::Let { name, is_const, annotation, value } => {
                let (v, vt) = self.emit_expr(value);
                let ty = annotation.clone().unwrap_or_else(|| vt.clone());
                let cv = self.coerce(v, &vt, &ty);
                if *is_const && self.in_main {
                    if let Some((gname, _)) = self.global_consts.get(name).cloned() {
                        self.emit(format!("store {} {cv}, ptr {gname}", ty.llvm_name()));
                        return;
                    }
                }
                let slot = self.alloc_entry(&ty.llvm_name());
                self.emit(format!("store {} {cv}, ptr {slot}", ty.llvm_name()));
                if let Some(scope) = self.scopes.last_mut() {
                    scope.insert(name.clone(), Slot { ptr: slot, ty });
                }
            }
            StmtKind::Assign { target, op, value } => {
                let (rv, rt) = self.emit_expr(value);
                if matches!(op, AssignOp::Assign) {
                    if let AssignTarget::Ident(name) = target {
                        if let Some(existing) = self.lookup(name) {
                            let cv = self.coerce(rv, &rt, &existing.ty);
                            self.emit(format!("store {} {cv}, ptr {}", existing.ty.llvm_name(), existing.ptr));
                        } else {
                            let slot = self.alloc_entry(&rt.llvm_name());
                            self.emit(format!("store {} {rv}, ptr {slot}", rt.llvm_name()));
                            if let Some(scope) = self.scopes.last_mut() {
                                scope.insert(name.clone(), Slot { ptr: slot, ty: rt });
                            }
                        }
                        return;
                    }
                }

                let expr_target = match target {
                    AssignTarget::Ident(n) => Expr { kind: ExprKind::Ident(n.clone()), span: stmt.span.clone() },
                    AssignTarget::Field { target: b, field } => Expr {
                        kind: ExprKind::Field { target: Box::new(b.clone()), field: field.clone() },
                        span: stmt.span.clone(),
                    },
                    AssignTarget::Index { target: b, index } => Expr {
                        kind: ExprKind::Index { target: Box::new(b.clone()), index: Box::new(index.clone()) },
                        span: stmt.span.clone(),
                    },
                    AssignTarget::ValueAt(p) => Expr {
                        kind: ExprKind::ValueAt(Box::new(p.clone())),
                        span: stmt.span.clone(),
                    },
                };

                let Some((ptr, ty, is_byte)) = self.emit_lvalue_ptr(&expr_target) else {
                    return;
                };

                if is_byte {
                    let next_v = if matches!(op, AssignOp::Assign) {
                        self.coerce(rv, &rt, &Type::Int64)
                    } else {
                        let old_b = self.next_reg();
                        let old_z = self.next_reg();
                        self.emit(format!("{old_b} = load i8, ptr {ptr}"));
                        self.emit(format!("{old_z} = zext i8 {old_b} to i64"));
                        let bop = match op {
                            AssignOp::AddAssign => BinaryOp::Add,
                            AssignOp::SubAssign => BinaryOp::Sub,
                            AssignOp::MulAssign => BinaryOp::Mul,
                            _ => BinaryOp::Div,
                        };
                        let (res, res_t) = self.emit_binary_op(&bop, old_z, &Type::Int64, rv, &rt);
                        self.coerce(res, &res_t, &Type::Int64)
                    };
                    let trunc = self.next_reg();
                    self.emit(format!("{trunc} = trunc i64 {next_v} to i8"));
                    self.emit(format!("store i8 {trunc}, ptr {ptr}"));
                } else {
                    let final_v = if matches!(op, AssignOp::Assign) {
                        self.coerce(rv, &rt, &ty)
                    } else {
                        let old_v = self.next_reg();
                        self.emit(format!("{old_v} = load {}, ptr {ptr}", ty.llvm_name()));
                        let bop = match op {
                            AssignOp::AddAssign => BinaryOp::Add,
                            AssignOp::SubAssign => BinaryOp::Sub,
                            AssignOp::MulAssign => BinaryOp::Mul,
                            _ => BinaryOp::Div,
                        };
                        let (res, res_t) = self.emit_binary_op(&bop, old_v, &ty, rv, &rt);
                        self.coerce(res, &res_t, &ty)
                    };
                    self.emit(format!("store {} {final_v}, ptr {ptr}", ty.llvm_name()));
                }
            }
            StmtKind::Say(expr) => self.emit_say(expr),
            StmtKind::Fail(msg_expr) => {
                let (mv, mt) = self.emit_expr(msg_expr);
                let msg_ptr = self.coerce(mv, &mt, &Type::Str);
                self.free_mem_from_depth(0);
                self.exit_mocks_from_depth(0);
                if self.in_can_fail {
                    let cur_ret = self.current_ret.clone();
                    let packed = self.emit_pack_err(&cur_ret, &msg_ptr);
                    self.emit_ret(format!("ret {} {packed}", Self::fallible_ret_llvm(&cur_ret)));
                } else {
                    self.decls.declare_printf();
                    self.decls.declare_exit();
                    let fmt = self.str_ptr("runtime error: %s\n");
                    let c = self.next_reg();
                    self.emit(format!("{c} = call i32 (ptr, ...) @printf(ptr {fmt}, ptr {msg_ptr})"));
                    self.emit("call void @exit(i32 1)");
                    self.emit("unreachable");
                    self.terminated = true;
                }
            }
            StmtKind::Expect(cond_expr) => {
                let (cv, _) = self.emit_expr(cond_expr);
                let ok_lbl = self.next_lbl("expect.ok");
                let fail_lbl = self.next_lbl("expect.fail");
                self.emit_cond_br(&cv, &ok_lbl, &fail_lbl);

                self.start_block(&fail_lbl);
                self.free_mem_from_depth(0);
                self.exit_mocks_from_depth(0);
                let line = stmt.span.line;
                if self.test_ctx != TestContext::None {
                    self.decls.declare_printf();
                    let fmt = self.str_ptr(&format!("    expectation failed at line {line}\n"));
                    let c = self.next_reg();
                    self.emit(format!("{c} = call i32 (ptr, ...) @printf(ptr {fmt})"));
                    self.emit_ret("ret i1 false".to_string());
                } else {
                    self.decls.declare_printf();
                    self.decls.declare_exit();
                    let fmt = self.str_ptr(&format!("runtime error: expectation failed at line {line}\n"));
                    let c = self.next_reg();
                    self.emit(format!("{c} = call i32 (ptr, ...) @printf(ptr {fmt})"));
                    self.emit("call void @exit(i32 1)");
                    self.emit("unreachable");
                    self.terminated = true;
                }

                self.start_block(&ok_lbl);
            }
            StmtKind::Give(opt) => {
                // Evaluate return expression and run `ensure` checks BEFORE freeing scoped memory!
                let ret_line = if self.in_can_fail {
                    let cur_ret = self.current_ret.clone();
                    let packed = match opt {
                        Some(e) => {
                            let (v, t) = self.emit_expr(e);
                            if !self.in_main && self.test_ctx == TestContext::None {
                                self.emit_all_ensures(Some((&v, &t)));
                            }
                            self.emit_pack_ok(&cur_ret, Some((&v, &t)))
                        }
                        None => {
                            if !self.in_main && self.test_ctx == TestContext::None {
                                self.emit_all_ensures(None);
                            }
                            self.emit_pack_ok(&cur_ret, None)
                        }
                    };
                    format!("ret {} {packed}", Self::fallible_ret_llvm(&cur_ret))
                } else if self.test_ctx != TestContext::None {
                    "ret i1 true".to_string()
                } else {
                    match opt {
                        Some(e) => {
                            let (v, t) = self.emit_expr(e);
                            let cv = self.coerce(v, &t, &self.current_ret.clone());
                            let cur_ret = self.current_ret.clone();
                            if !self.in_main {
                                self.emit_all_ensures(Some((&cv, &cur_ret)));
                            }
                            format!("ret {} {cv}", cur_ret.llvm_name())
                        }
                        None => {
                            if self.in_main {
                                "ret i32 0".to_string()
                            } else {
                                self.emit_all_ensures(None);
                                "ret void".to_string()
                            }
                        }
                    }
                };
                self.free_mem_from_depth(0);
                self.exit_mocks_from_depth(0);
                self.emit_ret(ret_line);
            }
            StmtKind::Break => {
                if let Some(target) = self.loop_stack.last().cloned() {
                    self.free_mem_from_depth(target.depth);
                    self.exit_mocks_from_depth(target.depth);
                    self.emit_br(&target.end_lbl);
                }
            }
            StmtKind::Continue => {
                if let Some(target) = self.loop_stack.last().cloned() {
                    self.free_mem_from_depth(target.depth);
                    self.exit_mocks_from_depth(target.depth);
                    self.emit_br(&target.cond_lbl);
                }
            }
            StmtKind::If { condition, then_body, else_ifs, else_body } => {
                let end_lbl = self.next_lbl("if.end");
                let (cond_v, _) = self.emit_expr(condition);
                let then_lbl = self.next_lbl("if.then");
                let mut next_lbl = if !else_ifs.is_empty() || !else_body.is_empty() {
                    self.next_lbl("if.next")
                } else {
                    end_lbl.clone()
                };
                self.emit_cond_br(&cond_v, &then_lbl, &next_lbl);

                self.start_block(&then_lbl);
                self.push_scope();
                for s in then_body {
                    self.emit_stmt(s);
                }
                self.pop_scope();
                self.emit_br(&end_lbl);

                for (idx, (ec, eb)) in else_ifs.iter().enumerate() {
                    self.start_block(&next_lbl);
                    let (ev, _) = self.emit_expr(ec);
                    let el_then = self.next_lbl("elif.then");
                    let has_more = idx + 1 < else_ifs.len() || !else_body.is_empty();
                    next_lbl = if has_more {
                        self.next_lbl("if.next")
                    } else {
                        end_lbl.clone()
                    };
                    self.emit_cond_br(&ev, &el_then, &next_lbl);

                    self.start_block(&el_then);
                    self.push_scope();
                    for s in eb {
                        self.emit_stmt(s);
                    }
                    self.pop_scope();
                    self.emit_br(&end_lbl);
                }

                if !else_body.is_empty() {
                    self.start_block(&next_lbl);
                    self.push_scope();
                    for s in else_body {
                        self.emit_stmt(s);
                    }
                    self.pop_scope();
                    self.emit_br(&end_lbl);
                }

                self.start_block(&end_lbl);
            }
            StmtKind::While { condition, body } => {
                let cond_lbl = self.next_lbl("while.cond");
                let body_lbl = self.next_lbl("while.body");
                let end_lbl = self.next_lbl("while.end");
                let depth = self.loop_stack.len() + 1;

                self.emit_br(&cond_lbl);
                self.start_block(&cond_lbl);
                let (cv, _) = self.emit_expr(condition);
                self.emit_cond_br(&cv, &body_lbl, &end_lbl);

                self.start_block(&body_lbl);
                self.loop_stack.push(LoopTarget {
                    cond_lbl: cond_lbl.clone(),
                    end_lbl: end_lbl.clone(),
                    depth,
                });
                self.push_scope();
                for s in body {
                    self.emit_stmt(s);
                }
                self.pop_scope();
                self.loop_stack.pop();
                self.emit_br(&cond_lbl);

                self.start_block(&end_lbl);
            }
            StmtKind::Repeat { kind, body } => {
                let depth = self.loop_stack.len() + 1;
                match kind {
                    RepeatKind::Times { count } => {
                        let (cv, ct) = self.emit_expr(count);
                        let limit = self.coerce(cv, &ct, &Type::Int64);
                        let idx_slot = self.alloc_entry("i64");
                        self.emit(format!("store i64 0, ptr {idx_slot}"));
                        let cond_lbl = self.next_lbl("rep.cond");
                        let body_lbl = self.next_lbl("rep.body");
                        let inc_lbl = self.next_lbl("rep.inc");
                        let end_lbl = self.next_lbl("rep.end");

                        self.emit_br(&cond_lbl);
                        self.start_block(&cond_lbl);
                        let cur = self.next_reg();
                        let cmp = self.next_reg();
                        self.emit(format!("{cur} = load i64, ptr {idx_slot}"));
                        self.emit(format!("{cmp} = icmp slt i64 {cur}, {limit}"));
                        self.emit_cond_br(&cmp, &body_lbl, &end_lbl);

                        self.start_block(&body_lbl);
                        self.loop_stack.push(LoopTarget {
                            cond_lbl: inc_lbl.clone(),
                            end_lbl: end_lbl.clone(),
                            depth,
                        });
                        self.push_scope();
                        for s in body {
                            self.emit_stmt(s);
                        }
                        self.pop_scope();
                        self.loop_stack.pop();
                        self.emit_br(&inc_lbl);

                        self.start_block(&inc_lbl);
                        let cur2 = self.next_reg();
                        let next = self.next_reg();
                        self.emit(format!("{cur2} = load i64, ptr {idx_slot}"));
                        self.emit(format!("{next} = add i64 {cur2}, 1"));
                        self.emit(format!("store i64 {next}, ptr {idx_slot}"));
                        self.emit_br(&cond_lbl);

                        self.start_block(&end_lbl);
                    }
                    RepeatKind::Range { var, start, end } => {
                        let (sv, st) = self.emit_expr(start);
                        let (ev, et) = self.emit_expr(end);
                        let s64 = self.coerce(sv, &st, &Type::Int64);
                        let e64 = self.coerce(ev, &et, &Type::Int64);
                        let var_slot = self.alloc_entry("i64");
                        self.emit(format!("store i64 {s64}, ptr {var_slot}"));

                        let cond_lbl = self.next_lbl("range.cond");
                        let body_lbl = self.next_lbl("range.body");
                        let inc_lbl = self.next_lbl("range.inc");
                        let end_lbl = self.next_lbl("range.end");

                        self.emit_br(&cond_lbl);
                        self.start_block(&cond_lbl);
                        let cur = self.next_reg();
                        let cmp = self.next_reg();
                        self.emit(format!("{cur} = load i64, ptr {var_slot}"));
                        self.emit(format!("{cmp} = icmp sle i64 {cur}, {e64}"));
                        self.emit_cond_br(&cmp, &body_lbl, &end_lbl);

                        self.start_block(&body_lbl);
                        self.loop_stack.push(LoopTarget {
                            cond_lbl: inc_lbl.clone(),
                            end_lbl: end_lbl.clone(),
                            depth,
                        });
                        self.push_scope();
                        if let Some(scope) = self.scopes.last_mut() {
                            scope.insert(var.clone(), Slot { ptr: var_slot.clone(), ty: Type::Int64 });
                        }
                        for s in body {
                            self.emit_stmt(s);
                        }
                        self.pop_scope();
                        self.loop_stack.pop();
                        self.emit_br(&inc_lbl);

                        self.start_block(&inc_lbl);
                        let cur2 = self.next_reg();
                        let next = self.next_reg();
                        self.emit(format!("{cur2} = load i64, ptr {var_slot}"));
                        self.emit(format!("{next} = add i64 {cur2}, 1"));
                        self.emit(format!("store i64 {next}, ptr {var_slot}"));
                        self.emit_br(&cond_lbl);

                        self.start_block(&end_lbl);
                    }
                    RepeatKind::In { var, iterable } => {
                        let (list_ptr, list_ty) = self.emit_expr_or_slot(iterable);
                        let elem_ty = match list_ty {
                            Type::List(e) => *e,
                            _ => Type::Int64,
                        };
                        let idx_slot = self.alloc_entry("i64");
                        let var_slot = self.alloc_entry(&elem_ty.llvm_name());
                        self.emit(format!("store i64 0, ptr {idx_slot}"));

                        let cond_lbl = self.next_lbl("iter.cond");
                        let body_lbl = self.next_lbl("iter.body");
                        let inc_lbl = self.next_lbl("iter.inc");
                        let end_lbl = self.next_lbl("iter.end");

                        self.emit_br(&cond_lbl);
                        self.start_block(&cond_lbl);
                        let len_p = self.next_reg();
                        let len_v = self.next_reg();
                        let idx_v = self.next_reg();
                        let cmp = self.next_reg();
                        self.emit(format!("{len_p} = getelementptr inbounds %struct.IList, ptr {list_ptr}, i32 0, i32 1"));
                        self.emit(format!("{len_v} = load i64, ptr {len_p}"));
                        self.emit(format!("{idx_v} = load i64, ptr {idx_slot}"));
                        self.emit(format!("{cmp} = icmp slt i64 {idx_v}, {len_v}"));
                        self.emit_cond_br(&cmp, &body_lbl, &end_lbl);

                        self.start_block(&body_lbl);
                        let data_pp = self.next_reg();
                        let data_p = self.next_reg();
                        let elem_p = self.next_reg();
                        let elem_v = self.next_reg();
                        self.emit(format!("{data_pp} = getelementptr inbounds %struct.IList, ptr {list_ptr}, i32 0, i32 0"));
                        self.emit(format!("{data_p} = load ptr, ptr {data_pp}"));
                        self.emit(format!(
                            "{elem_p} = getelementptr inbounds {}, ptr {data_p}, i64 {idx_v}",
                            elem_ty.llvm_name()
                        ));
                        self.emit(format!("{elem_v} = load {}, ptr {elem_p}", elem_ty.llvm_name()));
                        self.emit(format!("store {} {elem_v}, ptr {var_slot}", elem_ty.llvm_name()));

                        self.loop_stack.push(LoopTarget {
                            cond_lbl: inc_lbl.clone(),
                            end_lbl: end_lbl.clone(),
                            depth,
                        });
                        self.push_scope();
                        if let Some(scope) = self.scopes.last_mut() {
                            scope.insert(var.clone(), Slot { ptr: var_slot.clone(), ty: elem_ty });
                        }
                        for s in body {
                            self.emit_stmt(s);
                        }
                        self.pop_scope();
                        self.loop_stack.pop();
                        self.emit_br(&inc_lbl);

                        self.start_block(&inc_lbl);
                        let idx2 = self.next_reg();
                        let next = self.next_reg();
                        self.emit(format!("{idx2} = load i64, ptr {idx_slot}"));
                        self.emit(format!("{next} = add i64 {idx2}, 1"));
                        self.emit(format!("store i64 {next}, ptr {idx_slot}"));
                        self.emit_br(&cond_lbl);

                        self.start_block(&end_lbl);
                    }
                }
            }
            StmtKind::Memory { size, name, body } => {
                self.decls.declare_calloc();
                self.decls.declare_free();
                let (sv, st) = self.emit_expr(size);
                let sz64 = self.coerce(sv, &st, &Type::Int64);
                let raw_ptr = self.next_reg();
                self.emit(format!("{raw_ptr} = call ptr @calloc(i64 {sz64}, i64 1)"));
                let slot = self.alloc_entry("ptr");
                self.emit(format!("store ptr {raw_ptr}, ptr {slot}"));

                let cur_loop_depth = self.loop_stack.len();
                self.mem_stack.push(MemGuard {
                    ptr_reg: raw_ptr.clone(),
                    loop_depth: cur_loop_depth,
                });
                self.push_scope();
                if let Some(scope) = self.scopes.last_mut() {
                    scope.insert(name.clone(), Slot { ptr: slot, ty: Type::Mem });
                }
                for s in body {
                    self.emit_stmt(s);
                }
                self.pop_scope();
                self.mem_stack.pop();
                if !self.terminated {
                    self.emit(format!("call void @free(ptr {raw_ptr})"));
                }
            }
            StmtKind::WithMock { kind, body } => {
                match kind {
                    MockKind::Files => {
                        self.uses_mock_files = true;
                        self.emit("call void @__i_mock_files_enter()");
                    }
                    MockKind::Io => {
                        self.uses_mock_io = true;
                        self.emit("call void @__i_mock_io_enter()");
                    }
                }
                let cur_loop_depth = self.loop_stack.len();
                self.mock_stack.push(MockGuard {
                    kind: *kind,
                    loop_depth: cur_loop_depth,
                });
                self.push_scope();
                for s in body {
                    self.emit_stmt(s);
                }
                self.pop_scope();
                self.mock_stack.pop();
                if !self.terminated {
                    match kind {
                        MockKind::Files => self.emit("call void @__i_mock_files_exit()"),
                        MockKind::Io => self.emit("call void @__i_mock_io_exit()"),
                    }
                }
            }
            StmtKind::Parallel { tasks } => {
                self.emit_parallel(tasks);
            }
            StmtKind::Expr(e) => {
                self.emit_expr(e);
            }
        }
    }

    fn emit_parallel(&mut self, tasks: &[TaskStmt]) {
        if tasks.is_empty() {
            return;
        }
        self.uses_parallel = true;
        if self.target_windows {
            self.decls.declare_create_thread();
            self.decls.declare_wait_for_single_object();
            self.decls.declare_close_handle();
        } else {
            self.decls.declare_pthread_create();
            self.decls.declare_pthread_join();
        }

        // Spawn all tasks first.
        struct PendingTask {
            name: String,
            handle: String,
            ctx_slot: String,
            ctx_ty: String,
            res_field_idx: usize,
            ret_ty: Type,
        }
        let mut pending: Vec<PendingTask> = Vec::with_capacity(tasks.len());

        for task in tasks {
            let ExprKind::Call { callee, args } = &task.call.kind else {
                continue;
            };
            let (param_tys, ret_ty, _) = self
                .fn_sigs
                .get(callee)
                .cloned()
                .unwrap_or((Vec::new(), Type::Void, false));
            let tid = self.task_count;
            self.task_count += 1;
            let ctx_ty = format!("%struct.__i_task_ctx_{tid}");
            let thunk_name = format!("@__i_thunk_{tid}");

            let mut field_types: Vec<String> = Vec::new();
            let mut eval_args: Vec<(String, Type)> = Vec::with_capacity(args.len());
            for (i, arg) in args.iter().enumerate() {
                let (v, vt) = self.emit_expr(&arg.value);
                let target = param_tys.get(i).cloned().unwrap_or_else(|| vt.clone());
                let cv = self.coerce(v, &vt, &target);
                field_types.push(target.llvm_name());
                eval_args.push((cv, target));
            }
            let res_field_idx = field_types.len();
            if ret_ty == Type::Void {
                field_types.push("i8".to_string());
            } else {
                field_types.push(ret_ty.llvm_name());
            }
            self.extra_types
                .push(format!("{ctx_ty} = type {{ {} }}", field_types.join(", ")));

            // Build thunk function.
            let mut tlines = Vec::new();
            let thunk_ret = if self.target_windows { "i32" } else { "ptr" };
            let thunk_ret_val = if self.target_windows { "i32 0" } else { "ptr null" };
            tlines.push(format!("define internal {thunk_ret} {thunk_name}(ptr %raw) {{"));
            tlines.push("entry:".to_string());
            let mut call_args = Vec::with_capacity(eval_args.len());
            for (i, (_, ty)) in eval_args.iter().enumerate() {
                let tname = ty.llvm_name();
                tlines.push(format!(
                    "  %ap_{i} = getelementptr inbounds {ctx_ty}, ptr %raw, i32 0, i32 {i}"
                ));
                tlines.push(format!("  %av_{i} = load {tname}, ptr %ap_{i}"));
                call_args.push(format!("{tname} %av_{i}"));
            }
            if ret_ty == Type::Void {
                tlines.push(format!("  call void @{callee}({})", call_args.join(", ")));
            } else {
                let rname = ret_ty.llvm_name();
                tlines.push(format!("  %res = call {rname} @{callee}({})", call_args.join(", ")));
                tlines.push(format!(
                    "  %rp = getelementptr inbounds {ctx_ty}, ptr %raw, i32 0, i32 {res_field_idx}"
                ));
                tlines.push(format!("  store {rname} %res, ptr %rp"));
            }
            tlines.push(format!("  ret {thunk_ret_val}"));
            tlines.push("}".to_string());
            self.extra_functions.push(tlines.join("\n"));

            // Allocate ctx in entry block and populate args.
            let ctx_slot = self.alloc_entry(&ctx_ty);
            self.emit(format!("store {ctx_ty} zeroinitializer, ptr {ctx_slot}"));
            for (i, (cv, ty)) in eval_args.iter().enumerate() {
                let ap = self.next_reg();
                self.emit(format!(
                    "{ap} = getelementptr inbounds {ctx_ty}, ptr {ctx_slot}, i32 0, i32 {i}"
                ));
                self.emit(format!("store {} {cv}, ptr {ap}", ty.llvm_name()));
            }

            let handle = if self.target_windows {
                let h = self.next_reg();
                self.emit(format!(
                    "{h} = call ptr @CreateThread(ptr null, i64 0, ptr {thunk_name}, ptr {ctx_slot}, i32 0, ptr null)"
                ));
                h
            } else {
                let th_slot = self.alloc_entry("i64");
                let rc = self.next_reg();
                self.emit(format!(
                    "{rc} = call i32 @pthread_create(ptr {th_slot}, ptr null, ptr {thunk_name}, ptr {ctx_slot})"
                ));
                th_slot
            };

            pending.push(PendingTask {
                name: task.name.clone(),
                handle,
                ctx_slot,
                ctx_ty,
                res_field_idx,
                ret_ty,
            });
        }

        // Join all spawned threads before reading any results.
        for p in &pending {
            if self.target_windows {
                let w = self.next_reg();
                let c = self.next_reg();
                self.emit(format!("{w} = call i32 @WaitForSingleObject(ptr {}, i32 -1)", p.handle));
                self.emit(format!("{c} = call i32 @CloseHandle(ptr {})", p.handle));
            } else {
                let th_val = self.next_reg();
                let j = self.next_reg();
                self.emit(format!("{th_val} = load i64, ptr {}", p.handle));
                self.emit(format!("{j} = call i32 @pthread_join(i64 {th_val}, ptr null)"));
            }
        }

        // Expose task results in the enclosing scope.
        for p in pending {
            if p.ret_ty == Type::Void {
                continue;
            }
            let rp = self.next_reg();
            let rv = self.next_reg();
            let rname = p.ret_ty.llvm_name();
            self.emit(format!(
                "{rp} = getelementptr inbounds {}, ptr {}, i32 0, i32 {}",
                p.ctx_ty, p.ctx_slot, p.res_field_idx
            ));
            self.emit(format!("{rv} = load {rname}, ptr {rp}"));
            let slot = self.alloc_entry(&rname);
            self.emit(format!("store {rname} {rv}, ptr {slot}"));
            if let Some(scope) = self.scopes.last_mut() {
                scope.insert(p.name, Slot { ptr: slot, ty: p.ret_ty });
            }
        }
    }

    fn infer_const_type(&self, expr: &Expr) -> Type {
        match &expr.kind {
            ExprKind::Int(_) => Type::Int64,
            ExprKind::Float(_) => Type::Float64,
            ExprKind::Bool(_) => Type::Bool,
            ExprKind::Null => Type::RawPtr,
            ExprKind::Str(_) | ExprKind::Interp(_) => Type::Str,
            ExprKind::Cast { target, .. } => target.clone(),
            ExprKind::Sizeof(_) => Type::Int64,
            ExprKind::Ident(name) => self
                .global_consts
                .get(name)
                .map(|(_, t)| t.clone())
                .unwrap_or(Type::Int64),
            ExprKind::Binary { op, left, right } => match op {
                BinaryOp::Eq | BinaryOp::Neq | BinaryOp::Lt | BinaryOp::Lte | BinaryOp::Gt | BinaryOp::Gte | BinaryOp::And | BinaryOp::Or => Type::Bool,
                BinaryOp::Add => {
                    let lt = self.infer_const_type(left);
                    let rt = self.infer_const_type(right);
                    if lt == Type::Str && rt == Type::Str {
                        Type::Str
                    } else if lt.is_numeric() && rt.is_numeric() {
                        promote_numeric(&lt, &rt)
                    } else {
                        Type::Int64
                    }
                }
                _ => {
                    let lt = self.infer_const_type(left);
                    let rt = self.infer_const_type(right);
                    if lt.is_numeric() && rt.is_numeric() {
                        promote_numeric(&lt, &rt)
                    } else {
                        Type::Int64
                    }
                }
            },
            _ => Type::Int64,
        }
    }

    fn finish_function(&mut self, header: String) {
        let mut lines = Vec::new();
        lines.push(format!("{header} {{"));
        lines.push("entry:".to_string());
        lines.extend(self.entry_allocas.drain(..));
        lines.extend(self.body.drain(..));
        lines.push("}".to_string());
        self.functions.push(lines.join("\n"));
    }
    fn emit_fuzz_value(&mut self, seed_slot: &str, iter_reg: &str, param_idx: usize, ty: &Type) -> String {
        let raw = self.next_reg();
        self.emit(format!("{raw} = call i64 @__i_xorshift64(ptr {seed_slot})"));
        let shifted = if param_idx == 0 {
            iter_reg.to_string()
        } else {
            let s = self.next_reg();
            self.emit(format!("{s} = add i64 {iter_reg}, {param_idx}"));
            s
        };
        let is_edge = self.next_reg();
        self.emit(format!("{is_edge} = icmp ult i64 {iter_reg}, 5"));
        let edge_idx = self.next_reg();
        self.emit(format!("{edge_idx} = urem i64 {shifted}, 5"));
        let e0 = self.next_reg();
        let e1 = self.next_reg();
        let e2 = self.next_reg();
        let e3 = self.next_reg();
        self.emit(format!("{e0} = icmp eq i64 {edge_idx}, 0"));
        self.emit(format!("{e1} = icmp eq i64 {edge_idx}, 1"));
        self.emit(format!("{e2} = icmp eq i64 {edge_idx}, 2"));
        self.emit(format!("{e3} = icmp eq i64 {edge_idx}, 3"));

        match ty {
            Type::Int64 => {
                let s1 = self.next_reg();
                let s2 = self.next_reg();
                let s3 = self.next_reg();
                let s4 = self.next_reg();
                let out = self.next_reg();
                self.emit(format!("{s1} = select i1 {e3}, i64 9223372036854775807, i64 -9223372036854775808"));
                self.emit(format!("{s2} = select i1 {e2}, i64 -1, i64 {s1}"));
                self.emit(format!("{s3} = select i1 {e1}, i64 1, i64 {s2}"));
                self.emit(format!("{s4} = select i1 {e0}, i64 0, i64 {s3}"));
                self.emit(format!("{out} = select i1 {is_edge}, i64 {s4}, i64 {raw}"));
                out
            }
            Type::Int32 => {
                let tr = self.next_reg();
                let s1 = self.next_reg();
                let s2 = self.next_reg();
                let s3 = self.next_reg();
                let s4 = self.next_reg();
                let out = self.next_reg();
                self.emit(format!("{tr} = trunc i64 {raw} to i32"));
                self.emit(format!("{s1} = select i1 {e3}, i32 2147483647, i32 -2147483648"));
                self.emit(format!("{s2} = select i1 {e2}, i32 -1, i32 {s1}"));
                self.emit(format!("{s3} = select i1 {e1}, i32 1, i32 {s2}"));
                self.emit(format!("{s4} = select i1 {e0}, i32 0, i32 {s3}"));
                self.emit(format!("{out} = select i1 {is_edge}, i32 {s4}, i32 {tr}"));
                out
            }
            Type::UInt8 => {
                let tr = self.next_reg();
                let s1 = self.next_reg();
                let s2 = self.next_reg();
                let s3 = self.next_reg();
                let s4 = self.next_reg();
                let out = self.next_reg();
                self.emit(format!("{tr} = trunc i64 {raw} to i8"));
                self.emit(format!("{s1} = select i1 {e3}, i8 127, i8 128"));
                self.emit(format!("{s2} = select i1 {e2}, i8 255, i8 {s1}"));
                self.emit(format!("{s3} = select i1 {e1}, i8 1, i8 {s2}"));
                self.emit(format!("{s4} = select i1 {e0}, i8 0, i8 {s3}"));
                self.emit(format!("{out} = select i1 {is_edge}, i8 {s4}, i8 {tr}"));
                out
            }
            Type::Float64 => {
                let masked = self.next_reg();
                let fp = self.next_reg();
                let scaled = self.next_reg();
                let s1 = self.next_reg();
                let s2 = self.next_reg();
                let s3 = self.next_reg();
                let s4 = self.next_reg();
                let out = self.next_reg();
                self.emit(format!("{masked} = srem i64 {raw}, 1000000000"));
                self.emit(format!("{fp} = sitofp i64 {masked} to double"));
                self.emit(format!("{scaled} = fdiv double {fp}, 1000.0"));
                self.emit(format!("{s1} = select i1 {e3}, double 1.0e12, double -1.0e12"));
                self.emit(format!("{s2} = select i1 {e2}, double -1.0, double {s1}"));
                self.emit(format!("{s3} = select i1 {e1}, double 1.0, double {s2}"));
                self.emit(format!("{s4} = select i1 {e0}, double 0.0, double {s3}"));
                self.emit(format!("{out} = select i1 {is_edge}, double {s4}, double {scaled}"));
                out
            }
            Type::Bool => {
                let tr = self.next_reg();
                let out = self.next_reg();
                self.emit(format!("{tr} = trunc i64 {raw} to i1"));
                self.emit(format!("{out} = select i1 {is_edge}, i1 {e1}, i1 {tr}"));
                out
            }
            _ => Self::zero_value(ty).to_string(),
        }
    }

    fn emit_xorshift64_fn(&mut self) {
        self.functions.push(
            "\
define i64 @__i_xorshift64(ptr %state) {
entry:
  %s0 = load i64, ptr %state
  %sh1 = shl i64 %s0, 13
  %s1 = xor i64 %s0, %sh1
  %sh2 = lshr i64 %s1, 7
  %s2 = xor i64 %s1, %sh2
  %sh3 = shl i64 %s2, 17
  %s3 = xor i64 %s2, %sh3
  store i64 %s3, ptr %state
  ret i64 %s3
}"
            .to_string(),
        );
    }

    fn emit_test_main(&mut self, tests: &[(String, String)], const_stmts: &[&Stmt]) {
        self.reg_id = 0;
        self.lbl_id = 0;
        self.terminated = false;
        self.current_ret = Type::Int32;
        self.current_fn_name.clear();
        self.fn_ensures.clear();
        self.in_main = true;
        self.in_can_fail = false;
        self.test_ctx = TestContext::None;
        self.scopes = vec![HashMap::new()];
        self.mem_stack.clear();
        self.loop_stack.clear();
        self.entry_allocas.clear();
        self.body.clear();
        self.decls.declare_printf();

        for s in const_stmts {
            self.emit_stmt(s);
        }

        let passed_slot = self.alloc_entry("i64");
        let failed_slot = self.alloc_entry("i64");
        self.emit(format!("store i64 0, ptr {passed_slot}"));
        self.emit(format!("store i64 0, ptr {failed_slot}"));

        for (fn_name, test_name) in tests {
            let ok = self.next_reg();
            self.emit(format!("{ok} = call i1 @{fn_name}()"));
            let pass_lbl = self.next_lbl("test.pass");
            let fail_lbl = self.next_lbl("test.fail");
            let next_lbl = self.next_lbl("test.next");
            self.emit_cond_br(&ok, &pass_lbl, &fail_lbl);

            self.start_block(&pass_lbl);
            let pfmt = self.str_ptr("  \x1b[1;32mPASS\x1b[0m %s\n");
            let nm_p = self.str_ptr(test_name);
            let c1 = self.next_reg();
            self.emit(format!("{c1} = call i32 (ptr, ...) @printf(ptr {pfmt}, ptr {nm_p})"));
            let pv = self.next_reg();
            let pv2 = self.next_reg();
            self.emit(format!("{pv} = load i64, ptr {passed_slot}"));
            self.emit(format!("{pv2} = add i64 {pv}, 1"));
            self.emit(format!("store i64 {pv2}, ptr {passed_slot}"));
            self.emit_br(&next_lbl);

            self.start_block(&fail_lbl);
            let ffmt = self.str_ptr("  \x1b[1;31mFAIL\x1b[0m %s\n");
            let nm_f = self.str_ptr(test_name);
            let c2 = self.next_reg();
            self.emit(format!("{c2} = call i32 (ptr, ...) @printf(ptr {ffmt}, ptr {nm_f})"));
            let fv = self.next_reg();
            let fv2 = self.next_reg();
            self.emit(format!("{fv} = load i64, ptr {failed_slot}"));
            self.emit(format!("{fv2} = add i64 {fv}, 1"));
            self.emit(format!("store i64 {fv2}, ptr {failed_slot}"));
            self.emit_br(&next_lbl);

            self.start_block(&next_lbl);
        }

        let p_tot = self.next_reg();
        let f_tot = self.next_reg();
        self.emit(format!("{p_tot} = load i64, ptr {passed_slot}"));
        self.emit(format!("{f_tot} = load i64, ptr {failed_slot}"));
        let sum_fmt = self.str_ptr("\ntest result: %lld passed, %lld failed\n");
        let cs = self.next_reg();
        self.emit(format!(
            "{cs} = call i32 (ptr, ...) @printf(ptr {sum_fmt}, i64 {p_tot}, i64 {f_tot})"
        ));
        let any_fail = self.next_reg();
        let exit_code = self.next_reg();
        self.emit(format!("{any_fail} = icmp ne i64 {f_tot}, 0"));
        self.emit(format!("{exit_code} = select i1 {any_fail}, i32 1, i32 0"));
        self.emit_ret(format!("ret i32 {exit_code}"));
        self.finish_function("define i32 @main(i32 %argc, ptr %argv)".to_string());
    }

    fn emit_fuzz_main(
        &mut self,
        fuzzes: &[(String, String, Vec<FuzzParam>)],
        runs: u64,
        const_stmts: &[&Stmt],
    ) {
        self.reg_id = 0;
        self.lbl_id = 0;
        self.terminated = false;
        self.current_ret = Type::Int32;
        self.current_fn_name.clear();
        self.fn_ensures.clear();
        self.in_main = true;
        self.in_can_fail = false;
        self.test_ctx = TestContext::None;
        self.scopes = vec![HashMap::new()];
        self.mem_stack.clear();
        self.loop_stack.clear();
        self.entry_allocas.clear();
        self.body.clear();
        self.decls.declare_printf();

        for s in const_stmts {
            self.emit_stmt(s);
        }

        let passed_slot = self.alloc_entry("i64");
        let failed_slot = self.alloc_entry("i64");
        let runs_total = runs.max(1) as i64;
        self.emit(format!("store i64 0, ptr {passed_slot}"));
        self.emit(format!("store i64 0, ptr {failed_slot}"));

        for (idx, (fn_name, fuzz_name, params)) in fuzzes.iter().enumerate() {
            let seed_slot = self.alloc_entry("i64");
            let iter_slot = self.alloc_entry("i64");
            let had_fail_slot = self.alloc_entry("i1");
            // 0x9E3779B97F4A7C15 mixed with fuzz index for deterministic distinct streams
            let init_seed = (-7046029254386353131i64).wrapping_add((idx as i64).wrapping_mul(1000003));
            let safe_seed = if init_seed == 0 { 1 } else { init_seed };
            self.emit(format!("store i64 {safe_seed}, ptr {seed_slot}"));
            self.emit(format!("store i64 0, ptr {iter_slot}"));
            self.emit(format!("store i1 false, ptr {had_fail_slot}"));

            let cond_lbl = self.next_lbl("fuzz.cond");
            let body_lbl = self.next_lbl("fuzz.body");
            let fail_lbl = self.next_lbl("fuzz.fail");
            let step_lbl = self.next_lbl("fuzz.step");
            let done_lbl = self.next_lbl("fuzz.done");
            let pass_lbl = self.next_lbl("fuzz.pass");
            let next_lbl = self.next_lbl("fuzz.next");

            self.emit_br(&cond_lbl);
            self.start_block(&cond_lbl);
            let cur_i = self.next_reg();
            let more = self.next_reg();
            self.emit(format!("{cur_i} = load i64, ptr {iter_slot}"));
            self.emit(format!("{more} = icmp ult i64 {cur_i}, {runs_total}"));
            self.emit_cond_br(&more, &body_lbl, &done_lbl);

            self.start_block(&body_lbl);
            let mut call_args = Vec::new();
            let mut saved_vals = Vec::new();
            for (pi, p) in params.iter().enumerate() {
                let v = self.emit_fuzz_value(&seed_slot, &cur_i, pi, &p.ty);
                call_args.push(format!("{} {v}", p.ty.llvm_name()));
                saved_vals.push((p.name.clone(), v, p.ty.clone()));
            }
            let ok = self.next_reg();
            self.emit(format!("{ok} = call i1 @{fn_name}({})", call_args.join(", ")));
            self.emit_cond_br(&ok, &step_lbl, &fail_lbl);

            self.start_block(&fail_lbl);
            let ffmt = self.str_ptr("  \x1b[1;31mFAIL\x1b[0m %s (run %lld) — counterexample: ");
            let nm_f = self.str_ptr(fuzz_name);
            let cf = self.next_reg();
            self.emit(format!(
                "{cf} = call i32 (ptr, ...) @printf(ptr {ffmt}, ptr {nm_f}, i64 {cur_i})"
            ));
            for (si, (pname, v, pty)) in saved_vals.into_iter().enumerate() {
                let prefix = if si == 0 {
                    format!("{pname} = ")
                } else {
                    format!(", {pname} = ")
                };
                let pfx_ptr = self.str_ptr(&prefix);
                let cp = self.next_reg();
                self.emit(format!("{cp} = call i32 (ptr, ...) @printf(ptr {pfx_ptr})"));
                self.emit_print_value(v, &pty, false);
            }
            let nl = self.str_ptr("\n");
            let cnl = self.next_reg();
            self.emit(format!("{cnl} = call i32 (ptr, ...) @printf(ptr {nl})"));
            self.emit(format!("store i1 true, ptr {had_fail_slot}"));
            let fv = self.next_reg();
            let fv2 = self.next_reg();
            self.emit(format!("{fv} = load i64, ptr {failed_slot}"));
            self.emit(format!("{fv2} = add i64 {fv}, 1"));
            self.emit(format!("store i64 {fv2}, ptr {failed_slot}"));
            self.emit_br(&done_lbl);

            self.start_block(&step_lbl);
            let ni = self.next_reg();
            self.emit(format!("{ni} = add i64 {cur_i}, 1"));
            self.emit(format!("store i64 {ni}, ptr {iter_slot}"));
            self.emit_br(&cond_lbl);

            self.start_block(&done_lbl);
            let failed = self.next_reg();
            self.emit(format!("{failed} = load i1, ptr {had_fail_slot}"));
            self.emit_cond_br(&failed, &next_lbl, &pass_lbl);

            self.start_block(&pass_lbl);
            let pfmt = self.str_ptr("  \x1b[1;32mPASS\x1b[0m %s (%lld runs)\n");
            let nm_p = self.str_ptr(fuzz_name);
            let cp = self.next_reg();
            self.emit(format!(
                "{cp} = call i32 (ptr, ...) @printf(ptr {pfmt}, ptr {nm_p}, i64 {runs_total})"
            ));
            let pv = self.next_reg();
            let pv2 = self.next_reg();
            self.emit(format!("{pv} = load i64, ptr {passed_slot}"));
            self.emit(format!("{pv2} = add i64 {pv}, 1"));
            self.emit(format!("store i64 {pv2}, ptr {passed_slot}"));
            self.emit_br(&next_lbl);

            self.start_block(&next_lbl);
        }

        let p_tot = self.next_reg();
        let f_tot = self.next_reg();
        self.emit(format!("{p_tot} = load i64, ptr {passed_slot}"));
        self.emit(format!("{f_tot} = load i64, ptr {failed_slot}"));
        let sum_fmt = self.str_ptr("\nfuzz result: %lld passed, %lld failed\n");
        let cs = self.next_reg();
        self.emit(format!(
            "{cs} = call i32 (ptr, ...) @printf(ptr {sum_fmt}, i64 {p_tot}, i64 {f_tot})"
        ));
        let any_fail = self.next_reg();
        let exit_code = self.next_reg();
        self.emit(format!("{any_fail} = icmp ne i64 {f_tot}, 0"));
        self.emit(format!("{exit_code} = select i1 {any_fail}, i32 1, i32 0"));
        self.emit_ret(format!("ret i32 {exit_code}"));
        self.finish_function("define i32 @main(i32 %argc, ptr %argv)".to_string());
    }
}

#[allow(dead_code)]
pub fn emit_llvm_ir(program: &Program) -> String {
    emit_llvm_ir_with_options(program, CompileMode::Normal, cfg!(windows), true)
}

pub fn emit_llvm_ir_with_mode(program: &Program, mode: CompileMode) -> String {
    emit_llvm_ir_with_options(program, mode, cfg!(windows), true)
}

#[allow(dead_code)]
pub fn emit_llvm_ir_for_target(program: &Program, mode: CompileMode, target_windows: bool) -> String {
    emit_llvm_ir_with_options(program, mode, target_windows, true)
}

pub fn emit_llvm_ir_with_options(
    program: &Program,
    mode: CompileMode,
    target_windows: bool,
    contracts_enabled: bool,
) -> String {
    let mut em = Emitter::new(target_windows, contracts_enabled);
    em.uses_mock_files = stmts_have_mock(&program.statements, MockKind::Files);
    em.uses_mock_io = stmts_have_mock(&program.statements, MockKind::Io);

    // Pass 1: register groups, choices, functions, externals, and top-level const globals.
    for stmt in &program.statements {
        match &stmt.kind {
            StmtKind::Group { name, derives, fields } => {
                em.groups.insert(name.clone(), fields.clone());
                em.group_derives.insert(name.clone(), derives.clone());
            }
            StmtKind::Choice { name, variants } => {
                em.choices.insert(name.clone(), variants.clone());
            }
            StmtKind::Fn { name, params, return_type, can_fail, .. } => {
                em.fn_sigs.insert(
                    name.clone(),
                    (params.iter().map(|p| p.ty.clone()).collect(), return_type.clone(), *can_fail),
                );
            }
            StmtKind::External { name, params, return_type } => {
                let ptypes: Vec<Type> = params.iter().map(|p| p.ty.clone()).collect();
                let llvm_params = ptypes
                    .iter()
                    .map(|t| t.llvm_name())
                    .collect::<Vec<_>>()
                    .join(", ");
                em.decls.declare_once(name, &return_type.llvm_name(), &llvm_params);
                em.fn_sigs.insert(name.clone(), (ptypes, return_type.clone(), false));
            }
            StmtKind::Let { name, is_const: true, annotation, value } => {
                let ty = annotation.clone().unwrap_or_else(|| em.infer_const_type(value));
                let gname = format!("@gconst.{name}");
                em.globals.push(format!(
                    "{gname} = internal global {} {}",
                    ty.llvm_name(),
                    Emitter::zero_value(&ty)
                ));
                em.global_consts.insert(name.clone(), (gname, ty));
            }
            _ => {}
        }
    }

    // Pass 2: emit user functions.
    for stmt in &program.statements {
        if let StmtKind::Fn { name, params, return_type, can_fail, body, .. } = &stmt.kind {
            em.reg_id = 0;
            em.lbl_id = 0;
            em.terminated = false;
            em.current_ret = return_type.clone();
            em.current_fn_name = name.clone();
            em.fn_ensures = body
                .iter()
                .filter_map(|s| match &s.kind {
                    StmtKind::Ensure(cond) => Some((cond.clone(), s.span.line)),
                    _ => None,
                })
                .collect();
            em.in_main = false;
            em.in_can_fail = *can_fail;
            em.test_ctx = TestContext::None;
            em.scopes = vec![HashMap::new()];
            em.mem_stack.clear();
            em.mock_stack.clear();
            em.loop_stack.clear();
            em.entry_allocas.clear();
            em.body.clear();

            let sig = params
                .iter()
                .map(|p| format!("{} %.arg.{}", p.ty.llvm_name(), p.name))
                .collect::<Vec<_>>()
                .join(", ");
            for p in params {
                let slot = em.alloc_entry(&p.ty.llvm_name());
                em.emit(format!("store {} %.arg.{}, ptr {slot}", p.ty.llvm_name(), p.name));
                if let Some(scope) = em.scopes.last_mut() {
                    scope.insert(p.name.clone(), Slot { ptr: slot, ty: p.ty.clone() });
                }
            }
            for s in body {
                em.emit_stmt(s);
            }
            if !em.terminated {
                em.emit_all_ensures(None);
                em.free_mem_from_depth(0);
                em.exit_mocks_from_depth(0);
                let fallback = if *can_fail {
                    let packed = em.emit_pack_ok(return_type, None);
                    format!("ret {} {packed}", Emitter::fallible_ret_llvm(return_type))
                } else if *return_type == Type::Void {
                    "ret void".to_string()
                } else {
                    format!("ret {} {}", return_type.llvm_name(), Emitter::zero_value(return_type))
                };
                em.emit_ret(fallback);
            }
            let ret_llvm = if *can_fail {
                Emitter::fallible_ret_llvm(return_type)
            } else {
                return_type.llvm_name()
            };
            em.finish_function(format!("define {ret_llvm} @{name}({sig})"));
        }
    }

    let const_stmts: Vec<&Stmt> = program
        .statements
        .iter()
        .filter(|s| matches!(s.kind, StmtKind::Let { is_const: true, .. }))
        .collect();

    // Pass 3/4: emit entry point according to compile mode.
    match mode {
        CompileMode::Test => {
            let mut tests = Vec::new();
            let mut idx = 0usize;
            for stmt in &program.statements {
                if let StmtKind::Test { name, body } = &stmt.kind {
                    let fn_name = format!("__i_test_{idx}");
                    idx += 1;
                    em.reg_id = 0;
                    em.lbl_id = 0;
                    em.terminated = false;
                    em.current_ret = Type::Bool;
                    em.current_fn_name.clear();
                    em.fn_ensures.clear();
                    em.in_main = false;
                    em.in_can_fail = false;
                    em.test_ctx = TestContext::Test;
                    em.scopes = vec![HashMap::new()];
                    em.mem_stack.clear();
                    em.mock_stack.clear();
                    em.loop_stack.clear();
                    em.entry_allocas.clear();
                    em.body.clear();
                    for s in body {
                        em.emit_stmt(s);
                    }
                    if !em.terminated {
                        em.free_mem_from_depth(0);
                        em.exit_mocks_from_depth(0);
                        em.emit_ret("ret i1 true".to_string());
                    }
                    em.finish_function(format!("define i1 @{fn_name}()"));
                    tests.push((fn_name, name.clone()));
                }
            }
            em.emit_test_main(&tests, &const_stmts);
        }
        CompileMode::Fuzz { runs } => {
            em.emit_xorshift64_fn();
            let mut fuzzes = Vec::new();
            let mut idx = 0usize;
            for stmt in &program.statements {
                if let StmtKind::Fuzz { name, params, body } = &stmt.kind {
                    let fn_name = format!("__i_fuzz_body_{idx}");
                    idx += 1;
                    em.reg_id = 0;
                    em.lbl_id = 0;
                    em.terminated = false;
                    em.current_ret = Type::Bool;
                    em.current_fn_name.clear();
                    em.fn_ensures.clear();
                    em.in_main = false;
                    em.in_can_fail = false;
                    em.test_ctx = TestContext::FuzzBody;
                    em.scopes = vec![HashMap::new()];
                    em.mem_stack.clear();
                    em.mock_stack.clear();
                    em.loop_stack.clear();
                    em.entry_allocas.clear();
                    em.body.clear();

                    let sig = params
                        .iter()
                        .map(|p| format!("{} %.arg.{}", p.ty.llvm_name(), p.name))
                        .collect::<Vec<_>>()
                        .join(", ");
                    for p in params {
                        let slot = em.alloc_entry(&p.ty.llvm_name());
                        em.emit(format!("store {} %.arg.{}, ptr {slot}", p.ty.llvm_name(), p.name));
                        if let Some(scope) = em.scopes.last_mut() {
                            scope.insert(p.name.clone(), Slot { ptr: slot, ty: p.ty.clone() });
                        }
                    }
                    for s in body {
                        em.emit_stmt(s);
                    }
                    if !em.terminated {
                        em.free_mem_from_depth(0);
                        em.exit_mocks_from_depth(0);
                        em.emit_ret("ret i1 true".to_string());
                    }
                    em.finish_function(format!("define i1 @{fn_name}({sig})"));
                    fuzzes.push((fn_name, name.clone(), params.clone()));
                }
            }
            em.emit_fuzz_main(&fuzzes, runs, &const_stmts);
        }
        CompileMode::Normal | CompileMode::Wasm => {
            let has_top_level = program.statements.iter().any(|stmt| {
                !matches!(
                    stmt.kind,
                    StmtKind::Fn { .. }
                        | StmtKind::Group { .. }
                        | StmtKind::Choice { .. }
                        | StmtKind::External { .. }
                        | StmtKind::Link(_)
                        | StmtKind::Use(_)
                        | StmtKind::Test { .. }
                        | StmtKind::Fuzz { .. }
                )
            });

            if mode == CompileMode::Normal || has_top_level {
                em.reg_id = 0;
                em.lbl_id = 0;
                em.terminated = false;
                em.current_ret = Type::Int32;
                em.current_fn_name.clear();
                em.fn_ensures.clear();
                em.in_main = true;
                em.in_can_fail = false;
                em.test_ctx = TestContext::None;
                em.scopes = vec![HashMap::new()];
                em.mem_stack.clear();
                em.mock_stack.clear();
                em.loop_stack.clear();
                em.entry_allocas.clear();
                em.body.clear();

                for stmt in &program.statements {
                    if !matches!(
                        stmt.kind,
                        StmtKind::Fn { .. }
                            | StmtKind::Group { .. }
                            | StmtKind::Choice { .. }
                            | StmtKind::External { .. }
                            | StmtKind::Link(_)
                            | StmtKind::Use(_)
                            | StmtKind::Test { .. }
                            | StmtKind::Fuzz { .. }
                    ) {
                        em.emit_stmt(stmt);
                    }
                }
                if !em.terminated {
                    em.free_mem_from_depth(0);
                    em.exit_mocks_from_depth(0);
                    em.emit_ret("ret i32 0".to_string());
                }
                em.finish_function("define i32 @main(i32 %argc, ptr %argv)".to_string());
            }
        }
    }

    // Ensure all C declarations required by emitted runtime_ir blocks are present.
    let need_strdup = em.uses_strdup
        || em.uses_mock_files
        || em.uses_mock_io
        || em.uses_replace
        || em.uses_split;
    if em.uses_mock_files {
        em.decls.declare_strcmp();
        em.decls.declare_strlen();
        em.decls.declare_malloc();
        em.decls.declare_realloc();
        em.decls.declare_memcpy();
        em.decls.declare_free();
    }
    if em.uses_mock_io {
        em.decls.declare_strlen();
        em.decls.declare_realloc();
        em.decls.declare_memcpy();
    }
    if em.uses_contains {
        em.decls.declare_strlen();
        em.decls.declare_strstr();
    }
    if em.uses_starts_with || em.uses_ends_with {
        em.decls.declare_strlen();
        em.decls.declare_strncmp();
    }
    if em.uses_trim {
        em.decls.declare_strlen();
        em.decls.declare_malloc();
        em.decls.declare_memcpy();
    }
    if em.uses_replace {
        em.decls.declare_strlen();
        em.decls.declare_strstr();
        em.decls.declare_malloc();
        em.decls.declare_memcpy();
    }
    if em.uses_split {
        em.decls.declare_strlen();
        em.decls.declare_strstr();
        em.decls.declare_malloc();
        em.decls.declare_realloc();
        em.decls.declare_memcpy();
    }
    if em.uses_match_pattern || em.uses_json_escape {
        em.decls.declare_strlen();
    }
    if em.uses_json_escape {
        em.decls.declare_malloc();
    }
    if em.uses_json_get {
        em.decls.declare_strlen();
        em.decls.declare_strncmp();
        em.decls.declare_malloc();
        em.decls.declare_memcpy();
    }
    if need_strdup {
        em.decls.declare_strlen();
        em.decls.declare_malloc();
        em.decls.declare_memcpy();
    }

    // Assemble full module text.
    let mut out = String::new();
    let _ = writeln!(out, "; ModuleID = \"i_lang_module\"");
    let _ = writeln!(out, "; Generated by I Programming Language v5.0.0 (opaque pointers)");
    if mode == CompileMode::Wasm {
        let _ = writeln!(out, "target triple = \"wasm32-unknown-unknown\"");
    }
    let _ = writeln!(out);

    if em.uses_list || em.uses_split {
        let _ = writeln!(out, "%struct.IList = type {{ ptr, i64, i64 }}");
    }
    let mut group_names: Vec<String> = em.groups.keys().cloned().collect();
    group_names.sort();
    for gname in group_names {
        if let Some(fields) = em.groups.get(&gname) {
            let ftypes = fields
                .iter()
                .map(|f| f.ty.llvm_name())
                .collect::<Vec<_>>()
                .join(", ");
            let _ = writeln!(out, "%struct.{gname} = type {{ {ftypes} }}");
        }
    }
    let mut choice_names: Vec<String> = em.choices.keys().cloned().collect();
    choice_names.sort();
    for cname in choice_names {
        if let Some(variants) = em.choices.get(&cname) {
            let max_bytes = em.choice_payload_bytes(variants);
            if max_bytes == 0 {
                let _ = writeln!(out, "%struct.{cname} = type {{ i32 }}");
            } else {
                let _ = writeln!(out, "%struct.{cname} = type {{ i32, [{max_bytes} x i8] }}");
            }
        }
    }
    for t in &em.extra_types {
        let _ = writeln!(out, "{t}");
    }
    if em.uses_list
        || em.uses_split
        || !em.groups.is_empty()
        || !em.choices.is_empty()
        || !em.extra_types.is_empty()
    {
        let _ = writeln!(out);
    }

    em.decls.write_to(&mut out);
    let _ = writeln!(out);

    for g in &em.globals {
        let _ = writeln!(out, "{g}");
    }
    if !em.globals.is_empty() {
        let _ = writeln!(out);
    }

    // Emit self-contained v5.0.0 runtime IR blocks on demand.
    if need_strdup {
        out.push_str(runtime_ir::STRDUP_IR);
        let _ = writeln!(out);
    }
    if em.uses_mock_files {
        out.push_str(runtime_ir::MOCK_FILES_IR);
        let _ = writeln!(out);
    }
    if em.uses_mock_io {
        out.push_str(runtime_ir::MOCK_IO_IR);
        let _ = writeln!(out);
    }
    if em.uses_contains {
        out.push_str(runtime_ir::STR_CONTAINS_IR);
        let _ = writeln!(out);
    }
    if em.uses_starts_with {
        out.push_str(runtime_ir::STR_STARTS_WITH_IR);
        let _ = writeln!(out);
    }
    if em.uses_ends_with {
        out.push_str(runtime_ir::STR_ENDS_WITH_IR);
        let _ = writeln!(out);
    }
    if em.uses_trim {
        out.push_str(runtime_ir::STR_TRIM_IR);
        let _ = writeln!(out);
    }
    if em.uses_replace {
        out.push_str(runtime_ir::STR_REPLACE_IR);
        let _ = writeln!(out);
    }
    if em.uses_split {
        out.push_str(runtime_ir::STR_SPLIT_IR);
        let _ = writeln!(out);
    }
    if em.uses_match_pattern {
        out.push_str(runtime_ir::MATCH_PATTERN_IR);
        let _ = writeln!(out);
    }
    if em.uses_json_escape {
        out.push_str(runtime_ir::JSON_ESCAPE_IR);
        let _ = writeln!(out);
    }
    if em.uses_json_get {
        out.push_str(runtime_ir::JSON_GET_IR);
        let _ = writeln!(out);
    }

    for f in &em.extra_functions {
        let _ = writeln!(out, "{f}");
        let _ = writeln!(out);
    }

    for f in &em.functions {
        let _ = writeln!(out, "{f}");
        let _ = writeln!(out);
    }

    out
}
