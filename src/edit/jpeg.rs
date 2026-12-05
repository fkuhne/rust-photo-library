//! A JPEG taken apart at its segments, up to the start of its image data, and put back together
//! (record 0029). The image data, from the start-of-scan marker to the end of the file, is never
//! touched: a second image after it, as Multi-Picture files hold, comes along with it.

pub(crate) const EXIF_SIGNATURE: &[u8] = b"Exif\0\0";
pub(crate) const XMP_SIGNATURE: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
pub(crate) const PHOTOSHOP_SIGNATURE: &[u8] = b"Photoshop 3.0\0";
const MPF_SIGNATURE: &[u8] = b"MPF\0";
/// The most a segment holds: its 16-bit length counts itself (our reader's `containers.rs`).
pub(crate) const MAX_SEGMENT: usize = 65_533;

/// A segment: its marker, 0xE1 for APP1, and its data, without the length.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Segment {
    pub marker: u8,
    pub data: Vec<u8>,
}

#[derive(Clone, Debug)]
pub(crate) struct Jpeg {
    pub segments: Vec<Segment>,
    /// From the start-of-scan marker to the end of the file.
    pub tail: Vec<u8>,
}

/// `bytes` as segments and the image data after them; an error for anything that isn't a JPEG
/// whose segments read to its image, or one laid out in a way this doesn't write back as it was.
pub(crate) fn parse(bytes: &[u8]) -> Result<Jpeg, String> {
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return Err("isn't a JPEG file".into());
    }
    let mut segments = Vec::new();
    let mut pos = 2;
    loop {
        let Some(&[ff, marker]) = bytes.get(pos..pos + 2) else {
            return Err("ends before its image data".into());
        };
        if ff != 0xFF || marker == 0xFF || marker == 0x01 || (0xD0..=0xD8).contains(&marker) {
            // Fill bytes and markers with no length, before the image: rare, and not kept as they
            // were by putting the segments back together.
            return Err("has its details laid out in a way PhotoMatch doesn't write yet".into());
        }
        if marker == 0xD9 {
            return Err("has no image data".into());
        }
        if marker == 0xDA {
            return Ok(Jpeg { segments, tail: bytes[pos..].to_vec() });
        }
        let Some(&[hi, lo]) = bytes.get(pos + 2..pos + 4) else {
            return Err("ends inside a segment".into());
        };
        let length = usize::from(u16::from_be_bytes([hi, lo]));
        let Some(data) = bytes.get(pos + 4..pos + 2 + length).filter(|_| length >= 2) else {
            return Err("has a segment that reaches past its end".into());
        };
        segments.push(Segment { marker, data: data.to_vec() });
        pos += 2 + length;
    }
}

impl Jpeg {
    fn first(&self, marker: u8, signature: &[u8]) -> Option<usize> {
        self.segments.iter().position(|s| s.marker == marker && s.data.starts_with(signature))
    }

    pub(crate) fn exif(&self) -> Option<usize> {
        self.first(0xE1, EXIF_SIGNATURE)
    }

    pub(crate) fn xmp(&self) -> Option<usize> {
        self.first(0xE1, XMP_SIGNATURE)
    }

    pub(crate) fn photoshop(&self) -> Option<usize> {
        self.first(0xED, PHOTOSHOP_SIGNATURE)
    }

    pub(crate) fn mpf(&self) -> Option<usize> {
        self.first(0xE2, MPF_SIGNATURE)
    }

    /// The bytes of the file, from its parts.
    pub(crate) fn assemble(&self) -> Result<Vec<u8>, String> {
        let mut out = Vec::with_capacity(self.tail.len() + 65_536);
        out.extend_from_slice(&[0xFF, 0xD8]);
        for s in &self.segments {
            if s.data.len() > MAX_SEGMENT {
                return Err(format!("would need {} bytes in one of its segments, past the {MAX_SEGMENT} a segment holds", s.data.len()));
            }
            out.extend_from_slice(&[0xFF, s.marker]);
            out.extend_from_slice(&((s.data.len() + 2) as u16).to_be_bytes());
            out.extend_from_slice(&s.data);
        }
        out.extend_from_slice(&self.tail);
        Ok(out)
    }

    /// Where the image data starts in the assembled file: the length of everything before it.
    #[cfg(test)]
    pub(crate) fn head_len(&self) -> usize {
        2 + self.segments.iter().map(|s| s.data.len() + 4).sum::<usize>()
    }
}

/// An error if the segments after the Multi-Picture one changed their size, or it changed: the
/// second image's place is counted from that segment, and would no longer be right. Those before it
/// move it with the image, and change nothing.
pub(crate) fn mpf_kept(before: &Jpeg, after: &Jpeg) -> Result<(), String> {
    let Some(was) = before.mpf() else { return Ok(()) };
    let is = after.mpf().ok_or("would lose its second image's directory")?;
    let after_it = |jpeg: &Jpeg, at: usize| jpeg.segments[at + 1..].iter().map(|s| s.data.len() + 4).sum::<usize>();
    if before.segments[was] != after.segments[is] || after_it(before, was) != after_it(after, is) {
        return Err("keeps a second image whose place would move; PhotoMatch doesn't write that layout yet".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_jpeg_comes_apart_and_back_byte_for_byte() {
        let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x08];
        bytes.extend_from_slice(b"Exif\0\0");
        bytes.extend_from_slice(&[0xFF, 0xDB, 0x00, 0x03, 0x01, 0xFF, 0xDA, 0x00, 0x02, 0x11, 0x22, 0xFF, 0xD9]);
        let jpeg = parse(&bytes).unwrap();
        assert_eq!(jpeg.segments.len(), 2);
        assert_eq!(jpeg.exif(), Some(0));
        assert_eq!(jpeg.assemble().unwrap(), bytes);
        assert_eq!(jpeg.head_len(), bytes.len() - jpeg.tail.len());
        assert!(parse(b"\xFF\xD8\xFF\xFF\xE1").is_err(), "a fill byte");
        assert!(parse(b"\x89PNG").is_err());
    }
}
