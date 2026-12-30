use std::collections::HashSet;
use std::fmt::Write;
use crate::ast::Type;

/// Tracks emitted LLVM `declare` statements so built-ins and user `external to`
/// declarations never produce duplicate lines that break `clang`.
pub struct RuntimeDecls {
    declared: HashSet<String>,
    lines: Vec<String>,
}

impl RuntimeDecls {
    pub fn new() -> Self {
        Self {
            declared: HashSet::new(),
            lines: Vec::new(),
        }
    }

    /// Registers a C/external function declaration once. Duplicates are silently skipped.
    pub fn declare_once(&mut self, name: &str, ret_llvm: &str, params_llvm: &str) {
        if self.declared.insert(name.to_string()) {
            self.lines
                .push(format!("declare {ret_llvm} @{name}({params_llvm})"));
        }
    }

    pub fn declare_printf(&mut self) {
        self.declare_once("printf", "i32", "ptr, ...");
    }

    pub fn declare_snprintf(&mut self) {
        self.declare_once("snprintf", "i32", "ptr, i64, ptr, ...");
    }

    pub fn declare_malloc(&mut self) {
        self.declare_once("malloc", "ptr", "i64");
    }

    pub fn declare_calloc(&mut self) {
        self.declare_once("calloc", "ptr", "i64, i64");
    }

    pub fn declare_realloc(&mut self) {
        self.declare_once("realloc", "ptr", "ptr, i64");
    }

    pub fn declare_free(&mut self) {
        self.declare_once("free", "void", "ptr");
    }

    pub fn declare_memcpy(&mut self) {
        self.declare_once("memcpy", "ptr", "ptr, ptr, i64");
    }

    pub fn declare_strlen(&mut self) {
        self.declare_once("strlen", "i64", "ptr");
    }

    pub fn declare_strcmp(&mut self) {
        self.declare_once("strcmp", "i32", "ptr, ptr");
    }

    pub fn declare_fflush(&mut self) {
        self.declare_once("fflush", "i32", "ptr");
    }

    pub fn declare_getchar(&mut self) {
        self.declare_once("getchar", "i32", "");
    }

    pub fn declare_fopen(&mut self) {
        self.declare_once("fopen", "ptr", "ptr, ptr");
    }

    pub fn declare_fputs(&mut self) {
        self.declare_once("fputs", "i32", "ptr, ptr");
    }

    pub fn declare_fseek(&mut self) {
        self.declare_once("fseek", "i32", "ptr, i64, i32");
    }

    pub fn declare_ftell(&mut self) {
        self.declare_once("ftell", "i64", "ptr");
    }

    pub fn declare_fread(&mut self) {
        self.declare_once("fread", "i64", "ptr, i64, i64, ptr");
    }

    pub fn declare_fclose(&mut self) {
        self.declare_once("fclose", "i32", "ptr");
    }

    pub fn declare_strtoll(&mut self) {
        self.declare_once("strtoll", "i64", "ptr, ptr, i32");
    }

    pub fn declare_strtod(&mut self) {
        self.declare_once("strtod", "double", "ptr, ptr");
    }

    pub fn declare_exit(&mut self) {
        self.declare_once("exit", "void", "i32");
    }

    pub fn declare_time(&mut self) {
        self.declare_once("time", "i64", "ptr");
    }

    pub fn declare_strstr(&mut self) {
        self.declare_once("strstr", "ptr", "ptr, ptr");
    }

    pub fn declare_strncmp(&mut self) {
        self.declare_once("strncmp", "i32", "ptr, ptr, i64");
    }

    pub fn declare_pthread_create(&mut self) {
        self.declare_once("pthread_create", "i32", "ptr, ptr, ptr, ptr");
    }

    pub fn declare_pthread_join(&mut self) {
        self.declare_once("pthread_join", "i32", "i64, ptr");
    }

    pub fn declare_create_thread(&mut self) {
        self.declare_once("CreateThread", "ptr", "ptr, i64, ptr, ptr, i32, ptr");
    }

    pub fn declare_wait_for_single_object(&mut self) {
        self.declare_once("WaitForSingleObject", "i32", "ptr, i32");
    }

    pub fn declare_close_handle(&mut self) {
        self.declare_once("CloseHandle", "i32", "ptr");
    }

    pub fn write_to(&self, out: &mut String) {
        for line in &self.lines {
            let _ = writeln!(out, "{line}");
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinKind {
    WriteFile,
    AppendFile,
    ReadFile,
    FileExists,
    MockOutput,
    ToInt,
    ToFloat,
    ToStr,
    ToJson,
    Contains,
    StartsWith,
    EndsWith,
    Trim,
    Replace,
    Split,
    MatchPattern,
    JsonGet,
    Abs,
    Min,
    Max,
    Exit,
    TimeMs,
}

pub fn lookup_builtin(name: &str) -> Option<BuiltinKind> {
    match name {
        "write_file" => Some(BuiltinKind::WriteFile),
        "append_file" => Some(BuiltinKind::AppendFile),
        "read_file" => Some(BuiltinKind::ReadFile),
        "file_exists" => Some(BuiltinKind::FileExists),
        "mock_output" => Some(BuiltinKind::MockOutput),
        "to_int" => Some(BuiltinKind::ToInt),
        "to_float" => Some(BuiltinKind::ToFloat),
        "to_str" => Some(BuiltinKind::ToStr),
        "to_json" => Some(BuiltinKind::ToJson),
        "contains" => Some(BuiltinKind::Contains),
        "starts_with" => Some(BuiltinKind::StartsWith),
        "ends_with" => Some(BuiltinKind::EndsWith),
        "trim" => Some(BuiltinKind::Trim),
        "replace" => Some(BuiltinKind::Replace),
        "split" => Some(BuiltinKind::Split),
        "match_pattern" => Some(BuiltinKind::MatchPattern),
        "json_get" => Some(BuiltinKind::JsonGet),
        "abs" => Some(BuiltinKind::Abs),
        "min" => Some(BuiltinKind::Min),
        "max" => Some(BuiltinKind::Max),
        "exit" => Some(BuiltinKind::Exit),
        "time_ms" => Some(BuiltinKind::TimeMs),
        _ => None,
    }
}

pub const BUILTIN_NAMES: &[&str] = &[
    "write_file",
    "append_file",
    "read_file",
    "file_exists",
    "mock_output",
    "to_int",
    "to_float",
    "to_str",
    "to_json",
    "contains",
    "starts_with",
    "ends_with",
    "trim",
    "replace",
    "split",
    "match_pattern",
    "json_get",
    "abs",
    "min",
    "max",
    "exit",
    "time_ms",
];

/// Returns the printf format specifier for a scalar type (portable across Linux, Windows, macOS).
pub fn printf_spec(ty: &Type) -> &'static str {
    match ty {
        Type::Int8 | Type::Int16 | Type::Int32 => "%d",
        Type::Int64 => "%lld",
        Type::UInt8 | Type::UInt32 => "%u",
        Type::UInt64 => "%llu",
        Type::Float32 | Type::Float64 => "%g",
        Type::Str => "%s",
        Type::RawPtr | Type::Ptr(_) | Type::Mem => "%p",
        _ => "%s",
    }
}
