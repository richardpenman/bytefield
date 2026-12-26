//! The few file operations loading a level needs: the disk's natively; in a browser (wasm32),
//! where there is no disk, the files the page handed over before the start ([`add`], [`add_paged`]).
//!
//! [`write`] is for what the player's next visit should find (the settings, the caches): natively
//! a file; in a browser it stays in memory and goes to the page ([`on_write`]), which keeps it.
//! Other writes go to `std::fs` and, in a browser, fail like a read-only disk would.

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

    /// (under another name first: a write cut short leaves no half file)
    pub fn write(p: &Path, bytes: Vec<u8>) -> io::Result<()> {
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?;
        }
        let mut tmp = p.as_os_str().to_owned();
        tmp.push(".tmp");
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, p)
    }

    pub type File = std::fs::File;

    pub fn open(p: &Path) -> io::Result<File> {
        std::fs::File::open(p)
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use super::paged::{Content, Reader};
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::{Arc, RwLock};

    /// Every file, by its path as `key` writes it ("/game/Mods/bf1942/init.con").
    static FILES: RwLock<BTreeMap<String, Content>> = RwLock::new(BTreeMap::new());
    static ON_WRITE: RwLock<Option<fn(&str, &[u8])>> = RwLock::new(None);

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

    fn content(p: &Path) -> io::Result<Content> {
        FILES.read().unwrap().get(&key(p)).cloned().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, p.display().to_string()))
    }

    pub fn add(path: &str, bytes: Vec<u8>) {
        FILES.write().unwrap().insert(key(Path::new(path)), Content::Memory(Arc::new(bytes)));
    }

    /// A file that stays with the page, read a part at a time as the game asks for it (`read`: its path here, from, length).
    pub fn add_paged(path: &str, size: u64, read: Reader) {
        let k = key(Path::new(path));
        FILES.write().unwrap().insert(k.clone(), Content::Paged { path: k.into(), size, read });
    }

    /// Who is told of each file written ([`super::write`]): the page, to keep it for the next visit.
    pub fn on_write(f: fn(&str, &[u8])) {
        *ON_WRITE.write().unwrap() = Some(f);
    }

    pub fn write(p: &Path, bytes: Vec<u8>) -> io::Result<()> {
        let f = *ON_WRITE.read().unwrap();
        if let Some(f) = f {
            f(&key(p), &bytes);
        }
        FILES.write().unwrap().insert(key(p), Content::Memory(Arc::new(bytes)));
        Ok(())
    }

    pub fn read(p: &Path) -> io::Result<Vec<u8>> {
        content(p)?.whole()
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

    pub type File = super::paged::File;

    pub fn open(p: &Path) -> io::Result<File> {
        Ok(File::new(content(p)?))
    }

    pub fn is_dir(p: &Path) -> bool {
        let k = key(p);
        let prefix = if k == "/" { k } else { k + "/" };
        FILES.read().unwrap().range(prefix.clone()..).next().is_some_and(|(f, _)| f.starts_with(&prefix))
    }
}

/// The browser's files: in memory, or left with the page and read a part at a time (the archives: the game's are 900 MB,
/// and a level needs some tens of them). Built natively only for its test.
#[cfg(any(target_arch = "wasm32", test))]
mod paged {
    use std::io::{self, Read, Seek, SeekFrom};
    use std::sync::{Arc, Mutex};

    /// Reads `len` bytes of a file from an offset; `None` when it cannot.
    pub type Reader = fn(&str, u64, usize) -> Option<Vec<u8>>;

    #[derive(Clone)]
    pub enum Content {
        Memory(Arc<Vec<u8>>),
        Paged { path: Arc<str>, size: u64, read: Reader },
    }

    /// Read at once around what is asked, and how many of these are remembered (32 MB). Small, as the start opens every
    /// archive for its head and its table alone: with 512 KB, some 100 MB were read to show the menu.
    const BLOCK: u64 = 64 << 10;
    const BLOCKS: usize = 512;
    /// The blocks read at once when the one before is remembered: an archive's files are asked for one by one, neighbours
    /// after each other, and each request to the page costs the same however long.
    const AHEAD: u64 = 8;

    struct Block {
        path: Arc<str>,
        at: u64,
        bytes: Arc<Vec<u8>>,
    }

    /// The last used last.
    static RECENT: Mutex<Vec<Block>> = Mutex::new(Vec::new());

    fn ask(path: &str, read: Reader, at: u64, len: usize) -> io::Result<Vec<u8>> {
        read(path, at, len).filter(|b| b.len() == len).ok_or_else(|| io::Error::other(format!("{path}: the page could not read {len} bytes at {at}")))
    }

    fn block(path: &Arc<str>, size: u64, read: Reader, at: u64) -> io::Result<Arc<Vec<u8>>> {
        let mut recent = RECENT.lock().unwrap();
        if let Some(i) = recent.iter().rposition(|b| b.at == at && b.path == *path) {
            let b = recent.remove(i);
            let bytes = b.bytes.clone();
            recent.push(b);
            return Ok(bytes);
        }
        let in_turn = at > 0 && recent.iter().rev().any(|b| b.at == at - BLOCK && b.path == *path);
        let got = ask(path, read, at, (if in_turn { AHEAD * BLOCK } else { BLOCK }).min(size - at) as usize)?;
        // (the one asked for last: the last used)
        for (i, part) in got.chunks(BLOCK as usize).enumerate().rev() {
            let at = at + i as u64 * BLOCK;
            recent.retain(|b| b.at != at || b.path != *path);
            if recent.len() >= BLOCKS {
                recent.remove(0);
            }
            recent.push(Block { path: path.clone(), at, bytes: Arc::new(part.to_vec()) });
        }
        Ok(recent.last().unwrap().bytes.clone())
    }

    impl Content {
        fn size(&self) -> u64 {
            match self {
                Content::Memory(b) => b.len() as u64,
                Content::Paged { size, .. } => *size,
            }
        }

        pub fn whole(&self) -> io::Result<Vec<u8>> {
            match self {
                Content::Memory(b) => Ok(b.as_ref().clone()),
                Content::Paged { path, size, read } => ask(path, *read, 0, *size as usize),
            }
        }
    }

    pub struct File {
        content: Content,
        at: u64,
    }

    impl File {
        pub fn new(content: Content) -> File {
            File { content, at: 0 }
        }
    }

    impl Read for File {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            let left = self.content.size().saturating_sub(self.at);
            let n = (out.len() as u64).min(left) as usize;
            if n == 0 {
                return Ok(0);
            }
            let n = match &self.content {
                Content::Memory(b) => {
                    out[..n].copy_from_slice(&b[self.at as usize..][..n]);
                    n
                }
                // (a large part at once, past the remembered blocks)
                Content::Paged { path, read, .. } if n as u64 >= BLOCK => {
                    out[..n].copy_from_slice(&ask(path, *read, self.at, n)?);
                    n
                }
                Content::Paged { path, size, read } => {
                    let start = self.at / BLOCK * BLOCK;
                    let b = block(path, *size, *read, start)?;
                    let from = &b[(self.at - start) as usize..];
                    let n = n.min(from.len());
                    out[..n].copy_from_slice(&from[..n]);
                    n
                }
            };
            self.at += n as u64;
            Ok(n)
        }
    }

    impl Seek for File {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            let at = match to {
                SeekFrom::Start(n) => Some(n),
                SeekFrom::End(n) => self.content.size().checked_add_signed(n),
                SeekFrom::Current(n) => self.at.checked_add_signed(n),
            };
            self.at = at.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "seek before the start"))?;
            Ok(self.at)
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn byte(i: u64) -> u8 {
            (i.wrapping_mul(2_654_435_761) >> 13) as u8
        }

        #[test]
        fn a_paged_file_reads_as_one_in_memory() {
            const SIZE: u64 = 3 * BLOCK + 12_345;
            let read: Reader = |_, at, len| (at + len as u64 <= SIZE).then(|| (at..at + len as u64).map(byte).collect());
            let whole: Vec<u8> = (0..SIZE).map(byte).collect();
            let paged = Content::Paged { path: "/a.rfa".into(), size: SIZE, read };
            assert!(paged.whole().unwrap() == whole);
            let (mut a, mut b) = (File::new(paged), File::new(Content::Memory(Arc::new(whole))));
            // over the blocks' borders, longer than a block, and past the end
            for (at, len) in [(0, 8), (BLOCK - 3, 7), (BLOCK - 1, 2 * BLOCK as usize + 5), (SIZE - 4, 100), (SIZE, 1), (5, 0), (SIZE + 9, 3)] {
                let mut got = [Vec::new(), Vec::new()];
                for (f, got) in [&mut a, &mut b].into_iter().zip(&mut got) {
                    assert_eq!(f.seek(SeekFrom::Start(at)).unwrap(), at);
                    f.take(len as u64).read_to_end(got).unwrap();
                }
                assert!(got[0] == got[1], "{len} at {at}");
                assert_eq!(got[0].len() as u64, (len as u64).min(SIZE.saturating_sub(at)));
            }
            assert_eq!(a.seek(SeekFrom::End(-4)).unwrap(), SIZE - 4);
        }

        /// An archive opened (its head, its table) costs two small reads; one read through costs few, long ones.
        #[test]
        fn a_look_reads_little_and_a_reading_reads_ahead() {
            use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
            static ASKED: AtomicU64 = AtomicU64::new(0);
            static BYTES: AtomicU64 = AtomicU64::new(0);
            const SIZE: u64 = 40 * BLOCK + 77;
            let read: Reader = |_, at, len| {
                ASKED.fetch_add(1, Relaxed);
                BYTES.fetch_add(len as u64, Relaxed);
                (at + len as u64 <= SIZE).then(|| (at..at + len as u64).map(byte).collect())
            };
            let mut f = File::new(Content::Paged { path: "/look.rfa".into(), size: SIZE, read });
            let mut few = [0; 8];
            f.read_exact(&mut few).unwrap();
            f.seek(SeekFrom::Start(30 * BLOCK + 5)).unwrap();
            f.read_exact(&mut few).unwrap();
            assert_eq!((ASKED.load(Relaxed), BYTES.load(Relaxed)), (2, 2 * BLOCK));
            f.seek(SeekFrom::Start(0)).unwrap();
            let mut part = vec![0; 5000];
            for at in (0..SIZE).step_by(5000) {
                let n = part.len().min((SIZE - at) as usize);
                f.read_exact(&mut part[..n]).unwrap();
                assert!(part[..n].iter().enumerate().all(|(i, &b)| b == byte(at + i as u64)), "at {at}");
            }
            assert!(ASKED.load(Relaxed) <= 2 + 40 / AHEAD + 2, "{} reads", ASKED.load(Relaxed));
        }
    }
}

/// The browser build's files, which has no disk: one in memory ([`add`]), or one the page keeps and reads from
/// ([`add_paged`]).
#[cfg(target_arch = "wasm32")]
pub use imp::{add, add_paged, on_write};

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

/// Writes a whole file, with the folders it is in.
pub fn write(p: impl AsRef<Path>, bytes: Vec<u8>) -> io::Result<()> {
    imp::write(p.as_ref(), bytes)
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
        super::write(root.join("c/d/y.cfg"), b"1".to_vec()).unwrap();
        super::write(root.join("c/d/y.cfg"), b"22".to_vec()).unwrap();
        assert_eq!(super::read(root.join("c/d/y.cfg")).unwrap(), b"22");
        assert_eq!(super::read_dir(root.join("c/d")).unwrap(), vec![root.join("c/d/y.cfg")]);
        let _ = std::fs::remove_dir_all(root);
    }
}
