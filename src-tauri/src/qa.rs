//! Isolated native harness paths. This module is excluded from release builds without qa-fixtures.
use std::{fs, path::PathBuf};

pub fn profile() -> Option<PathBuf> {
    let root = fs::canonicalize(std::env::temp_dir()).ok()?;
    let path = fs::canonicalize(std::env::var_os("PIGEON_QA_PROFILE")?).ok()?;
    (path.is_dir()
        && path.parent() == Some(root.as_path())
        && path.file_name()?.to_str()?.starts_with("pigeon-phase2-"))
    .then_some(path)
}

pub fn fixture_file(variable: &str) -> Option<PathBuf> {
    let path = fs::canonicalize(std::env::var_os(variable)?).ok()?;
    (path.is_file() && path.starts_with(profile()?)).then_some(path)
}
