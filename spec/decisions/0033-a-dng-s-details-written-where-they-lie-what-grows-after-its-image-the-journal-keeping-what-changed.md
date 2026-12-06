# 0033. A DNG's details written where they lie, what grows after its image; the journal keeping what changed

- Status: Accepted
- Date: 2026-12-06

## Context

PhotoMatch's plan step 6.11, its record 0100: Shift Time, Set Place, the four texts and Remove Location write a DNG's file, as a JPEG's ([0029](0029-a-jpeg-s-details-written-into-the-file-edited-where-they-lie-checked-then-put-in-its-place-undone-from-a-journal.md) to [0032](0032-a-location-removed-whole-from-a-sidecar-or-a-jpeg-its-bytes-zeroed-put-back-as-written.md)); a DNG gets no sidecar (`sidecar.rs`). The JPEG writer edits an EXIF block where it lies, its XMP and IPTC in segments, and keeps a journal of the bytes before the image data, the head, the rest the same.

What was known on 2026-12-06:
- **A DNG is a TIFF,** its EXIF the whole file, its XMP in IFD0's tag 700, its IPTC in tag 33723; either byte order; MakerNoteSafety 0, the default, is unsafe to move; RawImageDigest and NewRawImageDigest cover the raw image data alone (Adobe's [DNG specification](https://paulbourke.net/dataformats/dng/dng_spec_1_6_0_0.pdf) 1.6.0.0). A directory may lie anywhere after the header, on a word boundary, after the image data too (TIFF 6.0, through [a mirror](https://verypdf.com/document/tiff6/pg_0013.htm)).
- **The 12 sample DNGs,** 10 to 87 MB, Leica, Ricoh, Apple, Google and DJI, walked by a script and read by ExifTool 13.55: the directories and values first, 3 to 163 KB, the image data after, nothing past it; maker notes in the Exif directory or IFD0's DNGPrivateData; XMP in three; IPTC in none. The Leica M10-R also has DateTimeOriginal in IFD0, as TIFF-EP has it.
- **The journal's head** can't hold a DNG's edit: a value appended at the file's end changes it after the image data, and a directory rewritten changes a pointer before it.

## Decision

**`edit::shift_time`, `set_position`, `set_text` and `remove_location` write a JPEG or a DNG, the same edits through one holder of a file's details. A DNG's EXIF editor works on the whole file: an entry changed in place, a value or directory that grows appended at the file's end on a word boundary, its old bytes zeroed; strips, tiles, SubIFDs, maker notes and DNGPrivateData never move. The journal keeps, for each write, the stretches the old and the new file share, and the bytes apart.**

- **`details::Details`:** a file's EXIF block, XMP text and IPTC datasets, taken from a JPEG's segments or a TIFF's IFD0, edited, put back. Its windows say where the old and new files line up, for the journal; its kept ranges, for a TIFF, are every strip and tile, the thumbnail's JPEG, the maker notes and DNGPrivateData, through IFD0's chain, its SubIFDs and the Exif directory.
- **A DNG's XMP** goes into tag 700, made where missing, written as the type it had, BYTE where made; **its IPTC** into 33723, only where present, a LONG one padded to four bytes.
- **A DNG's time** is shifted in the Exif directory and in IFD0 where it lies there too; the zone only where the Exif directory has the time.
- **The checks,** as for a JPEG, before the file is replaced: each kept range byte for byte at its place; every detail not asked the same, IFD0's XMLPacket and IPTC-NAA counted as asked when an XMP or IPTC detail changes; the file opening and making its thumbnail. The written file is compared with the bytes meant in 1 MB pieces, and its XMP read from it without a second copy, to hold the memory down.
- **The journal:** an entry's `shared` stretches, `{before, after, len}`, found by 4096-byte blocks equal within the windows; the bytes apart in its `.before` and `.after` files; undo and redo rebuild either side from the other. An entry from before, with only a head, is read as sharing all after it.
- **The functions renamed:** `shift_jpeg_time` → `shift_time`, `set_jpeg_position` → `set_position`, `set_jpeg_text` → `set_text`, `remove_jpeg_location` → `remove_location`; `edit::writes_into` says which files they take, JPEGs and DNGs.

## Alternatives considered

| Option | Why we didn't choose it |
|---|---|
| A DNG's metadata rewritten whole, its image moved after it | Moves the maker notes of 7 of the 12 sample DNGs, which don't say they're safe to move; PhotoMatch's record 0100, A2 |
| The journal's whole old file kept | 10 to 87 MB a write, where a DNG's edit changes a few kilobytes |
| A journal of byte ranges changed, given by the EXIF editor | Every edit would have to report each write; equal blocks are found the same way for every container |
| A DNG's edits into a sidecar | Lightroom ignores a sidecar beside a DNG; PhotoMatch's record 0088 |

## Consequences

- **PhotoMatch writes a DNG** with every 0.4.0 edit, and undoes it byte for byte.
- **A DNG grows** with an edit that needs room, by its directory and values: 58.5 KB over the 12 samples after ten edits; old bytes zeroed stay as holes.
- **Writing a DNG holds it about three times** in memory, the file read, its details' copy and the file written: 331 to 438 MB at the peak for a run over the 12 samples, the 87 MB Leica Q2 among them.
- **HEIC** comes next, as a third container behind the same holder.
- **Callers** take the new names; PhotoMatch's next rev renames its calls.

## Assumptions to verify

- [x] Every sample DNG takes each edit, keeps its image data and maker notes byte for byte, reads in ExifTool with no warning new, and undoes byte for byte: the tests, and ExifTool's `-validate` before and after, 2026-12-06, see the inventory.
- [x] A journal entry from before still undoes: a test, 2026-12-06.
- [x] macOS's reader, ImageIO, Preview's, opens every sample DNG once edited, its directories after its image data, its pixels the same and its details read as written: 2026-12-06, see the inventory.
- [ ] Lightroom Classic, Capture One, Apple's Photos, and Windows' Explorer read such a DNG: PhotoMatch's record 0100.

## Sources

- PhotoMatch's record 0100; the pages above, read 2026-12-06; the sample DNGs walked by a script and read by ExifTool 13.55 the same day.
