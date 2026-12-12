//! Reads GPX files as one track, as PhotoMatch's Place from Track does (record 0042), timed, and
//! finds the position at each time given: `cargo run --release --example read_track -- <gpx>...
//! [--at <time>...]`, the times as GPX writes them, `2026-07-01T10:00:00Z`. With `--every <seconds>`,
//! it also times finding a position at every so many seconds of the track.
use std::path::PathBuf;
use std::time::Instant;

use photo_library::track::{self, Located, Track};

fn main() {
    let (mut files, mut times, mut every) = (Vec::new(), Vec::new(), None);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--at" => times.extend(args.by_ref()),
            "--every" => every = Some(args.next().expect("seconds").parse::<f64>().expect("seconds, a number")),
            _ => files.push(PathBuf::from(arg)),
        }
    }
    let mut all = Track::default();
    for file in &files {
        let started = Instant::now();
        let bytes = std::fs::metadata(file).map(|m| m.len()).unwrap_or(0);
        match Track::read(file) {
            Ok(t) => {
                println!("{}: {} points in {} segments, {:.1} MB, read in {} ms", file.display(), t.points(), t.segments.len(), bytes as f64 / 1e6, started.elapsed().as_millis());
                all.extend(t);
            }
            Err(why) => println!("{}: {why}", file.display()),
        }
    }
    if let Some((first, last)) = all.span() {
        println!("{} points, {:.0} s from first to last", all.points(), last - first);
        if let Some(step) = every {
            let started = Instant::now();
            let (mut between, mut nearest, mut none, mut n) = (0, 0, 0, 0);
            let mut t = first - track::MAX_OFF - step;
            while t <= last + track::MAX_OFF + step {
                match all.locate(t) {
                    Some(Located::Between { .. }) => between += 1,
                    Some(Located::Nearest { .. }) => nearest += 1,
                    None => none += 1,
                }
                n += 1;
                t += step;
            }
            println!("{n} times every {step} s located in {} ms: {between} between two points, {nearest} at the nearest, {none} none", started.elapsed().as_millis());
        }
    }
    for time in &times {
        match track::parse_time(time) {
            Some(t) => println!("{time}: {:?}", all.locate(t)),
            None => println!("{time}: not a time"),
        }
    }
}
