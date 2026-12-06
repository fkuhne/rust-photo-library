//! A camera's detail written into a JPEG, a DNG or a HEIC (the library's step 2.33, record 0037;
//! PhotoMatch's record 0103). See `crate::camera` for the places each lies.

use std::path::Path;

use super::{not_edited, open, packet_of, same_size, write, Change, Dir, Journal, Written, XmpField};
use crate::camera::{put, Camera, Kind, Put, Reading};
use crate::problem::Problem;
use crate::xmp_text::Value;

/// Writes one of the camera's details: `value`, or, where `None`, the detail removed from every
/// copy. EXIF's own field always, the block and its directory made where missing; the copies
/// beside it where the file has them, the APEX values, the other sensitivities, the 35 mm focal
/// length scaled with the focal length, IFD0's copies; XMP's where the packet has them, each in its
/// own form. `None` where the file holds the value already everywhere. A JPEG, a DNG or a HEIC.
pub fn set_camera(photo: &Path, camera: Camera, value: Option<Reading>, journal: &Journal) -> Result<Option<Written>, Problem> {
    let fail = |cause: String| not_edited(photo, cause);
    let (old, mut d) = open(photo)?;
    let mut changes = Vec::new();
    let copies = camera.exif();
    let main = &copies[0];
    let dir = |ifd0: bool| if ifd0 { Dir::Ifd0 } else { Dir::Exif };

    if d.exif.is_some() || value.is_some() {
        let block = d.exif_made().map_err(fail)?;
        let old_main = block.number(dir(main.ifd0), main.tag);
        for c in copies {
            let at = dir(c.ifd0);
            let was = match c.kind {
                Kind::Ascii => block.ascii(at, c.tag),
                _ => block.number(at, c.tag).map(|v| v.to_string()),
            };
            let present = block.raw(at, c.tag).is_some();
            if !c.main && !present {
                continue;
            }
            let now = value.as_ref().and_then(|v| put(camera, c.role, v, old_main, block.number(at, c.tag)));
            match &now {
                Some(p) => {
                    let after = p.read_as(c.kind);
                    if was.as_deref() == Some(after.as_str()) {
                        continue;
                    }
                    match (c.kind, p) {
                        (Kind::Ascii, Put::Text(t)) => block.set_ascii(at, c.tag, t),
                        (Kind::Rational, Put::Ratio(n, den)) => block.set_rationals(at, c.tag, &[(*n, *den)]),
                        (Kind::SRational, Put::SRatio(n, den)) => block.set_srational(at, c.tag, (*n, *den)),
                        (Kind::Short, Put::Whole(v)) => block.set_short(at, c.tag, (*v).min(u32::from(u16::MAX)) as u16),
                        (Kind::Long, Put::Whole(v)) => block.set_long(at, c.tag, *v),
                        _ => Err(format!("can't take this {} in its {}", camera.name(), c.name)),
                    }
                    .map_err(fail)?;
                    changes.push(Change { group: group(c.ifd0).into(), name: c.name.into(), before: was, after: Some(after) });
                }
                None => {
                    if block.remove(at, c.tag).map_err(fail)? {
                        changes.push(Change { group: group(c.ifd0).into(), name: c.name.into(), before: was, after: None });
                    }
                }
            }
        }
    }

    // XMP: the copies the packet has, each in its own form; a packet is never made for them.
    if let Some(text) = d.xmp.clone() {
        let mut packet = packet_of(&text).map_err(fail)?;
        let old_main = camera.xmp().first().and_then(|m| packet.value(m.uri, m.name)).and_then(|v| crate::camera::xmp_number(&v.text()));
        let mut edited = false;
        for c in camera.xmp() {
            let Some(was) = packet.value(c.uri, c.name) else { continue };
            let now = value.as_ref().and_then(|v| put(camera, c.role, v, old_main, crate::camera::xmp_number(&was.text())));
            let now = now.map(|p| match &was {
                Value::Seq(_) => Value::Seq(vec![p.xmp()]),
                Value::Bag(_) => Value::Bag(vec![p.xmp()]),
                Value::Alt(_) => Value::Alt(p.xmp()),
                Value::Text(_) => Value::Text(p.xmp()),
            });
            if now.as_ref() == Some(&was) {
                continue;
            }
            match &now {
                Some(v) => packet.set(c.uri, c.prefix, c.name, v).map_err(fail)?,
                None => packet.remove(c.uri, c.name).map_err(fail)?,
            }
            changes.push(Change { group: c.group.into(), name: format!("{}:{}", c.prefix, c.name), before: Some(was.text()), after: now.map(|v| v.text()) });
            edited = true;
        }
        if edited {
            d.xmp = Some(same_size(&text, packet.text()));
        }
    }

    if changes.is_empty() {
        return Ok(None);
    }
    write(photo, &old, d, changes, xmp_fields(camera), journal).map(Some)
}

fn group(ifd0: bool) -> &'static str {
    if ifd0 { "IFD0" } else { "ExifIFD" }
}

/// The XMP properties a detail may be written in, for the checks.
fn xmp_fields(camera: Camera) -> &'static [XmpField] {
    use crate::camera::{AUX, EXIF_EX};
    const EXIF: &str = "http://ns.adobe.com/exif/1.0/";
    const TIFF: &str = "http://ns.adobe.com/tiff/1.0/";
    const MAKE: [XmpField; 1] = [(TIFF, "tiff", "Make", "XMP-tiff")];
    const MODEL: [XmpField; 1] = [(TIFF, "tiff", "Model", "XMP-tiff")];
    const LENS: [XmpField; 2] = [(EXIF_EX, "exifEX", "LensModel", "XMP-exifEX"), (AUX, "aux", "Lens", "XMP-aux")];
    const APERTURE: [XmpField; 2] = [(EXIF, "exif", "FNumber", "XMP-exif"), (EXIF, "exif", "ApertureValue", "XMP-exif")];
    const SHUTTER: [XmpField; 2] = [(EXIF, "exif", "ExposureTime", "XMP-exif"), (EXIF, "exif", "ShutterSpeedValue", "XMP-exif")];
    const ISO: [XmpField; 5] = [
        (EXIF, "exif", "ISOSpeedRatings", "XMP-exif"),
        (EXIF_EX, "exifEX", "PhotographicSensitivity", "XMP-exifEX"),
        (EXIF_EX, "exifEX", "StandardOutputSensitivity", "XMP-exifEX"),
        (EXIF_EX, "exifEX", "RecommendedExposureIndex", "XMP-exifEX"),
        (EXIF_EX, "exifEX", "ISOSpeed", "XMP-exifEX"),
    ];
    const FOCAL: [XmpField; 2] = [(EXIF, "exif", "FocalLength", "XMP-exif"), (EXIF, "exif", "FocalLengthIn35mmFilm", "XMP-exif")];
    match camera {
        Camera::Make => &MAKE,
        Camera::Model => &MODEL,
        Camera::Lens => &LENS,
        Camera::Aperture => &APERTURE,
        Camera::Shutter => &SHUTTER,
        Camera::Iso => &ISO,
        Camera::FocalLength => &FOCAL,
    }
}
