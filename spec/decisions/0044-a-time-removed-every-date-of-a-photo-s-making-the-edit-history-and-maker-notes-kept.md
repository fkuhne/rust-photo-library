# 0044. A time removed: every date of a photo's making, the edit history and maker notes kept

- Status: Accepted
- Date: 2026-12-14

## Context

This is for PhotoMatch's plan step 6.8d, its record 0116: Remove Time, from its owner on 2026-12-14, who found no way to take a time out of a photo. `edit::set_time` ([0040](0040-a-capture-time-set-the-time-taken-in-every-copy-the-time-digitized-only-where-missing.md)) writes a time, and `edit::remove_location` ([0032](0032-a-location-removed-whole-from-a-sidecar-or-a-jpeg-its-bytes-zeroed-put-back-as-written.md)) takes out a place. Nothing takes out a time.

What was known on 2026-12-14:

- **The samples, read by ExifTool 13.55,** hold the dates of their making in these places:
  - EXIF: IFD0's ModifyDate (the reader's DateTime), and IFD0's DateTimeOriginal in a Leica M10-R's DNG; the Exif directory's DateTimeOriginal and CreateDate (the reader's DateTimeDigitized), with OffsetTime, OffsetTimeOriginal, OffsetTimeDigitized, SubSecTime, SubSecTimeOriginal and SubSecTimeDigitized; IFD1's ModifyDate in a Sony DSC-RX10's JPEG;
  - GPS: GPSDateStamp and GPSTimeStamp;
  - IPTC: DateCreated and TimeCreated, DigitalCreationDate and DigitalCreationTime;
  - XMP: `xmp:CreateDate`, `xmp:ModifyDate` and `xmp:MetadataDate`, `exif:DateTimeOriginal`, `exif:DateTimeDigitized` and `photoshop:DateCreated`.
- **They also hold other dates:** `xmpMM:History`'s times, the ICC profile's ProfileDateTime, and Sony's and Pentax's maker notes.
- **ExifTool's AllDates** stands for DateTimeOriginal, CreateDate and ModifyDate (`Shortcuts.pm`).
- **The EXIF block edits** IFD0, the Exif, GPS and Interop directories. A value it removes is zeroed where it lay ([0032](0032-a-location-removed-whole-from-a-sidecar-or-a-jpeg-its-bytes-zeroed-put-back-as-written.md)).

## Decision

**`edit::remove_time(photo, journal)` takes every date of a photo's making out of a JPEG, a DNG or a HEIC.** These are PhotoMatch's owner's picks of 2026-12-14.

- **EXIF:** the time modified, taken and digitized, with their zones and fractions of a second, from IFD0, the Exif directory and IFD1. IFD1, the thumbnail's directory, is read and edited only for this; nothing is ever written into it.
- **GPS:** the date and time stamps go. The position stays.
- **XMP:** `exif:DateTimeOriginal`, `exif:DateTimeDigitized` and `exif:GPSTimeStamp`, `xmp:CreateDate`, `xmp:ModifyDate` and `xmp:MetadataDate`, `photoshop:DateCreated`, and `tiff:DateTime`, TIFF's copy of the time modified.
- **IPTC:** the date and time created, and the digital creation date and time.
- **What stays:** the edit history, an ICC profile's date and the maker notes. The maker notes can't be edited one by one.
- **`None` where the file holds none of these dates;** nothing is written.
- **As every edit:** a value removed is zeroed where it lay. The file is checked before it replaces the photo, and the edit is undone and redone from the journal.
- **A RAW file's sidecar needs nothing new:** PhotoMatch writes its four time fields as `None` with `sidecar::write_time_fields`.

## Alternatives considered

| Option | Why we didn't choose it |
|---|---|
| The time taken alone | Readers would show the time modified or digitized in its place, as this library's reader falls back to IFD0's DateTime |
| Every date in the file | Maker notes can't be edited one by one, and a profile's date isn't the photo's; `save_without_details` ([0043](0043-a-copy-without-details-the-picture-byte-for-byte-with-only-what-shows-it-as-it-is.md)) does that on copies |
| GPS's whole directory | That's removing the location, which is its own edit |

## Consequences

- **A file loses its dates** in every form ExifTool reads, and their text in its bytes. The library reads no time from it.
- **A DNG reads no time** once removed, as LibRaw's timestamp comes from the same EXIF dates. The DNG loop checks that.
- **The EXIF block knows IFD1,** for this edit only.

## Assumptions to verify

- [x] Every sample JPEG, given a date in every form, has none left by ExifTool, nor the date's text in its bytes, every other tag the same, no warning new, undone and redone byte for byte: `every_sample_jpeg_s_time_is_removed_whole_and_undone_byte_for_byte`, 2026-12-14.
- [x] Every sample JPEG as its camera wrote it has none of these dates left, IFD1's among them: `every_sample_jpeg_s_own_dates_are_removed`, 2026-12-14.
- [x] Every sample DNG and HEIC has its time removed in the loops of every edit, the image data the same, and reads no time: the DNG and HEIC loops, 2026-12-14; and 21 sample copies with the example, only the dates kept left ([`docs/inventory.md`](../../docs/inventory.md#a-time-removed-2026-12-14)).

## Sources

- PhotoMatch's record 0116 and its owner's picks of 2026-12-14.
- ExifTool 13.55 on the samples, 2026-12-14, and its `Shortcuts.pm`.
- The reader's names, `src/metadata/tags.rs`; the image file's time, `src/image_file.rs`; a RAW file's, `src/raw.rs`.
