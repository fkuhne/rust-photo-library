# 0035. Panasonic's focus point, read from its maker notes in the RW2's embedded JPEG, on the sensor's frame

- Status: Accepted
- Date: 2026-12-06

## Context

`focus::point` read where the camera focused for Sony, Fujifilm and Olympus ([0021](0021-the-camera-s-focus-point-from-its-maker-notes-and-whether-the-photo-is-in-focus-there.md)), then Canon and Nikon ([0022](0022-canon-s-and-nikon-s-focus-points-from-their-af-blocks-nikon-s-named-points-by-the-focus-points-plugin-s-maps.md)), all from what LibRaw keeps of their maker notes. For every other maker it gave `None`. PhotoMatch's owner, on 2026-12-06, found that two RW2 files from a Lumix S9 showed "No focus point in this file".

What was known on 2026-12-06:
- **Panasonic records the point:** `AFPointPosition`, tag 0x004D, two rationals, "X Y coordinates of primary AF area center, in the range 0.0 to 1.0", "none" as 16777216 and "n/a" as 4294967295/1024; and on recent bodies `AFAreaSize`, tag 0x00DE, two rationals "relative to size of image", "n/a" for manual focus (ExifTool 13.55's `Panasonic.pm`, read on the planning Mac).
- **Where they lie:** in the EXIF of the RW2's embedded JPEG, IFD0's tag 0x002E, as the library's reader already found (`metadata/tiff.rs`); the maker notes start "Panasonic\0\0\0", their directory 12 bytes in, its offsets from the EXIF block's start, their byte order taken as unknown (ExifTool 13.55's `MakerNotes.pm`). The S9's file, walked by a script: the JPEG at 6,144, its APP1 first, the maker notes 29,232 bytes at 1,442 of the EXIF block, the point 558/1024 and 452/1024, the area 46/1024 and 60/1024.
- **LibRaw 0.22.3 keeps none of it:** its `libraw_panasonic_makernotes_t` holds the compression, black levels, focus steps, zoom and lens maker, and its `afdata` is filled for Canon's and Nikon's blocks only (`libraw_types.h`, the vendored copy).
- **The frame the point is on:** the Focus Points plugin for Lightroom Classic, Apache 2.0, at its master of 2026-12-06, places Panasonic's point and area on the photo's frame before it's turned (`PanasonicDelegates.lua`, `DefaultPointRenderer.getNormalizedDimensions`). The samples' areas are square on the sensor's frame: the S5 II's 0.0205 × 0.03125, 123 × 125 of 6,000 × 4,000; the GH7's 288 × 322; the S9's 270 × 234, and 180 × 352 on the upright photo. Drawn both ways over the S9's portrait photo and its focus marks, the point on the sensor's frame falls on the ornament's sharp pattern, on the upright frame on its neck's edge.
- **The samples:** the S5 II's and the GH7's RW2 record a point at the middle, with its area; the FZ8's RAW, from 2007, none.

## Decision

**`focus::point` reads Panasonic's `AFPointPosition` and `AFAreaSize` itself, through a small reader of its own, `panasonic`, from the maker notes in the RW2's embedded JPEG; the point and area as shares of the frame the sensor sees, turned as the photo is, as Olympus's are. The cache's focus point is versioned anew, so that a Panasonic file kept as having none is read again.**

- **What's read:** the RW2's header and IFD0, the embedded JPEG's first 256 KB, the EXIF block in its APP1; the rest of the file isn't.
- **None** where the point is "n/a", manual focus, or "none", or zeros, or outside 0 to 1; an area outside 0 to 1 is dropped, and the box is then 6% of the short side, as Sony's.
- **The frame's aspect** is LibRaw's visible size, for the square box only: the S9's 6,016 × 4,016 against the JPEG's 6,000 × 4,000, 0.3% apart.

## Alternatives considered

| Option | Why we didn't choose it |
|---|---|
| The point on the upright photo's frame | The plugin reads it on the frame before it's turned; the areas are square only so; drawn so on the S9's portrait photo it misses the sharpest part |
| The editor's EXIF parser, `edit::exif` | Built to edit a block where it lies; reading maker notes has no place in it, and a change there touches every write |
| The metadata reader decoding Panasonic's maker notes whole | A table of hundreds of tags for two numbers; it may come when All Details lists maker notes |
| LibRaw patched to keep the tags | A change to vendored C code, kept across LibRaw's releases, for two numbers it doesn't need |

## Consequences

- **PhotoMatch shows Panasonic's focus point,** with its verdict, in the photo view and in Compare, once it takes this commit.
- **Every photo's point is judged once more,** as the cache's version changed: a RAW file's unpacking, about 250 ms, when the photo is next shown with its focus point.
- **Leica's bodies made by Panasonic** aren't read: their maker notes start otherwise, and no sample has one.
- **A file focused by hand** reads as manual focus since [0036](0036-manual-focus-read-from-each-maker-s-focus-mode-and-told-in-place-of-any-point-the-file-keeps.md), from the same maker notes' FocusMode.

## Assumptions to verify

- [x] The S5 II's, the GH7's and the S9's points are read, the S9's turned onto its portrait photo, and boxes drawn where the photos are sharp; the FZ8's and the S9's manual-focus file have none: `examples/focus_points.rs` and the tests, 2026-12-06.
- [ ] A landscape photo from the S9, and one turned the other way, its point away from the middle, falls where the photo is sharp. PhotoMatch's owner has no more Lumix files (2026-12-06): open until a tester's come.
- [ ] A Panasonic JPEG, or an RW2 shot at 4:3 or 16:9, records its point on the frame as shot: no sample.

## Sources

- ExifTool 13.55's `Panasonic.pm` and `MakerNotes.pm`, read 2026-12-06 on the planning Mac; LibRaw 0.22.3's `libraw_types.h`, vendored; the Focus Points plugin's [`PanasonicDelegates.lua`](https://github.com/musselwhizzle/Focus-Points/blob/master/focuspoints.lrplugin/PanasonicDelegates.lua) and `DefaultPointRenderer.lua`, read 2026-12-06 through GitHub's API; the ExifTool forum's thread [Panasonic Focus Area Size](https://exiftool.org/forum/index.php?msg=92808), through search results, the same day.
- The S9's two files from PhotoMatch's owner, the S5 II's and the GH7's samples, walked by a script and drawn by the examples, 2026-12-06.
