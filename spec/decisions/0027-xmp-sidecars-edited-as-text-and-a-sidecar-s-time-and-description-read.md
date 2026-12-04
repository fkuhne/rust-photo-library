# 0027. XMP sidecars edited as text, and a sidecar's time and description read

- Status: Accepted
- Date: 2026-12-04

## Context

PhotoMatch's plan step 6.4, its records 0086 to 0093: a RAW file's metadata edits go into its sidecar, so a sidecar must keep everything it holds, and an app must read a sidecar's capture time and description over the file's own.

What was known on 2026-12-04:
- **`sidecar::write` rewrote the sidecar through Adobe's XMP Toolkit,** which merges the aliases it knows as it parses: a sidecar rewritten as a rating does lost `exif:DateTimeDigitized`, `tiff:DateTime`, `tiff:Artist` and `tiff:Copyright`, and an alias's value where it differed from the one it aliases (PhotoMatch's `docs/photo-browser.md`, 2026-12-03). How to turn that merging off wasn't found in Adobe's references.
- **quick-xml 0.42.0,** MIT, is already built in the apps, through Tauri's `plist`.
- **Where a capture time lives in XMP:** the Metadata Working Group pairs EXIF's DateTimeOriginal with `photoshop:DateCreated`; CIPA's DC-010 is said to use `exif:DateTimeOriginal` (both through ExifTool's and Exiv2's pages, unchecked at the source). Positions are `exif:GPSLatitude` and `exif:GPSLongitude` (Adobe's EXIF namespace), read here already.

Laid out to PhotoMatch's owner the same day: XMP as text, or the toolkit kept and the loss accepted; and where a sidecar's values win. The owner: "go with your picks".

## Decision

**`xmp_text::Packet` edits an XMP packet as text: a property is found wherever RDF puts it, as an attribute or an element of an `rdf:Description`, by its namespace's URI, and only its bytes change; a namespace is declared where the packet lacks it, its prefix made unique. `sidecar::write` writes through it, the toolkit kept for reading and for refusing a damaged sidecar. `sidecar::described` reads a sidecar's capture time and time zone, from `exif:DateTimeOriginal`, else `photoshop:DateCreated` with a time, and its title, caption, author and copyright from Dublin Core.**

- **Values:** a simple one as an attribute, as Lightroom writes them; lists as `rdf:Bag` or `rdf:Seq`; a text in its default language as `rdf:Alt`. An empty list removes the property.
- **A new sidecar** starts from an empty packet, its tool named `photo-library`.

## Alternatives considered

| Option | Why we didn't choose it |
|---|---|
| The toolkit kept, the loss accepted | A differing alias's value lost from sidecars other apps wrote; and the same writer will edit the XMP inside photo files, where a loss is less acceptable |
| The toolkit kept, aliases put back after | Fragile: the toolkit writes the packet anew, and which aliases it merged would be guessed from the text |
| `exif:DateTimeOriginal` alone | Apps that follow the Metadata Working Group write `photoshop:DateCreated` |

## Consequences

- **A sidecar keeps every byte PhotoMatch doesn't change:** the test of PhotoMatch's notes, rewritten as a rating does, keeps the four alias names and their values.
- **The editor serves the files' own XMP** at PhotoMatch's step 6.6.
- **quick-xml joins the library's dependencies.**

## Assumptions to verify

- [ ] Lightroom Classic and Capture One read a sidecar this writer made as they read one the toolkit made: PhotoMatch's plan step 5.3.
- [ ] The Metadata Working Group's and CIPA's pages say what ExifTool's and Exiv2's quote: unread at the source.

## Sources

- PhotoMatch's records 0086 to 0093, its `docs/photo-browser.md` and `docs/metadata.md`; ExifTool's MWG tags page; Exiv2's issue 864; Adobe's EXIF namespace page, read 2026-12-04.
