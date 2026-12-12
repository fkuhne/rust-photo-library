//! Reading RAW files with LibRaw, behind the app's photo interface (record 0007).

use std::path::Path;

use image::ImageFormat;

use crate::drive;
use crate::photo::{has_extension, Orientation, Photo, PhotoInfo, PhotoReader, Position, Preview, Want, DETAILS_VERSION};
use crate::problem::Problem;
use crate::thumbs;

/// The JPEG quality of a photo developed from its RAW data, as for the large view's.
const DEVELOPED_QUALITY: u8 = 90;

/// The RAW extensions listed: every still photo's that LibRaw reads and has the colours for, so
/// that the app can show it (record 0009). LibRaw knows a file by its contents, not its name, so a
/// file named so that it can't read shows as one it can't. Left out: video RAW (`.ari`, `.cine`,
/// `.cin`, `.r3d`); `.hdr`, which Radiance HDR images share; GoPro's `.gpr`, which LibRaw reads
/// only with GoPro's SDK, and Sigma's `.x3f`, only with code it leaves off by default; and the
/// oldest cameras' formats, for which it has no colour matrix: `.mdc`, `.dc2`, `.k25`, `.kc2`,
/// `.pxn` and `.bay`.
pub(crate) const EXTENSIONS: &[&str] = &[
    // PhotoMatch's first ten (its plan steps 2.4 and later).
    "arw", "cr2", "cr3", "nef", "raf", "dng", "rw2", "rwl", "orf", "pef",
    // Each read and developed from a sample from raw.pixls.us (record 0009).
    "3fr", "arq", "crw", "dcr", "erf", "fff", "iiq", "kdc", "mos", "mrw", "nrw", "ori", "raw", "sr2", "srf", "srw", "sti",
    // No sample to try; LibRaw names the cameras that write them, and has their colours (record 0009).
    "cap", "cs1", "ia", "mef", "qtk",
];

pub fn is_raw(path: &Path) -> bool {
    has_extension(path, EXTENSIONS)
}

pub struct LibRawReader;

impl PhotoReader for LibRawReader {
    fn read(&self, path: &Path, want: Want) -> Result<Photo, Problem> {
        read(path, want, false)
    }
}

/// Reads a RAW file and develops it from its RAW data, even when it holds a JPEG preview, as
/// for one that doesn't, at half size or at `full` size: for `develop_once`, to try the app's
/// way of developing on any sample.
pub fn read_developed(path: &Path, full: bool) -> Result<Photo, Problem> {
    read(path, if full { Want::Full } else { Want::Largest }, true)
}

/// Opens the file by its path through LibRaw's own reader, which reads only what it's asked for
/// (record 0016), on Windows through its wide-character call (record 0031).
pub(crate) fn open(path: &Path) -> Result<rsraw::RawImage, Problem> {
    rsraw::RawImage::open_file(path).map_err(|e| opening_problem(path, e))
}

/// The XMP packet embedded in a RAW file, by its camera or another app, byte for byte as the file
/// holds it and as `exiftool -b -xmp` gives it, found by LibRaw in any format it reads (record
/// 0039); `Some(None)` where it holds none, `None` where LibRaw can't open it. In a TIFF-based file
/// and a CR3, LibRaw counts in `xmplen` a zero byte of its own after the packet, which is left off;
/// in a Fujifilm RAF, `xmplen` is the packet's own length, whose last byte may be a zero of the
/// file's (LibRaw 0.22.3's `tiff.cpp`, `cr3_parser.cpp` and `fuji.cpp`).
pub(crate) fn embedded_xmp(path: &Path) -> Option<Option<Vec<u8>>> {
    let raw = open(path).ok()?;
    let data: &rsraw_sys::libraw_data_t = raw.as_ref();
    let (len, at) = (data.idata.xmplen as usize, data.idata.xmpdata);
    if len == 0 || at.is_null() {
        return Some(None);
    }
    // SAFETY: LibRaw keeps `xmplen` bytes at `xmpdata` while the file is open, and `raw` is.
    let mut packet = unsafe { std::slice::from_raw_parts(at as *const u8, len) }.to_vec();
    if !is_raf(path) && packet.last() == Some(&0) {
        packet.pop();
    }
    Some(Some(packet))
}

/// Whether a file is a Fujifilm RAF, by the name its first bytes give, as LibRaw knows it.
pub(crate) fn is_raf(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 15];
    std::fs::File::open(path).and_then(|mut file| file.read_exact(&mut head)).is_ok() && &head == b"FUJIFILMCCD-RAW"
}

/// What tells a burst (record 0023): the time's milliseconds, as LibRaw reads EXIF's
/// SubSecTimeOriginal for the library's callback; the drive mode, from the maker notes' fields
/// LibRaw keeps, by maker; and the body's serial number, else the one LibRaw reads inside it.
/// Olympus's and OM System's DriveMode, whose values ExifTool works out in its code rather than
/// lists, isn't read, nor Panasonic's BurstMode, whose maker note LibRaw doesn't pass to its
/// callback; their files' milliseconds tell their bursts.
fn shot_details(raw: &rsraw::RawImage, info: &mut PhotoInfo) {
    let data: &rsraw_sys::libraw_data_t = raw.as_ref();
    let text = |chars: &[std::os::raw::c_char]| -> String { chars.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect::<String>().trim().to_string() };
    info.captured_ms = info.captured_at.as_ref().and(raw.subsec_time_original()).and_then(|s| drive::milliseconds(&s));
    let notes = &data.makernotes;
    let make = text(&data.idata.make).to_ascii_lowercase();
    info.drive = if make.starts_with("sony") {
        // 0 where the 0x9400 block wasn't found or deciphered.
        (notes.sony.Sony0x9400_version != 0).then(|| drive::sony(notes.sony.Sony0x9400_ReleaseMode2)).flatten()
    } else if make.starts_with("canon") {
        drive::canon(notes.canon.ContinuousDrive)
    } else if make.starts_with("nikon") {
        drive::nikon(notes.nikon.ShootingMode)
    } else if make.starts_with("fuji") {
        drive::fujifilm(notes.fuji.DriveMode)
    } else if make.starts_with("pentax") || make.starts_with("ricoh") {
        drive::pentax(notes.pentax.DriveMode[0])
    } else {
        None
    };
    let serial = text(&data.shootinginfo.BodySerial);
    info.serial = if serial.is_empty() { text(&data.shootinginfo.InternalBodySerial) } else { serial };
}

/// The time the photo was taken, `YYYY-MM-DD HH:MM:SS`: EXIF's DateTimeOriginal where the file
/// holds a real one, else LibRaw's timestamp. LibRaw reads DateTimeOriginal and the time digitized,
/// CreateDate, into its one timestamp, the last read winning (`parse_exif`, which reads 0x9003 then
/// 0x9004), and IFD0's DateTime too: one time in a camera's own file, two once a DNG is given a time
/// that keeps the time digitized (record 0040). LibRaw's 0 is a photo without its time, as a Leaf
/// back's, not 1 January 1970 (record 0009).
fn taken(raw: &rsraw::RawImage, data: &rsraw_sys::libraw_data_t) -> Option<String> {
    let original = raw.datetime_original().and_then(|t| {
        let (day, time) = t.split_once(' ')?;
        let at = format!("{} {time}", day.replace(':', "-"));
        (crate::sidecar::shift_time(&at, crate::sidecar::Seconds(0)).as_deref() == Some(at.as_str())).then_some(at)
    });
    original.or_else(|| raw.datetime().filter(|_| data.other.timestamp > 0).map(|t| t.format("%Y-%m-%d %H:%M:%S").to_string()))
}

/// The orientation LibRaw's `flip` gives, the photo upright once turned so.
pub(crate) fn orientation(flip: i32) -> Orientation {
    match flip {
        3 => Orientation::Rotate180,
        5 => Orientation::Rotate270,
        6 => Orientation::Rotate90,
        _ => Orientation::Normal,
    }
}

/// What it means when LibRaw can't open a file (plan step 2.35). LibRaw says only `Io` for a file
/// that isn't there or can't be read, so the file itself is asked first. Then a file it doesn't
/// recognise isn't a photo it reads, which may be a damaged one or a camera it doesn't know
/// (unchecked whether it can tell them apart), and one whose data runs out or is wrong is
/// damaged.
fn opening_problem(path: &Path, error: rsraw::Error) -> Problem {
    if let Err(e) = std::fs::File::open(path) {
        return Problem::reading(path, e);
    }
    let cause = format!("LibRaw can't open {}: {error}", path.display());
    match error {
        rsraw::Error::FileUnsupported => Problem::NotAPhoto { cause },
        rsraw::Error::Io | rsraw::Error::Data | rsraw::Error::InputClosed => Problem::Damaged { cause },
        _ => Problem::Internal { cause },
    }
}

/// Takes out the preview `want` asks for, among the JPEGs LibRaw lists: the smallest whose long
/// side is long enough, or else the largest. One listed as a JPEG that turns out otherwise once
/// taken out, as a Canon CR3's HEIF does, is passed over for the next.
fn take_preview(raw: &mut rsraw::RawImage, want: Want) -> Option<Preview> {
    let listed = raw.list_thumbs();
    // Each candidate's place in LibRaw's list, and its size.
    let mut candidates: Vec<(usize, u32, u32)> = (0..listed.len()).filter(|&i| listed[i].jpeg).map(|i| (i, listed[i].width, listed[i].height)).collect();
    // When the largest is wanted, one listed as 0 × 0 may be it, as the Canon R6 III's full-size
    // preview is: taken out, its own header says its size (plan step 2.26).
    let mut taken = Vec::new();
    if matches!(want, Want::Largest | Want::Full) {
        for candidate in candidates.iter_mut().filter(|c| c.1 == 0 || c.2 == 0) {
            if let Some(preview) = take_jpeg(raw, candidate.0) {
                (candidate.1, candidate.2) = (preview.width, preview.height);
                taken.push((candidate.0, preview));
            }
        }
    }
    candidates.sort_by_key(|&(_, width, height)| width as u64 * height as u64);
    while !candidates.is_empty() {
        let at = match want {
            Want::AtLeast(long_side) => candidates.iter().position(|&(_, width, height)| width.max(height) >= long_side).unwrap_or(candidates.len() - 1),
            Want::Largest | Want::Full => candidates.len() - 1,
            // The smallest of a size LibRaw knows: one listed as 0 × 0 may be the largest.
            Want::Smallest => candidates.iter().position(|&(_, width, height)| width > 0 && height > 0).unwrap_or(0),
            Want::Details => return None,
        };
        let (index, ..) = candidates.remove(at);
        let already = taken.iter().position(|(i, _)| *i == index).map(|at| taken.swap_remove(at).1);
        if let Some(preview) = already.or_else(|| take_jpeg(raw, index)) {
            return Some(preview);
        }
    }
    None
}

/// The preview at `index` of LibRaw's list, if it's a JPEG, with its size from its own header
/// where LibRaw doesn't know it.
fn take_jpeg(raw: &mut rsraw::RawImage, index: usize) -> Option<Preview> {
    let thumb = raw.extract_thumb(index).ok().filter(|t| t.format == rsraw::ThumbFormat::Jpeg)?;
    let (width, height) = if thumb.width > 0 && thumb.height > 0 { (thumb.width, thumb.height) } else { jpeg_size(&thumb.data)? };
    Some(Preview { width, height, format: ImageFormat::Jpeg, bytes: thumb.data, tagged_orientation: false, made: false })
}

fn jpeg_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut decoder = jpeg_decoder::Decoder::new(std::io::Cursor::new(bytes));
    decoder.read_info().ok()?;
    decoder.info().map(|info| (info.width as u32, info.height as u32))
}

fn read(path: &Path, want: Want, always_develop: bool) -> Result<Photo, Problem> {
    let mut raw = open(path)?;
    // The largest preview's size, as listed, before one is taken out.
    let largest = raw.list_thumbs().into_iter().filter(|t| t.jpeg).max_by_key(|t| t.width as u64 * t.height as u64);
    // Developing anyway still takes out the preview at full size, as the tones to match.
    let mut previews: Vec<Preview> = if always_develop && !matches!(want, Want::Full) { None } else { take_preview(&mut raw, want) }.into_iter().collect();

    // The details and the orientation before developing, which sets LibRaw's orientation to the
    // one asked for (`raw2image.cpp`, lines 28 and 29). LibRaw's own data holds the orientation,
    // which `rsraw` doesn't wrap.
    let data: &rsraw_sys::libraw_data_t = raw.as_ref();
    let orientation = orientation(data.sizes.flip);
    let lens = raw.lens_info();
    let (width, height) = if orientation.is_sideways() { (raw.height(), raw.width()) } else { (raw.width(), raw.height()) };
    let mut info = PhotoInfo {
        make: raw.make().trim().to_string(),
        model: raw.model().trim().to_string(),
        lens: lens.lens_name.trim().to_string(),
        captured_at: taken(&raw, data),
        iso: raw.iso_speed(),
        shutter_seconds: raw.shutter(),
        aperture: raw.aperture(),
        focal_length_mm: raw.focal_len(),
        width,
        height,
        preview_width: 0,
        preview_height: 0,
        thumb_width: 0,
        thumb_height: 0,
        no_preview: None,
        position: position(&data.other.parsed_gps),
        details_version: DETAILS_VERSION,
        ..PhotoInfo::default()
    };
    shot_details(&raw, &mut info);

    // No JPEG preview to show, as with the Canon R5 Mark II's HEIF ones (finding 6 in
    // docs/photo-browser.md): the photo is developed from its RAW data instead, if LibRaw
    // knows the camera. If not, its colours come out wrong, so it isn't shown at all. Either
    // way, or if developing fails, the photo keeps its details.
    //
    // At full resolution, a preview at least nine tenths of the photo's own size is the photo;
    // a smaller one, as older Sony bodies embed, gives way to the RAW data developed at full
    // size (record 0015). If that fails, the photo keeps its preview.
    let camera = format!("{} {}", raw.normalized_make(), raw.normalized_model());
    let full = want == Want::Full;
    let full_size = |p: &Preview| p.width.max(p.height) as u64 * 10 >= width.max(height) as u64 * 9;
    let mut no_preview = None;
    let small = previews.last().is_some_and(|p| too_small(p.width, p.height, want));
    let develop_now = previews.is_empty() || always_develop || (full && !previews.iter().any(full_size)) || small;
    if want != Want::Details && develop_now {
        if knows_colours(&raw) {
            // A photo developed at full size takes its tones from the camera's own preview, so
            // zooming in shows more detail, not another look (plan step 2.26).
            let reference = previews.last().filter(|_| full).and_then(|p| thumbs::decode(p).ok());
            match develop(&mut raw, !full, reference.as_ref()) {
                Ok(developed) => previews = vec![developed],
                Err(error) if previews.is_empty() => no_preview = Some(Problem::DevelopFailed { cause: format!("no preview PhotoMatch can show, and developing it failed: {error}") }),
                Err(_) => {}
            }
        } else if previews.is_empty() {
            no_preview = Some(Problem::NoPreviewCamera { camera: camera.trim().to_string() });
        }
    }
    // The largest preview's size: the one taken out, or the largest listed if that's larger.
    let taken = previews.last().map_or((0, 0), |p| (p.width, p.height));
    (info.preview_width, info.preview_height) = match largest {
        Some(listed) if !always_develop && listed.width as u64 * listed.height as u64 > taken.0 as u64 * taken.1 as u64 => (listed.width, listed.height),
        _ => taken,
    };

    Ok(Photo { previews, no_preview, orientation, info })
}

/// Where LibRaw says the photo was taken: degrees, minutes and seconds, south and west by their
/// references; none if it parsed no GPS, or an empty block (record 0010).
fn position(gps: &rsraw_sys::libraw_gps_info_t) -> Option<Position> {
    if gps.gpsparsed == 0 {
        return None;
    }
    let degrees = |v: [f32; 3]| v[0] as f64 + v[1] as f64 / 60.0 + v[2] as f64 / 3600.0;
    let sign = |reference: std::ffi::c_char, negative: u8| if reference as u8 == negative { -1.0 } else { 1.0 };
    Position::new(sign(gps.latref, b'S') * degrees(gps.latitude), sign(gps.longref, b'W') * degrees(gps.longitude))
}

/// The long side under which a preview is too small for the large view, if it's under half the
/// size asked for too: older cameras embed 640 × 480, a Leaf back 332 × 244, while the smallest
/// preview of a newer camera tried, older Sony bodies', is 1616 × 1080 (record 0009).
const SMALL_PREVIEW: u32 = 1280;

/// Whether a preview is too small for what's asked, so that the RAW data developed at half size
/// takes its place, sharper (record 0015; record 0009). Never at full resolution, which has its
/// own rule, and never for a newer camera's preview, whichever the screen.
fn too_small(width: u32, height: u32, want: Want) -> bool {
    let long = width.max(height);
    matches!(want, Want::AtLeast(asked) if long * 2 < asked && long < SMALL_PREVIEW)
}

/// Whether LibRaw has the camera's colours, to develop its photos: its colour matrix, which
/// LibRaw fills from its own table for a camera it knows, and a DNG brings with it. Without one,
/// as the Canon R5 Mark II was to LibRaw 0.21.3, colours come out wrong (finding 6). Matching
/// the camera's name against LibRaw's list, as before, missed the RX100 VII, the S5 II and the
/// OM-1, which the list names differently (plan step 2.26).
fn knows_colours(raw: &rsraw::RawImage) -> bool {
    let colours: &rsraw_sys::libraw_data_t = raw.as_ref();
    let from_table = colours.color.cam_xyz[0].iter().any(|&v| v != 0.0);
    // A DNG's own colour matrix, `dng_color`, which LibRaw develops with, deriving `rgb_cam`, but
    // doesn't copy into `cam_xyz` for a camera its table lacks, as phones' and drones' DNGs show
    // (record 0010's samples). Its `parsedfields` stay 0 for them, so the matrix itself is looked at.
    let dng = colours.idata.dng_version != 0;
    let from_dng = dng && colours.color.dng_color.iter().any(|c| c.colormatrix[0].iter().any(|&v| v != 0.0));
    from_table || from_dng
}

/// The photo developed from its RAW data by LibRaw, as a JPEG: at half size, which is faster and
/// large enough for the screen, or at full size, for zooming in (plan step 2.26). It's left
/// unturned, like an embedded preview, so the app turns it once, by the photo's orientation.
fn develop(raw: &mut rsraw::RawImage, half: bool, reference: Option<&image::DynamicImage>) -> Result<Preview, String> {
    raw.set_half_size(half);
    raw.set_use_camera_wb(true);
    raw.as_mut().params.user_flip = 0;
    // LibRaw brightens a photo until 1% of its pixels clip, "for dcraw compatibility" (LibRaw's
    // `auto_bright_thr`), which flattens skin's highlights to pink, its red channel first. Where
    // the tones are then matched to the camera's preview, that sets the brightness, so LibRaw's
    // is left out (PhotoMatch's plan step 2.59; the library's record 0013).
    if reference.is_some() {
        raw.as_mut().params.no_auto_bright = 1;
    }
    // LibRaw's own demosaic, AHD: PPG was 30% faster, and the owner found it less sharp at 100%
    // (plan step 2.51, records 0032 and 0033).
    raw.unpack().map_err(|e| e.to_string())?;
    let developed = raw.process::<{ rsraw::BIT_DEPTH_8 }>().map_err(|e| e.to_string())?;
    let (width, height) = (developed.width(), developed.height());
    let mut rgb = image::RgbImage::from_raw(width, height, developed.to_vec()).ok_or("LibRaw's image isn't 8-bit RGB")?;
    if let Some(reference) = reference {
        match_tones(&mut rgb, &reference.to_rgb8());
    }
    let jpeg = thumbs::encode(&image::DynamicImage::ImageRgb8(rgb), DEVELOPED_QUALITY)?;
    Ok(Preview { width, height, format: ImageFormat::Jpeg, bytes: jpeg, tagged_orientation: false, made: true })
}

/// Gives `developed` the tones of `reference`, the same photo as the camera rendered it, channel
/// by channel: each level of the developed photo takes the level at the same place in the
/// reference's distribution of levels, compared at the reference's size. The camera's tone curve
/// and picture style aren't LibRaw's to know; this carries them over.
fn match_tones(developed: &mut image::RgbImage, reference: &image::RgbImage) {
    let small = image::imageops::resize(developed, reference.width(), reference.height(), image::imageops::FilterType::Triangle);
    let mut maps = [[0u8; 256]; 3];
    for (channel, map) in maps.iter_mut().enumerate() {
        let cumulative = |image: &image::RgbImage| {
            let mut counts = [0u64; 256];
            for pixel in image.pixels() {
                counts[pixel[channel] as usize] += 1;
            }
            let total = counts.iter().sum::<u64>().max(1) as f64;
            let mut running = 0u64;
            counts.map(|n| {
                running += n;
                running as f64 / total
            })
        };
        let (from, to) = (cumulative(&small), cumulative(reference));
        let mut level = 0;
        for (value, share) in from.iter().enumerate() {
            while level < 255 && to[level] < *share {
                level += 1;
            }
            map[value] = level as u8;
        }
    }
    for pixel in developed.pixels_mut() {
        for channel in 0..3 {
            pixel[channel] = maps[channel][pixel[channel] as usize];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A preview under half the size asked for and under 1280 pixels long gives way to the RAW
    /// data developed; a newer camera's never does, even on a 4K screen (record 0009).
    #[test]
    fn only_an_older_camera_s_small_preview_gives_way_to_the_raw_data() {
        assert!(too_small(640, 480, Want::AtLeast(2560)), "640 × 480 on a screen");
        assert!(too_small(332, 244, Want::AtLeast(800)), "332 × 244 for a thumbnail");
        assert!(!too_small(640, 480, Want::AtLeast(800)), "640 × 480 for a thumbnail");
        assert!(!too_small(1616, 1080, Want::AtLeast(3840)), "1616 × 1080 on a 4K screen");
        assert!(!too_small(332, 244, Want::Full) && !too_small(332, 244, Want::Largest) && !too_small(332, 244, Want::Smallest));
    }

    /// Still photos' RAW extensions are listed, in either case; video RAW, Radiance's HDR images
    /// and the formats the app can't show aren't (record 0009).
    #[test]
    fn still_photo_raw_extensions_are_listed_and_video_raw_isn_t() {
        for name in ["DSC1.ARW", "DSC1.SR2", "dsc1.srf", "IMG_1.CRW", "P1.RAW", "H.3FR", "CF.IIQ", "S.STI", "Q.QTK", "D.ARQ"] {
            assert!(is_raw(Path::new(name)), "{name} isn't listed");
        }
        for name in ["clip.ari", "clip.R3D", "clip.cine", "clip.cin", "sky.hdr", "G.GPR", "B.X3F", "M.MDC", "DSC1.JPG", "DSC1.xmp", "DSC1"] {
            assert!(!is_raw(Path::new(name)), "{name} is listed");
        }
    }
}
