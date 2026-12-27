//! Path helpers.

/// Paths are indexed with `/` on every platform. Convert the ones typed by the
/// user, or read from the disk, before comparing them.
pub fn with_forward_slashes(path: &str) -> String {
    if cfg!(windows) {
        path.replace('\\', "/")
    } else {
        path.to_string()
    }
}
