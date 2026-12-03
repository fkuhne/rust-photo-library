//! Every detail a photo holds, read by the file's own structure (record 0026): EXIF's directories,
//! XMP and IPTC, each field with its group, its tag, its name, its type and its value, and the
//! place of its value in the file, which a writer edits (PhotoExif's record 0012). A file is only ever
//! read here.

mod containers;
mod iptc;
mod source;
mod tags;
mod tiff;
mod xmp;

use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;

use crate::problem::Problem;
use source::{FileSource, Source};

/// One detail of a photo.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Field {
    /// Where it lives, as ExifTool's groups name it: IFD0, ExifIFD, GPS, InteropIFD, IFD1, SubIFD,
    /// MakerNotes, XMP-dc, IPTC, and so on.
    pub group: String,
    /// Its number: EXIF's tag, or IPTC's dataset; none for XMP.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<u32>,
    /// Its name, by its standard; XMP's with its prefix, such as "dc:title".
    pub name: String,
    /// Its type: TIFF's, such as "ascii" or "rational"; "xmp" or "iptc".
    #[serde(rename = "type")]
    pub kind: &'static str,
    /// How many values it holds, as its directory says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
    /// Its value: text, a number or a list; a block too large to show, or not decoded, as
    /// `{"bytes": n}`; null where it couldn't be read.
    pub value: Value,
    /// Where its value lies in the file, in bytes from its start.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<u64>,
}

/// A photo's details: the `read` command's reply.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Details {
    pub photo: PathBuf,
    /// The format, as told by the file's signature: "jpeg", "tiff" for TIFF and the RAW formats
    /// built on it, "heif", "cr3" and so on.
    pub format: &'static str,
    pub fields: Vec<Field>,
    /// What wasn't read, and why, in a sentence each.
    pub notes: Vec<String>,
}

/// What the readers gather as they walk a file.
#[derive(Debug, Default)]
pub(crate) struct Found {
    pub fields: Vec<Field>,
    pub notes: Vec<String>,
    /// IPTC blocks read so far, which name the next one's group.
    pub iptc_blocks: usize,
}

impl Found {
    /// Adds a note, once.
    pub(crate) fn note(&mut self, note: impl Into<String>) {
        let note = note.into();
        if !self.notes.contains(&note) {
            self.notes.push(note);
        }
    }
}

/// Reads every detail of `photo`. A format not walked yet gives a reply with a note,
/// not a problem; a file that's missing or can't be opened gives a problem.
pub fn read(photo: &Path) -> Result<Details, Problem> {
    let unreadable = |e: io::Error| {
        let cause = format!("{} couldn't be read: {e}", photo.display());
        match e.kind() {
            io::ErrorKind::NotFound => Problem::PhotoGone { cause },
            io::ErrorKind::PermissionDenied => Problem::PhotoNotAllowed { cause },
            _ => Problem::Damaged { cause },
        }
    };
    let mut src = FileSource::open(photo).map_err(unreadable)?;
    let head = src.read_at(0, src.len().min(64) as usize).map_err(unreadable)?;
    let format = containers::format_of(&head);
    let mut found = Found::default();
    containers::walk(format, &mut src, &mut found);
    Ok(Details { photo: photo.to_path_buf(), format: format.name(), fields: found.fields, notes: found.notes })
}
