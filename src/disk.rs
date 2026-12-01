//! The version a buffer or replacement preview was based on.
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Stamp {
    target: PathBuf,
    len: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
}

#[derive(Clone, Debug)]
pub(crate) struct Version {
    pub(crate) stamp: Stamp,
    pub(crate) hash: String,
}

impl Version {
    pub(crate) fn same_contents(&self, other: &Self) -> bool {
        self.stamp.target == other.stamp.target && self.hash == other.hash
    }

    pub(crate) fn target(&self) -> &Path {
        &self.stamp.target
    }
}

pub(crate) fn stamp(path: &Path) -> io::Result<Option<Stamp>> {
    match fs::symlink_metadata(path) {
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    }
    // A dangling symlink is an error, not an absent destination.
    let target = fs::canonicalize(path)?;
    let metadata = fs::metadata(&target)?;
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    Ok(Some(Stamp {
        target,
        len: metadata.len(),
        modified: metadata.modified().ok(),
        #[cfg(unix)]
        identity: (
            metadata.dev(),
            metadata.ino(),
            metadata.ctime(),
            metadata.ctime_nsec(),
        ),
    }))
}

pub(crate) fn read(path: &Path) -> io::Result<(Option<Version>, Vec<u8>)> {
    let Some(before) = stamp(path)? else {
        return Ok((None, Vec::new()));
    };
    let bytes = fs::read(&before.target)?;
    if stamp(path)?.as_ref() != Some(&before) {
        return Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "file changed while reading",
        ));
    }
    Ok((
        Some(Version {
            stamp: before,
            hash: super::simple_hash(&bytes),
        }),
        bytes,
    ))
}

pub(crate) fn same(a: Option<&Version>, b: Option<&Version>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.same_contents(b),
        (None, None) => true,
        _ => false,
    }
}

pub(crate) fn validate(path: &Path, expected: Option<&Version>) -> io::Result<()> {
    if stamp(path)?.as_ref() != expected.map(|v| &v.stamp) {
        return Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "file changed before write",
        ));
    }
    Ok(())
}

pub(crate) fn is_text(bytes: &[u8]) -> bool {
    !bytes.contains(&0) && std::str::from_utf8(bytes).is_ok()
}
