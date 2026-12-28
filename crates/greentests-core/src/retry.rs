//! Retry file operations refused because another process uses the file.
//!
//! Windows does not let a program replace or delete a file while another one
//! has it open, even for the time of a short read. Other systems do.

use std::io;
use std::time::Duration;

const ATTEMPTS: usize = 200;
const DELAY: Duration = Duration::from_millis(10);

/// Whether the operation may succeed once other programs close the file.
/// Always `false` outside Windows, where the refusal is not temporary.
pub fn is_file_in_use(error: &io::Error) -> bool {
    const SHARING_VIOLATION: i32 = 32;
    cfg!(windows)
        && (error.kind() == io::ErrorKind::PermissionDenied
            || error.raw_os_error() == Some(SHARING_VIOLATION))
}

/// Repeat `operation` while it fails with a temporary error, for about two
/// seconds, then return its last result.
pub fn retry_while<T, E>(
    is_temporary: impl Fn(&E) -> bool,
    mut operation: impl FnMut() -> Result<T, E>,
) -> Result<T, E> {
    for _ in 1..ATTEMPTS {
        match operation() {
            Err(error) if is_temporary(&error) => std::thread::sleep(DELAY),
            result => return result,
        }
    }
    operation()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temporary_errors_are_retried() {
        let mut calls = 0;
        let result = retry_while(
            |error| *error == "busy",
            || {
                calls += 1;
                if calls < 3 {
                    Err("busy")
                } else {
                    Ok(calls)
                }
            },
        );
        assert_eq!(result, Ok(3));
    }

    #[test]
    fn other_errors_are_returned_at_once() {
        let mut calls = 0;
        let result: Result<(), _> = retry_while(
            |error| *error == "busy",
            || {
                calls += 1;
                Err("broken")
            },
        );
        assert_eq!((result, calls), (Err("broken"), 1));
    }
}
