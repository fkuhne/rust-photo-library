//! An iPhone's files beside a photo (the library's step 2.34, record 0038): the adjustments Photos
//! keeps in `.AAE` property lists, a Live Photo's movie, and an edited photo's render, found by the
//! names Apple gives them, so that they go wherever the photo goes. Beside `IMG_6594.HEIC`:
//! `IMG_6594.AAE`, the edit's settings; `IMG_O6594.AAE`, the original's, such as a Portrait's
//! blur; `IMG_E6594.heic`, the photo as the iPhone shows it once edited; and beside a Live Photo's
//! `IMG_6742.HEIC`, its movie, `IMG_6742.MOV`.

use std::path::{Path, PathBuf};

use crate::photo::has_extension;

/// `stem` with Apple's `letter` after its last underscore, or before it where it has none, as an
/// iPhone names an edited render, `E`, and an original's adjustments, `O`: `IMG_6594` as
/// `IMG_E6594`, `Paris_001` as `Paris_E001`, `Lisbon` as `ELisbon`.
pub fn lettered(stem: &str, letter: char) -> String {
    match stem.rfind('_') {
        Some(i) => format!("{}{letter}{}", &stem[..=i], &stem[i + 1..]),
        None => format!("{letter}{stem}"),
    }
}

/// The stem a photo's file takes when the photo's stem `from` becomes `to`: an edited render's,
/// or an original's adjustments', with Apple's letter kept, `IMG_E6594` as `Paris_E001`; any other
/// file's, `to` itself.
pub fn renamed(file_stem: &str, from: &str, to: &str) -> String {
    ['E', 'O']
        .into_iter()
        .find(|&letter| file_stem.eq_ignore_ascii_case(&lettered(from, letter)))
        .map_or_else(|| to.to_owned(), |letter| lettered(to, letter))
}

/// An iPhone's files beside `photo`, as the folder names them: its adjustments, `IMG_6594.AAE`,
/// and the original's, `IMG_O6594.AAE`; and, beside a HEIC or a JPEG, its Live Photo's movie,
/// `IMG_6742.MOV`. The edited render is the photo's companion, which the listing pairs.
pub fn files_beside(photo: &Path) -> Vec<PathBuf> {
    let Some(stem) = photo.file_stem().map(|s| s.to_string_lossy().into_owned()) else { return Vec::new() };
    let mut files: Vec<PathBuf> = [beside(photo, &stem, "aae"), beside(photo, &lettered(&stem, 'O'), "aae")].into_iter().flatten().collect();
    if has_extension(photo, &["heic", "heif", "jpg", "jpeg"]) {
        files.extend(beside(photo, &stem, "mov"));
    }
    files
}

/// Whether Apple's adjustments lie beside `photo`: an edit made on an iPhone, whose render a file
/// named as `lettered(stem, 'E')` then is.
pub fn adjusted(photo: &Path) -> bool {
    let Some(stem) = photo.file_stem().map(|s| s.to_string_lossy().into_owned()) else { return false };
    beside(photo, &stem, "aae").is_some() || beside(photo, &lettered(&stem, 'O'), "aae").is_some()
}

/// The file beside `photo` named `stem` with `extension`, as Apple writes it, in capitals, or in
/// small letters; on a drive that ignores case, the name as the folder holds it.
fn beside(photo: &Path, stem: &str, extension: &str) -> Option<PathBuf> {
    let dir = photo.parent()?;
    let found = [extension.to_ascii_uppercase(), extension.to_ascii_lowercase()].into_iter().map(|e| dir.join(format!("{stem}.{e}"))).find(|p| p.is_file())?;
    Some(as_held(&found).unwrap_or(found))
}

/// `path`'s name as its folder holds it, where it differs in case only.
fn as_held(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_string_lossy();
    std::fs::read_dir(path.parent()?).ok()?.flatten().map(|e| e.path()).find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(&name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("photo-library-apple-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn apple_s_letters_go_after_the_last_underscore() {
        assert_eq!(lettered("IMG_6594", 'E'), "IMG_E6594");
        assert_eq!(lettered("IMG_6594", 'O'), "IMG_O6594");
        assert_eq!(lettered("Paris_trip_001", 'E'), "Paris_trip_E001");
        assert_eq!(lettered("Lisbon", 'E'), "ELisbon");
        assert_eq!(renamed("IMG_E6594", "IMG_6594", "Paris_001"), "Paris_E001");
        assert_eq!(renamed("img_o6594", "IMG_6594", "Paris_001"), "Paris_O001");
        assert_eq!(renamed("IMG_6594", "IMG_6594", "Paris_001"), "Paris_001");
        // Renamed again, the letters follow.
        assert_eq!(renamed("Paris_E001", "Paris_001", "Lisbon"), "ELisbon");
    }

    #[test]
    fn an_iphone_s_files_are_found_by_apple_s_names() {
        let dir = folder("beside");
        for name in ["IMG_6594.HEIC", "IMG_E6594.heic", "IMG_6594.AAE", "IMG_O6594.AAE", "IMG_6742.HEIC", "IMG_6742.MOV", "IMG_7000.HEIC", "DSC1.ARW", "DSC1.MOV"] {
            std::fs::write(dir.join(name), b"").unwrap();
        }
        assert_eq!(files_beside(&dir.join("IMG_6594.HEIC")), [dir.join("IMG_6594.AAE"), dir.join("IMG_O6594.AAE")]);
        assert_eq!(files_beside(&dir.join("IMG_6742.HEIC")), [dir.join("IMG_6742.MOV")], "a Live Photo's movie");
        assert!(files_beside(&dir.join("IMG_7000.HEIC")).is_empty());
        assert!(files_beside(&dir.join("DSC1.ARW")).is_empty(), "a RAW file has no Live Photo");
        assert!(adjusted(&dir.join("IMG_6594.HEIC")) && !adjusted(&dir.join("IMG_6742.HEIC")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_is_found_by_the_name_its_folder_holds() {
        let dir = folder("case");
        std::fs::write(dir.join("IMG_1.heic"), b"").unwrap();
        std::fs::write(dir.join("IMG_1.aae"), b"").unwrap();
        assert_eq!(files_beside(&dir.join("IMG_1.heic")), [dir.join("IMG_1.aae")], "the folder's small letters, not the capitals asked first");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
