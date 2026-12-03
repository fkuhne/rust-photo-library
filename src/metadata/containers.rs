//! The containers photos come in, each walked to where it keeps its details (record 0026): JPEG's
//! segments, PNG's and WebP's chunks, the boxes of HEIF, AVIF and Canon's CR3, Fujifilm's RAF with
//! its JPEG, Minolta's MRW with its TIFF block, and TIFF itself, under which most RAW formats are
//! found. A format is told by its signature, never by its file's name.

use super::source::{MAX_READ, SliceSource, Source, Window};
use super::tiff::{self, First};
use super::{Field, Found, iptc, xmp};

/// The formats the reader tells apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Format {
    Jpeg,
    Png,
    Webp,
    /// TIFF, and the RAW formats built on it: DNG, ARW, NEF, CR2, PEF, SRW, IIQ and more.
    Tiff,
    /// Olympus's ORF, TIFF with a signature of its own.
    Orf,
    /// Panasonic's RW2 and RAW, TIFF with a signature of its own.
    Rw2,
    Heif,
    Cr3,
    Raf,
    Mrw,
    Gif,
    Bmp,
    Crw,
    X3f,
    Unknown,
}

impl Format {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Format::Jpeg => "jpeg",
            Format::Png => "png",
            Format::Webp => "webp",
            Format::Tiff => "tiff",
            Format::Orf => "orf",
            Format::Rw2 => "rw2",
            Format::Heif => "heif",
            Format::Cr3 => "cr3",
            Format::Raf => "raf",
            Format::Mrw => "mrw",
            Format::Gif => "gif",
            Format::Bmp => "bmp",
            Format::Crw => "crw",
            Format::X3f => "x3f",
            Format::Unknown => "unknown",
        }
    }
}

/// A file's format, from its first bytes.
pub(crate) fn format_of(head: &[u8]) -> Format {
    let at = |i: usize, sig: &[u8]| head.get(i..i + sig.len()) == Some(sig);
    if at(0, b"\xFF\xD8\xFF") {
        Format::Jpeg
    } else if at(0, b"\x89PNG\r\n\x1A\n") {
        Format::Png
    } else if at(0, b"RIFF") && at(8, b"WEBP") {
        Format::Webp
    } else if at(0, b"II*\0") || at(0, b"MM\0*") {
        Format::Tiff
    } else if at(0, b"IIRO") || at(0, b"IIRS") || at(0, b"MMOR") {
        Format::Orf
    } else if at(0, b"IIU\0") {
        Format::Rw2
    } else if at(4, b"ftypcrx ") {
        Format::Cr3
    } else if at(4, b"ftyp") && [b"heic", b"heix", b"hevc", b"heim", b"heis", b"mif1", b"msf1", b"avif", b"avis"].iter().any(|brand| at(8, *brand)) {
        Format::Heif
    } else if at(0, b"FUJIFILMCCD-RAW") {
        Format::Raf
    } else if at(0, b"\0MRM") {
        Format::Mrw
    } else if at(0, b"GIF8") {
        Format::Gif
    } else if at(0, b"BM") {
        Format::Bmp
    } else if at(6, b"HEAPCCDR") {
        Format::Crw
    } else if at(0, b"FOVb") {
        Format::X3f
    } else {
        Format::Unknown
    }
}

/// Reads a whole file's details, by its format.
pub(crate) fn walk(format: Format, src: &mut dyn Source, found: &mut Found) {
    match format {
        Format::Jpeg => jpeg(src, 0, found),
        Format::Png => png(src, found),
        Format::Webp => webp(src, found),
        Format::Tiff | Format::Orf | Format::Rw2 => tiff::read(src, 0, First::Chain, found),
        Format::Heif => heif(src, found),
        Format::Cr3 => cr3(src, found),
        Format::Raf => raf(src, found),
        Format::Mrw => mrw(src, found),
        Format::Bmp => found.note("BMP files hold no EXIF, XMP or IPTC."),
        Format::Gif | Format::Crw | Format::X3f | Format::Unknown => {
            found.note(format!("The details of {} files aren't read yet, only an XMP packet if one is found.", format.name().to_uppercase()));
            scan_for_xmp(src, found);
        }
    }
}

/// A TIFF block held in `bytes`, which lie at `origin` in the file. EXIF's blocks may start with
/// "Exif\0\0", as WebP's and some PNG's do.
fn tiff_in(bytes: &[u8], origin: u64, first: First, found: &mut Found) {
    let (bytes, origin) = match bytes.strip_prefix(b"Exif\0\0") {
        Some(rest) => (rest, origin + 6),
        None => (bytes, origin),
    };
    tiff::read(&mut SliceSource(bytes), origin, first, found);
}

const XMP_SIGNATURE: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
const XMP_EXTENSION: &[u8] = b"http://ns.adobe.com/xmp/extension/\0";

/// A JPEG's segments up to its image data: APP1's EXIF and XMP, XMP's extension, and APP13's IPTC.
/// `src`'s offset 0 is the JPEG's start, which lies at `origin` in the file.
pub(crate) fn jpeg(src: &mut dyn Source, origin: u64, found: &mut Found) {
    let mut pos = 2;
    // XMP's extension, in parts: (its GUID, the part's offset, the bytes).
    let mut extension: Vec<(Vec<u8>, u32, Vec<u8>)> = Vec::new();
    while let Ok(head) = src.read_at(pos, 4) {
        if head[0] != 0xFF {
            found.note("A JPEG segment out of place; the rest of the file's details weren't read.");
            break;
        }
        let marker = head[1];
        if marker == 0xFF {
            pos += 1;
            continue;
        }
        if marker == 0x01 || marker == 0xD8 || (0xD0..=0xD7).contains(&marker) {
            pos += 2;
            continue;
        }
        if marker == 0xDA || marker == 0xD9 {
            break;
        }
        let length = u64::from(u16::from_be_bytes([head[2], head[3]]));
        if length < 2 {
            found.note("A JPEG segment with no length; the rest wasn't read.");
            break;
        }
        let data_at = pos + 4;
        if marker == 0xE1 || marker == 0xED {
            let Ok(data) = src.read_at(data_at, (length - 2) as usize) else {
                found.note("A JPEG segment reaches past the end of the file.");
                break;
            };
            if marker == 0xE1 && data.starts_with(b"Exif\0\0") {
                tiff_in(&data, origin + data_at, First::Chain, found);
            } else if marker == 0xE1 && data.starts_with(XMP_SIGNATURE) {
                xmp::read(&data[XMP_SIGNATURE.len()..], origin + data_at + XMP_SIGNATURE.len() as u64, found);
            } else if marker == 0xE1 && data.starts_with(XMP_EXTENSION) && data.len() >= XMP_EXTENSION.len() + 40 {
                let rest = &data[XMP_EXTENSION.len()..];
                let offset = u32::from_be_bytes([rest[36], rest[37], rest[38], rest[39]]);
                extension.push((rest[..32].to_vec(), offset, rest[40..].to_vec()));
            } else if marker == 0xED && data.starts_with(b"Photoshop 3.0\0") {
                iptc::from_photoshop(&data[14..], origin + data_at + 14, found);
            }
        }
        pos += 2 + length;
    }
    // XMP's extension, its parts put together in order, for each GUID.
    extension.sort_by(|a, b| (&a.0, a.1).cmp(&(&b.0, b.1)));
    let mut i = 0;
    while i < extension.len() {
        let guid = extension[i].0.clone();
        let mut packet = Vec::new();
        while i < extension.len() && extension[i].0 == guid {
            packet.extend(&extension[i].2);
            i += 1;
        }
        xmp::read(&packet, origin, found);
    }
}

/// PNG's chunks: eXIf's EXIF, and iTXt's XMP under the keyword "XML:com.adobe.xmp".
fn png(src: &mut dyn Source, found: &mut Found) {
    let mut pos = 8;
    while let Ok(head) = src.read_at(pos, 8) {
        let length = u64::from(u32::from_be_bytes([head[0], head[1], head[2], head[3]]));
        let kind = &head[4..8];
        let data_at = pos + 8;
        if kind == b"IEND" {
            break;
        }
        if kind == b"eXIf" || kind == b"iTXt" {
            let Ok(data) = src.read_at(data_at, length as usize) else {
                found.note("A PNG chunk reaches past the end of the file.");
                break;
            };
            if kind == b"eXIf" {
                tiff_in(&data, data_at, First::Chain, found);
            } else if let Some(text_at) = itxt_xmp(&data) {
                if data[text_at.0] != 0 {
                    found.note("A compressed XMP packet in a PNG, not read yet.");
                } else {
                    xmp::read(&data[text_at.1..], data_at + text_at.1 as u64, found);
                }
            }
        }
        pos = data_at + length + 4;
    }
}

/// Where an iTXt chunk's compression flag and text lie, if its keyword is XMP's.
fn itxt_xmp(data: &[u8]) -> Option<(usize, usize)> {
    let keyword = b"XML:com.adobe.xmp\0";
    if !data.starts_with(keyword) {
        return None;
    }
    let flag = keyword.len();
    // The flag, the method, then a language tag and a translated keyword, each ending in NUL.
    let mut at = flag + 2;
    for _ in 0..2 {
        at += data.get(at..)?.iter().position(|&b| b == 0)? + 1;
    }
    Some((flag, at))
}

/// WebP's chunks: "EXIF" and "XMP ".
fn webp(src: &mut dyn Source, found: &mut Found) {
    let mut pos = 12;
    while let Ok(head) = src.read_at(pos, 8) {
        let length = u64::from(u32::from_le_bytes([head[4], head[5], head[6], head[7]]));
        let kind = &head[0..4];
        let data_at = pos + 8;
        if kind == b"EXIF" || kind == b"XMP " {
            let Ok(data) = src.read_at(data_at, length as usize) else {
                found.note("A WebP chunk reaches past the end of the file.");
                break;
            };
            if kind == b"EXIF" {
                tiff_in(&data, data_at, First::Chain, found);
            } else {
                xmp::read(&data, data_at, found);
            }
        }
        pos = data_at + length + (length & 1);
    }
}

/// One box of an ISO base media file: its type, its UUID for a "uuid" box, and where its contents
/// begin and end.
struct IsoBox {
    kind: [u8; 4],
    uuid: Option<[u8; 16]>,
    start: u64,
    end: u64,
}

/// The boxes between `from` and `to`.
fn boxes(src: &mut dyn Source, from: u64, to: u64) -> Vec<IsoBox> {
    let mut out = Vec::new();
    let mut pos = from;
    while pos + 8 <= to && out.len() < 4096 {
        let Ok(head) = src.read_at(pos, 8) else { break };
        let size32 = u64::from(u32::from_be_bytes([head[0], head[1], head[2], head[3]]));
        let kind = [head[4], head[5], head[6], head[7]];
        let (mut header, size) = match size32 {
            0 => (8, to - pos),
            1 => match src.read_at(pos + 8, 8) {
                Ok(b) => (16, u64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])),
                Err(_) => break,
            },
            n => (8, n),
        };
        let uuid = if &kind == b"uuid" {
            let Ok(b) = src.read_at(pos + header, 16) else { break };
            header += 16;
            let mut u = [0; 16];
            u.copy_from_slice(&b);
            Some(u)
        } else {
            None
        };
        if size < header || pos.saturating_add(size) > to {
            break;
        }
        out.push(IsoBox { kind, uuid, start: pos + header, end: pos + size });
        pos += size;
    }
    out
}

/// HEIF's and AVIF's items: an "Exif" item, and an XMP packet as a "mime" item of
/// "application/rdf+xml", found through the "meta" box's "iinf" and "iloc" (ISO/IEC 23008-12).
fn heif(src: &mut dyn Source, found: &mut Found) {
    let len = src.len();
    let top = boxes(src, 0, len);
    let Some(meta) = top.iter().find(|b| &b.kind == b"meta") else {
        found.note("A HEIF file with no \"meta\" box.");
        return;
    };
    // "meta" is a full box: its version and flags come first.
    let inner = boxes(src, meta.start + 4, meta.end);
    let mut items: Vec<(u32, [u8; 4], String)> = Vec::new();
    let mut locations: Vec<(u32, u8, Vec<(u64, u64)>)> = Vec::new();
    let mut idat = None;
    for b in &inner {
        let Ok(bytes) = src.read_at(b.start, (b.end - b.start).min(MAX_READ as u64) as usize) else { continue };
        match &b.kind {
            b"iinf" => items = item_infos(src, b, &bytes),
            b"iloc" => locations = item_locations(&bytes).unwrap_or_default(),
            b"idat" => idat = Some(b.start),
            _ => {}
        }
    }
    for (id, kind, content_type) in &items {
        let is_exif = kind == b"Exif";
        let is_xmp = kind == b"mime" && content_type == "application/rdf+xml";
        if !is_exif && !is_xmp {
            continue;
        }
        let Some((_, method, extents)) = locations.iter().find(|(i, _, _)| i == id) else { continue };
        let base = if *method == 1 { idat.unwrap_or(0) } else { 0 };
        let Some(&(first_at, _)) = extents.first() else { continue };
        let mut data = Vec::new();
        for &(offset, length) in extents {
            match src.read_at(base + offset, length as usize) {
                Ok(bytes) => data.extend(bytes),
                Err(_) => found.note("A HEIF item reaches past the end of the file."),
            }
        }
        let at = base + first_at;
        if is_exif {
            // An offset to the TIFF header comes first.
            if data.len() < 4 {
                continue;
            }
            let skip = u32::from_be_bytes([data[0], data[1], data[2], data[3]]) as usize;
            if let Some(block) = data.get(4 + skip..) {
                tiff::read(&mut SliceSource(block), at + 4 + skip as u64, First::Chain, found);
            }
        } else {
            xmp::read(&data, at, found);
        }
    }
}

/// "iinf"'s items: their ID, type and, for a "mime" item, content type.
fn item_infos(src: &mut dyn Source, iinf: &IsoBox, bytes: &[u8]) -> Vec<(u32, [u8; 4], String)> {
    let Some(&version) = bytes.first() else { return Vec::new() };
    let entries_at = if version == 0 { 6 } else { 8 };
    let mut out = Vec::new();
    for infe in boxes(src, iinf.start + entries_at, iinf.end).iter().filter(|b| &b.kind == b"infe") {
        let Ok(e) = src.read_at(infe.start, (infe.end - infe.start).min(4096) as usize) else { continue };
        let Some(&v) = e.first() else { continue };
        if v < 2 || e.len() < 12 {
            continue;
        }
        let (id, rest) = if v == 2 { (u32::from(u16::from_be_bytes([e[4], e[5]])), &e[6..]) } else { (u32::from_be_bytes([e[4], e[5], e[6], e[7]]), &e[8..]) };
        // The protection index, then the item's type.
        let Some(kind) = rest.get(2..6) else { continue };
        let kind = [kind[0], kind[1], kind[2], kind[3]];
        let names = &rest[6..];
        let content_type = names.split(|&b| b == 0).nth(1).map(|s| String::from_utf8_lossy(s).into_owned()).unwrap_or_default();
        out.push((id, kind, content_type));
    }
    out
}

/// "iloc"'s items: their ID, construction method and extents, as (offset, length).
fn item_locations(b: &[u8]) -> Option<Vec<(u32, u8, Vec<(u64, u64)>)>> {
    let version = *b.first()?;
    let sizes = *b.get(4)?;
    let (offset_size, length_size) = (sizes >> 4, sizes & 0x0F);
    let more = *b.get(5)?;
    let (base_size, index_size) = (more >> 4, if version >= 1 { more & 0x0F } else { 0 });
    let mut at = 6;
    let read = |at: &mut usize, n: u8| -> Option<u64> {
        let bytes = b.get(*at..*at + usize::from(n))?;
        *at += usize::from(n);
        Some(bytes.iter().fold(0, |v, &x| (v << 8) | u64::from(x)))
    };
    let count = if version < 2 { read(&mut at, 2)? } else { read(&mut at, 4)? };
    let mut out = Vec::new();
    for _ in 0..count.min(4096) {
        let id = if version < 2 { read(&mut at, 2)? } else { read(&mut at, 4)? } as u32;
        let method = if version >= 1 { (read(&mut at, 2)? & 0x0F) as u8 } else { 0 };
        read(&mut at, 2)?; // the data reference
        let base = read(&mut at, base_size)?;
        let extents = read(&mut at, 2)?;
        let mut list = Vec::new();
        for _ in 0..extents.min(4096) {
            read(&mut at, index_size)?;
            let offset = read(&mut at, offset_size)?;
            let length = read(&mut at, length_size)?;
            list.push((base + offset, length));
        }
        out.push((id, method, list));
    }
    Some(out)
}

/// Canon's box of the CR3's details, in "moov", and the box of its XMP, at the top.
const CANON_UUID: [u8; 16] = [0x85, 0xC0, 0xB6, 0x87, 0x82, 0x0F, 0x11, 0xE0, 0x81, 0x11, 0xF4, 0xCE, 0x46, 0x2B, 0x6A, 0x48];
const XMP_UUID: [u8; 16] = [0xBE, 0x7A, 0xCF, 0xCB, 0x97, 0xA9, 0x42, 0xE8, 0x9C, 0x71, 0x99, 0x94, 0x91, 0xE3, 0xAF, 0xAC];

/// Canon's CR3: IFD0 in "CMT1", the Exif directory in "CMT2", the maker notes in "CMT3" and GPS in
/// "CMT4", each a TIFF block of its own; XMP in a "uuid" box of its own.
fn cr3(src: &mut dyn Source, found: &mut Found) {
    let len = src.len();
    let top = boxes(src, 0, len);
    let mut read_any = false;
    for b in &top {
        if &b.kind == b"uuid" && b.uuid == Some(XMP_UUID) {
            if let Ok(data) = src.read_at(b.start, (b.end - b.start) as usize) {
                xmp::read(&data, b.start, found);
            }
        }
        if &b.kind != b"moov" {
            continue;
        }
        let moov = boxes(src, b.start, b.end);
        for canon in moov.iter().filter(|m| m.uuid == Some(CANON_UUID)) {
            for cmt in boxes(src, canon.start, canon.end) {
                let first = match &cmt.kind {
                    b"CMT1" => First::Only("IFD0"),
                    b"CMT2" => First::Only("ExifIFD"),
                    b"CMT4" => First::Only("GPS"),
                    b"CMT3" => {
                        found.fields.push(Field { group: "MakerNotes".into(), tag: None, name: "MakerNote".into(), kind: "undefined", count: None, value: serde_json::json!({ "bytes": cmt.end - cmt.start }), at: Some(cmt.start) });
                        found.note("Maker notes are listed by their size, not decoded.");
                        continue;
                    }
                    _ => continue,
                };
                read_any = true;
                let mut window = Window { inner: &mut *src, start: cmt.start, len: cmt.end - cmt.start };
                tiff::read(&mut window, cmt.start, first, found);
            }
        }
    }
    if !read_any {
        found.note("A CR3 file without Canon's boxes of details.");
    }
}

/// Fujifilm's RAF: its header gives where its JPEG lies, at offset 84, and its length; the JPEG
/// holds the EXIF.
fn raf(src: &mut dyn Source, found: &mut Found) {
    let Ok(h) = src.read_at(84, 8) else {
        found.note("A RAF file too short to read.");
        return;
    };
    let start = u64::from(u32::from_be_bytes([h[0], h[1], h[2], h[3]]));
    let len = u64::from(u32::from_be_bytes([h[4], h[5], h[6], h[7]]));
    if start.saturating_add(len) > src.len() || len < 4 {
        found.note("A RAF file whose JPEG lies outside it.");
        return;
    }
    jpeg(&mut Window { inner: src, start, len }, start, found);
}

/// Minolta's MRW: blocks of a name and a length, after its header; "\0TTW" is a TIFF block.
fn mrw(src: &mut dyn Source, found: &mut Found) {
    let Ok(h) = src.read_at(4, 4) else { return };
    let end = 8 + u64::from(u32::from_be_bytes([h[0], h[1], h[2], h[3]]));
    let mut pos = 8;
    while pos + 8 <= end {
        let Ok(b) = src.read_at(pos, 8) else { break };
        let len = u64::from(u32::from_be_bytes([b[4], b[5], b[6], b[7]]));
        if &b[0..4] == b"\0TTW" {
            let within = len.min(src.len().saturating_sub(pos + 8));
            let mut window = Window { inner: &mut *src, start: pos + 8, len: within };
            tiff::read(&mut window, pos + 8, First::Chain, found);
        }
        pos += 8 + len;
    }
}

/// An XMP packet anywhere in the file's first 64 MB, for formats not walked yet.
fn scan_for_xmp(src: &mut dyn Source, found: &mut Found) {
    let Ok(bytes) = src.read_at(0, src.len().min(MAX_READ as u64) as usize) else { return };
    let find = |from: usize, what: &[u8]| bytes.get(from..)?.windows(what.len()).position(|w| w == what).map(|i| i + from);
    if let Some(start) = find(0, b"<x:xmpmeta") {
        let end_tag = b"</x:xmpmeta>";
        if let Some(end) = find(start, end_tag) {
            xmp::read(&bytes[start..end + end_tag.len()], start as u64, found);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tiff::build;
    use super::*;
    use serde_json::json;

    fn a_tiff() -> Vec<u8> {
        build(&[&[(0x010F, 2, 6, b"Canon\0".to_vec())]])
    }

    fn make_of(found: &Found) -> Option<serde_json::Value> {
        found.fields.iter().find(|f| f.tag == Some(0x010F)).map(|f| f.value.clone())
    }

    #[test]
    fn formats_are_told_by_their_signatures() {
        assert_eq!(format_of(b"\xFF\xD8\xFF\xE1"), Format::Jpeg);
        assert_eq!(format_of(b"II*\0\x08\0\0\0"), Format::Tiff);
        assert_eq!(format_of(b"MM\0*\0\0\0\x08"), Format::Tiff);
        assert_eq!(format_of(b"IIRO\x08\0\0\0"), Format::Orf);
        assert_eq!(format_of(b"IIU\0\x08\0\0\0"), Format::Rw2);
        assert_eq!(format_of(b"\0\0\0\x18ftypcrx \0\0\0\x01"), Format::Cr3);
        assert_eq!(format_of(b"\0\0\0\x18ftypheic\0\0\0\0"), Format::Heif);
        assert_eq!(format_of(b"\0\0\0\x18ftypavif\0\0\0\0"), Format::Heif);
        assert_eq!(format_of(b"RIFF\0\0\0\0WEBPVP8X"), Format::Webp);
        assert_eq!(format_of(b"FUJIFILMCCD-RAW "), Format::Raf);
        assert_eq!(format_of(b"anything"), Format::Unknown);
    }

    #[test]
    fn a_jpeg_s_exif_segment() {
        let tiff = a_tiff();
        let mut jpeg = b"\xFF\xD8\xFF\xE1".to_vec();
        jpeg.extend(((tiff.len() + 8) as u16).to_be_bytes());
        jpeg.extend(b"Exif\0\0");
        jpeg.extend(&tiff);
        jpeg.extend(b"\xFF\xDA\0\x02");
        let mut found = Found::default();
        walk(Format::Jpeg, &mut SliceSource(&jpeg), &mut found);
        assert_eq!(make_of(&found), Some(json!("Canon")));
        // The text lies 12 bytes into the file, then 26 into the TIFF block.
        let make = found.fields.iter().find(|f| f.tag == Some(0x010F)).unwrap();
        assert_eq!(make.at, Some(12 + 26));
        assert_eq!(&jpeg[38..43], b"Canon");
    }

    #[test]
    fn a_png_s_exif_chunk() {
        let tiff = a_tiff();
        let mut png = b"\x89PNG\r\n\x1A\n".to_vec();
        png.extend((tiff.len() as u32).to_be_bytes());
        png.extend(b"eXIf");
        png.extend(&tiff);
        png.extend([0; 4]);
        png.extend(b"\0\0\0\0IEND\0\0\0\0");
        let mut found = Found::default();
        walk(Format::Png, &mut SliceSource(&png), &mut found);
        assert_eq!(make_of(&found), Some(json!("Canon")));
    }

    #[test]
    fn a_webp_s_exif_chunk() {
        let tiff = a_tiff();
        let mut webp = b"RIFF\0\0\0\0WEBP".to_vec();
        webp.extend(b"EXIF");
        webp.extend((tiff.len() as u32 + 6).to_le_bytes());
        webp.extend(b"Exif\0\0");
        webp.extend(&tiff);
        let mut found = Found::default();
        walk(Format::Webp, &mut SliceSource(&webp), &mut found);
        assert_eq!(make_of(&found), Some(json!("Canon")));
    }

    #[test]
    fn damaged_files_end_with_a_note_not_a_panic() {
        for bytes in [&b"\xFF\xD8\xFF\xE1\xFF\xFF"[..], b"\xFF\xD8\x00", b"\x89PNG\r\n\x1A\n\xFF\xFF\xFF\xFFeXIf", b"\0\0\0\x18ftypheic", b"FUJIFILMCCD-RAW ", b"\0MRM\xFF\xFF\xFF\xFF"] {
            let mut found = Found::default();
            walk(format_of(bytes), &mut SliceSource(bytes), &mut found);
            assert!(found.fields.is_empty(), "{bytes:?}");
        }
    }
}
