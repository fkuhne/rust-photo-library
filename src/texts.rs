//! The four texts a photographer writes on a photo, its title, caption, author and copyright, and
//! every place each lies (record 0031, PhotoMatch's record 0098). The Metadata Working Group's
//! guidelines, through ExifTool's MWG tags (read 2026-12-05), name XMP's Dublin Core, EXIF's and
//! IPTC's copies of the last three; IPTC's Photo Metadata Standard 2025.1 names the title's, and
//! IPTC's most bytes for each. Windows' own copies are read by Explorer before XMP (Microsoft's
//! photo metadata policies, read the same day). Dublin Core's is always written; EXIF's main copy
//! where there's EXIF, or made; the others only where a file has them, so that none disagrees.

use serde::{Deserialize, Serialize};

/// One of the four texts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Text {
    Title,
    Caption,
    Author,
    Copyright,
}

/// Where a text lies.
pub(crate) struct Copies {
    /// Dublin Core's property, always written: a list for the author, else a text in its languages.
    pub dc: &'static str,
    pub list: bool,
    /// XMP's TIFF copy, written only where the packet has it.
    pub tiff: Option<&'static str>,
    /// EXIF's copy in its first directory, made where missing, with the reader's name for it.
    pub exif: Option<(u16, &'static str)>,
    /// EXIF 3.0's copy in the EXIF directory, written only where the file has it.
    pub exif3: Option<(u16, &'static str)>,
    /// Windows' copy in the first directory, in UCS-2, written only where the file has it.
    pub windows: Option<(u16, &'static str)>,
    /// IPTC's dataset in record 2, its name, and the most bytes it holds.
    pub iptc: (u8, &'static str, usize),
}

impl Text {
    pub const ALL: [Text; 4] = [Text::Title, Text::Caption, Text::Author, Text::Copyright];

    pub(crate) fn copies(self) -> Copies {
        match self {
            Text::Title => Copies { dc: "title", list: false, tiff: None, exif: None, exif3: Some((0xA436, "ImageTitle")), windows: Some((0x9C9B, "XPTitle")), iptc: (5, "ObjectName", 64) },
            Text::Caption => Copies { dc: "description", list: false, tiff: Some("ImageDescription"), exif: Some((0x010E, "ImageDescription")), exif3: None, windows: None, iptc: (120, "Caption-Abstract", 2000) },
            Text::Author => Copies { dc: "creator", list: true, tiff: Some("Artist"), exif: Some((0x013B, "Artist")), exif3: None, windows: Some((0x9C9D, "XPAuthor")), iptc: (80, "By-line", 32) },
            Text::Copyright => Copies { dc: "rights", list: false, tiff: Some("Copyright"), exif: Some((0x8298, "Copyright")), exif3: None, windows: None, iptc: (116, "CopyrightNotice", 128) },
        }
    }

    /// Its name in a sentence: "the title".
    pub fn name(self) -> &'static str {
        match self {
            Text::Title => "title",
            Text::Caption => "caption",
            Text::Author => "author",
            Text::Copyright => "copyright",
        }
    }
}

/// `text` cut to at most `max` bytes, at a character's end, as IPTC's limits count bytes.
pub(crate) fn cut(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// A value as typed, cleaned: its ends trimmed; none if nothing's left, which removes the text.
pub fn cleaned(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|v| !v.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_cut_at_a_character_s_end() {
        assert_eq!(cut("Ana Gonçalves", 32), "Ana Gonçalves");
        // "ç" is two bytes, from 7 to 9: a limit of 8 ends before it.
        assert_eq!(cut("Ana Gonçalves", 8), "Ana Gon");
        assert_eq!(cut("Ana Gonçalves", 9), "Ana Gonç");
        assert_eq!(cleaned(Some("  Tram 28 \n")), Some("Tram 28"));
        assert_eq!(cleaned(Some(" \t")), None);
    }
}
