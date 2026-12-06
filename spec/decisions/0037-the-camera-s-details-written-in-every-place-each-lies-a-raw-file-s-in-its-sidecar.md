# 0037. The camera's details written in every place each lies, a RAW file's in its sidecar

- Status: Accepted
- Date: 2026-12-06

## Context

PhotoMatch's owner, on 2026-12-06, asked for the camera's details to be editable in PhotoMatch's 0.4.0, as its title, caption, author and copyright are ([0031](0031-a-title-caption-author-or-copyright-written-into-every-copy-a-file-holds-iptc-only-where-present.md)): every detail the Camera group of its Metadata section shows, its maker, model, lens, aperture, shutter speed, ISO and focal length; set in place, with no second confirmation, undone with ⌘Z. PhotoMatch's record 0103 holds the owner's choices.

What was known on 2026-12-06:
- **Where each lies,** by ExifTool 13.55's tables, read on the planning Mac (`exiftool -listx`):
  - EXIF: `Make` and `Model` in IFD0; `LensModel`, `FNumber`, `ExposureTime`, `PhotographicSensitivity` (ExifTool's `ISO`), `FocalLength` in the Exif directory; beside them `ApertureValue` and `ShutterSpeedValue`, in APEX units, `StandardOutputSensitivity`, `RecommendedExposureIndex` and `ISOSpeed`, and `FocalLengthIn35mmFormat`. A TIFF-EP file, such as a Leica DNG, keeps copies of the settings in IFD0.
  - XMP: `tiff:Make` and `tiff:Model`; `exifEX:LensModel`, EXIF 2.3's, and `aux:Lens`, Adobe's; `exif:FNumber`, `exif:ApertureValue`, `exif:ExposureTime`, `exif:ShutterSpeedValue`, `exif:ISOSpeedRatings`, a list, and `exifEX:PhotographicSensitivity` and the other sensitivities; `exif:FocalLength` and `exif:FocalLengthIn35mmFilm`.
- **APEX,** EXIF 2.32's Annex C: Av = 2 log₂ N, Tv = −log₂ t.
- **What Lightroom Classic and Capture One read** of a RAW file's camera details from its sidecar is unchecked. Adobe's pages say nothing of it. Web searches' summaries of forum threads, the threads themselves not read, the ExifTool forum being down and Capture One's community refusing the fetch: that an `aux:Lens` written into a sidecar reached Lightroom's lens filter (ExifTool forum, 2018), that Lightroom's Lens field shows the `LensModel` the camera stored, and that Capture One reads a lens from a sidecar once its sidecar sync is on.
- **The maker notes** are decoded by the maker and the model, in ExifTool and other readers: an iPhone JPEG whose maker was changed had ExifTool warn "Bad format (16) for MakerNotes entry 15", reading Apple's notes by another table.

## Decision

**`camera::Camera` names the seven details; `Camera::read` reads what's typed; `edit::set_camera` writes one into a JPEG, a DNG or a HEIC, and `sidecar::camera_fields`, `with_camera` and `write_camera_fields` into a RAW file's sidecar, kept whole for undo. `sidecar::described` reads them back, for an app to show over the file's.**

- **Read as typed:** a name trimmed; `f/2.8`, `F2.8` or `2.8`; `1/250`, `1/250 s`, `0.004`, `2 s` or `30"`; `400` or `ISO 400`; `50`, `50 mm`; a comma for the decimal point. Values past any camera's refused.
- **In a file:** EXIF's own field always, the block and the Exif directory made where missing; the copies beside it only where the file has them, the APEX values worked out, the other sensitivities, the 35 mm focal length scaled with the focal length, keeping the crop, or removed where there was no focal length to scale by; IFD0's copies where they are; XMP's where the packet has them, each in its own form. No packet is made for them, nor IPTC, which holds none.
- **In a sidecar:** the main copies always, `aux:Lens` beside `exifEX:LensModel`, so that either reader finds the lens, and `exif:ISOSpeedRatings` as a list; the others only where the sidecar has them.
- **Removed:** every copy, where no value is given.
- **Never touched:** the maker notes, the camera's own record, and a DNG's `UniqueCameraModel`, by which raw converters find its colour profile; nor a RAW file.
- **The checks** are those of the other edits: the image data byte for byte, every other detail the same, those written read back as written.

## Alternatives considered

| Option | Why we didn't choose it |
|---|---|
| The main field alone | `ApertureValue`, `ShutterSpeedValue` and the other sensitivities would disagree with it; a reader that prefers them would show the old value |
| The lens's maker and specification removed with a new lens | They may still be right, for a name corrected; and they're kept by the camera's own fields for the lens it saw |
| A sidecar's lens in `exifEX:LensModel` alone | Lightroom's sidecars use `aux:Lens`, by the forum reports; writing both costs one property |
| A DNG's `UniqueCameraModel` changed with its model | Raw converters match its colour profile by it; a new model would lose the colours |

## Consequences

- **PhotoMatch can edit the camera's details** once it takes this commit, through the same paths as the texts.
- **A file's maker or model changed hides its maker notes from readers** that decode them by the maker, ExifTool among them: the notes stay byte for byte, and read again once the maker is put back.
- **The ISO in EXIF's own field** stops at 65,535, its type's most; the other sensitivities, where the file has them, and XMP hold the whole value.
- **A lens written into a file whose EXIF is older than 2.3,** such as a Canon 400D's 2.21, makes ExifTool's `-validate` warn that `LensModel` needs version 0230, as it does after ExifTool's own write of it; the version is left as the camera wrote it, as ExifTool leaves it.

## Assumptions to verify

- [ ] Lightroom Classic shows a lens, an aperture and a focal length written into a RAW file's sidecar: PhotoMatch's owner, with Lightroom Classic.
- [ ] Capture One does too, with its sidecar sync on.

## Sources

- ExifTool 13.55, `exiftool -listx` for EXIF, XMP-aux and XMP-exifEX, 2026-12-06.
- EXIF 2.32 (CIPA DC-008-2019), Annex C, the APEX values (unchecked this time: from the library's earlier reading of ExifTool's conversions, which agree).
- Web searches of 2026-12-06, their summaries only, the threads named unread; listed in PhotoMatch's record 0103.
- The tests on copies of the sample JPEGs, DNGs and HEICs, 2026-12-06.
