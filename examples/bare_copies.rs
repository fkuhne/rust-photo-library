//! Copies every JPEG and HEIC under the folders given into `<out>`, each without its details, as
//! `edit::save_without_details` writes them (record 0043), and prints each copy's size, time and
//! what it keeps; with `--author` and `--copyright`, those kept. For ExifTool to look at after.
//!
//! cargo run --release --example bare_copies -- <out> <folder>... [--author <name>] [--copyright <text>]

use std::path::{Path, PathBuf};
use std::time::Instant;

use photo_library::edit::{Kept, copies_without_details, save_without_details};

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out);
        } else if copies_without_details(&p) {
            out.push(p);
        }
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let out = PathBuf::from(args.next().expect("an output folder"));
    let mut folders = Vec::new();
    let mut kept = Kept::default();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--author" => kept.author = args.next(),
            "--copyright" => kept.copyright = args.next(),
            _ => folders.push(PathBuf::from(a)),
        }
    }
    std::fs::create_dir_all(&out).expect("the output folder");
    let mut photos = Vec::new();
    for f in &folders {
        walk(f, &mut photos);
    }
    photos.sort();
    let (mut ok, mut failed, mut before, mut after) = (0, 0, 0u64, 0u64);
    let all = Instant::now();
    for (i, photo) in photos.iter().enumerate() {
        let name = photo.file_name().unwrap().to_string_lossy();
        let to = out.join(format!("{i:03}-{name}"));
        let start = Instant::now();
        match save_without_details(photo, &to, &kept) {
            Ok(saved) => {
                let size = std::fs::metadata(photo).map_or(0, |m| m.len());
                before += size;
                after += saved.bytes;
                ok += 1;
                println!("{name}\t{size} -> {} bytes\t{:.1} ms\t{}", saved.bytes, start.elapsed().as_secs_f64() * 1000.0, saved.details.join(", "));
            }
            Err(p) => {
                failed += 1;
                println!("{name}\tnot copied: {}", p.cause());
            }
        }
    }
    println!("{ok} copied, {failed} not, {before} bytes -> {after}, in {:.2} s", all.elapsed().as_secs_f64());
}
