//! A photo's details written into its file, at the photographer's word (PhotoExif's record 0012,
//! the library's records 0029 and 0030, PhotoMatch's records 0086, 0096 and 0097): JPEG first; a
//! time shifted, a position set. Only the details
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
use crate::gps;
use crate::photo::{PhotoReader, Position, Want, has_extension};
use crate::problem::Problem;
use crate::thumbs::make_thumbnail;
use crate::xmp_text::{Packet, Value};
use exif::{Block, Dir};
use jpeg::{EXIF_SIGNATURE, Jpeg, PHOTOSHOP_SIGNATURE, XMP_SIGNATURE};

const PHOTOSHOP: &str = "http://ns.adobe.com/photoshop/1.0/";

/// One detail changed: its group and name as the reader names them, and its value before and
/// after, as text, numbers apart by commas; `None` after for one removed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Change {
    pub group: String,
    pub name: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

/// An XMP property an edit may write: its namespace, prefix, name and the group the reader gives it.
type XmpField = (&'static str, &'static str, &'static str, &'static str);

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
const XMP_TIMES: [XmpField; 4] = [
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
    let change = |group: &str, name: &str, before: Option<String>, after: &str| Change { group: group.into(), name: name.into(), before, after: Some(after.into()) };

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
    write(photo, &old, &before, &new, &after, changes, &XMP_TIMES, journal)
}

/// GPS's entries a position sets: its version, made 2.3.0.0 where missing, and the latitude and
/// longitude with their hemispheres; the altitude and its reference, removed, as they belonged to
/// the old position (ExifTool's GPS tags).
const GPS_VERSION: (u16, &str) = (0x0000, "GPSVersionID");
const GPS_LATITUDE: [(u16, &str); 2] = [(0x0001, "GPSLatitudeRef"), (0x0002, "GPSLatitude")];
const GPS_LONGITUDE: [(u16, &str); 2] = [(0x0003, "GPSLongitudeRef"), (0x0004, "GPSLongitude")];
const GPS_ALTITUDE: [(u16, &str); 2] = [(0x0005, "GPSAltitudeRef"), (0x0006, "GPSAltitude")];
/// The XMP position written where the packet already holds one, and the altitude removed.
const XMP_PLACE: [XmpField; 4] = [
    (xmp_ns::EXIF, "exif", "GPSLatitude", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "GPSLongitude", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "GPSAltitude", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "GPSAltitudeRef", "XMP-exif"),
];

/// Numbers as the reader gives them, as text: `37,48,29.4012`.
fn numbers(values: &[f64]) -> String {
    values.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(",")
}

fn ratio(&(n, d): &(u32, u32)) -> f64 {
    n as f64 / d as f64
}

/// Sets a JPEG's position to `at` (record 0030): in EXIF's GPS directory, made where there's none,
/// and an EXIF block made where there's none; in XMP where the packet holds a position already.
/// Its altitude is removed, as it belonged to the old position; every other GPS detail is kept.
pub fn set_jpeg_position(photo: &Path, at: Position, journal: &Journal) -> Result<Written, Problem> {
    let fail = |cause: String| not_edited(photo, cause);
    let old = std::fs::read(photo).map_err(|e| Problem::reading(photo, e))?;
    let before = jpeg::parse(&old).map_err(fail)?;
    let mut after = before.clone();
    let mut changes = Vec::new();
    let change = |name: &str, before: Option<String>, after: Option<String>| Change { group: "GPS".into(), name: name.into(), before, after };

    let i = match after.exif() {
        Some(i) => i,
        None => {
            // A little-endian block, an empty first directory: the GPS directory goes after it.
            let empty = [EXIF_SIGNATURE, b"II\x2A\0\x08\0\0\0\0\0\0\0\0\0"].concat();
            let at = after.segments.iter().take_while(|s| s.marker == 0xE0).count();
            after.segments.insert(at, jpeg::Segment { marker: 0xE1, data: empty });
            at
        }
    };
    let mut block = Block::parse(after.segments[i].data[EXIF_SIGNATURE.len()..].to_vec()).map_err(fail)?;
    let version = block.bytes_of(Dir::Gps, GPS_VERSION.0);
    if version.is_none() {
        block.set_bytes(Dir::Gps, GPS_VERSION.0, &[2, 3, 0, 0]).map_err(fail)?;
        changes.push(change(GPS_VERSION.1, None, Some("2,3,0,0".into())));
    }
    for ([(ref_tag, ref_name), (tag, name)], value, positive, negative) in [(GPS_LATITUDE, at.latitude, 'N', 'S'), (GPS_LONGITUDE, at.longitude, 'E', 'W')] {
        let (rationals, hemisphere) = gps::exif_rationals(value, positive, negative);
        let (was_ref, now_ref) = (block.ascii(Dir::Gps, ref_tag), hemisphere.to_string());
        if was_ref.as_deref() != Some(now_ref.as_str()) {
            block.set_ascii(Dir::Gps, ref_tag, &now_ref).map_err(fail)?;
            changes.push(change(ref_name, was_ref, Some(now_ref)));
        }
        let (was, now) = (block.rationals(Dir::Gps, tag), rationals.to_vec());
        if was.as_ref() != Some(&now) {
            block.set_rationals(Dir::Gps, tag, &now).map_err(fail)?;
            changes.push(change(name, was.map(|r| numbers(&r.iter().map(ratio).collect::<Vec<_>>())), Some(numbers(&now.iter().map(ratio).collect::<Vec<_>>()))));
        }
    }
    for (tag, name) in GPS_ALTITUDE {
        let was = block.rationals(Dir::Gps, tag).map(|r| numbers(&r.iter().map(ratio).collect::<Vec<_>>())).or_else(|| block.bytes_of(Dir::Gps, tag).map(|b| numbers(&b.iter().map(|&v| v as f64).collect::<Vec<_>>())));
        if block.remove(Dir::Gps, tag).map_err(fail)? {
            changes.push(change(name, was, None));
        }
    }
    after.segments[i].data = [EXIF_SIGNATURE, &block.bytes].concat();

    if let Some(i) = after.xmp() {
        let text = String::from_utf8(after.segments[i].data[XMP_SIGNATURE.len()..].to_vec()).map_err(|_| fail("has an XMP packet that isn't UTF-8".into()))?;
        let mut packet = Packet::parse(text.clone()).map_err(|e| fail(format!("has an XMP packet PhotoMatch can't read ({e})")))?;
        if packet.get(xmp_ns::EXIF, "GPSLatitude").is_some() || packet.get(xmp_ns::EXIF, "GPSLongitude").is_some() {
            let new = [Some(gps::xmp_coordinate(at.latitude, 'N', 'S')), Some(gps::xmp_coordinate(at.longitude, 'E', 'W')), None, None];
            for ((uri, prefix, name, group), value) in XMP_PLACE.iter().zip(new) {
                let was = packet.get(uri, name);
                if was == value {
                    continue;
                }
                match &value {
                    Some(v) => packet.set(uri, prefix, name, &Value::Text(v.clone())).map_err(fail)?,
                    None => packet.remove(uri, name).map_err(fail)?,
                }
                changes.push(Change { group: (*group).into(), name: format!("{prefix}:{name}"), before: was, after: value });
            }
            after.segments[i].data = [XMP_SIGNATURE, same_size(&text, packet.text()).as_bytes()].concat();
        }
    }

    jpeg::mpf_kept(&before, &after).map_err(fail)?;
    let new = after.assemble().map_err(fail)?;
    write(photo, &old, &before, &new, &after, changes, &XMP_PLACE, journal)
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

/// Records the write, then replaces the photo once the new file passes every check; `xmp` lists the
/// XMP properties the edit may have written.
#[allow(clippy::too_many_arguments)]
fn write(photo: &Path, old: &[u8], before: &Jpeg, new: &[u8], after: &Jpeg, changes: Vec<Change>, xmp: &[XmpField], journal: &Journal) -> Result<Written, Problem> {
    let ticket = journal.record(photo, old, old.len() - before.tail.len(), new, new.len() - after.tail.len()).map_err(|e| not_edited(photo, e))?;
    let checked = replace::replace(photo, new, |temp| check(photo, temp, new, before, &changes, xmp));
    if let Err(e) = checked {
        journal.forget(&ticket);
        return Err(not_edited(photo, e));
    }
    Ok(Written { ticket, changes })
}

/// The checks before a photo is replaced (record 0029): the file on the disk is the one meant; its
/// image data and every segment not edited are byte for byte the same; read again, every detail but
/// those asked is the same and those asked read as written; and it opens, and makes its thumbnail.
fn check(photo: &Path, temp: &Path, new: &[u8], before: &Jpeg, changes: &[Change], xmp: &[XmpField]) -> Result<(), String> {
    let on_disk = std::fs::read(temp).map_err(|e| format!("can't be read back: {e}"))?;
    if on_disk != new {
        return Err("wasn't written to the disk as it should be".into());
    }
    let written = jpeg::parse(&on_disk)?;
    if written.tail != before.tail {
        return Err("would have its image changed".into());
    }
    // The segments not edited, in order, the same; an EXIF segment made is among those edited.
    let kept = |jpeg: &Jpeg| {
        let edited = [jpeg.exif(), jpeg.xmp(), jpeg.photoshop()];
        jpeg.segments.iter().enumerate().filter(|(i, _)| !edited.contains(&Some(*i))).map(|(_, s)| s.clone()).collect::<Vec<_>>()
    };
    if kept(&written) != kept(before) {
        return Err("would have a part changed that wasn't asked".into());
    }

    let fields = |path: &Path| metadata::read(path).map(|d| d.fields).map_err(|e| format!("can't be read again: {e}"));
    let (was, now) = (fields(photo)?, fields(temp)?);
    let asked = |f: &Field| changes.iter().any(|c| c.group == f.group && c.name == f.name) || (f.group.starts_with("XMP") && xmp.iter().any(|(_, p, n, _)| f.name == format!("{p}:{n}")));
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
        let read = now.iter().find(|f| f.group == c.group && f.name == c.name).map(|f| as_text(&f.value));
        if read != c.after {
            return Err(format!("reads {} as {read:?}, not as written", c.name));
        }
    }
    if changes.iter().any(|c| c.group.starts_with("XMP")) {
        let packet = written.xmp().and_then(|i| String::from_utf8(written.segments[i].data[XMP_SIGNATURE.len()..].to_vec()).ok()).and_then(|t| Packet::parse(t).ok()).ok_or("has its XMP packet unreadable")?;
        for c in changes.iter().filter(|c| c.group.starts_with("XMP")) {
            let (uri, _, name, _) = xmp.iter().find(|(_, p, n, _)| c.name == format!("{p}:{n}")).ok_or("has an XMP detail it didn't ask")?;
            if packet.get(uri, name) != c.after {
                return Err(format!("reads {} not as written", c.name));
            }
        }
    }
    let opened = ImageFileReader.read(temp, Want::AtLeast(256)).map_err(|e| format!("doesn't open: {e}"))?;
    make_thumbnail(&opened).map_err(|e| format!("makes no thumbnail: {e}"))?;
    Ok(())
}

/// A value as the reader gives it, as text, numbers apart by commas, as `Change` holds them.
fn as_text(value: &Json) -> String {
    match value {
        Json::String(s) => s.clone(),
        Json::Number(n) => n.as_f64().map(|v| v.to_string()).unwrap_or_else(|| n.to_string()),
        Json::Array(list) => list.iter().map(as_text).collect::<Vec<_>>().join(","),
        other => other.to_string(),
    }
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
