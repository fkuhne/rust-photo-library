//! A photo's details written into its file, at the photographer's word (PhotoExif's record 0012,
//! the library's records 0029 to 0033, PhotoMatch's records 0086 and 0096 to 0100): a JPEG's, a
//! DNG's or a HEIC's: a time shifted, set (record 0040) or removed (record 0044), a position set, a
//! title, caption, author or copyright written, a location removed, a camera's detail set (record
//! 0037).
//! Only the details asked change; the image data and every other detail stay byte for byte. A new file is written
//! beside the photo, checked, then put in its place; the journal keeps what undo needs.

mod bare;
mod camera;
mod details;
mod exif;
mod heif;
mod iptc;
mod jpeg;
mod journal;
mod md5;
mod replace;
mod time;

pub use bare::{Kept, Saved, copies_without_details, save_without_details, without_details};
pub use camera::set_camera;
pub use journal::Journal;

use std::collections::BTreeMap;
use std::path::Path;

use serde::Serialize;
use serde_json::Value as Json;
use xmp_toolkit::xmp_ns;

use crate::metadata::{self, Field};
use crate::gps;
use crate::location;
use crate::photo::{PhotoReader, Position, Readers, Want, has_extension};
use crate::problem::Problem;

/// How far Shift Time moves a time, in seconds.
pub use crate::sidecar::Seconds;
use crate::thumbs::make_thumbnail;
use crate::xmp_text::{Packet, Value};
use crate::texts::{self, Text};
use details::Details;
use exif::Dir;
use jpeg::Jpeg;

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

/// Whether PhotoMatch writes this file's details into it, by its name: a JPEG, a DNG or a HEIC
/// (records 0029, 0033 and 0034). A RAW file's go into its sidecar.
pub fn writes_into(path: &Path) -> bool {
    has_extension(path, &["jpg", "jpeg", "dng", "heic", "heif"])
}

/// Whether a file is a JPEG, by its name.
pub fn is_jpeg(path: &Path) -> bool {
    has_extension(path, &["jpg", "jpeg"])
}

/// The file's bytes and its details, if PhotoMatch writes into it.
fn open(photo: &Path) -> Result<(Vec<u8>, Details), Problem> {
    if !writes_into(photo) {
        return Err(not_edited(photo, "isn't a kind of file PhotoMatch writes details into yet"));
    }
    let old = std::fs::read(photo).map_err(|e| Problem::reading(photo, e))?;
    let details = Details::parse(&old).map_err(|e| not_edited(photo, e))?;
    Ok((old, details))
}

/// An XMP packet's text, read for editing.
fn packet_of(text: &str) -> Result<Packet, String> {
    Packet::parse(text.to_string()).map_err(|e| format!("has an XMP packet PhotoMatch can't read ({e})"))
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

/// Moves a photo's capture time `by` so many seconds, later or, below zero, earlier, in every copy it holds:
/// EXIF's, IFD0's too where a TIFF-EP file such as a Leica DNG keeps one, XMP's and IPTC's; with
/// `zone` (`+05:30`), the time zone recorded too. Each copy moves from its own value, keeping its
/// own form. A JPEG or a DNG.
pub fn shift_time(photo: &Path, by: Seconds, zone: Option<&str>, journal: &Journal) -> Result<Written, Problem> {
    let fail = |cause: String| not_edited(photo, cause);
    let (old, mut d) = open(photo)?;
    let mut changes = Vec::new();
    let change = |group: &str, name: &str, before: Option<String>, after: &str| Change { group: group.into(), name: name.into(), before, after: Some(after.into()) };

    if let Some(block) = d.exif.as_mut() {
        for (tag, name, zone_tag, zone_name) in EXIF_TIMES {
            let had = block.ascii(Dir::Exif, tag).is_some();
            for (dir, group) in [(Dir::Exif, "ExifIFD"), (Dir::Ifd0, "IFD0")] {
                let Some(was) = block.ascii(dir, tag) else { continue };
                let Some(now) = time::exif(&was, by) else { continue };
                if now != was {
                    block.set_ascii(dir, tag, &now).map_err(fail)?;
                    changes.push(change(group, name, Some(was), &now));
                }
            }
            if let (Some(z), true) = (zone, had) {
                let was = block.ascii(Dir::Exif, zone_tag);
                if was.as_deref() != Some(z) {
                    block.set_ascii(Dir::Exif, zone_tag, z).map_err(fail)?;
                    changes.push(change("ExifIFD", zone_name, was, z));
                }
            }
        }
    }

    if let Some(text) = d.xmp.clone() {
        let mut packet = packet_of(&text).map_err(fail)?;
        let mut edited = false;
        for (uri, prefix, name, group) in XMP_TIMES {
            let Some(was) = packet.get(uri, name) else { continue };
            let Some(now) = time::xmp(&was, by, zone) else { continue };
            if now != was {
                packet.set(uri, prefix, name, &Value::Text(now.clone())).map_err(fail)?;
                changes.push(change(group, &format!("{prefix}:{name}"), Some(was), &now));
                edited = true;
            }
        }
        if edited {
            d.xmp = Some(same_size(&text, packet.text()));
        }
    }

    if let Some(sets) = d.iptc.as_mut() {
        for (date_n, date_name, time_n, time_name) in IPTC_TIMES {
            let (Some(date), Some(clock)) = (sets.get(2, date_n), sets.get(2, time_n)) else { continue };
            let Some((new_date, new_clock)) = time::iptc(&date, &clock, by, zone) else { continue };
            for (n, name, was, now) in [(date_n, date_name, date, new_date), (time_n, time_name, clock, new_clock)] {
                if now != was {
                    sets.set(2, n, &now);
                    changes.push(change("IPTC", name, Some(was), &now));
                }
            }
        }
    }

    if changes.is_empty() {
        return Err(fail("has no capture time to move".into()));
    }
    write(photo, &old, d, changes, &XMP_TIMES, journal)
}

/// The XMP copies of the time taken that Set Time writes, where the packet holds them.
const XMP_TAKEN: [XmpField; 2] = [(xmp_ns::EXIF, "exif", "DateTimeOriginal", "XMP-exif"), (PHOTOSHOP, "photoshop", "DateCreated", "XMP-photoshop")];
/// EXIF's fraction of a second of the time taken, which a time set leaves no longer true.
const SUBSEC_ORIGINAL: (u16, &str) = (0x9291, "SubSecTimeOriginal");

/// Sets a photo's capture time to `at`, `YYYY-MM-DD HH:MM:SS`, whether or not it has one (the
/// library's record 0040, PhotoMatch's record 0110):
/// - **the time taken,** in every copy the file holds: EXIF's DateTimeOriginal, made where missing,
///   with the EXIF block where the file has none; IFD0's, where a TIFF-EP file such as a Leica DNG
///   keeps one; XMP's `exif:DateTimeOriginal` and `photoshop:DateCreated`, and IPTC's date and time
///   created, where the file holds them; EXIF's fraction of a second removed, as it was the old
///   time's;
/// - **the time digitized only where the file has none,** EXIF's CreateDate, so that a scan keeps
///   the day it was scanned;
/// - **with `zone`** (`+05:30`), the zone recorded with the time taken, and with the time digitized
///   where it's made; without, a zone the file holds stays.
///
/// A JPEG, a DNG or a HEIC; `None` where the file has that time already.
pub fn set_time(photo: &Path, at: &str, zone: Option<&str>, journal: &Journal) -> Result<Option<Written>, Problem> {
    let fail = |cause: String| not_edited(photo, cause);
    if crate::sidecar::shift_time(at, Seconds(0)).as_deref() != Some(at) {
        return Err(fail(format!("can't be given the time {at:?}, which isn't a date and time")));
    }
    if let Some(z) = zone.filter(|z| !time::zone_ok(z)) {
        return Err(fail(format!("can't be given the time zone {z:?}")));
    }
    let (old, mut d) = open(photo)?;
    let mut changes = Vec::new();
    let change = |group: &str, name: &str, before: Option<String>, after: Option<String>| Change { group: group.into(), name: name.into(), before, after };
    let exif_at = format!("{}:{}:{}", &at[0..4], &at[5..7], &at[8..]);

    let packet = d.xmp.as_deref().map(packet_of).transpose().map_err(fail)?;
    let digitized_in_xmp = packet.as_ref().is_some_and(|p| p.get(xmp_ns::XMP, "CreateDate").is_some() || p.get(xmp_ns::EXIF, "DateTimeDigitized").is_some());

    let block = d.exif_made().map_err(fail)?;
    let (taken, taken_name, taken_zone, taken_zone_name) = EXIF_TIMES[0];
    let (digitized, digitized_name, digitized_zone, digitized_zone_name) = EXIF_TIMES[1];
    let was = block.ascii(Dir::Exif, taken);
    if was.as_deref() != Some(exif_at.as_str()) {
        block.set_ascii(Dir::Exif, taken, &exif_at).map_err(fail)?;
        changes.push(change("ExifIFD", taken_name, was, Some(exif_at.clone())));
        let fraction = block.ascii(Dir::Exif, SUBSEC_ORIGINAL.0);
        if block.remove(Dir::Exif, SUBSEC_ORIGINAL.0).map_err(fail)? {
            changes.push(change("ExifIFD", SUBSEC_ORIGINAL.1, fraction, None));
        }
    }
    if let Some(was) = block.ascii(Dir::Ifd0, taken).filter(|w| *w != exif_at) {
        block.set_ascii(Dir::Ifd0, taken, &exif_at).map_err(fail)?;
        changes.push(change("IFD0", taken_name, Some(was), Some(exif_at.clone())));
    }
    if let Some(z) = zone {
        let was = block.ascii(Dir::Exif, taken_zone);
        if was.as_deref() != Some(z) {
            block.set_ascii(Dir::Exif, taken_zone, z).map_err(fail)?;
            changes.push(change("ExifIFD", taken_zone_name, was, Some(z.into())));
        }
    }
    if block.ascii(Dir::Exif, digitized).is_none() && !digitized_in_xmp {
        block.set_ascii(Dir::Exif, digitized, &exif_at).map_err(fail)?;
        changes.push(change("ExifIFD", digitized_name, None, Some(exif_at.clone())));
        if let Some(z) = zone {
            let was = block.ascii(Dir::Exif, digitized_zone);
            block.set_ascii(Dir::Exif, digitized_zone, z).map_err(fail)?;
            changes.push(change("ExifIFD", digitized_zone_name, was, Some(z.into())));
        }
    }

    if let (Some(text), Some(mut packet)) = (d.xmp.clone(), packet) {
        let mut edited = false;
        for (uri, prefix, name, group) in XMP_TAKEN {
            let Some(was) = packet.get(uri, name) else { continue };
            let now = time::xmp_set(&was, at, zone);
            if now != was {
                packet.set(uri, prefix, name, &Value::Text(now.clone())).map_err(fail)?;
                changes.push(change(group, &format!("{prefix}:{name}"), Some(was), Some(now)));
                edited = true;
            }
        }
        if edited {
            d.xmp = Some(same_size(&text, packet.text()));
        }
    }

    if let Some(sets) = d.iptc.as_mut() {
        let (date_n, date_name, time_n, time_name) = IPTC_TIMES[0];
        let (was_date, was_time) = (sets.get(2, date_n), sets.get(2, time_n));
        if was_date.is_some() || was_time.is_some() {
            let (date, clock) = time::iptc_set(was_time.as_deref(), at, zone);
            for (n, name, was, now) in [(date_n, date_name, was_date, date), (time_n, time_name, was_time, clock)] {
                if was.as_deref() != Some(now.as_str()) {
                    sets.set(2, n, &now);
                    changes.push(change("IPTC", name, was, Some(now)));
                }
            }
        }
    }

    if changes.is_empty() {
        return Ok(None);
    }
    write(photo, &old, d, changes, &XMP_TAKEN, journal).map(Some)
}

/// EXIF's dates of a photo's making, as the reader names them: the time modified, taken and
/// digitized, their zones and their fractions of a second (ExifTool's EXIF tags). Each is taken out
/// of IFD0, the Exif directory and IFD1, wherever a file keeps it.
const EXIF_DATES: [(u16, &str); 9] = [
    (0x0132, "DateTime"),
    (0x9003, "DateTimeOriginal"),
    (0x9004, "DateTimeDigitized"),
    (0x9010, "OffsetTime"),
    (0x9011, "OffsetTimeOriginal"),
    (0x9012, "OffsetTimeDigitized"),
    (0x9290, "SubSecTime"),
    (0x9291, "SubSecTimeOriginal"),
    (0x9292, "SubSecTimeDigitized"),
];
/// GPS's date and time stamps, the moment of the position in UTC; the position stays.
const GPS_DATES: [(u16, &str); 2] = [(0x0007, "GPSTimeStamp"), (0x001D, "GPSDateStamp")];
/// XMP's dates of a photo's making: the time taken, digitized, modified and its details modified,
/// the GPS moment, and TIFF's copy of the time modified.
const XMP_DATES: [XmpField; 8] = [
    (xmp_ns::EXIF, "exif", "DateTimeOriginal", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "DateTimeDigitized", "XMP-exif"),
    (xmp_ns::EXIF, "exif", "GPSTimeStamp", "XMP-exif"),
    (xmp_ns::XMP, "xmp", "CreateDate", "XMP-xmp"),
    (xmp_ns::XMP, "xmp", "ModifyDate", "XMP-xmp"),
    (xmp_ns::XMP, "xmp", "MetadataDate", "XMP-xmp"),
    (PHOTOSHOP, "photoshop", "DateCreated", "XMP-photoshop"),
    (xmp_ns::TIFF, "tiff", "DateTime", "XMP-tiff"),
];

/// Removes every date of a photo's making (the library's record 0044, PhotoMatch's record 0116):
/// EXIF's time taken, digitized and modified, with their zones and fractions of a second, from
/// IFD0, the Exif directory and the thumbnail's IFD1; GPS's date and time stamps, its position
/// kept; XMP's times taken, digitized and modified, its details' date and its GPS moment; IPTC's
/// date and time created and digital creation date and time. A value removed is zeroed where it
/// lay. The edit history, an ICC profile's date and the maker notes stay. `None` where the file
/// holds none of them. A JPEG, a DNG or a HEIC.
pub fn remove_time(photo: &Path, journal: &Journal) -> Result<Option<Written>, Problem> {
    let fail = |cause: String| not_edited(photo, cause);
    let (old, mut d) = open(photo)?;
    let mut changes = Vec::new();
    let removed = |group: &str, name: &str, before: Option<String>| Change { group: group.into(), name: name.into(), before, after: None };

    if let Some(block) = d.exif.as_mut() {
        for (dir, group) in [(Dir::Ifd0, "IFD0"), (Dir::Exif, "ExifIFD"), (Dir::Ifd1, "IFD1")] {
            for (tag, name) in EXIF_DATES {
                let was = block.ascii(dir, tag);
                if block.remove(dir, tag).map_err(fail)? {
                    changes.push(removed(group, name, was));
                }
            }
        }
        for (tag, name) in GPS_DATES {
            let was = block.ascii(Dir::Gps, tag).or_else(|| block.rationals(Dir::Gps, tag).map(|r| numbers(&r.iter().map(ratio).collect::<Vec<_>>())));
            if block.remove(Dir::Gps, tag).map_err(fail)? {
                changes.push(removed("GPS", name, was));
            }
        }
    }

    if let Some(text) = d.xmp.clone() {
        let mut packet = packet_of(&text).map_err(fail)?;
        let mut edited = false;
        for (uri, prefix, name, group) in XMP_DATES {
            let copies = packet.raws(uri, name);
            if copies.is_empty() {
                continue;
            }
            let was = packet.value(uri, name).map(|v| v.text()).unwrap_or_else(|| copies[0].text.clone());
            packet.remove(uri, name).map_err(fail)?;
            changes.push(removed(group, &format!("{prefix}:{name}"), Some(was)));
            edited = true;
        }
        if edited {
            d.xmp = Some(same_size(&text, packet.text()));
        }
    }

    if let Some(sets) = d.iptc.as_mut() {
        for (date_n, date_name, time_n, time_name) in IPTC_TIMES {
            for (n, name) in [(date_n, date_name), (time_n, time_name)] {
                let was = sets.get(2, n);
                if sets.remove(2, n) {
                    changes.push(removed("IPTC", name, was));
                }
            }
        }
    }

    if changes.is_empty() {
        return Ok(None);
    }
    write(photo, &old, d, changes, &XMP_DATES, journal).map(Some)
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

/// Sets a photo's position to `at` (record 0030): in EXIF's GPS directory, made where there's none,
/// and a JPEG's EXIF block made where there's none; in XMP where the packet holds a position
/// already. Its altitude is removed, as it belonged to the old position; every other GPS detail is
/// kept. A JPEG or a DNG.
pub fn set_position(photo: &Path, at: Position, journal: &Journal) -> Result<Written, Problem> {
    let fail = |cause: String| not_edited(photo, cause);
    let (old, mut d) = open(photo)?;
    let mut changes = Vec::new();
    let change = |name: &str, before: Option<String>, after: Option<String>| Change { group: "GPS".into(), name: name.into(), before, after };

    let block = d.exif_made().map_err(fail)?;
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

    if let Some(text) = d.xmp.clone() {
        let mut packet = packet_of(&text).map_err(fail)?;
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
            d.xmp = Some(same_size(&text, packet.text()));
        }
    }

    write(photo, &old, d, changes, &XMP_PLACE, journal)
}

/// The XMP properties a text may be written in, for the checks.
fn xmp_of(text: Text) -> &'static [XmpField] {
    const TITLE: [XmpField; 1] = [(xmp_ns::DC, "dc", "title", "XMP-dc")];
    const CAPTION: [XmpField; 2] = [(xmp_ns::DC, "dc", "description", "XMP-dc"), (xmp_ns::TIFF, "tiff", "ImageDescription", "XMP-tiff")];
    const AUTHOR: [XmpField; 2] = [(xmp_ns::DC, "dc", "creator", "XMP-dc"), (xmp_ns::TIFF, "tiff", "Artist", "XMP-tiff")];
    const COPYRIGHT: [XmpField; 2] = [(xmp_ns::DC, "dc", "rights", "XMP-dc"), (xmp_ns::TIFF, "tiff", "Copyright", "XMP-tiff")];
    match text {
        Text::Title => &TITLE,
        Text::Caption => &CAPTION,
        Text::Author => &AUTHOR,
        Text::Copyright => &COPYRIGHT,
    }
}

/// Text as Windows' own EXIF fields hold it: UCS-2, little-endian, ending in a NUL.
fn ucs2(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).chain([0, 0]).collect()
}

fn from_ucs2(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
    String::from_utf16_lossy(&units).trim_end_matches('\0').to_string()
}

/// Writes a photo's title, caption, author or copyright (record 0031, PhotoMatch's record 0098):
/// `value`, trimmed, or, where it's `None` or blank, the text removed from every copy. XMP's Dublin
/// Core always, a packet made where there's none, and its TIFF copy where the packet has one; EXIF's
/// own copy, as UTF-8, the block made where there's none; EXIF 3.0's and Windows' where the file has
/// them; IPTC's where the file has IPTC, cut to its bytes, the block marked UTF-8 where its text was
/// all ASCII and the value isn't, the old copy removed where the block's text is in another
/// encoding and the value isn't ASCII. `None` where the file holds the value already everywhere. A
/// JPEG or a DNG.
pub fn set_text(photo: &Path, text: Text, value: Option<&str>, journal: &Journal) -> Result<Option<Written>, Problem> {
    let (old, mut d) = open(photo)?;
    let changes = put_text(&mut d, text, value).map_err(|cause| not_edited(photo, cause))?;
    if changes.is_empty() {
        return Ok(None);
    }
    write(photo, &old, d, changes, xmp_of(text), journal).map(Some)
}

/// `set_text`'s work on a file's details in memory: what changed, none where every copy holds the
/// value already.
fn put_text(d: &mut Details, text: Text, value: Option<&str>) -> Result<Vec<Change>, String> {
    let value = texts::cleaned(value);
    let copies = text.copies();
    let mut changes = Vec::new();
    let change = |group: &str, name: &str, before: Option<String>, after: Option<String>| Change { group: group.into(), name: name.into(), before, after };

    // EXIF: its own copy, made where there's none and the text has one; the others where they are.
    if d.exif.is_some() || (value.is_some() && copies.exif.is_some()) {
        let block = d.exif_made()?;
        let ascii = [copies.exif.map(|c| (Dir::Ifd0, "IFD0", c, true)), copies.exif3.map(|c| (Dir::Exif, "ExifIFD", c, false))];
        for (dir, group, (tag, name), always) in ascii.into_iter().flatten() {
            let was = block.ascii(dir, tag);
            if !always && was.is_none() {
                continue;
            }
            match value {
                Some(v) if was.as_deref() != Some(v) => {
                    block.set_ascii(dir, tag, v)?;
                    changes.push(change(group, name, was, Some(v.into())));
                }
                None if block.remove(dir, tag)? => {
                    changes.push(change(group, name, was, None));
                }
                _ => {}
            }
        }
        if let Some((tag, name)) = copies.windows {
            if let Some(bytes) = block.bytes_of(Dir::Ifd0, tag) {
                let was = from_ucs2(&bytes);
                match value {
                    Some(v) if was != v => block.set_bytes(Dir::Ifd0, tag, &ucs2(v))?,
                    None => _ = block.remove(Dir::Ifd0, tag)?,
                    _ => {}
                }
                if value != Some(was.as_str()) {
                    changes.push(change("IFD0", name, Some(was), value.map(str::to_string)));
                }
            }
        }
    }

    // XMP: Dublin Core's always, a packet made where there's none; the TIFF copy where it is.
    if d.xmp.is_some() || value.is_some() {
        let made = d.xmp_made();
        let old_text = d.xmp.clone().unwrap_or_default();
        let mut packet = packet_of(&old_text)?;
        let mut edited = false;
        for (k, (uri, prefix, name, group)) in xmp_of(text).iter().enumerate() {
            let was = packet.value(uri, name);
            let now = match (k, value) {
                (_, None) => None,
                (0, Some(v)) => Some(if copies.list { Value::Seq(vec![v.into()]) } else { Value::Alt(v.into()) }),
                (_, Some(v)) => match &was {
                    Some(Value::Alt(_)) => Some(Value::Alt(v.into())),
                    Some(Value::Seq(_)) => Some(Value::Seq(vec![v.into()])),
                    Some(Value::Bag(_)) => Some(Value::Bag(vec![v.into()])),
                    Some(Value::Text(_)) => Some(Value::Text(v.into())),
                    None => continue,
                },
            };
            if was == now {
                continue;
            }
            match &now {
                Some(v) => packet.set(uri, prefix, name, v)?,
                None => packet.remove(uri, name)?,
            }
            changes.push(change(group, &format!("{prefix}:{name}"), was.map(|v| v.text()), now.map(|v| v.text())));
            edited = true;
        }
        if edited {
            d.xmp = Some(same_size(&old_text, packet.text()));
        } else if made {
            d.xmp_unmade();
        }
    }

    // IPTC, where the file has it.
    if let Some(sets) = d.iptc.as_mut() {
        {
            let (number, name, max) = copies.iptc;
            let was = sets.texts(2, number);
            let before_text = (!was.is_empty()).then(|| was.join(","));
            match value {
                None => {
                    if sets.remove(2, number) {
                        changes.push(change("IPTC", name, before_text, None));
                    }
                }
                Some(v) => {
                    let v = texts::cut(v, max).trim_end();
                    let utf8 = sets.says_utf8();
                    if !v.is_ascii() && !utf8 && !sets.text_is_ascii(number) {
                        // Other text in an encoding the block doesn't name: the old copy goes, as
                        // the new one can't be written beside it.
                        if sets.remove(2, number) {
                            changes.push(change("IPTC", name, before_text, None));
                        }
                    } else if was.len() != 1 || was[0] != v {
                        if !v.is_ascii() && !utf8 {
                            for (marker, value) in sets.mark_utf8() {
                                changes.push(change("IPTC", marker, None, Some(value)));
                            }
                        }
                        sets.put(2, number, v.as_bytes());
                        changes.push(change("IPTC", name, before_text, Some(v.into())));
                    }
                }
            }
        }
    }

    Ok(changes)
}

/// Removes a photo's location (record 0032, PhotoMatch's record 0099): EXIF's whole GPS directory,
/// its values zeroed where they lay; XMP's GPS fields, the place's name and DJI's position; IPTC's
/// place names, where the file has IPTC. `None` where it holds none: a GPS directory with only its
/// version, or none at all, and no name. A JPEG or a DNG.
pub fn remove_location(photo: &Path, journal: &Journal) -> Result<Option<Written>, Problem> {
    let fail = |cause: String| not_edited(photo, cause);
    let (old, mut d) = open(photo)?;
    let mut changes = Vec::new();
    let removed = |group: &str, name: &str, before: Option<String>| Change { group: group.into(), name: name.into(), before, after: None };

    if let Some(block) = d.exif.as_mut() {
        if block.tags(Dir::Gps).iter().any(|&tag| tag != GPS_VERSION.0) {
            // Each GPS detail as the reader names it, for the checks and for the photographer.
            let fields = metadata::read(photo).map_err(|e| fail(format!("can't be read: {e}")))?.fields;
            changes.extend(fields.iter().filter(|f| f.group == "GPS").map(|f| removed("GPS", &f.name, Some(as_text(&f.value)))));
            block.drop_dir(Dir::Gps).map_err(fail)?;
        }
    }

    if let Some(text) = d.xmp.clone() {
        let mut packet = packet_of(&text).map_err(fail)?;
        let mut edited = false;
        for (uri, prefix, name, group) in location::XMP {
            let copies = packet.raws(uri, name);
            if copies.is_empty() {
                continue;
            }
            let was = packet.value(uri, name).map(|v| v.text()).unwrap_or_else(|| copies[0].text.clone());
            packet.remove(uri, name).map_err(fail)?;
            changes.push(removed(group, &format!("{prefix}:{name}"), Some(was)));
            edited = true;
        }
        if edited {
            d.xmp = Some(same_size(&text, packet.text()));
        }
    }

    if let Some(sets) = d.iptc.as_mut() {
        for (number, name) in location::IPTC {
            let was = sets.texts(2, number).join(",");
            if sets.remove(2, number) {
                changes.push(removed("IPTC", name, Some(was)));
            }
        }
    }

    if changes.is_empty() {
        return Ok(None);
    }
    write(photo, &old, d, changes, &location::XMP, journal).map(Some)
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
fn write(photo: &Path, old: &[u8], details: Details, changes: Vec<Change>, xmp: &[XmpField], journal: &Journal) -> Result<Written, Problem> {
    let fail = |cause: String| not_edited(photo, cause);
    let (new, windows, kept) = details.assemble(old).map_err(fail)?;
    let ticket = journal.record(photo, old, &new, &windows).map_err(fail)?;
    let checked = replace::replace(photo, &new, |temp| check(photo, temp, old, &new, &kept, &changes, xmp));
    if let Err(e) = checked {
        journal.forget(&ticket);
        return Err(fail(e));
    }
    Ok(Written { ticket, changes })
}

/// The checks before a photo is replaced (records 0029, 0033 and 0034): the file on the disk is the
/// one meant; its image data byte for byte the same, a JPEG's segments not edited too, a TIFF's
/// strips, tiles, maker notes and private data where they lay, a HEIF file's other items where
/// they now lie, `kept` as `(start in old, start in new, length)`; read again, every detail but
/// those asked is the same and those asked read as written; and it opens, and makes its thumbnail.
fn check(photo: &Path, temp: &Path, old: &[u8], new: &[u8], kept: &[(usize, usize, usize)], changes: &[Change], xmp: &[XmpField]) -> Result<(), String> {
    if !same_on_disk(temp, new).map_err(|e| format!("can't be read back: {e}"))? {
        return Err("wasn't written to the disk as it should be".into());
    }
    // What's on the disk is `new`, byte for byte: read from it from here on.
    let on_disk = new;
    if old.starts_with(&[0xFF, 0xD8]) {
        let (before, written) = (jpeg::parse(old)?, jpeg::parse(on_disk)?);
        if written.tail != before.tail {
            return Err("would have its image changed".into());
        }
        // The segments not edited, in order, the same; an EXIF segment made is among those edited.
        let not_edited = |jpeg: &Jpeg| {
            let edited = [jpeg.exif(), jpeg.xmp(), jpeg.photoshop()];
            jpeg.segments.iter().enumerate().filter(|(i, _)| !edited.contains(&Some(*i))).map(|(_, s)| s.clone()).collect::<Vec<_>>()
        };
        if not_edited(&written) != not_edited(&before) {
            return Err("would have a part changed that wasn't asked".into());
        }
    }
    if kept.iter().any(|&(at, now, len)| on_disk.get(now..now + len) != Some(&old[at..at + len])) {
        return Err("would have its image changed".into());
    }

    let fields = |path: &Path| metadata::read(path).map(|d| d.fields).map_err(|e| format!("can't be read again: {e}"));
    let (was, now) = (fields(photo)?, fields(temp)?);
    // A TIFF's XMP packet and IPTC block are fields of IFD0 too, changed with what they hold.
    let (xmp_asked, iptc_asked) = (changes.iter().any(|c| c.group.starts_with("XMP")), changes.iter().any(|c| c.group == "IPTC"));
    let asked = |f: &Field| {
        changes.iter().any(|c| c.group == f.group && c.name == f.name)
            || (f.group.starts_with("XMP") && xmp.iter().any(|(_, p, n, _)| f.name == format!("{p}:{n}")))
            || (f.group == "IFD0" && ((f.name == "XMLPacket" && xmp_asked) || (f.name == "IPTC-NAA" && iptc_asked)))
    };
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
        let text = details::xmp_in(on_disk)?.ok_or("has its XMP packet unreadable")?;
        let packet = Packet::parse(text).map_err(|_| "has its XMP packet unreadable")?;
        for c in changes.iter().filter(|c| c.group.starts_with("XMP")) {
            let (uri, _, name, _) = xmp.iter().find(|(_, p, n, _)| c.name == format!("{p}:{n}")).ok_or("has an XMP detail it didn't ask")?;
            if packet.value(uri, name).map(|v| v.text()) != c.after {
                return Err(format!("reads {} not as written", c.name));
            }
        }
    }
    let opened = match Readers.read(temp, Want::AtLeast(256)) {
        Ok(opened) => opened,
        // A HEIC that Windows can't decode without its extension couldn't be opened before either:
        // its image items, byte for byte, and its details, read again, are what's checked.
        Err(Problem::NeedsWindowsExtension { .. }) if matches!(Readers.read(photo, Want::AtLeast(256)), Err(Problem::NeedsWindowsExtension { .. })) => return Ok(()),
        Err(e) => return Err(format!("doesn't open: {e}")),
    };
    make_thumbnail(&opened).map_err(|e| format!("makes no thumbnail: {e}"))?;
    Ok(())
}

/// Whether the file at `path` holds `bytes`, read back a megabyte at a time rather than whole, as a
/// DNG may be large.
fn same_on_disk(path: &Path, bytes: &[u8]) -> std::io::Result<bool> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    if file.metadata()?.len() != bytes.len() as u64 {
        return Ok(false);
    }
    let mut chunk = vec![0u8; 1 << 20];
    let mut at = 0;
    while at < bytes.len() {
        let n = (bytes.len() - at).min(chunk.len());
        file.read_exact(&mut chunk[..n])?;
        if chunk[..n] != bytes[at..at + n] {
            return Ok(false);
        }
        at += n;
    }
    Ok(true)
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
    let (entry, before_apart, after_apart) = journal.load(ticket).map_err(fail)?;
    let (from, to) = if back { (&entry.after, &entry.before) } else { (&entry.before, &entry.after) };
    let current = std::fs::read(photo).map_err(|e| Problem::reading(photo, e))?;
    if current.len() as u64 != from.size || journal::hash(&current) != from.hash {
        return Err(fail("has changed since, so it's left as it is".into()));
    }
    let new = if back {
        journal::rebuild(&before_apart, &current, &entry.shared, |s| s.before, |s| s.after)
    } else {
        journal::rebuild(&after_apart, &current, &entry.shared, |s| s.after, |s| s.before)
    };
    let Some(new) = new else { return Err(fail("can't be put back as it was".into())) };
    if new.len() as u64 != to.size || journal::hash(&new) != to.hash {
        return Err(fail("can't be put back as it was".into()));
    }
    replace::replace(photo, &new, |temp| if std::fs::read(temp).is_ok_and(|b| b == new) { Ok(()) } else { Err("wasn't written to the disk as it should be".into()) }).map_err(fail)
}

#[cfg(test)]
mod tests;
