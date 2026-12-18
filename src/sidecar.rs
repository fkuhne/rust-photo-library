//! XMP sidecars beside photos: a RAW file's as Lightroom Classic and Capture One read them
//! (PhotoMatch's record 0014), and every other photo's as darktable and digiKam name them (record
//! 0045), so that each app of the suite finds a photo's pick, stars, label and tags beside it.
//!
//! Only the pick, the stars, the label and the keywords are ours. Everything else a sidecar holds,
//! such as Lightroom's edits, is kept as it is. A sidecar PhotoMatch can't read is never written
//! over.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};
use xmp_toolkit::{FromStrOptions, XmpDateTime, XmpErrorType, XmpMeta, xmp_gps, xmp_ns};

use crate::xmp_text::{Packet, Raw, Value};
use crate::camera::{put, xmp_number, Camera, Reading};
use crate::texts::Text;

use crate::files::write_durably;
use crate::photo::{self, has_extension, Position};
use crate::ratings::{tag_from, tidy, Label, Pick, Rating};
use crate::raw;

/// Where Lightroom Classic 13.2 and later keep their flags (`pick` and `good`).
const XMP_DM: &str = "http://ns.adobe.com/xmp/1.0/DynamicMedia/";

/// Our labels as Lightroom's and Capture One's sidecars name them.
const LABELS: [(Label, &str); 4] = [(Label::Red, "Red"), (Label::Yellow, "Yellow"), (Label::Green, "Green"), (Label::Blue, "Blue")];

/// Whether a photo gets a sidecar for its pick, stars, label and tags: every photo the library
/// reads, a RAW file or not (record 0045), so that the apps of the suite behave the same for each.
pub fn has_sidecar(photo: &Path) -> bool {
    photo::is_supported(photo)
}

/// Whether the sidecar of `photo` is named as Lightroom Classic and Capture One name a RAW file's,
/// `DSC01234.xmp`, and holds its metadata edits too, which an app shows over the file's own
/// (records 0027 and 0045; PhotoMatch's record 0088): a RAW file, but not a DNG. A DNG's or an
/// image file's edits go into the file, and its sidecar holds only its rating and tags.
pub fn edits_in_sidecar(photo: &Path) -> bool {
    raw::is_raw(photo) && !has_extension(photo, &["dng"])
}

/// The sidecar of `photo` (record 0045). A RAW file but a DNG: `DSC01234.xmp` beside
/// `DSC01234.ARW`, or an existing `DSC01234.XMP`, shared with the JPEG shot beside it. Any other
/// photo, a DNG among them: its whole name and `.xmp`, `IMG_1.JPG.xmp` beside `IMG_1.JPG`, or an
/// existing `IMG_1.JPG.XMP`, as darktable 5.8 and digiKam 9.3.0 name it, so that `IMG_1.JPG` and
/// `IMG_1.HEIC` never share one, and Lightroom never takes one over the edits inside a DNG.
pub fn path_for(photo: &Path) -> PathBuf {
    let (path, upper) = if edits_in_sidecar(photo) {
        (photo.with_extension("xmp"), photo.with_extension("XMP"))
    } else {
        let whole = |extension: &str| {
            let mut name = photo.as_os_str().to_os_string();
            name.push(".");
            name.push(extension);
            PathBuf::from(name)
        };
        (whole("xmp"), whole("XMP"))
    };
    if !path.exists() && upper.exists() { upper } else { path }
}

/// Whether `file` is a sidecar named after the whole name of `photo`, `IMG_1.JPG.xmp` beside
/// `IMG_1.JPG`, which a rename or a number given to the photo names after its new name.
pub fn named_whole(file: &Path, photo: &Path) -> bool {
    !edits_in_sidecar(photo)
        && file.parent() == photo.parent()
        && file.file_stem().is_some_and(|stem| Some(stem) == photo.file_name())
        && has_extension(file, &["xmp"])
}

/// A sidecar's modification time and size, to tell whether someone else changed it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stamp {
    /// Milliseconds since 1970.
    pub modified_ms: u64,
    pub len: u64,
}

/// Why a sidecar can't be read or written (plan step 2.35): one PhotoMatch can't understand is
/// left as it is; otherwise the disk refused, as a locked card or a read-only folder does.
#[derive(Debug)]
pub enum SidecarError {
    Damaged(String),
    Disk(String),
}

impl std::fmt::Display for SidecarError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SidecarError::Damaged(cause) | SidecarError::Disk(cause) => f.write_str(cause),
        }
    }
}

/// A failure to write, or to make the XMP to write.
impl From<String> for SidecarError {
    fn from(cause: String) -> Self {
        SidecarError::Disk(cause)
    }
}

/// The sidecar's stamp, or `None` when there's no sidecar.
pub fn stamp(path: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(Stamp { modified_ms: modified.as_millis() as u64, len: meta.len() })
}

/// The position set in the sidecar of `photo`, as Lightroom Classic's Map module sets one:
/// `exif:GPSLatitude` and `exif:GPSLongitude`, as `DDD,MM,SSk` or `DDD,MM.mmk` (record 0010).
/// None when the photo's sidecar holds no edits, as a DNG's or an image file's, whose place is in
/// the file (record 0045), or it isn't there, or holds no position. Read fresh each time, as
/// another app may set it.
pub fn position(photo: &Path) -> Option<Position> {
    if !edits_in_sidecar(photo) {
        return None;
    }
    let meta = parse(&path_for(photo)).ok()??;
    let latitude = xmp_gps::exif_latitude_to_decimal(&meta.property(xmp_ns::EXIF, "GPSLatitude")?.value)?;
    let longitude = xmp_gps::exif_longitude_to_decimal(&meta.property(xmp_ns::EXIF, "GPSLongitude")?.value)?;
    Position::new(latitude, longitude)
}

/// Lightroom Classic's namespace, for `lr:hierarchicalSubject` (exiftool's `XMP.pm`; record 0012).
const LIGHTROOM: &str = "http://ns.adobe.com/lightroom/1.0/";

/// What the sidecar at `path` says. A field it doesn't hold reads as none: no stars, unpicked,
/// no label, as Lightroom leaves out what isn't set.
pub fn read(path: &Path) -> Result<Rating, SidecarError> {
    read_with_tags(path).map(|(rating, _)| rating)
}

/// What the sidecar at `path` says, the tags its keywords make with it (record 0012): each path
/// in `lr:hierarchicalSubject`, its levels between `|`, a tag; each keyword in `dc:subject` that
/// isn't a path or a level of one, as an app writing only `dc:subject` leaves them, a tag too.
pub fn read_with_tags(path: &Path) -> Result<(Rating, Vec<String>), SidecarError> {
    let meta = parse(path)?.ok_or_else(|| format!("{} isn't there", path.display()))?;
    Ok((rating_of(&meta), tags_of(&meta)))
}

fn tags_of(meta: &XmpMeta) -> Vec<String> {
    let paths: Vec<String> = meta.property_array(LIGHTROOM, "hierarchicalSubject").filter_map(|item| tag_from(&item.value)).collect();
    let known: HashSet<String> = paths.iter().flat_map(|path| std::iter::once(path.clone()).chain(path.split(" > ").map(str::to_string))).map(|t| t.to_lowercase()).collect();
    let words = meta.property_array(xmp_ns::DC, "subject").filter_map(|item| tag_from(&item.value)).filter(|word| !known.contains(&word.to_lowercase()));
    tidy(paths.into_iter().chain(words).collect())
}

fn rating_of(meta: &XmpMeta) -> Rating {
    let text = |ns: &str, name: &str| meta.property(ns, name).map(|v| v.value.trim().to_lowercase());
    let xmp_rating: i32 = text(xmp_ns::XMP, "Rating").and_then(|r| r.parse::<f32>().ok()).map_or(0, |r| r.round() as i32);
    let pick = match (text(XMP_DM, "pick").as_deref(), text(XMP_DM, "good").as_deref()) {
        (Some("1"), _) => Pick::Picked,
        (Some("-1"), _) => Pick::Rejected,
        (Some(_), _) => Pick::Unpicked,
        (None, Some("true")) => Pick::Picked,
        (None, Some("false")) => Pick::Rejected,
        // Bridge marks a reject with a rating of -1.
        _ if xmp_rating < 0 => Pick::Rejected,
        _ => Pick::Unpicked,
    };
    let label = text(xmp_ns::XMP, "Label").and_then(|l| our_label(&l)).unwrap_or(Label::None);
    Rating { pick, stars: xmp_rating.clamp(0, 5) as u8, label }
}

/// Writes `rating` and `tags` into the sidecar at `path`, keeping all else it holds byte for byte,
/// or makes one; and returns its stamp after. The tags as Lightroom Classic writes keywords (record
/// 0012): each in `lr:hierarchicalSubject`, its levels between `|`, and every level in
/// `dc:subject`; both lists written whole, so `&[]` leaves none. The packet is edited as text
/// (record 0027): Adobe's XMP Toolkit only reads it, to refuse a damaged one and to read the label
/// it holds; written through the toolkit, a sidecar lost the aliases it merges.
pub fn write(path: &Path, rating: Rating, tags: &[String]) -> Result<Stamp, SidecarError> {
    let meta = parse(path)?;
    let mut packet = match &meta {
        Some(_) => Packet::parse(std::fs::read_to_string(path).map_err(|e| SidecarError::Disk(format!("can't read {}: {e}", path.display())))?)
            .map_err(|e| SidecarError::Damaged(format!("can't read {}, so it's left as it is ({e})", path.display())))?,
        None => Packet::new(),
    };
    let failed = |e: String| format!("can't set the rating in {}: {e}", path.display());
    let text = |s: &str| Value::Text(s.to_string());

    packet.set(xmp_ns::XMP, "xmp", "Rating", &text(&rating.stars.min(5).to_string())).map_err(failed)?;
    // Lightroom Classic 13.2's flags: picked 1 and good, unpicked 0, rejected -1 and not good.
    let (pick, good) = match rating.pick {
        Pick::Picked => ("1", Some("True")),
        Pick::Unpicked => ("0", None),
        Pick::Rejected => ("-1", Some("False")),
    };
    packet.set(XMP_DM, "xmpDM", "pick", &text(pick)).map_err(failed)?;
    match good {
        Some(good) => packet.set(XMP_DM, "xmpDM", "good", &text(good)).map_err(failed)?,
        None => packet.remove(XMP_DM, "good").map_err(failed)?,
    }
    match LABELS.iter().find(|(label, _)| *label == rating.label) {
        Some((_, name)) => packet.set(xmp_ns::XMP, "xmp", "Label", &text(name)).map_err(failed)?,
        // A label PhotoMatch doesn't have, such as Purple, stays.
        None => {
            let theirs = meta.as_ref().and_then(|m| m.property(xmp_ns::XMP, "Label")).map(|v| v.value);
            if theirs.is_some_and(|l| our_label(&l).is_some()) {
                packet.remove(xmp_ns::XMP, "Label").map_err(failed)?;
            }
        }
    }
    let paths: Vec<String> = tags.iter().map(|tag| tag.replace(" > ", "|")).collect();
    packet.set(LIGHTROOM, "lr", "hierarchicalSubject", &Value::Bag(paths)).map_err(failed)?;
    let levels = tidy(tags.iter().flat_map(|tag| tag.split(" > ").map(str::to_string)).collect());
    packet.set(xmp_ns::DC, "dc", "subject", &Value::Bag(levels)).map_err(failed)?;
    let now = XmpDateTime::current().map_err(|e| failed(e.to_string()))?;
    packet.set(xmp_ns::XMP, "xmp", "MetadataDate", &text(&now.to_string())).map_err(failed)?;

    save(path, &mut packet)
}

/// What a RAW file's sidecar says of the photo, beside its rating, for an app to show over what the
/// file itself holds (record 0027; PhotoMatch's record 0088): its capture time and time zone, and
/// its title, caption, author and copyright. Each is `None` where the sidecar holds none.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Described {
    /// As set on the camera's clock, `YYYY-MM-DD HH:MM:SS`, from `exif:DateTimeOriginal`, else
    /// `photoshop:DateCreated` with a time.
    pub taken: Option<String>,
    /// The fraction of a second after `taken`, as written, such as `"35"`.
    pub fraction: Option<String>,
    /// Its offset from UTC, `+01:00`, where the date says.
    pub zone: Option<String>,
    pub title: Option<String>,
    pub caption: Option<String>,
    /// The authors, joined by commas.
    pub author: Option<String>,
    pub copyright: Option<String>,
    /// The camera's details set in the sidecar (record 0037): from `tiff:Make` and `tiff:Model`;
    /// the lens from `exifEX:LensModel`, else `aux:Lens`; the f-number, the exposure time in
    /// seconds, the ISO from `exif:ISOSpeedRatings`, else `exifEX:PhotographicSensitivity`, and the
    /// focal length in millimetres.
    #[serde(default)]
    pub make: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub lens: Option<String>,
    #[serde(default)]
    pub aperture: Option<f64>,
    #[serde(default)]
    pub shutter: Option<f64>,
    #[serde(default)]
    pub iso: Option<u32>,
    #[serde(default)]
    pub focal_length: Option<f64>,
}

/// What the sidecar of `photo` says of it; `None` when its sidecar holds no edits, as a DNG's or an
/// image file's, whose details are in the file (record 0045), or none is there, or it can't be
/// read. Read fresh each time, as another app may set it.
pub fn described(photo: &Path) -> Option<Described> {
    if !edits_in_sidecar(photo) {
        return None;
    }
    let meta = parse(&path_for(photo)).ok()??;
    let date = meta
        .property(xmp_ns::EXIF, "DateTimeOriginal")
        .or_else(|| meta.property(PHOTOSHOP, "DateCreated").filter(|v| v.value.contains('T')))
        .map(|v| v.value);
    let (taken, fraction, zone) = date.as_deref().map(split_date).unwrap_or_default();
    let alt = |name: &str| meta.localized_text(xmp_ns::DC, name, None, "x-default").map(|(v, _)| v.value).filter(|s| !s.trim().is_empty());
    let authors: Vec<String> = meta.property_array(xmp_ns::DC, "creator").map(|v| v.value).filter(|s| !s.trim().is_empty()).collect();
    let simple = |ns: &str, name: &str| meta.property(ns, name).map(|v| v.value.trim().to_string()).filter(|s| !s.is_empty());
    let number = |ns: &str, name: &str| simple(ns, name).as_deref().and_then(xmp_number).filter(|v| *v > 0.0);
    let first = |ns: &str, name: &str| meta.property_array(ns, name).next().map(|v| v.value.trim().to_string()).filter(|s| !s.is_empty());
    Some(Described {
        taken,
        fraction,
        zone,
        title: alt("title"),
        caption: alt("description"),
        author: (!authors.is_empty()).then(|| authors.join(", ")),
        copyright: alt("rights"),
        make: simple(xmp_ns::TIFF, "Make"),
        model: simple(xmp_ns::TIFF, "Model"),
        lens: simple(crate::camera::EXIF_EX, "LensModel").or_else(|| simple(crate::camera::AUX, "Lens")),
        aperture: number(xmp_ns::EXIF, "FNumber"),
        shutter: number(xmp_ns::EXIF, "ExposureTime"),
        iso: first(xmp_ns::EXIF, "ISOSpeedRatings").or_else(|| simple(crate::camera::EXIF_EX, "PhotographicSensitivity")).and_then(|v| v.parse().ok()).filter(|v| *v > 0),
        focal_length: number(xmp_ns::EXIF, "FocalLength"),
    })
}

/// The capture-time fields of a sidecar, each as written, `None` where absent (record 0028). A time
/// shifted is written into the first three; `exif:DateTimeDigitized`, which Adobe's toolkit takes
/// for an alias of `xmp:CreateDate`, only where the sidecar has it, so that no field keeps the old
/// time. Kept whole for undo, which writes them back as they were.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeFields {
    pub original: Option<String>,
    pub created: Option<String>,
    pub create_date: Option<String>,
    pub digitized: Option<String>,
}

/// The capture-time fields of the sidecar at `path`, as written; all `None` when there's none.
pub fn time_fields(path: &Path) -> Result<TimeFields, SidecarError> {
    let Some(packet) = packet_of(path)? else { return Ok(TimeFields::default()) };
    Ok(TimeFields {
        original: packet.get(xmp_ns::EXIF, "DateTimeOriginal"),
        created: packet.get(PHOTOSHOP, "DateCreated"),
        create_date: packet.get(xmp_ns::XMP, "CreateDate"),
        digitized: packet.get(xmp_ns::EXIF, "DateTimeDigitized"),
    })
}

/// Writes `fields` into the sidecar at `path`, each set or, where `None`, removed, all else kept; or
/// makes one. A sidecar that can't be read is left as it is.
pub fn write_time_fields(path: &Path, fields: &TimeFields) -> Result<Stamp, SidecarError> {
    let mut packet = packet_of(path)?.unwrap_or_else(Packet::new);
    let failed = |e: String| SidecarError::Disk(format!("can't set the time in {}: {e}", path.display()));
    for (uri, prefix, name, value) in [
        (xmp_ns::EXIF, "exif", "DateTimeOriginal", &fields.original),
        (PHOTOSHOP, "photoshop", "DateCreated", &fields.created),
        (xmp_ns::XMP, "xmp", "CreateDate", &fields.create_date),
        (xmp_ns::EXIF, "exif", "DateTimeDigitized", &fields.digitized),
    ] {
        match value {
            Some(v) => packet.set(uri, prefix, name, &Value::Text(v.clone())).map_err(failed)?,
            None => packet.remove(uri, name).map_err(failed)?,
        }
    }
    save(path, &mut packet)
}

/// The position fields of a sidecar, each as written, `None` where absent (record 0030): the
/// latitude and longitude Lightroom Classic's Map module writes, and the altitude, which a new
/// position removes, as it belonged to the old one. Kept whole for undo.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaceFields {
    pub latitude: Option<String>,
    pub longitude: Option<String>,
    pub altitude: Option<String>,
    pub altitude_ref: Option<String>,
}

/// The XMP fields `PlaceFields` holds, in its order.
const PLACE_FIELDS: [&str; 4] = ["GPSLatitude", "GPSLongitude", "GPSAltitude", "GPSAltitudeRef"];

/// The position fields of the sidecar at `path`, as written; all `None` when there's none.
pub fn place_fields(path: &Path) -> Result<PlaceFields, SidecarError> {
    let Some(packet) = packet_of(path)? else { return Ok(PlaceFields::default()) };
    let [latitude, longitude, altitude, altitude_ref] = PLACE_FIELDS.map(|name| packet.get(xmp_ns::EXIF, name));
    Ok(PlaceFields { latitude, longitude, altitude, altitude_ref })
}

/// Writes `fields` into the sidecar at `path`, each set or, where `None`, removed, all else kept; or
/// makes one. A sidecar that can't be read is left as it is.
pub fn write_place_fields(path: &Path, fields: &PlaceFields) -> Result<Stamp, SidecarError> {
    let mut packet = packet_of(path)?.unwrap_or_else(Packet::new);
    let failed = |e: String| SidecarError::Disk(format!("can't set the place in {}: {e}", path.display()));
    for (name, value) in PLACE_FIELDS.iter().zip([&fields.latitude, &fields.longitude, &fields.altitude, &fields.altitude_ref]) {
        match value {
            Some(v) => packet.set(xmp_ns::EXIF, "exif", name, &Value::Text(v.clone())).map_err(failed)?,
            None => packet.remove(xmp_ns::EXIF, name).map_err(failed)?,
        }
    }
    save(path, &mut packet)
}

/// The fields of a position set at `at`: its latitude and longitude, no altitude.
pub fn with_position(at: Position) -> PlaceFields {
    PlaceFields {
        latitude: Some(crate::gps::xmp_coordinate(at.latitude, 'N', 'S')),
        longitude: Some(crate::gps::xmp_coordinate(at.longitude, 'E', 'W')),
        altitude: None,
        altitude_ref: None,
    }
}

/// One of a sidecar's texts as written (record 0031): Dublin Core's property, and XMP's TIFF copy
/// where the sidecar has one, each `None` where absent. Kept whole for undo.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextFields {
    pub text: Text,
    pub dc: Option<Value>,
    pub tiff: Option<Value>,
}

/// The XMP properties of a text in a sidecar: Dublin Core's, then the TIFF copy, if it has one.
fn text_properties(text: Text) -> Vec<(&'static str, &'static str, &'static str)> {
    let copies = text.copies();
    let mut list = vec![(xmp_ns::DC, "dc", copies.dc)];
    list.extend(copies.tiff.map(|name| (xmp_ns::TIFF, "tiff", name)));
    list
}

/// The fields of `text` in the sidecar at `path`, as written; all `None` when there's none.
pub fn text_fields(path: &Path, text: Text) -> Result<TextFields, SidecarError> {
    let packet = packet_of(path)?;
    let mut values = text_properties(text).into_iter().map(|(uri, _, name)| packet.as_ref().and_then(|p| p.value(uri, name)));
    Ok(TextFields { text, dc: values.next().flatten(), tiff: values.next().flatten() })
}

/// Writes `fields` into the sidecar at `path`: each property set, or, where `None`, removed; one
/// already as given left as written, its other languages kept; all else kept; or makes one. A
/// sidecar that can't be read is left as it is.
pub fn write_text_fields(path: &Path, fields: &TextFields) -> Result<Stamp, SidecarError> {
    let mut packet = packet_of(path)?.unwrap_or_else(Packet::new);
    let failed = |e: String| SidecarError::Disk(format!("can't set the {} in {}: {e}", fields.text.name(), path.display()));
    for ((uri, prefix, name), value) in text_properties(fields.text).into_iter().zip([&fields.dc, &fields.tiff]) {
        if packet.value(uri, name).as_ref() == value.as_ref() {
            continue;
        }
        match value {
            Some(v) => packet.set(uri, prefix, name, v).map_err(failed)?,
            None => packet.remove(uri, name).map_err(failed)?,
        }
    }
    save(path, &mut packet)
}

/// `fields` with their text set to `value`, or removed where `None` or blank: Dublin Core's in its
/// default language, the author as one name; the TIFF copy only where the sidecar has it, in its
/// own form.
pub fn with_text(fields: &TextFields, value: Option<&str>) -> TextFields {
    let value = crate::texts::cleaned(value).map(str::to_string);
    let dc = value.clone().map(|v| if fields.text.copies().list { Value::Seq(vec![v]) } else { Value::Alt(v) });
    let tiff = match (&fields.tiff, value) {
        (Some(Value::Text(_)), Some(v)) => Some(Value::Text(v)),
        (Some(Value::Alt(_)), Some(v)) => Some(Value::Alt(v)),
        (Some(Value::Seq(_)), Some(v)) => Some(Value::Seq(vec![v])),
        (Some(Value::Bag(_)), Some(v)) => Some(Value::Bag(vec![v])),
        _ => None,
    };
    TextFields { text: fields.text, dc, tiff }
}

/// One of the camera's details in a sidecar, as written (record 0037): each XMP property it lies
/// in, by its prefix and name, `None` where absent. Kept whole for undo.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraFields {
    pub camera: Camera,
    pub properties: Vec<CameraProperty>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraProperty {
    pub name: String,
    pub value: Option<Value>,
}

/// The fields of `camera` in the sidecar at `path`, as written; all `None` when there's none.
pub fn camera_fields(path: &Path, camera: Camera) -> Result<CameraFields, SidecarError> {
    let packet = packet_of(path)?;
    let properties = camera.xmp().iter().map(|c| CameraProperty { name: format!("{}:{}", c.prefix, c.name), value: packet.as_ref().and_then(|p| p.value(c.uri, c.name)) }).collect();
    Ok(CameraFields { camera, properties })
}

/// Writes `fields` into the sidecar at `path`: each property set, or, where `None`, removed; one
/// already as given left as written; all else kept; or makes one. A sidecar that can't be read is
/// left as it is.
pub fn write_camera_fields(path: &Path, fields: &CameraFields) -> Result<Stamp, SidecarError> {
    let mut packet = packet_of(path)?.unwrap_or_else(Packet::new);
    let failed = |e: String| SidecarError::Disk(format!("can't set the {} in {}: {e}", fields.camera.name(), path.display()));
    for c in fields.camera.xmp() {
        let name = format!("{}:{}", c.prefix, c.name);
        let Some(value) = fields.properties.iter().find(|p| p.name == name).map(|p| &p.value) else { continue };
        if packet.value(c.uri, c.name).as_ref() == value.as_ref() {
            continue;
        }
        match value {
            Some(v) => packet.set(c.uri, c.prefix, c.name, v).map_err(failed)?,
            None => packet.remove(c.uri, c.name).map_err(failed)?,
        }
    }
    save(path, &mut packet)
}

/// `fields` with their detail set to `value`, or removed from every copy where `None`: the main
/// copies always, `aux:Lens` beside `exifEX:LensModel`, `exif:ISOSpeedRatings` as a list; the
/// others, the APEX values, the other sensitivities and the 35 mm focal length, scaled, only where
/// the sidecar has them, each in its own form.
pub fn with_camera(fields: &CameraFields, value: Option<Reading>) -> CameraFields {
    let camera = fields.camera;
    let was = |name: &str| fields.properties.iter().find(|p| p.name == name).and_then(|p| p.value.clone());
    let copies = camera.xmp();
    let old_main = copies.first().and_then(|m| was(&format!("{}:{}", m.prefix, m.name))).and_then(|v| xmp_number(&v.text()));
    let properties = copies
        .iter()
        .map(|c| {
            let name = format!("{}:{}", c.prefix, c.name);
            let before = was(&name);
            let value = value.as_ref().filter(|_| c.main || before.is_some()).and_then(|v| put(camera, c.role, v, old_main, before.as_ref().and_then(|b| xmp_number(&b.text()))));
            let value = value.map(|p| match &before {
                Some(Value::Seq(_)) => Value::Seq(vec![p.xmp()]),
                Some(Value::Bag(_)) => Value::Bag(vec![p.xmp()]),
                Some(Value::Alt(_)) => Value::Alt(p.xmp()),
                Some(Value::Text(_)) => Value::Text(p.xmp()),
                None if c.prefix == "exif" && c.name == "ISOSpeedRatings" => Value::Seq(vec![p.xmp()]),
                None => Value::Text(p.xmp()),
            });
            CameraProperty { name, value }
        })
        .collect();
    CameraFields { camera, properties }
}

/// A sidecar's location as written (record 0032, PhotoMatch's record 0099): every copy of each
/// property a location has, the position and the place's name, kept whole, structures too, for
/// undo; empty where the sidecar has none.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocationFields {
    pub properties: Vec<LocationProperty>,
}

/// One of them: its namespace, its name, and how it was written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocationProperty {
    pub uri: String,
    pub name: String,
    pub raw: Raw,
}

impl LocationFields {
    /// Whether the sidecar holds no location.
    pub fn is_empty(&self) -> bool {
        self.properties.is_empty()
    }
}

/// The location in the sidecar at `path`, as written; empty when there's none, or no sidecar.
pub fn location_fields(path: &Path) -> Result<LocationFields, SidecarError> {
    let Some(packet) = packet_of(path)? else { return Ok(LocationFields::default()) };
    let properties = crate::location::XMP
        .iter()
        .flat_map(|&(uri, _, name, _)| packet.raws(uri, name).into_iter().map(move |raw| LocationProperty { uri: uri.into(), name: name.into(), raw }))
        .collect();
    Ok(LocationFields { properties })
}

/// Writes `fields` into the sidecar at `path`: every property a location has removed, then those
/// `fields` hold put back as they were written; all else kept. Empty `fields` remove the location;
/// those `location_fields` read put it back. A sidecar that can't be read is left as it is.
pub fn write_location_fields(path: &Path, fields: &LocationFields) -> Result<Stamp, SidecarError> {
    let mut packet = packet_of(path)?.unwrap_or_else(Packet::new);
    let failed = |e: String| SidecarError::Disk(format!("can't set the location in {}: {e}", path.display()));
    for (uri, _, name, _) in crate::location::XMP {
        packet.remove(uri, name).map_err(failed)?;
    }
    // Each goes first in its description, so the last goes in first, to keep their order.
    for p in fields.properties.iter().rev() {
        packet.put_raw(&p.uri, &p.name, &p.raw).map_err(failed)?;
    }
    save(path, &mut packet)
}

/// The sidecar at `path` as text to edit, none if it isn't there; one that can't be read is an
/// error, so that it's left as it is.
/// Writes `packet` as the sidecar at `path`, with the digest of the RAW file's embedded XMP where
/// it has none, and returns the sidecar's stamp after.
fn save(path: &Path, packet: &mut Packet) -> Result<Stamp, SidecarError> {
    with_digest(packet, path).map_err(|e| SidecarError::Disk(format!("can't set the digest in {}: {e}", path.display())))?;
    write_durably(path, packet.text().as_bytes())?;
    Ok(stamp(path).ok_or_else(|| format!("{} is gone after writing it", path.display()))?)
}

/// Lightroom Classic takes a RAW file's rating from the XMP embedded in it, a Sony camera's
/// `xmp:Rating` of 0, over a sidecar's, unless the sidecar says which embedded XMP it was written
/// for: `photoshop:EmbeddedXMPDigest`, the MD5 of that packet, as Lightroom's own sidecars do
/// (record 0039; PhotoMatch's 0106). Set where the sidecar has none and LibRaw opens the RAW file
/// beside it, as Lightroom would, `digest_of`; one already there, Lightroom's or another app's, is
/// kept.
fn with_digest(packet: &mut Packet, sidecar: &Path) -> Result<(), String> {
    if packet.get(PHOTOSHOP, "EmbeddedXMPDigest").is_some() {
        return Ok(());
    }
    let Some(digest) = photo_of(sidecar).and_then(|photo| digest_of(&photo)) else {
        return Ok(());
    };
    packet.set(PHOTOSHOP, "photoshop", "EmbeddedXMPDigest", &Value::Text(digest))
}

/// The digest Lightroom Classic 16.0.1 writes for a RAW file whose embedded XMP it doesn't read: a
/// file with none, a Pentax PEF's among the samples, and a Fujifilm RAF, whose packet sits in its
/// preview's JPEG (record 0039).
pub const NO_EMBEDDED_XMP: &str = "00000000000000000000000000000000";

/// The digest Lightroom writes of an embedded XMP packet: its MD5, in 32 capital hex digits, of the
/// packet byte for byte, as `exiftool -b -xmp` gives it.
pub fn digest(xmp: &[u8]) -> String {
    format!("{:032X}", md5::compute(xmp))
}

/// The digest the sidecar at `path` holds, `photoshop:EmbeddedXMPDigest`; `None` where there's
/// none, or no sidecar, or one that can't be read.
pub fn digest_in(path: &Path) -> Option<String> {
    packet_of(path).ok().flatten()?.get(PHOTOSHOP, "EmbeddedXMPDigest")
}

/// The digest a sidecar of `photo`, a RAW file, should hold, as Lightroom writes it: that of the XMP
/// embedded in it, or `NO_EMBEDDED_XMP` where it holds none or is a Fujifilm RAF; `None` where
/// LibRaw can't open it.
pub fn digest_of(photo: &Path) -> Option<String> {
    Some(match raw::embedded_xmp(photo)? {
        Some(xmp) if !raw::is_raf(photo) => digest(&xmp),
        _ => NO_EMBEDDED_XMP.to_string(),
    })
}

/// The RAW file a sidecar is beside: `DSC01234.ARW` for `DSC01234.xmp`, of any RAW extension that
/// gets a sidecar, in lower or upper case.
fn photo_of(sidecar: &Path) -> Option<PathBuf> {
    let (folder, stem) = (sidecar.parent()?, sidecar.file_stem()?);
    raw::EXTENSIONS.iter().flat_map(|e| [e.to_string(), e.to_ascii_uppercase()]).find_map(|extension| {
        let mut name = stem.to_os_string();
        name.push(".");
        name.push(&extension);
        let photo = folder.join(name);
        (photo.is_file() && edits_in_sidecar(&photo)).then_some(photo)
    })
}

fn packet_of(path: &Path) -> Result<Option<Packet>, SidecarError> {
    let Some(_) = parse(path)? else { return Ok(None) };
    let text = std::fs::read_to_string(path).map_err(|e| SidecarError::Disk(format!("can't read {}: {e}", path.display())))?;
    Packet::parse(text).map(Some).map_err(|e| SidecarError::Damaged(format!("can't read {}, so it's left as it is ({e})", path.display())))
}

/// `fields` with the capture time set to `time`, `YYYY-MM-DD HH:MM:SS`, with `fraction` and `zone`
/// (`+01:00`) where given: in the three fields a shift writes, and in `exif:DateTimeDigitized`
/// where it's there.
pub fn with_time(fields: &TimeFields, time: &str, fraction: Option<&str>, zone: Option<&str>) -> TimeFields {
    let mut value = time.replacen(' ', "T", 1);
    if let Some(f) = fraction.filter(|f| !f.is_empty()) {
        value.push('.');
        value.push_str(f);
    }
    if let Some(z) = zone {
        value.push_str(z);
    }
    TimeFields {
        original: Some(value.clone()),
        created: Some(value.clone()),
        create_date: Some(value.clone()),
        digitized: fields.digitized.as_ref().map(|_| value),
    }
}

/// How far a capture time moves, in seconds: later, or below zero earlier. A type of its own, so
/// that minutes are never passed for seconds (Rust's API guidelines, C-NEWTYPE).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Seconds(pub i64);

impl Seconds {
    /// `minutes` minutes, as Shift Time's hours and minutes give them.
    pub const fn from_minutes(minutes: i64) -> Self {
        Seconds(minutes * 60)
    }
}

/// `time`, `YYYY-MM-DD HH:MM:SS`, moved `by` so many seconds, later or, below zero, earlier; none
/// if it isn't such a time. On the calendar alone: no zone's daylight saving comes in, as a
/// camera's clock knows none. A leap second, `:60`, stays as it is when nothing moves, and counts
/// as `:59` otherwise.
pub fn shift_time(time: &str, by: Seconds) -> Option<String> {
    let b = time.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || b[10] != b' ' || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let n = |r: std::ops::Range<usize>| time.get(r)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, s) = (n(0..4)?, n(5..7)?, n(8..10)?, n(11..13)?, n(14..16)?, n(17..19)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || s > 60 {
        return None;
    }
    // Days from 1970-01-01, by Howard Hinnant's days_from_civil, and back.
    let days_from_civil = |y: i64, m: i64, d: i64| {
        let y = if m <= 2 { y - 1 } else { y };
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = y - era * 400;
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146097 + doe - 719468
    };
    let total = (days_from_civil(y, mo, d) * 1440 + h * 60 + mi) * 60 + s.min(59) + by.0;
    let (days, second_of_day) = (total.div_euclid(86_400), total.rem_euclid(86_400));
    let second = if s == 60 && by.0 == 0 { 60 } else { second_of_day % 60 };
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + if month <= 2 { 1 } else { 0 };
    Some(format!("{year:04}-{month:02}-{day:02} {:02}:{:02}:{second:02}", second_of_day / 3600, second_of_day / 60 % 60))
}

/// Photoshop's namespace, for `photoshop:DateCreated`.
const PHOTOSHOP: &str = "http://ns.adobe.com/photoshop/1.0/";

/// An XMP date, `2024-10-08T16:09:25.35+01:00`: its time `2024-10-08 16:09:25`, the fraction of a
/// second, and the zone. A date without a time has none of them.
fn split_date(date: &str) -> (Option<String>, Option<String>, Option<String>) {
    let date = date.trim();
    if date.len() < 16 || date.as_bytes().get(10) != Some(&b'T') {
        return (None, None, None);
    }
    let rest = &date[11..];
    let zone_at = rest.find(['+', '-', 'Z']);
    let (clock, zone) = match zone_at {
        Some(at) => (&rest[..at], Some(&rest[at..])),
        None => (rest, None),
    };
    let (clock, fraction) = clock.split_once('.').map_or((clock, None), |(c, f)| (c, Some(f.to_string())));
    let clock = if clock.len() == 5 { format!("{clock}:00") } else { clock.to_string() };
    let zone = zone.map(|z| if z == "Z" { "+00:00".to_string() } else { z.to_string() });
    (Some(format!("{} {clock}", &date[..10])), fraction, zone)
}

/// The sidecar at `path`, `None` when there's none, or why it can't be read. A sidecar must
/// hold the `x:xmpmeta` element: without it, the toolkit reads a damaged file as an empty one.
fn parse(path: &Path) -> Result<Option<XmpMeta>, SidecarError> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(SidecarError::Disk(format!("can't read {}: {e}", path.display()))),
    };
    match XmpMeta::from_str_with_options(&text, FromStrOptions::default().require_xmp_meta()) {
        Ok(meta) => Ok(Some(meta)),
        // The toolkit finds no `x:xmpmeta` in a packet with no property, as a sidecar is left when
        // undo takes away the time a shift wrote into a new one: a packet still, by our own
        // reading, so read as empty. Text that isn't one stays damaged.
        Err(e) if e.error_type == XmpErrorType::XmpMetaElementMissing && Packet::parse(text.clone()).is_ok() => {
            Ok(Some(XmpMeta::from_str_with_options(&text, FromStrOptions::default()).map_err(|e| SidecarError::Damaged(format!("can't read {}, so it's left as it is ({})", path.display(), e.debug_message)))?))
        }
        Err(e) => Err(SidecarError::Damaged(format!("can't read {}, so it's left as it is ({})", path.display(), e.debug_message))),
    }
}

fn our_label(name: &str) -> Option<Label> {
    LABELS.iter().find(|(_, ours)| ours.eq_ignore_ascii_case(name.trim())).map(|(label, _)| *label)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sidecar as Lightroom Classic writes one, with edits of its own.
    const LIGHTROOM: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="Adobe XMP Core 7.0-c000 1.000000, 0000/00/00-00:00:00        ">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:xmp="http://ns.adobe.com/xap/1.0/"
    xmlns:xmpDM="http://ns.adobe.com/xmp/1.0/DynamicMedia/"
    xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"
    xmlns:dc="http://purl.org/dc/elements/1.1/"
   xmp:Rating="3" xmp:Label="Purple" xmpDM:pick="1" xmpDM:good="true"
   crs:Version="16.0" crs:Exposure2012="+0.35">
   <crs:ToneCurvePV2012><rdf:Seq><rdf:li>0, 0</rdf:li><rdf:li>255, 255</rdf:li></rdf:Seq></crs:ToneCurvePV2012>
   <dc:subject><rdf:Bag><rdf:li>Lisbon</rdf:li></rdf:Bag></dc:subject>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
"#;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("photomatch-sidecar-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_rating_keeps_an_alias_and_its_value_where_the_toolkit_merged_them() {
        // tiff:Artist aliases dc:creator: the toolkit kept only Alice (PhotoMatch's notes, 2026-12-03).
        let dir = folder("alias");
        let path = dir.join("DSC9.xmp");
        let other = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:tiff="http://ns.adobe.com/tiff/1.0/"
    xmlns:exif="http://ns.adobe.com/exif/1.0/"
    xmlns:dc="http://purl.org/dc/elements/1.1/"
   tiff:Artist="Bob" exif:DateTimeDigitized="2024-10-08T09:09:25">
   <dc:creator><rdf:Seq><rdf:li>Alice</rdf:li></rdf:Seq></dc:creator>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
"#;
        std::fs::write(&path, other).unwrap();
        write(&path, Rating { pick: Pick::Picked, stars: 3, label: Label::Blue }, &["Travel > Lisbon".to_string()]).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("tiff:Artist=\"Bob\"") && text.contains("exif:DateTimeDigitized=\"2024-10-08T09:09:25\"") && text.contains("<rdf:li>Alice</rdf:li>"), "{text}");
        let (rating, tags) = read_with_tags(&path).unwrap();
        assert_eq!((rating, tags), (Rating { pick: Pick::Picked, stars: 3, label: Label::Blue }, vec!["Travel > Lisbon".to_string()]));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_text_is_set_in_a_sidecar_its_copies_followed_and_put_back() {
        let dir = folder("texts");
        let photo = dir.join("DSC9.ARW");
        let path = path_for(&photo);
        let xmp = |inner: &str| format!(r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmlns:tiff="http://ns.adobe.com/tiff/1.0/" xmlns:dc="http://purl.org/dc/elements/1.1/" {inner}</rdf:Description></rdf:RDF></x:xmpmeta>"#);
        let other = r#"<dc:title><rdf:Alt><rdf:li xml:lang="pt-PT">Elétrico</rdf:li><rdf:li xml:lang="x-default">Tram</rdf:li></rdf:Alt></dc:title><dc:creator><rdf:Seq><rdf:li>Ana</rdf:li><rdf:li>Bo</rdf:li></rdf:Seq></dc:creator>"#;
        std::fs::write(&path, xmp(&format!(r#"xmp:Rating="3" tiff:Artist="Ana; Bo">{other}"#))).unwrap();
        let original = std::fs::read_to_string(&path).unwrap();

        // The author, as one name, into Dublin Core's list and the TIFF copy the sidecar has.
        let before = text_fields(&path, Text::Author).unwrap();
        assert_eq!(before.dc, Some(Value::Seq(vec!["Ana".into(), "Bo".into()])));
        assert_eq!(before.tiff, Some(Value::Text("Ana; Bo".into())));
        let after = with_text(&before, Some("  Smith, John "));
        write_text_fields(&path, &after).unwrap();
        let d = described(&photo).unwrap();
        assert_eq!(d.author.as_deref(), Some("Smith, John"));
        assert_eq!(text_fields(&path, Text::Author).unwrap(), after);
        assert_eq!(text_fields(&path, Text::Author).unwrap().tiff, Some(Value::Text("Smith, John".into())));
        assert!(std::fs::read_to_string(&path).unwrap().contains(r#"xmp:Rating="3""#), "the rating kept");

        // A caption made, where there was none and no TIFF copy; the title's languages untouched.
        let caption = with_text(&text_fields(&path, Text::Caption).unwrap(), Some("Alfama, à noite"));
        assert_eq!(caption.tiff, None);
        write_text_fields(&path, &caption).unwrap();
        assert_eq!(described(&photo).unwrap().caption.as_deref(), Some("Alfama, à noite"));
        assert!(std::fs::read_to_string(&path).unwrap().contains("Elétrico"), "the title's other language kept");

        // Put back: the caption removed, the author as it was; the sidecar as it was, but the save time.
        write_text_fields(&path, &TextFields { text: Text::Caption, dc: None, tiff: None }).unwrap();
        write_text_fields(&path, &before).unwrap();
        let back = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text_fields(&path, Text::Author).unwrap(), before);
        assert_eq!(described(&photo).unwrap().caption, None);
        assert!(back.contains("Elétrico") && back.contains(r#"tiff:Artist="Ana; Bo""#), "{back}");
        assert!(original.contains(r#"xmp:Rating="3" tiff:Artist="Ana; Bo">"#) && back.contains(r#"xmp:Rating="3" tiff:Artist="Ana; Bo">"#), "the attributes as they were");

        // Blank removes every copy.
        write_text_fields(&path, &with_text(&before, Some("   "))).unwrap();
        assert_eq!(text_fields(&path, Text::Author).unwrap(), TextFields { text: Text::Author, dc: None, tiff: None });
    }

    #[test]
    fn a_position_is_set_in_a_sidecar_its_altitude_removed_and_put_back() {
        let dir = folder("place");
        let photo = dir.join("DSC8.ARW");
        let path = path_for(&photo);
        // As Lightroom's Map module writes one, with an altitude and a rating beside it.
        std::fs::write(&path, r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:exif="http://ns.adobe.com/exif/1.0/" xmlns:xmp="http://ns.adobe.com/xap/1.0/" exif:GPSLatitude="38,43.338N" exif:GPSLongitude="9,8.358W" exif:GPSAltitude="45/1" exif:GPSAltitudeRef="0" xmp:Rating="3"/></rdf:RDF></x:xmpmeta>"#).unwrap();
        let before = place_fields(&path).unwrap();
        assert_eq!((before.latitude.as_deref(), before.altitude.as_deref()), (Some("38,43.338N"), Some("45/1")));
        let after = with_position(Position::new(-23.5505, -46.6333).unwrap());
        write_place_fields(&path, &after).unwrap();
        let at = position(&photo).unwrap();
        assert!((at.latitude + 23.5505).abs() < 1e-7 && (at.longitude + 46.6333).abs() < 1e-7, "{at:?}");
        assert_eq!(place_fields(&path).unwrap(), after, "the altitude gone");
        assert_eq!(read(&path).unwrap().stars, 3, "the rating kept");
        write_place_fields(&path, &before).unwrap();
        assert_eq!(place_fields(&path).unwrap(), before, "put back");
        // Into a sidecar that isn't there: one made.
        let fresh = path_for(&dir.join("DSC9.ARW"));
        write_place_fields(&fresh, &after).unwrap();
        assert!(position(&dir.join("DSC9.ARW")).is_some());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_sidecar_s_time_and_description_are_read() {
        let dir = folder("described");
        let photo = dir.join("DSC7.ARW");
        let xmp = |inner: &str| format!(r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:exif="http://ns.adobe.com/exif/1.0/" xmlns:photoshop="http://ns.adobe.com/photoshop/1.0/" xmlns:dc="http://purl.org/dc/elements/1.1/" {inner}</rdf:Description></rdf:RDF></x:xmpmeta>"#);
        std::fs::write(photo.with_extension("xmp"), xmp(r#"exif:DateTimeOriginal="2024-10-08T16:09:25.35+01:00" photoshop:DateCreated="2024-10-08T10:00:00"><dc:title><rdf:Alt><rdf:li xml:lang="x-default">Tram 28</rdf:li></rdf:Alt></dc:title><dc:description><rdf:Alt><rdf:li xml:lang="x-default">Alfama</rdf:li></rdf:Alt></dc:description><dc:creator><rdf:Seq><rdf:li>Ana</rdf:li><rdf:li>Bo</rdf:li></rdf:Seq></dc:creator><dc:rights><rdf:Alt><rdf:li xml:lang="x-default">© Ana</rdf:li></rdf:Alt></dc:rights>"#)).unwrap();
        let d = described(&photo).unwrap();
        assert_eq!(d.taken.as_deref(), Some("2024-10-08 16:09:25"));
        assert_eq!((d.fraction.as_deref(), d.zone.as_deref()), (Some("35"), Some("+01:00")));
        assert_eq!((d.title.as_deref(), d.caption.as_deref(), d.author.as_deref(), d.copyright.as_deref()), (Some("Tram 28"), Some("Alfama"), Some("Ana, Bo"), Some("© Ana")));
        // photoshop:DateCreated when there's no exif:DateTimeOriginal; a date alone is no time.
        std::fs::write(photo.with_extension("xmp"), xmp(r#"photoshop:DateCreated="2024-10-08T10:00Z">"#)).unwrap();
        let d = described(&photo).unwrap();
        assert_eq!((d.taken.as_deref(), d.zone.as_deref(), d.title), (Some("2024-10-08 10:00:00"), Some("+00:00"), None));
        std::fs::write(photo.with_extension("xmp"), xmp(r#"photoshop:DateCreated="2024-10-08">"#)).unwrap();
        assert_eq!(described(&photo).unwrap().taken, None);
        // A JPEG gets no sidecar.
        assert_eq!(described(&dir.join("DSC7.JPG")), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_time_shifts_across_days_months_years_and_leap_days() {
        let m = Seconds::from_minutes;
        assert_eq!(shift_time("2024-10-08 12:09:25", m(240)).as_deref(), Some("2024-10-08 16:09:25"));
        assert_eq!(shift_time("2024-12-31 23:30:00", m(45)).as_deref(), Some("2025-01-01 00:15:00"));
        assert_eq!(shift_time("2024-03-01 01:00:00", m(-120)).as_deref(), Some("2024-02-29 23:00:00"));
        assert_eq!(shift_time("2023-03-01 00:00:00", m(-1)).as_deref(), Some("2023-02-28 23:59:00"));
        assert_eq!(shift_time("2024-10-08 12:09:25", m(330)).as_deref(), Some("2024-10-08 17:39:25"), "half an hour, as India's zone");
        assert_eq!(shift_time("2024:10:08 12:09:25", m(1)), None);
    }

    #[test]
    fn a_time_shifts_by_seconds_too() {
        assert_eq!(shift_time("2024-10-08 12:09:25", Seconds(75)).as_deref(), Some("2024-10-08 12:10:40"));
        assert_eq!(shift_time("2024-10-08 12:09:25", Seconds(-26)).as_deref(), Some("2024-10-08 12:08:59"));
        assert_eq!(shift_time("2024-12-31 23:59:50", Seconds(15)).as_deref(), Some("2025-01-01 00:00:05"), "across a year");
        assert_eq!(shift_time("2024-03-01 00:00:10", Seconds(-11)).as_deref(), Some("2024-02-29 23:59:59"), "back to a leap day");
        assert_eq!(shift_time("2024-10-08 12:09:25", Seconds(3735)).as_deref(), Some("2024-10-08 13:11:40"), "1 h 2 min 15 s");
        assert_eq!(shift_time("2016-12-31 23:59:60", Seconds(0)).as_deref(), Some("2016-12-31 23:59:60"), "a leap second, unmoved");
        assert_eq!(shift_time("2016-12-31 23:59:60", Seconds(1)).as_deref(), Some("2017-01-01 00:00:00"));
        assert_eq!(shift_time("2024-02-31 10:00:00", Seconds(0)), Some("2024-03-02 10:00:00".into()), "a day past its month moves on, as callers check");
    }

    #[test]
    fn a_shifted_time_goes_into_every_time_field_and_comes_back_as_it_was() {
        let dir = folder("times");
        let path = dir.join("DSC5.xmp");
        let before = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmlns:exif="http://ns.adobe.com/exif/1.0/" xmp:Rating="3" exif:DateTimeDigitized="2024-10-08T12:09:25"/></rdf:RDF></x:xmpmeta>"#;
        std::fs::write(&path, before).unwrap();
        let old = time_fields(&path).unwrap();
        assert_eq!(old, TimeFields { digitized: Some("2024-10-08T12:09:25".into()), ..Default::default() });
        let new = with_time(&old, "2024-10-08 16:09:25", Some("35"), Some("+01:00"));
        write_time_fields(&path, &new).unwrap();
        let read = time_fields(&path).unwrap();
        assert_eq!(read.original.as_deref(), Some("2024-10-08T16:09:25.35+01:00"));
        assert_eq!((read.created.clone(), read.create_date.clone(), read.digitized.clone()), (read.original.clone(), read.original.clone(), read.original.clone()));
        assert_eq!(read_with_tags(&path).unwrap().0.stars, 3, "the rating kept");
        // Undo: the fields as they were, those absent removed.
        write_time_fields(&path, &old).unwrap();
        assert_eq!(time_fields(&path).unwrap(), old);
        // No sidecar yet: one made, with the time alone.
        let fresh = dir.join("DSC6.xmp");
        write_time_fields(&fresh, &with_time(&TimeFields::default(), "2020-01-02 03:04:05", None, None)).unwrap();
        let made = time_fields(&fresh).unwrap();
        assert_eq!((made.original.as_deref(), made.digitized), (Some("2020-01-02T03:04:05"), None));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn every_photo_gets_one_a_raw_file_s_by_its_stem_any_other_by_its_whole_name() {
        for photo in ["DSC01234.ARW", "IMG_1.cr3", "L1000.DNG", "DSC01234.JPG", "IMG_1.HEIC", "a.png", "b.tif"] {
            assert!(has_sidecar(&Path::new("/a").join(photo)), "{photo}");
        }
        assert!(!has_sidecar(Path::new("/a/IMG_1.MOV")), "a Live Photo's movie is no photo");
        assert!(!has_sidecar(Path::new("/a/IMG_1.xmp")));
        assert!(edits_in_sidecar(Path::new("/a/DSC01234.ARW")) && edits_in_sidecar(Path::new("/a/IMG_1.cr3")));
        for photo in ["L1000.DNG", "DSC01234.JPG", "IMG_1.HEIC"] {
            assert!(!edits_in_sidecar(&Path::new("/a").join(photo)), "{photo}'s edits go into the file");
        }
        assert_eq!(path_for(Path::new("/nowhere/DSC01234.ARW")), Path::new("/nowhere/DSC01234.xmp"));
        assert_eq!(path_for(Path::new("/nowhere/L1000.DNG")), Path::new("/nowhere/L1000.DNG.xmp"));
        assert_eq!(path_for(Path::new("/nowhere/IMG_1.JPG")), Path::new("/nowhere/IMG_1.JPG.xmp"));
        assert_eq!(path_for(Path::new("/nowhere/IMG_1.heic")), Path::new("/nowhere/IMG_1.heic.xmp"), "IMG_1.JPG's and IMG_1.heic's apart");
        assert!(named_whole(Path::new("/a/IMG_1.JPG.xmp"), Path::new("/a/IMG_1.JPG")));
        assert!(named_whole(Path::new("/a/IMG_1.JPG.XMP"), Path::new("/a/IMG_1.JPG")));
        assert!(!named_whole(Path::new("/a/DSC1.xmp"), Path::new("/a/DSC1.ARW")), "a RAW file's is named by its stem");
        assert!(!named_whole(Path::new("/b/IMG_1.JPG.xmp"), Path::new("/a/IMG_1.JPG")), "in another folder");
    }

    #[test]
    fn an_upper_case_sidecar_already_there_is_the_one() {
        let dir = folder("upper");
        let (jpeg, raw) = (dir.join("IMG_2.JPG"), dir.join("DSC2.ARW"));
        assert_eq!(path_for(&jpeg), dir.join("IMG_2.JPG.xmp"));
        std::fs::write(dir.join("IMG_2.JPG.XMP"), "").unwrap();
        std::fs::write(dir.join("DSC2.XMP"), "").unwrap();
        // On a drive that ignores case, as a Mac's, the lower-case name opens the same file.
        assert!(path_for(&jpeg).is_file() && path_for(&raw).is_file());
        assert!(path_for(&jpeg).to_string_lossy().eq_ignore_ascii_case(&dir.join("IMG_2.JPG.XMP").to_string_lossy()));
    }

    #[test]
    fn a_jpeg_s_rating_and_tags_go_into_its_own_sidecar_and_come_back() {
        let dir = folder("jpeg");
        let (jpeg, heic, raw) = (dir.join("IMG_3.JPG"), dir.join("IMG_3.HEIC"), dir.join("IMG_3.ARW"));
        let picked = Rating { pick: Pick::Picked, stars: 4, label: Label::Green };
        let rejected = Rating { pick: Pick::Rejected, stars: 1, label: Label::None };
        write(&path_for(&jpeg), picked, &["Places > Lisbon".to_string()]).unwrap();
        write(&path_for(&heic), rejected, &[]).unwrap();
        assert_eq!(read_with_tags(&path_for(&jpeg)).unwrap(), (picked, vec!["Places > Lisbon".to_string()]));
        assert_eq!(read(&path_for(&heic)).unwrap(), rejected, "the HEIC of the same name keeps its own");
        assert!(!path_for(&raw).exists(), "and a RAW file of that name has none yet");
        let text = std::fs::read_to_string(path_for(&jpeg)).unwrap();
        assert!(!text.contains("EmbeddedXMPDigest"), "no Lightroom digest beside a JPEG: {text}");
        assert_eq!(position(&jpeg), None);
        assert_eq!(described(&jpeg), None, "a JPEG's details are in the file");
    }

    #[test]
    fn a_new_sidecar_reads_back() {
        let dir = folder("new");
        let path = dir.join("DSC1.xmp");
        for rating in [
            Rating { pick: Pick::Picked, stars: 4, label: Label::Green },
            Rating { pick: Pick::Rejected, stars: 1, label: Label::Red },
            Rating { pick: Pick::Unpicked, stars: 0, label: Label::None },
        ] {
            let stamp = write(&path, rating, &[]).unwrap();
            assert_eq!(read(&path).unwrap(), rating);
            assert_eq!(Some(stamp), super::stamp(&path));
        }
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("xmp:Label") && !text.contains("xmpDM:good"), "no label and no flag leave no trace:\n{text}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn lightroom_s_own_fields_are_kept() {
        let dir = folder("lightroom");
        let path = dir.join("DSC2.xmp");
        std::fs::write(&path, LIGHTROOM).unwrap();
        assert_eq!(read(&path).unwrap(), Rating { pick: Pick::Picked, stars: 3, label: Label::None }, "Purple isn't one of ours");
        // Its keyword is a tag, which the store takes before an app writes (record 0012).
        let (_, tags) = read_with_tags(&path).unwrap();
        assert_eq!(tags, ["Lisbon".to_string()]);

        write(&path, Rating { pick: Pick::Rejected, stars: 5, label: Label::None }, &tags).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        for kept in ["crs:Exposure2012=\"+0.35\"", "crs:Version=\"16.0\"", "<rdf:li>255, 255</rdf:li>", "<rdf:li>Lisbon</rdf:li>", "xmp:Label=\"Purple\""] {
            assert!(text.contains(kept), "{kept} is gone:\n{text}");
        }
        assert!(text.contains("xmp:Rating=\"5\"") && text.contains("xmpDM:pick=\"-1\"") && text.contains("xmpDM:good=\"False\""), "{text}");
        assert!(text.contains("xmp:MetadataDate="), "{text}");

        write(&path, Rating { pick: Pick::Unpicked, stars: 5, label: Label::Blue }, &tags).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("xmp:Label=\"Blue\"") && !text.contains("xmpDM:good"), "{text}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A sidecar as another app might write it, with fields in a namespace of its own.
    const OTHER_APP: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:otherapp="http://example.com/otherapp/1.0/"
    otherapp:Edits="warmer">
   <otherapp:Tags>
    <rdf:Bag>
     <rdf:li>kept</rdf:li>
    </rdf:Bag>
   </otherapp:Tags>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>"#;

    /// Another app's own fields, in a namespace of its own, are kept as Lightroom's are: what the
    /// XMP specification asks of an app that changes a sidecar. (photo-library: its record 0008.)
    #[test]
    fn another_app_s_own_fields_are_kept() {
        let dir = folder("other-app");
        let path = dir.join("DSC3.xmp");
        std::fs::write(&path, OTHER_APP).unwrap();
        write(&path, Rating { pick: Pick::Picked, stars: 2, label: Label::Green }, &[]).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        for kept in ["http://example.com/otherapp/1.0/", "warmer", "<rdf:li>kept</rdf:li>"] {
            assert!(text.contains(kept), "{kept} is gone:\n{text}");
        }
        assert_eq!(read(&path).unwrap(), Rating { pick: Pick::Picked, stars: 2, label: Label::Green });
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_damaged_sidecar_is_left_as_it_is() {
        let dir = folder("damaged");
        let path = dir.join("DSC3.xmp");
        for damaged in ["", &LIGHTROOM[..LIGHTROOM.len() / 2], "rating=3", "\u{0}\u{1} not xml"] {
            std::fs::write(&path, damaged).unwrap();
            assert!(write(&path, Rating { stars: 2, ..Default::default() }, &[]).is_err(), "{damaged:?}");
            assert!(read(&path).is_err());
            assert_eq!(std::fs::read_to_string(&path).unwrap(), damaged);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn other_apps_flags_and_labels_read_as_ours() {
        let dir = folder("others");
        let path = dir.join("DSC4.xmp");
        let sidecar = |fields: &str| format!(r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmlns:xmpDM="http://ns.adobe.com/xmp/1.0/DynamicMedia/" {fields}/></rdf:RDF></x:xmpmeta>"#);
        for (fields, expected) in [
            (r#"xmp:Rating="-1""#, Rating { pick: Pick::Rejected, ..Default::default() }),
            (r#"xmpDM:good="True" xmp:Label="yellow""#, Rating { pick: Pick::Picked, label: Label::Yellow, ..Default::default() }),
            (r#"xmpDM:good="False" xmp:Rating="2""#, Rating { pick: Pick::Rejected, stars: 2, ..Default::default() }),
            (r#"xmpDM:pick="0" xmpDM:good="true""#, Rating::default()),
            (r#"xmp:Rating="7""#, Rating { stars: 5, ..Default::default() }),
        ] {
            std::fs::write(&path, sidecar(fields)).unwrap();
            assert_eq!(read(&path).unwrap(), expected, "{fields}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A sidecar with a position, as Lightroom Classic's Map module writes one: `DDD,MM.mmk`.
    const POSITIONED: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:exif="http://ns.adobe.com/exif/1.0/"
    exif:GPSLatitude="37,48.4902N"
    exif:GPSLongitude="122,28.5432W"/>
 </rdf:RDF>
</x:xmpmeta>"#;

    /// A position set in a sidecar reads, and stays when a rating is written beside it (record 0010).
    #[test]
    fn a_position_set_in_a_sidecar_reads_and_stays_through_a_rating() {
        let dir = folder("position");
        let photo = dir.join("DSC5.ARW");
        std::fs::write(&photo, b"x").unwrap();
        assert_eq!(position(&photo), None, "no sidecar yet");
        std::fs::write(dir.join("DSC5.xmp"), POSITIONED).unwrap();
        let at = position(&photo).expect("a position");
        assert!((at.latitude - 37.80817).abs() < 1e-4 && (at.longitude + 122.47572).abs() < 1e-4, "{at:?}");
        write(&path_for(&photo), Rating { pick: Pick::Picked, stars: 3, label: Label::Red }, &[]).unwrap();
        assert_eq!(position(&photo), Some(at), "kept through a rating");
        std::fs::write(dir.join("L5.xmp"), POSITIONED).unwrap();
        assert_eq!(position(&dir.join("L5.DNG")), None, "a DNG gets no sidecar");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A sidecar with a position, a place's name in three forms, a structure among them, and a
    /// rating, as Lightroom Classic and Photo Mechanic write them.
    const LOCATED: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:xmp="http://ns.adobe.com/xap/1.0/"
    xmlns:exif="http://ns.adobe.com/exif/1.0/"
    xmlns:photoshop="http://ns.adobe.com/photoshop/1.0/"
    xmlns:Iptc4xmpCore="http://iptc.org/std/Iptc4xmpCore/1.0/xmlns/"
    xmlns:Iptc4xmpExt="http://iptc.org/std/Iptc4xmpExt/2008-02-29/"
   xmp:Rating="4"
   exif:GPSLatitude="38,43.338N"
   exif:GPSLongitude="9,8.358W"
   exif:GPSAltitude="1200/10"
   photoshop:City="Lisboa"
   photoshop:Country="Portugal"
   Iptc4xmpCore:Location="Alfama">
   <Iptc4xmpExt:LocationCreated><rdf:Bag><rdf:li rdf:parseType="Resource"><Iptc4xmpExt:City>Lisboa</Iptc4xmpExt:City><Iptc4xmpExt:CountryCode>PT</Iptc4xmpExt:CountryCode></rdf:li></rdf:Bag></Iptc4xmpExt:LocationCreated>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>"#;

    /// The location removed from a sidecar, the rating kept; put back, it reads as before; a
    /// sidecar with none has nothing to remove (record 0032).
    #[test]
    fn a_sidecar_s_location_is_removed_whole_and_put_back() {
        let dir = folder("location");
        let photo = dir.join("DSC7.ARW");
        std::fs::write(&photo, b"x").unwrap();
        let path = path_for(&photo);
        assert!(location_fields(&path).unwrap().is_empty(), "no sidecar, no location");
        std::fs::write(&path, LOCATED).unwrap();
        let before = location_fields(&path).unwrap();
        let names: Vec<&str> = before.properties.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["GPSLatitude", "GPSLongitude", "GPSAltitude", "City", "Country", "Location", "LocationCreated"]);
        assert!(position(&photo).is_some());

        write_location_fields(&path, &LocationFields::default()).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        for gone in ["GPS", "Lisboa", "Portugal", "Alfama", "PT"] {
            assert!(!text.contains(gone), "{gone} is still there:\n{text}");
        }
        assert_eq!(position(&photo), None);
        assert!(location_fields(&path).unwrap().is_empty());
        assert_eq!(read(&path).unwrap().stars, 4, "the rating kept");

        write_location_fields(&path, &before).unwrap();
        assert_eq!(location_fields(&path).unwrap(), before, "put back as it was written");
        assert!(position(&photo).is_some());
        let meta = parse(&path).unwrap().unwrap();
        assert_eq!(meta.property(xmp_ns::PHOTOSHOP, "City").map(|p| p.value).as_deref(), Some("Lisboa"));
        assert_eq!(meta.property(xmp_ns::IPTC_EXT, "LocationCreated[1]/Iptc4xmpExt:CountryCode").map(|p| p.value).as_deref(), Some("PT"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Keywords as Lightroom Classic writes them, a hierarchy and a flat one (record 0012).
    const KEYWORDS: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:dc="http://purl.org/dc/elements/1.1/"
    xmlns:lr="http://ns.adobe.com/lightroom/1.0/">
   <dc:subject><rdf:Bag><rdf:li>Family</rdf:li><rdf:li>Lisbon</rdf:li><rdf:li>Portugal</rdf:li><rdf:li>Travel</rdf:li></rdf:Bag></dc:subject>
   <lr:hierarchicalSubject><rdf:Bag><rdf:li>Family</rdf:li><rdf:li>Travel|Portugal|Lisbon</rdf:li></rdf:Bag></lr:hierarchicalSubject>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>"#;

    /// The keywords of an app that writes only `dc:subject`, as Capture One is reported to.
    const FLAT_KEYWORDS: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/">
   <dc:subject><rdf:Bag><rdf:li>Beach</rdf:li><rdf:li>Summer 2025</rdf:li></rdf:Bag></dc:subject>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>"#;

    /// Read as tags, and written back as Lightroom writes them, item for item (record 0012).
    #[test]
    fn keywords_read_as_tags_and_are_written_as_lightroom_writes_them() {
        let dir = folder("keywords");
        let path = dir.join("DSC4.xmp");
        std::fs::write(&path, KEYWORDS).unwrap();
        let tags = read_with_tags(&path).unwrap().1;
        assert_eq!(tags, ["Family".to_string(), "Travel > Portugal > Lisbon".to_string()], "the levels aren't tags of their own");

        let ours = ["Family".to_string(), "Travel > Portugal > Porto".to_string(), "Wedding".to_string()];
        write(&path, Rating::default(), &ours).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        for item in ["<rdf:li>Travel|Portugal|Porto</rdf:li>", "<rdf:li>Wedding</rdf:li>", "<rdf:li>Porto</rdf:li>", "<rdf:li>Portugal</rdf:li>"] {
            assert!(text.contains(item), "{item} isn't there:\n{text}");
        }
        assert!(!text.contains("Lisbon"), "a keyword taken off is gone:\n{text}");
        assert_eq!(read_with_tags(&path).unwrap().1, ours.to_vec());

        write(&path, Rating::default(), &[]).unwrap();
        assert_eq!(read_with_tags(&path).unwrap().1, Vec::<String>::new(), "and none left with no tags");

        std::fs::write(&path, FLAT_KEYWORDS).unwrap();
        assert_eq!(read_with_tags(&path).unwrap().1, ["Beach".to_string(), "Summer 2025".to_string()], "dc:subject alone");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A time shifted into a new sidecar, then undone, leaves a packet with no property: it reads
    /// as empty, takes the time again and a rating, and text that isn't XMP stays damaged.
    #[test]
    fn a_sidecar_left_with_no_property_reads_as_empty() {
        let dir = folder("emptied");
        let path = dir.join("DSC6.xmp");
        let before = time_fields(&path).unwrap();
        assert_eq!(before, TimeFields::default(), "no sidecar yet");
        let after = with_time(&before, "2018-03-13 18:08:13", None, Some("+05:30"));
        write_time_fields(&path, &after).unwrap();
        write_time_fields(&path, &before).unwrap();
        assert_eq!(time_fields(&path).unwrap(), before, "undone, it reads as empty");
        assert_eq!(read_with_tags(&path).unwrap(), (Rating::default(), Vec::new()));
        write_time_fields(&path, &after).unwrap();
        assert_eq!(time_fields(&path).unwrap(), after, "and takes the time again");
        write(&path, Rating { pick: Pick::Picked, stars: 2, label: Label::None }, &[]).unwrap();
        assert_eq!(read_with_tags(&path).unwrap().0.stars, 2);
        std::fs::write(&path, "not XMP").unwrap();
        assert!(matches!(time_fields(&path), Err(SidecarError::Damaged(_))), "text that isn't XMP");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_digest_is_the_md5_in_capital_hex() {
        assert_eq!(digest(b""), "D41D8CD98F00B204E9800998ECF8427E");
    }

    /// The samples, where they're found: a rating written beside each RAW file, through a link to
    /// it, says the digest of its embedded XMP, as Lightroom does: each is the one Lightroom
    /// Classic 16.0.1 wrote for that file on PhotoMatch's planning Mac, 2026-12-09, the ARW's the
    /// one 8.2.1 wrote too, the MD5 of the packet ExifTool 13.55 gives, `exiftool -b -xmp`; the RAF
    /// and the PEF get Lightroom's zeros.
    #[cfg(unix)]
    #[test]
    fn a_sidecar_written_beside_a_samples_raw_file_says_its_embedded_xmps_digest() {
        let Some(dir) = std::env::var_os("PHOTO_SAMPLES").map(std::path::PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join("Pictures/photomatch-samples"))) else {
            return;
        };
        if !dir.join("other-makers").exists() {
            return;
        }
        let samples = [
            ("sony-arw/ILCE-7M3.ARW", Some("4900BC77CB0DBCA80610989F7ACC9AF8")),
            ("other-makers/Canon-EOS-5D-Mark-IV.CR2", Some("AD0ACF660F79AC49FD004B2DD3BC0461")),
            ("other-makers/Canon-EOS-R5-Mark-II.CR3", Some("120B7B9CF9D08EF4F483A77E5B485EA7")),
            ("other-makers/Nikon-Z-6_2.NEF", Some("DFA9EDF34A85A1D0943391AF0C37298C")),
            ("other-makers/Fujifilm-X-T5.RAF", Some(NO_EMBEDDED_XMP)),
            ("other-makers/OM-System-OM-1.ORF", Some("ABC14DED2EDF25118D035A587A5783F8")),
            ("other-makers/Panasonic-DC-GH7.RW2", Some("3D51DF3333E577CFE937A1F886D0BD2D")),
            ("other-makers/Pentax-K-3-Mark-III.PEF", Some(NO_EMBEDDED_XMP)),
        ];
        let work = folder("digest");
        let rating = Rating { pick: Pick::Picked, stars: 4, label: Label::Green };
        for (sample, want) in samples {
            let original = dir.join(sample);
            let photo = work.join(original.file_name().unwrap());
            std::os::unix::fs::symlink(&original, &photo).unwrap();
            let sidecar = path_for(&photo);
            write(&sidecar, rating, &[]).unwrap();
            let packet = Packet::parse(std::fs::read_to_string(&sidecar).unwrap()).unwrap();
            assert_eq!(packet.get(PHOTOSHOP, "EmbeddedXMPDigest").as_deref(), want, "{sample}");
            assert_eq!(digest_in(&sidecar).as_deref(), want, "{sample}");
            assert_eq!(digest_of(&photo).as_deref(), want, "{sample}");
            assert_eq!(read(&sidecar).unwrap(), rating, "{sample}");
        }
    }

    /// A digest already in a sidecar, Lightroom's or another app's, stays as it is, and a sidecar
    /// with no RAW file beside it gets none.
    #[cfg(unix)]
    #[test]
    fn a_digest_already_there_is_kept() {
        let Some(dir) = std::env::var_os("PHOTO_SAMPLES").map(std::path::PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join("Pictures/photomatch-samples"))) else {
            return;
        };
        if !dir.join("sony-arw").exists() {
            return;
        }
        let work = folder("digest-kept");
        let photo = work.join("ILCE-7M3.ARW");
        std::os::unix::fs::symlink(dir.join("sony-arw/ILCE-7M3.ARW"), &photo).unwrap();
        let theirs = LIGHTROOM.replace(r#"xmp:Rating="3""#, "xmlns:photoshop=\"http://ns.adobe.com/photoshop/1.0/\" photoshop:EmbeddedXMPDigest=\"0123456789ABCDEF0123456789ABCDEF\" xmp:Rating=\"3\"");
        std::fs::write(path_for(&photo), &theirs).unwrap();
        write(&path_for(&photo), Rating { pick: Pick::Rejected, stars: 1, label: Label::Red }, &[]).unwrap();
        let packet = Packet::parse(std::fs::read_to_string(path_for(&photo)).unwrap()).unwrap();
        assert_eq!(packet.get(PHOTOSHOP, "EmbeddedXMPDigest").as_deref(), Some("0123456789ABCDEF0123456789ABCDEF"));

        let alone = work.join("NO-PHOTO.xmp");
        write(&alone, Rating { pick: Pick::Picked, stars: 2, label: Label::Blue }, &[]).unwrap();
        let packet = Packet::parse(std::fs::read_to_string(&alone).unwrap()).unwrap();
        assert_eq!(packet.get(PHOTOSHOP, "EmbeddedXMPDigest"), None);
    }
}
