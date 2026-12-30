use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

const FNV_OFFSET_BASIS: u64 = 0xcbf29ce484222325;
const FNV_PRIME: u64 = 0x100000001b3;
const CACHE_DIR: &str = ".i-cache";

fn fnv1a_update(hash: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *hash ^= u64::from(b);
        *hash = hash.wrapping_mul(FNV_PRIME);
    }
}

/// Computes a deterministic 64-bit FNV-1a hex digest over the compiler version,
/// command mode ("check" or "test"), and all resolved source files.
pub fn compute_hash(mode: &str, version: &str, sources: &HashMap<String, String>) -> String {
    let mut hash = FNV_OFFSET_BASIS;
    fnv1a_update(&mut hash, version.as_bytes());
    fnv1a_update(&mut hash, &[0]);
    fnv1a_update(&mut hash, mode.as_bytes());
    fnv1a_update(&mut hash, &[0]);

    let mut entries: Vec<(&String, &String)> = sources.iter().collect();
    entries.sort_by_key(|(path, _)| *path);

    for (path, content) in entries {
        fnv1a_update(&mut hash, path.as_bytes());
        fnv1a_update(&mut hash, &[0]);
        fnv1a_update(&mut hash, content.as_bytes());
        fnv1a_update(&mut hash, &[0xff]);
    }

    format!("{hash:016x}")
}

fn stamp_path(hash: &str) -> PathBuf {
    PathBuf::from(CACHE_DIR).join(format!("{hash}.ok"))
}

pub fn has_valid_stamp(hash: &str) -> bool {
    stamp_path(hash).is_file()
}

pub fn write_stamp(hash: &str) {
    let dir = PathBuf::from(CACHE_DIR);
    if fs::create_dir_all(&dir).is_ok() {
        let _ = fs::write(stamp_path(hash), "ok\n");
    }
}
