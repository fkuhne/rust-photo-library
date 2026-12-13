# 0043. A copy without details: the picture byte for byte, with only what shows it as it is

- Status: Accepted
- Date: 2026-12-12

## Context

PhotoMatch's plan step 6.10b, its record 0113: Save Copies Without Details…, copies for sharing with every detail removed, written into a folder the photographer chooses, the originals left as they are. Its record 0099 keeps the orientation, the colour profile and the image's structure, and the author and copyright where ticked. Its owner's picks of 2026-12-12: a RAW photo with no JPEG beside it left out; an HDR photo's gain map dropped, the copy the main image alone; JPEG and HEIC now, the other formats with their writers. The library writes a JPEG's and a HEIC's details already ([0029](0029-a-jpeg-s-details-written-into-the-file-edited-where-they-lie-checked-then-put-in-its-place-undone-from-a-journal.md), [0034](0034-a-heic-s-exif-and-xmp-items-written-where-they-lie-or-at-its-end-made-where-missing.md)), and the author and copyright as Set Author and Set Copyright do ([0031](0031-a-title-caption-author-or-copyright-written-into-every-copy-a-file-holds-iptc-only-where-present.md)).

Read on 2026-12-12:
- [ExifTool's FAQ, 32](https://exiftool.org/faq.html): every detail removed but the colour, `exiftool -all= --icc_profile:all -tagsfromfile @ -colorspacetags`; its `-colorspacetags` shortcut, EXIF's ColorSpace and Gamma and Interop's InteropIndex, kept as many camera JPEGs say sRGB or Adobe RGB only there.
- [The ExifTool forum](https://exiftool.org/forum/index.php?msg=71523): a Multi-Picture file's other images, removed only with `-mpf:all= -trailer:all=`; `-all=` removes every application segment but Adobe's APP14, and trailers.
- [Google's Ultra HDR format](https://developer.android.com/media/platform/hdr-image-format): the gain map an additional image of the Multi-Picture segment; without valid metadata, "the SDR image should be displayed".
- ITU T.81, B.2: a JPEG's marker segments, its scans' entropy-coded data with stuffed zeros and restarts, and its end-of-image marker (from memory, unchecked against the text; checked on the samples below).

## Decision

**`edit::save_without_details` writes a copy of a JPEG or a HEIC with its picture byte for byte, and only what shows it as it is: its orientation, its colour profile and its colour space; the author and copyright where `Kept` gives them. The copy is checked before it's written, read back, and its details read again.**

- **A JPEG keeps:** its image's own segments (tables, frame, restarts), its ICC profile and Adobe's colour transform, JFIF's segment without a thumbnail, and its first image to its end-of-image marker (`jpeg::image_end`). A new EXIF block holds the orientation, but the default, the colour space, its gamma and Interop's index where the original has them; with them, the tags EXIF requires that ExifTool's `-validate` names, EXIF's version, the components' order, the image's size from its frame and where chroma lies.
- **A JPEG loses:** every other EXIF tag, the maker notes and the thumbnail with them; XMP; IPTC with Photoshop's resources and their thumbnail; comments; the other application segments; a Multi-Picture file's other images, a gain map among them; and whatever lies after the first image, a phone's motion photo among them.
- **A HEIC keeps** its primary image and the items it's made of, a grid's tiles by "dimg", each byte for byte, and every item property, the colour profile and the rotation with them (`heif::bare`). It loses its Exif and XMP items, its thumbnail, its auxiliary images, a gain map and a depth map among them, their groups, and every box but "ftyp", "meta"'s "hdlr", "dinf", "pitm", "iinf", "iref", "iprp", "iloc" and "idat", and one "mdat". The file is written anew, each item in one extent.
- **The author and copyright,** where given, written as `set_text` writes them on the copy, EXIF's Artist and Copyright and XMP's `dc:creator` and `dc:rights`; `set_text`'s work now `put_text`, on details in memory.
- **The checks:** the picture the original's, a JPEG's image segments and first image, a HEIC's items and properties (`heif::Image`); a JPEG holding no other segment; then, once written to a file that mustn't exist yet, the bytes read back and every detail `metadata::read` finds one a copy may hold. A copy failing a check is removed. `copies_without_details` says which files can be copied, by name.

## Alternatives considered

| Option | Why we didn't choose it |
|---|---|
| ExifTool's `-all=` run by the app | A Perl program shipped with each app; the library reads and writes these structures already |
| The old file's EXIF block kept, every tag but those removed | Its bytes would keep what was removed, unless zeroed, and maker notes' offsets would keep it from shrinking; a new block is small and holds nothing else |
| The gain map kept, its metadata alone | The owner's pick B: no sample has one to check it on |
| A HEIC's items dropped from its item list where they lie | Their data would stay in the file, or be zeroed, and the file keep their room |
| A JPEG cut short refused | It's copied whole: there's nothing after its image data |

## Consequences

- **PhotoMatch** saves its copies through the library, in a new `rev`.
- **An example,** `bare_copies`, copies every JPEG and HEIC under folders, timed, for ExifTool to look at.
- **The colour profile is kept as it is,** so its own fields stay: its maker, "Apple Computer Inc." in an iPhone's Display P3, and its date, the profile's.
- **A HEIC's orphan properties stay:** a gain map's or a thumbnail's codec configuration and size, in "ipco", with no item using them; they say nothing of the photo.

## Assumptions to verify

- [x] Every sample JPEG and HEIC copies with its image data the same: 12 of 13, ExifTool 13.55's SHA-256 of each copy's image data (`ImageDataHash`) the original's; the 13th, `Truncated.jpg`, refused, its segment reaching past its end; ExifTool finding no EXIF, XMP, IPTC, maker notes or GPS but what's kept, and every copy valid by `-validate` but one, whose original lacks a colour space too, on the planning Mac, 2026-12-12 (the inventory, "A copy without details, 2026-12-12").
- [ ] A photo with a gain map, an iPhone's HEIC and an Android phone's Ultra HDR JPEG, copied as the main image alone: none among the samples.

## Sources

- PhotoMatch's records 0099 and 0113, and its owner's picks of 2026-12-12.
- The pages listed under Context, read on 2026-12-12.
- `src/edit/bare.rs`, `src/edit/heif.rs` (`bare`, `Image`), `src/edit/jpeg.rs` (`image_end`) and `examples/bare_copies.rs`.
