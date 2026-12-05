# 0029. A JPEG's details written into the file, edited where they lie, checked, then put in its place, undone from a journal

- Status: Accepted
- Date: 2026-12-04

## Context

PhotoMatch's plan step 6.6, its record 0096: Shift Time for JPEG files, into the file, as PhotoMatch's records 0086 and 0088 have it. PhotoExif's record 0012 designed the writer on 2026-12-03 and PhotoExif was merged into PhotoMatch; the reader came here with record [0026](0026-every-exif-xmp-and-iptc-detail-read-by-the-file-s-own-structure-from-photoexif.md), and XMP editing as text with [0027](0027-xmp-sidecars-edited-as-text-and-a-sidecar-s-time-and-description-read.md).

What was known on 2026-12-04:
- **The sample JPEGs keep their capture time in up to three places,** read by ExifTool 13.55: EXIF's `DateTimeOriginal` and `CreateDate` in all; XMP's time fields in six of eight; IPTC's `DateCreated` and `TimeCreated` in Fujifilm's, as `183433`, without an offset. Only the iPhone's has `OffsetTimeOriginal`.
- **ExifTool's tag pages** ([EXIF](https://exiftool.org/TagNames/EXIF.html), [IPTC](https://exiftool.org/TagNames/IPTC.html), read 2026-12-04): 0x9011 `OffsetTimeOriginal`, "time zone for DateTimeOriginal", in ExifIFD; IPTC's `DateCreated` digits[8], `TimeCreated` string[11], and "IPTC time values include a timezone offset".
- **Four samples carry Photoshop's IPTC digest,** resource 0x0425, which matches an MD5 of their IPTC block (ExifTool's `CurrentIPTCDigest`).
- **Sony's RX10 JPEG holds a Multi-Picture segment** after the segments edited, whose second image's place is counted from that segment.
- **Microsoft's `ReplaceFileW`** ([its page](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-replacefilew), read 2026-12-04) keeps the replaced file's creation time, short name, object ID, access lists, encryption, compression and named streams; the three files must be on one volume; with a backup name, each failure leaves the files under names it lists.
- **Apple's `copyfile(3)`:** `COPYFILE_METADATA` copies the POSIX information, access lists and extended attributes; the creation date isn't named. **Rust's `FileTimesExt::set_created`** is on Apple and Windows (doc.rust-lang.org, read 2026-12-04). Both functions are in `libc` 0.2.191 and `windows` 0.62.2, already the library's.

PhotoMatch's owner picked, on 2026-12-04: every copy of the time moved, the zone added where it's missing, the system's own way of replacing a file, undo in the session from a journal, and a RAW file's JPEG moved with it.

## Decision

**`edit::shift_jpeg_time` moves a JPEG's capture time in every copy it holds: EXIF's `DateTimeOriginal` and `DateTimeDigitized`, XMP's `exif:DateTimeOriginal`, `exif:DateTimeDigitized`, `xmp:CreateDate` and `photoshop:DateCreated`, and IPTC's two date and time pairs; each from its own value, keeping its own form. A zone given goes into `OffsetTimeOriginal` and `OffsetTimeDigitized`, added where missing, into the XMP times and IPTC's times.**

- **EXIF, edited where it lies:** a value that fits its room is written there; one that doesn't, at the block's end on a word boundary. A directory gaining an entry is written whole at the end, in order, and what pointed to it points there. A block past 65,527 bytes isn't written.
- **XMP,** through `xmp_text`, kept to its size by its padding where it can.
- **IPTC,** its datasets rewritten in Photoshop's resource 0x0404, the others kept; the digest made again with our own MD5 (RFC 1321) when it matched.
- **A segment after a Multi-Picture one that would change size** isn't written, with the reason.
- **The checks,** on the new file beside the photo, before it replaces it: it reads back as written; its image data and every segment not edited are the same byte for byte; read again by `metadata::read`, every detail but the times is the same and the times read as written; it opens and makes its thumbnail.
- **The new file put in place:** written under a hidden name keeping its extension, then on a Mac `copyfile` with `COPYFILE_METADATA`, the creation date set, and `rename`; on Windows `ReplaceFileW` with a backup name. A locked or read-only file is refused. The modification date is now's.
- **The journal:** for each write, the file's head, everything before its image data, before and after, its size and BLAKE3 hash on each side; undo puts the old head back only if the file is as written, which gives it back byte for byte; redo the other way. Kept 30 days.
- **`Problem::NotEdited`,** a new kind, for a file left as it was.

## Alternatives considered

| Option | Why we didn't choose it |
|---|---|
| EXIF alone | Five of eight samples would keep a second, old time, which apps reading XMP or IPTC first would show |
| The zone only where the field is | It would do nothing for seven of eight samples |
| A plain `rename` on Windows | The access lists and named streams would be lost |
| The edited segments alone in the journal | Undo couldn't promise the file back byte for byte when it was laid out in a way that doesn't reassemble the same |
| The `md-5` crate for the digest | A new dependency for 60 lines, checked against the RFC's tests and the samples' own digests |

## Consequences

- **PhotoMatch moves a JPEG's time,** and next writes places, descriptions and removals on the same writer: the GPS directory and removal are already there for steps 6.7 and 6.10.
- **The journal costs about twice the photo's head per write:** 528 KB for the eight samples, 66 KB a photo on average.
- **Each write reads the file twice and makes a thumbnail:** 45 to 213 ms a photo on the planning Mac, the largest for a 9 MB JPEG.

## Assumptions to verify

- [x] Every sample JPEG written changes only its times, read by ExifTool 13.55, with no warning, its image data the same and undo byte for byte: `edit::tests`, 2026-12-04.
- [x] A file written on a Mac keeps its Finder tag and creation date: `edit::tests`, 2026-12-04.
- [ ] `ReplaceFileW` keeps a file's attributes on the owner's PC: built for Windows on the Mac, run in PhotoMatch's Windows test before 0.4.0.
- [ ] Lightroom Classic and Capture One read the moved times: PhotoMatch's plan step 5.3.

## Sources

- PhotoExif's record 0012; PhotoMatch's records 0086, 0088 and 0096; the owner, 2026-12-04, "go with your picks".
- The pages above, read 2026-12-04; RFC 1321.
- `cargo test`, 145 pass; `cargo run --release --example shift_jpeg -- <copies> 90 +05:30`: 8 of 8 written in 876 ms, the journal 528 KB.
