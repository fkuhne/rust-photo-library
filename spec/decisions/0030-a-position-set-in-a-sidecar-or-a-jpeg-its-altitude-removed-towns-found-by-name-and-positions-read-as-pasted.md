# 0030. A position set in a sidecar or a JPEG, its altitude removed; towns found by name, and positions read as pasted

- Status: Accepted
- Date: 2026-12-05

## Context

PhotoMatch's plan step 6.7, its record 0097: setting where photos were taken, from a town's name found offline, a point on its Map, a pasted position or another photo's. A RAW file's goes into its sidecar, a JPEG's into the file ([0029](0029-a-jpeg-s-details-written-into-the-file-edited-where-they-lie-checked-then-put-in-its-place-undone-from-a-journal.md)); the sidecar is edited as text ([0027](0027-xmp-sidecars-edited-as-text-and-a-sidecar-s-time-and-description-read.md)), and its position is read as Lightroom Classic's Map module writes one ([0010](0010-a-photo-s-position-and-its-place-named-offline-from-geonames.md)).

What was known on 2026-12-05:
- **XMP's GPS coordinate** is text, `DDD,MM,SSk` or `DDD,MM.mmk` (the EXIF 2.32 XMP appendix, as forums quote it; [ExifTool's GPS tags](https://exiftool.org/TagNames/GPS.html)); Adobe's toolkit reads both (`xmp_gps`).
- **EXIF's GPS directory** keeps the latitude and longitude as three rationals each, with a hemisphere's letter; its version, `GPSVersionID`, is meant to be there with it (ExifTool's GPS page). The library's reader gives them as numbers.
- **The sample JPEGs:** only the iPhone's holds a position, with an altitude, a direction, a speed and a time; the eight others none; none holds a position in XMP.
- **What photographers paste,** read 2026-12-05: Google Maps' right click shows decimal degrees, latitude first, and copies them ([Google Maps help](https://support.google.com/maps/answer/18539)); Apple's Map Links use `ll=lat,lon` ([Map Links](https://developer.apple.com/library/archive/featuredarticles/iPhoneURLScheme_Reference/MapLinks/MapLinks.html)).
- **GeoNames' names** keep their accents, São Paulo, Zürich.

PhotoMatch's owner, on 2026-12-05: "your picks", among them the latitude and longitude written and the old altitude removed, no names written.

## Decision

**`sidecar::with_position` and `write_place_fields` set a sidecar's `exif:GPSLatitude` and `exif:GPSLongitude`, as `DDD,MM.mmmmmmk`, and remove `exif:GPSAltitude` and `exif:GPSAltitudeRef`; `place_fields` reads the four as written, for undo. `edit::set_jpeg_position` sets a JPEG's GPS directory, its version made 2.3.0.0 where missing, its latitude and longitude, its altitude removed, every other GPS detail kept; an EXIF block made where there's none; XMP's position written where the packet has one. Checked, put in place and undone as record 0029's writes. `gps::parse_position` reads a position as pasted; `places::search` finds towns by name.**

- **The coordinates:** XMP's minutes to six places, about 2 mm; EXIF's seconds to four, about 3 mm; rounding carries.
- **A pasted position:** decimal degrees, latitude first, with or without hemispheres; degrees, minutes and seconds, or degrees and minutes; letters before or after, longitude first when its letters say so; a Google Maps link's pin, `!3d…!4d…`, or its centre, `@lat,lon`; a link's `q=`, `ll=`, `sll=`, `center=` or `coordinate=`.
- **The search:** the name whole first, then a name or a word of it that starts so, each the largest first; after a comma, words that must start the region's or the country's name, or the country's code; accents of Latin letters folded; a town listed twice once.
- **The writer's checks, made general:** the fields an edit may write, given by each; values compared as text, numbers apart by commas; a field removed must be gone; `Change::after` is `None` for one removed. A segment made, the EXIF block, counts among those edited; the Multi-Picture rule is now that the bytes after its segment keep their total size, which is what keeps the second image's place.

## Alternatives considered

| Option | Why we didn't choose it |
|---|---|
| The altitude kept | It belongs to the old position |
| The town's, region's and country's names written too | The owner's pick: positions first; the names are offline guesses, in English |
| Minutes or seconds as the camera wrote them, to a hundredth | A tenth of a metre's error at worst, for no gain; six places cost nothing |
| A crate for accents, `unicode-normalization` | A dependency for what a table of Latin letters covers in GeoNames' names; other scripts aren't folded |

## Consequences

- **PhotoMatch sets places** for RAW files and JPEGs, and the GPS directory's writer serves step 6.10's removing.
- **The search folds every name once,** at the first search: 227 ms; then 3 to 13 ms a search, on the planning Mac.
- **A JPEG with no EXIF** gains a little block, 14 bytes and its GPS directory.

## Assumptions to verify

- [x] Every sample JPEG placed changes only its GPS details, read by ExifTool 13.55, with no warning, its image data the same and undo byte for byte; a JPEG stripped of all its details gets an EXIF block ExifTool reads: `edit::tests`, 2026-12-05.
- [x] A sidecar's position, written, reads back by Adobe's toolkit, a rating beside it kept: `sidecar::tests`, 2026-12-05.
- [ ] Lightroom Classic and Capture One read the position: PhotoMatch's plan step 5.3.

## Sources

- PhotoMatch's record 0097; the owner, 2026-12-05.
- The pages above, read 2026-12-05.
- `cargo test --features places`, 155 pass; `cargo run --release --features places --example set_place -- <copies> Lisbon`: 9 of 9 written in 1,957 ms, 95 to 358 ms a photo, the journal 577 KB.
