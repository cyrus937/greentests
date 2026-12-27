//! Environment for the Python AI layer subprocess.
//!
//! The Rust CLI and server call `python3 -m testforge_ai.cli_gen`. When the
//! analysed project ships its own `python/` directory (TestForge itself, in
//! development), that directory must be importable, without discarding the
//! user's own `PYTHONPATH` entries.

use std::ffi::OsString;
use std::path::Path;

/// Exit code of `testforge_ai.cli_gen` for a configuration problem that
/// affects every symbol (e.g. missing API credentials): callers should stop
/// instead of retrying the next symbol.
///
/// Keep in sync with `CONFIG_ERROR_EXIT_CODE` in
/// `python/testforge_ai/cli_gen.py` (a Python test checks it).
pub const PYTHON_CONFIG_ERROR_EXIT_CODE: i32 = 3;

/// Compute the `PYTHONPATH` for the Python subprocess.
///
/// Returns `Some(value)` with `<project_root>/python` first, followed by the
/// entries of `existing`, when that directory exists. Returns `None` when it
/// does not: the caller should then leave `PYTHONPATH` untouched and rely on
/// the installed `testforge_ai` package.
pub fn pythonpath_with_project_dir(
    project_root: &Path,
    existing: Option<OsString>,
) -> Option<OsString> {
    let python_dir = project_root.join("python");
    if !python_dir.is_dir() {
        return None;
    }

    let mut paths = vec![python_dir];
    if let Some(existing) = existing {
        paths.extend(std::env::split_paths(&existing));
    }
    std::env::join_paths(paths).ok()
}

/// Apply [`pythonpath_with_project_dir`] to a command, using the current
/// process `PYTHONPATH` as the existing value.
pub fn configure_python_command(cmd: &mut std::process::Command, project_root: &Path) {
    if let Some(value) = pythonpath_with_project_dir(project_root, std::env::var_os("PYTHONPATH")) {
        cmd.env("PYTHONPATH", value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn no_python_dir_leaves_pythonpath_alone() {
        let dir = TempDir::new().unwrap();
        let result = pythonpath_with_project_dir(dir.path(), Some(OsString::from("/custom")));
        assert!(result.is_none());
    }

    #[test]
    fn python_dir_is_prepended_and_existing_entries_kept() {
        let dir = TempDir::new().unwrap();
        std::fs::create_dir(dir.path().join("python")).unwrap();

        let existing = std::env::join_paths(["/custom/a", "/custom/b"]).unwrap();
        let result = pythonpath_with_project_dir(dir.path(), Some(existing)).unwrap();
        let entries: Vec<_> = std::env::split_paths(&result).collect();

        assert_eq!(entries[0], dir.path().join("python"));
        assert_eq!(entries[1], Path::new("/custom/a"));
        assert_eq!(entries[2], Path::new("/custom/b"));
    }

    #[test]
    fn python_dir_alone_when_no_existing_value() {
        let dir = TempDir::new().unwrap();
        std::fs::create_dir(dir.path().join("python")).unwrap();

        let result = pythonpath_with_project_dir(dir.path(), None).unwrap();
        let entries: Vec<_> = std::env::split_paths(&result).collect();
        assert_eq!(entries, vec![dir.path().join("python")]);
    }
}
