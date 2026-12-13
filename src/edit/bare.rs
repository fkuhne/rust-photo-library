//! A copy of a photo with every detail removed, for sharing (the library's record 0043,
//! PhotoMatch's record 0113): the picture as it was, byte for byte, with only what shows it as it
//! is, its orientation, its colour profile and its colour space, and the author and copyright
//! where the photographer keeps them. A JPEG or a HEIC; the original is only read.
//!
//! A JPEG keeps its image's segments, its tables and frame, its JFIF segment without a thumbnail,
//! its ICC profile and Adobe's colour transform, and its first image to its end-of-image marker; a
//! new EXIF block holds the orientation, the colour space, its gamma and Interop's index where the
//! file has them, as ExifTool's FAQ 32 keeps them (`-tagsfromfile @ -colorspacetags`). Everything
//! else goes: EXIF's other tags, its maker notes and thumbnail, XMP, IPTC with Photoshop's
//! resources, comments, a Multi-Picture file's other images, a gain map among them, and anything
//! after the first image. A HEIC keeps its primary image and its grid's tiles, as `heif::bare`
//! writes it.

use std::io::Write;
use std::path::Path;

use serde::Serialize;

use super::details::Details;
use super::exif::{Block, Dir};
use super::heif;
use super::jpeg::{self, EXIF_SIGNATURE, Jpeg, Segment, XMP_SIGNATURE};
use super::put_text;
use crate::metadata;
use crate::photo::has_extension;
use crate::problem::Problem;
use crate::texts::Text;

/// What a copy keeps besides its picture: the photographer's name and copyright, as given, each
/// written as Set Author and Set Copyright write them, into EXIF and XMP; none for neither.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kept {
    pub author: Option<String>,
    pub copyright: Option<String>,
}

/// A copy written: its size, and the details it holds, each "group name" as the reader names it,
/// "IFD0 Orientation".
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Saved {
    pub bytes: u64,
    pub details: Vec<String>,
}

/// Whether a file can be copied without its details, by its name: a JPEG or a HEIC.
pub fn copies_without_details(path: &Path) -> bool {
    has_extension(path, &["jpg", "jpeg", "heic", "heif"])
}

const ORIENTATION: u16 = 0x0112;
const EXIF_VERSION: u16 = 0x9000;
const COLOR_SPACE: u16 = 0xA001;
const GAMMA: u16 = 0xA500;
const INTEROP_INDEX: u16 = 0x0001;
const POSITIONING: u16 = 0x0213;
const COMPONENTS: u16 = 0x9101;
const WIDTH: u16 = 0xA002;
const HEIGHT: u16 = 0xA003;
const UNDEFINED: u16 = 7;

/// The details a copy may hold, by the reader's group and tag or name: the orientation, the colour
/// space, its gamma and Interop's index, the tags EXIF requires with them, the pointers to their
/// directories, and the author and copyright, in EXIF and in XMP's Dublin Core.
const ALLOWED: [(&str, u32); 13] = [
    ("IFD0", ORIENTATION as u32),
    ("IFD0", POSITIONING as u32),
    ("ExifIFD", COMPONENTS as u32),
    ("ExifIFD", WIDTH as u32),
    ("ExifIFD", HEIGHT as u32),
    ("IFD0", 0x013B),
    ("IFD0", 0x8298),
    ("IFD0", 0x8769),
    ("ExifIFD", EXIF_VERSION as u32),
    ("ExifIFD", COLOR_SPACE as u32),
    ("ExifIFD", GAMMA as u32),
    ("ExifIFD", 0xA005),
    ("InteropIFD", INTEROP_INDEX as u32),
];
const ALLOWED_XMP: [&str; 2] = ["dc:creator", "dc:rights"];

fn not_copied(photo: &Path, cause: impl std::fmt::Display) -> Problem {
    let name = photo.file_name().unwrap_or_default().to_string_lossy();
    Problem::NotCopied { photo: photo.display().to_string(), cause: format!("{name} {cause}") }
}

/// The bytes of `photo`'s copy without its details, checked: its picture the same as the
/// original's, byte for byte, and nothing in it but what a copy may hold.
pub fn without_details(photo: &Path, kept: &Kept) -> Result<Vec<u8>, Problem> {
    if !copies_without_details(photo) {
        return Err(not_copied(photo, "can't be copied without its details yet"));
    }
    let old = std::fs::read(photo).map_err(|e| Problem::reading(photo, e))?;
    bare_bytes(&old, kept).map_err(|e| not_copied(photo, e))
}

/// Writes `photo`'s copy without its details as `to`, a file that mustn't exist yet: made and
/// checked as `without_details` does, written, read back byte for byte, and its details read again
/// by `metadata::read`, the reader the Metadata section shows; removed again where a check fails.
pub fn save_without_details(photo: &Path, to: &Path, kept: &Kept) -> Result<Saved, Problem> {
    let new = without_details(photo, kept)?;
    let fail = |cause: String| not_copied(photo, cause);
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(to).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => fail(format!("can't be copied: {} is there already", to.display())),
        _ => fail(format!("can't be copied into {}: {e}", to.parent().unwrap_or(to).display())),
    })?;
    let written = file.write_all(&new).and_then(|()| file.sync_all());
    drop(file);
    let checked = written.map_err(|e| format!("couldn't be copied: {e}")).and_then(|()| check_written(to, &new));
    match checked {
        Ok(details) => Ok(Saved { bytes: new.len() as u64, details }),
        Err(cause) => {
            let _ = std::fs::remove_file(to);
            Err(fail(cause))
        }
    }
}

/// The copy on the disk: the bytes made, and only the details a copy may hold, as the reader
/// finds them; those details.
fn check_written(to: &Path, new: &[u8]) -> Result<Vec<String>, String> {
    let back = std::fs::read(to).map_err(|e| format!("couldn't be read back once copied: {e}"))?;
    if back != new {
        return Err("was copied with bytes other than those made".into());
    }
    let details = metadata::read(to).map_err(|p| p.cause())?;
    let mut found = Vec::new();
    for f in &details.fields {
        let allowed = match f.tag {
            Some(tag) => ALLOWED.contains(&(f.group.as_str(), tag)),
            None => f.group == "XMP-dc" && ALLOWED_XMP.contains(&f.name.as_str()),
        };
        if !allowed {
            return Err(format!("would keep a detail it shouldn't, {} {}", f.group, f.name));
        }
        found.push(format!("{} {}", f.group, f.name));
    }
    Ok(found)
}

/// The copy's bytes, from the original's.
pub(crate) fn bare_bytes(old: &[u8], kept: &Kept) -> Result<Vec<u8>, String> {
    let (bare, jpeg) = if old.starts_with(&[0xFF, 0xD8]) {
        (bare_jpeg(old, kept.author.is_some() || kept.copyright.is_some())?, true)
    } else if heif::is_heif(old) {
        (heif::bare(old)?, false)
    } else {
        return Err("isn't a JPEG or a HEIC file".into());
    };
    let new = if kept.author.is_some() || kept.copyright.is_some() {
        let mut d = Details::parse(&bare)?;
        for (text, value) in [(Text::Author, &kept.author), (Text::Copyright, &kept.copyright)] {
            if value.is_some() {
                put_text(&mut d, text, value.as_deref())?;
            }
        }
        d.assemble(&bare)?.0
    } else {
        bare
    };
    if jpeg {
        check_jpeg(old, &new)?;
    } else if heif::Image::of(old)? != heif::Image::of(&new)? {
        return Err("would be copied with a picture other than its own".into());
    }
    Ok(new)
}

/// Whether a segment is one of the image's own, kept byte for byte: one that isn't an
/// application segment or a comment, the ICC profile's or Adobe's colour transform.
fn image_s(s: &Segment) -> bool {
    (!(0xE0..=0xEF).contains(&s.marker) && s.marker != 0xFE) || icc_or_adobe(s)
}

fn icc_or_adobe(s: &Segment) -> bool {
    (s.marker == 0xE2 && s.data.starts_with(b"ICC_PROFILE\0")) || (s.marker == 0xEE && s.data.starts_with(b"Adobe"))
}

/// The JPEG's picture alone, and the EXIF block that shows it as it is, made where `needed` for
/// the author and copyright.
fn bare_jpeg(old: &[u8], needed: bool) -> Result<Vec<u8>, String> {
    let jpeg = jpeg::parse(old)?;
    let end = jpeg::image_end(&jpeg.tail).ok_or("has image data PhotoMatch can't read to its end")?;
    let exif = jpeg.exif().map(|i| Block::parse(jpeg.segments[i].data[EXIF_SIGNATURE.len()..].to_vec())).transpose()?;
    let mut segments = Vec::new();
    for s in &jpeg.segments {
        if s.marker == 0xE0 && s.data.starts_with(b"JFIF\0") && s.data.len() >= 14 {
            // JFIF's version, units and density; its thumbnail's size nought, and no thumbnail.
            let mut data = s.data[..14].to_vec();
            data[12] = 0;
            data[13] = 0;
            segments.push(Segment { marker: 0xE0, data });
        } else if image_s(s) {
            segments.push(s.clone());
        }
    }
    if let Some(block) = shown_as_it_is(exif.as_ref(), frame_size(&jpeg.segments), needed)? {
        let at = segments.iter().take_while(|s| s.marker == 0xE0).count();
        segments.insert(at, Segment { marker: 0xE1, data: [EXIF_SIGNATURE, &block.bytes].concat() });
    }
    Jpeg { segments, tail: jpeg.tail[..end].to_vec() }.assemble()
}

/// A new EXIF block with only what shows the picture as it is, where the old one has it: the
/// orientation but the default, the colour space, its gamma, Interop's index, as "R03" names Adobe
/// RGB in a file with no ICC profile (DCF 2.0). With them, or where `needed` for the author and
/// copyright, the tags EXIF requires of a JPEG, as ExifTool's `-validate` names them: EXIF's
/// version, the components' order, the image's size from its frame, `frame`, and where chroma lies,
/// the old file's values where it has them. None where there's nothing to keep.
fn shown_as_it_is(old: Option<&Block>, frame: Option<(u32, u32)>, needed: bool) -> Result<Option<Block>, String> {
    let mut new = Block::parse(b"II\x2A\0\x08\0\0\0\0\0\0\0\0\0".to_vec())?;
    let mut any = needed;
    if let Some(old) = old {
        if let Some(o) = old.number(Dir::Ifd0, ORIENTATION).filter(|o| (2.0..=8.0).contains(o) && o.fract() == 0.0) {
            new.set_short(Dir::Ifd0, ORIENTATION, o as u16)?;
            any = true;
        }
        if let Some(space) = old.number(Dir::Exif, COLOR_SPACE).filter(|v| v.fract() == 0.0 && (0.0..=65535.0).contains(v)) {
            new.set_short(Dir::Exif, COLOR_SPACE, space as u16)?;
            any = true;
        }
        if let Some(gamma) = old.rationals(Dir::Exif, GAMMA).filter(|g| g.len() == 1) {
            new.set_rationals(Dir::Exif, GAMMA, &gamma)?;
            any = true;
        }
        if let Some(index) = old.ascii(Dir::Interop, INTEROP_INDEX).filter(|i| !i.is_empty() && i.len() <= 4 && i.is_ascii()) {
            new.set_ascii(Dir::Interop, INTEROP_INDEX, &index)?;
            any = true;
        }
    }
    if !any {
        return Ok(None);
    }
    let raw = |d: Dir, tag: u16, len: usize| old.and_then(|o| o.raw(d, tag)).filter(|(kind, v)| *kind == UNDEFINED && v.len() == len).map(|(_, v)| v);
    new.set_raw(Dir::Exif, EXIF_VERSION, UNDEFINED, &raw(Dir::Exif, EXIF_VERSION, 4).unwrap_or(b"0232".to_vec()))?;
    new.set_raw(Dir::Exif, COMPONENTS, UNDEFINED, &raw(Dir::Exif, COMPONENTS, 4).unwrap_or(vec![1, 2, 3, 0]))?;
    let positioning = old.and_then(|o| o.number(Dir::Ifd0, POSITIONING)).filter(|v| *v == 1.0 || *v == 2.0).unwrap_or(1.0);
    new.set_short(Dir::Ifd0, POSITIONING, positioning as u16)?;
    if let Some((width, height)) = frame {
        new.set_long(Dir::Exif, WIDTH, width)?;
        new.set_long(Dir::Exif, HEIGHT, height)?;
    }
    Ok(Some(new))
}

/// The image's width and height, from its frame's header (ITU T.81, B.2.2).
fn frame_size(segments: &[Segment]) -> Option<(u32, u32)> {
    let frame = segments.iter().find(|s| matches!(s.marker, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF))?;
    let height = u16::from_be_bytes([*frame.data.get(1)?, *frame.data.get(2)?]);
    let width = u16::from_be_bytes([*frame.data.get(3)?, *frame.data.get(4)?]);
    Some((u32::from(width), u32::from(height)))
}

/// The copy's picture is the original's, byte for byte, its image segments and its first image's
/// data; and it holds no segment but those, JFIF's without a thumbnail, and an EXIF block and an
/// XMP packet.
fn check_jpeg(old: &[u8], new: &[u8]) -> Result<(), String> {
    let picture = |bytes: &[u8]| -> Result<(Vec<Segment>, Vec<u8>), String> {
        let jpeg = jpeg::parse(bytes)?;
        let end = jpeg::image_end(&jpeg.tail).ok_or("has image data PhotoMatch can't read to its end")?;
        Ok((jpeg.segments.into_iter().filter(image_s).collect(), jpeg.tail[..end].to_vec()))
    };
    if picture(old)? != picture(new)? {
        return Err("would be copied with a picture other than its own".into());
    }
    let copy = jpeg::parse(new)?;
    if jpeg::image_end(&copy.tail) != Some(copy.tail.len()) {
        return Err("would be copied with something after its picture".into());
    }
    for s in copy.segments.iter().filter(|s| !image_s(s)) {
        let fine = (s.marker == 0xE0 && s.data.starts_with(b"JFIF\0") && s.data.len() == 14) || (s.marker == 0xE1 && (s.data.starts_with(EXIF_SIGNATURE) || s.data.starts_with(XMP_SIGNATURE)));
        if !fine {
            return Err(format!("would keep a segment it shouldn't, APP{}", s.marker.wrapping_sub(0xE0)));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segment(marker: u8, data: &[u8]) -> Vec<u8> {
        [&[0xFF, marker][..], &((data.len() + 2) as u16).to_be_bytes(), data].concat()
    }

    /// A camera's EXIF block: Make, an orientation, a time, a GPS position, a thumbnail's pointer in
    /// IFD1, and an Exif directory with Adobe RGB's colour space and Interop's "R03".
    fn camera_exif() -> Vec<u8> {
        let mut b = Block::parse(b"II\x2A\0\x08\0\0\0\0\0\0\0\0\0".to_vec()).unwrap();
        b.set_ascii(Dir::Ifd0, 0x010F, "SONY").unwrap();
        b.set_ascii(Dir::Ifd0, 0x0110, "ILCE-7M4").unwrap();
        b.set_short(Dir::Ifd0, ORIENTATION, 6).unwrap();
        b.set_ascii(Dir::Exif, 0x9003, "2024:05:07 18:34:33").unwrap();
        b.set_raw(Dir::Exif, EXIF_VERSION, UNDEFINED, b"0231").unwrap();
        b.set_short(Dir::Exif, COLOR_SPACE, 0xFFFF).unwrap();
        b.set_ascii(Dir::Interop, INTEROP_INDEX, "R03").unwrap();
        b.set_rationals(Dir::Gps, 0x0002, &[(38, 1), (43, 1), (2_028, 100)]).unwrap();
        b.set_ascii(Dir::Gps, 0x0001, "N").unwrap();
        b.bytes
    }

    /// A JPEG holding everything a camera's and an editor's do, and a second image after its own.
    fn full_jpeg() -> (Vec<u8>, Vec<u8>) {
        let mut jfif = b"JFIF\0\x01\x02\x01\0\x48\0\x48\x01\x01".to_vec();
        jfif.extend([0x11, 0x22, 0x33]);
        let image = [
            segment(0xDB, &[0, 1, 2, 3]),
            segment(0xC0, &[8, 0, 16, 0, 16, 3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]),
            segment(0xC4, &[0, 1, 2]),
        ]
        .concat();
        let scan = [&segment(0xDA, &[1, 1, 0])[..], &[0x12, 0xFF, 0x00, 0x34, 0xFF, 0xD9]].concat();
        let xmp = [XMP_SIGNATURE, b"<x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'><rdf:Description xmlns:dc='http://purl.org/dc/elements/1.1/'><dc:title>Lisbon at dusk</dc:title></rdf:Description></rdf:RDF></x:xmpmeta>"].concat();
        let file = [
            vec![0xFF, 0xD8],
            segment(0xE0, &jfif),
            segment(0xE1, &[EXIF_SIGNATURE, &camera_exif()].concat()),
            segment(0xE1, &xmp),
            segment(0xE2, b"ICC_PROFILE\0\x01\x01the profile"),
            segment(0xE2, b"MPF\0II*\0the second image's directory"),
            segment(0xED, b"Photoshop 3.0\08BIM\x04\x04\0\0\0\0\0\x0B\x1C\x02\x50\0\x05Pedro"),
            segment(0xEE, b"Adobe\0\x64\0\0\0\0\x01"),
            segment(0xFE, b"a comment"),
            image.clone(),
            scan.clone(),
            vec![0xFF, 0xD8, 0xFF, 0xDA, 0x00, 0x02, 0x99, 0xFF, 0xD9],
            b"a trailer".to_vec(),
        ]
        .concat();
        (file, [image, scan].concat())
    }

    #[test]
    fn a_jpeg_keeps_its_picture_orientation_and_colour_and_nothing_else() {
        let (file, picture) = full_jpeg();
        let new = bare_bytes(&file, &Kept::default()).unwrap();
        let found = |needle: &[u8]| new.windows(needle.len()).any(|w| w == needle);
        for gone in [&b"SONY"[..], b"ILCE", b"2024:05:07", b"Lisbon", b"Pedro", b"MPF\0", b"a comment", b"a trailer", b"8BIM", &[0x11, 0x22, 0x33], &[0x99]] {
            assert!(!found(gone), "{} left in", String::from_utf8_lossy(gone));
        }
        assert!(found(b"ICC_PROFILE\0\x01\x01the profile") && found(b"Adobe\0\x64"), "the colour profile and transform kept");
        assert!(new.ends_with(&picture), "the image's tables, frame and scan, byte for byte, last");
        let copy = jpeg::parse(&new).unwrap();
        assert_eq!(copy.segments[0].data, b"JFIF\0\x01\x02\x01\0\x48\0\x48\0\0", "JFIF without its thumbnail");
        let block = Block::parse(copy.segments[1].data[EXIF_SIGNATURE.len()..].to_vec()).unwrap();
        assert_eq!(block.tags(Dir::Ifd0), [ORIENTATION, POSITIONING, 0x8769]);
        assert_eq!(block.number(Dir::Ifd0, ORIENTATION), Some(6.0));
        assert_eq!(block.tags(Dir::Exif), [EXIF_VERSION, COMPONENTS, COLOR_SPACE, WIDTH, HEIGHT, 0xA005]);
        assert_eq!((block.number(Dir::Exif, WIDTH), block.number(Dir::Exif, HEIGHT)), (Some(16.0), Some(16.0)), "the frame's size");
        assert_eq!(block.raw(Dir::Exif, EXIF_VERSION), Some((UNDEFINED, b"0231".to_vec())));
        assert_eq!(block.number(Dir::Exif, COLOR_SPACE), Some(65535.0));
        assert_eq!(block.ascii(Dir::Interop, INTEROP_INDEX).as_deref(), Some("R03"));
        assert!(block.tags(Dir::Gps).is_empty());
        assert!(copy.xmp().is_none() && copy.photoshop().is_none() && copy.mpf().is_none());
        assert_eq!(bare_bytes(&new, &Kept::default()).unwrap(), new, "nothing more to take out");
    }

    #[test]
    fn the_author_and_copyright_are_kept_where_asked() {
        let (file, picture) = full_jpeg();
        let kept = Kept { author: Some("Ana Ribeiro".into()), copyright: Some("© 2024 Ana Ribeiro".into()) };
        let new = bare_bytes(&file, &kept).unwrap();
        let copy = jpeg::parse(&new).unwrap();
        let block = Block::parse(copy.segments[copy.exif().unwrap()].data[EXIF_SIGNATURE.len()..].to_vec()).unwrap();
        assert_eq!(block.ascii(Dir::Ifd0, 0x013B).as_deref(), Some("Ana Ribeiro"));
        assert_eq!(block.ascii(Dir::Ifd0, 0x8298).as_deref(), Some("© 2024 Ana Ribeiro"));
        let xmp = String::from_utf8(copy.segments[copy.xmp().unwrap()].data[XMP_SIGNATURE.len()..].to_vec()).unwrap();
        assert!(xmp.contains("Ana Ribeiro") && xmp.contains("dc:rights") && !xmp.contains("Lisbon"), "{xmp}");
        assert!(new.ends_with(&picture));

        let only = bare_bytes(&file, &Kept { author: None, copyright: Some("© 2024".into()) }).unwrap();
        let copy = jpeg::parse(&only).unwrap();
        let block = Block::parse(copy.segments[copy.exif().unwrap()].data[EXIF_SIGNATURE.len()..].to_vec()).unwrap();
        assert_eq!(block.ascii(Dir::Ifd0, 0x013B), None);
        assert_eq!(block.ascii(Dir::Ifd0, 0x8298).as_deref(), Some("© 2024"));
    }

    /// A JPEG with no EXIF, or with only a default orientation, gets none.
    #[test]
    fn a_jpeg_with_nothing_to_show_gets_no_exif() {
        let mut b = Block::parse(b"II\x2A\0\x08\0\0\0\0\0\0\0\0\0".to_vec()).unwrap();
        b.set_short(Dir::Ifd0, ORIENTATION, 1).unwrap();
        b.set_ascii(Dir::Ifd0, 0x010F, "Canon").unwrap();
        let scan = [&segment(0xDA, &[1, 1, 0])[..], &[0x12, 0xFF, 0xD9]].concat();
        let file = [vec![0xFF, 0xD8], segment(0xE1, &[EXIF_SIGNATURE, &b.bytes].concat()), segment(0xDB, &[0, 1]), scan.clone()].concat();
        let new = bare_bytes(&file, &Kept::default()).unwrap();
        assert_eq!(new, [vec![0xFF, 0xD8], segment(0xDB, &[0, 1]), scan].concat());
    }
}
