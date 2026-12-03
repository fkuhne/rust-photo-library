# 0026. Every EXIF, XMP and IPTC detail read by the file's own structure, from PhotoExif

- Status: Accepted
- Date: 2026-12-03

## Context

PhotoExif, the owner's app for editing photos' metadata, was merged into PhotoMatch on 2026-12-03 and paused (PhotoMatch's records 0086 to 0089). Its reader, every EXIF, XMP and IPTC field a photo holds with the place of its value in the file, was built in `photoexif-core` by its record 0010, "moved into `rust-photo-library` ... once proven". PhotoMatch's plan step 6.2 moves it here, for its Metadata section.

What was known on 2026-12-03:
- **PhotoExif's reader,** at its commit `34bfad6`: `app/core/src/metadata/`, seven files, about 2,000 lines, 23 tests that build their own bytes. Its dependencies are `xmp_toolkit` and `serde`, both in this library already.
- **This library reads details today** through LibRaw for RAW files and kamadak-exif for image files (`raw.rs`, `image_file.rs`); PhotoMatch's grid, sorting, filters, bursts and Map stand on them.
- **PhotoExif's comparison with ExifTool** on PhotoMatch's 77 samples, 2026-11-30: 99.1% of ExifTool's 6,693 fields found, 96.3% with the same value; its tag names typed from memory, unchecked.

Laid out to PhotoMatch's owner the same day: what moves, the reader alone or with `describe`; beside today's reading or replacing kamadak-exif; copied or with its history; behind a feature or not. The owner: "go with your picks".

## Decision

**PhotoExif's reader becomes the module `metadata`, beside the library's other reading, always built: `metadata::read(photo)` gives every EXIF, XMP and IPTC detail of a photo, each with its group, tag, name, type, value and the place of its value.**

- **The reader alone.** `describe`, what PhotoMatch's Metadata section shows of one photo or several, goes into PhotoMatch's core at its step 6.3.
- **Beside today's reading,** not in place of it: LibRaw and kamadak-exif still give `PhotoInfo`; the reader runs when an app asks for a photo's details.
- **Copied** from PhotoExif's `34bfad6`, its history left in the private `photoexif-dev`. The code is now public, under this library's MIT OR Apache-2.0 ([0024](0024-open-now-under-mit-or-apache-2-0.md)).
- **Always built:** no new dependency, so no feature like `places`.
- **Its problems** are the library's: a file gone, not allowed, or unreadable, as `PhotoGone`, `PhotoNotAllowed` and `Damaged`. A format not walked yet gives a reply with a note, as before.
- **ExifTool stays the yardstick,** for comparison alone, never shipped: `scripts/compare_exiftool.py`, run against `examples/read_metadata`, now also comparing the names of EXIF's fields with ExifTool's.

## Alternatives considered

| Option | Why we didn't choose it |
|---|---|
| The reader and `describe` | `describe` is what PhotoMatch's panel shows; no other app uses it yet |
| Replacing kamadak-exif for image files now | What every view of PhotoMatch reads would change, re-measured on every folder, for nothing 0.4.0 needs |
| Brought with its history | PhotoExif's private history made public, for little |
| Behind a feature | No dependency to keep out; conditional code for nothing |

## Consequences

- **Two readers of camera details** for a while; one may replace the other later, with a record.
- **PhotoMatch takes it by a new `rev`,** with no change to its interface at step 6.2.
- **The writer,** PhotoExif's record 0012, joins it at PhotoMatch's step 6.6.

## Assumptions to verify

- [x] The reader gives here what it gave in PhotoExif. On 2026-12-03 over PhotoMatch's 77 samples ([`docs/inventory.md`](../../docs/inventory.md#the-metadata-reader-from-photoexif-2026-12-03)): ExifTool's 6,693 fields, 6,636 found, 6,443 with the same value, 187 shown differently, 6 different, 57 missing, 47 of them in the X3F not walked; as PhotoExif measured.
- [ ] The names of EXIF's fields are the standards'. Of the 33 that differ from ExifTool's, 26 read the same on Exiv2's list of Exif 2.3's tags; 6 fell where the page wasn't read word for word; 0x8827, `PhotographicSensitivity`, is Exiv2's `ISOSpeedRatings` (Exif 2.3's own name for it unchecked). CIPA's DC-008 to read before a writer writes by name.

## Sources

- PhotoExif's records 0010 and 0012, its `docs/app.md`, and its handoff to PhotoMatch, `docs/handoff-to-photomatch.md`, read 2026-12-03.
- PhotoMatch's records 0086 to 0089 and its plan step 6.2.
- Exiv2, [Metadata reference tables, Standard Exif Tags](https://exiv2.org/tags.html), read 2026-12-03.
