//! Nikon's focus mode, from its maker notes, which LibRaw reads for their AF block but doesn't keep
//! (the library's step 2.32, record 0036). The maker notes found as the metadata reader finds them,
//! the Exif directory's tag 0x927C; Nikon's third kind, which every camera from the D100 on writes,
//! starts "Nikon\0\x02", a TIFF header 10 bytes in, its offsets from that header (ExifTool 13.55's
//! `MakerNotes.pm`). Its tag 0x0007, FocusMode, is text: "MANUAL", or "AF-S", "AF-C" and the like
//! (`Nikon.pm`).

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use crate::ifd::Order;

const MAKER_NOTE: u32 = 0x927C;
const HEADER: &[u8] = b"Nikon\0\x02";
/// The TIFF header's place in the maker notes.
const TIFF_AT: usize = 10;
const FOCUS_MODE: u16 = 0x0007;
/// The most of the maker notes read: the Z 8's are 215,042 bytes.
const MOST: u64 = 4 * 1024 * 1024;

/// Whether a Nikon file says it was focused by hand. False where it says otherwise, or nothing, or
/// can't be read.
pub(crate) fn manual(path: &Path) -> bool {
    focus_mode(path).is_some_and(|mode| mode == "MANUAL")
}

/// The file's FocusMode, as its maker notes have it.
fn focus_mode(path: &Path) -> Option<String> {
    let details = crate::metadata::read(path).ok()?;
    let field = details.fields.iter().find(|f| f.tag == Some(MAKER_NOTE) && f.group == "ExifIFD")?;
    let (at, len) = (field.at?, u64::from(field.count?).min(MOST));
    let mut file = File::open(path).ok()?;
    file.seek(SeekFrom::Start(at)).ok()?;
    let mut notes = vec![0u8; usize::try_from(len).ok()?];
    file.read_exact(&mut notes).ok()?;
    focus_mode_in(&notes)
}

/// The FocusMode in maker notes of Nikon's third kind.
fn focus_mode_in(notes: &[u8]) -> Option<String> {
    if !notes.starts_with(HEADER) {
        return None;
    }
    let tiff = notes.get(TIFF_AT..)?;
    let order = Order::of(tiff)?;
    if order.u16(tiff, 2)? != 42 {
        return None;
    }
    let dir = order.u32(tiff, 4)? as usize;
    order.text(tiff, order.find(tiff, dir, FOCUS_MODE)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Maker notes of Nikon's third kind holding the FocusMode `mode`, with its NUL, as text.
    fn notes(little: bool, mode: &str) -> Vec<u8> {
        let o = |v: u32| if little { v.to_le_bytes() } else { v.to_be_bytes() };
        let s = |v: u16| if little { v.to_le_bytes() } else { v.to_be_bytes() };
        let mut b = b"Nikon\0\x02\x11\0\0".to_vec();
        b.extend_from_slice(if little { b"II" } else { b"MM" });
        b.extend_from_slice(&s(42));
        b.extend_from_slice(&o(8));
        // The directory at 8 of the TIFF header: a version, then the FocusMode, its text after it.
        let text = [mode.as_bytes(), b"\0"].concat();
        b.extend_from_slice(&s(2));
        b.extend_from_slice(&s(0x0001));
        b.extend_from_slice(&s(7));
        b.extend_from_slice(&o(4));
        b.extend_from_slice(b"0211");
        b.extend_from_slice(&s(FOCUS_MODE));
        b.extend_from_slice(&s(2));
        b.extend_from_slice(&o(text.len() as u32));
        if text.len() <= 4 {
            let mut inline = text.clone();
            inline.resize(4, 0);
            b.extend_from_slice(&inline);
        } else {
            b.extend_from_slice(&o(8 + 2 + 2 * 12 + 4));
        }
        b.extend_from_slice(&o(0));
        if text.len() > 4 {
            b.extend_from_slice(&text);
        }
        b
    }

    #[test]
    fn the_focus_mode_is_read_in_either_byte_order_whether_it_fits_in_its_entry_or_not() {
        for little in [true, false] {
            assert_eq!(focus_mode_in(&notes(little, "MANUAL")).as_deref(), Some("MANUAL"));
            assert_eq!(focus_mode_in(&notes(little, "AF-S")).as_deref(), Some("AF-S"), "four bytes with its NUL: past the entry");
            assert_eq!(focus_mode_in(&notes(little, "AF")).as_deref(), Some("AF"), "held in the entry");
        }
        // Padded with spaces, as older bodies write it.
        assert_eq!(focus_mode_in(&notes(true, "MANUAL ")).as_deref(), Some("MANUAL"));
        // Another kind of maker notes: nothing.
        let mut other = notes(true, "MANUAL");
        other[6] = 1;
        assert_eq!(focus_mode_in(&other), None);
        assert_eq!(focus_mode_in(b"Nikon\0\x02"), None, "cut off");
    }

    /// The sample NEFs and NRW, where they're found: the D850's and the P1000's manual, as ExifTool
    /// reads them; the Z 6II's AF-S and the Z 8's AF-C.
    #[test]
    fn the_sample_nikons_focus_modes() {
        let Some(dir) = std::env::var_os("PHOTO_SAMPLES").map(std::path::PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join("Pictures/photomatch-samples"))) else {
            return;
        };
        let d850 = dir.join("other-makers/Nikon-D850.NEF");
        if !d850.exists() {
            return;
        }
        assert!(manual(&d850));
        assert!(manual(&dir.join("older-formats/Nikon-COOLPIX-P1000.NRW")));
        assert_eq!(focus_mode(&dir.join("other-makers/Nikon-Z-6_2.NEF")).as_deref(), Some("AF-S"));
        assert_eq!(focus_mode(&dir.join("other-makers/Nikon-Z-8.NEF")).as_deref(), Some("AF-C"));
    }
}
