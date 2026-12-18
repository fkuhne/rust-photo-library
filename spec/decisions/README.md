# Decision records

This folder records every decision that shapes the project, one file per decision. Each record states:
- the context;
- what we chose;
- the alternatives, and why we rejected them;
- the consequences;
- the assumptions we still have to verify.

**Statuses**
- **Proposed**: planned, but not yet confirmed by the owner or proven by an implementation. The commit that implements it flips it to Accepted, amending it if the implementation taught us something.
- **Accepted**: in force.
- **Superseded**: replaced by a later record, which it links to. It's kept for history.

**Adding a record**
1. Copy [`decision-template.md`](decision-template.md) to the next free number, e.g. `0002-short-title.md`.
2. Fill it in and add a row to the table below.
3. Commit it on its own, before or together with the change it justifies.

Don't rewrite a record to change its decision. Write a new record and mark the old one superseded. Ticking assumptions and adding evidence is fine. Never renumber: commits and other records cite records by number.

| # | Decision | Status | Date |
|---|---|---|---|
| [0001](0001-work-from-a-spec-and-record-every-decision.md) | Work from a spec and record every decision | Accepted | 2026-11-20 |
| [0002](0002-one-rust-crate-in-its-own-repository-pinned-by-each-app.md) | One Rust crate in its own repository, pinned by each app | Accepted | 2026-11-20 |
| [0003](0003-private-now-written-so-it-can-be-opened.md) | Private now, written so it can be opened | Superseded by 0024 | 2026-11-20 |
| [0004](0004-photomatch-s-code-as-it-is-is-the-starting-point.md) | PhotoMatch's code, as it is, is the starting point | Accepted | 2026-11-20 |
| [0005](0005-a-workspace-of-three-packages-libraw-always-built-photomatch-s-modules.md) | A workspace of three packages, LibRaw always built, and PhotoMatch's modules as the API | Accepted | 2026-11-21 |
| [0006](0006-dependencies-as-default-requirements-the-lockfile-for-the-library-s-own-builds.md) | Dependencies as default requirements, at the apps' versions; the lockfile for the library's own builds | Accepted | 2026-11-21 |
| [0007](0007-one-folder-listing-from-both-apps-hidden-files-left-out.md) | One folder listing from both apps, hidden files and folders left out | Accepted | 2026-11-21 |
| [0008](0008-ratings-the-model-the-store-and-the-sidecars-move-whole.md) | Ratings: the model, the store and the sidecars move whole | Accepted | 2026-11-21 |
| [0009](0009-every-still-photo-raw-extension-libraw-reads-and-has-colours-for.md) | Every still photo's RAW extension LibRaw reads and has the colours for | Accepted | 2026-11-21 |
| [0010](0010-a-photo-s-position-and-its-place-named-offline-from-geonames.md) | A photo's position, and its place named offline from GeoNames | Accepted | 2026-11-21 |
| [0011](0011-the-photographer-s-tags-in-the-store-beside-the-rating.md) | The photographer's tags, in the store beside the rating | Accepted | 2026-11-21 |
| [0012](0012-tags-in-the-sidecars-as-lightroom-writes-keywords-both-ways.md) | Tags in the sidecars, as Lightroom writes keywords, both ways | Accepted | 2026-11-22 |
| [0013](0013-full-sizes-developed-without-libraw-s-brightening-where-the-camera-s-tones-are-matched.md) | Full sizes developed without LibRaw's brightening, where the camera's tones are matched | Accepted | 2026-11-23 |
| [0014](0014-clipping-marks-from-the-raw-data-at-the-size-of-the-image-shown.md) | Clipping marks from the RAW data, at the size of the image shown | Accepted | 2026-11-24 |
| [0015](0015-photos-moved-to-the-trash-with-their-companion-and-sidecar-and-put-back.md) | Photos moved to the Trash with their companion and sidecar, and put back | Accepted | 2026-11-24 |
| [0016](0016-photos-moved-or-copied-with-their-companion-and-sidecar-never-over-a-file-and-moved-back.md) | Photos moved or copied with their companion and sidecar, never over a file, and moved back | Accepted | 2026-11-24 |
| [0017](0017-photos-renamed-with-their-companion-and-sidecar-in-an-order-that-frees-each-name-never-over-a-file.md) | Photos renamed with their companion and sidecar, in an order that frees each name, never over a file | Accepted | 2026-11-24 |
| [0018](0018-focus-peaking-marks-from-the-raw-data-fine-detail-over-the-photo-s-own-noise.md) | Focus peaking marks from the RAW data: fine detail over the photo's own noise | Accepted; superseded in part by 0019 | 2026-11-26 |
| [0019](0019-focus-marks-only-where-sharp-detail-crosses-a-blur-of-motion-left-out.md) | Focus marks only where sharp detail crosses: a blur of motion left out | Accepted; superseded in part by 0020 | 2026-11-26 |
| [0020](0020-focus-marks-judged-around-each-spot-not-in-fixed-blocks.md) | Focus marks judged around each spot, not in fixed blocks | Accepted | 2026-11-26 |
| [0021](0021-the-camera-s-focus-point-from-its-maker-notes-and-whether-the-photo-is-in-focus-there.md) | The camera's focus point, from its maker notes, and whether the photo is in focus there | Accepted | 2026-11-26 |
| [0022](0022-canon-s-and-nikon-s-focus-points-from-their-af-blocks-nikon-s-named-points-by-the-focus-points-plugin-s-maps.md) | Canon's and Nikon's focus points, from their AF blocks; Nikon's named points by the Focus Points plugin's maps | Accepted | 2026-11-26 |
| [0023](0023-the-time-s-milliseconds-the-drive-mode-and-the-camera-s-serial-number-for-finding-bursts.md) | The time's milliseconds, the drive mode and the camera's serial number, for finding bursts | Accepted | 2026-11-27 |
| [0024](0024-open-now-under-mit-or-apache-2-0.md) | Open now, under MIT OR Apache-2.0 | Accepted | 2026-11-27 |
| [0025](0025-packages-left-out-of-a-folder-s-listing.md) | Packages left out of a folder's listing | Accepted | 2026-12-02 |
| [0026](0026-every-exif-xmp-and-iptc-detail-read-by-the-file-s-own-structure-from-photoexif.md) | Every EXIF, XMP and IPTC detail read by the file's own structure, from PhotoExif | Accepted | 2026-12-03 |
| [0027](0027-xmp-sidecars-edited-as-text-and-a-sidecar-s-time-and-description-read.md) | XMP sidecars edited as text, and a sidecar's time and description read | Accepted | 2026-12-04 |
| [0028](0028-a-sidecar-s-capture-time-shifted-into-every-time-field-and-put-back-as-it-was.md) | A sidecar's capture time shifted into every time field, and put back as it was | Accepted | 2026-12-04 |
| [0029](0029-a-jpeg-s-details-written-into-the-file-edited-where-they-lie-checked-then-put-in-its-place-undone-from-a-journal.md) | A JPEG's details written into the file, edited where they lie, checked, then put in its place, undone from a journal | Accepted | 2026-12-04 |
| [0030](0030-a-position-set-in-a-sidecar-or-a-jpeg-its-altitude-removed-towns-found-by-name-and-positions-read-as-pasted.md) | A position set in a sidecar or a JPEG, its altitude removed; towns found by name, and positions read as pasted | Accepted | 2026-12-05 |
| [0031](0031-a-title-caption-author-or-copyright-written-into-every-copy-a-file-holds-iptc-only-where-present.md) | A title, caption, author or copyright written into every copy a file holds, IPTC only where present | Accepted | 2026-12-05 |
| [0032](0032-a-location-removed-whole-from-a-sidecar-or-a-jpeg-its-bytes-zeroed-put-back-as-written.md) | A location removed whole from a sidecar or a JPEG, its bytes zeroed; put back as written | Accepted | 2026-12-05 |
| [0033](0033-a-dng-s-details-written-where-they-lie-what-grows-after-its-image-the-journal-keeping-what-changed.md) | A DNG's details written where they lie, what grows after its image; the journal keeping what changed | Accepted | 2026-12-06 |
| [0034](0034-a-heic-s-exif-and-xmp-items-written-where-they-lie-or-at-its-end-made-where-missing.md) | A HEIC's Exif and XMP items written where they lie, or at its end; made where missing | Accepted | 2026-12-06 |
| [0035](0035-panasonic-s-focus-point-read-from-its-maker-notes-in-the-rw2-s-embedded-jpeg-on-the-sensor-s-frame.md) | Panasonic's focus point, read from its maker notes in the RW2's embedded JPEG, on the sensor's frame | Accepted | 2026-12-06 |
| [0036](0036-manual-focus-read-from-each-maker-s-focus-mode-and-told-in-place-of-any-point-the-file-keeps.md) | Manual focus, read from each maker's focus mode, and told in place of any point the file keeps | Accepted | 2026-12-06 |
| [0037](0037-the-camera-s-details-written-in-every-place-each-lies-a-raw-file-s-in-its-sidecar.md) | The camera's details written in every place each lies, a RAW file's in its sidecar | Accepted | 2026-12-06 |
| [0038](0038-an-iphone-s-files-go-with-its-photo-found-by-apple-s-names-its-edited-render-shown-as-one-with-it.md) | An iPhone's files go with its photo, found by Apple's names; its edited render shown as one with it | Accepted | 2026-12-06 |
| [0039](0039-a-sidecar-says-the-digest-of-its-raw-file-s-embedded-xmp-as-lightroom-s-do.md) | A sidecar says the digest of its RAW file's embedded XMP, as Lightroom's do | Accepted | 2026-12-09 |
| [0040](0040-a-capture-time-set-the-time-taken-in-every-copy-the-time-digitized-only-where-missing.md) | A capture time set: the time taken in every copy, the time digitized only where missing | Accepted | 2026-12-11 |
| [0041](0041-a-capture-time-moved-by-seconds-its-amount-a-type-of-its-own.md) | A capture time moved by seconds, its amount a type of its own | Accepted | 2026-12-12 |
| [0042](0042-a-gps-track-read-from-gpx-and-a-position-found-on-it-by-exiftool-s-rule.md) | A GPS track read from GPX, and a position found on it by ExifTool's rule | Accepted | 2026-12-12 |
| [0043](0043-a-copy-without-details-the-picture-byte-for-byte-with-only-what-shows-it-as-it-is.md) | A copy without details: the picture byte for byte, with only what shows it as it is | Accepted | 2026-12-12 |
| [0044](0044-a-time-removed-every-date-of-a-photo-s-making-the-edit-history-and-maker-notes-kept.md) | A time removed: every date of a photo's making, the edit history and maker notes kept | Accepted | 2026-12-14 |
| [0045](0045-a-sidecar-for-every-photo-a-raw-file-s-named-by-its-stem-any-other-s-by-its-whole-name.md) | A sidecar for every photo: a RAW file's named by its stem, any other's by its whole name | Accepted | 2026-12-18 |
