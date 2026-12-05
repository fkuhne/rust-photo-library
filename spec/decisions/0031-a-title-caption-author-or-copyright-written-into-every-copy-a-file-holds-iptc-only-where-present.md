# 0031. A title, caption, author or copyright written into every copy a file holds, IPTC only where present

- Status: Accepted
- Date: 2026-12-05

## Context

PhotoMatch's plan step 6.8, its record 0098: the photographer writes a photo's title, caption, author or copyright in its Metadata section. A RAW file's go into its sidecar, a JPEG's into the file ([0029](0029-a-jpeg-s-details-written-into-the-file-edited-where-they-lie-checked-then-put-in-its-place-undone-from-a-journal.md)); the sidecar is edited as text ([0027](0027-xmp-sidecars-edited-as-text-and-a-sidecar-s-time-and-description-read.md)), and read by `sidecar::described`.

What was known on 2026-12-05:
- **Each text has several copies.** [ExifTool's MWG tags](https://exiftool.org/TagNames/MWG.html) (revised 2025-09-22), after the Metadata Working Group's guidelines: the caption is EXIF's ImageDescription, IPTC's Caption-Abstract and XMP's dc:description; the author Artist, By-line and dc:creator; the copyright Copyright, CopyrightNotice and dc:rights. "IPTC information is written only if the original file contained IPTC"; EXIF's "ASCII" strings as UTF-8; several creators in Artist with "; " between them. The [IPTC Photo Metadata Standard 2025.1](https://www.iptc.org/std/photometadata/specification/IPTC-PhotoMetadata-2025.1.html) adds the title, dc:title and IIM 2:05, and IIM's most bytes: 64 for the title, 2,000 for the caption, 32 for the author, 128 for the copyright. Windows reads its own XPTitle and XPAuthor before XMP ([Microsoft's photo metadata policies](https://learn.microsoft.com/en-us/windows/win32/wic/-wic-photoprop-system-title)); EXIF 3.0 has an ImageTitle.
- **IPTC's text** is UTF-8 where dataset 1:90 says ESC % G; otherwise, ExifTool takes it for Latin-1 ([FAQ 10](https://exiftool.org/faq.html)), and nothing says which encoding it is.
- **The samples,** read by ExifTool 13.55: Sony's α7 III JPEGs hold the author and copyright in EXIF, IPTC (UTF-8) and XMP; the RX10's caption is Korean in EXIF and XMP, and in IPTC in another encoding with no 1:90; Fujifilm's IPTC is UTF-8 with no text; six JPEGs have no IPTC, three no XMP.
- **`xmp_text::Packet::get`** reads simple values only; Dublin Core's are lists and texts in their languages.

## Decision

**`edit::set_jpeg_text` writes one of `texts::Text`, title, caption, author or copyright, into every copy of it a JPEG holds, and its main copies where it holds none; `sidecar::write_text_fields` writes it into a sidecar, read for undo by `text_fields`. A blank value removes every copy.**

- **XMP:** Dublin Core's property always, the author as a one-name `rdf:Seq`, the others as `rdf:Alt` in `x-default`; a JPEG with no XMP gets a packet in its wrapper, with 2 KB of room, after its JFIF and EXIF segments. XMP's TIFF copies, `tiff:ImageDescription`, `tiff:Artist` and `tiff:Copyright`, only where the packet has them, in their own form.
- **EXIF, in a JPEG:** ImageDescription, Artist and Copyright in the first directory, as UTF-8, the block made where there's none, as for a position; EXIF 3.0's ImageTitle and Windows' XPTitle and XPAuthor, in UCS-2, only where the file has them.
- **IPTC, in a JPEG, only where the file has an IPTC block:** the dataset put once, its repeats removed, in its place by record and number, cut to IIM's bytes at a character's end and trimmed. In UTF-8 where 1:90 says so; where it doesn't, an ASCII value as it is; a value that isn't ASCII marks the block UTF-8, with 1:00 where it has none, as ExifTool does, if every other text in record 2 is ASCII; else the field's old copy is removed, as the new one can't be written beside text in an encoding nothing names. The digest made again where it matched.
- **Nothing written** where the file holds the value already everywhere: `None`, and no ticket.
- **`Packet::value`** reads a property's value whole: text, an `rdf:Alt`'s default language, an `rdf:Seq`'s or `rdf:Bag`'s items. The writer's checks compare XMP through it; a sidecar's properties already as given are left as written, their other languages kept. XML's character references are read, and a new line is written as `&#xA;`.

## Alternatives considered

| Option | Why we didn't choose it |
|---|---|
| XMP only | The other copies keep the old value, and readers that look there first, Windows among them, show it |
| IPTC made where missing | A legacy block in files that never had one, the author cut at 32 bytes; ExifTool's MWG mode doesn't make one |
| Windows' and EXIF 3.0's copies made too | Fields few files hold; XMP covers Windows where they're absent |
| IPTC in another encoding converted to UTF-8 | Its encoding is a guess; a wrong guess garbles every other text in it |
| Several authors, split on ";" | PhotoMatch's record 0098: one name, as typed |

## Consequences

- **A photographer's texts reach every app,** whichever copy it reads, and none is left disagreeing.
- **A file's other languages of an edited text** are replaced with it; a sidecar's other texts keep theirs.
- **The EXIF block made** for a text lacks the directories' tags EXIF names as required for a JPEG, as for a position; ExifTool's `-validate` reports the same warnings it did before.

## Assumptions to verify

- [x] Every sample JPEG takes each text, changes only its copies, as ExifTool reads it, gains no warning, and undoes byte for byte: `every_sample_jpeg_takes_each_text_changes_only_its_copies_and_undoes_byte_for_byte`, 36 writes, and ExifTool's `-validate` on the nine copies after all four, no warning new, Sony's two odd offsets gone.
- [ ] Lightroom Classic, Capture One and Windows' Explorer show the texts written: PhotoMatch's records 0098 and 0097, before its 0.4.0.

## Sources

- The pages above, read 2026-12-05; the samples read by ExifTool 13.55 the same day.
- `examples/set_text.rs`, on copies of the nine sample JPEGs: [`docs/inventory.md`](../../docs/inventory.md#texts-written-2026-12-05).
