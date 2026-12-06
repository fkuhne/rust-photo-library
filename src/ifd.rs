//! A TIFF directory read inside a block of bytes, its offsets from the block's start, as the maker
//! notes LibRaw doesn't keep hold them: Panasonic's (the library's step 2.30, record 0035) and
//! Nikon's (step 2.32, record 0036).

/// The most entries a directory is taken to hold: more means the other byte order, or a damaged one.
const MOST_ENTRIES: usize = 1000;

/// A byte order: little-endian where true.
#[derive(Clone, Copy)]
pub(crate) struct Order(pub bool);

impl Order {
    /// The order a TIFF header's "II" or "MM" names.
    pub fn of(header: &[u8]) -> Option<Order> {
        match header.get(..2)? {
            b"II" => Some(Order(true)),
            b"MM" => Some(Order(false)),
            _ => None,
        }
    }

    pub fn u16(self, bytes: &[u8], at: usize) -> Option<u16> {
        let b = [*bytes.get(at)?, *bytes.get(at + 1)?];
        Some(if self.0 { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) })
    }

    pub fn u32(self, bytes: &[u8], at: usize) -> Option<u32> {
        let b: [u8; 4] = bytes.get(at..at + 4)?.try_into().ok()?;
        Some(if self.0 { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) })
    }

    /// A directory's entry count, where it and its entries lie in the block.
    pub fn entries(self, block: &[u8], dir: usize) -> Option<usize> {
        let count = usize::from(self.u16(block, dir)?);
        (count > 0 && count <= MOST_ENTRIES && dir + 2 + count * 12 <= block.len()).then_some(count)
    }

    /// Where the entry with `tag` lies in the directory at `dir`.
    pub fn find(self, block: &[u8], dir: usize, tag: u16) -> Option<usize> {
        (0..self.entries(block, dir)?).map(|i| dir + 2 + i * 12).find(|&e| self.u16(block, e) == Some(tag))
    }

    /// An entry's one unsigned short, held in the entry itself; none where it holds another type.
    pub fn short(self, block: &[u8], entry: usize) -> Option<u16> {
        const SHORT: u16 = 3;
        (self.u16(block, entry + 2)? == SHORT && self.u32(block, entry + 4)? >= 1).then_some(())?;
        self.u16(block, entry + 8)
    }

    /// An entry's text, in the entry where it fits in four bytes, else where its offset says; its
    /// trailing NULs and spaces left off. None where it holds another type.
    pub fn text(self, block: &[u8], entry: usize) -> Option<String> {
        const ASCII: u16 = 2;
        if self.u16(block, entry + 2)? != ASCII {
            return None;
        }
        let count = self.u32(block, entry + 4)? as usize;
        let at = if count <= 4 { entry + 8 } else { self.u32(block, entry + 8)? as usize };
        let bytes = block.get(at..at.checked_add(count)?)?;
        let text: String = bytes.iter().take_while(|b| **b != 0).map(|b| *b as char).collect();
        Some(text.trim_end().to_string())
    }

    /// Two unsigned rationals, as numbers; none where the entry holds other than two, or one over 0.
    pub fn rationals(self, block: &[u8], entry: usize) -> Option<(f64, f64)> {
        const RATIONAL: u16 = 5;
        if self.u16(block, entry + 2)? != RATIONAL || self.u32(block, entry + 4)? != 2 {
            return None;
        }
        let at = self.u32(block, entry + 8)? as usize;
        let ratio = |i: usize| -> Option<f64> {
            let (n, d) = (self.u32(block, at + i * 8)?, self.u32(block, at + i * 8 + 4)?);
            (d != 0).then(|| f64::from(n) / f64::from(d))
        };
        Some((ratio(0)?, ratio(1)?))
    }
}
