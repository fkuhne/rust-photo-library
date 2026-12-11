# 0040. A capture time set: the time taken in every copy, the time digitized only where missing

- Status: Accepted
- Date: 2026-12-11

## Context

PhotoMatch's plan step 6.8c, its record 0110: Set Time, from its owner on 2026-12-09, who found Shift Time skip a JPEG from Tumblr with no capture time. `edit::shift_time` ([0029](0029-a-jpeg-s-details-written-into-the-file-edited-where-they-lie-checked-then-put-in-its-place-undone-from-a-journal.md)) only moves times a file holds. `edit::set_position` already makes an EXIF block where a JPEG, a DNG or a HEIC has none (`Details::exif_made`, [0030](0030-a-position-set-in-a-sidecar-or-a-jpeg-its-altitude-removed-towns-found-by-name-and-positions-read-as-pasted.md)).

What was known on 2026-12-11:
- **The owner's Tumblr JPEGs:** 81 of 82 hold no EXIF and no XMP, only JFIF.
- **Read that day:**
  - [ExifTool's MWG tags](https://exiftool.org/TagNames/MWG.html): MWG's DateTimeOriginal, "when a photo was taken", is EXIF DateTimeOriginal, IPTC DateCreated and TimeCreated and XMP `photoshop:DateCreated`; its CreateDate, "when an image was digitized", is EXIF CreateDate, IPTC's digital creation date and time and `xmp:CreateDate`; "ExifTool always creates new records only in the standard location, but writes new tags to any EXIF/IPTC/XMP records that exist".
  - [ExifTool's EXIF tags](https://exiftool.org/TagNames/EXIF.html): 0x9011 OffsetTimeOriginal, "time zone for DateTimeOriginal".
  - Windows' [System.Photo.DateTaken](https://learn.microsoft.com/en-us/windows/win32/properties/props-system-photo-datetaken) is propID 36867, EXIF's DateTimeOriginal.

## Decision

**`edit::set_time(photo, at, zone, journal)` sets a JPEG's, a DNG's or a HEIC's capture time, whether or not it has one.** PhotoMatch's owner's picks of 2026-12-11.

- **The time taken, in every copy the file holds:**
  - EXIF's DateTimeOriginal, made where missing, with the EXIF block where the file has none;
  - IFD0's DateTimeOriginal, where a TIFF-EP file keeps one;
  - XMP's `exif:DateTimeOriginal` and `photoshop:DateCreated`, and IPTC's DateCreated and TimeCreated, where the file holds them;
  - EXIF's SubSecTimeOriginal removed, as the old time's fraction of a second.
- **The time digitized only where the file has none:** EXIF's CreateDate, made where neither EXIF nor XMP holds a time digitized. A scan keeps the day it was scanned.
- **A zone given,** `+05:30`, goes into OffsetTimeOriginal, OffsetTimeDigitized where the time digitized is made, and the XMP and IPTC times. Without one, a zone the file holds stays.
- **`at` is checked:** `YYYY-MM-DD HH:MM:SS`, a real day. A zone is `±HH:MM`.
- **`None` where the file has that time already;** nothing is written.
- **As every edit:** checked before it replaces the file, undone and redone from the journal.

## Alternatives considered

| Option | Why we didn't choose it |
|---|---|
| The time digitized always set | A scan would lose the day it was scanned |
| The time taken alone | A file with no time would get only one of the two |
| XMP and IPTC made where missing | ExifTool makes new records only in EXIF, the standard place; readers that find no XMP time read EXIF's |
| ExifVersion and EXIF's other "required" tags made with the block | Not asked; ExifTool's `-validate` gives the same warnings before and after |

## Consequences

- **A file with no EXIF gains a small one,** after its JFIF segment in a JPEG.
- **The sidecar side needs nothing new:** PhotoMatch writes a RAW file's time fields with `sidecar::write_time_fields`.
- **A RAW file's time is read from EXIF's DateTimeOriginal,** amended on 2026-12-11. LibRaw reads DateTimeOriginal and CreateDate into one timestamp, and CreateDate, read last, wins (`parse_exif`, in `src/metadata/exif_gps.cpp` of LibRaw 0.22.3, lines 199 to 201). So a DNG given a time read as its old one, its time digitized being kept, as PhotoMatch's self-check found on a Leica M10-R and a DJI drone's DNG. The glue that keeps SubSecTimeOriginal (record 0023) keeps DateTimeOriginal too; the details take it where it's a real time, LibRaw's timestamp otherwise. `DETAILS_VERSION` is 3, so that cached details are read again. A camera's own file holds one time in both, and reads as before: every sample, 73 files, the same.

## Assumptions to verify

- [x] Every sample JPEG, DNG and HEIC given a time changes only its times, as ExifTool reads them, with no warning new, and undoes byte for byte: `every_sample_jpeg_given_a_time_changes_only_its_times_and_undoes_byte_for_byte`, and the DNG and HEIC loops, 2026-12-11.
- [x] Every sample DNG given a time reads as that time, LibRaw's timestamp aside: the DNG loop, 2026-12-11; and 6 DNG copies by `set_time` then `shot_details` ([`docs/inventory.md`](../../docs/inventory.md#a-capture-time-set-2026-12-11)).
- [x] A JPEG with no EXIF gets its time taken and digitized: `a_jpeg_with_no_exif_gets_its_time_taken_and_digitized`, and the owner's 81 Tumblr JPEGs, copied, in 3,739 ms, `-validate`'s warnings the same before and after ([`docs/inventory.md`](../../docs/inventory.md#a-capture-time-set-2026-12-11)).

## Sources

- PhotoMatch's record 0110 and its owner's picks of 2026-12-11.
- The pages listed under Context, read on 2026-12-11.
