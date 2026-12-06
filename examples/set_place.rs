//! Sets the position of copies of JPEGs and DNGs, as PhotoMatch's Set Place does (record 0030), timed, and
//! times the town search: `cargo run --release --features places --example set_place -- <folder of
//! copies> <a town or a position>`. A town is searched for and its first match taken; a position is
//! read as pasted. Writes into the files given; use copies. The journal goes into
//! `<folder>/.journal`, and its size is printed.
use std::path::{Path, PathBuf};
use std::time::Instant;

use photo_library::edit::{self, Journal};
use photo_library::{gps, places};

fn size_of(dir: &Path) -> u64 {
    std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let folder = PathBuf::from(args.next().expect("a folder of copies"));
    let asked = args.collect::<Vec<_>>().join(" ");
    let at = match gps::parse_position(&asked) {
        Some(at) => {
            println!("{asked:?} read as a position: {at:?}");
            at
        }
        None => {
            let first = Instant::now();
            let found = places::search(&asked, 8);
            println!("the first search, the list loaded and folded: {} ms", first.elapsed().as_millis());
            for query in ["Par", "Paris", "sao paulo", "York", "Springfield, Illinois"] {
                let one = Instant::now();
                let n = places::search(query, 8).len();
                println!("  {query:?}: {n} towns in {:.1} ms", one.elapsed().as_secs_f64() * 1000.0);
            }
            for f in &found {
                println!("  {}, {}, {}: {} people", f.name, f.region.as_deref().unwrap_or("-"), f.country, f.people);
            }
            found.first().expect("a town").position
        }
    };
    let journal_dir = folder.join(".journal");
    let journal = Journal::open(journal_dir.clone()).unwrap();
    let mut photos: Vec<PathBuf> = std::fs::read_dir(&folder).unwrap().flatten().map(|e| e.path()).filter(|p| edit::writes_into(p)).collect();
    photos.sort();
    let (mut done, mut bytes) = (0, 0u64);
    let started = Instant::now();
    for photo in &photos {
        let one = Instant::now();
        match edit::set_position(photo, at, &journal) {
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
