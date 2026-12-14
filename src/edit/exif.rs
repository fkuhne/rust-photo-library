//! An EXIF block edited where it lies (PhotoExif's record 0012, the library's records 0029, 0032
//! and 0033): a JPEG's APP1 block, or a whole TIFF file, a DNG among them, whose image data then
//! lies between its details and what's added at its end. A value that fits its old room is written
//! there, the rest zeroed; one that doesn't goes at the block's end, on a word boundary, its entry
//! points there, and its old room is zeroed. A
//! directory that gains an entry is written whole at the end, its entries in order (TIFF 6.0,
//! section 2), what pointed to it points there, and its old place is zeroed; one that loses an entry
//! shrinks where it lies, the entry's value zeroed. Nothing already in the block moves: maker
//! notes, thumbnails and every value not asked for keep their offsets; and nothing removed or
//! replaced stays behind in the block's bytes, for anyone who looks to find.

/// The most a block holds in one APP1 segment: 65,533 bytes less "Exif\0\0".
pub(crate) const MAX_BLOCK: usize = 65_533 - 6;

/// The directories edited: Exif's for a time, GPS's for a place, Interop's for a copy's colour
/// space; IFD1, the thumbnail's, only to take a date out of it, as nothing is ever written there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub(crate) enum Dir {
    Ifd0,
    Ifd1,
    Exif,
    Gps,
    Interop,
}

/// IFD0's entries pointing to the Exif and GPS directories, and the Exif directory's to Interop's.
const EXIF_POINTER: u16 = 0x8769;
const GPS_POINTER: u16 = 0x8825;
const INTEROP_POINTER: u16 = 0xA005;
const BYTE: u16 = 1;
const ASCII: u16 = 2;
const SHORT: u16 = 3;
const LONG: u16 = 4;
const RATIONAL: u16 = 5;
const SRATIONAL: u16 = 10;

pub(crate) struct Block {
    pub bytes: Vec<u8>,
    little_endian: bool,
    /// The most it may grow to: a JPEG segment's room, or a TIFF file's 4 GB.
    limit: usize,
}

/// IFD0's entry pointing to the SubIFDs, a DNG's raw image among them; the image's strips and
/// tiles, a thumbnail's JPEG, the maker notes and a DNG's private data, kept byte for byte.
const SUB_IFDS: u16 = 0x014A;
const STRIPS: (u16, u16) = (0x0111, 0x0117);
const TILES: (u16, u16) = (0x0144, 0x0145);
const THUMBNAIL: (u16, u16) = (0x0201, 0x0202);
const MAKER_NOTE: u16 = 0x927C;
const DNG_PRIVATE: u16 = 0xC634;

impl Block {
    /// A JPEG's EXIF block, from its header, held to a segment's room.
    pub(crate) fn parse(bytes: Vec<u8>) -> Result<Block, String> {
        Self::parse_within(bytes, MAX_BLOCK)
    }

    /// A whole TIFF file, a DNG among them, or a HEIF file's Exif item: no segment's room to keep to.
    pub(crate) fn parse_file(bytes: Vec<u8>) -> Result<Block, String> {
        Self::parse_within(bytes, u32::MAX as usize)
    }

    fn parse_within(bytes: Vec<u8>, limit: usize) -> Result<Block, String> {
        let little_endian = match bytes.get(0..2) {
            Some(b"II") => true,
            Some(b"MM") => false,
            _ => return Err("has an EXIF block with no byte order".into()),
        };
        let block = Block { bytes, little_endian, limit };
        if block.bytes.len() < 8 || block.u16(2) != 42 {
            return Err("has an EXIF block PhotoMatch can't read".into());
        }
        block.entries_of(block.ifd0())?;
        Ok(block)
    }

    fn u16(&self, at: usize) -> u16 {
        let b = [self.bytes[at], self.bytes[at + 1]];
        if self.little_endian { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) }
    }

    /// A `u16` from an entry held apart from the block.
    fn u16_of(&self, b: &[u8]) -> u16 {
        let b = [b[0], b[1]];
        if self.little_endian { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) }
    }

    fn u32(&self, at: usize) -> u32 {
        let b = [self.bytes[at], self.bytes[at + 1], self.bytes[at + 2], self.bytes[at + 3]];
        if self.little_endian { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) }
    }

    fn u16_bytes(&self, v: u16) -> [u8; 2] {
        if self.little_endian { v.to_le_bytes() } else { v.to_be_bytes() }
    }

    fn u32_bytes(&self, v: u32) -> [u8; 4] {
        if self.little_endian { v.to_le_bytes() } else { v.to_be_bytes() }
    }

    fn put(&mut self, at: usize, bytes: &[u8]) {
        self.bytes[at..at + bytes.len()].copy_from_slice(bytes);
    }

    fn ifd0(&self) -> usize {
        self.u32(4) as usize
    }

    /// A directory's entry count, checked to lie in the block with its next pointer.
    fn entries_of(&self, dir: usize) -> Result<usize, String> {
        let count = self.bytes.get(dir..dir + 2).map(|_| self.u16(dir) as usize).ok_or("has an EXIF directory outside its block")?;
        if dir + 2 + count * 12 + 4 > self.bytes.len() {
            return Err("has an EXIF directory that reaches past its block".into());
        }
        Ok(count)
    }

    /// Where an entry with `tag` lies in the directory at `dir`.
    fn find(&self, dir: usize, tag: u16) -> Option<usize> {
        let count = self.entries_of(dir).ok()?;
        (0..count).map(|i| dir + 2 + i * 12).find(|&e| self.u16(e) == tag)
    }

    /// Where a directory lies, if the block has it.
    fn dir_at(&self, d: Dir) -> Option<usize> {
        let ifd0 = self.ifd0();
        let at = match d {
            Dir::Ifd0 => ifd0,
            Dir::Ifd1 => self.u32(ifd0 + 2 + self.entries_of(ifd0).ok()? * 12) as usize,
            Dir::Exif => self.u32(self.find(ifd0, EXIF_POINTER)? + 8) as usize,
            Dir::Gps => self.u32(self.find(ifd0, GPS_POINTER)? + 8) as usize,
            Dir::Interop => self.u32(self.find(self.dir_at(Dir::Exif)?, INTEROP_POINTER)? + 8) as usize,
        };
        (at != 0 && self.entries_of(at).is_ok()).then_some(at)
    }

    /// An entry's value: where it lies and how long it is; a value of four bytes or fewer lies in
    /// the entry itself.
    fn value_of(&self, entry: usize) -> Option<(usize, usize)> {
        let size = match self.u16(entry + 2) {
            1 | 2 | 6 | 7 => 1,
            3 | 8 => 2,
            4 | 9 | 11 | 13 => 4,
            5 | 10 | 12 => 8,
            _ => return None,
        };
        let len = size * self.u32(entry + 4) as usize;
        let at = if len <= 4 { entry + 8 } else { self.u32(entry + 8) as usize };
        (at + len <= self.bytes.len()).then_some((at, len))
    }

    /// A text value, without its closing NUL; none if the block hasn't it, or it isn't text.
    pub(crate) fn ascii(&self, d: Dir, tag: u16) -> Option<String> {
        let entry = self.find(self.dir_at(d)?, tag)?;
        if self.u16(entry + 2) != ASCII {
            return None;
        }
        let (at, len) = self.value_of(entry)?;
        let text = &self.bytes[at..at + len];
        let end = text.iter().position(|&b| b == 0).unwrap_or(text.len());
        String::from_utf8(text[..end].to_vec()).ok()
    }

    /// Sets a text value, with its closing NUL, the directory made if the block hasn't it.
    pub(crate) fn set_ascii(&mut self, d: Dir, tag: u16, text: &str) -> Result<(), String> {
        let mut value = text.as_bytes().to_vec();
        value.push(0);
        let count = value.len() as u32;
        self.set(d, tag, ASCII, count, &value)
    }

    /// Unsigned rationals, as numerators over denominators; none if the block hasn't them.
    pub(crate) fn rationals(&self, d: Dir, tag: u16) -> Option<Vec<(u32, u32)>> {
        let entry = self.find(self.dir_at(d)?, tag)?;
        if self.u16(entry + 2) != RATIONAL {
            return None;
        }
        let (at, len) = self.value_of(entry)?;
        Some((at..at + len).step_by(8).map(|i| (self.u32(i), self.u32(i + 4))).collect())
    }

    /// Sets unsigned rationals, as GPS's latitude and longitude, the directory made if needed.
    pub(crate) fn set_rationals(&mut self, d: Dir, tag: u16, values: &[(u32, u32)]) -> Result<(), String> {
        let value: Vec<u8> = values.iter().flat_map(|&(n, den)| [self.u32_bytes(n), self.u32_bytes(den)].concat()).collect();
        self.set(d, tag, RATIONAL, values.len() as u32, &value)
    }

    /// A number's first value, a SHORT's, a LONG's, a RATIONAL's or an SRATIONAL's, as the reader
    /// gives it; none if the block hasn't it, it's another type, or a ratio over 0 (the camera's
    /// details, record 0037).
    pub(crate) fn number(&self, d: Dir, tag: u16) -> Option<f64> {
        let entry = self.find(self.dir_at(d)?, tag)?;
        let (at, len) = self.value_of(entry)?;
        let ratio = |n: f64, den: f64| (den != 0.0).then(|| n / den);
        match self.u16(entry + 2) {
            SHORT if len >= 2 => Some(f64::from(self.u16(at))),
            LONG if len >= 4 => Some(f64::from(self.u32(at))),
            RATIONAL if len >= 8 => ratio(f64::from(self.u32(at)), f64::from(self.u32(at + 4))),
            SRATIONAL if len >= 8 => ratio(f64::from(self.u32(at) as i32), f64::from(self.u32(at + 4) as i32)),
            _ => None,
        }
    }

    /// Sets one SHORT, the directory made if needed.
    pub(crate) fn set_short(&mut self, d: Dir, tag: u16, v: u16) -> Result<(), String> {
        let value = self.u16_bytes(v);
        self.set(d, tag, SHORT, 1, &value)
    }

    /// Sets one LONG, the directory made if needed.
    pub(crate) fn set_long(&mut self, d: Dir, tag: u16, v: u32) -> Result<(), String> {
        let value = self.u32_bytes(v);
        self.set(d, tag, LONG, 1, &value)
    }

    /// Sets one signed rational, the directory made if needed.
    pub(crate) fn set_srational(&mut self, d: Dir, tag: u16, (n, den): (i32, i32)) -> Result<(), String> {
        let value = [self.u32_bytes(n as u32), self.u32_bytes(den as u32)].concat();
        self.set(d, tag, SRATIONAL, 1, &value)
    }

    /// Bytes, as GPS's version; none if the block hasn't them.
    pub(crate) fn bytes_of(&self, d: Dir, tag: u16) -> Option<Vec<u8>> {
        let entry = self.find(self.dir_at(d)?, tag)?;
        if self.u16(entry + 2) != BYTE {
            return None;
        }
        let (at, len) = self.value_of(entry)?;
        Some(self.bytes[at..at + len].to_vec())
    }

    /// Sets bytes, the directory made if needed.
    pub(crate) fn set_bytes(&mut self, d: Dir, tag: u16, values: &[u8]) -> Result<(), String> {
        self.set(d, tag, BYTE, values.len() as u32, values)
    }

    /// A value as written: its type and bytes; none if the block hasn't it.
    pub(crate) fn raw(&self, d: Dir, tag: u16) -> Option<(u16, Vec<u8>)> {
        let entry = self.find(self.dir_at(d)?, tag)?;
        let (at, len) = self.value_of(entry)?;
        Some((self.u16(entry + 2), self.bytes[at..at + len].to_vec()))
    }

    /// Sets a value of one of the byte-sized types, BYTE, UNDEFINED, or LONG for IPTC in a TIFF,
    /// `value` then a whole number of them; the directory made if needed.
    pub(crate) fn set_raw(&mut self, d: Dir, tag: u16, kind: u16, value: &[u8]) -> Result<(), String> {
        let size = match kind {
            BYTE | 7 => 1,
            LONG => 4,
            _ => return Err("has a detail of a type PhotoMatch doesn't write".into()),
        };
        if value.len() % size != 0 {
            return Err("has a detail of a length its type can't hold".into());
        }
        self.set(d, tag, kind, (value.len() / size) as u32, value)
    }

    fn set(&mut self, d: Dir, tag: u16, kind: u16, count: u32, value: &[u8]) -> Result<(), String> {
        let dir = match self.dir_at(d) {
            Some(at) => at,
            None => self.make_dir(d)?,
        };
        match self.find(dir, tag) {
            Some(entry) => {
                let old = self.value_of(entry);
                if value.len() <= 4 {
                    let mut raw = [0u8; 4];
                    raw[..value.len()].copy_from_slice(value);
                    self.put(entry + 8, &raw);
                } else if let Some((at, len)) = old.filter(|&(_, len)| len > 4 && value.len() <= len) {
                    self.put(at, value);
                    self.bytes[at + value.len()..at + len].fill(0);
                } else {
                    let at = self.append(value)?;
                    let raw = self.u32_bytes(at as u32);
                    self.put(entry + 8, &raw);
                    if let Some((old_at, old_len)) = old.filter(|&(_, len)| len > 4) {
                        self.bytes[old_at..old_at + old_len].fill(0);
                    }
                }
                let (kind, count) = (self.u16_bytes(kind), self.u32_bytes(count));
                self.put(entry + 2, &kind);
                self.put(entry + 4, &count);
            }
            None => {
                let raw = if value.len() <= 4 {
                    let mut raw = [0u8; 4];
                    raw[..value.len()].copy_from_slice(value);
                    raw
                } else {
                    let at = self.append(value)?;
                    self.u32_bytes(at as u32)
                };
                let entry = self.entry(tag, kind, count, raw);
                self.rewrite(d, dir, entry)?;
            }
        }
        self.fits()
    }

    /// Takes an entry out of a directory, its value zeroed where it lay; whether it was there.
    pub(crate) fn remove(&mut self, d: Dir, tag: u16) -> Result<bool, String> {
        let Some(dir) = self.dir_at(d) else { return Ok(false) };
        let Some(entry) = self.find(dir, tag) else { return Ok(false) };
        self.clear_value(entry);
        self.drop_entry(dir, entry);
        Ok(true)
    }

    /// Takes a directory out, with IFD0's pointer to it: each of its values, then the directory
    /// itself, zeroed where they lay (record 0032), as ExifTool's `-gps:all=` leaves none. Whether
    /// there was one.
    pub(crate) fn drop_dir(&mut self, d: Dir) -> Result<bool, String> {
        let pointer = match d {
            Dir::Ifd0 => return Err("would lose its first directory".into()),
            Dir::Exif => EXIF_POINTER,
            Dir::Gps => GPS_POINTER,
            Dir::Ifd1 | Dir::Interop => return Err("would lose a directory PhotoMatch doesn't take out".into()),
        };
        let ifd0 = self.ifd0();
        let Some(entry) = self.find(ifd0, pointer) else { return Ok(false) };
        if let Some(dir) = self.dir_at(d) {
            let count = self.entries_of(dir)?;
            for i in 0..count {
                self.clear_value(dir + 2 + i * 12);
            }
            self.bytes[dir..dir + 2 + count * 12 + 4].fill(0);
        }
        self.drop_entry(ifd0, entry);
        Ok(true)
    }

    /// The entries of a directory, by their tags, in order; none if the block hasn't it.
    pub(crate) fn tags(&self, d: Dir) -> Vec<u16> {
        let Some(dir) = self.dir_at(d) else { return Vec::new() };
        let count = self.entries_of(dir).unwrap_or(0);
        (0..count).map(|i| self.u16(dir + 2 + i * 12)).collect()
    }

    /// An entry's value zeroed, where it lies apart from the entry.
    fn clear_value(&mut self, entry: usize) {
        if let Some((at, len)) = self.value_of(entry).filter(|&(_, len)| len > 4) {
            self.bytes[at..at + len].fill(0);
        }
    }

    /// An entry taken out of its directory where the directory lies: the entries after it, and the
    /// next pointer, moved up by one, the room freed zeroed, the count one less.
    fn drop_entry(&mut self, dir: usize, entry: usize) {
        let count = self.u16(dir) as usize;
        let end = dir + 2 + count * 12 + 4;
        self.bytes.copy_within(entry + 12..end, entry);
        self.bytes[end - 12..end].fill(0);
        let less = self.u16_bytes(count as u16 - 1);
        self.put(dir, &less);
    }

    fn entry(&self, tag: u16, kind: u16, count: u32, raw: [u8; 4]) -> [u8; 12] {
        let mut e = [0u8; 12];
        e[0..2].copy_from_slice(&self.u16_bytes(tag));
        e[2..4].copy_from_slice(&self.u16_bytes(kind));
        e[4..8].copy_from_slice(&self.u32_bytes(count));
        e[8..12].copy_from_slice(&raw);
        e
    }

    fn fits(&self) -> Result<(), String> {
        if self.bytes.len() > self.limit {
            return Err(format!("would need an EXIF block of {} bytes, past the {} it can hold", self.bytes.len(), self.limit));
        }
        Ok(())
    }

    /// Where the image data lies, and what can't be read as details: every strip and tile of every
    /// directory, IFD0's chain and the SubIFDs within, a thumbnail's JPEG, the maker notes and a
    /// DNG's private data; each `(start, length)`, never edited, so kept byte for byte where it lies.
    pub(crate) fn image_and_private(&self) -> Result<Vec<(usize, usize)>, String> {
        let mut found = Vec::new();
        let mut queue: Vec<usize> = vec![self.ifd0()];
        let mut seen = std::collections::HashSet::new();
        while let Some(dir) = queue.pop() {
            if dir == 0 || !seen.insert(dir) {
                continue;
            }
            let count = self.entries_of(dir)?;
            let values = |tag: u16| -> Vec<usize> {
                let Some(entry) = self.find(dir, tag) else { return Vec::new() };
                let Some((at, len)) = self.value_of(entry) else { return Vec::new() };
                match self.u16(entry + 2) {
                    3 => (at..at + len).step_by(2).map(|i| self.u16(i) as usize).collect(),
                    4 | 13 => (at..at + len).step_by(4).map(|i| self.u32(i) as usize).collect(),
                    _ => Vec::new(),
                }
            };
            for (offsets, lengths) in [STRIPS, TILES, THUMBNAIL] {
                for (at, len) in values(offsets).into_iter().zip(values(lengths)) {
                    found.push((at, len));
                }
            }
            for tag in [MAKER_NOTE, DNG_PRIVATE] {
                if let Some((at, len)) = self.find(dir, tag).and_then(|e| self.value_of(e)) {
                    found.push((at, len));
                }
            }
            queue.extend(values(SUB_IFDS));
            queue.extend(values(EXIF_POINTER));
            let next = self.u32(dir + 2 + count * 12) as usize;
            // IFD0's chain: IFD1, a thumbnail, and on; a SubIFD's own next pointer isn't followed.
            if next != 0 && next + 2 <= self.bytes.len() {
                queue.push(next);
            }
        }
        if let Some(&(at, len)) = found.iter().find(|&&(at, len)| at + len > self.bytes.len()) {
            return Err(format!("has image data at {at} that reaches past its end, {len} bytes"));
        }
        Ok(found)
    }

    /// `value` at the block's end, on a word boundary; where it lies.
    fn append(&mut self, value: &[u8]) -> Result<usize, String> {
        if self.bytes.len() % 2 == 1 {
            self.bytes.push(0);
        }
        let at = self.bytes.len();
        self.bytes.extend_from_slice(value);
        if at > u32::MAX as usize {
            return Err("has an EXIF block too large".into());
        }
        Ok(at)
    }

    /// The directory at `dir` written again at the end, with `add` among its entries in order, its
    /// next pointer kept; what pointed to it points there, and its old place is zeroed.
    fn rewrite(&mut self, d: Dir, dir: usize, add: [u8; 12]) -> Result<usize, String> {
        let count = self.entries_of(dir)?;
        let mut entries: Vec<[u8; 12]> = (0..count).map(|i| self.bytes[dir + 2 + i * 12..dir + 14 + i * 12].try_into().unwrap()).collect();
        let next = self.u32(dir + 2 + count * 12);
        entries.push(add);
        entries.sort_by_key(|e| self.u16_of(&e[0..2]));
        let mut table = self.u16_bytes(entries.len() as u16).to_vec();
        entries.iter().for_each(|e| table.extend_from_slice(e));
        table.extend_from_slice(&self.u32_bytes(next));
        let at = self.append(&table)?;
        self.point_to(d, at)?;
        self.bytes[dir..dir + 2 + count * 12 + 4].fill(0);
        Ok(at)
    }

    /// A new, empty directory at the end, pointed to from IFD0.
    fn make_dir(&mut self, d: Dir) -> Result<usize, String> {
        if d == Dir::Ifd0 {
            return Err("has an EXIF block with no first directory".into());
        }
        let mut table = self.u16_bytes(0).to_vec();
        table.extend_from_slice(&self.u32_bytes(0));
        let at = self.append(&table)?;
        self.point_to(d, at)?;
        Ok(at)
    }

    /// What points to a directory: IFD0's entry for Exif's and GPS's, the Exif directory's for
    /// Interop's, made with its directory where missing.
    fn point_to(&mut self, d: Dir, at: usize) -> Result<(), String> {
        let (parent, pointer) = match d {
            Dir::Ifd0 => {
                let raw = self.u32_bytes(at as u32);
                self.put(4, &raw);
                return Ok(());
            }
            Dir::Ifd1 => return Err("would have its thumbnail's directory written, which PhotoMatch never does".into()),
            Dir::Exif => (Dir::Ifd0, EXIF_POINTER),
            Dir::Gps => (Dir::Ifd0, GPS_POINTER),
            Dir::Interop => (Dir::Exif, INTEROP_POINTER),
        };
        let dir = match self.dir_at(parent) {
            Some(dir) => dir,
            None => self.make_dir(parent)?,
        };
        let raw = self.u32_bytes(at as u32);
        match self.find(dir, pointer) {
            Some(entry) => self.put(entry + 8, &raw),
            None => {
                let entry = self.entry(pointer, LONG, 1, raw);
                self.rewrite(parent, dir, entry)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A little block: IFD0 with Make and a pointer to an Exif directory holding DateTimeOriginal,
    /// then IFD1's chain pointer, as cameras write them.
    fn block(little: bool) -> Block {
        let mut b = Block { bytes: if little { b"II\x2A\0\x08\0\0\0".to_vec() } else { b"MM\0\x2A\0\0\0\x08".to_vec() }, little_endian: little, limit: MAX_BLOCK };
        // IFD0 at 8: 2 entries, next 0x1234 (kept, never followed here).
        let make = b.entry(0x010F, ASCII, 4, *b"Cam\0");
        let exif_at = 8 + 2 + 2 * 12 + 4;
        let pointer = b.entry(EXIF_POINTER, LONG, 1, b.u32_bytes(exif_at as u32));
        let mut ifd0 = b.u16_bytes(2).to_vec();
        ifd0.extend_from_slice(&make);
        ifd0.extend_from_slice(&pointer);
        ifd0.extend_from_slice(&b.u32_bytes(0x1234));
        b.bytes.extend_from_slice(&ifd0);
        // Exif at 38: 1 entry, DateTimeOriginal's value after it.
        let value_at = exif_at + 2 + 12 + 4;
        let dto = b.entry(0x9003, ASCII, 20, b.u32_bytes(value_at as u32));
        let mut exif = b.u16_bytes(1).to_vec();
        exif.extend_from_slice(&dto);
        exif.extend_from_slice(&b.u32_bytes(0));
        b.bytes.extend_from_slice(&exif);
        b.bytes.extend_from_slice(b"2017:05:07 18:34:33\0");
        b
    }

    #[test]
    fn a_value_is_written_in_its_room_and_a_new_one_appended_in_order() {
        for little in [true, false] {
            let mut b = block(little);
            let before = b.bytes.clone();
            assert_eq!(b.ascii(Dir::Exif, 0x9003).as_deref(), Some("2017:05:07 18:34:33"));
            b.set_ascii(Dir::Exif, 0x9003, "2017:05:07 20:04:33").unwrap();
            assert_eq!(b.bytes.len(), before.len(), "in its own room");
            assert_eq!(b.ascii(Dir::Exif, 0x9003).as_deref(), Some("2017:05:07 20:04:33"));

            let snapshot = b.bytes.clone();
            let pointer = b.find(b.ifd0(), EXIF_POINTER).unwrap() + 8;
            b.set_ascii(Dir::Exif, 0x9011, "+05:30").unwrap();
            assert_eq!(b.ascii(Dir::Exif, 0x9011).as_deref(), Some("+05:30"));
            assert_eq!(b.ascii(Dir::Exif, 0x9003).as_deref(), Some("2017:05:07 20:04:33"), "kept in the directory written again");
            let changed: Vec<usize> = (0..snapshot.len()).filter(|&i| snapshot[i] != b.bytes[i]).collect();
            let old_exif = 8 + 2 + 2 * 12 + 4;
            assert!(changed.iter().all(|&i| (pointer..pointer + 4).contains(&i) || (old_exif..old_exif + 18).contains(&i)), "nothing moved but the pointer to Exif, its old place zeroed: {changed:?}");
            assert!(b.bytes[old_exif..old_exif + 18].iter().all(|&x| x == 0), "the old directory zeroed");
            let exif = b.dir_at(Dir::Exif).unwrap();
            assert!(exif >= before.len() && exif % 2 == 0, "at the end, on a word boundary");
            let tags: Vec<u16> = (0..b.u16(exif) as usize).map(|i| b.u16(exif + 2 + i * 12)).collect();
            assert_eq!(tags, [0x9003, 0x9011], "in order");

            b.set_ascii(Dir::Exif, 0x9011, "+05:30:00 longer").unwrap();
            assert_eq!(b.ascii(Dir::Exif, 0x9011).as_deref(), Some("+05:30:00 longer"), "too long for its room: appended");

            b.set_ascii(Dir::Gps, 0x001D, "2017:05:07").unwrap();
            assert_eq!(b.ascii(Dir::Gps, 0x001D).as_deref(), Some("2017:05:07"), "a GPS directory made");
            assert_eq!(b.ascii(Dir::Ifd0, 0x010F).as_deref(), Some("Cam"));
            assert_eq!(b.ascii(Dir::Exif, 0x9003).as_deref(), Some("2017:05:07 20:04:33"), "IFD0 written again keeps its pointer to Exif");
            let ifd0 = b.ifd0();
            assert_eq!(b.u32(ifd0 + 2 + b.u16(ifd0) as usize * 12), 0x1234, "and its next pointer");

            b.set_rationals(Dir::Gps, 0x0002, &[(37, 1), (48, 1), (294_000, 10_000)]).unwrap();
            assert_eq!(b.rationals(Dir::Gps, 0x0002), Some(vec![(37, 1), (48, 1), (294_000, 10_000)]));
            b.set_rationals(Dir::Gps, 0x0002, &[(38, 1), (0, 1), (5, 10_000)]).unwrap();
            assert_eq!(b.rationals(Dir::Gps, 0x0002), Some(vec![(38, 1), (0, 1), (5, 10_000)]), "in its own room");
            b.set_bytes(Dir::Gps, 0x0000, &[2, 3, 0, 0]).unwrap();
            assert_eq!(b.bytes_of(Dir::Gps, 0x0000), Some(vec![2, 3, 0, 0]), "four bytes, in the entry");
            assert_eq!(b.ascii(Dir::Gps, 0x001D).as_deref(), Some("2017:05:07"), "the GPS directory keeps its other entries");

            assert!(b.remove(Dir::Exif, 0x9011).unwrap());
            assert_eq!(b.ascii(Dir::Exif, 0x9011), None);
            assert!(!b.remove(Dir::Exif, 0x9011).unwrap());
        }
    }

    /// Nothing removed or replaced is left in the block's bytes: a value moved to the end, an entry
    /// taken out, a whole GPS directory dropped (record 0032).
    #[test]
    fn nothing_removed_stays_in_the_block() {
        let found = |b: &Block, needle: &[u8]| b.bytes.windows(needle.len()).any(|w| w == needle);
        for little in [true, false] {
            let mut b = block(little);
            b.set_ascii(Dir::Ifd0, 0x010E, "A caption to replace").unwrap();
            b.set_ascii(Dir::Ifd0, 0x010E, "A longer caption that can't fit the old room").unwrap();
            assert!(!found(&b, b"to replace"), "the old room zeroed");
            assert!(b.remove(Dir::Ifd0, 0x010E).unwrap());
            assert!(!found(&b, b"can't fit"), "a removed value zeroed");
            assert_eq!(b.ascii(Dir::Ifd0, 0x010F).as_deref(), Some("Cam"), "the others kept");
            assert_eq!(b.ascii(Dir::Exif, 0x9003).as_deref(), Some("2017:05:07 18:34:33"));
            let ifd0 = b.ifd0();
            assert_eq!(b.u32(ifd0 + 2 + b.u16(ifd0) as usize * 12), 0x1234, "the next pointer kept");

            b.set_rationals(Dir::Gps, 0x0002, &[(38, 1), (43, 1), (2_028, 100)]).unwrap();
            b.set_ascii(Dir::Gps, 0x0001, "N").unwrap();
            b.set_ascii(Dir::Gps, 0x001D, "2019:01:02").unwrap();
            let latitude: Vec<u8> = [(38u32, 1u32), (43, 1), (2_028, 100)].iter().flat_map(|&(n, d)| [b.u32_bytes(n), b.u32_bytes(d)].concat()).collect();
            assert!(found(&b, &latitude));
            let length = b.bytes.len();
            assert!(b.drop_dir(Dir::Gps).unwrap());
            assert_eq!(b.bytes.len(), length, "nothing appended");
            assert!(b.dir_at(Dir::Gps).is_none() && b.find(b.ifd0(), GPS_POINTER).is_none(), "no GPS directory, no pointer");
            assert!(!found(&b, &latitude) && !found(&b, b"2019:01:02"), "its values zeroed");
            assert_eq!(b.ascii(Dir::Ifd0, 0x010F).as_deref(), Some("Cam"));
            assert_eq!(b.ascii(Dir::Exif, 0x9003).as_deref(), Some("2017:05:07 18:34:33"));
            assert!(!b.drop_dir(Dir::Gps).unwrap(), "none the second time");
        }
    }

    #[test]
    fn a_block_past_a_segment_s_room_is_refused() {
        let mut b = block(true);
        let long = "x".repeat(MAX_BLOCK);
        assert!(b.set_ascii(Dir::Exif, 0x9003, &long).is_err());
    }
}
