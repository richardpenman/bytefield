//! The few file operations loading a level needs: the disk's natively; in a browser (wasm32),
//! where there is no disk, the files the page handed over before the start ([`add`]).
//!
//! Only reading: writes (caches, settings) go to `std::fs` and, in a browser, fail like a
//! read-only disk would.

use std::io;
use std::path::{Path, PathBuf};

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use super::*;

    pub fn read(p: &Path) -> io::Result<Vec<u8>> {
        std::fs::read(p)
    }

    pub fn read_dir(p: &Path) -> io::Result<Vec<PathBuf>> {
        std::fs::read_dir(p)?.map(|e| e.map(|e| e.path())).collect()
    }

    pub fn is_dir(p: &Path) -> bool {
        p.is_dir()
    }

    pub type File = std::fs::File;

    pub fn open(p: &Path) -> io::Result<File> {
        std::fs::File::open(p)
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::{Arc, RwLock};

    /// Every file, by its path as `key` writes it ("/game/Mods/bf1942/init.con").
    static FILES: RwLock<BTreeMap<String, Arc<Vec<u8>>>> = RwLock::new(BTreeMap::new());

    /// A path as one string: `/` between its parts, no `.` parts, no trailing `/`.
    fn key(p: &Path) -> String {
        let mut s = String::new();
        for c in p.components() {
            match c {
                std::path::Component::RootDir => {}
                std::path::Component::CurDir => continue,
                c => s.push_str(&c.as_os_str().to_string_lossy()),
            }
            s.push('/');
        }
        if s.len() > 1 {
            s.pop();
        }
        if !s.starts_with('/') {
            s.insert(0, '/');
        }
        s
    }

    pub fn add(path: &str, bytes: Vec<u8>) {
        FILES.write().unwrap().insert(key(Path::new(path)), Arc::new(bytes));
    }

    pub fn read(p: &Path) -> io::Result<Vec<u8>> {
        let files = FILES.read().unwrap();
        files.get(&key(p)).map(|b| b.as_ref().clone()).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, p.display().to_string()))
    }

    /// The files and folders right under `p`, each once.
    pub fn read_dir(p: &Path) -> io::Result<Vec<PathBuf>> {
        let k = key(p);
        let prefix = if k == "/" { k } else { k + "/" };
        let files = FILES.read().unwrap();
        let mut out: Vec<PathBuf> = Vec::new();
        for f in files.range(prefix.clone()..).map(|(f, _)| f).take_while(|f| f.starts_with(&prefix)) {
            let child = f[prefix.len()..].split('/').next().unwrap_or_default();
            let path = PathBuf::from(format!("{prefix}{child}"));
            if out.last() != Some(&path) {
                out.push(path);
            }
        }
        if out.is_empty() {
            return Err(io::Error::new(io::ErrorKind::NotFound, p.display().to_string()));
        }
        Ok(out)
    }

    /// A file's bytes, shared with the store (an archive is read where it lies, not copied).
    pub struct Bytes(Arc<Vec<u8>>);

    impl AsRef<[u8]> for Bytes {
        fn as_ref(&self) -> &[u8] {
            &self.0
        }
    }

    pub type File = io::Cursor<Bytes>;

    pub fn open(p: &Path) -> io::Result<File> {
        let files = FILES.read().unwrap();
        let b = files.get(&key(p)).cloned().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, p.display().to_string()))?;
        Ok(io::Cursor::new(Bytes(b)))
    }

    pub fn is_dir(p: &Path) -> bool {
        let k = key(p);
        let prefix = if k == "/" { k } else { k + "/" };
        FILES.read().unwrap().range(prefix.clone()..).next().is_some_and(|(f, _)| f.starts_with(&prefix))
    }
}

/// Puts a file in memory for the browser build, which has no disk (the page fetches them).
#[cfg(target_arch = "wasm32")]
pub use imp::add;

/// A file to read in parts (`Read + Seek`): natively the disk's, in a browser the one in memory.
pub use imp::File;

/// A file, opened to read in parts (an archive's table, then its entries).
pub fn open(p: impl AsRef<Path>) -> io::Result<File> {
    imp::open(p.as_ref())
}

/// A whole file.
pub fn read(p: impl AsRef<Path>) -> io::Result<Vec<u8>> {
    imp::read(p.as_ref())
}

/// The paths of what is right in a folder, files and folders.
pub fn read_dir(p: impl AsRef<Path>) -> io::Result<Vec<PathBuf>> {
    imp::read_dir(p.as_ref())
}

/// A list of folders in `PATH`'s form (`std::env::split_paths`, which a browser build has not: there, split at `:`).
pub fn split_paths(list: &(impl AsRef<std::ffi::OsStr> + ?Sized)) -> Vec<PathBuf> {
    #[cfg(target_arch = "wasm32")]
    return list.as_ref().to_string_lossy().split(':').map(PathBuf::from).collect();
    #[cfg(not(target_arch = "wasm32"))]
    std::env::split_paths(list).collect()
}

/// Whether there is a folder at `p`.
pub fn is_dir(p: impl AsRef<Path>) -> bool {
    imp::is_dir(p.as_ref())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_folder_lists_its_files_and_folders() {
        let root = std::env::temp_dir().join(format!("bytefield-vfs-fs-{}", std::process::id()));
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        std::fs::write(root.join("a/x.con"), "x").unwrap();
        let mut got = super::read_dir(root.join("a")).unwrap();
        got.sort();
        assert_eq!(got, vec![root.join("a/b"), root.join("a/x.con")]);
        assert!(super::is_dir(root.join("a/b")) && !super::is_dir(root.join("a/x.con")));
        assert_eq!(super::read(root.join("a/x.con")).unwrap(), b"x");
        let _ = std::fs::remove_dir_all(root);
    }
}
