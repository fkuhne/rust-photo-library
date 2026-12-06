# 0034. A HEIC's Exif and XMP items written where they lie, or at its end; made where missing

- Status: Accepted
- Date: 2026-12-06

## Context

PhotoMatch's plan step 6.11, its record 0100: Shift Time, Set Place, the four texts and Remove Location write a HEIC's file, as a JPEG's and a DNG's ([0029](0029-a-jpeg-s-details-written-into-the-file-edited-where-they-lie-checked-then-put-in-its-place-undone-from-a-journal.md), [0033](0033-a-dng-s-details-written-where-they-lie-what-grows-after-its-image-the-journal-keeping-what-changed.md)). The owner picked B2 there: a HEIC's existing items repointed, and items made where missing.

What was known on 2026-12-06:
- **HEIF's items:** an "Exif" item, its data four bytes giving the TIFF header's offset then the header, and the XMP packet as a "mime" item of "application/rdf+xml", found through "meta"'s "iinf" and "iloc"; "iloc" versions 0 to 2, its offsets 0, 4 or 8 bytes, construction method 0 from the file and 1 from "idat" (libheif's `box.cc`, master, read for PhotoMatch's record 0100; the standard, ISO/IEC 23008-12, unread: paid). The library's reader already found them so (`metadata/containers.rs`).
- **The 2 sample HEICs,** made by macOS's `sips`: "ftyp", "meta", then one "mdat" ending the file; the Exif item and the XMP item at its start, before the image's 45 or 48 tiles; the grid in "idat"; "iloc" version 1, offsets and lengths 4 bytes; the XMP packet padded. ExifTool 13.55, asked to remove a HEIC's XMP or Exif, leaves the item with an empty extent, length 0. `sips`, from a JPEG with no details, makes a HEIC with neither item.
- **ExifTool's known problems** with HEIC (its main page, read for record 0100): an HDR gain map lost in Apple's Preview after XMP was added, fixed in 13.09 by the order of the item infos.
- **ImageIO kept each decoded image** until the thread's autorelease pool emptied: the check's decode of a 12-megapixel HEIC, 4,096 pixels long, added about 95 MB each time on a thread without its own pool, up to about 620 MB, against 243 to 288 MB with a pool emptied after each (a loop of ten decodes, the planning Mac). Apple's [Using Autorelease Pool Blocks](https://developer.apple.com/library/ios/documentation/Cocoa/Conceptual/MemoryMgmt/Articles/mmAutoreleasePools.html) asks a thread one starts to make its own pool; [Apple's forums](https://developer.apple.com/forums/thread/716261) say a thread's own pool empties only when it ends (both read 2026-12-06, through search results).

## Decision

**`edit::shift_time`, `set_position`, `set_text` and `remove_location` write a HEIC through `edit::heif`: an item's new data written where it lay when it fits, its length set and what's left zeroed; else added at the file's end, inside its last "mdat" where that ends the file, or a new "mdat", the item's "iloc" entry pointed at it and its old bytes zeroed. A missing Exif or XMP item, or one ExifTool emptied, is made: an "infe", an "iloc" entry and a "cdsc" reference to the primary image, "meta" growing and every offset into the file past it moved by its growth. macOS's decoder runs within an autorelease pool of its own.**

- **Which items,** amended on 2026-12-06 once an iPhone's photos were tried, which the first rule refused as having two XMP packets: the Exif and XMP items whose "cdsc" reference names the primary image; else the one item of its kind naming nothing, as a file without references has; else none, and one is made. An item describing another image, such as an iPhone's gain map's or depth map's XMP, is left with the image's data, byte for byte, as ExifTool writes the main image's packet of such a file (its forum, PhotoMatch's record 0100).
- **What's left alone, with why:** two Exif items or two XMP packets that could each be the photo's, a compressed packet, an item in several extents, in another file, made of others, or protected, a box of 64-bit size within "meta", and an image sequence's "moov", whose offsets wouldn't move, where "meta" must grow.
- **"iloc" written again** from what was read, and refused unless that gives back its bytes, so that every entry not written stays as it was; the item infos kept in their order, the new one last.
- **No IPTC:** HEIF holds none; a text goes into EXIF and XMP.
- **The checks,** as for a DNG: every other item's data byte for byte where it now lies, `kept` as (start in old, start in new, length); every detail not asked the same, read again; the file opening and making its thumbnail, but where Windows can't decode a HEIC without its extension and couldn't before the write either.
- **The journal** keeps the stretches shared within two windows, before "meta" and after it, moved by its growth.
- **The decoder's pool:** `os_image::decode` on macOS pushes a pool and pops it once the image is copied out, for the app's thumbnails too.

## Alternatives considered

| Option | Why we didn't choose it |
|---|---|
| Always a new "mdat" at the end, as PhotoMatch's record 0100 had it | A reader must take a second "mdat"; extending the last one, as the samples end with it, needs none |
| Every write at the end, never in place | The file grows with each edit, where the XMP packet's padding holds most |
| An emptied item, length 0, refused | ExifTool leaves one whenever it removes a HEIC's XMP or Exif; it would refuse what a photographer cleaned |
| "meta" rebuilt whole, its boxes in a new order | Changes what nobody asked, the order Apple's Preview reads its item infos by among it |
| The check's decode left without a pool | About 95 MB held a HEIC until the thread ends, as the app's thumbnails' threads never do |

## Consequences

- **PhotoMatch writes a HEIC** with every 0.4.0 edit, and undoes it byte for byte.
- **A HEIC grows** only when an item outgrows its room: 33 KB over the nine HEICs of the tests after five edits.
- **The app's HEIC thumbnails** on a Mac no longer hold each decoded image until their thread ends.
- **Callers** take the same functions; `edit::writes_into` now takes `.heic` and `.heif`.

## Assumptions to verify

- [x] The two sample HEICs, six copies emptied by ExifTool and one with no item, take each edit, keep their image items byte for byte, read in ExifTool with no warning new, open in macOS's ImageIO with the same pixels, and undo byte for byte: the tests and the examples, 2026-12-06, see the inventory.
- [x] A HEIC from an iPhone, plain, Portrait, HDR and Live Photo, is written and opens in Photos and Preview, its gain map and depth kept: PhotoMatch's record 0100. On 2026-12-06, four from an iPhone 14 Pro, each with an HDR gain map, one a Portrait with its depth map, one a Live Photo: two refused at first, as above; once amended, each takes every edit and undoes byte for byte, ExifTool's `-validate` OK before and after, and macOS's ImageIO, Preview's reader, reads the photo's pixels, its gain map and its depth map byte for byte the same, the Live Photo's `ContentIdentifier` kept (see the inventory). Then a Portrait and a Live Photo sent whole, by AirDrop with All Photos Data: PhotoMatch's owner imported each into Photos on the Mac unchanged, with a title, and with every edit, the time among them; each kept its depth to edit and its video to play (the inventory, "An iPhone's Portrait and Live Photo in Photos, 2026-12-06").
- [ ] Windows' decoder, with its HEIF and HEVC extensions, opens a HEIC written so: PhotoMatch's Windows test.

## Sources

- PhotoMatch's record 0100; the pages above, read 2026-12-06; the samples walked by a script and read by ExifTool 13.55 the same day.
- ExifTool's forum, an iPhone HEIC with two XMP packets, ExifTool writing the main image's (<https://exiftool.org/forum/index.php?msg=88767>), as PhotoMatch's record 0100 cites it; four iPhone 14 Pro photos, read by ExifTool 13.55 with `-v3`, 2026-12-06.
