//! Writes one of the camera's details into copies of RAW files' sidecars, JPEGs, DNGs and HEICs, as
//! PhotoMatch's Metadata section does (record 0037), timed: `cargo run --release --example
//! set_camera -- <folder of copies> <make|model|lens|aperture|shutter|iso|focal> [<value>]`; no
//! value removes it. Writes into the files given and beside them; use copies. The journal goes into
//! `<folder>/.journal`, and its size is printed.
use std::path::{Path, PathBuf};
use std::time::Instant;

use photo_library::camera::Camera;
use photo_library::edit::{self, Journal};
use photo_library::sidecar;

fn size_of(dir: &Path) -> u64 {
    std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let folder = PathBuf::from(args.next().expect("a folder of copies"));
    let camera = match args.next().as_deref() {
        Some("make") => Camera::Make,
        Some("model") => Camera::Model,
        Some("lens") => Camera::Lens,
        Some("aperture") => Camera::Aperture,
        Some("shutter") => Camera::Shutter,
        Some("iso") => Camera::Iso,
        Some("focal") => Camera::FocalLength,
        other => panic!("make, model, lens, aperture, shutter, iso or focal, not {other:?}"),
    };
    let typed = args.collect::<Vec<_>>().join(" ");
    let value = (!typed.trim().is_empty()).then(|| camera.read(&typed).unwrap_or_else(|| panic!("“{typed}” isn't a {} this reads", camera.name())));
    let journal_dir = folder.join(".journal");
    let journal = Journal::open(journal_dir.clone()).unwrap();
    let mut photos: Vec<PathBuf> = std::fs::read_dir(&folder).unwrap().flatten().map(|e| e.path()).filter(|p| edit::writes_into(p) || sidecar::edits_in_sidecar(p)).collect();
    photos.sort();
    let (mut done, mut bytes) = (0, 0u64);
    let started = Instant::now();
    for photo in &photos {
        let one = Instant::now();
        let name = photo.file_name().unwrap().to_string_lossy();
        if sidecar::edits_in_sidecar(photo) {
            let path = sidecar::path_for(photo);
            let result = sidecar::camera_fields(&path, camera).and_then(|before| {
                let after = sidecar::with_camera(&before, value);
                if after == before {
                    return Ok(None);
                }
                sidecar::write_camera_fields(&path, &after).map(|_| Some(after))
            });
            match result {
                Ok(Some(after)) => {
                    done += 1;
                    let set: Vec<String> = after.properties.iter().map(|p| format!("{} {}", p.name, p.value.as_ref().map_or("none".into(), |v| v.text()))).collect();
                    println!("{name}: its sidecar, {} ms; {}", one.elapsed().as_millis(), set.join("; "));
                }
                Ok(None) => println!("{name}: already so, nothing written"),
                Err(e) => println!("{name}: not written: {e}"),
            }
            continue;
        }
        match edit::set_camera(photo, camera, value, &journal) {
            Ok(Some(written)) => {
                done += 1;
                bytes += std::fs::metadata(photo).map(|m| m.len()).unwrap_or(0);
                let changed: Vec<String> = written.changes.iter().map(|c| format!("{}:{} {:?} → {:?}", c.group, c.name, c.before.as_deref().unwrap_or("none"), c.after.as_deref().unwrap_or("removed"))).collect();
                println!("{name}: {} ms; {}", one.elapsed().as_millis(), changed.join("; "));
            }
            Ok(None) => println!("{name}: already so, nothing written"),
            Err(e) => println!("{name}: not written: {e}"),
        }
    }
    let ms = started.elapsed().as_millis();
    println!("{done} of {} written in {ms} ms, {:.1} MB in files; the journal {} KB", photos.len(), bytes as f64 / 1e6, size_of(&journal_dir) / 1024);
}
