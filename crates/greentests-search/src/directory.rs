//! Tantivy directory that tolerates simultaneous access on Windows.

use std::io;
use std::path::Path;
use std::sync::Arc;

use greentests_core::retry::{is_file_in_use, retry_while};
use tantivy::directory::error::{DeleteError, LockError, OpenReadError, OpenWriteError};
use tantivy::directory::{
    Directory, DirectoryLock, FileHandle, Lock, MmapDirectory, WatchCallback, WatchHandle, WritePtr,
};

/// An [`MmapDirectory`] that retries the operations Windows refuses while
/// another thread or process has the file open.
///
/// Tantivy publishes a commit by replacing small files that every search reads
/// when it starts: without this, a search could make an index run fail.
#[derive(Clone, Debug)]
pub(crate) struct SharedDirectory(pub MmapDirectory);

impl Directory for SharedDirectory {
    fn atomic_read(&self, path: &Path) -> Result<Vec<u8>, OpenReadError> {
        retry_while(
            |error| matches!(error, OpenReadError::IoError { io_error, .. } if is_file_in_use(io_error)),
            || self.0.atomic_read(path),
        )
    }

    fn atomic_write(&self, path: &Path, data: &[u8]) -> io::Result<()> {
        retry_while(is_file_in_use, || self.0.atomic_write(path, data))
    }

    fn get_file_handle(&self, path: &Path) -> Result<Arc<dyn FileHandle>, OpenReadError> {
        self.0.get_file_handle(path)
    }

    // Not retried: tantivy deletes the files still in use at a later commit.
    fn delete(&self, path: &Path) -> Result<(), DeleteError> {
        self.0.delete(path)
    }

    fn exists(&self, path: &Path) -> Result<bool, OpenReadError> {
        self.0.exists(path)
    }

    fn open_write(&self, path: &Path) -> Result<WritePtr, OpenWriteError> {
        self.0.open_write(path)
    }

    fn sync_directory(&self) -> io::Result<()> {
        self.0.sync_directory()
    }

    fn acquire_lock(&self, lock: &Lock) -> Result<DirectoryLock, LockError> {
        self.0.acquire_lock(lock)
    }

    fn watch(&self, callback: WatchCallback) -> tantivy::Result<WatchHandle> {
        self.0.watch(callback)
    }
}
