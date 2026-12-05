//! A photo replaced by a new file, whole or not at all (PhotoExif's record 0012, the library's record
//! 0029): the new one written beside it under a hidden name, on the disk, checked, then put in its
//! place keeping what the system knows of the old one. On a Mac, `copyfile` carries its permissions,
//! access lists and extended attributes (Finder's tags among them) and its creation date is set,
//! then `rename` replaces it in one step; on Windows, `ReplaceFileW` keeps its creation date,
//! access lists, attributes and named streams. The modification date is now's, so that other apps
//! see the change.

use std::io::Write;
use std::path::{Path, PathBuf};

/// The hidden file the new one is written to, its extension kept so that it opens as what it is;
/// a hidden name is never listed as a photo.
fn beside(photo: &Path, what: &str) -> PathBuf {
    let stem = photo.file_stem().unwrap_or_default().to_string_lossy();
    let ext = photo.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    photo.with_file_name(format!(".{stem}.photomatch-{what}{ext}"))
}

/// Writes `bytes` beside `photo`, runs `check` on the file written, then puts it in the photo's
/// place. An error leaves the photo as it was, and no file behind.
pub(crate) fn replace(photo: &Path, bytes: &[u8], check: impl FnOnce(&Path) -> Result<(), String>) -> Result<(), String> {
    let meta = std::fs::metadata(photo).map_err(|e| format!("can't be read: {e}"))?;
    if meta.permissions().readonly() || locked(&meta) {
        return Err("is locked or read-only".into());
    }
    let temp = beside(photo, "edit");
    let _ = std::fs::remove_file(&temp);
    let result = (|| {
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&temp).map_err(|e| format!("can't be written beside: {e}"))?;
        file.write_all(bytes).and_then(|_| file.sync_all()).map_err(|e| format!("can't be written beside: {e}"))?;
        drop(file);
        check(&temp)?;
        put_in_place(photo, &temp, &meta)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

#[cfg(target_os = "macos")]
fn locked(meta: &std::fs::Metadata) -> bool {
    use std::os::macos::fs::MetadataExt;
    // UF_IMMUTABLE, Finder's Locked.
    meta.st_flags() & 0x2 != 0
}

#[cfg(not(target_os = "macos"))]
fn locked(_meta: &std::fs::Metadata) -> bool {
    false
}

// macOS: the old file's permissions, access lists and extended attributes copied onto the new
// one, its creation date set, then `rename`, which replaces in one step.
#[cfg(target_os = "macos")]
fn put_in_place(photo: &Path, temp: &Path, meta: &std::fs::Metadata) -> Result<(), String> {
    use std::ffi::CString;
    use std::os::darwin::fs::FileTimesExt;
    use std::os::unix::ffi::OsStrExt;
    let c = |p: &Path| CString::new(p.as_os_str().as_bytes()).map_err(|e| e.to_string());
    let (from, to) = (c(photo)?, c(temp)?);
    // SAFETY: two NUL-terminated paths and no state, as copyfile(3) allows.
    if unsafe { libc::copyfile(from.as_ptr(), to.as_ptr(), std::ptr::null_mut(), libc::COPYFILE_METADATA) } != 0 {
        return Err(format!("its file details can't be kept: {}", std::io::Error::last_os_error()));
    }
    let now = std::time::SystemTime::now();
    let mut times = std::fs::FileTimes::new().set_modified(now).set_accessed(now);
    if let Ok(created) = meta.created() {
        times = times.set_created(created);
    }
    let file = std::fs::OpenOptions::new().write(true).open(temp).map_err(|e| e.to_string())?;
    file.set_times(times).and_then(|_| file.sync_all()).map_err(|e| format!("its dates can't be kept: {e}"))?;
    drop(file);
    std::fs::rename(temp, photo).map_err(|e| format!("can't be replaced: {e}"))
}

// Windows: `ReplaceFileW`, with a backup name, so that a failure leaves both files under names
// we know (Microsoft's page for it, read 2026-12-04).
#[cfg(windows)]
fn put_in_place(photo: &Path, temp: &Path, _meta: &std::fs::Metadata) -> Result<(), String> {
    use windows::Win32::Foundation::{ERROR_UNABLE_TO_MOVE_REPLACEMENT_2, ERROR_UNABLE_TO_REMOVE_REPLACED};
    use windows::Win32::Storage::FileSystem::{REPLACE_FILE_FLAGS, ReplaceFileW};
    use windows::core::HSTRING;
    let backup = beside(photo, "backup");
    let _ = std::fs::remove_file(&backup);
    let (to, from, kept) = (HSTRING::from(photo.as_os_str()), HSTRING::from(temp.as_os_str()), HSTRING::from(backup.as_os_str()));
    // SAFETY: three paths as HSTRINGs, no reserved pointers, as the function's page asks.
    match unsafe { ReplaceFileW(&to, &from, &kept, REPLACE_FILE_FLAGS(0), None, None) } {
        Ok(()) => {
            let _ = std::fs::remove_file(&backup);
            Ok(())
        }
        Err(e) => {
            // ERROR_UNABLE_TO_MOVE_REPLACEMENT_2: the photo is under the backup's name; put it back.
            if e.code() == ERROR_UNABLE_TO_MOVE_REPLACEMENT_2.to_hresult() && !photo.exists() {
                let _ = std::fs::rename(&backup, photo);
            } else if e.code() == ERROR_UNABLE_TO_REMOVE_REPLACED.to_hresult() {
                let _ = std::fs::remove_file(&backup);
            }
            Err(format!("can't be replaced: {}", e.message()))
        }
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn put_in_place(photo: &Path, temp: &Path, _meta: &std::fs::Metadata) -> Result<(), String> {
    std::fs::rename(temp, photo).map_err(|e| format!("can't be replaced: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_replaced_whole_or_left_as_it_was() {
        let dir = std::env::temp_dir().join(format!("photo-library-replace-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let photo = dir.join("DSC1.JPG");
        std::fs::write(&photo, b"old").unwrap();
        assert!(replace(&photo, b"new", |_| Err("refused".into())).is_err());
        assert_eq!(std::fs::read(&photo).unwrap(), b"old", "a failed check leaves it");
        replace(&photo, b"new", |p| if std::fs::read(p).unwrap() == b"new" { Ok(()) } else { Err("not written".into()) }).unwrap();
        assert_eq!(std::fs::read(&photo).unwrap(), b"new");
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left, ["DSC1.JPG"], "nothing left beside");
        let mut perms = std::fs::metadata(&photo).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&photo, perms.clone()).unwrap();
        assert!(replace(&photo, b"newer", |_| Ok(())).is_err(), "read-only is refused");
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        std::fs::set_permissions(&photo, perms).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }
}
