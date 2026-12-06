//! The journal undo reads (PhotoExif's record 0012, the library's records 0029 and 0033): for each
//! write, the photo, its size and hash before and after, the stretches both share, the image data
//! among them, and every other byte of each, as it was and as written. A JPEG shares everything
//! after its head; a DNG what lies between the details changed near its start and those added at
//! its end; a HEIC whose details grew shares its image data a little further on. Undo puts the old
//! bytes back around what's shared only if the photo is still as it was written, which gives back
//! the file as it was, byte for byte; redo the same the other way. Entries are kept 30 days.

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

/// One side of a write: the whole file's size and BLAKE3 hash; and, in entries written before the
/// library's record 0033, its head's length, all that wasn't shared.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Side {
    pub size: u64,
    pub hash: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub head: usize,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// A stretch the file shares before and after a write: where it starts in each, and its length.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Shared {
    pub before: u64,
    pub after: u64,
    pub len: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Entry {
    pub photo: PathBuf,
    /// When it was written, in seconds since 1970.
    pub written: u64,
    pub before: Side,
    pub after: Side,
    /// In order, apart; empty in entries written before record 0033, which share all after the head.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shared: Vec<Shared>,
}

/// How finely the stretches shared are found: a stretch is whole blocks of this size alike.
const BLOCK: usize = 4096;

/// The stretches `old` and `new` share within each window, `(start in old, start in new, length)`,
/// as whole blocks alike, run together; the rest of each is kept in the journal.
pub(crate) fn shared(old: &[u8], new: &[u8], windows: &[(usize, usize, usize)]) -> Vec<Shared> {
    let mut list: Vec<Shared> = Vec::new();
    for &(o, n, len) in windows {
        let len = len.min(old.len().saturating_sub(o)).min(new.len().saturating_sub(n));
        let mut at = 0;
        while at + BLOCK <= len {
            if old[o + at..o + at + BLOCK] == new[n + at..n + at + BLOCK] {
                match list.last_mut() {
                    Some(s) if s.before + s.len == (o + at) as u64 && s.after + s.len == (n + at) as u64 => s.len += BLOCK as u64,
                    _ => list.push(Shared { before: (o + at) as u64, after: (n + at) as u64, len: BLOCK as u64 }),
                }
            }
            at += BLOCK;
        }
        // The window's last bytes, short of a block, shared too where alike: a JPEG's image ends there.
        if at < len && old[o + at..o + len] == new[n + at..n + len] {
            match list.last_mut() {
                Some(s) if s.before + s.len == (o + at) as u64 && s.after + s.len == (n + at) as u64 => s.len += (len - at) as u64,
                _ => list.push(Shared { before: (o + at) as u64, after: (n + at) as u64, len: (len - at) as u64 }),
            }
        }
    }
    list
}

/// The bytes of a side not shared, in order.
fn apart(bytes: &[u8], shared: &[Shared], side: impl Fn(&Shared) -> u64) -> Vec<u8> {
    let mut out = Vec::new();
    let mut at = 0;
    for s in shared {
        let start = side(s) as usize;
        out.extend_from_slice(&bytes[at..start]);
        at = start + s.len as usize;
    }
    out.extend_from_slice(&bytes[at..]);
    out
}

/// A side rebuilt from its bytes apart and the other side's bytes, `from`, where they're shared.
pub(crate) fn rebuild(apart: &[u8], from: &[u8], shared: &[Shared], to_side: impl Fn(&Shared) -> u64, from_side: impl Fn(&Shared) -> u64) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(from.len() + apart.len());
    let (mut at, mut used) = (0usize, 0usize);
    for s in shared {
        let start = to_side(s) as usize;
        let take = start.checked_sub(at)?;
        out.extend_from_slice(apart.get(used..used + take)?);
        used += take;
        let f = from_side(s) as usize;
        out.extend_from_slice(from.get(f..f + s.len as usize)?);
        at = start + s.len as usize;
    }
    out.extend_from_slice(apart.get(used..)?);
    Some(out)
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

    /// Records a write about to be made, what the two share found within `windows`, each
    /// `(start in old, start in new, length)`; its ticket.
    pub(crate) fn record(&self, photo: &Path, old: &[u8], new: &[u8], windows: &[(usize, usize, usize)]) -> Result<String, String> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let ticket = format!("{}-{}-{}", now.as_millis(), std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let shared = shared(old, new, windows);
        let entry = Entry {
            photo: photo.to_path_buf(),
            written: now.as_secs(),
            before: Side { size: old.len() as u64, hash: hash(old), head: 0 },
            after: Side { size: new.len() as u64, hash: hash(new), head: 0 },
            shared: shared.clone(),
        };
        let json = serde_json::to_vec_pretty(&entry).map_err(|e| e.to_string())?;
        let written = write_durably(&self.path(&ticket, "before")?, &apart(old, &shared, |s| s.before))
            .and_then(|_| write_durably(&self.path(&ticket, "after")?, &apart(new, &shared, |s| s.after)))
            .and_then(|_| write_durably(&self.path(&ticket, "json")?, &json));
        if let Err(e) = written {
            self.forget(&ticket);
            return Err(format!("its undo can't be kept, so it isn't written: {e}"));
        }
        Ok(ticket)
    }

    pub(crate) fn load(&self, ticket: &str) -> Result<(Entry, Vec<u8>, Vec<u8>), String> {
        let gone = |e: std::io::Error| format!("can't be undone: its record is gone ({e})");
        let mut entry: Entry = serde_json::from_slice(&std::fs::read(self.path(ticket, "json")?).map_err(gone)?).map_err(|e| e.to_string())?;
        if entry.shared.is_empty() && entry.before.head > 0 {
            // Written before record 0033: everything after the head is shared.
            let len = entry.before.size - entry.before.head as u64;
            entry.shared = vec![Shared { before: entry.before.head as u64, after: entry.after.head as u64, len }];
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A file whose middle stays where it was while its start changes and its end grows, as a DNG's
    /// does; then one whose middle moves along, as a HEIC's: each side rebuilt from the other.
    #[test]
    fn each_side_comes_back_from_the_other_and_its_bytes_apart() {
        let middle: Vec<u8> = (0..5 * BLOCK + 123).map(|i| (i * 7 % 251) as u8).collect();
        let old = [b"head one".to_vec(), middle.clone(), b"end".to_vec()].concat();
        let mut new = old.clone();
        new[0..4].copy_from_slice(b"HEAD");
        new.extend_from_slice(b" and more at the end");
        let s = shared(&old, &new, &[(0, 0, old.len())]);
        assert!(s.iter().map(|s| s.len).sum::<u64>() >= 4 * BLOCK as u64, "the middle shared: {s:?}");
        let (old_apart, new_apart) = (apart(&old, &s, |s| s.before), apart(&new, &s, |s| s.after));
        assert!(old_apart.len() < 2 * BLOCK && new_apart.len() < 2 * BLOCK);
        assert_eq!(rebuild(&old_apart, &new, &s, |s| s.before, |s| s.after).unwrap(), old);
        assert_eq!(rebuild(&new_apart, &old, &s, |s| s.after, |s| s.before).unwrap(), new);

        let moved = [b"a longer head, eleven more".to_vec(), middle.clone(), b"end".to_vec()].concat();
        let s = shared(&old, &moved, &[(8, 26, middle.len() + 3)]);
        assert_eq!(s, vec![Shared { before: 8, after: 26, len: (middle.len() + 3) as u64 }], "the middle and its end, shared where they moved");
        assert_eq!(rebuild(&apart(&old, &s, |s| s.before), &moved, &s, |s| s.before, |s| s.after).unwrap(), old);
        assert_eq!(rebuild(&apart(&moved, &s, |s| s.after), &old, &s, |s| s.after, |s| s.before).unwrap(), moved);
    }
}
