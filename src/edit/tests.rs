//! The writer on copies of the sample JPEGs (record 0029), with ExifTool reading each result as a
//! second opinion where it's installed, as on the planning Mac: only the times asked change, the
//! image data stays byte for byte, and undo gives the file back as it was. Without the samples, in
//! `~/Pictures/photomatch-samples` or `PHOTO_SAMPLES`, these tests pass without checking anything,
//! and say so.

use super::*;
use crate::camera::Camera;
use std::path::PathBuf;
use std::process::Command;

/// The shift the tests make: 1 h 30 min 15 s, so that every form moves by seconds too.
const SHIFT: Seconds = Seconds(90 * 60 + 15);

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
        let result = shift_time(&photo, SHIFT, Some("+05:30"), &journal);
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
        assert_eq!(time::exif(&t0, SHIFT).unwrap(), t1, "{}", sample.display());
        assert!(written.changes.iter().any(|c| c.name == "OffsetTimeOriginal" && c.after.as_deref() == Some("+05:30")), "{}: the zone", sample.display());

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

/// What setting a JPEG's position may change, as ExifTool names it: its GPS details, the file's
/// own dates and size, and the composite values worked out from them.
fn may_change_place(tag: &str) -> bool {
    tag.starts_with("System:") || tag.starts_with("Composite:") || tag.starts_with("GPS:") || tag.starts_with("XMP-exif:GPS")
}

/// Degrees from ExifTool's `-n` reading of a GPS coordinate, signed by its reference.
fn signed(tool: &BTreeMap<String, Json>, key: &str, reference: &str) -> Option<f64> {
    let v = tool.get(key)?.as_f64()?;
    Some(if matches!(tool.get(reference).and_then(|r| r.as_str()), Some("S" | "W")) { -v.abs() } else { v })
}

#[test]
fn every_sample_jpeg_placed_changes_only_its_position_and_undoes_byte_for_byte() {
    let Some(dir) = samples() else {
        eprintln!("no samples: the writer's sample checks skipped");
        return;
    };
    let work = scratch("place");
    let journal = Journal::open(work.join("journal")).unwrap();
    let at = Position::new(-23.550520, -46.633309).unwrap();
    let mut placed = 0;
    for sample in jpegs(&dir) {
        let photo = work.join(sample.file_name().unwrap());
        std::fs::copy(&sample, &photo).unwrap();
        let original = std::fs::read(&photo).unwrap();
        let tool_before = exiftool(&photo);
        let written = set_position(&photo, at, &journal).unwrap_or_else(|e| panic!("{}: {e}", sample.display()));
        placed += 1;
        let after = std::fs::read(&photo).unwrap();
        assert_eq!(jpeg::parse(&original).unwrap().tail, jpeg::parse(&after).unwrap().tail, "{}: the image data", sample.display());
        let read = crate::photo::PhotoReader::read(&crate::image_file::ImageFileReader, &photo, crate::photo::Want::AtLeast(64)).unwrap();
        let p = read.info.position.unwrap_or_else(|| panic!("{}: a position read", sample.display()));
        assert!((p.latitude - at.latitude).abs() < 1e-6 && (p.longitude - at.longitude).abs() < 1e-6, "{}: {p:?}", sample.display());
        assert!(written.changes.iter().any(|c| c.name == "GPSAltitude" && c.after.is_none()) == tool_before.as_ref().is_some_and(|t| t.contains_key("GPS:GPSAltitude")), "{}: the altitude removed where there was one", sample.display());

        if let (Some(before), Some(now)) = (tool_before, exiftool(&photo)) {
            for key in before.keys().chain(now.keys()) {
                if key.ends_with(":MPImageStart") {
                    let (was, is) = (before[key].as_u64().unwrap(), now[key].as_u64().unwrap());
                    if was != 0 {
                        assert_eq!(is as i64 - was as i64, after.len() as i64 - original.len() as i64, "{}: {key}", sample.display());
                        assert_eq!(&after[is as usize..is as usize + 2], [0xFF, 0xD8], "{}: {key} points at a JPEG", sample.display());
                    }
                    continue;
                }
                if !may_change_place(key) {
                    assert_eq!(before.get(key), now.get(key), "{}: ExifTool reads {key} changed", sample.display());
                }
            }
            for kept in ["GPS:GPSImgDirection", "GPS:GPSDateStamp", "GPS:GPSTimeStamp", "GPS:GPSSpeed"] {
                assert_eq!(before.get(kept), now.get(kept), "{}: {kept} kept", sample.display());
            }
            let (lat, lon) = (signed(&now, "GPS:GPSLatitude", "GPS:GPSLatitudeRef").unwrap(), signed(&now, "GPS:GPSLongitude", "GPS:GPSLongitudeRef").unwrap());
            assert!((lat - at.latitude).abs() < 1e-6 && (lon - at.longitude).abs() < 1e-6, "{}: ExifTool reads {lat}, {lon}", sample.display());
            assert!(!now.contains_key("GPS:GPSAltitude") && !now.contains_key("XMP-exif:GPSAltitude"), "{}: no altitude", sample.display());
            if before.contains_key("XMP-exif:GPSLatitude") {
                assert!((now["XMP-exif:GPSLatitude"].as_f64().unwrap() - at.latitude).abs() < 1e-6, "{}: XMP's latitude", sample.display());
            }
            assert!(!now.contains_key("ExifTool:Warning") || before.contains_key("ExifTool:Warning"), "{}: ExifTool warns {:?}", sample.display(), now.get("ExifTool:Warning"));
        }

        undo(&photo, &written.ticket, &journal).unwrap();
        assert_eq!(std::fs::read(&photo).unwrap(), original, "{}: undone byte for byte", sample.display());
        redo(&photo, &written.ticket, &journal).unwrap();
        assert_eq!(std::fs::read(&photo).unwrap(), after, "{}: redone", sample.display());
    }
    assert!(placed >= 8, "{placed} placed");
    std::fs::remove_dir_all(work).unwrap();
}

/// A JPEG with no EXIF at all, as ExifTool's `-all=` leaves one: an EXIF block made for its
/// position, after its JFIF segment, and nothing else changed.
#[test]
fn a_jpeg_with_no_exif_gets_one_for_its_position() {
    let Some(dir) = samples() else { return };
    let Some(sample) = jpegs(&dir).into_iter().find(|p| p.ends_with("Canon-EOS-400D.jpg")) else { return };
    let work = scratch("no-exif");
    let journal = Journal::open(work.join("journal")).unwrap();
    let photo = work.join("bare.jpg");
    let stripped = Command::new("exiftool").args(["-q", "-all=", "-o"]).arg(&photo).arg(&sample).status();
    if !stripped.is_ok_and(|s| s.success()) {
        eprintln!("no ExifTool: the bare JPEG check skipped");
        return;
    }
    let original = std::fs::read(&photo).unwrap();
    assert!(jpeg::parse(&original).unwrap().exif().is_none(), "no EXIF to start with");
    let at = Position::new(51.5007, -0.1246).unwrap();
    let written = set_position(&photo, at, &journal).unwrap();
    let after = jpeg::parse(&std::fs::read(&photo).unwrap()).unwrap();
    let exif = after.exif().unwrap();
    assert!(after.segments[..exif].iter().all(|s| s.marker == 0xE0), "after the JFIF segment");
    let now = exiftool(&photo).unwrap();
    assert!((signed(&now, "GPS:GPSLatitude", "GPS:GPSLatitudeRef").unwrap() - 51.5007).abs() < 1e-6);
    assert!((signed(&now, "GPS:GPSLongitude", "GPS:GPSLongitudeRef").unwrap() + 0.1246).abs() < 1e-6);
    assert_eq!(now.get("GPS:GPSVersionID").and_then(|v| v.as_str()), Some("2 3 0 0"));
    assert!(!now.contains_key("ExifTool:Warning"), "{:?}", now.get("ExifTool:Warning"));
    undo(&photo, &written.ticket, &journal).unwrap();
    assert_eq!(std::fs::read(&photo).unwrap(), original);
    std::fs::remove_dir_all(work).unwrap();
}

/// Each text's copies, as ExifTool names them: Dublin Core's, EXIF's own, IPTC's, Windows' and
/// EXIF 3.0's, and XMP's TIFF copy.
fn copies_of(text: Text) -> &'static [&'static str] {
    match text {
        Text::Title => &["XMP-dc:Title", "IPTC:ObjectName", "IFD0:XPTitle", "ExifIFD:ImageTitle"],
        Text::Caption => &["XMP-dc:Description", "IFD0:ImageDescription", "IPTC:Caption-Abstract", "XMP-tiff:ImageDescription"],
        Text::Author => &["XMP-dc:Creator", "IFD0:Artist", "IPTC:By-line", "IFD0:XPAuthor", "XMP-tiff:Artist"],
        Text::Copyright => &["XMP-dc:Rights", "IFD0:Copyright", "IPTC:CopyrightNotice", "XMP-tiff:Copyright"],
    }
}

/// What writing a text may change, as ExifTool names it: its copies, the file's own dates and size,
/// the composite values, the IPTC digest and character set, and what a block made brings.
fn may_change_text(text: Text, tag: &str, before: &BTreeMap<String, Json>) -> bool {
    copies_of(text).contains(&tag)
        || tag.starts_with("System:")
        || tag.starts_with("Composite:")
        || ["File:CurrentIPTCDigest", "Photoshop:IPTCDigest", "IPTC:CodedCharacterSet", "IPTC:EnvelopeRecordVersion"].contains(&tag)
        || (tag == "XMP-x:XMPToolkit" && !before.keys().any(|k| k.starts_with("XMP-")))
        || (tag == "File:ExifByteOrder" && !before.contains_key(tag))
}

/// ExifTool's value as one text: a list's items apart by ", ".
fn tool_text(value: &Json) -> String {
    match value {
        Json::Array(items) => items.iter().map(tool_text).collect::<Vec<_>>().join(", "),
        Json::String(s) => s.clone(),
        other => other.to_string(),
    }
}

#[test]
fn every_sample_jpeg_takes_each_text_changes_only_its_copies_and_undoes_byte_for_byte() {
    let Some(dir) = samples() else {
        eprintln!("no samples: the writer's sample checks skipped");
        return;
    };
    let work = scratch("texts");
    let journal = Journal::open(work.join("journal")).unwrap();
    let values = [
        (Text::Title, "Elétrico 28 — Alfama, Lisboa"),
        (Text::Caption, "O elétrico sobe à Graça.\nLine two & <more>"),
        (Text::Author, "Ana Gonçalves de Albuquerque e Castro"),
        (Text::Copyright, "© 2026 Ana Gonçalves"),
    ];
    let mut written_count = 0;
    for sample in jpegs(&dir) {
        for (text, value) in values {
            let photo = work.join(sample.file_name().unwrap());
            std::fs::copy(&sample, &photo).unwrap();
            let original = std::fs::read(&photo).unwrap();
            let tool_before = exiftool(&photo);
            let written = set_text(&photo, text, Some(value), &journal).unwrap_or_else(|e| panic!("{} {text:?}: {e}", sample.display())).expect("a change");
            written_count += 1;
            let after = std::fs::read(&photo).unwrap();
            assert_eq!(jpeg::parse(&original).unwrap().tail, jpeg::parse(&after).unwrap().tail, "{}: the image data", sample.display());

            if let (Some(before), Some(now)) = (tool_before, exiftool(&photo)) {
                let at = format!("{} {text:?}", sample.display());
                for key in before.keys().chain(now.keys()) {
                    if key.ends_with(":MPImageStart") {
                        let (was, is) = (before[key].as_u64().unwrap(), now[key].as_u64().unwrap());
                        if was != 0 {
                            assert_eq!(is as i64 - was as i64, after.len() as i64 - original.len() as i64, "{at}: {key}");
                            assert_eq!(&after[is as usize..is as usize + 2], [0xFF, 0xD8], "{at}: {key} points at a JPEG");
                        }
                        continue;
                    }
                    if !may_change_text(text, key, &before) {
                        assert_eq!(before.get(key), now.get(key), "{at}: ExifTool reads {key} changed");
                    }
                }
                let dc = copies_of(text)[0];
                assert_eq!(now.get(dc).map(tool_text).as_deref(), Some(value), "{at}: {dc}");
                for key in copies_of(text).iter().skip(1) {
                    let Some(read) = now.get(*key).map(tool_text) else {
                        assert!(!before.contains_key(*key) || key.starts_with("IPTC:"), "{at}: {key} lost");
                        continue;
                    };
                    let wanted = if key.starts_with("IPTC:") { texts::cut(value, text.copies().iptc.2).trim_end() } else { value };
                    assert_eq!(read, wanted, "{at}: {key}");
                }
                if text != Text::Title {
                    assert!(now.contains_key(copies_of(text)[1]), "{at}: EXIF's own copy made");
                }
                let iptc = copies_of(text).iter().find(|k| k.starts_with("IPTC:")).unwrap();
                if before.keys().any(|k| k.starts_with("IPTC:")) && !now.contains_key(*iptc) {
                    // Only where the block's text is in an encoding it doesn't name, as the RX10's.
                    assert!(before.get("IPTC:CodedCharacterSet").is_none(), "{at}: IPTC's copy removed in a UTF-8 block");
                }
                assert!(!now.contains_key("ExifTool:Warning") || before.contains_key("ExifTool:Warning"), "{at}: ExifTool warns {:?}", now.get("ExifTool:Warning"));
                if let Some(digest) = before.get("Photoshop:IPTCDigest").filter(|d| Some(*d) == before.get("File:CurrentIPTCDigest")) {
                    assert_eq!(now.get("Photoshop:IPTCDigest"), now.get("File:CurrentIPTCDigest"), "{at}: the IPTC digest, {digest} before, follows");
                }
            }
            // The library's own reader agrees, and a second write of the same value changes nothing.
            assert!(set_text(&photo, text, Some(value), &journal).unwrap().is_none(), "{}: nothing more to write", sample.display());

            undo(&photo, &written.ticket, &journal).unwrap();
            assert_eq!(std::fs::read(&photo).unwrap(), original, "{} {text:?}: undone byte for byte", sample.display());
            redo(&photo, &written.ticket, &journal).unwrap();
            assert_eq!(std::fs::read(&photo).unwrap(), after, "{} {text:?}: redone", sample.display());
        }
    }
    assert!(written_count >= 36, "{written_count} written");
    std::fs::remove_dir_all(work).unwrap();
}

/// A text removed: every copy, XMP's, EXIF's, IPTC's and Windows', on Sony's JPEG that holds the
/// author and copyright in all three; nothing written where there's nothing to remove.
#[test]
fn a_text_removed_goes_from_every_copy() {
    let Some(dir) = samples() else { return };
    let Some(sample) = jpegs(&dir).into_iter().find(|p| p.ends_with("Sony-ILCE-7M3.jpg")) else { return };
    let work = scratch("texts-removed");
    let journal = Journal::open(work.join("journal")).unwrap();
    let photo = work.join("sony.jpg");
    std::fs::copy(&sample, &photo).unwrap();
    let original = std::fs::read(&photo).unwrap();
    for text in [Text::Author, Text::Copyright] {
        let written = set_text(&photo, text, Some("  "), &journal).unwrap().expect("copies removed");
        assert!(written.changes.iter().all(|c| c.after.is_none()), "{:?}", written.changes);
        assert!(written.changes.len() >= 3, "{text:?}: {:?}", written.changes);
        if let Some(now) = exiftool(&photo) {
            for key in copies_of(text) {
                assert!(!now.contains_key(*key), "{text:?}: {key} still there");
            }
            assert!(!now.contains_key("ExifTool:Warning"), "{:?}", now.get("ExifTool:Warning"));
        }
    }
    assert!(set_text(&photo, Text::Title, None, &journal).unwrap().is_none(), "no title to remove");
    assert_ne!(std::fs::read(&photo).unwrap(), original);
    std::fs::remove_dir_all(work).unwrap();
}

/// IPTC whose text is Latin-1, as ExifTool writes it when no character set is named: a caption
/// that isn't ASCII can't be written beside the author's "Gonçalves", so its old copy goes; one in
/// ASCII is written; the author's own, replaced whole, is written in UTF-8, the block marked so.
#[test]
fn iptc_in_another_encoding_is_left_readable() {
    let Some(dir) = samples() else { return };
    let Some(sample) = jpegs(&dir).into_iter().find(|p| p.ends_with("Canon-EOS-400D.jpg")) else { return };
    let work = scratch("latin");
    let journal = Journal::open(work.join("journal")).unwrap();
    let photo = work.join("latin.jpg");
    let made = Command::new("exiftool").args(["-q", "-IPTC:By-line=Gonçalves", "-IPTC:Caption-Abstract=Old caption", "-o"]).arg(&photo).arg(&sample).status();
    if !made.is_ok_and(|s| s.success()) {
        eprintln!("no ExifTool: the Latin-1 check skipped");
        return;
    }
    let tool = |p: &Path| exiftool(p).unwrap();
    assert_eq!(tool(&photo).get("IPTC:By-line").and_then(|v| v.as_str()), Some("Gonçalves"), "ExifTool reads its own Latin-1");
    assert!(tool(&photo).get("IPTC:CodedCharacterSet").is_none());
    // ExifTool leaves the sample's digest, which didn't match, and so warns; nothing more after.
    let warned = tool(&photo).get("ExifTool:Warning").cloned();

    let written = set_text(&photo, Text::Caption, Some("Café"), &journal).unwrap().unwrap();
    assert!(written.changes.iter().any(|c| c.name == "Caption-Abstract" && c.after.is_none()), "{:?}", written.changes);
    let now = tool(&photo);
    assert_eq!(now.get("IPTC:By-line").and_then(|v| v.as_str()), Some("Gonçalves"), "the author untouched");
    assert!(now.get("IPTC:Caption-Abstract").is_none());
    assert_eq!(now.get("XMP-dc:Description").and_then(|v| v.as_str()), Some("Café"));
    assert_eq!(now.get("IFD0:ImageDescription").and_then(|v| v.as_str()), Some("Café"));

    set_text(&photo, Text::Caption, Some("Plain"), &journal).unwrap().unwrap();
    assert_eq!(tool(&photo).get("IPTC:Caption-Abstract").and_then(|v| v.as_str()), Some("Plain"));

    set_text(&photo, Text::Author, Some("Ana Gonçalves"), &journal).unwrap().unwrap();
    let now = tool(&photo);
    assert_eq!(now.get("IPTC:CodedCharacterSet").and_then(|v| v.as_str()), Some("\u{1b}%G"), "UTF-8, as ExifTool's -n gives it");
    assert_eq!(now.get("IPTC:By-line").and_then(|v| v.as_str()), Some("Ana Gonçalves"));
    assert_eq!(now.get("IPTC:Caption-Abstract").and_then(|v| v.as_str()), Some("Plain"));
    assert_eq!(now.get("ExifTool:Warning").cloned(), warned, "no new warning");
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
    let err = shift_time(&photo, Seconds::from_minutes(60), None, &journal).unwrap_err();
    assert!(err.to_string().contains("no capture time"), "{err}");
    assert_eq!(std::fs::read(&photo).unwrap(), bytes);
    assert_eq!(std::fs::read_dir(work.join("journal")).unwrap().count(), 0, "nothing kept for undo");
    std::fs::remove_dir_all(work).unwrap();
}

/// What setting a time may change, as ExifTool names it: what a shift may, and the fraction of a
/// second of the old time taken.
fn may_change_set(tag: &str) -> bool {
    may_change(tag) || tag.ends_with(":SubSecTimeOriginal")
}

/// The time Set Time's tests give, and how ExifTool reads it.
const SET_AT: &str = "2021-06-15 09:30:00";
const SET_READ: &str = "2021:06:15 09:30:00";

/// ExifTool's text for a tag, as `-n` gives a date.
fn tool_str<'a>(tool: &'a BTreeMap<String, Json>, key: &str) -> Option<&'a str> {
    tool.get(key).and_then(|v| v.as_str())
}

/// After Set Time with `+01:00`, as ExifTool reads the file: the time taken in each copy the file
/// held, the zone with it, and a time digitized the file held kept as it was.
fn set_reads(before: &BTreeMap<String, Json>, after: &BTreeMap<String, Json>, at: &str) {
    assert_eq!(tool_str(after, "ExifIFD:DateTimeOriginal"), Some(SET_READ), "{at}");
    assert_eq!(tool_str(after, "ExifIFD:OffsetTimeOriginal"), Some("+01:00"), "{at}");
    assert!(!after.contains_key("ExifIFD:SubSecTimeOriginal"), "{at}: the old fraction of a second");
    if before.contains_key("IFD0:DateTimeOriginal") {
        assert_eq!(tool_str(after, "IFD0:DateTimeOriginal"), Some(SET_READ), "{at}: IFD0's copy");
    }
    match tool_str(before, "ExifIFD:CreateDate") {
        Some(was) => assert_eq!(tool_str(after, "ExifIFD:CreateDate"), Some(was), "{at}: the time digitized kept"),
        None if !before.contains_key("XMP-xmp:CreateDate") => assert_eq!(tool_str(after, "ExifIFD:CreateDate"), Some(SET_READ), "{at}: the time digitized made"),
        None => {}
    }
    for key in ["XMP-photoshop:DateCreated", "XMP-exif:DateTimeOriginal"] {
        if before.contains_key(key) {
            assert_eq!(tool_str(after, key), Some("2021:06:15 09:30:00+01:00"), "{at}: {key}");
        }
    }
    if before.contains_key("IPTC:DateCreated") {
        assert_eq!(tool_str(after, "IPTC:DateCreated"), Some("2021:06:15"), "{at}: IPTC's date");
        assert_eq!(tool_str(after, "IPTC:TimeCreated"), Some("09:30:00+01:00"), "{at}: IPTC's time");
    }
}

#[test]
fn every_sample_jpeg_given_a_time_changes_only_its_times_and_undoes_byte_for_byte() {
    let Some(dir) = samples() else {
        eprintln!("no samples: the writer's sample checks skipped");
        return;
    };
    let work = scratch("set");
    let journal = Journal::open(work.join("journal")).unwrap();
    let mut set = 0;
    for sample in jpegs(&dir) {
        let photo = work.join(sample.file_name().unwrap());
        std::fs::copy(&sample, &photo).unwrap();
        let original = std::fs::read(&photo).unwrap();
        let tool_before = exiftool(&photo);
        let written = set_time(&photo, SET_AT, Some("+01:00"), &journal).unwrap_or_else(|e| panic!("{}: {e:?}", sample.display())).expect("a time to write");
        set += 1;
        let after = std::fs::read(&photo).unwrap();
        assert_eq!(jpeg::parse(&original).unwrap().tail, jpeg::parse(&after).unwrap().tail, "{}: the image data", sample.display());
        let read = metadata::read(&photo).unwrap();
        assert!(read.fields.iter().any(|f| f.group == "ExifIFD" && f.name == "DateTimeOriginal" && f.value.as_str() == Some(SET_READ)), "{}: the library reads it", sample.display());
        assert!(set_time(&photo, SET_AT, Some("+01:00"), &journal).unwrap().is_none(), "{}: the same time again writes nothing", sample.display());
        assert_eq!(std::fs::read(&photo).unwrap(), after, "{}: left as it was", sample.display());
        if let (Some(before), Some(now)) = (tool_before, exiftool(&photo)) {
            for key in before.keys().chain(now.keys()) {
                if key.ends_with(":MPImageStart") {
                    let (was, is) = (before[key].as_u64().unwrap(), now[key].as_u64().unwrap());
                    if was != 0 {
                        assert_eq!(&after[is as usize..is as usize + 2], [0xFF, 0xD8], "{}: {key} points at a JPEG", sample.display());
                    }
                    continue;
                }
                if !may_change_set(key) {
                    assert_eq!(before.get(key), now.get(key), "{}: ExifTool reads {key} changed", sample.display());
                }
            }
            set_reads(&before, &now, &sample.display().to_string());
            assert!(!now.contains_key("ExifTool:Warning") || before.contains_key("ExifTool:Warning"), "{}: ExifTool warns {:?}", sample.display(), now.get("ExifTool:Warning"));
            if before.get("Photoshop:IPTCDigest").is_some_and(|d| Some(d) == before.get("File:CurrentIPTCDigest")) {
                assert_eq!(now.get("Photoshop:IPTCDigest"), now.get("File:CurrentIPTCDigest"), "{}: the IPTC digest follows", sample.display());
            }
        }
        undo(&photo, &written.ticket, &journal).unwrap();
        assert_eq!(std::fs::read(&photo).unwrap(), original, "{}: undone byte for byte", sample.display());
        redo(&photo, &written.ticket, &journal).unwrap();
        assert_eq!(std::fs::read(&photo).unwrap(), after, "{}: redone", sample.display());
    }
    assert!(set >= 8, "{set} given a time");
    std::fs::remove_dir_all(work).unwrap();
}

/// A JPEG with no EXIF at all, as a download often is: an EXIF block made, after its JFIF segment,
/// with the time taken and the time digitized, and nothing else changed.
#[test]
fn a_jpeg_with_no_exif_gets_its_time_taken_and_digitized() {
    let Some(dir) = samples() else { return };
    let Some(sample) = jpegs(&dir).into_iter().find(|p| p.ends_with("Canon-EOS-400D.jpg")) else { return };
    let work = scratch("set-bare");
    let journal = Journal::open(work.join("journal")).unwrap();
    let photo = work.join("bare.jpg");
    let stripped = Command::new("exiftool").args(["-q", "-all=", "-o"]).arg(&photo).arg(&sample).status();
    if !stripped.is_ok_and(|s| s.success()) {
        eprintln!("no ExifTool: the bare JPEG check skipped");
        return;
    }
    let original = std::fs::read(&photo).unwrap();
    assert!(jpeg::parse(&original).unwrap().exif().is_none(), "no EXIF to start with");
    let before = exiftool(&photo).unwrap();
    let written = set_time(&photo, SET_AT, None, &journal).unwrap().unwrap();
    let after = jpeg::parse(&std::fs::read(&photo).unwrap()).unwrap();
    let exif = after.exif().unwrap();
    assert!(after.segments[..exif].iter().all(|s| s.marker == 0xE0), "after the JFIF segment");
    let now = exiftool(&photo).unwrap();
    assert_eq!(tool_str(&now, "ExifIFD:DateTimeOriginal"), Some(SET_READ));
    assert_eq!(tool_str(&now, "ExifIFD:CreateDate"), Some(SET_READ));
    assert!(!now.contains_key("ExifIFD:OffsetTimeOriginal"), "no zone asked");
    for key in before.keys().chain(now.keys()) {
        if !may_change_set(key) && key != "File:ExifByteOrder" {
            assert_eq!(before.get(key), now.get(key), "ExifTool reads {key} changed");
        }
    }
    assert!(!now.contains_key("ExifTool:Warning"), "{:?}", now.get("ExifTool:Warning"));
    undo(&photo, &written.ticket, &journal).unwrap();
    assert_eq!(std::fs::read(&photo).unwrap(), original);
    std::fs::remove_dir_all(work).unwrap();
}

#[test]
fn a_time_that_isn_t_one_is_refused_and_nothing_written() {
    let work = scratch("set-refused");
    let journal = Journal::open(work.join("journal")).unwrap();
    let photo = work.join("plain.jpg");
    let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xDB, 0x00, 0x03, 0x01];
    bytes.extend_from_slice(&[0xFF, 0xDA, 0x00, 0x02, 0x11, 0xFF, 0xD9]);
    std::fs::write(&photo, &bytes).unwrap();
    for (at, zone) in [("2021-02-30 10:00:00", None), ("2021-06-15", None), ("2021-06-15 25:00:00", None), (SET_AT, Some("+5:30"))] {
        assert!(set_time(&photo, at, zone, &journal).is_err(), "{at} {zone:?}");
    }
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
    shift_time(&photo, Seconds::from_minutes(60), None, &journal).unwrap();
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

/// What removing a location may change, as ExifTool names it: every location tag, DJI's position
/// among them but not its drone's flight, the file's own dates and size, the composite values
/// worked out from them, and the IPTC digest.
fn may_change_location(tag: &str) -> bool {
    let name = tag.rsplit(':').next().unwrap_or(tag);
    let dji = ["GpsLatitude", "GpsLongitude", "GpsLongtitude", "Latitude", "Longitude", "AbsoluteAltitude"];
    tag.starts_with("System:") || tag.starts_with("Composite:") || tag.starts_with("GPS:") || tag.starts_with("XMP-exif:GPS") || tag.starts_with("XMP-iptcExt:Location") || (tag.starts_with("XMP-drone-dji:") && dji.iter().any(|d| d.eq_ignore_ascii_case(name)))
        || tag == "File:CurrentIPTCDigest" || tag == "Photoshop:IPTCDigest"
        || ["City", "Sub-location", "Province-State", "Country-PrimaryLocationCode", "Country-PrimaryLocationName", "ContentLocationCode", "ContentLocationName", "State", "Country", "Location", "CountryCode"].contains(&name)
}

/// Every location tag ExifTool reads in a file, by its key.
fn location_tags(tool: &BTreeMap<String, Json>) -> Vec<String> {
    tool.keys().filter(|k| may_change_location(k) && !k.starts_with("System:") && !k.starts_with("Composite:") && !k.contains("IPTCDigest")).cloned().collect()
}

/// Each sample JPEG given a location in every form ExifTool writes, the position and its kin in
/// EXIF and XMP, the place's name in IPTC and XMP, a structure among them: removed, ExifTool reads
/// none and every other tag the same; the old position's bytes and the names are nowhere in the
/// file; the image data stays; undo gives the file back byte for byte (record 0032).
#[test]
fn every_sample_jpeg_s_location_is_removed_whole_and_undone_byte_for_byte() {
    let Some(dir) = samples() else {
        eprintln!("no samples: the writer's sample checks skipped");
        return;
    };
    let work = scratch("location");
    let journal = Journal::open(work.join("journal")).unwrap();
    let mut removed = 0;
    for sample in jpegs(&dir) {
        let photo = work.join(sample.file_name().unwrap());
        let given = Command::new("exiftool")
            .args(["-q", "-q", "-m", "-o"])
            .arg(&photo)
            .args(["-GPSLatitude=38.722300", "-GPSLatitudeRef=N", "-GPSLongitude=9.139400", "-GPSLongitudeRef=W", "-GPSAltitude=87.5", "-GPSAltitudeRef=0", "-GPSImgDirection=123.25", "-GPSDateStamp=2019:01:02"])
            .args(["-XMP-exif:GPSLatitude=38.722300", "-XMP-exif:GPSLongitude=-9.139400"])
            .args(["-IPTC:City=Lisboa", "-IPTC:Sub-location=Alfama", "-IPTC:Province-State=Lisboa", "-IPTC:Country-PrimaryLocationCode=PRT", "-IPTC:Country-PrimaryLocationName=Portugal"])
            .args(["-XMP-photoshop:City=Lisboa", "-XMP-photoshop:Country=Portugal", "-XMP-iptcCore:Location=Alfama", "-XMP-iptcExt:LocationShownCity=Lisboa"])
            .arg(&sample)
            .status();
        if !given.is_ok_and(|s| s.success()) {
            eprintln!("no ExifTool: the location checks skipped");
            std::fs::remove_dir_all(&work).unwrap();
            return;
        }
        let original = std::fs::read(&photo).unwrap();
        let before = exiftool(&photo).unwrap();
        assert!(location_tags(&before).len() >= 15, "{}: a location in every form: {:?}", sample.display(), location_tags(&before));
        // The latitude as EXIF holds it, three rationals, in either byte order.
        let rationals: [(u32, u32); 3] = [(38, 1), (43, 1), (2_028, 100)];
        let exif_latitude = |little: bool| -> Vec<u8> { rationals.iter().flat_map(|&(n, d)| if little { [n.to_le_bytes(), d.to_le_bytes()].concat() } else { [n.to_be_bytes(), d.to_be_bytes()].concat() }).collect() };
        let found = |bytes: &[u8], needle: &[u8]| bytes.windows(needle.len()).any(|w| w == needle);
        let had_latitude = found(&original, &exif_latitude(true)) || found(&original, &exif_latitude(false));

        let written = remove_location(&photo, &journal).unwrap_or_else(|e| panic!("{}: {e}", sample.display())).unwrap_or_else(|| panic!("{}: nothing removed", sample.display()));
        removed += 1;
        let after = std::fs::read(&photo).unwrap();
        assert_eq!(jpeg::parse(&original).unwrap().tail, jpeg::parse(&after).unwrap().tail, "{}: the image data", sample.display());
        assert!(written.changes.iter().all(|c| c.after.is_none()), "{}: only removals", sample.display());
        for needle in [&b"Lisboa"[..], b"Alfama", b"Portugal", b"PRT", b"GPSLatitude", b"38.7223", b"38,43"] {
            assert!(!found(&after, needle), "{}: {} still in the file", sample.display(), String::from_utf8_lossy(needle));
        }
        if had_latitude {
            assert!(!found(&after, &exif_latitude(true)) && !found(&after, &exif_latitude(false)), "{}: EXIF's latitude still in the file", sample.display());
        }
        let read = crate::photo::PhotoReader::read(&crate::image_file::ImageFileReader, &photo, crate::photo::Want::AtLeast(64)).unwrap();
        assert_eq!(read.info.position, None, "{}: no position read", sample.display());

        let now = exiftool(&photo).unwrap();
        assert_eq!(location_tags(&now), Vec::<String>::new(), "{}: ExifTool reads a location", sample.display());
        for key in before.keys().chain(now.keys()) {
            if key.ends_with(":MPImageStart") {
                let (was, is) = (before[key].as_u64().unwrap(), now[key].as_u64().unwrap());
                if was != 0 {
                    assert_eq!(is as i64 - was as i64, after.len() as i64 - original.len() as i64, "{}: {key}", sample.display());
                }
                continue;
            }
            // A warning may go, as ExifTool's own IPTC digest, stale once it added the names,
            // matches again once they're gone; a new one may not (below).
            if !may_change_location(key) && key != "ExifTool:Warning" {
                assert_eq!(before.get(key), now.get(key), "{}: ExifTool reads {key} changed", sample.display());
            }
        }
        assert!(!now.contains_key("ExifTool:Warning") || before.get("ExifTool:Warning") == now.get("ExifTool:Warning"), "{}: ExifTool warns {:?}", sample.display(), now.get("ExifTool:Warning"));
        assert!(remove_location(&photo, &journal).unwrap().is_none(), "{}: nothing left to remove", sample.display());

        undo(&photo, &written.ticket, &journal).unwrap();
        assert_eq!(std::fs::read(&photo).unwrap(), original, "{}: undone byte for byte", sample.display());
        redo(&photo, &written.ticket, &journal).unwrap();
        assert_eq!(std::fs::read(&photo).unwrap(), after, "{}: redone", sample.display());
    }
    assert!(removed >= 8, "{removed} removed");
    std::fs::remove_dir_all(work).unwrap();
}

/// A JPEG with no location, or a GPS directory holding only its version, is left as it is.
#[test]
fn a_jpeg_with_no_location_is_left_as_it_is() {
    let Some(dir) = samples() else { return };
    let work = scratch("no-location");
    let journal = Journal::open(work.join("journal")).unwrap();
    let mut checked = 0;
    for sample in jpegs(&dir) {
        let photo = work.join(sample.file_name().unwrap());
        std::fs::copy(&sample, &photo).unwrap();
        let read = crate::photo::PhotoReader::read(&crate::image_file::ImageFileReader, &photo, crate::photo::Want::AtLeast(64)).unwrap();
        if read.info.position.is_some() {
            continue;
        }
        let original = std::fs::read(&photo).unwrap();
        let tool = exiftool(&photo);
        if tool.as_ref().is_some_and(|t| !location_tags(t).iter().all(|k| k == "GPS:GPSVersionID")) {
            continue;
        }
        assert!(remove_location(&photo, &journal).unwrap().is_none(), "{}", sample.display());
        assert_eq!(std::fs::read(&photo).unwrap(), original, "{}: untouched", sample.display());
        checked += 1;
    }
    assert!(checked >= 4, "{checked} checked");
    std::fs::remove_dir_all(work).unwrap();
}

/// ExifTool's names for the dates of a photo's making that removing a time takes out (record
/// 0044), by group and name.
fn is_date_of_making(tag: &str) -> bool {
    let (group, name) = tag.split_once(':').unwrap_or(("", tag));
    match group {
        "IFD0" | "IFD1" | "ExifIFD" => ["ModifyDate", "DateTimeOriginal", "CreateDate", "OffsetTime", "OffsetTimeOriginal", "OffsetTimeDigitized", "SubSecTime", "SubSecTimeOriginal", "SubSecTimeDigitized"].contains(&name),
        "GPS" => ["GPSDateStamp", "GPSTimeStamp"].contains(&name),
        "XMP-xmp" => ["CreateDate", "ModifyDate", "MetadataDate"].contains(&name),
        "XMP-exif" => ["DateTimeOriginal", "DateTimeDigitized", "GPSTimeStamp", "GPSDateTime"].contains(&name),
        "XMP-photoshop" => name == "DateCreated",
        "XMP-tiff" => name == "DateTime",
        "IPTC" => ["DateCreated", "TimeCreated", "DigitalCreationDate", "DigitalCreationTime"].contains(&name),
        _ => false,
    }
}

/// What removing a time may change, as ExifTool names it: the dates of the photo's making, the
/// file's own dates and size, the composite values worked out from them, and the IPTC digest.
fn may_change_dates(tag: &str) -> bool {
    is_date_of_making(tag) || tag.starts_with("System:") || tag.starts_with("Composite:") || tag == "File:CurrentIPTCDigest" || tag == "Photoshop:IPTCDigest"
}

/// The dates of a photo's making ExifTool reads in a file, by their keys.
fn date_tags(tool: &BTreeMap<String, Json>) -> Vec<String> {
    tool.keys().filter(|k| is_date_of_making(k)).cloned().collect()
}

/// Each sample JPEG given a date of its making in every form ExifTool writes, EXIF's with its zones
/// and fractions, GPS's stamps, XMP's and IPTC's: removed, ExifTool reads none and every other tag
/// the same, the date's text nowhere in the file, the library reading no time; the image data
/// stays; undo gives the file back byte for byte (record 0044).
#[test]
fn every_sample_jpeg_s_time_is_removed_whole_and_undone_byte_for_byte() {
    let Some(dir) = samples() else {
        eprintln!("no samples: the writer's sample checks skipped");
        return;
    };
    let work = scratch("untime");
    let journal = Journal::open(work.join("journal")).unwrap();
    let mut removed = 0;
    for sample in jpegs(&dir) {
        let photo = work.join(sample.file_name().unwrap());
        let given = Command::new("exiftool")
            .args(["-q", "-q", "-m", "-o"])
            .arg(&photo)
            .args(["-AllDates=1987:03:04 05:06:07", "-OffsetTime*=+01:00", "-SubSecTime*=25", "-GPSDateStamp=1987:03:04", "-GPSTimeStamp=04:06:07"])
            .args(["-XMP-xmp:CreateDate=1987:03:04 05:06:07+01:00", "-XMP-xmp:ModifyDate=1987:03:04 05:06:07+01:00", "-XMP-xmp:MetadataDate=1987:03:04 05:06:07+01:00", "-XMP-tiff:DateTime=1987:03:04 05:06:07+01:00"])
            .args(["-XMP-exif:DateTimeOriginal=1987:03:04 05:06:07+01:00", "-XMP-exif:DateTimeDigitized=1987:03:04 05:06:07+01:00", "-XMP-exif:GPSDateTime=1987:03:04 04:06:07Z", "-XMP-photoshop:DateCreated=1987:03:04 05:06:07+01:00"])
            .args(["-IPTC:DateCreated=1987:03:04", "-IPTC:TimeCreated=05:06:07+01:00", "-IPTC:DigitalCreationDate=1987:03:04", "-IPTC:DigitalCreationTime=05:06:07+01:00"])
            .arg(&sample)
            .status();
        if !given.is_ok_and(|s| s.success()) {
            eprintln!("no ExifTool: the time removal checks skipped");
            std::fs::remove_dir_all(&work).unwrap();
            return;
        }
        let original = std::fs::read(&photo).unwrap();
        let before = exiftool(&photo).unwrap();
        assert!(date_tags(&before).len() >= 20, "{}: a date in every form: {:?}", sample.display(), date_tags(&before));

        let written = remove_time(&photo, &journal).unwrap_or_else(|e| panic!("{}: {e}", sample.display())).unwrap_or_else(|| panic!("{}: nothing removed", sample.display()));
        removed += 1;
        let after = std::fs::read(&photo).unwrap();
        assert_eq!(jpeg::parse(&original).unwrap().tail, jpeg::parse(&after).unwrap().tail, "{}: the image data", sample.display());
        assert!(written.changes.iter().all(|c| c.after.is_none()), "{}: only removals", sample.display());
        let found = |bytes: &[u8], needle: &[u8]| bytes.windows(needle.len()).any(|w| w == needle);
        for needle in [&b"1987:03:04"[..], b"1987-03-04", b"19870304"] {
            assert!(!found(&after, needle), "{}: {} still in the file", sample.display(), String::from_utf8_lossy(needle));
        }
        let read = crate::photo::PhotoReader::read(&crate::image_file::ImageFileReader, &photo, crate::photo::Want::AtLeast(64)).unwrap();
        assert_eq!(read.info.captured_at, None, "{}: no time read", sample.display());

        let now = exiftool(&photo).unwrap();
        assert_eq!(date_tags(&now), Vec::<String>::new(), "{}: ExifTool reads a date", sample.display());
        for key in before.keys().chain(now.keys()) {
            if key.ends_with(":MPImageStart") {
                let (was, is) = (before[key].as_u64().unwrap(), now[key].as_u64().unwrap());
                if was != 0 {
                    assert_eq!(&after[is as usize..is as usize + 2], [0xFF, 0xD8], "{}: {key} points at a JPEG", sample.display());
                }
                continue;
            }
            if !may_change_dates(key) && key != "ExifTool:Warning" {
                assert_eq!(before.get(key), now.get(key), "{}: ExifTool reads {key} changed", sample.display());
            }
        }
        assert!(!now.contains_key("ExifTool:Warning") || before.get("ExifTool:Warning") == now.get("ExifTool:Warning"), "{}: ExifTool warns {:?}", sample.display(), now.get("ExifTool:Warning"));
        assert!(remove_time(&photo, &journal).unwrap().is_none(), "{}: nothing left to remove", sample.display());

        undo(&photo, &written.ticket, &journal).unwrap();
        assert_eq!(std::fs::read(&photo).unwrap(), original, "{}: undone byte for byte", sample.display());
        redo(&photo, &written.ticket, &journal).unwrap();
        assert_eq!(std::fs::read(&photo).unwrap(), after, "{}: redone", sample.display());
    }
    assert!(removed >= 8, "{removed} removed");
    std::fs::remove_dir_all(work).unwrap();
}

/// Each sample JPEG as the camera or the phone wrote it, its own dates removed: ExifTool reads none
/// of them, IFD1's among them where a Sony keeps one, and every other tag the same.
#[test]
fn every_sample_jpeg_s_own_dates_are_removed() {
    let Some(dir) = samples() else { return };
    let work = scratch("untime-own");
    let journal = Journal::open(work.join("journal")).unwrap();
    let mut removed = 0;
    for sample in jpegs(&dir) {
        let photo = work.join(sample.file_name().unwrap());
        std::fs::copy(&sample, &photo).unwrap();
        let Some(before) = exiftool(&photo) else { return };
        let written = remove_time(&photo, &journal).unwrap_or_else(|e| panic!("{}: {e}", sample.display()));
        let now = exiftool(&photo).unwrap();
        assert_eq!(date_tags(&now), Vec::<String>::new(), "{}: ExifTool reads a date", sample.display());
        for key in before.keys().chain(now.keys()) {
            if !may_change_dates(key) && !key.ends_with(":MPImageStart") && key != "ExifTool:Warning" {
                assert_eq!(before.get(key), now.get(key), "{}: ExifTool reads {key} changed", sample.display());
            }
        }
        assert!(!now.contains_key("ExifTool:Warning") || before.get("ExifTool:Warning") == now.get("ExifTool:Warning"), "{}: ExifTool warns {:?}", sample.display(), now.get("ExifTool:Warning"));
        assert_eq!(written.is_some(), !date_tags(&before).is_empty(), "{}: written only where it had a date", sample.display());
        removed += written.is_some() as usize;
    }
    assert!(removed >= 8, "{removed} removed");
    std::fs::remove_dir_all(work).unwrap();
}

fn dngs(dir: &Path) -> Vec<PathBuf> {
    let mut list: Vec<PathBuf> = ["other-makers", "places"]
        .iter()
        .flat_map(|sub| std::fs::read_dir(dir.join(sub)).into_iter().flatten().flatten().map(|e| e.path()))
        .filter(|p| has_extension(p, &["dng"]))
        .collect();
    list.sort();
    list
}

/// Every sample DNG through each edit in turn, a time shifted, a position set, a title and an author
/// written, the location removed (the library's record 0033): after each, the image data, the maker
/// notes and the private data lie byte for byte where they were, ExifTool reads only what was asked
/// changed and warns of nothing new, and LibRaw opens it (the writer's own check); IFD0's time moves
/// with the Exif directory's where a TIFF-EP file keeps one; the old position's bytes are nowhere
/// once removed; and undo, edit by edit, gives back the file byte for byte, as redo the edits.
#[test]
fn every_sample_dng_takes_each_edit_keeps_its_image_and_undoes_byte_for_byte() {
    let Some(dir) = samples() else {
        eprintln!("no samples: the writer's sample checks skipped");
        return;
    };
    let work = scratch("dng");
    let journal = Journal::open(work.join("journal")).unwrap();
    let lisbon = Position::new(38.7223, -9.1393).unwrap();
    let mut done = 0;
    for sample in dngs(&dir) {
        let photo = work.join(sample.file_name().unwrap());
        std::fs::copy(&sample, &photo).unwrap();
        let original = std::fs::read(&photo).unwrap();
        let kept = exif::Block::parse_file(original.clone()).unwrap().image_and_private().unwrap();
        assert!(kept.iter().map(|&(_, len)| len).sum::<usize>() > original.len() / 2, "{}: the image data found", sample.display());
        let name = sample.file_name().unwrap().to_string_lossy().to_string();
        let mut states = vec![original.clone()];
        let mut tickets = Vec::new();
        let edits: [(&str, &dyn Fn() -> Result<Option<Written>, Problem>); 11] = [
            ("shift", &|| shift_time(&photo, SHIFT, Some("+05:30"), &journal).map(Some)),
            ("set", &|| set_time(&photo, SET_AT, Some("+01:00"), &journal)),
            ("untime", &|| remove_time(&photo, &journal)),
            ("place", &|| set_position(&photo, lisbon, &journal).map(Some)),
            ("title", &|| set_text(&photo, Text::Title, Some("Elétrico 28"), &journal)),
            ("author", &|| set_text(&photo, Text::Author, Some("Ana Gonçalves"), &journal)),
            ("remove", &|| remove_location(&photo, &journal)),
            ("lens", &|| set_camera(&photo, Camera::Lens, Camera::Lens.read("Helios 44-2 58mm f/2"), &journal)),
            ("aperture", &|| set_camera(&photo, Camera::Aperture, Camera::Aperture.read("f/2"), &journal)),
            ("iso", &|| set_camera(&photo, Camera::Iso, Camera::Iso.read("3200"), &journal)),
            ("focal", &|| set_camera(&photo, Camera::FocalLength, Camera::FocalLength.read("58 mm"), &journal)),
        ];
        for (edit, run) in edits {
            let before = exiftool(&photo);
            let written = run().unwrap_or_else(|e| panic!("{name}, {edit}: {e:?}")).unwrap_or_else(|| panic!("{name}, {edit}: nothing written"));
            let now = std::fs::read(&photo).unwrap();
            for &(at, len) in &kept {
                assert!(now[at..at + len] == original[at..at + len], "{name}, {edit}: the image data at {at}, {len} bytes");
            }
            // The time set is the time the library reads, as a DNG's grid shows it: LibRaw's own
            // timestamp is the time digitized, which a time set keeps (record 0040).
            if edit == "set" {
                use crate::photo::{PhotoReader, Readers, Want};
                let read = Readers.read(&photo, Want::Details).unwrap_or_else(|e| panic!("{name}: {e:?}"));
                assert_eq!(read.info.captured_at.as_deref(), Some(SET_AT), "{name}: the time read once set");
            }
            if edit == "untime" {
                use crate::photo::{PhotoReader, Readers, Want};
                let read = Readers.read(&photo, Want::Details).unwrap_or_else(|e| panic!("{name}: {e:?}"));
                assert_eq!(read.info.captured_at, None, "{name}: no time read once removed");
            }
            if let (Some(before), Some(after)) = (before, exiftool(&photo)) {
                let may = |tag: &str| match edit {
                    "shift" => may_change(tag),
                    "set" => may_change_set(tag),
                    "untime" => may_change_dates(tag),
                    "place" => may_change_place(tag),
                    "title" => may_change_text(Text::Title, tag, &before),
                    "author" => may_change_text(Text::Author, tag, &before),
                    "remove" => may_change_location(tag),
                    other => may_change_camera(edit_camera(other), tag, &before),
                };
                for key in before.keys().chain(after.keys()) {
                    if !may(key) {
                        assert_eq!(before.get(key), after.get(key), "{name}, {edit}: ExifTool reads {key} changed");
                    }
                }
                assert!(!after.contains_key("ExifTool:Warning") || before.get("ExifTool:Warning") == after.get("ExifTool:Warning"), "{name}, {edit}: ExifTool warns {:?}", after.get("ExifTool:Warning"));
                match edit {
                    "shift" => {
                        assert_eq!(after.get("ExifIFD:OffsetTimeOriginal").and_then(|v| v.as_str()), Some("+05:30"), "{name}");
                        for key in ["ExifIFD:DateTimeOriginal", "IFD0:DateTimeOriginal"] {
                            if let Some(t) = before.get(key).and_then(|v| v.as_str()) {
                                assert_eq!(after.get(key).and_then(|v| v.as_str()), time::exif(t, SHIFT).as_deref(), "{name}: {key}");
                            }
                        }
                    }
                    "set" => set_reads(&before, &after, &name),
                    "untime" => assert!(date_tags(&after).is_empty(), "{name}: {:?}", date_tags(&after)),
                    "place" => {
                        let (lat, lon) = (signed(&after, "GPS:GPSLatitude", "GPS:GPSLatitudeRef").unwrap(), signed(&after, "GPS:GPSLongitude", "GPS:GPSLongitudeRef").unwrap());
                        assert!((lat - 38.7223).abs() < 1e-6 && (lon + 9.1393).abs() < 1e-6, "{name}: {lat}, {lon}");
                    }
                    "title" => assert_eq!(after.get("XMP-dc:Title").map(tool_text).as_deref(), Some("Elétrico 28"), "{name}"),
                    "author" => {
                        assert_eq!(after.get("XMP-dc:Creator").map(tool_text).as_deref(), Some("Ana Gonçalves"), "{name}");
                        assert_eq!(after.get("IFD0:Artist").map(tool_text).as_deref(), Some("Ana Gonçalves"), "{name}");
                    }
                    "remove" => assert!(location_tags(&after).is_empty(), "{name}: {:?}", location_tags(&after)),
                    other => {
                        let camera = edit_camera(other);
                        let value = CAMERA_VALUES.iter().find(|(c, _)| *c == camera).unwrap().1;
                        camera_reads(camera, value, &before, &after, &format!("{name}, {edit}"));
                    }
                }
            }
            if edit == "remove" {
                let latitude: Vec<u8> = gps::exif_rationals(38.7223, 'N', 'S').0.iter().flat_map(|&(n, d)| {
                    let little = now.starts_with(b"II");
                    if little { [n.to_le_bytes(), d.to_le_bytes()].concat() } else { [n.to_be_bytes(), d.to_be_bytes()].concat() }
                }).collect();
                assert!(!now.windows(latitude.len()).any(|w| w == latitude.as_slice()), "{name}: Lisbon's latitude left in the file");
            }
            tickets.push(written.ticket);
            states.push(now);
        }
        for (i, ticket) in tickets.iter().enumerate().rev() {
            undo(&photo, ticket, &journal).unwrap_or_else(|e| panic!("{name}: undo {i}: {e:?}"));
            assert!(std::fs::read(&photo).unwrap() == states[i], "{name}: undone byte for byte, edit {i}");
        }
        for (i, ticket) in tickets.iter().enumerate() {
            redo(&photo, ticket, &journal).unwrap_or_else(|e| panic!("{name}: redo {i}: {e:?}"));
            assert!(std::fs::read(&photo).unwrap() == states[i + 1], "{name}: redone byte for byte, edit {i}");
        }
        done += 1;
        std::fs::remove_file(&photo).unwrap();
    }
    assert!(done >= 12, "{done} DNGs");
    std::fs::remove_dir_all(work).unwrap();
}

/// The sample HEICs, and copies of them where ExifTool and macOS's `sips` are installed: each with
/// its XMP item emptied, its Exif item, and both, as ExifTool leaves them; and one with neither
/// item at all, as `sips` makes from a JPEG with no details.
fn heics(dir: &Path, work: &Path) -> Vec<PathBuf> {
    let mut originals: Vec<PathBuf> = std::fs::read_dir(dir.join("image-files")).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| has_extension(p, &["heic"])).collect();
    originals.sort();
    let ok = |c: &mut Command| c.output().is_ok_and(|o| o.status.success());
    let mut list = Vec::new();
    for p in &originals {
        let stem = p.file_stem().unwrap().to_string_lossy().to_string();
        let copy = work.join(p.file_name().unwrap());
        std::fs::copy(p, &copy).unwrap();
        list.push(copy);
        for (suffix, arg) in [("noxmp", "-xmp:all="), ("noexif", "-exif:all="), ("none", "-all=")] {
            let out = work.join(format!("{stem}-{suffix}.heic"));
            if ok(Command::new("exiftool").args(["-q", "-q", arg, "-o"]).arg(&out).arg(p)) {
                list.push(out);
            }
        }
    }
    if let Some(jpeg) = jpegs(dir).first() {
        let (bare, heic) = (work.join("bare.jpg"), work.join("bare.heic"));
        if ok(Command::new("exiftool").args(["-q", "-q", "-all=", "-o"]).arg(&bare).arg(jpeg)) && ok(Command::new("sips").args(["-s", "format", "heic"]).arg(&bare).arg("--out").arg(&heic)) {
            list.push(heic);
        }
    }
    list
}

/// What a HEIC's edit may change besides the details asked, as ExifTool names it: where its image
/// data starts and how long it runs, as "meta" grows and data is added at the end, and an Exif
/// item's byte order, where one is made.
fn may_change_heif(tag: &str) -> bool {
    ["QuickTime:MediaDataSize", "QuickTime:MediaDataOffset", "File:ExifByteOrder"].contains(&tag)
}

/// Every sample HEIC, and the copies `heics` makes, takes each edit, its image items byte for byte
/// the same, ExifTool reading only what was asked as changed and no warning new, the old position
/// nowhere in its bytes once removed, macOS's decoder opening it (the writer's own check); then
/// undoes and redoes byte for byte.
#[test]
fn every_sample_heic_takes_each_edit_keeps_its_image_and_undoes_byte_for_byte() {
    let Some(dir) = samples() else {
        eprintln!("no samples: the writer's sample checks skipped");
        return;
    };
    let work = scratch("heic");
    let journal = Journal::open(work.join("journal")).unwrap();
    let lisbon = Position::new(38.7223, -9.1393).unwrap();
    let mut done = 0;
    for photo in heics(&dir, &work) {
        let original = std::fs::read(&photo).unwrap();
        let image = |b: &[u8]| heif::Heif::parse(b).unwrap().image_items(b);
        let kept = image(&original);
        assert!(kept.iter().map(|(_, d)| d.len()).sum::<usize>() > original.len() / 2, "{}: the image data found", photo.display());
        let name = photo.file_name().unwrap().to_string_lossy().to_string();
        let timed = metadata::read(&photo).is_ok_and(|d| d.fields.iter().any(|f| f.name == "DateTimeOriginal"));
        let mut states = vec![original.clone()];
        let mut tickets = Vec::new();
        let edits: [(&str, &dyn Fn() -> Result<Option<Written>, Problem>); 11] = [
            ("shift", &|| shift_time(&photo, SHIFT, Some("+05:30"), &journal).map(Some)),
            ("set", &|| set_time(&photo, SET_AT, Some("+01:00"), &journal)),
            ("untime", &|| remove_time(&photo, &journal)),
            ("place", &|| set_position(&photo, lisbon, &journal).map(Some)),
            ("title", &|| set_text(&photo, Text::Title, Some("Elétrico 28"), &journal)),
            ("author", &|| set_text(&photo, Text::Author, Some("Ana Gonçalves"), &journal)),
            ("remove", &|| remove_location(&photo, &journal)),
            ("lens", &|| set_camera(&photo, Camera::Lens, Camera::Lens.read("Helios 44-2 58mm f/2"), &journal)),
            ("aperture", &|| set_camera(&photo, Camera::Aperture, Camera::Aperture.read("f/2"), &journal)),
            ("iso", &|| set_camera(&photo, Camera::Iso, Camera::Iso.read("3200"), &journal)),
            ("focal", &|| set_camera(&photo, Camera::FocalLength, Camera::FocalLength.read("58 mm"), &journal)),
        ];
        for (edit, run) in edits {
            if edit == "shift" && !timed {
                continue;
            }
            let before = exiftool(&photo);
            let written = run().unwrap_or_else(|e| panic!("{name}, {edit}: {e:?}")).unwrap_or_else(|| panic!("{name}, {edit}: nothing written"));
            let now = std::fs::read(&photo).unwrap();
            assert!(image(&now) == kept, "{name}, {edit}: the image items changed");
            if let (Some(before), Some(after)) = (before, exiftool(&photo)) {
                let may = |tag: &str| {
                    may_change_heif(tag)
                        || match edit {
                            "shift" => may_change(tag),
                            "set" => may_change_set(tag),
                            "untime" => may_change_dates(tag),
                            "place" => may_change_place(tag),
                            "title" => may_change_text(Text::Title, tag, &before),
                            "author" => may_change_text(Text::Author, tag, &before),
                            "remove" => may_change_location(tag),
                            other => may_change_camera(edit_camera(other), tag, &before),
                        }
                };
                for key in before.keys().chain(after.keys()) {
                    if !may(key) {
                        assert_eq!(before.get(key), after.get(key), "{name}, {edit}: ExifTool reads {key} changed");
                    }
                }
                assert!(!after.contains_key("ExifTool:Warning") || before.get("ExifTool:Warning") == after.get("ExifTool:Warning"), "{name}, {edit}: ExifTool warns {:?}", after.get("ExifTool:Warning"));
                match edit {
                    "shift" => assert_eq!(after.get("ExifIFD:OffsetTimeOriginal").and_then(|v| v.as_str()), Some("+05:30"), "{name}"),
                    "set" => set_reads(&before, &after, &name),
                    "untime" => assert!(date_tags(&after).is_empty(), "{name}: {:?}", date_tags(&after)),
                    "place" => {
                        let (lat, lon) = (signed(&after, "GPS:GPSLatitude", "GPS:GPSLatitudeRef").unwrap(), signed(&after, "GPS:GPSLongitude", "GPS:GPSLongitudeRef").unwrap());
                        assert!((lat - 38.7223).abs() < 1e-6 && (lon + 9.1393).abs() < 1e-6, "{name}: {lat}, {lon}");
                    }
                    "title" => assert_eq!(after.get("XMP-dc:Title").map(tool_text).as_deref(), Some("Elétrico 28"), "{name}"),
                    "author" => {
                        assert_eq!(after.get("XMP-dc:Creator").map(tool_text).as_deref(), Some("Ana Gonçalves"), "{name}");
                        assert_eq!(after.get("IFD0:Artist").map(tool_text).as_deref(), Some("Ana Gonçalves"), "{name}");
                    }
                    "remove" => assert!(location_tags(&after).is_empty(), "{name}: {:?}", location_tags(&after)),
                    other => {
                        let camera = edit_camera(other);
                        let value = CAMERA_VALUES.iter().find(|(c, _)| *c == camera).unwrap().1;
                        camera_reads(camera, value, &before, &after, &format!("{name}, {edit}"));
                    }
                }
            }
            if edit == "remove" {
                for little in [true, false] {
                    let latitude: Vec<u8> = gps::exif_rationals(38.7223, 'N', 'S').0.iter().flat_map(|&(n, d)| if little { [n.to_le_bytes(), d.to_le_bytes()].concat() } else { [n.to_be_bytes(), d.to_be_bytes()].concat() }).collect();
                    assert!(!now.windows(latitude.len()).any(|w| w == latitude.as_slice()), "{name}: Lisbon's latitude left in the file");
                }
            }
            tickets.push(written.ticket);
            states.push(now);
        }
        for (i, ticket) in tickets.iter().enumerate().rev() {
            undo(&photo, ticket, &journal).unwrap_or_else(|e| panic!("{name}: undo {i}: {e:?}"));
            assert!(std::fs::read(&photo).unwrap() == states[i], "{name}: undone byte for byte, edit {i}");
        }
        for (i, ticket) in tickets.iter().enumerate() {
            redo(&photo, ticket, &journal).unwrap_or_else(|e| panic!("{name}: redo {i}: {e:?}"));
            assert!(std::fs::read(&photo).unwrap() == states[i + 1], "{name}: redone byte for byte, edit {i}");
        }
        done += 1;
        std::fs::remove_file(&photo).unwrap();
    }
    assert!(done >= 2, "{done} HEICs");
    std::fs::remove_dir_all(work).unwrap();
}

/// The camera's details a test sets (record 0037): a Zenit's, with its Helios lens.
const CAMERA_VALUES: [(Camera, &str); 7] = [
    (Camera::Make, "Zenit"),
    (Camera::Model, "Zenit-E"),
    (Camera::Lens, "Helios 44-2 58mm f/2"),
    (Camera::Aperture, "f/2"),
    (Camera::Shutter, "1/125"),
    (Camera::Iso, "3200"),
    (Camera::FocalLength, "58 mm"),
];

/// ExifTool's names for a detail's copies, in EXIF and XMP.
fn camera_names(camera: Camera) -> &'static [&'static str] {
    match camera {
        Camera::Make => &["Make"],
        Camera::Model => &["Model"],
        Camera::Lens => &["LensModel", "Lens"],
        Camera::Aperture => &["FNumber", "ApertureValue"],
        Camera::Shutter => &["ExposureTime", "ShutterSpeedValue"],
        Camera::Iso => &["ISO", "PhotographicSensitivity", "StandardOutputSensitivity", "RecommendedExposureIndex", "ISOSpeed"],
        Camera::FocalLength => &["FocalLength", "FocalLengthIn35mmFormat"],
    }
}

/// Whether ExifTool reads a tag from outside the maker notes, whose decoding follows the maker and
/// the model: the file's own groups, EXIF's, XMP's, IPTC's and the like.
fn outside_maker_notes(tag: &str) -> bool {
    let group = tag.split(':').next().unwrap_or("");
    ["File", "System", "IFD0", "IFD1", "ExifIFD", "GPS", "InteropIFD", "JFIF", "IPTC", "Photoshop", "ICC_Profile", "ICC-header", "ICC-view", "ICC-meas", "MPF0", "Adobe", "QuickTime", "Meta"].contains(&group)
        || group.starts_with("XMP-")
        || group.starts_with("MPImage")
}

/// What setting a detail may change, as ExifTool names it: its copies, in EXIF's and XMP's groups,
/// the composite values worked out from them, the file's own dates and size, and what a block or a
/// directory made brings. Changing the maker or the model may change how the maker notes decode.
fn may_change_camera(camera: Camera, tag: &str, before: &BTreeMap<String, Json>) -> bool {
    let (group, name) = tag.split_once(':').unwrap_or(("", tag));
    tag.starts_with("System:")
        || tag.starts_with("Composite:")
        || (["IFD0", "ExifIFD"].contains(&group) || group.starts_with("XMP-")) && camera_names(camera).contains(&name)
        || (tag == "File:ExifByteOrder" && !before.contains_key(tag))
        || (tag == "ExifIFD:ExifVersion" && !before.keys().any(|k| k.starts_with("ExifIFD:")))
        || (matches!(camera, Camera::Make | Camera::Model) && !outside_maker_notes(tag))
}

/// ExifTool's number for a tag, as `-n` gives it.
fn tool_number(tool: &BTreeMap<String, Json>, key: &str) -> Option<f64> {
    tool.get(key).and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
}

/// That ExifTool reads `value` for `camera` in each copy the file holds.
fn camera_reads(camera: Camera, value: &str, before: &BTreeMap<String, Json>, after: &BTreeMap<String, Json>, at: &str) {
    let text = |key: &str| after.get(key).map(tool_text);
    let near = |key: &str, want: f64, tolerance: f64| {
        let read = tool_number(after, key).unwrap_or_else(|| panic!("{at}: {key} missing"));
        assert!((read - want).abs() <= tolerance, "{at}: {key} reads {read}, not {want}");
    };
    match camera {
        Camera::Make | Camera::Model => {
            let key = if camera == Camera::Make { "IFD0:Make" } else { "IFD0:Model" };
            assert_eq!(text(key).as_deref(), Some(value), "{at}: {key}");
            let xmp = if camera == Camera::Make { "XMP-tiff:Make" } else { "XMP-tiff:Model" };
            if before.contains_key(xmp) {
                assert_eq!(text(xmp).as_deref(), Some(value), "{at}: {xmp}");
            }
        }
        Camera::Lens => {
            assert_eq!(text("ExifIFD:LensModel").as_deref(), Some(value), "{at}");
            for key in ["XMP-aux:Lens", "XMP-exifEX:LensModel"] {
                if before.contains_key(key) {
                    assert_eq!(text(key).as_deref(), Some(value), "{at}: {key}");
                }
            }
        }
        Camera::Aperture => {
            near("ExifIFD:FNumber", 2.0, 1e-9);
            for key in ["ExifIFD:ApertureValue", "XMP-exif:FNumber", "XMP-exif:ApertureValue", "IFD0:FNumber"] {
                if before.contains_key(key) {
                    near(key, 2.0, 0.01);
                }
            }
        }
        Camera::Shutter => {
            near("ExifIFD:ExposureTime", 1.0 / 125.0, 1e-9);
            for key in ["ExifIFD:ShutterSpeedValue", "XMP-exif:ExposureTime", "XMP-exif:ShutterSpeedValue", "IFD0:ExposureTime"] {
                if before.contains_key(key) {
                    near(key, 1.0 / 125.0, 1e-4);
                }
            }
        }
        Camera::Iso => {
            near("ExifIFD:ISO", 3200.0, 0.0);
            for key in ["XMP-exif:ISO", "ExifIFD:RecommendedExposureIndex", "ExifIFD:StandardOutputSensitivity", "ExifIFD:ISOSpeed", "IFD0:ISO"] {
                if before.contains_key(key) {
                    near(key, 3200.0, 0.0);
                }
            }
        }
        Camera::FocalLength => {
            near("ExifIFD:FocalLength", 58.0, 1e-9);
            if let (Some(old), Some(old_35)) = (tool_number(before, "ExifIFD:FocalLength"), tool_number(before, "ExifIFD:FocalLengthIn35mmFormat")) {
                if old > 0.0 && old_35 > 0.0 {
                    near("ExifIFD:FocalLengthIn35mmFormat", (old_35 * 58.0 / old).round(), 0.0);
                }
            }
            if before.contains_key("XMP-exif:FocalLength") {
                near("XMP-exif:FocalLength", 58.0, 1e-9);
            }
        }
    }
}

#[test]
fn every_sample_jpeg_takes_each_camera_detail_changes_only_its_copies_and_undoes_byte_for_byte() {
    let Some(dir) = samples() else {
        eprintln!("no samples: the writer's sample checks skipped");
        return;
    };
    let work = scratch("camera");
    let journal = Journal::open(work.join("journal")).unwrap();
    let mut written_count = 0;
    for sample in jpegs(&dir) {
        for (camera, value) in CAMERA_VALUES {
            let photo = work.join(sample.file_name().unwrap());
            std::fs::copy(&sample, &photo).unwrap();
            let original = std::fs::read(&photo).unwrap();
            let tool_before = exiftool(&photo);
            let reading = camera.read(value).unwrap();
            let at = format!("{} {camera:?}", sample.display());
            let Some(written) = set_camera(&photo, camera, Some(reading), &journal).unwrap_or_else(|e| panic!("{at}: {e}")) else {
                // The photo holds the value already, as a camera may have recorded 1/125.
                assert_eq!(std::fs::read(&photo).unwrap(), original, "{at}: nothing written");
                eprintln!("{at}: holds it already");
                continue;
            };
            written_count += 1;
            let after = std::fs::read(&photo).unwrap();
            assert_eq!(jpeg::parse(&original).unwrap().tail, jpeg::parse(&after).unwrap().tail, "{at}: the image data");
            if let (Some(before), Some(now)) = (tool_before, exiftool(&photo)) {
                for key in before.keys().chain(now.keys()) {
                    if key.ends_with(":MPImageStart") {
                        let (was, is) = (before[key].as_u64().unwrap(), now[key].as_u64().unwrap());
                        if was != 0 {
                            assert_eq!(is as i64 - was as i64, after.len() as i64 - original.len() as i64, "{at}: {key}");
                        }
                        continue;
                    }
                    if !may_change_camera(camera, key, &before) {
                        assert_eq!(before.get(key), now.get(key), "{at}: ExifTool reads {key} changed");
                    }
                }
                camera_reads(camera, value, &before, &now, &at);
                // Another maker's maker notes, read by this maker's table, may warn.
                let maker_notes = matches!(camera, Camera::Make | Camera::Model) && now.get("ExifTool:Warning").map(tool_text).is_some_and(|w| w.contains("MakerNotes"));
                assert!(!now.contains_key("ExifTool:Warning") || before.contains_key("ExifTool:Warning") || maker_notes, "{at}: ExifTool warns {:?}", now.get("ExifTool:Warning"));
            }
            assert!(set_camera(&photo, camera, Some(reading), &journal).unwrap().is_none(), "{at}: nothing more to write");
            undo(&photo, &written.ticket, &journal).unwrap();
            assert_eq!(std::fs::read(&photo).unwrap(), original, "{at}: undone byte for byte");
            redo(&photo, &written.ticket, &journal).unwrap();
            assert_eq!(std::fs::read(&photo).unwrap(), after, "{at}: redone");
        }
    }
    assert!(written_count >= 62, "{written_count} written");
    std::fs::remove_dir_all(work).unwrap();
}

/// A detail removed goes from every copy; nothing is written where there's none.
#[test]
fn a_camera_detail_removed_goes_from_every_copy() {
    let Some(dir) = samples() else { return };
    let Some(sample) = jpegs(&dir).into_iter().find(|p| p.ends_with("Sony-ILCE-7M3.jpg")) else { return };
    let work = scratch("camera-removed");
    let journal = Journal::open(work.join("journal")).unwrap();
    let photo = work.join("photo.jpg");
    std::fs::copy(&sample, &photo).unwrap();
    for camera in [Camera::Lens, Camera::Aperture, Camera::Iso] {
        let written = set_camera(&photo, camera, None, &journal).unwrap().unwrap_or_else(|| panic!("{camera:?}: copies removed"));
        assert!(written.changes.iter().all(|c| c.after.is_none()), "{camera:?}: {:?}", written.changes);
        if let Some(now) = exiftool(&photo) {
            for key in now.keys() {
                let Some((group, name)) = key.split_once(':') else { continue };
                assert!(!((["IFD0", "ExifIFD"].contains(&group) || group.starts_with("XMP-")) && camera_names(camera).contains(&name)), "{camera:?}: {key} left");
            }
        }
        assert!(set_camera(&photo, camera, None, &journal).unwrap().is_none(), "{camera:?}: nothing left to remove");
    }
    std::fs::remove_dir_all(work).unwrap();
}

/// A RAW file's sidecar takes the main copies, `aux:Lens` beside `exifEX:LensModel`, and the ISO as
/// a list; the others only where it has them; `described` reads them back; and the fields put
/// back give the sidecar as it was.
#[test]
fn a_sidecar_takes_the_camera_s_details_and_gives_them_back() {
    let work = scratch("camera-sidecar");
    let path = work.join("photo.xmp");
    std::fs::write(&path, "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description rdf:about=\"\" xmlns:exif=\"http://ns.adobe.com/exif/1.0/\" exif:FocalLength=\"240/10\" exif:FocalLengthIn35mmFilm=\"36\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmp:Rating=\"3\"/></rdf:RDF></x:xmpmeta>").unwrap();
    let original = std::fs::read(&path).unwrap();
    let photo = work.join("photo.ARW");
    std::fs::write(&photo, b"").unwrap();
    let mut backs = Vec::new();
    for (camera, value) in CAMERA_VALUES {
        let before = crate::sidecar::camera_fields(&path, camera).unwrap();
        let after = crate::sidecar::with_camera(&before, camera.read(value));
        crate::sidecar::write_camera_fields(&path, &after).unwrap();
        backs.push(before);
    }
    let text = std::fs::read_to_string(&path).unwrap();
    for wanted in ["Zenit", "Zenit-E", "Helios 44-2 58mm f/2", "20/10", "1/125", "3200", "580/10", "87", "xmp:Rating=\"3\""] {
        assert!(text.contains(wanted), "{wanted} in {text}");
    }
    assert!(!text.contains("ApertureValue") && !text.contains("PhotographicSensitivity"), "only the main copies made: {text}");
    let d = crate::sidecar::described(&photo).unwrap();
    assert_eq!((d.make.as_deref(), d.model.as_deref(), d.lens.as_deref()), (Some("Zenit"), Some("Zenit-E"), Some("Helios 44-2 58mm f/2")));
    assert_eq!((d.aperture, d.shutter, d.iso, d.focal_length), (Some(2.0), Some(1.0 / 125.0), Some(3200), Some(58.0)));
    for back in backs.iter().rev() {
        crate::sidecar::write_camera_fields(&path, back).unwrap();
    }
    let packet = |b: &[u8]| crate::xmp_text::Packet::parse(String::from_utf8(b.to_vec()).unwrap()).unwrap();
    let (was, now) = (packet(&original), packet(&std::fs::read(&path).unwrap()));
    for camera in Camera::ALL {
        for c in camera.xmp() {
            assert_eq!(was.value(c.uri, c.name), now.value(c.uri, c.name), "{camera:?} {}: put back", c.name);
        }
    }
    std::fs::remove_dir_all(work).unwrap();
}

/// The detail a DNG's or a HEIC's edit sets, by its name in the tests.
fn edit_camera(edit: &str) -> Camera {
    match edit {
        "lens" => Camera::Lens,
        "aperture" => Camera::Aperture,
        "iso" => Camera::Iso,
        _ => Camera::FocalLength,
    }
}

/// An entry written before the library's record 0033, a head and no stretches shared, still undoes
/// and redoes: everything after the head is what the two share.
#[test]
fn a_journal_entry_of_before_still_undoes() {
    let work = scratch("old-entry");
    let journal = Journal::open(work.join("journal")).unwrap();
    let tail = vec![7u8; 10_000];
    let (old, new) = ([b"old head".as_slice(), &tail].concat(), [b"a new, longer head".as_slice(), &tail].concat());
    let photo = work.join("photo.jpg");
    std::fs::write(&photo, &new).unwrap();
    let ticket = "1-2-3";
    let side = |bytes: &[u8], head: usize| serde_json::json!({ "size": bytes.len(), "hash": journal::hash(bytes), "head": head });
    let entry = serde_json::json!({ "photo": photo, "written": 0, "before": side(&old, 8), "after": side(&new, 18) });
    let dir = work.join("journal");
    std::fs::write(dir.join(format!("{ticket}.json")), entry.to_string()).unwrap();
    std::fs::write(dir.join(format!("{ticket}.before")), &old[..8]).unwrap();
    std::fs::write(dir.join(format!("{ticket}.after")), &new[..18]).unwrap();
    undo(&photo, ticket, &journal).unwrap();
    assert_eq!(std::fs::read(&photo).unwrap(), old);
    redo(&photo, ticket, &journal).unwrap();
    assert_eq!(std::fs::read(&photo).unwrap(), new);
    std::fs::remove_dir_all(work).unwrap();
}
