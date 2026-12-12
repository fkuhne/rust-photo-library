//! Moves the capture time of copies of JPEGs and DNGs, as PhotoMatch's Shift Time does (record 0029), timed:
//! `cargo run --release --example shift_jpeg -- <folder of copies> <seconds> [zone]`. Writes into
//! the files given; use copies. The journal goes into `<folder>/.journal`, and its size is printed.
use std::path::{Path, PathBuf};
use std::time::Instant;

use photo_library::edit::{self, Journal, Seconds};

fn size_of(dir: &Path) -> u64 {
    std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let folder = PathBuf::from(args.next().expect("a folder of copies"));
    let by = Seconds(args.next().expect("seconds").parse().expect("seconds, a number"));
    let zone = args.next();
    let journal_dir = folder.join(".journal");
    let journal = Journal::open(journal_dir.clone()).unwrap();
    let mut photos: Vec<PathBuf> = std::fs::read_dir(&folder).unwrap().flatten().map(|e| e.path()).filter(|p| edit::writes_into(p)).collect();
    photos.sort();
    let (mut done, mut bytes) = (0, 0u64);
    let started = Instant::now();
    for photo in &photos {
        let one = Instant::now();
        match edit::shift_time(photo, by, zone.as_deref(), &journal) {
            Ok(written) => {
                done += 1;
                bytes += std::fs::metadata(photo).map(|m| m.len()).unwrap_or(0);
                let changed: Vec<String> = written.changes.iter().map(|c| format!("{}:{} {} → {}", c.group, c.name, c.before.as_deref().unwrap_or("none"), c.after.as_deref().unwrap_or("removed"))).collect();
                println!("{}: {} ms; {}", photo.file_name().unwrap().to_string_lossy(), one.elapsed().as_millis(), changed.join("; "));
            }
            Err(e) => println!("{}: not written: {e}", photo.file_name().unwrap().to_string_lossy()),
        }
    }
    let ms = started.elapsed().as_millis();
    println!("{done} of {} written in {ms} ms, {:.1} MB; the journal {} KB", photos.len(), bytes as f64 / 1e6, size_of(&journal_dir) / 1024);
}
