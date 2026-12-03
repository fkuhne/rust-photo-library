//! A TIFF block, as EXIF and most RAW formats lay out their details: a header, then directories of
//! 12-byte entries, each a tag, a type, a count and its value or the value's offset (TIFF 6.0,
//! section 2). Every entry becomes a field, with the offset of its value in the file; the pointers
//! to the Exif, GPS, Interoperability and Sub directories are followed (record 0026).

use std::collections::{HashSet, VecDeque};

use serde_json::{Value, json};

use super::source::{MAX_READ, Source, Window};
use super::tags::{self, Table};
use super::{Field, Found, containers, iptc, xmp};

/// Where a block's first directory goes: IFD0, then the chain of IFD1, IFD2 and on; or one
/// directory alone, as CR3 keeps its Exif and GPS directories each in a TIFF block of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum First {
    Chain,
    Only(&'static str),
}

/// Directories read in one block at most, and entries in one directory: past these, the block is
/// taken to be damaged.
const MAX_DIRS: usize = 256;
const MAX_ENTRIES: usize = 4096;
/// Numbers listed one by one in a value; a longer list, such as a RAW file's strip offsets, is
/// summarised by its count.
const MAX_NUMBERS: u64 = 256;
/// Text longer than this is summarised.
const MAX_TEXT: u64 = 1 << 16;

/// TIFF's own signature, 42; Olympus's ORF, "RO" and "RS"; Panasonic's RW2, 0x55.
const MAGICS: [u16; 4] = [42, 0x4F52, 0x5352, 0x55];

struct Reader<'a> {
    src: &'a mut dyn Source,
    /// Where the block's header lies in the file.
    origin: u64,
    little_endian: bool,
    /// Panasonic's RW2, whose IFD0 holds a JPEG with the EXIF.
    panasonic: bool,
}

impl Reader<'_> {
    fn u16(&self, b: &[u8]) -> u16 {
        let b = [b[0], b[1]];
        if self.little_endian { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) }
    }

    fn u32(&self, b: &[u8]) -> u32 {
        let b = [b[0], b[1], b[2], b[3]];
        if self.little_endian { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) }
    }
}

/// Reads a TIFF block: `src`'s offset 0 is its header, which lies at `origin` in the file.
pub(crate) fn read(src: &mut dyn Source, origin: u64, first: First, found: &mut Found) {
    let Ok(head) = src.read_at(0, 8) else {
        found.note("A TIFF block too short to read.");
        return;
    };
    let little_endian = match &head[0..2] {
        b"II" => true,
        b"MM" => false,
        _ => {
            found.note("A TIFF block with no byte order, not read.");
            return;
        }
    };
    let mut r = Reader { src, origin, little_endian, panasonic: false };
    match r.u16(&head[2..4]) {
        43 => {
            found.note("A BigTIFF block, not read yet.");
            return;
        }
        magic if MAGICS.contains(&magic) => r.panasonic = magic == 0x55,
        magic => {
            found.note(format!("A TIFF block with an unknown signature, {magic:#06x}, not read."));
            return;
        }
    }
    let ifd0 = u64::from(r.u32(&head[4..8]));
    walk(&mut r, ifd0, first, found);
}

/// One directory waiting to be read: where it is, its group, and whether its next pointer
/// continues the main chain.
struct Pending {
    offset: u64,
    group: String,
    chain: bool,
}

fn walk(r: &mut Reader, ifd0: u64, first: First, found: &mut Found) {
    let mut queue = VecDeque::new();
    match first {
        First::Chain => queue.push_back(Pending { offset: ifd0, group: "IFD0".into(), chain: true }),
        First::Only(group) => queue.push_back(Pending { offset: ifd0, group: group.into(), chain: false }),
    }
    let mut seen = HashSet::new();
    let mut chain = 0;
    let mut subs = 0;
    let mut dirs = 0;
    while let Some(dir) = queue.pop_front() {
        if dir.offset == 0 || !seen.insert(dir.offset) {
            continue;
        }
        dirs += 1;
        if dirs > MAX_DIRS {
            found.note(format!("More than {MAX_DIRS} directories in one TIFF block; the rest weren't read."));
            break;
        }
        let next = read_dir(r, &dir, &mut queue, &mut subs, found);
        if dir.chain && next != 0 {
            chain += 1;
            queue.push_back(Pending { offset: next, group: format!("IFD{chain}"), chain: true });
        }
    }
}

/// Reads one directory's entries into fields, queues the directories it points to, and returns its
/// next pointer, 0 for none.
fn read_dir(r: &mut Reader, dir: &Pending, queue: &mut VecDeque<Pending>, subs: &mut usize, found: &mut Found) -> u64 {
    let group = dir.group.as_str();
    let Ok(count) = r.src.read_at(dir.offset, 2).map(|b| usize::from(r.u16(&b))) else {
        found.note(format!("{group}'s directory lies outside the file."));
        return 0;
    };
    if count > MAX_ENTRIES {
        found.note(format!("{group} claims {count} entries; it wasn't read."));
        return 0;
    }
    let Ok(entries) = r.src.read_at(dir.offset + 2, count * 12) else {
        found.note(format!("{group}'s entries reach past the end of the file."));
        return 0;
    };
    let table = Table::of(group);
    for (i, entry) in entries.chunks_exact(12).enumerate() {
        let tag = r.u16(&entry[0..2]);
        let kind = r.u16(&entry[2..4]);
        let count = u64::from(r.u32(&entry[4..8]));
        let inline_at = dir.offset + 2 + i as u64 * 12 + 8;
        read_entry(r, group, table, Entry { tag, kind, count, raw: [entry[8], entry[9], entry[10], entry[11]], inline_at }, queue, subs, found);
    }
    r.src.read_at(dir.offset + 2 + count as u64 * 12, 4).map(|b| u64::from(r.u32(&b))).unwrap_or(0)
}

struct Entry {
    tag: u16,
    kind: u16,
    count: u64,
    /// The entry's last four bytes: the value itself, or its offset.
    raw: [u8; 4],
    /// Where those four bytes lie in the block.
    inline_at: u64,
}

/// The size of one value of a TIFF type, and its name.
fn type_of(kind: u16) -> Option<(u64, &'static str)> {
    Some(match kind {
        1 => (1, "byte"),
        2 => (1, "ascii"),
        3 => (2, "short"),
        4 => (4, "long"),
        5 => (8, "rational"),
        6 => (1, "sbyte"),
        7 => (1, "undefined"),
        8 => (2, "sshort"),
        9 => (4, "slong"),
        10 => (8, "srational"),
        11 => (4, "float"),
        12 => (8, "double"),
        13 => (4, "ifd"),
        _ => return None,
    })
}

#[allow(clippy::too_many_arguments)]
fn read_entry(r: &mut Reader, group: &str, table: Table, e: Entry, queue: &mut VecDeque<Pending>, subs: &mut usize, found: &mut Found) {
    let name = tags::name(table, e.tag);
    let Some((size, type_name)) = type_of(e.kind) else {
        found.fields.push(Field { group: group.into(), tag: Some(u32::from(e.tag)), name, kind: "unknown", count: Some(e.count as u32), value: Value::Null, at: Some(r.origin + e.inline_at) });
        return;
    };
    let total = size.saturating_mul(e.count);
    let at = if total <= 4 { e.inline_at } else { u64::from(r.u32(&e.raw)) };
    let main = table == Table::Main;

    // The pointers to other directories, which are followed, not listed.
    let pointer_to = match e.tag {
        0x8769 if main => Some("ExifIFD"),
        0x8825 if main => Some("GPS"),
        0xA005 if main => Some("InteropIFD"),
        _ => None,
    };
    if let Some(to) = pointer_to {
        queue.push_back(Pending { offset: u64::from(r.u32(&e.raw)), group: to.into(), chain: false });
        return;
    }
    if e.tag == 0x014A && main && (e.kind == 4 || e.kind == 13) {
        for offset in numbers(r, at, e.count, 4).into_iter().flatten() {
            let group = if *subs == 0 { "SubIFD".to_string() } else { format!("SubIFD{subs}") };
            *subs += 1;
            queue.push_back(Pending { offset, group, chain: false });
        }
        return;
    }

    let mut field = Field { group: group.into(), tag: Some(u32::from(e.tag)), name, kind: type_name, count: Some(e.count as u32), value: Value::Null, at: Some(r.origin + at) };

    // Blocks of other kinds inside the TIFF block: listed by their size, and read as what they are.
    let block = match (e.tag, main) {
        (0x927C, true) => Some("maker notes"),
        (0x02BC, true) => Some("xmp"),
        (0x83BB, true) => Some("iptc"),
        (0x8649, true) => Some("photoshop"),
        (0x8773, true) => Some("icc"),
        (0x002E, true) if r.panasonic && group == "IFD0" => Some("jpeg"),
        _ => None,
    };
    if let Some(block) = block {
        field.value = json!({ "bytes": total });
        found.fields.push(field);
        match block {
            "maker notes" => found.note("Maker notes are listed by their size, not decoded."),
            "icc" => {}
            "jpeg" => {
                let mut window = Window { inner: &mut *r.src, start: at, len: total };
                let mut inner = Found::default();
                containers::jpeg(&mut window, r.origin + at, &mut inner);
                // The embedded JPEG's directories, kept apart from the RW2's own by their group.
                for mut f in inner.fields {
                    f.group = format!("JpgFromRaw:{}", f.group);
                    found.fields.push(f);
                }
                inner.notes.into_iter().for_each(|n| found.note(n));
            }
            _ => match read_bytes(r, at, total) {
                Some(bytes) if block == "xmp" => xmp::read(&bytes, r.origin + at, found),
                Some(bytes) if block == "iptc" => iptc::read(&bytes, r.origin + at, found),
                Some(bytes) => iptc::from_photoshop(&bytes, r.origin + at, found),
                None => found.note(format!("{group}'s {} lies outside the file.", field_name(found))),
            },
        }
        return;
    }

    let summarise = total > MAX_READ as u64
        || (e.kind == 2 && e.count > MAX_TEXT)
        || (e.kind != 2 && e.kind != 7 && e.count > MAX_NUMBERS)
        || (e.kind == 7 && e.count > MAX_TEXT);
    field.value = if summarise {
        json!({ "bytes": total })
    } else {
        match read_bytes(r, at, total) {
            Some(bytes) => decode(e.tag, table, e.kind, e.count, &bytes, r.little_endian),
            None => {
                found.note(format!("Some of {group}'s values lie outside the file, and are shown empty."));
                Value::Null
            }
        }
    };
    found.fields.push(field);
}

/// The last field's name, for a note.
fn field_name(found: &Found) -> String {
    found.fields.last().map_or_else(String::new, |f| f.name.clone())
}

fn read_bytes(r: &mut Reader, at: u64, total: u64) -> Option<Vec<u8>> {
    r.src.read_at(at, usize::try_from(total).ok()?).ok()
}

/// `count` unsigned numbers of `size` bytes at `at`, or none if they can't be read.
fn numbers(r: &mut Reader, at: u64, count: u64, size: u64) -> Option<Vec<u64>> {
    if count > MAX_NUMBERS {
        return None;
    }
    let bytes = read_bytes(r, at, count * size)?;
    Some(bytes.chunks_exact(size as usize).map(|b| if size == 2 { u64::from(r.u16(b)) } else { u64::from(r.u32(b)) }).collect())
}

/// A value as JSON: text as a string; numbers as a number, or a list of them; a rational as its
/// decimal, null if its denominator is 0; an undefined value as text if it's printable, as EXIF's
/// version "0232" is, else as its bytes.
fn decode(tag: u16, table: Table, kind: u16, count: u64, bytes: &[u8], little_endian: bool) -> Value {
    let u16_at = |b: &[u8]| if little_endian { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) };
    let u32_at = |b: &[u8]| {
        let b = [b[0], b[1], b[2], b[3]];
        if little_endian { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) }
    };
    let comment = matches!((table, tag), (Table::Main, 0x9286) | (Table::Gps, 0x1B) | (Table::Gps, 0x1C));
    if table == Table::Main && (0x9C9B..=0x9C9F).contains(&tag) && kind == 1 {
        let units: Vec<u16> = bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
        return json!(String::from_utf16_lossy(&units).trim_end_matches('\0').to_string());
    }
    let values: Vec<Value> = match kind {
        2 => return text(bytes),
        7 if comment => return encoded_text(bytes),
        7 if printable(bytes) => return text(bytes),
        1 | 7 => bytes.iter().map(|&b| json!(b)).collect(),
        6 => bytes.iter().map(|&b| json!(b as i8)).collect(),
        3 => bytes.chunks_exact(2).map(|b| json!(u16_at(b))).collect(),
        8 => bytes.chunks_exact(2).map(|b| json!(u16_at(b) as i16)).collect(),
        4 | 13 => bytes.chunks_exact(4).map(|b| json!(u32_at(b))).collect(),
        9 => bytes.chunks_exact(4).map(|b| json!(u32_at(b) as i32)).collect(),
        5 => bytes.chunks_exact(8).map(|b| ratio(f64::from(u32_at(&b[0..4])), f64::from(u32_at(&b[4..8])))).collect(),
        10 => bytes.chunks_exact(8).map(|b| ratio(f64::from(u32_at(&b[0..4]) as i32), f64::from(u32_at(&b[4..8]) as i32))).collect(),
        11 => bytes.chunks_exact(4).map(|b| json!(f32::from_bits(u32_at(b)))).collect(),
        12 => bytes
            .chunks_exact(8)
            .map(|b| {
                let (hi, lo) = if little_endian { (u32_at(&b[4..8]), u32_at(&b[0..4])) } else { (u32_at(&b[0..4]), u32_at(&b[4..8])) };
                json!(f64::from_bits((u64::from(hi) << 32) | u64::from(lo)))
            })
            .collect(),
        _ => return Value::Null,
    };
    match (count, values.len()) {
        (1, 1) => values.into_iter().next().unwrap_or(Value::Null),
        _ => Value::Array(values),
    }
}

fn ratio(numerator: f64, denominator: f64) -> Value {
    if denominator == 0.0 { Value::Null } else { json!(numerator / denominator) }
}

/// TIFF's ASCII: one string, or several where the value holds more than one, its NULs dropped.
/// Strings after the first stop at one that isn't text: some cameras leave bytes past the NUL, as
/// the Samsung NX500's SRW does after its Make (our comparison with ExifTool, 2026-11-30).
fn text(bytes: &[u8]) -> Value {
    let mut strings: Vec<String> = Vec::new();
    for (i, part) in bytes.split(|&b| b == 0).enumerate() {
        if i > 0 && !part.iter().all(|&b| (0x20..0x7F).contains(&b) || b >= 0x80 && std::str::from_utf8(part).is_ok()) {
            break;
        }
        let s = String::from_utf8_lossy(part).trim_end().to_string();
        if !s.is_empty() {
            strings.push(s);
        }
    }
    match strings.len() {
        0 => json!(""),
        1 => json!(strings[0]),
        _ => json!(strings),
    }
}

/// Bytes that read as text: printable ASCII, with NULs and spaces only at the end.
fn printable(bytes: &[u8]) -> bool {
    let end = bytes.iter().rposition(|&b| b != 0 && b != b' ').map_or(0, |i| i + 1);
    end > 0 && bytes[..end].iter().all(|&b| (0x20..0x7F).contains(&b))
}

/// EXIF's UserComment and GPS's text fields: eight bytes naming the encoding, then the text.
fn encoded_text(bytes: &[u8]) -> Value {
    if bytes.len() < 8 {
        return json!("");
    }
    let (code, rest) = bytes.split_at(8);
    let rest_trimmed = |s: String| json!(s.trim_end_matches(['\0', ' ']).to_string());
    match code {
        b"UNICODE\0" => {
            // UTF-16, in the byte order the text's first character suggests: EXIF doesn't say.
            let units: Vec<u16> = rest.chunks_exact(2).map(|b| u16::from_be_bytes([b[0], b[1]])).collect();
            let swapped: Vec<u16> = units.iter().map(|u| u.swap_bytes()).collect();
            let looks_right = |u: &[u16]| u.first().is_some_and(|&c| c < 0x100);
            rest_trimmed(String::from_utf16_lossy(if looks_right(&units) { &units } else { &swapped }))
        }
        _ => rest_trimmed(String::from_utf8_lossy(rest).into_owned()),
    }
}

/// A TIFF block built in a test: entries as (tag, type, count, value bytes), little-endian.
#[cfg(test)]
pub(crate) fn build(dirs: &[&[(u16, u16, u32, Vec<u8>)]]) -> Vec<u8> {
    // Each directory follows the one before; values that don't fit in four bytes follow it.
    let mut out = b"II*\0\x08\0\0\0".to_vec();
    for (d, entries) in dirs.iter().enumerate() {
        let start = out.len();
        let table_len = 2 + entries.len() * 12 + 4;
        let mut extra = Vec::new();
        let mut table = (entries.len() as u16).to_le_bytes().to_vec();
        for (tag, kind, count, value) in entries.iter() {
            table.extend(tag.to_le_bytes());
            table.extend(kind.to_le_bytes());
            table.extend(count.to_le_bytes());
            if value.len() <= 4 {
                let mut v = value.clone();
                v.resize(4, 0);
                table.extend(v);
            } else {
                table.extend(((start + table_len + extra.len()) as u32).to_le_bytes());
                extra.extend(value);
                if extra.len() % 2 == 1 {
                    extra.push(0);
                }
            }
        }
        let next = if d + 1 < dirs.len() { (start + table_len + extra.len()) as u32 } else { 0 };
        table.extend(next.to_le_bytes());
        out.extend(table);
        out.extend(extra);
    }
    out
}

#[cfg(test)]
pub(crate) fn read_bytes_for_test(bytes: &[u8], first: First) -> Found {
    let mut found = Found::default();
    read(&mut super::source::SliceSource(bytes), 0, first, &mut found);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field<'a>(found: &'a Found, group: &str, tag: u32) -> &'a Field {
        found.fields.iter().find(|f| f.group == group && f.tag == Some(tag)).unwrap_or_else(|| panic!("{group} {tag:#x} in {:?}", found.fields))
    }

    #[test]
    fn a_chain_of_directories_with_its_values() {
        let rational = [28u32.to_le_bytes(), 10u32.to_le_bytes()].concat();
        let bytes = build(&[
            &[(0x010F, 2, 5, b"SONY\0".to_vec()), (0x0112, 3, 1, 6u16.to_le_bytes().to_vec()), (0x829D, 5, 1, rational)],
            &[(0x0201, 4, 1, 1234u32.to_le_bytes().to_vec())],
        ]);
        let found = read_bytes_for_test(&bytes, First::Chain);
        assert_eq!(field(&found, "IFD0", 0x010F).value, json!("SONY"));
        assert_eq!(field(&found, "IFD0", 0x010F).name, "Make");
        assert_eq!(field(&found, "IFD0", 0x0112).value, json!(6));
        assert_eq!(field(&found, "IFD0", 0x829D).value, json!(2.8));
        assert_eq!(field(&found, "IFD1", 0x0201).value, json!(1234));
        // The value's place: the text follows IFD0's table, at 8 + 2 + 3 * 12 + 4 = 50.
        assert_eq!(field(&found, "IFD0", 0x010F).at, Some(50));
        assert!(found.notes.is_empty(), "{:?}", found.notes);
    }

    #[test]
    fn pointers_are_followed_not_listed() {
        // IFD0 points to the Exif directory, which build() places right after it.
        let exif_at = 8 + 2 + 12 + 4;
        let bytes = build(&[&[(0x8769, 4, 1, (exif_at as u32).to_le_bytes().to_vec())], &[(0x9000, 7, 4, b"0232".to_vec())]]);
        let found = read_bytes_for_test(&bytes, First::Chain);
        assert_eq!(field(&found, "ExifIFD", 0x9000).value, json!("0232"));
        assert!(found.fields.iter().all(|f| f.tag != Some(0x8769)));
    }

    #[test]
    fn a_loop_or_damage_ends_the_walk() {
        // IFD0's next pointer leads back to IFD0.
        let mut bytes = build(&[&[(0x0112, 3, 1, 1u16.to_le_bytes().to_vec())]]);
        let next_at = 8 + 2 + 12;
        bytes[next_at..next_at + 4].copy_from_slice(&8u32.to_le_bytes());
        let found = read_bytes_for_test(&bytes, First::Chain);
        assert_eq!(found.fields.len(), 1);
        // A directory past the end, and bytes that aren't TIFF.
        let found = read_bytes_for_test(b"II*\0\xff\xff\0\0", First::Chain);
        assert!(found.fields.is_empty() && !found.notes.is_empty());
        let found = read_bytes_for_test(b"not tiff", First::Chain);
        assert!(found.fields.is_empty() && !found.notes.is_empty());
    }

    #[test]
    fn a_value_past_the_end_is_empty_and_noted() {
        let mut bytes = build(&[&[(0x010F, 2, 10, b"Make here".to_vec())]]);
        bytes.truncate(bytes.len() - 6);
        let found = read_bytes_for_test(&bytes, First::Chain);
        assert_eq!(field(&found, "IFD0", 0x010F).value, Value::Null);
        assert!(!found.notes.is_empty());
    }

    #[test]
    fn text_stops_at_bytes_past_its_nul() {
        assert_eq!(text(b"SAMSUNG\0\xA7\x0C\x03\0J\x81\0"), json!("SAMSUNG"));
        assert_eq!(text(b"One\0Two\0"), json!(["One", "Two"]));
        assert_eq!(text(b"Caf\xC3\xA9\0"), json!("Caf\u{e9}"));
    }

    #[test]
    fn windows_titles_read_as_text() {
        let title: Vec<u8> = "Pont".encode_utf16().flat_map(u16::to_le_bytes).chain([0, 0]).collect();
        assert_eq!(decode(0x9C9B, Table::Main, 1, title.len() as u64, &title, true), json!("Pont"));
    }

    #[test]
    fn a_user_comment_reads_as_its_text() {
        assert_eq!(encoded_text(b"ASCII\0\0\0Hello\0"), json!("Hello"));
        assert_eq!(encoded_text(b"UNICODE\0\0H\0i"), json!("Hi"));
        assert_eq!(encoded_text(b"UNICODE\0H\0i\0"), json!("Hi"));
        assert!(printable(b"0232") && printable(b"AB\0\0") && !printable(b"\x01\x02") && !printable(b"\0\0"));
    }
}
