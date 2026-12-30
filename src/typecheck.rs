use std::collections::{HashMap, HashSet};
use crate::ast::{
    AssignOp, AssignTarget, BinaryOp, ChoiceVariant, DeriveTrait, Effect, Expr, ExprKind,
    GroupField, InterpPart, MatchPattern, NamedArg, Program, RepeatKind, Stmt, StmtKind, Type,
    UnaryOp,
};
use crate::error::{closest_match, Diagnostic};
use crate::stdlib::{lookup_builtin, BuiltinKind, BUILTIN_NAMES};
use crate::token::Span;

#[derive(Clone)]
struct FnSig {
    params: Vec<Type>,
    return_type: Type,
    effects: Vec<Effect>,
    can_fail: bool,
}

#[derive(Clone)]
struct VarInfo {
    ty: Type,
    is_const: bool,
    moved_at: Option<Span>,
    from_local_ptr: bool,
}

pub fn is_assignable(target: &Type, value: &Type) -> bool {
    if target == value {
        return true;
    }
    if target.is_int() && value.is_int() {
        return true;
    }
    if *target == Type::Float64 && (value.is_float() || value.is_int()) {
        return true;
    }
    if *target == Type::Float32 && (value.is_float() || value.is_int()) {
        return true;
    }
    if *target == Type::RawPtr && value.is_pointer_like() {
        return true;
    }
    if matches!(target, Type::Ptr(_)) && *value == Type::RawPtr {
        return true;
    }
    false
}

pub fn is_castable(from: &Type, to: &Type) -> bool {
    if from == to {
        return true;
    }
    if from.is_numeric() && to.is_numeric() {
        return true;
    }
    if *from == Type::Bool && to.is_int() {
        return true;
    }
    if from.is_int() && *to == Type::Bool {
        return true;
    }
    if from.is_pointer_like() && to.is_pointer_like() {
        return true;
    }
    if from.is_int() && to.is_pointer_like() {
        return true;
    }
    if from.is_pointer_like() && to.is_int() {
        return true;
    }
    false
}

pub fn promote_numeric(a: &Type, b: &Type) -> Type {
    if *a == Type::Float64 || *b == Type::Float64 {
        return Type::Float64;
    }
    if *a == Type::Float32 || *b == Type::Float32 {
        return Type::Float32;
    }
    if a.is_unsigned_int() && b.is_unsigned_int() {
        return if a.bit_width() >= b.bit_width() {
            a.clone()
        } else {
            b.clone()
        };
    }
    if *a == Type::Int64 || *b == Type::Int64 || *a == Type::UInt64 || *b == Type::UInt64 {
        return Type::Int64;
    }
    if *a == Type::Int32 || *b == Type::Int32 || *a == Type::UInt32 || *b == Type::UInt32 {
        return Type::Int32;
    }
    if *a == Type::Int16 || *b == Type::Int16 {
        return Type::Int16;
    }
    if *a == Type::UInt8 || *b == Type::UInt8 {
        return Type::UInt8;
    }
    Type::Int8
}

fn is_movable_type(ty: &Type) -> bool {
    matches!(ty, Type::List(_) | Type::Mem | Type::Group(_))
}

fn all_effects() -> HashSet<Effect> {
    let mut set = HashSet::new();
    set.insert(Effect::Io);
    set.insert(Effect::Files);
    set.insert(Effect::Memory);
    set.insert(Effect::Ffi);
    set
}

fn effect_reason(effect: Effect) -> &'static str {
    match effect {
        Effect::Io => "print or read input",
        Effect::Files => "access files",
        Effect::Memory => "use raw memory or pointers",
        Effect::Ffi => "call external C functions",
    }
}

struct Checker {
    fns: HashMap<String, FnSig>,
    groups: HashMap<String, Vec<GroupField>>,
    group_derives: HashMap<String, Vec<DeriveTrait>>,
    choices: HashMap<String, Vec<ChoiceVariant>>,
    consts: HashMap<String, Type>,
    scopes: Vec<HashMap<String, VarInfo>>,
    current_ret: Type,
    current_fn_name: String,
    allowed_effects: HashSet<Effect>,
    in_fn: bool,
    in_can_fail: bool,
    in_verify: bool,
    loop_depth: usize,
    diags: Vec<Diagnostic>,
}

impl Checker {
    fn new() -> Self {
        Self {
            fns: HashMap::new(),
            groups: HashMap::new(),
            group_derives: HashMap::new(),
            choices: HashMap::new(),
            consts: HashMap::new(),
            scopes: vec![HashMap::new()],
            current_ret: Type::Void,
            current_fn_name: String::new(),
            allowed_effects: all_effects(),
            in_fn: false,
            in_can_fail: false,
            in_verify: false,
            loop_depth: 0,
            diags: Vec::new(),
        }
    }

    fn group_has_derive(&self, gname: &str, trait_: DeriveTrait) -> bool {
        self.group_derives
            .get(gname)
            .map(|ds| ds.contains(&trait_))
            .unwrap_or(false)
    }

    fn require_derive(&mut self, gname: &str, trait_: DeriveTrait, span: &Span, action: &str) {
        if !self.group_has_derive(gname, trait_) {
            let tname = trait_.display_name();
            self.diags.push(
                Diagnostic::error(
                    span.clone(),
                    format!("cannot {action} '{gname}' without '@derive({tname})'"),
                )
                .with_hint(format!(
                    "Add '@derive({tname})' above 'group {gname}'."
                )),
            );
        }
    }

    fn collect_task_conflicts(expr: &Expr, refs: &mut Vec<(String, String)>) {
        match &expr.kind {
            ExprKind::Move(name) => refs.push((name.clone(), "moved".to_string())),
            ExprKind::AddressOf(target) => {
                if let ExprKind::Ident(name) = &target.kind {
                    refs.push((name.clone(), "shared via 'address of'".to_string()));
                } else {
                    Self::collect_task_conflicts(target, refs);
                }
            }
            ExprKind::Call { args, .. } | ExprKind::ChoiceInit { args, .. } => {
                for a in args {
                    Self::collect_task_conflicts(&a.value, refs);
                }
            }
            ExprKind::Binary { left, right, .. } => {
                Self::collect_task_conflicts(left, refs);
                Self::collect_task_conflicts(right, refs);
            }
            ExprKind::Unary { operand, .. }
            | ExprKind::Cast { expr: operand, .. }
            | ExprKind::ValueAt(operand)
            | ExprKind::Try(operand) => {
                Self::collect_task_conflicts(operand, refs);
            }
            ExprKind::Index { target, index } => {
                Self::collect_task_conflicts(target, refs);
                Self::collect_task_conflicts(index, refs);
            }
            ExprKind::Field { target, .. } => Self::collect_task_conflicts(target, refs),
            ExprKind::Method { target, args, .. } => {
                Self::collect_task_conflicts(target, refs);
                for a in args {
                    Self::collect_task_conflicts(a, refs);
                }
            }
            ExprKind::List(items) => {
                for item in items {
                    Self::collect_task_conflicts(item, refs);
                }
            }
            _ => {}
        }
    }

    fn require_effect(&mut self, effect: Effect, span: &Span, action_hint: &str) {
        if !self.allowed_effects.contains(&effect) {
            let eff_name = effect.display_name();
            let fn_name = if self.current_fn_name.is_empty() {
                "this function"
            } else {
                &self.current_fn_name
            };
            self.diags.push(
                Diagnostic::error(
                    span.clone(),
                    format!("function '{fn_name}' cannot {action_hint} without effect '{eff_name}'"),
                )
                .with_hint(format!(
                    "Add 'needs {eff_name}' to function '{fn_name}' so it is allowed to {}.",
                    effect_reason(effect)
                )),
            );
        }
    }

    fn lookup_var(&self, name: &str) -> Option<VarInfo> {
        for scope in self.scopes.iter().rev() {
            if let Some(info) = scope.get(name) {
                return Some(info.clone());
            }
        }
        self.consts.get(name).map(|ty| VarInfo {
            ty: ty.clone(),
            is_const: true,
            moved_at: None,
            from_local_ptr: false,
        })
    }

    fn lookup_var_mut(&mut self, name: &str) -> Option<&mut VarInfo> {
        for scope in self.scopes.iter_mut().rev() {
            if let Some(info) = scope.get_mut(name) {
                return Some(info);
            }
        }
        None
    }

    fn check_not_moved(&mut self, name: &str, span: &Span) {
        if let Some(info) = self.lookup_var(name) {
            if let Some(move_span) = info.moved_at {
                self.diags.push(
                    Diagnostic::error(
                        span.clone(),
                        format!("use of moved variable '{name}'"),
                    )
                    .with_hint(format!(
                        "'{name}' was moved on line {}. Reassign it before using it again.",
                        move_span.line
                    )),
                );
            }
        }
    }

    fn all_var_names(&self) -> Vec<String> {
        let mut names = Vec::new();
        for scope in self.scopes.iter().rev() {
            for k in scope.keys() {
                names.push(k.clone());
            }
        }
        for k in self.consts.keys() {
            names.push(k.clone());
        }
        names
    }

    fn all_callable_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.fns.keys().cloned().collect();
        names.extend(self.groups.keys().cloned());
        for b in BUILTIN_NAMES {
            names.push((*b).to_string());
        }
        names
    }

    fn define_var(&mut self, name: String, ty: Type, is_const: bool, from_local_ptr: bool) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(
                name,
                VarInfo {
                    ty,
                    is_const,
                    moved_at: None,
                    from_local_ptr,
                },
            );
        }
    }

    fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }

    fn pop_scope(&mut self) {
        if self.scopes.len() > 1 {
            self.scopes.pop();
        }
    }

    fn validate_type_exists(&mut self, ty: &Type, span: &Span) {
        match ty {
            Type::Group(name) => {
                if !self.groups.contains_key(name) && !self.choices.contains_key(name) {
                    let mut type_names: Vec<String> = self.groups.keys().cloned().collect();
                    type_names.extend(self.choices.keys().cloned());
                    let refs: Vec<&str> = type_names.iter().map(|s| s.as_str()).collect();
                    let mut diag = Diagnostic::error(span.clone(), format!("unknown type '{name}'"));
                    if let Some(sugg) = closest_match(name, refs) {
                        diag = diag.with_hint(format!("Did you mean '{sugg}'?"));
                    }
                    self.diags.push(diag);
                }
            }
            Type::Ptr(inner) | Type::List(inner) => self.validate_type_exists(inner, span),
            _ => {}
        }
    }

    fn check_choice_init(
        &mut self,
        choice_name: &str,
        variant_name: &str,
        args: &[NamedArg],
        span: &Span,
    ) -> Type {
        let Some(variants) = self.choices.get(choice_name).cloned() else {
            self.diags.push(Diagnostic::error(
                span.clone(),
                format!("unknown choice '{choice_name}'"),
            ));
            for arg in args {
                self.check_expr(&arg.value);
            }
            return Type::Group(choice_name.to_string());
        };
        let Some(variant) = variants.iter().find(|v| v.name == variant_name) else {
            let refs: Vec<&str> = variants.iter().map(|v| v.name.as_str()).collect();
            let mut diag = Diagnostic::error(
                span.clone(),
                format!("choice '{choice_name}' has no variant '{variant_name}'"),
            );
            if let Some(sugg) = closest_match(variant_name, refs) {
                diag = diag.with_hint(format!("Did you mean '{choice_name}.{sugg}'?"));
            }
            self.diags.push(diag);
            for arg in args {
                self.check_expr(&arg.value);
            }
            return Type::Group(choice_name.to_string());
        };

        let fields = &variant.fields;
        if fields.is_empty() && !args.is_empty() {
            self.diags.push(Diagnostic::error(
                span.clone(),
                format!("variant '{choice_name}.{variant_name}' takes no fields, got {}", args.len()),
            ));
            for arg in args {
                self.check_expr(&arg.value);
            }
            return Type::Group(choice_name.to_string());
        }

        let mut seen = vec![false; fields.len()];
        for (idx, arg) in args.iter().enumerate() {
            let got = self.check_expr(&arg.value);
            let matched = match &arg.name {
                Some(n) => fields.iter().position(|f| &f.name == n),
                None => {
                    if idx < fields.len() {
                        Some(idx)
                    } else {
                        None
                    }
                }
            };
            match matched {
                Some(fi) => {
                    if seen[fi] {
                        self.diags.push(Diagnostic::error(
                            arg.value.span.clone(),
                            format!(
                                "field '{}' specified more than once in '{choice_name}.{variant_name}'",
                                fields[fi].name
                            ),
                        ));
                    }
                    seen[fi] = true;
                    if !is_assignable(&fields[fi].ty, &got) {
                        self.diags.push(Diagnostic::error(
                            arg.value.span.clone(),
                            format!(
                                "field '{}' in '{choice_name}.{variant_name}' expects {}, got {}",
                                fields[fi].name,
                                fields[fi].ty.display_name(),
                                got.display_name()
                            ),
                        ));
                    }
                }
                None => {
                    let label = arg.name.clone().unwrap_or_else(|| format!("#{}", idx + 1));
                    let refs: Vec<&str> = fields.iter().map(|f| f.name.as_str()).collect();
                    let mut diag = Diagnostic::error(
                        arg.value.span.clone(),
                        format!("variant '{choice_name}.{variant_name}' has no field '{label}'"),
                    );
                    if let Some(sugg) = arg.name.as_deref().and_then(|n| closest_match(n, refs)) {
                        diag = diag.with_hint(format!("Did you mean '{sugg}'?"));
                    }
                    self.diags.push(diag);
                }
            }
        }
        for (fi, f) in fields.iter().enumerate() {
            if !seen[fi] {
                self.diags.push(Diagnostic::error(
                    span.clone(),
                    format!(
                        "missing field '{}' in '{choice_name}.{variant_name}'",
                        f.name
                    ),
                ));
            }
        }
        Type::Group(choice_name.to_string())
    }

    fn is_fallible_expr(&self, expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::Call { callee, .. } => {
                if matches!(lookup_builtin(callee), Some(BuiltinKind::JsonGet)) {
                    true
                } else {
                    self.fns
                        .get(callee)
                        .map(|s| s.can_fail)
                        .unwrap_or(false)
                }
            }
            _ => false,
        }
    }

    fn expr_is_local_ptr(&self, expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::AddressOf(target) => !matches!(target.kind, ExprKind::ValueAt(_)),
            ExprKind::Ident(name) => self
                .lookup_var(name)
                .map(|v| v.ty == Type::Mem || v.from_local_ptr)
                .unwrap_or(false),
            ExprKind::Move(name) => self
                .lookup_var(name)
                .map(|v| v.ty == Type::Mem || v.from_local_ptr)
                .unwrap_or(false),
            ExprKind::Cast { expr: inner, target } => {
                target.is_pointer_like() && self.expr_is_local_ptr(inner)
            }
            ExprKind::Index { target, .. } => self.expr_is_local_ptr(target),
            _ => false,
        }
    }

    /// Checks an expression. `allow_fallible` is true only immediately inside `try` or the LHS of `or`.
    fn check_expr(&mut self, expr: &Expr) -> Type {
        self.check_expr_inner(expr, false)
    }

    fn check_expr_inner(&mut self, expr: &Expr, allow_fallible: bool) -> Type {
        match &expr.kind {
            ExprKind::Int(_) => Type::Int64,
            ExprKind::Float(_) => Type::Float64,
            ExprKind::Bool(_) => Type::Bool,
            ExprKind::Null => Type::RawPtr,
            ExprKind::Str(_) => Type::Str,
            ExprKind::Sizeof(ty) => {
                self.validate_type_exists(ty, &expr.span);
                Type::Int64
            }
            ExprKind::Interp(parts) => {
                for p in parts {
                    if let InterpPart::Expr(e) = p {
                        let et = self.check_expr(e);
                        if let Type::Group(gname) = et {
                            self.require_derive(&gname, DeriveTrait::Show, &e.span, "format");
                        }
                    }
                }
                Type::Str
            }
            ExprKind::Ident(name) => match self.lookup_var(name) {
                Some(info) => {
                    self.check_not_moved(name, &expr.span);
                    info.ty
                }
                None => {
                    let names = self.all_var_names();
                    let refs: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
                    let mut diag = Diagnostic::error(
                        expr.span.clone(),
                        format!("unknown variable '{name}'"),
                    );
                    if let Some(sugg) = closest_match(name, refs) {
                        diag = diag.with_hint(format!("Did you mean '{sugg}'?"));
                    } else {
                        diag = diag.with_hint(format!(
                            "Create it before using it, for example: {name} = 0"
                        ));
                    }
                    self.diags.push(diag);
                    Type::Int64
                }
            },
            ExprKind::Move(name) => {
                let Some(info) = self.lookup_var(name) else {
                    self.diags.push(Diagnostic::error(
                        expr.span.clone(),
                        format!("unknown variable '{name}'"),
                    ));
                    return Type::Int64;
                };
                if info.is_const {
                    self.diags.push(Diagnostic::error(
                        expr.span.clone(),
                        format!("cannot move constant '{name}'"),
                    ));
                    return info.ty;
                }
                if let Some(prev) = info.moved_at {
                    self.diags.push(
                        Diagnostic::error(
                            expr.span.clone(),
                            format!("variable '{name}' was already moved"),
                        )
                        .with_hint(format!(
                            "'{name}' was previously moved on line {}. Reassign it before moving again.",
                            prev.line
                        )),
                    );
                    return info.ty;
                }
                if is_movable_type(&info.ty) {
                    if let Some(slot) = self.lookup_var_mut(name) {
                        slot.moved_at = Some(expr.span.clone());
                    }
                }
                info.ty
            }
            ExprKind::Try(inner) => {
                if !self.in_can_fail && self.in_fn && !self.in_verify {
                    self.diags.push(
                        Diagnostic::error(
                            expr.span.clone(),
                            "'try' can only be used inside a 'can fail' function or top-level code",
                        )
                        .with_hint(format!(
                            "Add 'can fail' to function '{}', or handle the error with 'or <default>'.",
                            self.current_fn_name
                        )),
                    );
                }
                if !self.is_fallible_expr(inner) {
                    self.diags.push(
                        Diagnostic::error(
                            inner.span.clone(),
                            "'try' expects a call to a 'can fail' function",
                        )
                        .with_hint("Only functions declared with 'can fail' need 'try'."),
                    );
                }
                self.check_expr_inner(inner, true)
            }
            ExprKind::List(items) => {
                if items.is_empty() {
                    return Type::List(Box::new(Type::Int64));
                }
                let mut elem = self.check_expr(&items[0]);
                for item in &items[1..] {
                    let it = self.check_expr(item);
                    if elem.is_numeric() && it.is_numeric() {
                        elem = promote_numeric(&elem, &it);
                    } else if !is_assignable(&elem, &it) {
                        self.diags.push(
                            Diagnostic::error(
                                item.span.clone(),
                                format!(
                                    "list items must have the same type: expected {}, got {}",
                                    elem.display_name(),
                                    it.display_name()
                                ),
                            )
                            .with_hint("Keep all values inside [ ] the same type."),
                        );
                    }
                }
                Type::List(Box::new(elem))
            }
            ExprKind::Unary { op, operand } => {
                let t = self.check_expr(operand);
                match op {
                    UnaryOp::Neg => {
                        if !t.is_numeric() {
                            self.diags.push(Diagnostic::error(
                                expr.span.clone(),
                                format!("cannot negate value of type {}", t.display_name()),
                            ));
                        }
                        t
                    }
                    UnaryOp::Not => {
                        if t != Type::Bool {
                            self.diags.push(Diagnostic::error(
                                expr.span.clone(),
                                format!("'not' expects bool, got {}", t.display_name()),
                            ));
                        }
                        Type::Bool
                    }
                }
            }
            ExprKind::Binary { op: BinaryOp::Or, left, right } if self.is_fallible_expr(left) => {
                let lt = self.check_expr_inner(left, true);
                let rt = self.check_expr(right);
                if lt == Type::Void {
                    self.diags.push(Diagnostic::error(
                        expr.span.clone(),
                        "cannot use 'or <fallback>' on a 'can fail' function that returns void",
                    ));
                    return Type::Void;
                }
                if !is_assignable(&lt, &rt) {
                    self.diags.push(
                        Diagnostic::error(
                            right.span.clone(),
                            format!(
                                "fallback value type mismatch: expected {}, got {}",
                                lt.display_name(),
                                rt.display_name()
                            ),
                        )
                        .with_hint(format!(
                            "Provide a fallback value compatible with {}.",
                            lt.display_name()
                        )),
                    );
                }
                lt
            }
            ExprKind::Binary { op, left, right } => {
                let lt = self.check_expr(left);
                let rt = self.check_expr(right);
                match op {
                    BinaryOp::And | BinaryOp::Or => {
                        if lt != Type::Bool || rt != Type::Bool {
                            self.diags.push(Diagnostic::error(
                                expr.span.clone(),
                                format!(
                                    "operator '{}' requires bool values, got {} and {}",
                                    op.as_str(),
                                    lt.display_name(),
                                    rt.display_name()
                                ),
                            ));
                        }
                        Type::Bool
                    }
                    BinaryOp::Eq | BinaryOp::Neq => {
                        if let (Type::Group(lg), Type::Group(rg)) = (&lt, &rt) {
                            if lg == rg {
                                self.require_derive(
                                    lg,
                                    DeriveTrait::Eq,
                                    &expr.span,
                                    &format!("compare with '{}'", op.as_str()),
                                );
                                return Type::Bool;
                            }
                        }
                        let compatible = lt == rt
                            || (lt.is_numeric() && rt.is_numeric())
                            || (lt.is_pointer_like() && rt.is_pointer_like());
                        if !compatible {
                            self.diags.push(Diagnostic::error(
                                expr.span.clone(),
                                format!(
                                    "cannot compare {} and {} with '{}'",
                                    lt.display_name(),
                                    rt.display_name(),
                                    op.as_str()
                                ),
                            ));
                        }
                        Type::Bool
                    }
                    BinaryOp::Lt | BinaryOp::Lte | BinaryOp::Gt | BinaryOp::Gte => {
                        if !(lt.is_numeric() && rt.is_numeric()) {
                            self.diags.push(Diagnostic::error(
                                expr.span.clone(),
                                format!(
                                    "operator '{}' requires numeric values, got {} and {}",
                                    op.as_str(),
                                    lt.display_name(),
                                    rt.display_name()
                                ),
                            ));
                        }
                        Type::Bool
                    }
                    BinaryOp::Add if lt == Type::Str && rt == Type::Str => Type::Str,
                    BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Mod => {
                        if lt.is_numeric() && rt.is_numeric() {
                            promote_numeric(&lt, &rt)
                        } else {
                            self.diags.push(Diagnostic::error(
                                expr.span.clone(),
                                format!(
                                    "operator '{}' cannot combine {} and {}",
                                    op.as_str(),
                                    lt.display_name(),
                                    rt.display_name()
                                ),
                            ));
                            Type::Int64
                        }
                    }
                }
            }
            ExprKind::Cast { expr: inner, target } => {
                let from = self.check_expr(inner);
                self.validate_type_exists(target, &expr.span);
                if !is_castable(&from, target) {
                    self.diags.push(Diagnostic::error(
                        expr.span.clone(),
                        format!(
                            "cannot cast {} to {}",
                            from.display_name(),
                            target.display_name()
                        ),
                    ));
                }
                target.clone()
            }
            ExprKind::Ask(prompt) => {
                self.require_effect(Effect::Io, &expr.span, "read input with 'ask'");
                let pt = self.check_expr(prompt);
                if pt != Type::Str {
                    self.diags.push(Diagnostic::error(
                        prompt.span.clone(),
                        format!("'ask' prompt must be str, got {}", pt.display_name()),
                    ));
                }
                Type::Str
            }
            ExprKind::AddressOf(target) => {
                self.require_effect(Effect::Memory, &expr.span, "take 'address of'");
                match &target.kind {
                    ExprKind::Ident(_) | ExprKind::Field { .. } | ExprKind::Index { .. } | ExprKind::ValueAt(_) => {
                        let inner = self.check_expr(target);
                        if inner == Type::Mem {
                            Type::RawPtr
                        } else {
                            Type::Ptr(Box::new(inner))
                        }
                    }
                    _ => {
                        self.diags.push(
                            Diagnostic::error(
                                target.span.clone(),
                                "cannot take 'address of' a temporary value",
                            )
                            .with_hint("Store the value in a variable first, then write: address of my_var"),
                        );
                        Type::RawPtr
                    }
                }
            }
            ExprKind::ValueAt(ptr_expr) => {
                self.require_effect(Effect::Memory, &expr.span, "read 'value at'");
                let pt = self.check_expr(ptr_expr);
                match pt {
                    Type::Ptr(inner) => *inner,
                    Type::RawPtr | Type::Mem => Type::Int64,
                    other => {
                        self.diags.push(Diagnostic::error(
                            ptr_expr.span.clone(),
                            format!("cannot use 'value at' on non-pointer type {}", other.display_name()),
                        ));
                        Type::Int64
                    }
                }
            }
            ExprKind::Index { target, index } => {
                let tt = self.check_expr(target);
                let it = self.check_expr(index);
                if !it.is_int() {
                    self.diags.push(Diagnostic::error(
                        index.span.clone(),
                        format!("index must be an integer, got {}", it.display_name()),
                    ));
                }
                match tt {
                    Type::List(elem) | Type::Ptr(elem) => *elem,
                    Type::Mem | Type::RawPtr => Type::Int64,
                    other => {
                        self.diags.push(Diagnostic::error(
                            expr.span.clone(),
                            format!("cannot index type {}", other.display_name()),
                        ));
                        Type::Int64
                    }
                }
            }
            ExprKind::ChoiceInit { choice_name, variant, args } => {
                self.check_choice_init(choice_name, variant, args, &expr.span)
            }
            ExprKind::Field { target, field } => {
                if let ExprKind::Ident(cname) = &target.kind {
                    if self.lookup_var(cname).is_none() && self.choices.contains_key(cname) {
                        return self.check_choice_init(cname, field, &[], &expr.span);
                    }
                }
                let tt = self.check_expr(target);
                match tt {
                    Type::List(_) if field == "len" => Type::Int64,
                    Type::Str if field == "len" => Type::Int64,
                    Type::Group(gname) => {
                        if self.choices.contains_key(&gname) {
                            self.diags.push(
                                Diagnostic::error(
                                    expr.span.clone(),
                                    format!("cannot access field '{field}' directly on choice '{gname}'"),
                                )
                                .with_hint(format!("Use 'match' on this '{gname}' value to unpack its variant.")),
                            );
                            return Type::Int64;
                        }
                        let fields = self.groups.get(&gname).cloned().unwrap_or_default();
                        if let Some(f) = fields.iter().find(|f| &f.name == field) {
                            f.ty.clone()
                        } else {
                            let refs: Vec<&str> = fields.iter().map(|f| f.name.as_str()).collect();
                            let mut diag = Diagnostic::error(
                                expr.span.clone(),
                                format!("group '{gname}' has no field '{field}'"),
                            );
                            if let Some(sugg) = closest_match(field, refs) {
                                diag = diag.with_hint(format!(
                                    "Group '{gname}' has no field '{field}'. Did you mean '{sugg}'?"
                                ));
                            }
                            self.diags.push(diag);
                            Type::Int64
                        }
                    }
                    other => {
                        self.diags.push(Diagnostic::error(
                            expr.span.clone(),
                            format!("type {} has no field '{field}'", other.display_name()),
                        ));
                        Type::Int64
                    }
                }
            }
            ExprKind::Method { target, name, args } => {
                if let ExprKind::Ident(cname) = &target.kind {
                    if self.lookup_var(cname).is_none() && self.choices.contains_key(cname) {
                        let named: Vec<NamedArg> = args
                            .iter()
                            .cloned()
                            .map(|value| NamedArg { name: None, value })
                            .collect();
                        return self.check_choice_init(cname, name, &named, &expr.span);
                    }
                }
                let tt = self.check_expr(target);
                if let Type::List(elem) = tt {
                    if name == "add" {
                        if args.len() != 1 {
                            self.diags.push(Diagnostic::error(
                                expr.span.clone(),
                                format!("list.add() expects 1 argument, got {}", args.len()),
                            ));
                        } else {
                            let at = self.check_expr(&args[0]);
                            if !is_assignable(&elem, &at) {
                                self.diags.push(Diagnostic::error(
                                    args[0].span.clone(),
                                    format!(
                                        "cannot add {} to list of {}",
                                        at.display_name(),
                                        elem.display_name()
                                    ),
                                ));
                            }
                        }
                        return Type::Void;
                    }
                    if name == "pop" {
                        if !args.is_empty() {
                            self.diags.push(Diagnostic::error(
                                expr.span.clone(),
                                format!("list.pop() expects 0 arguments, got {}", args.len()),
                            ));
                        }
                        return *elem;
                    }
                }
                self.diags.push(
                    Diagnostic::error(
                        expr.span.clone(),
                        format!("unknown method '{name}()'"),
                    )
                    .with_hint("Lists support .add(item) and .pop()."),
                );
                Type::Void
            }
            ExprKind::Call { callee, args } => {
                // 1. Group constructor
                if let Some(fields) = self.groups.get(callee).cloned() {
                    let mut seen = vec![false; fields.len()];
                    for (idx, arg) in args.iter().enumerate() {
                        let got = self.check_expr(&arg.value);
                        let matched = match &arg.name {
                            Some(n) => fields.iter().position(|f| &f.name == n),
                            None => {
                                if idx < fields.len() {
                                    Some(idx)
                                } else {
                                    None
                                }
                            }
                        };
                        match matched {
                            Some(fi) => {
                                if seen[fi] {
                                    self.diags.push(Diagnostic::error(
                                        arg.value.span.clone(),
                                        format!("field '{}' specified more than once in '{callee}'", fields[fi].name),
                                    ));
                                }
                                seen[fi] = true;
                                if !is_assignable(&fields[fi].ty, &got) {
                                    self.diags.push(Diagnostic::error(
                                        arg.value.span.clone(),
                                        format!(
                                            "field '{}' in '{callee}' expects {}, got {}",
                                            fields[fi].name,
                                            fields[fi].ty.display_name(),
                                            got.display_name()
                                        ),
                                    ));
                                }
                            }
                            None => {
                                let label = arg.name.clone().unwrap_or_else(|| format!("#{}", idx + 1));
                                let refs: Vec<&str> = fields.iter().map(|f| f.name.as_str()).collect();
                                let mut diag = Diagnostic::error(
                                    arg.value.span.clone(),
                                    format!("group '{callee}' has no field '{label}'"),
                                );
                                if let Some(sugg) = arg.name.as_deref().and_then(|n| closest_match(n, refs)) {
                                    diag = diag.with_hint(format!(
                                        "Group '{callee}' has no field '{label}'. Did you mean '{sugg}'?"
                                    ));
                                }
                                self.diags.push(diag);
                            }
                        }
                    }
                    for (fi, present) in seen.iter().enumerate() {
                        if !present {
                            self.diags.push(Diagnostic::error(
                                expr.span.clone(),
                                format!(
                                    "missing required field '{}' when creating '{callee}'",
                                    fields[fi].name
                                ),
                            ));
                        }
                    }
                    return Type::Group(callee.clone());
                }

                // 2. Built-in stdlib function
                if let Some(builtin) = lookup_builtin(callee) {
                    if matches!(builtin, BuiltinKind::JsonGet) && !allow_fallible {
                        self.diags.push(
                            Diagnostic::error(
                                expr.span.clone(),
                                "call to 'json_get' can fail and must be handled",
                            )
                            .with_hint("Handle this with 'or <default>' or propagate it with 'try'."),
                        );
                    }
                    return self.check_builtin(builtin, callee, args, &expr.span);
                }

                // 3. User-defined or external C function
                if let Some(sig) = self.fns.get(callee).cloned() {
                    for eff in &sig.effects {
                        self.require_effect(
                            *eff,
                            &expr.span,
                            &format!("call '{callee}'"),
                        );
                    }
                    if sig.can_fail && !allow_fallible {
                        self.diags.push(
                            Diagnostic::error(
                                expr.span.clone(),
                                format!("call to '{callee}' can fail and must be handled"),
                            )
                            .with_hint("Handle this with 'or <default>' or propagate it with 'try'."),
                        );
                    }
                    if args.len() != sig.params.len() {
                        self.diags.push(Diagnostic::error(
                            expr.span.clone(),
                            format!(
                                "function '{callee}' expects {} argument(s), got {}",
                                sig.params.len(),
                                args.len()
                            ),
                        ));
                    }
                    for (idx, arg) in args.iter().enumerate() {
                        let got = self.check_expr(&arg.value);
                        if let Some(expected) = sig.params.get(idx) {
                            if !is_assignable(expected, &got) {
                                self.diags.push(Diagnostic::error(
                                    arg.value.span.clone(),
                                    format!(
                                        "argument {} of '{callee}' expects {}, got {}",
                                        idx + 1,
                                        expected.display_name(),
                                        got.display_name()
                                    ),
                                ));
                            }
                        }
                    }
                    return sig.return_type;
                }

                for arg in args {
                    self.check_expr(&arg.value);
                }
                let candidates = self.all_callable_names();
                let refs: Vec<&str> = candidates.iter().map(|s| s.as_str()).collect();
                let mut diag = Diagnostic::error(
                    expr.span.clone(),
                    format!("unknown function or group '{callee}'"),
                );
                if let Some(sugg) = closest_match(callee, refs) {
                    diag = diag.with_hint(format!("Did you mean '{sugg}'?"));
                }
                self.diags.push(diag);
                Type::Int64
            }
        }
    }

    fn check_builtin(
        &mut self,
        builtin: BuiltinKind,
        name: &str,
        args: &[crate::ast::NamedArg],
        span: &Span,
    ) -> Type {
        match builtin {
            BuiltinKind::WriteFile
            | BuiltinKind::AppendFile
            | BuiltinKind::ReadFile
            | BuiltinKind::FileExists => {
                self.require_effect(Effect::Files, span, &format!("call '{name}'"));
            }
            _ => {}
        }

        let mut arg_types = Vec::new();
        for a in args {
            arg_types.push(self.check_expr(&a.value));
        }
        match builtin {
            BuiltinKind::WriteFile | BuiltinKind::AppendFile => {
                if arg_types.len() != 2 {
                    self.diags.push(Diagnostic::error(
                        span.clone(),
                        format!("{name}() expects 2 arguments (path, text), got {}", arg_types.len()),
                    ));
                } else {
                    if arg_types[0] != Type::Str {
                        self.diags.push(Diagnostic::error(
                            args[0].value.span.clone(),
                            format!("{name}() path must be str, got {}", arg_types[0].display_name()),
                        ));
                    }
                    if arg_types[1] != Type::Str {
                        self.diags.push(Diagnostic::error(
                            args[1].value.span.clone(),
                            format!("{name}() text must be str, got {}", arg_types[1].display_name()),
                        ));
                    }
                }
                Type::Bool
            }
            BuiltinKind::ReadFile => {
                if arg_types.len() != 1 {
                    self.diags.push(Diagnostic::error(
                        span.clone(),
                        format!("read_file() expects 1 argument (path), got {}", arg_types.len()),
                    ));
                } else if arg_types[0] != Type::Str {
                    self.diags.push(Diagnostic::error(
                        args[0].value.span.clone(),
                        format!("read_file() path must be str, got {}", arg_types[0].display_name()),
                    ));
                }
                Type::Str
            }
            BuiltinKind::FileExists => {
                if arg_types.len() != 1 {
                    self.diags.push(Diagnostic::error(
                        span.clone(),
                        format!("file_exists() expects 1 argument (path), got {}", arg_types.len()),
                    ));
                } else if arg_types[0] != Type::Str {
                    self.diags.push(Diagnostic::error(
                        args[0].value.span.clone(),
                        format!("file_exists() path must be str, got {}", arg_types[0].display_name()),
                    ));
                }
                Type::Bool
            }
            BuiltinKind::ToInt => {
                if arg_types.len() != 1 {
                    self.diags.push(Diagnostic::error(
                        span.clone(),
                        format!("to_int() expects 1 argument, got {}", arg_types.len()),
                    ));
                } else if arg_types[0] != Type::Str && !arg_types[0].is_numeric() {
                    self.diags.push(Diagnostic::error(
                        args[0].value.span.clone(),
                        format!("to_int() expects str or number, got {}", arg_types[0].display_name()),
                    ));
                }
                Type::Int64
            }
            BuiltinKind::ToFloat => {
                if arg_types.len() != 1 {
                    self.diags.push(Diagnostic::error(
                        span.clone(),
                        format!("to_float() expects 1 argument, got {}", arg_types.len()),
                    ));
                } else if arg_types[0] != Type::Str && !arg_types[0].is_numeric() {
                    self.diags.push(Diagnostic::error(
                        args[0].value.span.clone(),
                        format!("to_float() expects str or number, got {}", arg_types[0].display_name()),
                    ));
                }
                Type::Float64
            }
            BuiltinKind::MockOutput => {
                self.require_effect(Effect::Io, span, "call 'mock_output'");
                if !arg_types.is_empty() {
                    self.diags.push(Diagnostic::error(
                        span.clone(),
                        format!("mock_output() takes no arguments, got {}", arg_types.len()),
                    ));
                }
                Type::Str
            }
            BuiltinKind::ToStr => {
                if arg_types.len() != 1 {
                    self.diags.push(Diagnostic::error(
                        span.clone(),
                        format!("to_str() expects 1 argument, got {}", arg_types.len()),
                    ));
                } else if let Type::Group(gname) = &arg_types[0] {
                    self.require_derive(gname, DeriveTrait::Show, &args[0].value.span, "convert to str");
                }
                Type::Str
            }
            BuiltinKind::ToJson => {
                if arg_types.len() != 1 {
                    self.diags.push(Diagnostic::error(
                        span.clone(),
                        format!("to_json() expects 1 argument, got {}", arg_types.len()),
                    ));
                } else if let Type::Group(gname) = &arg_types[0] {
                    self.require_derive(gname, DeriveTrait::Json, &args[0].value.span, "serialize to JSON");
                }
                Type::Str
            }
            BuiltinKind::Contains | BuiltinKind::StartsWith | BuiltinKind::EndsWith => {
                if arg_types.len() != 2 {
                    self.diags.push(Diagnostic::error(
                        span.clone(),
                        format!("{name}() expects 2 str arguments, got {}", arg_types.len()),
                    ));
                } else {
                    for idx in 0..2 {
                        if arg_types[idx] != Type::Str {
                            self.diags.push(Diagnostic::error(
                                args[idx].value.span.clone(),
                                format!("{name}() argument {} must be str, got {}", idx + 1, arg_types[idx].display_name()),
                            ));
                        }
                    }
                }
                Type::Bool
            }
            BuiltinKind::Trim => {
                if arg_types.len() != 1 {
                    self.diags.push(Diagnostic::error(
                        span.clone(),
                        format!("trim() expects 1 str argument, got {}", arg_types.len()),
                    ));
                } else if arg_types[0] != Type::Str {
                    self.diags.push(Diagnostic::error(
                        args[0].value.span.clone(),
                        format!("trim() expects str, got {}", arg_types[0].display_name()),
                    ));
                }
                Type::Str
            }
            BuiltinKind::Replace => {
                if arg_types.len() != 3 {
                    self.diags.push(Diagnostic::error(
                        span.clone(),
                        format!("replace() expects 3 str arguments (s, old, new), got {}", arg_types.len()),
                    ));
                } else {
                    for idx in 0..3 {
                        if arg_types[idx] != Type::Str {
                            self.diags.push(Diagnostic::error(
                                args[idx].value.span.clone(),
                                format!("replace() argument {} must be str, got {}", idx + 1, arg_types[idx].display_name()),
                            ));
                        }
                    }
                }
                Type::Str
            }
            BuiltinKind::Split => {
                if arg_types.len() != 2 {
                    self.diags.push(Diagnostic::error(
                        span.clone(),
                        format!("split() expects 2 str arguments (s, delim), got {}", arg_types.len()),
                    ));
                } else {
                    for idx in 0..2 {
                        if arg_types[idx] != Type::Str {
                            self.diags.push(Diagnostic::error(
                                args[idx].value.span.clone(),
                                format!("split() argument {} must be str, got {}", idx + 1, arg_types[idx].display_name()),
                            ));
                        }
                    }
                }
                Type::List(Box::new(Type::Str))
            }
            BuiltinKind::MatchPattern => {
                if arg_types.len() != 2 {
                    self.diags.push(Diagnostic::error(
                        span.clone(),
                        format!("match_pattern() expects 2 str arguments (text, pattern), got {}", arg_types.len()),
                    ));
                } else {
                    for idx in 0..2 {
                        if arg_types[idx] != Type::Str {
                            self.diags.push(Diagnostic::error(
                                args[idx].value.span.clone(),
                                format!("match_pattern() argument {} must be str, got {}", idx + 1, arg_types[idx].display_name()),
                            ));
                        }
                    }
                }
                Type::Bool
            }
            BuiltinKind::JsonGet => {
                if arg_types.len() != 2 {
                    self.diags.push(Diagnostic::error(
                        span.clone(),
                        format!("json_get() expects 2 str arguments (json, key), got {}", arg_types.len()),
                    ));
                } else {
                    for idx in 0..2 {
                        if arg_types[idx] != Type::Str {
                            self.diags.push(Diagnostic::error(
                                args[idx].value.span.clone(),
                                format!("json_get() argument {} must be str, got {}", idx + 1, arg_types[idx].display_name()),
                            ));
                        }
                    }
                }
                Type::Str
            }
            BuiltinKind::Abs => {
                if arg_types.len() != 1 {
                    self.diags.push(Diagnostic::error(
                        span.clone(),
                        format!("abs() expects 1 numeric argument, got {}", arg_types.len()),
                    ));
                    return Type::Int64;
                }
                if !arg_types[0].is_numeric() {
                    self.diags.push(Diagnostic::error(
                        args[0].value.span.clone(),
                        format!("abs() expects a number, got {}", arg_types[0].display_name()),
                    ));
                    return Type::Int64;
                }
                arg_types[0].clone()
            }
            BuiltinKind::Min | BuiltinKind::Max => {
                if arg_types.len() != 2 {
                    self.diags.push(Diagnostic::error(
                        span.clone(),
                        format!("{name}() expects 2 numeric arguments, got {}", arg_types.len()),
                    ));
                    return Type::Int64;
                }
                if !arg_types[0].is_numeric() || !arg_types[1].is_numeric() {
                    self.diags.push(Diagnostic::error(
                        span.clone(),
                        format!(
                            "{name}() expects numbers, got {} and {}",
                            arg_types[0].display_name(),
                            arg_types[1].display_name()
                        ),
                    ));
                    return Type::Int64;
                }
                promote_numeric(&arg_types[0], &arg_types[1])
            }
            BuiltinKind::Exit => {
                if arg_types.len() != 1 {
                    self.diags.push(Diagnostic::error(
                        span.clone(),
                        format!("exit() expects 1 integer code, got {}", arg_types.len()),
                    ));
                } else if !arg_types[0].is_int() {
                    self.diags.push(Diagnostic::error(
                        args[0].value.span.clone(),
                        format!("exit() code must be an integer, got {}", arg_types[0].display_name()),
                    ));
                }
                Type::Void
            }
            BuiltinKind::TimeMs => {
                if !arg_types.is_empty() {
                    self.diags.push(Diagnostic::error(
                        span.clone(),
                        format!("time_ms() takes no arguments, got {}", arg_types.len()),
                    ));
                }
                Type::Int64
            }
        }
    }

    fn check_stmt(&mut self, stmt: &Stmt) {
        match &stmt.kind {
            StmtKind::Use(_)
            | StmtKind::Link(_)
            | StmtKind::External { .. }
            | StmtKind::Group { .. }
            | StmtKind::Choice { .. }
            | StmtKind::Fn { .. }
            | StmtKind::Test { .. }
            | StmtKind::Fuzz { .. } => {}
            StmtKind::Require(cond) => {
                if !self.in_fn {
                    self.diags.push(
                        Diagnostic::error(
                            stmt.span.clone(),
                            "'require' can only be used inside a function",
                        )
                        .with_hint("Place 'require <condition>' at the top of a 'to' function."),
                    );
                }
                let ct = self.check_expr(cond);
                if ct != Type::Bool {
                    self.diags.push(Diagnostic::error(
                        cond.span.clone(),
                        format!("'require' condition must be bool, got {}", ct.display_name()),
                    ));
                }
            }
            StmtKind::Ensure(cond) => {
                if !self.in_fn {
                    self.diags.push(
                        Diagnostic::error(
                            stmt.span.clone(),
                            "'ensure' can only be used inside a function",
                        )
                        .with_hint("Place 'ensure <condition>' inside a 'to' function to check its return value."),
                    );
                }
                self.push_scope();
                if self.current_ret != Type::Void {
                    self.define_var("result".to_string(), self.current_ret.clone(), true, false);
                }
                let ct = self.check_expr(cond);
                self.pop_scope();
                if ct != Type::Bool {
                    self.diags.push(Diagnostic::error(
                        cond.span.clone(),
                        format!("'ensure' condition must be bool, got {}", ct.display_name()),
                    ));
                }
            }
            StmtKind::Match { scrutinee, arms } => {
                let st = self.check_expr(scrutinee);
                let Type::Group(cname) = st else {
                    self.diags.push(
                        Diagnostic::error(
                            scrutinee.span.clone(),
                            format!("'match' expects a choice value, got {}", st.display_name()),
                        )
                        .with_hint("Define a tagged enum with 'choice Name:' and match on its values."),
                    );
                    for arm in arms {
                        self.push_scope();
                        for s in &arm.body {
                            self.check_stmt(s);
                        }
                        self.pop_scope();
                    }
                    return;
                };
                let Some(variants) = self.choices.get(&cname).cloned() else {
                    self.diags.push(
                        Diagnostic::error(
                            scrutinee.span.clone(),
                            format!("'{cname}' is not a 'choice' type and cannot be matched"),
                        )
                        .with_hint("Use 'match' with types declared using 'choice'."),
                    );
                    for arm in arms {
                        self.push_scope();
                        for s in &arm.body {
                            self.check_stmt(s);
                        }
                        self.pop_scope();
                    }
                    return;
                };

                let mut covered: HashSet<String> = HashSet::new();
                let mut has_wildcard = false;
                for arm in arms {
                    self.push_scope();
                    match &arm.pattern {
                        MatchPattern::Wildcard => {
                            has_wildcard = true;
                        }
                        MatchPattern::Variant { name: vname, bindings } => {
                            if let Some(variant) = variants.iter().find(|v| &v.name == vname) {
                                if !covered.insert(vname.clone()) {
                                    self.diags.push(Diagnostic::error(
                                        arm.span.clone(),
                                        format!("duplicate match arm for variant '{vname}' in choice '{cname}'"),
                                    ));
                                }
                                if bindings.len() != variant.fields.len() {
                                    self.diags.push(Diagnostic::error(
                                        arm.span.clone(),
                                        format!(
                                            "variant '{cname}.{vname}' has {} payload field(s), but arm binds {}",
                                            variant.fields.len(),
                                            bindings.len()
                                        ),
                                    ));
                                }
                                for (idx, bname) in bindings.iter().enumerate() {
                                    if let Some(f) = variant.fields.get(idx) {
                                        self.define_var(bname.clone(), f.ty.clone(), false, false);
                                    }
                                }
                            } else {
                                let refs: Vec<&str> = variants.iter().map(|v| v.name.as_str()).collect();
                                let mut diag = Diagnostic::error(
                                    arm.span.clone(),
                                    format!("choice '{cname}' has no variant '{vname}'"),
                                );
                                if let Some(sugg) = closest_match(vname, refs) {
                                    diag = diag.with_hint(format!("Did you mean '{sugg}'?"));
                                }
                                self.diags.push(diag);
                            }
                        }
                    }
                    for s in &arm.body {
                        self.check_stmt(s);
                    }
                    self.pop_scope();
                }

                if !has_wildcard {
                    let missing: Vec<&crate::ast::ChoiceVariant> = variants
                        .iter()
                        .filter(|v| !covered.contains(&v.name))
                        .collect();
                    if !missing.is_empty() {
                        let missing_names = missing
                            .iter()
                            .map(|v| v.name.as_str())
                            .collect::<Vec<_>>()
                            .join(", ");
                        let first = missing[0];
                        let example_arm = if first.fields.is_empty() {
                            format!("{} ->", first.name)
                        } else {
                            let names = first
                                .fields
                                .iter()
                                .map(|f| f.name.as_str())
                                .collect::<Vec<_>>()
                                .join(", ");
                            format!("{}({names}) ->", first.name)
                        };
                        self.diags.push(
                            Diagnostic::error(
                                stmt.span.clone(),
                                format!(
                                    "non-exhaustive 'match' on choice '{cname}': missing variant(s): {missing_names}"
                                ),
                            )
                            .with_hint(format!(
                                "Add a '{example_arm}' arm or a '_ ->' fallback to handle all cases."
                            )),
                        );
                    }
                }
            }
            StmtKind::Let { name, is_const, annotation, value } => {
                if *is_const && !self.in_fn && !self.in_verify && self.consts.contains_key(name) {
                    let vt = self.check_expr(value);
                    let target = annotation.clone().unwrap_or_else(|| vt.clone());
                    if !is_assignable(&target, &vt) {
                        self.diags.push(Diagnostic::error(
                            stmt.span.clone(),
                            format!(
                                "cannot assign {} to constant '{name}' declared as {}",
                                vt.display_name(),
                                target.display_name()
                            ),
                        ));
                    }
                    return;
                }
                let is_local_ptr = self.expr_is_local_ptr(value);
                let vt = self.check_expr(value);
                if let Some(ann) = annotation {
                    self.validate_type_exists(ann, &stmt.span);
                    if !is_assignable(ann, &vt) {
                        self.diags.push(Diagnostic::error(
                            stmt.span.clone(),
                            format!(
                                "cannot assign {} to '{name}' declared as {}",
                                vt.display_name(),
                                ann.display_name()
                            ),
                        ));
                    }
                    self.define_var(name.clone(), ann.clone(), *is_const, is_local_ptr);
                } else {
                    self.define_var(name.clone(), vt, *is_const, is_local_ptr);
                }
            }
            StmtKind::Assign { target, op, value } => {
                let is_local_ptr = self.expr_is_local_ptr(value);
                let rv = self.check_expr(value);
                match target {
                    AssignTarget::Ident(name) => {
                        if let Some(existing) = self.lookup_var(name) {
                            if existing.is_const {
                                self.diags.push(
                                    Diagnostic::error(
                                        stmt.span.clone(),
                                        format!("cannot reassign constant '{name}'"),
                                    )
                                    .with_hint(format!("Remove 'const' from '{name}' if it needs to change.")),
                                );
                                return;
                            }
                            if !matches!(op, AssignOp::Assign) {
                                self.check_not_moved(name, &stmt.span);
                                if !existing.ty.is_numeric() || !rv.is_numeric() {
                                    self.diags.push(Diagnostic::error(
                                        stmt.span.clone(),
                                        format!(
                                            "operator '{}' requires numeric types, got {} and {}",
                                            op.as_str(),
                                            existing.ty.display_name(),
                                            rv.display_name()
                                        ),
                                    ));
                                }
                            } else {
                                if !is_assignable(&existing.ty, &rv) {
                                    self.diags.push(Diagnostic::error(
                                        stmt.span.clone(),
                                        format!(
                                            "cannot reassign '{name}' ({}) with {}",
                                            existing.ty.display_name(),
                                            rv.display_name()
                                        ),
                                    ));
                                }
                                // Full reassignment restores ownership.
                                if let Some(slot) = self.lookup_var_mut(name) {
                                    slot.moved_at = None;
                                    slot.from_local_ptr = is_local_ptr;
                                }
                            }
                        } else if matches!(op, AssignOp::Assign) {
                            self.define_var(name.clone(), rv, false, is_local_ptr);
                        } else {
                            let names = self.all_var_names();
                            let refs: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
                            let mut diag = Diagnostic::error(
                                stmt.span.clone(),
                                format!("unknown variable '{name}'"),
                            );
                            if let Some(sugg) = closest_match(name, refs) {
                                diag = diag.with_hint(format!("Did you mean '{sugg}'?"));
                            }
                            self.diags.push(diag);
                        }
                    }
                    AssignTarget::Field { target: base, field } => {
                        let bt = self.check_expr(base);
                        let expected = match bt {
                            Type::Group(gname) => {
                                let fields = self.groups.get(&gname).cloned().unwrap_or_default();
                                match fields.iter().find(|f| &f.name == field) {
                                    Some(f) => f.ty.clone(),
                                    None => {
                                        let refs: Vec<&str> = fields.iter().map(|f| f.name.as_str()).collect();
                                        let mut diag = Diagnostic::error(
                                            stmt.span.clone(),
                                            format!("group '{gname}' has no field '{field}'"),
                                        );
                                        if let Some(sugg) = closest_match(field, refs) {
                                            diag = diag.with_hint(format!(
                                                "Group '{gname}' has no field '{field}'. Did you mean '{sugg}'?"
                                            ));
                                        }
                                        self.diags.push(diag);
                                        return;
                                    }
                                }
                            }
                            other => {
                                self.diags.push(Diagnostic::error(
                                    stmt.span.clone(),
                                    format!("cannot assign field '{field}' on {}", other.display_name()),
                                ));
                                return;
                            }
                        };
                        if !matches!(op, AssignOp::Assign) && (!expected.is_numeric() || !rv.is_numeric()) {
                            self.diags.push(Diagnostic::error(
                                stmt.span.clone(),
                                format!("operator '{}' requires numeric types", op.as_str()),
                            ));
                        } else if !is_assignable(&expected, &rv) {
                            self.diags.push(Diagnostic::error(
                                stmt.span.clone(),
                                format!(
                                    "cannot assign {} to field '{field}' ({})",
                                    rv.display_name(),
                                    expected.display_name()
                                ),
                            ));
                        }
                    }
                    AssignTarget::Index { target: base, index } => {
                        let bt = self.check_expr(base);
                        let it = self.check_expr(index);
                        if !it.is_int() {
                            self.diags.push(Diagnostic::error(
                                index.span.clone(),
                                "index must be an integer",
                            ));
                        }
                        let elem = match bt {
                            Type::List(e) | Type::Ptr(e) => *e,
                            Type::Mem | Type::RawPtr => Type::Int64,
                            other => {
                                self.diags.push(Diagnostic::error(
                                    stmt.span.clone(),
                                    format!("cannot index-assign type {}", other.display_name()),
                                ));
                                return;
                            }
                        };
                        if !matches!(op, AssignOp::Assign) && (!elem.is_numeric() || !rv.is_numeric()) {
                            self.diags.push(Diagnostic::error(
                                stmt.span.clone(),
                                format!("operator '{}' requires numeric types", op.as_str()),
                            ));
                        } else if !is_assignable(&elem, &rv) {
                            self.diags.push(Diagnostic::error(
                                stmt.span.clone(),
                                format!(
                                    "cannot assign {} to element of type {}",
                                    rv.display_name(),
                                    elem.display_name()
                                ),
                            ));
                        }
                    }
                    AssignTarget::ValueAt(ptr_expr) => {
                        self.require_effect(Effect::Memory, &stmt.span, "write 'value at'");
                        let pt = self.check_expr(ptr_expr);
                        let inner = match pt {
                            Type::Ptr(e) => *e,
                            Type::RawPtr | Type::Mem => Type::Int64,
                            other => {
                                self.diags.push(Diagnostic::error(
                                    ptr_expr.span.clone(),
                                    format!("cannot assign 'value at' non-pointer type {}", other.display_name()),
                                ));
                                return;
                            }
                        };
                        if !matches!(op, AssignOp::Assign) && (!inner.is_numeric() || !rv.is_numeric()) {
                            self.diags.push(Diagnostic::error(
                                stmt.span.clone(),
                                format!("operator '{}' requires numeric types", op.as_str()),
                            ));
                        } else if !is_assignable(&inner, &rv) {
                            self.diags.push(Diagnostic::error(
                                stmt.span.clone(),
                                format!(
                                    "cannot store {} through pointer to {}",
                                    rv.display_name(),
                                    inner.display_name()
                                ),
                            ));
                        }
                    }
                }
            }
            StmtKind::Say(expr) => {
                self.require_effect(Effect::Io, &stmt.span, "print with 'say'");
                self.check_expr(expr);
            }
            StmtKind::Fail(msg_expr) => {
                if !self.in_can_fail {
                    self.diags.push(
                        Diagnostic::error(
                            stmt.span.clone(),
                            "'fail' can only be used inside a 'can fail' function",
                        )
                        .with_hint("Add 'can fail' to the function header."),
                    );
                }
                let mt = self.check_expr(msg_expr);
                if mt != Type::Str {
                    self.diags.push(Diagnostic::error(
                        msg_expr.span.clone(),
                        format!("'fail' message must be str, got {}", mt.display_name()),
                    ));
                }
            }
            StmtKind::Expect(cond) => {
                if !self.in_verify {
                    self.diags.push(
                        Diagnostic::error(
                            stmt.span.clone(),
                            "'expect' can only be used inside a 'test' or 'fuzz' block",
                        )
                        .with_hint("Move this check into a test \"name\": or fuzz \"name\" with ...: block."),
                    );
                }
                let ct = self.check_expr(cond);
                if ct != Type::Bool {
                    self.diags.push(Diagnostic::error(
                        cond.span.clone(),
                        format!("'expect' requires a bool expression, got {}", ct.display_name()),
                    ));
                }
            }
            StmtKind::Give(opt) => {
                if !self.in_fn {
                    self.diags.push(
                        Diagnostic::error(stmt.span.clone(), "'give' can only be used inside a function")
                            .with_hint("Move this 'give' inside a 'to name(...):' function block."),
                    );
                    return;
                }
                match opt {
                    None if self.current_ret != Type::Void => {
                        self.diags.push(Diagnostic::error(
                            stmt.span.clone(),
                            format!("function must give a value of type {}", self.current_ret.display_name()),
                        ));
                    }
                    Some(e) => {
                        let got = self.check_expr(e);
                        if self.in_fn && self.expr_is_local_ptr(e) {
                            self.diags.push(
                                Diagnostic::error(
                                    e.span.clone(),
                                    "cannot return pointer to local memory",
                                )
                                .with_hint("Local variables and 'memory' blocks are destroyed when the function exits."),
                            );
                        }
                        if self.current_ret == Type::Void {
                            self.diags.push(Diagnostic::error(
                                stmt.span.clone(),
                                "cannot give a value from a function without a '-> type'",
                            ));
                        } else if !is_assignable(&self.current_ret, &got) {
                            self.diags.push(Diagnostic::error(
                                e.span.clone(),
                                format!(
                                    "return mismatch: expected {}, got {}",
                                    self.current_ret.display_name(),
                                    got.display_name()
                                ),
                            ));
                        }
                    }
                    None => {}
                }
            }
            StmtKind::Break => {
                if self.loop_depth == 0 {
                    self.diags.push(
                        Diagnostic::error(stmt.span.clone(), "'break' cannot be used outside a loop")
                            .with_hint("Place 'break' inside a 'repeat' or 'while' loop."),
                    );
                }
            }
            StmtKind::Continue => {
                if self.loop_depth == 0 {
                    self.diags.push(
                        Diagnostic::error(stmt.span.clone(), "'continue' cannot be used outside a loop")
                            .with_hint("Place 'continue' inside a 'repeat' or 'while' loop."),
                    );
                }
            }
            StmtKind::If { condition, then_body, else_ifs, else_body } => {
                let ct = self.check_expr(condition);
                if ct != Type::Bool {
                    self.diags.push(Diagnostic::error(
                        condition.span.clone(),
                        format!("'if' condition must be bool, got {}", ct.display_name()),
                    ));
                }
                self.push_scope();
                for s in then_body {
                    self.check_stmt(s);
                }
                self.pop_scope();
                for (cond, body) in else_ifs {
                    let ect = self.check_expr(cond);
                    if ect != Type::Bool {
                        self.diags.push(Diagnostic::error(
                            cond.span.clone(),
                            format!("'else if' condition must be bool, got {}", ect.display_name()),
                        ));
                    }
                    self.push_scope();
                    for s in body {
                        self.check_stmt(s);
                    }
                    self.pop_scope();
                }
                if !else_body.is_empty() {
                    self.push_scope();
                    for s in else_body {
                        self.check_stmt(s);
                    }
                    self.pop_scope();
                }
            }
            StmtKind::While { condition, body } => {
                let ct = self.check_expr(condition);
                if ct != Type::Bool {
                    self.diags.push(Diagnostic::error(
                        condition.span.clone(),
                        format!("'while' condition must be bool, got {}", ct.display_name()),
                    ));
                }
                self.loop_depth += 1;
                self.push_scope();
                for s in body {
                    self.check_stmt(s);
                }
                self.pop_scope();
                self.loop_depth -= 1;
            }
            StmtKind::Repeat { kind, body } => {
                self.push_scope();
                match kind {
                    RepeatKind::Times { count } => {
                        let ct = self.check_expr(count);
                        if !ct.is_int() {
                            self.diags.push(Diagnostic::error(
                                count.span.clone(),
                                format!("repeat count must be an integer, got {}", ct.display_name()),
                            ));
                        }
                    }
                    RepeatKind::Range { var, start, end } => {
                        let st = self.check_expr(start);
                        let et = self.check_expr(end);
                        if !st.is_int() || !et.is_int() {
                            self.diags.push(Diagnostic::error(
                                stmt.span.clone(),
                                "repeat range bounds must be integers",
                            ));
                        }
                        self.define_var(var.clone(), Type::Int64, false, false);
                    }
                    RepeatKind::In { var, iterable } => {
                        let it = self.check_expr(iterable);
                        match it {
                            Type::List(elem) => {
                                self.define_var(var.clone(), *elem, false, false);
                            }
                            other => {
                                self.diags.push(Diagnostic::error(
                                    iterable.span.clone(),
                                    format!("repeat ... in requires a list, got {}", other.display_name()),
                                ));
                                self.define_var(var.clone(), Type::Int64, false, false);
                            }
                        }
                    }
                }
                self.loop_depth += 1;
                for s in body {
                    self.check_stmt(s);
                }
                self.loop_depth -= 1;
                self.pop_scope();
            }
            StmtKind::Memory { size, name, body } => {
                self.require_effect(Effect::Memory, &stmt.span, "allocate a 'memory' block");
                let st = self.check_expr(size);
                if !st.is_int() {
                    self.diags.push(Diagnostic::error(
                        size.span.clone(),
                        format!("memory size must be an integer, got {}", st.display_name()),
                    ));
                }
                self.push_scope();
                self.define_var(name.clone(), Type::Mem, false, true);
                for s in body {
                    self.check_stmt(s);
                }
                self.pop_scope();
            }
            StmtKind::WithMock { body, .. } => {
                self.push_scope();
                for s in body {
                    self.check_stmt(s);
                }
                self.pop_scope();
            }
            StmtKind::Parallel { tasks } => {
                let mut seen_names: HashSet<String> = HashSet::new();
                let mut seen_shared: HashMap<String, String> = HashMap::new();
                let mut bindings: Vec<(String, Type)> = Vec::new();

                for task in tasks {
                    if !seen_names.insert(task.name.clone()) {
                        self.diags.push(Diagnostic::error(
                            task.span.clone(),
                            format!("duplicate task name '{}' in 'parallel' block", task.name),
                        ));
                    }

                    // Ensure task calls a pure function without side effects.
                    let mut conflict_refs = Vec::new();
                    Self::collect_task_conflicts(&task.call, &mut conflict_refs);
                    for (vname, reason) in conflict_refs {
                        if let Some(prev_task) = seen_shared.get(&vname) {
                            self.diags.push(
                                Diagnostic::error(
                                    task.span.clone(),
                                    format!(
                                        "potential data race in 'parallel' block: variable '{vname}' is {reason} in both task '{prev_task}' and task '{}'",
                                        task.name
                                    ),
                                )
                                .with_hint("Pass independent copies to sibling tasks instead of sharing mutable or moved variables."),
                            );
                        } else {
                            seen_shared.insert(vname, task.name.clone());
                        }
                    }

                    let ret_ty = match &task.call.kind {
                        ExprKind::Call { callee, .. } => {
                            if let Some(builtin) = lookup_builtin(callee) {
                                if matches!(
                                    builtin,
                                    BuiltinKind::WriteFile
                                        | BuiltinKind::AppendFile
                                        | BuiltinKind::ReadFile
                                        | BuiltinKind::FileExists
                                        | BuiltinKind::MockOutput
                                        | BuiltinKind::Exit
                                ) {
                                    self.diags.push(
                                        Diagnostic::error(
                                            task.call.span.clone(),
                                            format!(
                                                "task '{}' cannot call effectful built-in '{callee}' inside 'parallel'",
                                                task.name
                                            ),
                                        )
                                        .with_hint("Tasks inside 'parallel:' may only call pure functions."),
                                    );
                                }
                            } else if let Some(sig) = self.fns.get(callee).cloned() {
                                if !sig.effects.is_empty() {
                                    let effs = sig
                                        .effects
                                        .iter()
                                        .map(|e| e.display_name())
                                        .collect::<Vec<_>>()
                                        .join(", ");
                                    self.diags.push(
                                        Diagnostic::error(
                                            task.call.span.clone(),
                                            format!(
                                                "data race guard: task '{}' cannot call effectful function '{callee}' (needs {effs})",
                                                task.name
                                            ),
                                        )
                                        .with_hint("Only pure functions (no 'needs' effects) may run concurrently in 'parallel:'."),
                                    );
                                }
                            }
                            self.check_expr(&task.call)
                        }
                        _ => {
                            self.diags.push(
                                Diagnostic::error(
                                    task.call.span.clone(),
                                    format!("task '{}' must be a function call inside 'parallel'", task.name),
                                )
                                .with_hint("Write tasks like: task a = heavy_sum(1_000_000)"),
                            );
                            self.check_expr(&task.call)
                        }
                    };
                    bindings.push((task.name.clone(), ret_ty));
                }

                // Make all joined task results available in the enclosing scope.
                for (name, ty) in bindings {
                    self.define_var(name, ty, false, false);
                }
            }
            StmtKind::Expr(e) => {
                self.check_expr(e);
            }
        }
    }
}

pub fn check(program: &Program) -> Result<(), Vec<Diagnostic>> {
    let mut c = Checker::new();

    // Pass 1: register groups, functions, externals, and top-level constants.
    for stmt in &program.statements {
        match &stmt.kind {
            StmtKind::Group { name, derives, fields } => {
                if c.choices.contains_key(name) {
                    c.diags.push(Diagnostic::error(
                        stmt.span.clone(),
                        format!("name '{name}' is already defined as a choice"),
                    ));
                } else {
                    c.groups.insert(name.clone(), fields.clone());
                    c.group_derives.insert(name.clone(), derives.clone());
                }
            }
            StmtKind::Choice { name, variants } => {
                if c.groups.contains_key(name) {
                    c.diags.push(Diagnostic::error(
                        stmt.span.clone(),
                        format!("name '{name}' is already defined as a group"),
                    ));
                } else {
                    let mut seen_v: HashSet<String> = HashSet::new();
                    for v in variants {
                        if !seen_v.insert(v.name.clone()) {
                            c.diags.push(Diagnostic::error(
                                v.span.clone(),
                                format!("duplicate variant '{}' in choice '{name}'", v.name),
                            ));
                        }
                    }
                    c.choices.insert(name.clone(), variants.clone());
                }
            }
            StmtKind::Fn { name, params, return_type, effects, can_fail, .. } => {
                c.fns.insert(
                    name.clone(),
                    FnSig {
                        params: params.iter().map(|p| p.ty.clone()).collect(),
                        return_type: return_type.clone(),
                        effects: effects.clone(),
                        can_fail: *can_fail,
                    },
                );
            }
            StmtKind::External { name, params, return_type } => {
                c.fns.insert(
                    name.clone(),
                    FnSig {
                        params: params.iter().map(|p| p.ty.clone()).collect(),
                        return_type: return_type.clone(),
                        effects: vec![Effect::Ffi],
                        can_fail: false,
                    },
                );
            }
            StmtKind::Let { name, is_const: true, annotation, value } => {
                let ty = annotation.clone().unwrap_or_else(|| c.check_expr(value));
                c.consts.insert(name.clone(), ty);
            }
            _ => {}
        }
    }

    // Validate group field types.
    let all_groups: Vec<(String, Vec<GroupField>)> =
        c.groups.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    for (_, fields) in all_groups {
        for f in fields {
            c.validate_type_exists(&f.ty, &f.span);
        }
    }

    // Validate choice variant payload types.
    let all_choices: Vec<(String, Vec<ChoiceVariant>)> =
        c.choices.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    for (_, variants) in all_choices {
        for v in variants {
            for f in v.fields {
                c.validate_type_exists(&f.ty, &f.span);
            }
        }
    }

    // Pass 2: check functions (pure by default, restricted to declared `needs` effects).
    for stmt in &program.statements {
        match &stmt.kind {
            StmtKind::External { params, return_type, .. } => {
                for p in params {
                    c.validate_type_exists(&p.ty, &p.span);
                }
                c.validate_type_exists(return_type, &stmt.span);
            }
            StmtKind::Fn { name, params, return_type, effects, can_fail, body } => {
                for p in params {
                    c.validate_type_exists(&p.ty, &p.span);
                }
                c.validate_type_exists(return_type, &stmt.span);
                c.in_fn = true;
                c.in_verify = false;
                c.in_can_fail = *can_fail;
                c.current_fn_name = name.clone();
                c.current_ret = return_type.clone();
                c.allowed_effects = effects.iter().copied().collect();
                c.loop_depth = 0;
                c.scopes = vec![HashMap::new()];
                for p in params {
                    c.define_var(p.name.clone(), p.ty.clone(), false, false);
                }
                for s in body {
                    c.check_stmt(s);
                }
            }
            _ => {}
        }
    }

    // Pass 3: check top-level statements (all effects + `try` allowed).
    c.in_fn = false;
    c.in_verify = false;
    c.in_can_fail = false;
    c.current_fn_name.clear();
    c.current_ret = Type::Void;
    c.allowed_effects = all_effects();
    c.loop_depth = 0;
    c.scopes = vec![HashMap::new()];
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
            c.check_stmt(stmt);
        }
    }

    // Pass 4: check built-in `test` and `fuzz` blocks (all effects + `try` + `expect` allowed).
    for stmt in &program.statements {
        match &stmt.kind {
            StmtKind::Test { body, .. } => {
                c.in_fn = false;
                c.in_verify = true;
                c.in_can_fail = false;
                c.current_fn_name.clear();
                c.current_ret = Type::Void;
                c.allowed_effects = all_effects();
                c.loop_depth = 0;
                c.scopes = vec![HashMap::new()];
                for s in body {
                    c.check_stmt(s);
                }
            }
            StmtKind::Fuzz { params, body, .. } => {
                c.in_fn = false;
                c.in_verify = true;
                c.in_can_fail = false;
                c.current_fn_name.clear();
                c.current_ret = Type::Void;
                c.allowed_effects = all_effects();
                c.loop_depth = 0;
                c.scopes = vec![HashMap::new()];
                for p in params {
                    if !matches!(
                        p.ty,
                        Type::Int64 | Type::Int32 | Type::UInt8 | Type::Float64 | Type::Bool
                    ) {
                        c.diags.push(
                            Diagnostic::error(
                                p.span.clone(),
                                format!("unsupported fuzz parameter type '{}'", p.ty.display_name()),
                            )
                            .with_hint("Use int64, int32, uint8, float64, or bool for fuzz parameters."),
                        );
                    }
                    c.define_var(p.name.clone(), p.ty.clone(), false, false);
                }
                for s in body {
                    c.check_stmt(s);
                }
            }
            _ => {}
        }
    }

    if c.diags.is_empty() {
        Ok(())
    } else {
        Err(c.diags)
    }
}
