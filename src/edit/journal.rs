//! The journal undo reads (PhotoExif's record 0012, the library's record 0029): for each write, the
//! photo, its size and hash before and after, and its head, everything before the image data, as it
//! was and as written. Undo puts the old head back only if the photo is still as it was written,
//! which gives back the file as it was, byte for byte; redo the same the other way. Entries are kept
//! 30 days.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::files::write_durably;

/// How long an entry is kept.
pub const KEPT: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// The journal's folder, in the app's data.
#[derive(Clone, Debug)]
pub struct Journal {
    dir: PathBuf,
}

/// One side of a write: the whole file's size and BLAKE3 hash, and its head's length.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Side {
    pub size: u64,
    pub hash: String,
    pub head: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Entry {
    pub photo: PathBuf,
    /// When it was written, in seconds since 1970.
    pub written: u64,
    pub before: Side,
    pub after: Side,
}

pub(crate) fn hash(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

impl Journal {
    /// The journal in `dir`, made if it isn't there; entries older than 30 days are deleted.
    pub fn open(dir: PathBuf) -> std::io::Result<Journal> {
        std::fs::create_dir_all(&dir)?;
        let journal = Journal { dir };
        journal.clean(KEPT);
        Ok(journal)
    }

    /// Deletes the entries written more than `age` ago.
    pub fn clean(&self, age: Duration) {
        let Ok(list) = std::fs::read_dir(&self.dir) else { return };
        let now = SystemTime::now();
        for file in list.flatten() {
            let old = file.metadata().and_then(|m| m.modified()).is_ok_and(|t| now.duration_since(t).unwrap_or_default() > age);
            if old {
                let _ = std::fs::remove_file(file.path());
            }
        }
    }

    fn path(&self, ticket: &str, part: &str) -> Result<PathBuf, String> {
        // A ticket is ours: digits and a dash, never a path.
        if ticket.is_empty() || !ticket.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
            return Err("isn't one of PhotoMatch's edits".into());
        }
        Ok(self.dir.join(format!("{ticket}.{part}")))
    }

    /// Records a write about to be made; its ticket.
    pub(crate) fn record(&self, photo: &Path, old: &[u8], old_head: usize, new: &[u8], new_head: usize) -> Result<String, String> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let ticket = format!("{}-{}-{}", now.as_millis(), std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let entry = Entry {
            photo: photo.to_path_buf(),
            written: now.as_secs(),
            before: Side { size: old.len() as u64, hash: hash(old), head: old_head },
            after: Side { size: new.len() as u64, hash: hash(new), head: new_head },
        };
        let json = serde_json::to_vec_pretty(&entry).map_err(|e| e.to_string())?;
        let written = write_durably(&self.path(&ticket, "before")?, &old[..old_head])
            .and_then(|_| write_durably(&self.path(&ticket, "after")?, &new[..new_head]))
            .and_then(|_| write_durably(&self.path(&ticket, "json")?, &json));
        if let Err(e) = written {
            self.forget(&ticket);
            return Err(format!("its undo can't be kept, so it isn't written: {e}"));
        }
        Ok(ticket)
    }

    pub(crate) fn load(&self, ticket: &str) -> Result<(Entry, Vec<u8>, Vec<u8>), String> {
        let gone = |e: std::io::Error| format!("can't be undone: its record is gone ({e})");
        let entry: Entry = serde_json::from_slice(&std::fs::read(self.path(ticket, "json")?).map_err(gone)?).map_err(|e| e.to_string())?;
        let before = std::fs::read(self.path(ticket, "before")?).map_err(gone)?;
        let after = std::fs::read(self.path(ticket, "after")?).map_err(gone)?;
        Ok((entry, before, after))
    }

    /// Deletes an entry, as when its write didn't happen.
    pub(crate) fn forget(&self, ticket: &str) {
        for part in ["json", "before", "after"] {
            if let Ok(path) = self.path(ticket, part) {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}
