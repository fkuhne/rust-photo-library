//! The camera's details a photographer sets on a photo (the library's step 2.33, record 0037;
//! PhotoMatch's record 0103): its maker and model, the lens, the aperture, the shutter speed, the
//! ISO and the focal length, for a manual lens the camera knew nothing of, an adapted one it named
//! wrongly, or a scan. Each read from what's typed, then written into every place it lies, so that
//! none disagrees: EXIF's own field, made where missing; the APEX values, the other sensitivities
//! and the 35 mm focal length beside it where the file has them; IFD0's copies a TIFF-EP file such
//! as a Leica DNG keeps; and XMP's copies, in a file where its packet has them, in a RAW file's
//! sidecar always for the main ones. Names as ExifTool 13.55's tables give them (read 2026-12-06).
//! The maker notes, the camera's own record, are never touched.

use serde::{Deserialize, Serialize};

/// XMP's namespaces for the camera's details beside `exif:` and `tiff:`: EXIF 2.3's, from CIPA's
/// DC-010, and Adobe's auxiliary one, where Lightroom and Camera Raw write the lens's name.
pub(crate) const EXIF_EX: &str = "http://cipa.jp/exif/1.0/";
pub(crate) const AUX: &str = "http://ns.adobe.com/exif/1.0/aux/";
const EXIF: &str = "http://ns.adobe.com/exif/1.0/";
const TIFF: &str = "http://ns.adobe.com/tiff/1.0/";

/// One of the camera's details.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Camera {
    Make,
    Model,
    Lens,
    Aperture,
    Shutter,
    Iso,
    FocalLength,
}

/// A detail as typed, read: a text, a ratio, as an f-number or a time, or a whole number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading<'a> {
    Text(&'a str),
    Ratio(u32, u32),
    Whole(u32),
}

impl Reading<'_> {
    /// Its value as a number: a ratio's quotient.
    pub fn number(&self) -> Option<f64> {
        match *self {
            Reading::Text(_) => None,
            Reading::Ratio(n, d) => Some(f64::from(n) / f64::from(d)),
            Reading::Whole(v) => Some(f64::from(v)),
        }
    }
}

/// The type of an EXIF field the library writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Ascii,
    Rational,
    SRational,
    Short,
    Long,
}

/// What a copy holds of the detail: the value itself; its APEX value, the aperture's or the
/// shutter's; or the 35 mm focal length, scaled with the focal length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    Same,
    Apex,
    Film35,
}

/// Where a detail lies in EXIF: in IFD0 or the Exif directory, its tag, the reader's name for it,
/// its type, its role, and whether it's written where missing.
pub(crate) struct ExifCopy {
    pub ifd0: bool,
    pub tag: u16,
    pub name: &'static str,
    pub kind: Kind,
    pub role: Role,
    pub main: bool,
}

/// Where a detail lies in XMP: its namespace, prefix, name and the reader's group; its role; and
/// whether a RAW file's sidecar always takes it.
pub(crate) struct XmpCopy {
    pub uri: &'static str,
    pub prefix: &'static str,
    pub name: &'static str,
    pub group: &'static str,
    pub role: Role,
    pub main: bool,
}

const fn e(ifd0: bool, tag: u16, name: &'static str, kind: Kind, role: Role, main: bool) -> ExifCopy {
    ExifCopy { ifd0, tag, name, kind, role, main }
}

const fn x(uri: &'static str, prefix: &'static str, name: &'static str, group: &'static str, role: Role, main: bool) -> XmpCopy {
    XmpCopy { uri, prefix, name, group, role, main }
}

use Kind::*;
use Role::*;

const MAKE_EXIF: [ExifCopy; 1] = [e(true, 0x010F, "Make", Ascii, Same, true)];
const MODEL_EXIF: [ExifCopy; 1] = [e(true, 0x0110, "Model", Ascii, Same, true)];
const LENS_EXIF: [ExifCopy; 1] = [e(false, 0xA434, "LensModel", Ascii, Same, true)];
const APERTURE_EXIF: [ExifCopy; 3] = [
    e(false, 0x829D, "FNumber", Rational, Same, true),
    e(false, 0x9202, "ApertureValue", Rational, Apex, false),
    e(true, 0x829D, "FNumber", Rational, Same, false),
];
const SHUTTER_EXIF: [ExifCopy; 3] = [
    e(false, 0x829A, "ExposureTime", Rational, Same, true),
    e(false, 0x9201, "ShutterSpeedValue", SRational, Apex, false),
    e(true, 0x829A, "ExposureTime", Rational, Same, false),
];
const ISO_EXIF: [ExifCopy; 5] = [
    e(false, 0x8827, "PhotographicSensitivity", Short, Same, true),
    e(false, 0x8831, "StandardOutputSensitivity", Long, Same, false),
    e(false, 0x8832, "RecommendedExposureIndex", Long, Same, false),
    e(false, 0x8833, "ISOSpeed", Long, Same, false),
    e(true, 0x8827, "PhotographicSensitivity", Short, Same, false),
];
const FOCAL_EXIF: [ExifCopy; 3] = [
    e(false, 0x920A, "FocalLength", Rational, Same, true),
    e(false, 0xA405, "FocalLengthIn35mmFilm", Short, Film35, false),
    e(true, 0x920A, "FocalLength", Rational, Same, false),
];

const MAKE_XMP: [XmpCopy; 1] = [x(TIFF, "tiff", "Make", "XMP-tiff", Same, true)];
const MODEL_XMP: [XmpCopy; 1] = [x(TIFF, "tiff", "Model", "XMP-tiff", Same, true)];
const LENS_XMP: [XmpCopy; 2] = [x(EXIF_EX, "exifEX", "LensModel", "XMP-exifEX", Same, true), x(AUX, "aux", "Lens", "XMP-aux", Same, true)];
const APERTURE_XMP: [XmpCopy; 2] = [x(EXIF, "exif", "FNumber", "XMP-exif", Same, true), x(EXIF, "exif", "ApertureValue", "XMP-exif", Apex, false)];
const SHUTTER_XMP: [XmpCopy; 2] = [x(EXIF, "exif", "ExposureTime", "XMP-exif", Same, true), x(EXIF, "exif", "ShutterSpeedValue", "XMP-exif", Apex, false)];
const ISO_XMP: [XmpCopy; 5] = [
    x(EXIF, "exif", "ISOSpeedRatings", "XMP-exif", Same, true),
    x(EXIF_EX, "exifEX", "PhotographicSensitivity", "XMP-exifEX", Same, false),
    x(EXIF_EX, "exifEX", "StandardOutputSensitivity", "XMP-exifEX", Same, false),
    x(EXIF_EX, "exifEX", "RecommendedExposureIndex", "XMP-exifEX", Same, false),
    x(EXIF_EX, "exifEX", "ISOSpeed", "XMP-exifEX", Same, false),
];
const FOCAL_XMP: [XmpCopy; 2] = [x(EXIF, "exif", "FocalLength", "XMP-exif", Same, true), x(EXIF, "exif", "FocalLengthIn35mmFilm", "XMP-exif", Film35, false)];

impl Camera {
    pub const ALL: [Camera; 7] = [Camera::Make, Camera::Model, Camera::Lens, Camera::Aperture, Camera::Shutter, Camera::Iso, Camera::FocalLength];

    /// Its name in a sentence: "the lens".
    pub fn name(self) -> &'static str {
        match self {
            Camera::Make => "camera maker",
            Camera::Model => "camera model",
            Camera::Lens => "lens",
            Camera::Aperture => "aperture",
            Camera::Shutter => "shutter speed",
            Camera::Iso => "ISO",
            Camera::FocalLength => "focal length",
        }
    }

    pub(crate) fn exif(self) -> &'static [ExifCopy] {
        match self {
            Camera::Make => &MAKE_EXIF,
            Camera::Model => &MODEL_EXIF,
            Camera::Lens => &LENS_EXIF,
            Camera::Aperture => &APERTURE_EXIF,
            Camera::Shutter => &SHUTTER_EXIF,
            Camera::Iso => &ISO_EXIF,
            Camera::FocalLength => &FOCAL_EXIF,
        }
    }

    pub(crate) fn xmp(self) -> &'static [XmpCopy] {
        match self {
            Camera::Make => &MAKE_XMP,
            Camera::Model => &MODEL_XMP,
            Camera::Lens => &LENS_XMP,
            Camera::Aperture => &APERTURE_XMP,
            Camera::Shutter => &SHUTTER_XMP,
            Camera::Iso => &ISO_XMP,
            Camera::FocalLength => &FOCAL_XMP,
        }
    }

    /// What's typed, read, or `None` where it isn't a value of this detail: a name, trimmed; an
    /// aperture as `f/2.8`, `F2.8` or `2.8`; a shutter speed as `1/250`, `1/250 s`, `0.5`, `2 s`
    /// or `30"`, a number of one or more only with its unit, as a camera shows 1/200 as `200`
    /// (PhotoMatch's owner, 2026-12-10, after `200` was saved as 200 seconds); an ISO as `400` or `ISO 400`; a focal length as `50`, `50 mm` or `50.5mm`. A
    /// comma may stand for the decimal point. Values past any camera's are refused: an aperture
    /// outside f/0.5 to f/256, a time outside 1/100,000 s to a day, an ISO outside 1 to 10,000,000,
    /// a focal length outside 0.1 to 10,000 mm.
    pub fn read(self, typed: &str) -> Option<Reading<'_>> {
        let t = typed.trim();
        if t.is_empty() {
            return None;
        }
        match self {
            Camera::Make | Camera::Model | Camera::Lens => Some(Reading::Text(t)),
            Camera::Aperture => {
                let lower = t.to_lowercase();
                let n = lower.strip_prefix("ƒ").or_else(|| lower.strip_prefix('f')).unwrap_or(&lower);
                let n = n.trim_start().strip_prefix('/').unwrap_or(n);
                let v = decimal(n)?;
                (0.5..=256.0).contains(&v).then(|| tenths(v))
            }
            Camera::Shutter => {
                let lower = t.to_lowercase();
                let unit = ["seconds", "second", "secs", "sec", "s", "\"", "″"].iter().find_map(|end| lower.strip_suffix(end));
                let s = unit.unwrap_or(&lower).trim();
                let seconds = |n: u32, d: u32| (d > 0 && (1e-5..=86_400.0).contains(&(f64::from(n) / f64::from(d)))).then_some(Reading::Ratio(n, d));
                if let Some((n, d)) = s.split_once('/') {
                    return seconds(n.trim().parse().ok()?, d.trim().parse().ok()?);
                }
                let v = decimal(s)?;
                if unit.is_none() && v >= 1.0 {
                    // `200` alone is a camera's 1/200 as much as 200 seconds: refused, to be typed
                    // as `1/200` or `200 s`.
                    return None;
                }
                if v > 0.0 && v < 1.0 && (((1.0 / v) - (1.0 / v).round()).abs() < 0.01 || v < 0.01) {
                    // 0.004 is 1/250, as a camera writes it; 0.003, past hundredths, 1/333.
                    return seconds(1, (1.0 / v).round() as u32);
                }
                match tenths(v) {
                    Reading::Ratio(n, d) => seconds(n, d),
                    _ => None,
                }
            }
            Camera::Iso => {
                let lower = t.to_lowercase();
                let n = lower.strip_prefix("iso").unwrap_or(&lower).trim();
                let v: u32 = n.replace([',', '.', ' ', '\u{a0}'], "").parse().ok()?;
                (1..=10_000_000).contains(&v).then_some(Reading::Whole(v))
            }
            Camera::FocalLength => {
                let lower = t.to_lowercase();
                let n = lower.strip_suffix("mm").unwrap_or(&lower).trim();
                let v = decimal(n)?;
                (0.1..=10_000.0).contains(&v).then(|| tenths(v))
            }
        }
    }
}

/// A decimal number, a comma for its point allowed; none where it isn't one.
fn decimal(text: &str) -> Option<f64> {
    let v: f64 = text.trim().replace(',', ".").parse().ok()?;
    v.is_finite().then_some(v)
}

/// A number as tenths, or hundredths where tenths would round it, as cameras write an f-number.
fn tenths(v: f64) -> Reading<'static> {
    let by_ten = (v * 10.0).round();
    if ((by_ten / 10.0) - v).abs() < 1e-9 {
        Reading::Ratio(by_ten as u32, 10)
    } else {
        Reading::Ratio((v * 100.0).round() as u32, 100)
    }
}

/// What one copy of a detail takes, as `Put`; `None` where it can't follow the value, a 35 mm
/// focal length with no focal length before to scale it by, which is then removed.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Put {
    Text(String),
    Ratio(u32, u32),
    SRatio(i32, i32),
    Whole(u32),
}

impl Put {
    /// As the reader gives it, as text, the way `edit::Change` holds a value.
    pub fn read_as(&self, kind: Kind) -> String {
        match self {
            Put::Text(t) => t.clone(),
            Put::Ratio(n, d) => (f64::from(*n) / f64::from(*d)).to_string(),
            Put::SRatio(n, d) => (f64::from(*n) / f64::from(*d)).to_string(),
            Put::Whole(v) if kind == Kind::Short => (*v).min(u32::from(u16::MAX)).to_string(),
            Put::Whole(v) => v.to_string(),
        }
    }

    /// As XMP writes it: a text, `n/d`, or a whole number.
    pub fn xmp(&self) -> String {
        match self {
            Put::Text(t) => t.clone(),
            Put::Ratio(n, d) => format!("{n}/{d}"),
            Put::SRatio(n, d) => format!("{n}/{d}"),
            Put::Whole(v) => v.to_string(),
        }
    }
}

/// What a copy with `role` takes for `reading`: `old_main`, the detail's value before, and
/// `old_this`, the copy's, scale a 35 mm focal length.
pub(crate) fn put(camera: Camera, role: Role, reading: &Reading, old_main: Option<f64>, old_this: Option<f64>) -> Option<Put> {
    match (role, reading) {
        (Same, Reading::Text(t)) => Some(Put::Text((*t).to_string())),
        (Same, Reading::Ratio(n, d)) => Some(Put::Ratio(*n, *d)),
        (Same, Reading::Whole(v)) => Some(Put::Whole(*v)),
        (Apex, r) => {
            let v = r.number()?;
            match camera {
                // Av = 2 log2 N; Tv = −log2 t (EXIF 2.32, Annex C).
                Camera::Aperture => Some(Put::Ratio((2.0 * v.log2() * 100.0).round().max(0.0) as u32, 100)),
                Camera::Shutter => Some(Put::SRatio((-v.log2() * 1000.0).round() as i32, 1000)),
                _ => None,
            }
        }
        (Film35, r) => {
            let (new, old, old_35) = (r.number()?, old_main.filter(|v| *v > 0.0)?, old_this.filter(|v| *v > 0.0)?);
            Some(Put::Whole((old_35 * new / old).round() as u32))
        }
    }
}

/// An XMP number as written, `n/d` or a decimal.
pub(crate) fn xmp_number(text: &str) -> Option<f64> {
    match text.split_once('/') {
        Some((n, d)) => {
            let (n, d): (f64, f64) = (n.trim().parse().ok()?, d.trim().parse().ok()?);
            (d != 0.0).then(|| n / d)
        }
        None => text.trim().parse().ok(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_typed_is_read_as_cameras_write_it() {
        fn read(c: Camera, t: &str) -> Option<Reading<'_>> {
            c.read(t)
        }
        assert_eq!(read(Camera::Lens, "  Helios 44-2 58mm f/2 "), Some(Reading::Text("Helios 44-2 58mm f/2")));
        assert_eq!(read(Camera::Lens, "  "), None);
        for t in ["f/2.8", "F2.8", "2.8", "ƒ/2,8", "f 2.8"] {
            assert_eq!(read(Camera::Aperture, t), Some(Reading::Ratio(28, 10)), "{t}");
        }
        assert_eq!(read(Camera::Aperture, "1.25"), Some(Reading::Ratio(125, 100)));
        assert_eq!(read(Camera::Aperture, "f/0.3"), None);
        assert_eq!(read(Camera::Aperture, "wide"), None);
        for t in ["1/250", "1/250 s", "1/250s", "0.004", "1/250 sec"] {
            assert_eq!(read(Camera::Shutter, t), Some(Reading::Ratio(1, 250)), "{t}");
        }
        assert_eq!(read(Camera::Shutter, "2 s"), Some(Reading::Ratio(20, 10)));
        assert_eq!(read(Camera::Shutter, "30\""), Some(Reading::Ratio(300, 10)));
        assert_eq!(read(Camera::Shutter, "0,5"), Some(Reading::Ratio(1, 2)));
        assert_eq!(read(Camera::Shutter, "0.003"), Some(Reading::Ratio(1, 333)));
        assert_eq!(read(Camera::Shutter, "0.6 s"), Some(Reading::Ratio(6, 10)));
        assert_eq!(read(Camera::Shutter, "1/0"), None);
        assert_eq!(read(Camera::Shutter, "100000 s"), None);
        for t in ["200", "2", "1.5", "30"] {
            assert_eq!(read(Camera::Shutter, t), None, "{t}, a camera's 1/{t} or {t} seconds");
        }
        assert_eq!(read(Camera::Shutter, "200 s"), Some(Reading::Ratio(2000, 10)));
        for t in ["400", "ISO 400", "iso400"] {
            assert_eq!(read(Camera::Iso, t), Some(Reading::Whole(400)), "{t}");
        }
        assert_eq!(read(Camera::Iso, "12,800"), Some(Reading::Whole(12_800)));
        assert_eq!(read(Camera::Iso, "0"), None);
        assert_eq!(read(Camera::Iso, "4.5"), Some(Reading::Whole(45)), "a dot read as a thousands' mark");
        for t in ["50", "50 mm", "50mm", "50.0"] {
            assert_eq!(read(Camera::FocalLength, t), Some(Reading::Ratio(500, 10)), "{t}");
        }
        assert_eq!(read(Camera::FocalLength, "4,25 mm"), Some(Reading::Ratio(425, 100)));
    }

    #[test]
    fn each_copy_follows_the_value() {
        let f28 = Reading::Ratio(28, 10);
        assert_eq!(put(Camera::Aperture, Apex, &f28, None, None), Some(Put::Ratio(297, 100)));
        assert_eq!(put(Camera::Shutter, Apex, &Reading::Ratio(1, 250), None, None), Some(Put::SRatio(7966, 1000)));
        assert_eq!(put(Camera::Shutter, Apex, &Reading::Ratio(20, 10), None, None), Some(Put::SRatio(-1000, 1000)));
        // A 35 mm focal length keeps the crop: 24 mm as 36 on a 1.5× sensor makes 50 mm 75.
        assert_eq!(put(Camera::FocalLength, Film35, &Reading::Ratio(500, 10), Some(24.0), Some(36.0)), Some(Put::Whole(75)));
        assert_eq!(put(Camera::FocalLength, Film35, &Reading::Ratio(500, 10), None, Some(36.0)), None);
        assert_eq!(Put::Whole(100_000).read_as(Kind::Short), "65535");
        assert_eq!(Put::Ratio(28, 10).read_as(Kind::Rational), "2.8");
        assert_eq!(xmp_number("28/10"), Some(2.8));
        assert_eq!(xmp_number("400"), Some(400.0));
    }
}
