//! Locked, atomic replacement of the coordinator's files.

use std::{
    fs::{self, File, TryLockError},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

pub(crate) struct Directory(PathBuf);

impl Directory {
    pub(crate) fn open(root: &Path) -> io::Result<Self> {
        fs::create_dir_all(root)?;
        root.canonicalize().map(Self)
    }

    pub(crate) fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    pub(crate) fn contains(&self, name: &str) -> io::Result<bool> {
        self.path(name).try_exists()
    }

    /// Whether any file name ends with one of these suffixes.
    pub(crate) fn contains_any(&self, suffixes: &[&str]) -> io::Result<bool> {
        for entry in fs::read_dir(&self.0)? {
            let name = entry?.file_name();
            let name = name.to_string_lossy();
            if suffixes.iter().any(|suffix| name.ends_with(suffix)) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(crate) fn lock(&self) -> io::Result<File> {
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.path("lock"))?;
        file.lock()?;
        Ok(file)
    }

    /// Hold an existing file together with other holders until the returned handle is
    /// dropped. The system also lets go of it when the process stops. The file must
    /// never be replaced, because a new file with the same name is not held.
    pub(crate) fn hold(&self, name: &str) -> io::Result<File> {
        let file = File::open(self.path(name))?;
        file.lock_shared()?;
        Ok(file)
    }

    /// Whether anyone, also in another process, holds this file.
    pub(crate) fn is_held(&self, name: &str) -> io::Result<bool> {
        match File::open(self.path(name))?.try_lock() {
            Ok(()) => Ok(false),
            Err(TryLockError::WouldBlock) => Ok(true),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }

    /// Replace a file only after its bytes are durable and `ready` still agrees.
    pub(crate) fn publish<E: From<io::Error>>(
        &self,
        name: &str,
        bytes: &[u8],
        ready: impl FnOnce() -> Result<(), E>,
    ) -> Result<(), E> {
        let pending = self.path("pending");
        remove_if_present(&pending)?;
        let result: Result<(), E> = (|| {
            let mut file = File::create_new(&pending)?;
            file.write_all(bytes)?;
            file.sync_all()?;
            drop(file);
            ready()?;
            fs::rename(&pending, self.path(name))?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&pending);
        }
        result?;
        self.sync()?;
        Ok(())
    }

    pub(crate) fn remove(&self, name: &str) -> io::Result<()> {
        remove_if_present(&self.path(name))?;
        self.sync()
    }

    pub(crate) fn read(&self, name: &str, len: usize) -> io::Result<Vec<u8>> {
        let file = File::open(self.path(name))?;
        if file.metadata()?.len() != len as u64 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut bytes = vec![0; len];
        (&file).read_exact(&mut bytes)?;
        Ok(bytes)
    }

    /// Whether the file exists with exactly these bytes.
    pub(crate) fn holds(&self, name: &str, bytes: &[u8]) -> io::Result<bool> {
        match fs::read(self.path(name)) {
            Ok(stored) => Ok(stored == bytes),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn sync(&self) -> io::Result<()> {
        #[cfg(unix)]
        File::open(&self.0)?.sync_all()?;
        Ok(())
    }
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}
