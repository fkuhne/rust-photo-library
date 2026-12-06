# 0032. A location removed whole from a sidecar or a JPEG, its bytes zeroed; put back as written

- Status: Accepted
- Date: 2026-12-05

## Context

PhotoMatch's plan step 6.10, its record 0099: the photographer removes where photos were taken, the position and the place's name, from a RAW file's sidecar and the JPEG shot with it, and from a JPEG's file. The JPEG writer edits EXIF where it lies, XMP and sidecars as text, and IPTC with its digest ([0029](0029-a-jpeg-s-details-written-into-the-file-edited-where-they-lie-checked-then-put-in-its-place-undone-from-a-journal.md), [0027](0027-xmp-sidecars-edited-as-text-and-a-sidecar-s-time-and-description-read.md)).

What was known on 2026-12-05:
- **Where a location lies:** ExifTool 13.55's tag tables (`exiftool -listx`) class in their family-2 group "Location" the 30 tags of EXIF's GPS directory, XMP's 26 `exif:GPS…` properties, `photoshop:City`, `State` and `Country`, `Iptc4xmpCore:Location` and `CountryCode`, `Iptc4xmpExt:LocationCreated` and `LocationShown`, IPTC's 2:26, 2:27, 2:90, 2:92, 2:95, 2:100 and 2:101, and DJI's own XMP; GPS's date and time stamps are classed "Time". [ExifTool's geotagging page](https://exiftool.org/geotag.html) (revised 2026-11-17) removes every GPS tag with `-gps:all=`. Maker notes "may be edited but not created or deleted individually" ([ExifTool's documentation](https://exiftool.org/exiftool_pod.html), read through a summary).
- **The EXIF editor left bytes behind:** a value moved to the block's end, an entry removed, a directory written again left their old bytes in the block, unreferenced. Didier Stevens found the same in Windows' Explorer, which removed the entries and left their text ([his blog](https://blog.didierstevens.com/2022/02/08/windows-explorer-improper-exif-data-removal/), 2022-02-08, through search results).
- **Undo for a sidecar** kept each field's value ([0030](0030-a-position-set-in-a-sidecar-or-a-jpeg-its-altitude-removed-towns-found-by-name-and-positions-read-as-pasted.md), [0031](0031-a-title-caption-author-or-copyright-written-into-every-copy-a-file-holds-iptc-only-where-present.md)); IPTC's Extension's locations are structures, which `Packet::value` doesn't read.
- **Adobe's XMP Toolkit** refuses a packet with no property, "x:xmpmeta element not found", as a JPEG's is left once its last location property goes; ExifTool reads it.

## Decision

**`edit::remove_jpeg_location` takes a JPEG's whole location out: EXIF's GPS directory, as ExifTool's `-gps:all=`, every value of it zeroed where it lay; XMP's GPS fields, the place's name and DJI's position; IPTC's place names, where the file has IPTC. `sidecar::location_fields` and `write_location_fields` take the same XMP properties out of a sidecar, each kept as written, structures too, and put them back for undo. Nothing removed or replaced stays in an EXIF block's bytes.**

- **The list** of location fields is `location`, from ExifTool's tables, with its sources.
- **A JPEG with no location,** or a GPS directory holding only its version, is left as it is: `None`.
- **The EXIF editor** (all edits, not this one alone): a directory losing an entry shrinks where it lies; a removed value, a value's old room when it moves to the end, and a directory's old place when it's written again are zeroed.
- **`xmp_text::Packet::raws` and `put_raw`:** a property's text as written, an attribute or an element, with its description's place; put back where its prefix is still bound, else refused, the packet as it was.
- **The reader** reads a packet with no property left as empty, as the sidecars are, its toolkit still listed; and names IPTC's 2:26 and 2:27, ContentLocationCode and ContentLocationName, as ExifTool does.
- **Maker notes stay:** a camera's own city, as Canon's TimeZoneCity, isn't removed.

## Alternatives considered

| Option | Why we didn't choose it |
|---|---|
| The GPS entries removed, the directory kept empty | A pointer to nothing; ExifTool's `-gps:all=` leaves no directory |
| Removed values left unreferenced, as before | The old position stays in the file's bytes, for anyone who looks |
| A sidecar's undo by its whole text | A rating written since would make undo refuse, or be lost |
| A sidecar's undo by each property's value | IPTC's Extension's structures can't be read as one value |
| The XMP segment dropped once empty | Its toolkit's name, a detail not asked, would go with it |

## Consequences

- **PhotoMatch removes a location** from RAW files' sidecars, their JPEGs and JPEGs, and undoes it.
- **Every edit's EXIF block** keeps no old bytes: steps 2.24 to 2.26's writes, run again, leave none.
- **An empty packet** reads as empty, not damaged, in the reader too.
- **DNG and HEIC** take the same list at their writers' steps.

## Assumptions to verify

- [x] Every sample JPEG, given a location in every form by ExifTool, has it removed, ExifTool reading none and every other tag the same, the old values nowhere in its bytes, the image data the same, undone byte for byte: the tests, 2026-12-05.
- [x] No ExifTool `-validate` warning new: the nine sample JPEGs, 2026-12-05, see the inventory.

## Sources

- PhotoMatch's record 0099; the pages above, read 2026-12-05; ExifTool 13.55's tables and the samples read by it the same day.
