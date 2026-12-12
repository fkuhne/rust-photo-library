//! photo-library: what the owner's photo apps share, so that it exists once (record 0002).
//!
//! Each module is moved from PhotoMatch as it is, with its tests (record 0004): photo reading,
//! thumbnails and problems, and the file writing thumbnails need, in plan step 1.2; folder listing,
//! PhotoMatch's and PhotoDev's made one, in step 1.3; ratings and XMP sidecars, the model and the
//! store with them, in step 1.4.

/// LibRaw through `rsraw`, with PhotoMatch's and PhotoDev's additions, re-exported so that an app
/// reaches the very copy the library builds, LibRaw 0.22.3 included, and needs no dependency of its
/// own on it (the library's plan step 1.2). PhotoDev calls its processing options directly.
pub use rsraw;
pub use rsraw_sys;

// Canon's and Nikon's AF blocks, for `focus::point` (the library's step 2.17, record 0022).
mod af;
mod af_numbers;
/// An iPhone's files beside a photo, its adjustments, its Live Photo's movie and its edited render,
/// found by Apple's names, to go wherever the photo goes (record 0038).
pub mod apple;
/// The camera's details a photographer sets, its maker, model, lens and settings, read from what's
/// typed, and every place each lies (record 0037).
pub mod camera;
/// Where a photo's highlights clip and its shadows sink, from a RAW file's sensor data (record 0014).
pub mod clipping;
/// How the shutter was released, one frame or continuously, and the time's milliseconds, for an
/// app to find bursts (record 0023).
pub mod drive;
/// A photo's details written into its file, JPEG first, checked, then put in its place, with undo
/// from a journal (record 0029).
pub mod edit;
/// Where a photo is sharp, as focus peaking marks it (record 0018).
pub mod focus;
/// Writing a file atomically and durably, through a temporary file.
pub mod files;
/// A position as text: written as XMP and EXIF have it, read as photographers paste it (record 0030).
pub mod gps;
// A TIFF directory inside a block of bytes, for the maker notes LibRaw doesn't keep (the library's
// steps 2.30 and 2.32).
mod ifd;
// Nikon's focus mode, which LibRaw doesn't keep, for `focus::recorded` (the library's step 2.32,
// record 0036).
mod nikon;
// Panasonic's maker notes, which LibRaw doesn't keep, for `focus::recorded` (the library's steps
// 2.30 and 2.32, records 0035 and 0036).
mod panasonic;
/// A folder's photos, with its subfolders, and what in it couldn't be opened (record 0007).
pub mod folder;
/// Image files through the `image` crate, with their EXIF (PhotoMatch's record 0010).
pub mod image_file;
/// Every EXIF, XMP and IPTC detail a photo holds, each with where its value lies in the file, read by
/// the file's own structure, from PhotoExif (record 0026).
pub mod metadata;
/// HEIC, HEIF and AVIF, decoded by the OS: ImageIO on macOS, WIC on Windows (PhotoMatch's record 0012).
pub mod os_image;
/// The photo interface: previews, orientation, details, which reader, RAW+JPEG pairs (PhotoMatch's record 0007).
pub mod photo;
/// Problems as kinds, for the apps' interfaces to word (PhotoMatch's record 0022).
pub mod problem;
/// A position named by its town, region and country, offline, from GeoNames (record 0010).
#[cfg(feature = "places")]
pub mod places;
/// Picks, stars and colour labels: the model, and each app's store of them, kept in step with the
/// sidecars, the newer change winning (PhotoMatch's record 0014, the library's record 0008).
pub mod ratings;
/// RAW files through LibRaw (PhotoMatch's records 0007, 0016 and 0033).
pub mod raw;
/// XMP sidecars beside RAW files, as Lightroom Classic and Capture One read them: only the pick,
/// the stars and the label changed, all else kept (PhotoMatch's record 0014).
pub mod sidecar;

/// Where a photo's location lies, for removing it (record 0032).
mod location;
/// An XMP packet edited as text: only the properties asked for change (record 0027).
pub mod xmp_text;
/// The four texts a photographer writes, title, caption, author and copyright, and where each lies
/// (record 0031).
pub mod texts;
/// A GPS track log read from GPX, and a photo's position found on it by its time (record 0042).
pub mod track;
/// Thumbnails, details and the large view's images, cached on disk (PhotoMatch's records 0015 and 0034).
pub mod thumbs;
/// Photos moved to the Trash with their companion and sidecar, and put back (record 0015).
pub mod trashing;
/// Photos moved or copied to another folder with their companion and sidecar, never over a file,
/// and moved back (record 0016).
pub mod moving;

#[cfg(test)]
mod tests {
    /// The library builds LibRaw 0.22.3, from its submodule, and links it (record 0005).
    #[test]
    fn libraw_0_22_3_is_built_and_linked() {
        // SAFETY: LibRaw returns a static, NUL-terminated string.
        let version = unsafe { std::ffi::CStr::from_ptr(rsraw_sys::libraw_version()) };
        assert!(version.to_str().unwrap().starts_with("0.22.3"), "{version:?}");
    }
}
