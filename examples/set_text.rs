//! Writes a title, caption, author or copyright into copies of JPEGs and DNGs, as PhotoMatch's Metadata
//! section does (record 0031), timed: `cargo run --release --example set_text -- <folder of copies>
//! <title|caption|author|copyright> [<text>]`; no text removes it. Writes into the files given; use
//! copies. The journal goes into `<folder>/.journal`, and its size is printed.
use std::path::{Path, PathBuf};
use std::time::Instant;

use photo_library::edit::{self, Journal};
use photo_library::texts::Text;

fn size_of(dir: &Path) -> u64 {
    std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let folder = PathBuf::from(args.next().expect("a folder of copies"));
    let text = match args.next().as_deref() {
        Some("title") => Text::Title,
        Some("caption") => Text::Caption,
        Some("author") => Text::Author,
        Some("copyright") => Text::Copyright,
        other => panic!("title, caption, author or copyright, not {other:?}"),
    };
    let value = args.collect::<Vec<_>>().join(" ").replace("\\n", "\n");
    let value = (!value.is_empty()).then_some(value);
    let journal_dir = folder.join(".journal");
    let journal = Journal::open(journal_dir.clone()).unwrap();
    let mut photos: Vec<PathBuf> = std::fs::read_dir(&folder).unwrap().flatten().map(|e| e.path()).filter(|p| edit::writes_into(p)).collect();
    photos.sort();
    let (mut done, mut bytes) = (0, 0u64);
    let started = Instant::now();
    for photo in &photos {
        let one = Instant::now();
        let name = photo.file_name().unwrap().to_string_lossy();
        match edit::set_text(photo, text, value.as_deref(), &journal) {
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
    println!("{done} of {} written in {ms} ms, {:.1} MB; the journal {} KB", photos.len(), bytes as f64 / 1e6, size_of(&journal_dir) / 1024);
}
