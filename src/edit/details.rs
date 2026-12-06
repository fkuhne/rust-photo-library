//! A photo's details as the edits see them, whatever file holds them (the library's records 0029,
//! 0033 and 0034): its EXIF block, its XMP packet's text and its IPTC datasets, taken out of the
//! file, edited, then put back where they were. A JPEG holds them in its segments; a TIFF, DNG among
//! them, is itself the EXIF block, its XMP in IFD0's tag 700 and its IPTC in tag 33723 (Adobe's DNG
//! specification 1.6.0.0, "Metadata"); a HEIF file, HEIC among them, holds an Exif item and an XMP
//! item, and no IPTC. Each container says what it keeps byte for byte, for the checks, and where
//! the old file and the new one line up, for the journal.

use super::exif::{Block, Dir};
use super::heif::{self, Heif};
use super::iptc::{Datasets, Resources};
use super::jpeg::{self, EXIF_SIGNATURE, Jpeg, PHOTOSHOP_SIGNATURE, XMP_SIGNATURE};
use crate::xmp_text::Packet;

/// IFD0's tags for XMP and IPTC in a TIFF.
const TIFF_XMP: u16 = 0x02BC;
const TIFF_IPTC: u16 = 0x83BB;
/// TIFF's types a packet or IPTC may be written as: BYTE, UNDEFINED, LONG.
const BYTE: u16 = 1;
const UNDEFINED: u16 = 7;
const LONG: u16 = 4;

pub(crate) enum Kind {
    Jpeg(Jpeg),
    /// The types IFD0's XMP and IPTC were written as, kept when written again.
    Tiff { xmp_type: u16, iptc_type: u16 },
    /// The file's items, and the Exif item's start before its TIFF header and data as read.
    Heif { heif: Box<Heif>, exif_prefix: Vec<u8>, exif_was: Option<Vec<u8>> },
}

pub(crate) struct Details {
    pub kind: Kind,
    /// The EXIF block: a JPEG's APP1 segment, a TIFF's whole file.
    pub exif: Option<Block>,
    /// The XMP packet's text, as edited.
    pub xmp: Option<String>,
    xmp_was: Option<String>,
    /// IPTC's datasets, as edited.
    pub iptc: Option<Datasets>,
    iptc_was: Option<Vec<u8>>,
}

/// A file's XMP packet, read without taking a copy of the whole file: a JPEG's segment, a TIFF's
/// IFD0 entry.
pub(crate) fn xmp_in(bytes: &[u8]) -> Result<Option<String>, String> {
    let text = |data: &[u8]| {
        let end = data.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
        String::from_utf8(data[..end].to_vec()).map_err(|_| "has an XMP packet that isn't UTF-8".to_string())
    };
    if bytes.starts_with(&[0xFF, 0xD8]) {
        let jpeg = jpeg::parse(bytes)?;
        return jpeg.xmp().map(|i| text(&jpeg.segments[i].data[XMP_SIGNATURE.len()..])).transpose();
    }
    if heif::is_heif(bytes) {
        return Heif::parse(bytes)?.xmp.map(|i| text(&i.data)).transpose();
    }
    if !is_tiff(bytes) {
        return Err("isn't a kind of file PhotoMatch writes details into".into());
    }
    let little = bytes[0] == b'I';
    let u16_at = |at: usize| bytes.get(at..at + 2).map(|b| if little { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) });
    let u32_at = |at: usize| bytes.get(at..at + 4).map(|b| { let b = [b[0], b[1], b[2], b[3]]; if little { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) } } as usize);
    let bad = || "has a first directory PhotoMatch can't read".to_string();
    let ifd0 = u32_at(4).ok_or_else(bad)?;
    let count = u16_at(ifd0).ok_or_else(bad)? as usize;
    for i in 0..count {
        let entry = ifd0 + 2 + i * 12;
        if u16_at(entry).ok_or_else(bad)? != TIFF_XMP {
            continue;
        }
        let size = match u16_at(entry + 2).ok_or_else(bad)? { BYTE | UNDEFINED => 1, _ => return Err(bad()) };
        let len = size * u32_at(entry + 4).ok_or_else(bad)?;
        let at = if len <= 4 { entry + 8 } else { u32_at(entry + 8).ok_or_else(bad)? };
        return bytes.get(at..at + len).map(text).transpose().and_then(|t| t.map(Some).ok_or_else(bad));
    }
    Ok(None)
}

/// Whether the bytes are a TIFF's, by its header.
pub(crate) fn is_tiff(bytes: &[u8]) -> bool {
    bytes.starts_with(b"II\x2A\0") || bytes.starts_with(b"MM\0\x2A")
}

impl Details {
    /// A file's details, by its signature: a JPEG or a TIFF.
    pub(crate) fn parse(bytes: &[u8]) -> Result<Details, String> {
        if bytes.starts_with(&[0xFF, 0xD8]) {
            Self::jpeg(jpeg::parse(bytes)?)
        } else if is_tiff(bytes) {
            Self::tiff(bytes.to_vec())
        } else if heif::is_heif(bytes) {
            Self::heif(bytes)
        } else {
            Err("isn't a kind of file PhotoMatch writes details into".into())
        }
    }

    fn jpeg(jpeg: Jpeg) -> Result<Details, String> {
        let exif = jpeg.exif().map(|i| Block::parse(jpeg.segments[i].data[EXIF_SIGNATURE.len()..].to_vec())).transpose()?;
        let xmp = jpeg.xmp().map(|i| String::from_utf8(jpeg.segments[i].data[XMP_SIGNATURE.len()..].to_vec()).map_err(|_| "has an XMP packet that isn't UTF-8".to_string())).transpose()?;
        let iptc = match jpeg.photoshop() {
            Some(i) => Resources::parse(&jpeg.segments[i].data[PHOTOSHOP_SIGNATURE.len()..])?.iptc().map(Datasets::parse).transpose()?,
            None => None,
        };
        let iptc_was = iptc.as_ref().map(Datasets::assemble);
        Ok(Details { kind: Kind::Jpeg(jpeg), exif, xmp_was: xmp.clone(), xmp, iptc, iptc_was })
    }

    fn tiff(bytes: Vec<u8>) -> Result<Details, String> {
        let block = Block::parse_file(bytes)?;
        let (xmp_type, xmp) = match block.raw(Dir::Ifd0, TIFF_XMP) {
            Some((kind, data)) => {
                let end = data.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
                (kind, Some(String::from_utf8(data[..end].to_vec()).map_err(|_| "has an XMP packet that isn't UTF-8".to_string())?))
            }
            None => (BYTE, None),
        };
        let (iptc_type, iptc) = match block.raw(Dir::Ifd0, TIFF_IPTC) {
            Some((kind, data)) => (kind, Some(Datasets::parse(&data)?)),
            None => (UNDEFINED, None),
        };
        let iptc_was = iptc.as_ref().map(Datasets::assemble);
        Ok(Details { kind: Kind::Tiff { xmp_type, iptc_type }, exif: Some(block), xmp_was: xmp.clone(), xmp, iptc, iptc_was })
    }

    fn heif(bytes: &[u8]) -> Result<Details, String> {
        let heif = Heif::parse(bytes)?;
        let (exif_prefix, exif) = match &heif.exif {
            Some(item) if !item.data.is_empty() => {
                let (prefix, tiff) = heif::exif_parts(&item.data)?;
                (prefix, Some(Block::parse_file(tiff)?))
            }
            _ => (heif::EXIF_PREFIX.to_vec(), None),
        };
        let exif_was = heif.exif.as_ref().map(|i| i.data.clone());
        let xmp = match &heif.xmp {
            Some(item) if !item.data.is_empty() => {
                let end = item.data.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
                Some(String::from_utf8(item.data[..end].to_vec()).map_err(|_| "has an XMP packet that isn't UTF-8".to_string())?)
            }
            _ => None,
        };
        Ok(Details { kind: Kind::Heif { heif: Box::new(heif), exif_prefix, exif_was }, exif, xmp_was: xmp.clone(), xmp, iptc: None, iptc_was: None })
    }

    /// The EXIF block, made where the file has none: an empty little-endian one, held to a
    /// segment's room in a JPEG.
    pub(crate) fn exif_made(&mut self) -> Result<&mut Block, String> {
        if self.exif.is_none() {
            let empty = b"II\x2A\0\x08\0\0\0\0\0\0\0\0\0".to_vec();
            self.exif = Some(if matches!(self.kind, Kind::Jpeg(_)) { Block::parse(empty)? } else { Block::parse_file(empty)? });
        }
        Ok(self.exif.as_mut().unwrap())
    }

    /// The XMP packet, made where the file has none: an empty packet with room to grow, as the XMP
    /// specification's part 3 advises; whether it was made.
    pub(crate) fn xmp_made(&mut self) -> bool {
        if self.xmp.is_some() {
            return false;
        }
        let padding = format!("{}\n", " ".repeat(99)).repeat(20);
        // Without the toolkit's name a sidecar's packet carries, a detail nobody asked for.
        let empty = Packet::new().text().replace(" x:xmptk=\"photo-library\"", "");
        self.xmp = Some(format!("<?xpacket begin=\"\u{FEFF}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n{empty}{padding}<?xpacket end=\"w\"?>"));
        true
    }

    /// A packet made and left unused, taken back out.
    pub(crate) fn xmp_unmade(&mut self) {
        self.xmp = self.xmp_was.clone();
    }

    /// The file's bytes with the details put back; the windows where it lines up with `old`,
    /// `(start in old, start in new, length)`, for the journal; and the stretches of `old` it must
    /// keep byte for byte, `(start in old, start in new, length)`, for the checks: a TIFF's image
    /// data, maker notes and private data, a HEIF file's other items. A JPEG's image data and the
    /// segments not edited are checked apart, by `check`.
    #[allow(clippy::type_complexity)]
    pub(crate) fn assemble(self, old: &[u8]) -> Result<(Vec<u8>, Vec<(usize, usize, usize)>, Vec<(usize, usize, usize)>), String> {
        let xmp_changed = self.xmp != self.xmp_was;
        let iptc_now = self.iptc.as_ref().map(Datasets::assemble);
        let iptc_changed = iptc_now != self.iptc_was;
        match self.kind {
            Kind::Jpeg(before) => {
                let mut after = before.clone();
                if let Some(block) = &self.exif {
                    let data = [EXIF_SIGNATURE, &block.bytes].concat();
                    match after.exif() {
                        Some(i) => after.segments[i].data = data,
                        None => {
                            let at = after.segments.iter().take_while(|s| s.marker == 0xE0).count();
                            after.segments.insert(at, jpeg::Segment { marker: 0xE1, data });
                        }
                    }
                }
                if xmp_changed {
                    if let Some(text) = &self.xmp {
                        let data = [XMP_SIGNATURE, text.as_bytes()].concat();
                        match after.xmp() {
                            Some(i) => after.segments[i].data = data,
                            None => {
                                let at = after.segments.iter().take_while(|s| s.marker == 0xE0 || (s.marker == 0xE1 && s.data.starts_with(EXIF_SIGNATURE))).count();
                                after.segments.insert(at, jpeg::Segment { marker: 0xE1, data });
                            }
                        }
                    }
                }
                if iptc_changed {
                    if let (Some(i), Some(sets)) = (after.photoshop(), iptc_now) {
                        let mut resources = Resources::parse(&after.segments[i].data[PHOTOSHOP_SIGNATURE.len()..])?;
                        resources.set_iptc(sets);
                        after.segments[i].data = [PHOTOSHOP_SIGNATURE, &resources.assemble()].concat();
                    }
                }
                jpeg::mpf_kept(&before, &after)?;
                let new = after.assemble()?;
                let tail = before.tail.len();
                let window = (old.len() - tail, new.len() - tail, tail);
                Ok((new, vec![window], Vec::new()))
            }
            Kind::Tiff { xmp_type, iptc_type } => {
                let mut block = self.exif.ok_or("has no first directory")?;
                let kept = block.image_and_private()?.into_iter().map(|(at, len)| (at, at, len)).collect();
                if xmp_changed {
                    if let Some(text) = &self.xmp {
                        block.set_raw(Dir::Ifd0, TIFF_XMP, xmp_type, text.as_bytes())?;
                    }
                }
                if iptc_changed {
                    if let Some(mut sets) = iptc_now {
                        if iptc_type == LONG {
                            sets.resize(sets.len().next_multiple_of(4), 0);
                        }
                        block.set_raw(Dir::Ifd0, TIFF_IPTC, iptc_type, &sets)?;
                    }
                }
                let new = block.bytes;
                Ok((new, vec![(0, 0, old.len())], kept))
            }
            Kind::Heif { heif, exif_prefix, exif_was } => {
                let exif = self.exif.map(|block| [exif_prefix, block.bytes].concat()).filter(|data| Some(data) != exif_was.as_ref());
                let xmp = if xmp_changed { self.xmp.map(String::into_bytes) } else { None };
                heif.assemble(old, exif, xmp)
            }
        }
    }
}
