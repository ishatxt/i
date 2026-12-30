use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const MANIFEST_FILE: &str = "i.toml";
pub const LOCK_FILE: &str = "i.lock";
pub const PACKAGES_DIR: &str = ".i-packages";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DepSpec {
    Path(String),
    Git(String),
}

#[derive(Debug, Clone)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub entry: String,
    pub dependencies: Vec<(String, DepSpec)>,
}

impl Default for Manifest {
    fn default() -> Self {
        Self {
            name: "app".to_string(),
            version: "0.1.0".to_string(),
            entry: "main.i".to_string(),
            dependencies: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct LockEntry {
    pub name: String,
    pub source: String,
    pub rev: String,
}

fn unquote(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        trimmed[1..trimmed.len() - 1].to_string()
    } else {
        trimmed.to_string()
    }
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_str = false;
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' && in_str && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if b == b'"' {
            in_str = !in_str;
        } else if b == b'#' && !in_str {
            return &line[..i];
        }
        i += 1;
    }
    line
}

fn parse_inline_table(rhs: &str) -> Option<DepSpec> {
    let trimmed = rhs.trim();
    if !trimmed.starts_with('{') || !trimmed.ends_with('}') {
        return None;
    }
    let inner = &trimmed[1..trimmed.len() - 1];
    for part in inner.split(',') {
        let Some((k, v)) = part.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = unquote(v);
        if key == "path" {
            return Some(DepSpec::Path(val));
        }
        if key == "git" {
            return Some(DepSpec::Git(val));
        }
    }
    None
}

pub fn parse_manifest(text: &str) -> Manifest {
    let mut m = Manifest::default();
    let mut section = String::new();
    for raw_line in text.lines() {
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_string();
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        match section.as_str() {
            "project" | "package" => match key {
                "name" => m.name = unquote(v),
                "version" => m.version = unquote(v),
                "entry" => m.entry = unquote(v),
                _ => {}
            },
            "dependencies" => {
                if let Some(spec) = parse_inline_table(v) {
                    m.dependencies.push((key.to_string(), spec));
                }
            }
            _ => {}
        }
    }
    m
}

pub fn render_manifest(m: &Manifest) -> String {
    let mut out = String::new();
    out.push_str("[project]\n");
    out.push_str(&format!("name = \"{}\"\n", m.name));
    out.push_str(&format!("version = \"{}\"\n", m.version));
    out.push_str(&format!("entry = \"{}\"\n", m.entry));
    if !m.dependencies.is_empty() {
        out.push('\n');
        out.push_str("[dependencies]\n");
        for (name, spec) in &m.dependencies {
            match spec {
                DepSpec::Path(p) => {
                    let escaped = p.replace('\\', "\\\\").replace('"', "\\\"");
                    out.push_str(&format!("{name} = {{ path = \"{escaped}\" }}\n"));
                }
                DepSpec::Git(url) => {
                    let escaped = url.replace('\\', "\\\\").replace('"', "\\\"");
                    out.push_str(&format!("{name} = {{ git = \"{escaped}\" }}\n"));
                }
            }
        }
    }
    out
}

pub fn parse_lockfile(text: &str) -> Vec<LockEntry> {
    let mut entries = Vec::new();
    let mut cur_name: Option<String> = None;
    let mut cur_source = String::new();
    let mut cur_rev = String::new();

    for raw_line in text.lines() {
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if line == "[[package]]" {
            if let Some(n) = cur_name.take() {
                entries.push(LockEntry {
                    name: n,
                    source: std::mem::take(&mut cur_source),
                    rev: std::mem::take(&mut cur_rev),
                });
            }
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        match k.trim() {
            "name" => cur_name = Some(unquote(v)),
            "source" => cur_source = unquote(v),
            "rev" => cur_rev = unquote(v),
            _ => {}
        }
    }
    if let Some(n) = cur_name {
        entries.push(LockEntry {
            name: n,
            source: cur_source,
            rev: cur_rev,
        });
    }
    entries
}

pub fn render_lockfile(entries: &[LockEntry]) -> String {
    let mut out = String::new();
    out.push_str("# Automatically generated by i package manager\n");
    for e in entries {
        out.push_str("\n[[package]]\n");
        out.push_str(&format!("name = \"{}\"\n", e.name));
        out.push_str(&format!(
            "source = \"{}\"\n",
            e.source.replace('\\', "\\\\").replace('"', "\\\"")
        ));
        out.push_str(&format!("rev = \"{}\"\n", e.rev));
    }
    out
}

pub fn find_project_root(start: &Path) -> Option<PathBuf> {
    let abs = if start.is_absolute() {
        start.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(start)
    };
    let mut cur = if abs.is_file() {
        abs.parent()?.to_path_buf()
    } else {
        abs
    };
    loop {
        if cur.join(MANIFEST_FILE).is_file() {
            return Some(cur);
        }
        if !cur.pop() {
            return None;
        }
    }
}

pub fn load_manifest_or_default(project_root: &Path) -> Manifest {
    let path = project_root.join(MANIFEST_FILE);
    match fs::read_to_string(&path) {
        Ok(txt) => parse_manifest(&txt),
        Err(_) => {
            let name = project_root
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("app")
                .to_string();
            let entry = if project_root.join("src/main.i").is_file() {
                "src/main.i".to_string()
            } else {
                "main.i".to_string()
            };
            Manifest {
                name,
                version: "0.1.0".to_string(),
                entry,
                dependencies: Vec::new(),
            }
        }
    }
}

fn find_entry_in_dir(dir: &Path, dep_name: &str) -> Option<PathBuf> {
    let manifest_path = dir.join(MANIFEST_FILE);
    if let Ok(txt) = fs::read_to_string(&manifest_path) {
        let m = parse_manifest(&txt);
        let candidate = dir.join(&m.entry);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    for rel in ["src/main.i", "main.i", "lib.i", "src/lib.i"] {
        let candidate = dir.join(rel);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let named = dir.join(format!("{dep_name}.i"));
    if named.is_file() {
        return Some(named);
    }
    None
}

pub fn resolve_dep_entry(project_root: &Path, dep_name: &str) -> Option<PathBuf> {
    let manifest_path = project_root.join(MANIFEST_FILE);
    if let Ok(txt) = fs::read_to_string(&manifest_path) {
        let m = parse_manifest(&txt);
        if let Some((_, spec)) = m.dependencies.iter().find(|(n, _)| n == dep_name) {
            let dep_dir = match spec {
                DepSpec::Path(p) => project_root.join(p),
                DepSpec::Git(_) => project_root.join(PACKAGES_DIR).join(dep_name),
            };
            if let Some(entry) = find_entry_in_dir(&dep_dir, dep_name) {
                return Some(entry);
            }
        }
    }
    let fallback_pkg = project_root.join(PACKAGES_DIR).join(dep_name);
    if fallback_pkg.is_dir() {
        return find_entry_in_dir(&fallback_pkg, dep_name);
    }
    None
}

fn upsert_dep(m: &mut Manifest, name: &str, spec: DepSpec) {
    if let Some((_, existing)) = m.dependencies.iter_mut().find(|(n, _)| n == name) {
        *existing = spec;
    } else {
        m.dependencies.push((name.to_string(), spec));
    }
}

fn upsert_lock(entries: &mut Vec<LockEntry>, entry: LockEntry) {
    if let Some(existing) = entries.iter_mut().find(|e| e.name == entry.name) {
        *existing = entry;
    } else {
        entries.push(entry);
    }
}

fn save_manifest_and_lock(
    project_root: &Path,
    manifest: &Manifest,
    lock_entries: &[LockEntry],
) -> Result<(), String> {
    fs::write(project_root.join(MANIFEST_FILE), render_manifest(manifest))
        .map_err(|e| format!("could not write {MANIFEST_FILE}: {e}"))?;
    fs::write(project_root.join(LOCK_FILE), render_lockfile(lock_entries))
        .map_err(|e| format!("could not write {LOCK_FILE}: {e}"))?;
    Ok(())
}

pub fn add_path_dep(project_root: &Path, name: &str, dep_path: &str) -> Result<(), String> {
    let trimmed_name = name.trim();
    if trimmed_name.is_empty() {
        return Err("Dependency name cannot be empty.".to_string());
    }
    let target_dir = project_root.join(dep_path);
    if !target_dir.exists() {
        return Err(format!("Local dependency path '{dep_path}' does not exist."));
    }
    let mut manifest = load_manifest_or_default(project_root);
    upsert_dep(&mut manifest, trimmed_name, DepSpec::Path(dep_path.to_string()));

    let lock_path = project_root.join(LOCK_FILE);
    let mut lock_entries = fs::read_to_string(&lock_path)
        .map(|s| parse_lockfile(&s))
        .unwrap_or_default();
    upsert_lock(
        &mut lock_entries,
        LockEntry {
            name: trimmed_name.to_string(),
            source: format!("path:{dep_path}"),
            rev: "local".to_string(),
        },
    );
    save_manifest_and_lock(project_root, &manifest, &lock_entries)
}

pub fn derive_pkg_name_from_url(git_url: &str) -> String {
    let trimmed = git_url.trim().trim_end_matches('/');
    let last = trimmed.rsplit('/').next().unwrap_or(trimmed);
    let stripped = last.strip_suffix(".git").unwrap_or(last);
    if stripped.is_empty() {
        "pkg".to_string()
    } else {
        stripped.to_string()
    }
}

pub fn add_git_dep(project_root: &Path, git_url: &str) -> Result<String, String> {
    let name = derive_pkg_name_from_url(git_url);
    let pkgs_dir = project_root.join(PACKAGES_DIR);
    fs::create_dir_all(&pkgs_dir)
        .map_err(|e| format!("could not create '{PACKAGES_DIR}': {e}"))?;
    let dest = pkgs_dir.join(&name);

    if dest.exists() {
        let pull = Command::new("git")
            .args(["-C", &dest.display().to_string(), "pull", "--ff-only"])
            .output()
            .map_err(|e| format!("failed to run 'git': {e}"))?;
        if !pull.status.success() {
            let stderr = String::from_utf8_lossy(&pull.stderr);
            return Err(format!("git pull failed for '{name}': {}", stderr.trim()));
        }
    } else {
        let clone = Command::new("git")
            .args(["clone", "--depth", "1", git_url, &dest.display().to_string()])
            .output()
            .map_err(|e| format!("failed to run 'git' (is git installed?): {e}"))?;
        if !clone.status.success() {
            let stderr = String::from_utf8_lossy(&clone.stderr);
            return Err(format!("git clone failed for '{git_url}': {}", stderr.trim()));
        }
    }

    let rev_out = Command::new("git")
        .args(["-C", &dest.display().to_string(), "rev-parse", "HEAD"])
        .output()
        .map_err(|e| format!("failed to read git commit hash: {e}"))?;
    let rev = if rev_out.status.success() {
        String::from_utf8_lossy(&rev_out.stdout).trim().to_string()
    } else {
        "unknown".to_string()
    };

    let mut manifest = load_manifest_or_default(project_root);
    upsert_dep(&mut manifest, &name, DepSpec::Git(git_url.to_string()));

    let lock_path = project_root.join(LOCK_FILE);
    let mut lock_entries = fs::read_to_string(&lock_path)
        .map(|s| parse_lockfile(&s))
        .unwrap_or_default();
    upsert_lock(
        &mut lock_entries,
        LockEntry {
            name: name.clone(),
            source: format!("git:{git_url}"),
            rev,
        },
    );
    save_manifest_and_lock(project_root, &manifest, &lock_entries)?;
    Ok(name)
}

pub fn remove_dep(project_root: &Path, name: &str) -> Result<(), String> {
    let manifest_path = project_root.join(MANIFEST_FILE);
    let mut manifest = load_manifest_or_default(project_root);
    let before = manifest.dependencies.len();
    manifest.dependencies.retain(|(n, _)| n != name);
    if manifest.dependencies.len() == before {
        return Err(format!("Dependency '{name}' was not found in {MANIFEST_FILE}."));
    }

    let lock_path = project_root.join(LOCK_FILE);
    let mut lock_entries = fs::read_to_string(&lock_path)
        .map(|s| parse_lockfile(&s))
        .unwrap_or_default();
    lock_entries.retain(|e| e.name != name);

    let pkg_dir = project_root.join(PACKAGES_DIR).join(name);
    if pkg_dir.exists() {
        let _ = fs::remove_dir_all(&pkg_dir);
    }

    fs::write(&manifest_path, render_manifest(&manifest))
        .map_err(|e| format!("could not update {MANIFEST_FILE}: {e}"))?;
    fs::write(&lock_path, render_lockfile(&lock_entries))
        .map_err(|e| format!("could not update {LOCK_FILE}: {e}"))?;
    Ok(())
}
