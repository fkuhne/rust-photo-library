//! Prints every EXIF, XMP and IPTC detail of a photo as JSON, as `metadata::read` gives them
//! (record 0026): for `scripts/compare_exiftool.py`, and to look at a file.
//!
//! cargo run --release --example read_metadata -- <photo>

fn main() {
    let photo = std::env::args().nth(1).expect("a photo");
    match photo_library::metadata::read(std::path::Path::new(&photo)) {
        Ok(details) => println!("{}", serde_json::to_string(&details).expect("details as JSON")),
        Err(problem) => {
            println!("{}", serde_json::to_string(&problem).expect("the problem as JSON"));
            std::process::exit(1);
        }
    }
}
