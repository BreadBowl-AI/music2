//! Where the engine reads the files a render plays (PLAT-3, RENDER-30): from the disk, as the app
//! does, or from bytes its caller gave, as the web does, which has no files (the web engine note,
//! `docs/designs/live/web-engine.md`, track `runtime-web`). Every file a render reads goes through
//! here: each package's `m2pkg.toml`, module and listing ([`crate::PackageSet::with_files`]), the
//! song's assets (a clip's file, read in place as it plays; a Sampler's samples, decoded whole) and
//! the package files its kernels read ([`crate::audio::Cache`]).
//!
//! [`Files`] are the bytes, by the paths the song's data and its packages name: a render that was
//! given them reads those alone, never the disk, and a path not among them is a file that isn't
//! there. Each is hashed once, as it is given: what the hash cache's stamp is for a file on disk.

use std::collections::BTreeMap;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use m2_song::Sha;

/// Files given as bytes, by path: what a render reads instead of the disk.
#[derive(Clone, Debug, Default)]
pub struct Files {
    by_path: BTreeMap<PathBuf, Given>,
}

/// One file's bytes, and their SHA-256.
#[derive(Clone, Debug)]
struct Given {
    bytes: Arc<[u8]>,
    sha: Sha,
}

impl Files {
    pub fn new() -> Files {
        Files::default()
    }

    /// The file at `path` holds `bytes`, replacing any it held.
    pub fn insert(&mut self, path: impl Into<PathBuf>, bytes: impl Into<Arc<[u8]>>) {
        let bytes = bytes.into();
        let sha = Sha::of(&bytes);
        self.by_path.insert(path.into(), Given { bytes, sha });
    }

    /// The bytes of the file at `path`, when it was given.
    pub fn get(&self, path: &Path) -> Option<&[u8]> {
        self.by_path.get(path).map(|g| &*g.bytes)
    }

    /// Every file, by path, in path order.
    pub fn iter(&self) -> impl Iterator<Item = (&Path, &[u8])> {
        self.by_path.iter().map(|(p, g)| (p.as_path(), &*g.bytes))
    }

    /// How many files it holds.
    pub fn len(&self) -> usize {
        self.by_path.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_path.is_empty()
    }

    fn given(&self, path: &Path) -> io::Result<&Given> {
        self.by_path
            .get(path)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("{} isn't among the files given", path.display())))
    }
}

/// How the engine reads files: from the disk, or from the bytes given alone.
#[derive(Clone, Debug, Default)]
pub(crate) enum Reads {
    #[default]
    Disk,
    Given(Arc<Files>),
}

impl Reads {
    /// The whole file at `path`.
    pub(crate) fn read(&self, path: &Path) -> io::Result<Arc<[u8]>> {
        match self {
            Reads::Disk => std::fs::read(path).map(Arc::from),
            Reads::Given(f) => Ok(f.given(path)?.bytes.clone()),
        }
    }

    /// The file at `path` as text: refused, as a file on the disk is, when it isn't UTF-8.
    pub(crate) fn read_to_string(&self, path: &Path) -> io::Result<String> {
        match self {
            Reads::Disk => std::fs::read_to_string(path),
            Reads::Given(f) => String::from_utf8(f.given(path)?.bytes.to_vec())
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "stream did not contain valid UTF-8")),
        }
    }

    /// The SHA-256 of the file at `path`: on the disk the hash cache's, a stamp lookup when it is
    /// unchanged; given, the hash of its bytes, worked out once.
    pub(crate) fn hash(&self, path: &Path) -> io::Result<Sha> {
        match self {
            Reads::Disk => m2_song::HashCache::global().hash(path),
            Reads::Given(f) => Ok(f.given(path)?.sha),
        }
    }

    /// The bytes of the file at `path` when they were given; none when it is read from the disk.
    pub(crate) fn bytes(&self, path: &Path) -> Option<io::Result<Arc<[u8]>>> {
        match self {
            Reads::Disk => None,
            Reads::Given(f) => Some(f.given(path).map(|g| g.bytes.clone())),
        }
    }

    /// The file at `path`, open to be read in place.
    pub(crate) fn open(&self, path: &Path) -> io::Result<Opened> {
        match self {
            Reads::Disk => File::open(path).map(Opened::File),
            Reads::Given(f) => Ok(Opened::Bytes(f.given(path)?.bytes.clone())),
        }
    }
}

/// A file open to be read in place (RENDER-30): on the disk, read with `m2_os::fs::read_at` and
/// never mapped; or given, its bytes, copied from. The same reads give the same bytes either way.
#[derive(Debug)]
pub(crate) enum Opened {
    File(File),
    Bytes(Arc<[u8]>),
}

impl Opened {
    /// Up to `buf.len()` bytes from `offset`: how many it read, 0 at the end.
    pub(crate) fn read_at(&self, buf: &mut [u8], offset: u64) -> io::Result<usize> {
        match self {
            Opened::File(f) => m2_os::fs::read_at(f, buf, offset),
            Opened::Bytes(b) => Ok(copy_at(b, buf, offset)),
        }
    }

    /// `buf.len()` bytes from `offset`, read in pieces of `piece` from a file: fewer only at its
    /// end. How many it read.
    pub(crate) fn read_full_at(&self, buf: &mut [u8], offset: u64, piece: usize) -> io::Result<usize> {
        match self {
            Opened::File(f) => m2_os::fs::read_full_at(f, buf, offset, piece),
            Opened::Bytes(b) => Ok(copy_at(b, buf, offset)),
        }
    }

    /// Its length in bytes.
    pub(crate) fn len(&self) -> io::Result<u64> {
        match self {
            Opened::File(f) => Ok(f.metadata()?.len()),
            Opened::Bytes(b) => Ok(b.len() as u64),
        }
    }
}

/// Copy what `bytes` hold from `offset` into `buf`, as much as fits: how many.
fn copy_at(bytes: &[u8], buf: &mut [u8], offset: u64) -> usize {
    let from = usize::try_from(offset).map_or(bytes.len(), |o| o.min(bytes.len()));
    let n = buf.len().min(bytes.len() - from);
    buf[..n].copy_from_slice(&bytes[from..from + n]);
    n
}
