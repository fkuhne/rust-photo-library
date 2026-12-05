//! The writer on copies of the sample JPEGs (record 0029), with ExifTool reading each result as a
//! second opinion where it's installed, as on the planning Mac: only the times asked change, the
//! image data stays byte for byte, and undo gives the file back as it was. Without the samples, in
//! `~/Pictures/photomatch-samples` or `PHOTO_SAMPLES`, these tests pass without checking anything,
//! and say so.

use super::*;
use std::path::PathBuf;
use std::process::Command;

fn samples() -> Option<PathBuf> {
    let dir = std::env::var_os("PHOTO_SAMPLES").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Pictures/photomatch-samples")))?;
    dir.is_dir().then_some(dir)
}

fn jpegs(dir: &Path) -> Vec<PathBuf> {
    let mut list: Vec<PathBuf> = ["image-files", "raw-jpeg-pair"]
        .iter()
        .flat_map(|sub| std::fs::read_dir(dir.join(sub)).into_iter().flatten().flatten().map(|e| e.path()))
        .filter(|p| is_jpeg(p))
        .collect();
    list.sort();
    list
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("photo-library-edit-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// ExifTool's reading of a file, every group and duplicate, as tag → value; none if it isn't installed.
fn exiftool(path: &Path) -> Option<BTreeMap<String, Json>> {
    let out = Command::new("exiftool").args(["-j", "-G1", "-a", "-s", "-n"]).arg(path).output().ok()?;
    let list: Vec<BTreeMap<String, Json>> = serde_json::from_slice(&out.stdout).ok()?;
    list.into_iter().next()
}

/// What a shift of a JPEG may change, as ExifTool names it: the times asked, their zones, the
/// file's own dates and size, the composite values worked out from the times, and the IPTC digest.
fn may_change(tag: &str) -> bool {
    let name = tag.rsplit(':').next().unwrap_or(tag);
    tag.starts_with("System:") || tag.starts_with("Composite:") || tag == "File:CurrentIPTCDigest" || tag == "Photoshop:IPTCDigest"
        || ["DateTimeOriginal", "CreateDate", "DateTimeDigitized", "DateCreated", "TimeCreated", "DigitalCreationDate", "DigitalCreationTime", "OffsetTimeOriginal", "OffsetTimeDigitized"].contains(&name)
}

#[test]
fn every_sample_jpeg_shifted_changes_only_its_times_and_undoes_byte_for_byte() {
    let Some(dir) = samples() else {
        eprintln!("no samples: the writer's sample checks skipped");
        return;
    };
    let work = scratch("samples");
    let journal = Journal::open(work.join("journal")).unwrap();
    let mut shifted = 0;
    for sample in jpegs(&dir) {
        let photo = work.join(sample.file_name().unwrap());
        std::fs::copy(&sample, &photo).unwrap();
        let original = std::fs::read(&photo).unwrap();
        let was_read = metadata::read(&photo).unwrap();
        let had_time = was_read.fields.iter().any(|f| f.name == "DateTimeOriginal" && f.group == "ExifIFD");
        let tool_before = exiftool(&photo);
        let result = shift_jpeg_time(&photo, 90, Some("+05:30"), &journal);
        let Ok(written) = result else {
            assert!(!had_time, "{}: {:?}", sample.display(), result.err());
            assert_eq!(std::fs::read(&photo).unwrap(), original, "{}: left as it was", sample.display());
            continue;
        };
        shifted += 1;
        let after = std::fs::read(&photo).unwrap();
        let (a, b) = (jpeg::parse(&original).unwrap(), jpeg::parse(&after).unwrap());
        assert_eq!(a.tail, b.tail, "{}: the image data", sample.display());
        let dto = |d: &metadata::Details| d.fields.iter().find(|f| f.group == "ExifIFD" && f.name == "DateTimeOriginal").and_then(|f| f.value.as_str().map(str::to_string));
        let (t0, t1) = (dto(&was_read).unwrap(), dto(&metadata::read(&photo).unwrap()).unwrap());
        assert_eq!(time::exif(&t0, 90).unwrap(), t1, "{}", sample.display());
        assert!(written.changes.iter().any(|c| c.name == "OffsetTimeOriginal" && c.after == "+05:30"), "{}: the zone", sample.display());

        if let (Some(before), Some(now)) = (tool_before, exiftool(&photo)) {
            for key in before.keys().chain(now.keys()) {
                // A Multi-Picture image's start, as ExifTool counts it from the file's beginning:
                // moved by what the segments before it grew, and a JPEG still starts there.
                if key.ends_with(":MPImageStart") {
                    let (was, is) = (before[key].as_u64().unwrap(), now[key].as_u64().unwrap());
                    if was == 0 {
                        assert_eq!(is, 0, "{}: {key}, the main image itself", sample.display());
                        continue;
                    }
                    assert_eq!(is as i64 - was as i64, after.len() as i64 - original.len() as i64, "{}: {key}", sample.display());
                    assert_eq!(&after[is as usize..is as usize + 2], [0xFF, 0xD8], "{}: {key} points at a JPEG", sample.display());
                    continue;
                }
                if !may_change(key) {
                    assert_eq!(before.get(key), now.get(key), "{}: ExifTool reads {key} changed", sample.display());
                }
            }
            assert_eq!(now.get("ExifIFD:OffsetTimeOriginal").and_then(|v| v.as_str()), Some("+05:30"), "{}", sample.display());
            assert!(!now.contains_key("ExifTool:Warning") || before.contains_key("ExifTool:Warning"), "{}: ExifTool warns {:?}", sample.display(), now.get("ExifTool:Warning"));
            if let Some(digest) = before.get("Photoshop:IPTCDigest").filter(|d| Some(*d) == before.get("File:CurrentIPTCDigest")) {
                assert_eq!(now.get("Photoshop:IPTCDigest"), now.get("File:CurrentIPTCDigest"), "{}: the IPTC digest, {digest} before, follows", sample.display());
            }
        }

        undo(&photo, &written.ticket, &journal).unwrap();
        assert_eq!(std::fs::read(&photo).unwrap(), original, "{}: undone byte for byte", sample.display());
        redo(&photo, &written.ticket, &journal).unwrap();
        assert_eq!(std::fs::read(&photo).unwrap(), after, "{}: redone", sample.display());
        std::fs::write(&photo, b"changed by another app").unwrap();
        assert!(undo(&photo, &written.ticket, &journal).is_err(), "{}: a photo changed since is left", sample.display());
    }
    assert!(shifted >= 6, "{shifted} shifted");
    std::fs::remove_dir_all(work).unwrap();
}

#[test]
fn a_jpeg_with_no_time_is_left_and_says_so() {
    let work = scratch("no-time");
    let journal = Journal::open(work.join("journal")).unwrap();
    let photo = work.join("plain.jpg");
    let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xDB, 0x00, 0x03, 0x01];
    bytes.extend_from_slice(&[0xFF, 0xDA, 0x00, 0x02, 0x11, 0xFF, 0xD9]);
    std::fs::write(&photo, &bytes).unwrap();
    let err = shift_jpeg_time(&photo, 60, None, &journal).unwrap_err();
    assert!(err.to_string().contains("no capture time"), "{err}");
    assert_eq!(std::fs::read(&photo).unwrap(), bytes);
    assert_eq!(std::fs::read_dir(work.join("journal")).unwrap().count(), 0, "nothing kept for undo");
    std::fs::remove_dir_all(work).unwrap();
}

/// On a Mac, a JPEG written keeps its Finder tag, an extended attribute, and its creation date.
#[cfg(target_os = "macos")]
#[test]
fn a_written_jpeg_keeps_its_finder_tags_and_creation_date() {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let Some(dir) = samples() else { return };
    let Some(sample) = jpegs(&dir).into_iter().find(|p| p.ends_with("Fujifilm-X-A3.jpg")) else { return };
    let work = scratch("finder");
    let journal = Journal::open(work.join("journal")).unwrap();
    let photo = work.join("tagged.jpg");
    std::fs::copy(&sample, &photo).unwrap();
    let (path, name) = (CString::new(photo.as_os_str().as_bytes()).unwrap(), CString::new("com.apple.metadata:_kMDItemUserTags").unwrap());
    let tags = b"bplist00\xa1\x01UGreen\n2\x08\x0a\x00\x00\x00\x00\x00\x00\x01\x01\x00\x00\x00\x00\x00\x00\x00\x02\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x10";
    // SAFETY: NUL-terminated names and a buffer of the length given, as setxattr(2) asks.
    assert_eq!(unsafe { libc::setxattr(path.as_ptr(), name.as_ptr(), tags.as_ptr().cast(), tags.len(), 0, 0) }, 0);
    let created = std::fs::metadata(&photo).unwrap().created().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    shift_jpeg_time(&photo, 60, None, &journal).unwrap();
    let mut buffer = vec![0u8; 256];
    // SAFETY: as above, into a buffer of its length.
    let read = unsafe { libc::getxattr(path.as_ptr(), name.as_ptr(), buffer.as_mut_ptr().cast(), buffer.len(), 0, 0) };
    assert_eq!(read, tags.len() as isize, "the Finder tag kept");
    assert_eq!(&buffer[..tags.len()], tags);
    let meta = std::fs::metadata(&photo).unwrap();
    assert_eq!(meta.created().unwrap(), created, "the creation date kept");
    assert!(meta.modified().unwrap() > created, "the modification date now's");
    std::fs::remove_dir_all(work).unwrap();
}
