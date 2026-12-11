//! Reading photos, RAW or image files, behind an interface of our own (records 0007 and 0010).
//!
//! Nothing outside the readers knows that LibRaw, the `image` crate or EXIF do the work.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use image::ImageFormat;
use serde::{Deserialize, Serialize};

use crate::apple;
use crate::drive::Drive;
use crate::image_file::{self, ImageFileReader};
use crate::problem::Problem;
use crate::raw::{self, LibRawReader};

/// What the app needs from a photo file to browse it.
pub struct Photo {
    /// The previews read, smallest first: from a RAW file, only the one the read wanted. A RAW
    /// file holds JPEGs: Sony bodies hold 160×120 and 1616×1080 ones, and newer bodies a
    /// full-size one too. An image file's only preview is the image itself. Empty when the
    /// file holds none the app can show and it can't develop one; the details are there all
    /// the same.
    pub previews: Vec<Preview>,
    /// Why `previews` is empty.
    pub no_preview: Option<Problem>,
    pub orientation: Orientation,
    pub info: PhotoInfo,
}

pub struct Preview {
    pub width: u32,
    pub height: u32,
    pub format: ImageFormat,
    /// As stored in the file.
    pub bytes: Vec<u8>,
    /// Whether the preview's own EXIF says how to turn it, as an image file's does. Web views
    /// turn such a JPEG by themselves; a RAW file's previews carry no such tag.
    pub tagged_orientation: bool,
    /// Made by the app, developed from RAW data or decoded by the OS, rather than as the file
    /// stores it: worth keeping in the cache once made (plan step 2.26).
    pub made: bool,
}

impl Photo {
    /// The smallest preview whose long side is at least `long_side`, or else the largest; or
    /// why there's none.
    pub fn preview_for(&self, long_side: u32) -> Result<&Preview, Problem> {
        self.previews.iter().find(|p| p.width.max(p.height) >= long_side).or(self.previews.last()).ok_or_else(|| self.why_no_preview())
    }

    pub fn into_largest_preview(mut self) -> Result<Preview, Problem> {
        self.previews.pop().ok_or_else(|| self.why_no_preview())
    }

    fn why_no_preview(&self) -> Problem {
        self.no_preview.clone().unwrap_or_else(|| "it has no preview to show".into())
    }
}

/// How the preview must be turned to stand upright.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orientation {
    Normal,
    Rotate90,
    Rotate180,
    Rotate270,
}

impl Orientation {
    pub fn is_sideways(self) -> bool {
        matches!(self, Orientation::Rotate90 | Orientation::Rotate270)
    }
}

/// Where a photo was taken, in degrees, north and east positive (record 0010).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Position {
    pub latitude: f64,
    pub longitude: f64,
}

impl Position {
    /// A position, if it is one: within range, and not 0 and 0, which an empty GPS block gives,
    /// as several cameras write one.
    pub fn new(latitude: f64, longitude: f64) -> Option<Position> {
        let valid = latitude.is_finite() && longitude.is_finite() && latitude.abs() <= 90.0 && longitude.abs() <= 180.0;
        (valid && (latitude != 0.0 || longitude != 0.0)).then_some(Position { latitude, longitude })
    }
}

/// What `PhotoInfo` holds, by version: details cached at an older one are read again, the
/// thumbnail kept (record 0010). 1: the position; 2: the time's milliseconds, the drive mode and
/// the camera's serial number (record 0023); 3: a RAW file's time taken from EXIF's
/// DateTimeOriginal rather than LibRaw's timestamp (record 0040).
pub const DETAILS_VERSION: u32 = 3;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoInfo {
    pub make: String,
    pub model: String,
    pub lens: String,
    /// As set on the camera's clock, `YYYY-MM-DD HH:MM:SS`.
    pub captured_at: Option<String>,
    /// The milliseconds `captured_at` leaves out, where the file records them, from EXIF's
    /// SubSecTimeOriginal (record 0023).
    #[serde(default)]
    pub captured_ms: Option<u16>,
    /// Whether the shutter was released one frame at a time or continuously, where the file says
    /// so in a way the library reads (record 0023).
    #[serde(default)]
    pub drive: Option<Drive>,
    /// The camera body's serial number, to tell two bodies of one model apart; empty where none is
    /// recorded (record 0023).
    #[serde(default)]
    pub serial: String,
    pub iso: u32,
    pub shutter_seconds: f32,
    pub aperture: f32,
    pub focal_length_mm: f32,
    /// The photo's size, upright: a portrait photo is taller than wide.
    pub width: u32,
    pub height: u32,
    /// The largest preview's size.
    pub preview_width: u32,
    pub preview_height: u32,
    /// The thumbnail's size, upright, so the grid can give each photo its shape. Set by the
    /// thumbnail cache when it makes one; 0 until then.
    #[serde(default)]
    pub thumb_width: u32,
    #[serde(default)]
    pub thumb_height: u32,
    /// Why the photo can't be shown, when its details could be read but no thumbnail made.
    #[serde(default)]
    pub no_preview: Option<Problem>,
    /// Where it was taken, from the file's GPS; an app may look in its sidecar too,
    /// `sidecar::position` (record 0010).
    #[serde(default)]
    pub position: Option<Position>,
    /// `DETAILS_VERSION` when the details were read; 0 for those cached before it.
    #[serde(default)]
    pub details_version: u32,
}

/// What a read is for, so that a RAW file's reader takes out only the preview it needs, not all
/// of them (record 0016).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    /// The smallest preview whose long side is at least this, or else the largest: for a
    /// thumbnail.
    AtLeast(u32),
    /// The largest preview: for the large view.
    Largest,
    /// The smallest preview: shown for a moment while the thumbnail is made (plan step 2.25).
    Smallest,
    /// The photo at its full resolution, for zooming in: the largest preview if it's about the
    /// photo's own size, or else the RAW data developed at full size (plan step 2.26).
    Full,
    /// No preview, only the details: to read again details cached before what they hold grew,
    /// the thumbnail kept (record 0010).
    Details,
}

pub trait PhotoReader: Send + Sync {
    /// The photo's details, and the preview `want` asks for. An image file is its own preview.
    fn read(&self, path: &Path, want: Want) -> Result<Photo, Problem>;
}

/// Reads RAW files with LibRaw and image files with the `image` crate, by their extension.
pub struct Readers;

impl PhotoReader for Readers {
    fn read(&self, path: &Path, want: Want) -> Result<Photo, Problem> {
        if raw::is_raw(path) {
            LibRawReader.read(path, want)
        } else if image_file::is_image(path) {
            ImageFileReader.read(path, want)
        } else {
            Err(format!("{} isn't a kind of photo PhotoMatch reads", path.display()).into())
        }
    }
}

pub fn is_supported(path: &Path) -> bool {
    raw::is_raw(path) || image_file::is_image(path)
}

/// Whether `path` ends in one of `extensions`, ignoring case.
pub(crate) fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| extensions.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// The photos to show among `files`, in their order, each with the JPEG shot beside it, if
/// any. A JPEG with the same name as a RAW file in the same folder shows once, as the RAW
/// file (record 0011). So does an iPhone's edited render beside its original, `IMG_E6594.heic`
/// beside `IMG_6594.HEIC`, where Apple's adjustments lie beside the original too (record 0038).
pub fn pair(files: Vec<PathBuf>) -> Vec<(PathBuf, Option<PathBuf>)> {
    let key = |p: &Path| (p.parent().map(Path::to_path_buf), p.file_stem().map(|s| s.to_string_lossy().to_lowercase()));
    let is_jpeg = |p: &Path| has_extension(p, &["jpg", "jpeg"]);
    let raws: HashMap<_, ()> = files.iter().filter(|p| raw::is_raw(p)).map(|p| (key(p), ())).collect();
    let mut jpegs: HashMap<_, PathBuf> = files.iter().filter(|p| is_jpeg(p) && raws.contains_key(&key(p))).map(|p| (key(p), p.clone())).collect();
    let mut paired: Vec<(PathBuf, Option<PathBuf>)> = files
        .into_iter()
        .filter(|p| !(is_jpeg(p) && raws.contains_key(&key(p))))
        .map(|p| {
            let companion = if raw::is_raw(&p) { jpegs.remove(&key(&p)) } else { None };
            (p, companion)
        })
        .collect();
    // An edited render: an image named with Apple's E, beside a photo with no companion yet whose
    // adjustments lie beside it, which the folder is asked of only where such a name is listed.
    let images: HashMap<_, usize> = paired.iter().enumerate().filter(|(_, (p, _))| !raw::is_raw(p)).map(|(i, (p, _))| (key(p), i)).collect();
    let mut renders = std::collections::HashSet::new();
    for i in 0..paired.len() {
        let (photo, companion) = &paired[i];
        if companion.is_some() || renders.contains(&i) {
            continue;
        }
        let Some(stem) = photo.file_stem().map(|s| s.to_string_lossy().into_owned()) else { continue };
        let render = (photo.parent().map(Path::to_path_buf), Some(apple::lettered(&stem, 'E').to_lowercase()));
        if let Some(&j) = images.get(&render) {
            if j != i && !renders.contains(&j) && paired[j].1.is_none() && apple::adjusted(photo) {
                renders.insert(j);
                paired[i].1 = Some(paired[j].0.clone());
            }
        }
    }
    paired.into_iter().enumerate().filter(|(i, _)| !renders.contains(i)).map(|(_, entry)| entry).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_jpeg_beside_a_raw_file_shows_once_as_the_raw_file() {
        let files = ["/a/DSC1.ARW", "/a/dsc1.JPG", "/a/DSC2.jpg", "/a/DSC3.NEF", "/a/DSC3.tif", "/b/DSC1.jpeg"].map(PathBuf::from).to_vec();
        let shown: Vec<_> = pair(files).into_iter().map(|(p, c)| (p.to_string_lossy().into_owned(), c.map(|c| c.to_string_lossy().into_owned()))).collect();
        assert_eq!(
            shown,
            [
                ("/a/DSC1.ARW".into(), Some("/a/dsc1.JPG".into())),
                ("/a/DSC2.jpg".into(), None),
                ("/a/DSC3.NEF".into(), None),
                ("/a/DSC3.tif".into(), None),
                ("/b/DSC1.jpeg".into(), None),
            ]
        );
    }

    /// An iPhone's edited render shows once, as its original, where Apple's adjustments lie beside
    /// the original (record 0038); without them, an E in a name is no render.
    #[test]
    fn an_iphone_s_edited_render_shows_once_as_its_original() {
        let dir = std::env::temp_dir().join(format!("photo-library-photo-renders-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let names = ["IMG_6594.HEIC", "IMG_6594.AAE", "IMG_E6594.heic", "IMG_6600.JPG", "IMG_O6600.AAE", "IMG_E6600.JPG", "IMG_6700.HEIC", "IMG_E6700.heic"];
        for name in names {
            std::fs::write(dir.join(name), b"").unwrap();
        }
        let files: Vec<PathBuf> = names.iter().filter(|n| !n.ends_with(".AAE")).map(|n| dir.join(n)).collect();
        let shown: Vec<_> = pair(files).into_iter().map(|(p, c)| (p.file_name().unwrap().to_string_lossy().into_owned(), c.map(|c| c.file_name().unwrap().to_string_lossy().into_owned()))).collect();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            shown,
            [
                ("IMG_6594.HEIC".into(), Some("IMG_E6594.heic".into())),
                ("IMG_6600.JPG".into(), Some("IMG_E6600.JPG".into())),
                ("IMG_6700.HEIC".into(), None),
                ("IMG_E6700.heic".into(), None),
            ]
        );
    }

    /// An empty GPS block's 0 and 0, and values out of range, aren't a position (record 0010).
    #[test]
    fn only_a_real_position_is_one() {
        assert_eq!(Position::new(37.8, -122.5), Some(Position { latitude: 37.8, longitude: -122.5 }));
        assert_eq!(Position::new(0.0, 0.0), None);
        assert_eq!(Position::new(91.0, 10.0), None);
        assert_eq!(Position::new(10.0, -181.0), None);
        assert_eq!(Position::new(f64::NAN, 10.0), None);
        assert!(Position::new(0.0, 10.0).is_some(), "on the equator");
    }
}
