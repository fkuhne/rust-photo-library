//! Removes every date of the making of copies of JPEGs, DNGs and HEICs, as PhotoMatch's Set Time
//! does with None (record 0044), timed: `cargo run --release --example remove_time -- <folder of
//! copies>`. Writes into the files given; use copies. The journal goes into `<folder>/.journal`,
//! and its size is printed.
use std::path::{Path, PathBuf};
use std::time::Instant;

use photo_library::edit::{self, Journal};

fn size_of(dir: &Path) -> u64 {
    std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()
}

fn main() {
    let folder = PathBuf::from(std::env::args().nth(1).expect("a folder of copies"));
    let journal_dir = folder.join(".journal");
    let journal = Journal::open(journal_dir.clone()).unwrap();
    let mut photos: Vec<PathBuf> = std::fs::read_dir(&folder).unwrap().flatten().map(|e| e.path()).filter(|p| edit::writes_into(p)).collect();
    photos.sort();
    let (mut done, mut bytes) = (0, 0u64);
    let started = Instant::now();
    for photo in &photos {
        let one = Instant::now();
        let name = photo.file_name().unwrap().to_string_lossy();
        match edit::remove_time(photo, &journal) {
            Ok(Some(written)) => {
                done += 1;
                bytes += std::fs::metadata(photo).map(|m| m.len()).unwrap_or(0);
                let removed: Vec<String> = written.changes.iter().map(|c| format!("{}:{} {}", c.group, c.name, c.before.as_deref().unwrap_or("?"))).collect();
                println!("{name}: {} ms; removed {}", one.elapsed().as_millis(), removed.join("; "));
            }
            Ok(None) => println!("{name}: has no date to remove"),
            Err(e) => println!("{name}: not written: {e}"),
        }
    }
    let ms = started.elapsed().as_millis();
    println!("{done} of {} written in {ms} ms, {:.1} MB; the journal {} KB", photos.len(), bytes as f64 / 1e6, size_of(&journal_dir) / 1024);
}
