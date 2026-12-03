//! Bytes from a file, or from a part of one, read where a reader asks for them: a RAW file can be
//! hundreds of megabytes, and its details sit in a few places in it.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

/// No more than this is read at once; a field or a block that claims more is only summarised.
pub(crate) const MAX_READ: usize = 64 << 20;

/// Somewhere bytes are read from, by their offset.
pub(crate) trait Source {
    /// How many bytes there are.
    fn len(&self) -> u64;
    /// `len` bytes from `offset`; an error if they reach past the end, or if there are too many.
    fn read_at(&mut self, offset: u64, len: usize) -> io::Result<Vec<u8>>;
}

/// An error unless `len` bytes from `offset` lie within `total`, and aren't too many.
fn check(offset: u64, len: usize, total: u64) -> io::Result<()> {
    if len > MAX_READ || offset.checked_add(len as u64).is_none_or(|end| end > total) {
        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "outside the file"));
    }
    Ok(())
}

/// A file on disk, read only.
pub(crate) struct FileSource {
    file: File,
    len: u64,
}

impl FileSource {
    pub(crate) fn open(path: &Path) -> io::Result<Self> {
        let file = File::open(path)?;
        let len = file.metadata()?.len();
        Ok(Self { file, len })
    }
}

impl Source for FileSource {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&mut self, offset: u64, len: usize) -> io::Result<Vec<u8>> {
        check(offset, len, self.len)?;
        self.file.seek(SeekFrom::Start(offset))?;
        let mut bytes = vec![0; len];
        self.file.read_exact(&mut bytes)?;
        Ok(bytes)
    }
}

/// Bytes already read, such as a JPEG's EXIF segment.
pub(crate) struct SliceSource<'a>(pub &'a [u8]);

impl Source for SliceSource<'_> {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }

    fn read_at(&mut self, offset: u64, len: usize) -> io::Result<Vec<u8>> {
        check(offset, len, self.len())?;
        let start = offset as usize;
        Ok(self.0[start..start + len].to_vec())
    }
}

/// A part of another source: its offset 0 is `start` there, and it holds `len` bytes.
pub(crate) struct Window<'a> {
    pub inner: &'a mut dyn Source,
    pub start: u64,
    pub len: u64,
}

impl Source for Window<'_> {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&mut self, offset: u64, len: usize) -> io::Result<Vec<u8>> {
        check(offset, len, self.len)?;
        self.inner.read_at(self.start + offset, len)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_read_past_the_end() {
        let bytes = [1, 2, 3, 4];
        let mut source = SliceSource(&bytes);
        assert_eq!(source.read_at(1, 3).unwrap(), [2, 3, 4]);
        assert!(source.read_at(2, 3).is_err());
        assert!(source.read_at(u64::MAX, 1).is_err());
        let mut window = Window { inner: &mut source, start: 1, len: 2 };
        assert_eq!(window.read_at(0, 2).unwrap(), [2, 3]);
        assert!(window.read_at(1, 2).is_err());
    }
}
