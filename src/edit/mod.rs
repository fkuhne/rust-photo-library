//! A photo's details written into its file, at the photographer's word (PhotoExif's record 0012,
//! the library's record 0029, PhotoMatch's records 0086 and 0096): JPEG first. Only the details
//! asked change; the image data and every other detail stay byte for byte. A new file is written
//! beside the photo, checked, then put in its place; the journal keeps what undo needs.

mod exif;
mod iptc;
mod jpeg;
mod journal;
mod md5;
mod replace;
mod time;

pub use journal::Journal;

use std::collections::BTreeMap;
use std::path::Path;

use serde::Serialize;
use serde_json::Value as Json;
use xmp_toolkit::xmp_ns;

use crate::image_file::ImageFileReader;
use crate::metadata::{self, Field};
use crate::photo::{PhotoReader, Want, has_extension};
use crate::problem::Problem;
use crate::thumbs::make_thumbnail;
use crate::xmp_text::{Packet, Value};
use exif::{Block, Dir};
use jpeg::{EXIF_SIGNATURE, Jpeg, PHOTOSHOP_SIGNATURE, XMP_SIGNATURE};

const PHOTOSHOP: &str = "http://ns.adobe.com/photoshop/1.0/";

/// One detail changed: its group and name as the reader names them, and its value before and after.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Change {
    pub group: String,
    pub name: String,
    pub before: Option<String>,
    pub after: String,
}

/// A write done: its ticket in the journal, for undo and redo, and what changed.
#[derive(Clone, Debug, Serialize)]
pub struct Written {
    pub ticket: String,
    pub changes: Vec<Change>,
}

/// Whether PhotoMatch writes this file's details into it: a JPEG, by its name.
pub fn is_jpeg(path: &Path) -> bool {
    has_extension(path, &["jpg", "jpeg"])
}

fn not_edited(photo: &Path, cause: impl std::fmt::Display) -> Problem {
    let name = photo.file_name().unwrap_or_default().to_string_lossy();
    Problem::NotEdited { photo: photo.display().to_string(), cause: format!("{name} {cause}") }
}

/// The EXIF times moved, with the zone of each where `zone` is given: `DateTimeOriginal` with
/// `OffsetTimeOriginal`, `DateTimeDigitized` with `OffsetTimeDigitized` (ExifTool's EXIF tags).
const EXIF_TIMES: [(u16, &str, u16, &str); 2] = [(0x9003, "DateTimeOriginal", 0x9011, "OffsetTimeOriginal"), (0x9004, "DateTimeDigitized", 0x9012, "OffsetTimeDigitized")];
/// The XMP times moved, where the packet has them.
const XMP_TIMES: [(&str, &str, &str, &str); 4] = [
    (xmp_ns::EXIF, "exif", "DateTimeOriginal", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "DateTimeDigitized", "XMP-exif"),
    (xmp_ns::XMP, "xmp", "CreateDate", "XMP-xmp"),
    (PHOTOSHOP, "photoshop", "DateCreated", "XMP-photoshop"),
];
/// IPTC's dates and times, moved in pairs: record 2's datasets 55 and 60, 62 and 63.
const IPTC_TIMES: [(u8, &str, u8, &str); 2] = [(55, "DateCreated", 60, "TimeCreated"), (62, "DigitalCreationDate", 63, "DigitalCreationTime")];

/// Moves a JPEG's capture time by `minutes`, later or, below zero, earlier, in every copy it holds:
/// EXIF's, XMP's and IPTC's; with `zone` (`+05:30`), the time zone recorded too. Each copy moves
/// from its own value, keeping its own form.
pub fn shift_jpeg_time(photo: &Path, minutes: i64, zone: Option<&str>, journal: &Journal) -> Result<Written, Problem> {
    let fail = |cause: String| not_edited(photo, cause);
    let old = std::fs::read(photo).map_err(|e| Problem::reading(photo, e))?;
    let before = jpeg::parse(&old).map_err(fail)?;
    let mut after = before.clone();
    let mut changes = Vec::new();
    let change = |group: &str, name: &str, before: Option<String>, after: &str| Change { group: group.into(), name: name.into(), before, after: after.into() };

    if let Some(i) = after.exif() {
        let mut block = Block::parse(after.segments[i].data[EXIF_SIGNATURE.len()..].to_vec()).map_err(fail)?;
        let mut edited = false;
        for (tag, name, zone_tag, zone_name) in EXIF_TIMES {
            let Some(was) = block.ascii(Dir::Exif, tag) else { continue };
            let Some(now) = time::exif(&was, minutes) else { continue };
            if now != was {
                block.set_ascii(Dir::Exif, tag, &now).map_err(fail)?;
                changes.push(change("ExifIFD", name, Some(was), &now));
                edited = true;
            }
            if let Some(z) = zone {
                let was = block.ascii(Dir::Exif, zone_tag);
                if was.as_deref() != Some(z) {
                    block.set_ascii(Dir::Exif, zone_tag, z).map_err(fail)?;
                    changes.push(change("ExifIFD", zone_name, was, z));
                    edited = true;
                }
            }
        }
        if edited {
            after.segments[i].data = [EXIF_SIGNATURE, &block.bytes].concat();
        }
    }

    if let Some(i) = after.xmp() {
        let text = String::from_utf8(after.segments[i].data[XMP_SIGNATURE.len()..].to_vec()).map_err(|_| fail("has an XMP packet that isn't UTF-8".into()))?;
        let mut packet = Packet::parse(text.clone()).map_err(|e| fail(format!("has an XMP packet PhotoMatch can't read ({e})")))?;
        let mut edited = false;
        for (uri, prefix, name, group) in XMP_TIMES {
            let Some(was) = packet.get(uri, name) else { continue };
            let Some(now) = time::xmp(&was, minutes, zone) else { continue };
            if now != was {
                packet.set(uri, prefix, name, &Value::Text(now.clone())).map_err(fail)?;
                changes.push(change(group, &format!("{prefix}:{name}"), Some(was), &now));
                edited = true;
            }
        }
        if edited {
            after.segments[i].data = [XMP_SIGNATURE, same_size(&text, packet.text()).as_bytes()].concat();
        }
    }

    if let Some(i) = after.photoshop() {
        let mut resources = iptc::Resources::parse(&after.segments[i].data[PHOTOSHOP_SIGNATURE.len()..]).map_err(fail)?;
        if let Some(block) = resources.iptc() {
            let mut sets = iptc::Datasets::parse(block).map_err(fail)?;
            let mut edited = false;
            for (date_n, date_name, time_n, time_name) in IPTC_TIMES {
                let (Some(date), Some(clock)) = (sets.get(2, date_n), sets.get(2, time_n)) else { continue };
                let Some((new_date, new_clock)) = time::iptc(&date, &clock, minutes, zone) else { continue };
                for (n, name, was, now) in [(date_n, date_name, date, new_date), (time_n, time_name, clock, new_clock)] {
                    if now != was {
                        sets.set(2, n, &now);
                        changes.push(change("IPTC", name, Some(was), &now));
                        edited = true;
                    }
                }
            }
            if edited {
                resources.set_iptc(sets.assemble());
                after.segments[i].data = [PHOTOSHOP_SIGNATURE, &resources.assemble()].concat();
            }
        }
    }

    if changes.is_empty() {
        return Err(fail("has no capture time to move".into()));
    }
    jpeg::mpf_kept(&before, &after).map_err(fail)?;
    let new = after.assemble().map_err(fail)?;
    write(photo, &old, &before, &new, &after, changes, journal)
}

/// The packet's new text kept to its old length where its padding allows, by the white space
/// before `<?xpacket end`, as an XMP packet is meant to be edited in place.
fn same_size(old: &str, new: &str) -> String {
    let Some(end) = new.rfind("<?xpacket end") else { return new.to_string() };
    let padding = new[..end].len() - new[..end].trim_end().len();
    if new.len() > old.len() {
        let cut = (new.len() - old.len()).min(padding);
        format!("{}{}", &new[..end - cut], &new[end..])
    } else {
        format!("{}{}{}", &new[..end], " ".repeat(old.len() - new.len()), &new[end..])
    }
}

/// Records the write, then replaces the photo once the new file passes every check.
fn write(photo: &Path, old: &[u8], before: &Jpeg, new: &[u8], after: &Jpeg, changes: Vec<Change>, journal: &Journal) -> Result<Written, Problem> {
    let ticket = journal.record(photo, old, old.len() - before.tail.len(), new, new.len() - after.tail.len()).map_err(|e| not_edited(photo, e))?;
    let checked = replace::replace(photo, new, |temp| check(photo, temp, new, before, &changes));
    if let Err(e) = checked {
        journal.forget(&ticket);
        return Err(not_edited(photo, e));
    }
    Ok(Written { ticket, changes })
}

/// The checks before a photo is replaced (record 0029): the file on the disk is the one meant; its
/// image data and every segment not edited are byte for byte the same; read again, every detail but
/// those asked is the same and those asked read as written; and it opens, and makes its thumbnail.
fn check(photo: &Path, temp: &Path, new: &[u8], before: &Jpeg, changes: &[Change]) -> Result<(), String> {
    let on_disk = std::fs::read(temp).map_err(|e| format!("can't be read back: {e}"))?;
    if on_disk != new {
        return Err("wasn't written to the disk as it should be".into());
    }
    let written = jpeg::parse(&on_disk)?;
    if written.tail != before.tail {
        return Err("would have its image changed".into());
    }
    let edited = [before.exif(), before.xmp(), before.photoshop()];
    let same_parts = written.segments.len() == before.segments.len()
        && written.segments.iter().zip(&before.segments).enumerate().all(|(i, (a, b))| a.marker == b.marker && (a.data == b.data || edited.contains(&Some(i))));
    if !same_parts {
        return Err("would have a part changed that wasn't asked".into());
    }

    let fields = |path: &Path| metadata::read(path).map(|d| d.fields).map_err(|e| format!("can't be read again: {e}"));
    let (was, now) = (fields(photo)?, fields(temp)?);
    let asked = |f: &Field| changes.iter().any(|c| c.group == f.group && c.name == f.name) || (f.group.starts_with("XMP") && XMP_TIMES.iter().any(|(_, p, n, _)| f.name == format!("{p}:{n}")));
    let kept = |list: &[Field]| {
        let mut map: BTreeMap<(String, String, Option<u32>), Vec<Json>> = BTreeMap::new();
        for f in list.iter().filter(|f| !asked(f)) {
            map.entry((f.group.clone(), f.name.clone(), f.tag)).or_default().push(f.value.clone());
        }
        map
    };
    let (kept_was, kept_now) = (kept(&was), kept(&now));
    if kept_was != kept_now {
        let differs = kept_was.keys().chain(kept_now.keys()).find(|k| kept_was.get(*k) != kept_now.get(*k)).map(|k| format!("{}:{}", k.0, k.1)).unwrap_or_default();
        return Err(format!("would have {differs} changed, which wasn't asked"));
    }
    for c in changes.iter().filter(|c| !c.group.starts_with("XMP")) {
        let read = now.iter().find(|f| f.group == c.group && f.name == c.name).and_then(|f| f.value.as_str().map(str::to_string));
        if read.as_deref() != Some(c.after.as_str()) {
            return Err(format!("reads {} as {read:?}, not as written", c.name));
        }
    }
    if changes.iter().any(|c| c.group.starts_with("XMP")) {
        let packet = written.xmp().and_then(|i| String::from_utf8(written.segments[i].data[XMP_SIGNATURE.len()..].to_vec()).ok()).and_then(|t| Packet::parse(t).ok()).ok_or("has its XMP packet unreadable")?;
        for c in changes.iter().filter(|c| c.group.starts_with("XMP")) {
            let (uri, _, name, _) = XMP_TIMES.iter().find(|(_, p, n, _)| c.name == format!("{p}:{n}")).ok_or("has an XMP detail it didn't ask")?;
            if packet.get(uri, name).as_deref() != Some(c.after.as_str()) {
                return Err(format!("reads {} not as written", c.name));
            }
        }
    }
    let opened = ImageFileReader.read(temp, Want::AtLeast(256)).map_err(|e| format!("doesn't open: {e}"))?;
    make_thumbnail(&opened).map_err(|e| format!("makes no thumbnail: {e}"))?;
    Ok(())
}

/// Undoes a write: the photo as it was, byte for byte, if it's still as PhotoMatch left it.
pub fn undo(photo: &Path, ticket: &str, journal: &Journal) -> Result<(), Problem> {
    swap(photo, ticket, journal, true)
}

/// Redoes a write undone, if the photo is still as undo left it.
pub fn redo(photo: &Path, ticket: &str, journal: &Journal) -> Result<(), Problem> {
    swap(photo, ticket, journal, false)
}

fn swap(photo: &Path, ticket: &str, journal: &Journal, back: bool) -> Result<(), Problem> {
    let fail = |cause: String| not_edited(photo, cause);
    let (entry, before_head, after_head) = journal.load(ticket).map_err(fail)?;
    let (from, to, head) = if back { (&entry.after, &entry.before, before_head) } else { (&entry.before, &entry.after, after_head) };
    let current = std::fs::read(photo).map_err(|e| Problem::reading(photo, e))?;
    if current.len() as u64 != from.size || journal::hash(&current) != from.hash || current.len() < from.head {
        return Err(fail("has changed since, so it's left as it is".into()));
    }
    let mut new = head;
    new.extend_from_slice(&current[from.head..]);
    if new.len() as u64 != to.size || journal::hash(&new) != to.hash {
        return Err(fail("can't be put back as it was".into()));
    }
    replace::replace(photo, &new, |temp| if std::fs::read(temp).is_ok_and(|b| b == new) { Ok(()) } else { Err("wasn't written to the disk as it should be".into()) }).map_err(fail)
}

#[cfg(test)]
mod tests;
