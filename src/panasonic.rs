//! Panasonic's maker notes, which LibRaw doesn't keep (the library's step 2.30, record 0035): read
//! from an RW2 file's embedded JPEG, IFD0's tag 0x002E, whose EXIF holds them. Their header is
//! "Panasonic\0\0\0", their directory 12 bytes in, its offsets from the EXIF block's start, in its
//! byte order or the other (ExifTool 13.55's `MakerNotes.pm`); the tags as ExifTool's
//! `Panasonic.pm` names them. The focus mode with the point, for manual focus (step 2.32, record 0036).

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use crate::ifd::Order;

/// IFD0's entry holding the embedded JPEG, in an RW2.
const JPG_FROM_RAW: u16 = 0x002E;
const EXIF_POINTER: u16 = 0x8769;
const MAKER_NOTE: u16 = 0x927C;
/// How the camera focused: 2 is manual; 1 auto, 4 to 8 AF modes (ExifTool 13.55's `Panasonic.pm`).
const FOCUS_MODE: u16 = 0x0007;
const MANUAL: u16 = 2;
/// The middle of the main AF area, x and y in shares of the frame, 0.0 to 1.0.
const AF_POINT_POSITION: u16 = 0x004D;
/// The AF area's width and height in shares of the frame, on recent bodies.
const AF_AREA_SIZE: u16 = 0x00DE;
const HEADER: &[u8] = b"Panasonic\0\0\0";
/// The most of the embedded JPEG read for its EXIF: one APP1 segment's 64 KB, and room for what
/// may come before it.
const HEAD: usize = 256 * 1024;
/// The most entries IFD0 is taken to hold, as `ifd`'s directories.
const MOST_ENTRIES: usize = 1000;

/// Where the camera focused, as the sensor sees the frame, and the AF area's size where recorded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Af {
    pub x: f64,
    pub y: f64,
    pub size: Option<(f64, f64)>,
}

/// What the maker notes say of the focus: whether it was manual, and the AF point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Focus {
    pub manual: bool,
    pub af: Option<Af>,
}

/// The focus of an RW2 file, or of Panasonic's older RAW, which has the same signature; `None` where
/// the file has no Panasonic maker notes: a file that isn't an RW2, or is damaged. Its point is
/// `None` where it has none: manual focus, which records "n/a", 4294967295/1024 for each, and
/// "none", 16777216; a point outside its frame, or zeros.
pub(crate) fn focus(path: &Path) -> Option<Focus> {
    let block = exif_block(path)?;
    focus_in(&block)
}

/// The embedded JPEG's EXIF block, from its TIFF header: read by seeking, as the RW2's raw data, 20
/// MB and more, isn't needed.
fn exif_block(path: &Path) -> Option<Vec<u8>> {
    let mut file = File::open(path).ok()?;
    let mut header = [0u8; 8];
    file.read_exact(&mut header).ok()?;
    let little = match &header[..2] {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let order = Order(little);
    if order.u16(&header, 2)? != 0x55 {
        return None;
    }
    let ifd0 = u64::from(order.u32(&header, 4)?);
    file.seek(SeekFrom::Start(ifd0)).ok()?;
    let mut count = [0u8; 2];
    file.read_exact(&mut count).ok()?;
    let count = usize::from(order.u16(&count, 0)?).min(MOST_ENTRIES);
    let mut entries = vec![0u8; count * 12];
    file.read_exact(&mut entries).ok()?;
    let (at, len) = (0..count).map(|i| i * 12).find(|&e| order.u16(&entries, e) == Some(JPG_FROM_RAW)).and_then(|e| Some((order.u32(&entries, e + 8)?, order.u32(&entries, e + 4)? as usize)))?;
    file.seek(SeekFrom::Start(u64::from(at))).ok()?;
    let mut jpeg = vec![0u8; len.min(HEAD)];
    file.read_exact(&mut jpeg).ok()?;
    app1_exif(&jpeg).map(<[u8]>::to_vec)
}

/// A JPEG's EXIF block, from APP1's "Exif\0\0", among the segments before its image data.
fn app1_exif(jpeg: &[u8]) -> Option<&[u8]> {
    if jpeg.get(..2)? != [0xFF, 0xD8] {
        return None;
    }
    let mut at = 2;
    loop {
        if *jpeg.get(at)? != 0xFF {
            return None;
        }
        let marker = *jpeg.get(at + 1)?;
        if marker == 0xFF {
            at += 1;
            continue;
        }
        if matches!(marker, 0xD9 | 0xDA) {
            return None;
        }
        let len = usize::from(u16::from_be_bytes([*jpeg.get(at + 2)?, *jpeg.get(at + 3)?]));
        let body = jpeg.get(at + 4..at + 2 + len)?;
        if marker == 0xE1 && body.starts_with(b"Exif\0\0") {
            return Some(&body[6..]);
        }
        at += 2 + len;
    }
}

/// The focus in an EXIF block whose maker notes are Panasonic's.
fn focus_in(block: &[u8]) -> Option<Focus> {
    let order = Order::of(block)?;
    if order.u16(block, 2)? != 42 {
        return None;
    }
    let ifd0 = order.u32(block, 4)? as usize;
    let exif = order.u32(block, order.find(block, ifd0, EXIF_POINTER)? + 8)? as usize;
    let note = order.u32(block, order.find(block, exif, MAKER_NOTE)? + 8)? as usize;
    if block.get(note..note + HEADER.len())? != HEADER {
        return None;
    }
    let dir = note + HEADER.len();
    // ExifTool takes the notes' byte order as unknown: the one whose entry count fits.
    let notes = [order, Order(!order.0)].into_iter().find(|o| o.entries(block, dir).is_some())?;
    let manual = notes.find(block, dir, FOCUS_MODE).and_then(|e| notes.short(block, e)) == Some(MANUAL);
    let pair = |tag| notes.rationals(block, notes.find(block, dir, tag)?);
    let af = pair(AF_POINT_POSITION).filter(|&(x, y)| (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y) && (x, y) != (0.0, 0.0)).map(|(x, y)| {
        let size = pair(AF_AREA_SIZE).filter(|&(w, h)| w > 0.0 && w <= 1.0 && h > 0.0 && h <= 1.0);
        Af { x, y, size }
    });
    Some(Focus { manual, af })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An EXIF block, little-endian or not, whose maker notes hold the focus mode `mode`, if any, and
    /// `tags`, each two rationals.
    fn block(little: bool, mode: Option<u16>, tags: &[(u16, [(u32, u32); 2])]) -> Vec<u8> {
        let o = |v: u32| if little { v.to_le_bytes() } else { v.to_be_bytes() };
        let s = |v: u16| if little { v.to_le_bytes() } else { v.to_be_bytes() };
        let mut b = Vec::new();
        b.extend_from_slice(if little { b"II" } else { b"MM" });
        b.extend_from_slice(&s(42));
        b.extend_from_slice(&o(8));
        // IFD0 at 8: the Exif pointer, to 26.
        b.extend_from_slice(&s(1));
        b.extend_from_slice(&s(EXIF_POINTER));
        b.extend_from_slice(&s(4));
        b.extend_from_slice(&o(1));
        b.extend_from_slice(&o(26));
        b.extend_from_slice(&o(0));
        // The Exif directory at 26: the maker notes, at 44.
        let entries = tags.len() + usize::from(mode.is_some());
        let notes_len = 12 + 2 + entries * 12 + tags.len() * 16;
        b.extend_from_slice(&s(1));
        b.extend_from_slice(&s(MAKER_NOTE));
        b.extend_from_slice(&s(7));
        b.extend_from_slice(&o(notes_len as u32));
        b.extend_from_slice(&o(44));
        b.extend_from_slice(&o(0));
        assert_eq!(b.len(), 44);
        b.extend_from_slice(HEADER);
        b.extend_from_slice(&s(entries as u16));
        if let Some(mode) = mode {
            // A short, held in the entry, its last two bytes empty.
            b.extend_from_slice(&s(FOCUS_MODE));
            b.extend_from_slice(&s(3));
            b.extend_from_slice(&o(1));
            b.extend_from_slice(&s(mode));
            b.extend_from_slice(&[0, 0]);
        }
        let values = 44 + 12 + 2 + entries * 12;
        for (i, (tag, _)) in tags.iter().enumerate() {
            b.extend_from_slice(&s(*tag));
            b.extend_from_slice(&s(5));
            b.extend_from_slice(&o(2));
            b.extend_from_slice(&o((values + i * 16) as u32));
        }
        for (_, pair) in tags {
            for (n, d) in pair {
                b.extend_from_slice(&o(*n));
                b.extend_from_slice(&o(*d));
            }
        }
        b
    }

    fn af_in(block: &[u8]) -> Option<Af> {
        focus_in(block).and_then(|f| f.af)
    }

    fn af(path: &Path) -> Option<Af> {
        focus(path).and_then(|f| f.af)
    }

    /// An RW2 file's start, its IFD0 holding the JPEG with `exif`.
    fn rw2(exif: &[u8]) -> Vec<u8> {
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 0, 0, 0xFF, 0xE1];
        jpeg.extend_from_slice(&((exif.len() + 8) as u16).to_be_bytes());
        jpeg.extend_from_slice(b"Exif\0\0");
        jpeg.extend_from_slice(exif);
        jpeg.extend_from_slice(&[0xFF, 0xD9]);
        let mut f = b"IIU\0".to_vec();
        f.extend_from_slice(&8u32.to_le_bytes());
        f.extend_from_slice(&1u16.to_le_bytes());
        f.extend_from_slice(&JPG_FROM_RAW.to_le_bytes());
        f.extend_from_slice(&7u16.to_le_bytes());
        f.extend_from_slice(&(jpeg.len() as u32).to_le_bytes());
        f.extend_from_slice(&26u32.to_le_bytes());
        f.extend_from_slice(&0u32.to_le_bytes());
        assert_eq!(f.len(), 26);
        f.extend_from_slice(&jpeg);
        f
    }

    const NA: (u32, u32) = (u32::MAX, 1024);

    #[test]
    fn the_point_and_the_area_are_read_in_either_byte_order_and_n_a_is_none() {
        let s9 = [(AF_POINT_POSITION, [(558, 1024), (452, 1024)]), (AF_AREA_SIZE, [(46, 1024), (60, 1024)])];
        for little in [true, false] {
            let af = af_in(&block(little, None, &s9)).unwrap();
            assert!((af.x - 0.545).abs() < 1e-3 && (af.y - 0.441).abs() < 1e-3, "{af:?}");
            let (w, h) = af.size.unwrap();
            assert!((w - 46.0 / 1024.0).abs() < 1e-9 && (h - 60.0 / 1024.0).abs() < 1e-9);
        }
        // Manual focus: both "n/a".
        assert_eq!(af_in(&block(true, None, &[(AF_POINT_POSITION, [NA, NA]), (AF_AREA_SIZE, [NA, NA])])), None);
        // "none", and zeros.
        assert_eq!(af_in(&block(true, None, &[(AF_POINT_POSITION, [(16_777_216, 1), (16_777_216, 1)])])), None);
        assert_eq!(af_in(&block(true, None, &[(AF_POINT_POSITION, [(0, 1), (0, 1)])])), None);
        // An older body: the point, no area.
        let older = af_in(&block(true, None, &[(AF_POINT_POSITION, [(1, 2), (1, 2)])])).unwrap();
        assert_eq!((older.x, older.y, older.size), (0.5, 0.5, None));
        let no_area = af_in(&block(true, None, &[(AF_POINT_POSITION, [(1, 2), (1, 2)]), (AF_AREA_SIZE, [NA, NA])])).unwrap();
        assert_eq!(no_area.size, None);
    }

    #[test]
    fn manual_focus_is_read_beside_the_point_in_either_byte_order() {
        let na = [(AF_POINT_POSITION, [NA, NA]), (AF_AREA_SIZE, [NA, NA])];
        for little in [true, false] {
            assert_eq!(focus_in(&block(little, Some(MANUAL), &na)), Some(Focus { manual: true, af: None }), "the S9's, in manual focus");
            let afs = focus_in(&block(little, Some(6), &[(AF_POINT_POSITION, [(1, 2), (1, 2)])])).unwrap();
            assert!(!afs.manual && afs.af.is_some(), "AF-S: {afs:?}");
        }
        // No focus mode, as an older body's: not manual.
        assert_eq!(focus_in(&block(true, None, &na)), Some(Focus { manual: false, af: None }));
    }

    #[test]
    fn an_rw2_s_point_is_read_from_its_embedded_jpeg() {
        let dir = std::env::temp_dir().join(format!("photo-library-panasonic-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("made.rw2");
        std::fs::write(&path, rw2(&block(true, None, &[(AF_POINT_POSITION, [(1, 4), (3, 4)])]))).unwrap();
        assert_eq!(af(&path), Some(Af { x: 0.25, y: 0.75, size: None }));
        // A TIFF of 42, a JPEG, or no maker notes: none.
        let mut tiff = rw2(&block(true, None, &[(AF_POINT_POSITION, [(1, 4), (3, 4)])]));
        tiff[2] = 42;
        std::fs::write(&path, tiff).unwrap();
        assert_eq!(af(&path), None);
        let mut other = block(true, None, &[(AF_POINT_POSITION, [(1, 4), (3, 4)])]);
        other[44..53].copy_from_slice(b"Leica\0\0\0\0");
        std::fs::write(&path, rw2(&other)).unwrap();
        assert_eq!(af(&path), None);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The sample RW2s, where they're found: the S5 II's and the GH7's points at the middle, with
    /// their AF areas, square on the sensor; the FZ8's RAW, from 2007, none.
    #[test]
    fn the_sample_rw2s_points() {
        let Some(dir) = std::env::var_os("PHOTO_SAMPLES").map(std::path::PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join("Pictures/photomatch-samples"))) else {
            return;
        };
        let s5 = dir.join("other-makers/Panasonic-DC-S5M2.RW2");
        if !s5.exists() {
            return;
        }
        let s5m2 = af(&s5).unwrap();
        let middle = |x: f64, y: f64| (x - 0.5).abs() < 0.01 && (y - 0.5).abs() < 0.01;
        assert!(middle(s5m2.x, s5m2.y), "{s5m2:?}");
        let (w, h) = s5m2.size.unwrap();
        assert!((w * 6000.0 - h * 4000.0).abs() < 5.0, "square on the sensor: {w} × {h}");
        let gh7 = af(&dir.join("other-makers/Panasonic-DC-GH7.RW2")).unwrap();
        assert!(middle(gh7.x, gh7.y), "{gh7:?}");
        assert!(gh7.size.is_some());
        assert_eq!(af(&dir.join("older-formats/Panasonic-DMC-FZ8.RAW")), None);
        // Both focused by AF: "Auto" and "Auto, Continuous", ExifTool says.
        assert!(!focus(&s5).unwrap().manual && !focus(&dir.join("other-makers/Panasonic-DC-GH7.RW2")).unwrap().manual);
    }
}
