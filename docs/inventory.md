# The inventory: what the apps copied, and what moves in

What each of the owner's photo apps had copied from the others, where it came from, how the copies differ, and the licences of what moves into the library. Each claim names its source and date: a file at a commit, a command run, or a vendor page. A number worked out but not run is marked "computed"; a claim from memory, "unchecked".

First pass on 2026-11-20, before anything moved.

## PhotoMatch's library code

At PhotoMatch's commit `b959990`, 2026-11-20, in `app/src-tauri/src/`, from `wc -l`:

| File | Lines | What it does |
|---|---|---|
| `files.rs` | 39 | Writing files atomically and durably, through a temporary file |
| `photo.rs` | 187 | The photo interface: previews, orientation, details, which reader, RAW+JPEG pairs |
| `raw.rs` | 247 | RAW files through LibRaw: previews taken out, details, developing when there's no preview |
| `image_file.rs` | 192 | Image files through the `image` crate, with EXIF |
| `os_image.rs` | 330 | HEIC, HEIF and AVIF through the OS: ImageIO on macOS, WIC on Windows |
| `thumbs.rs` | 495 | Thumbnails and details cached on disk; the large view's images |
| `problem.rs` | 178 | Problems as kinds, for the interface to word |
| `ratings.rs` | 769 | Pick, stars and label, kept in PhotoMatch's store |
| `sidecar.rs` | 260 | XMP sidecars beside RAW files, by PhotoMatch's record 0014 |
| **Total** | **2,697** | |

Not everything in `ratings.rs` belongs in the library: PhotoMatch's own store of ratings, for instance, may stay PhotoMatch's. Step 1.4 decides.

Some of it is recent, and PhotoMatch's own so far (its notes, read on 2026-11-20). It moves as it is, and step 1.1 decides what the library shows of it:
- **In `thumbs.rs`:** the limit on the full-size photos kept, 2 GB, oldest first, and making one ahead of a zoom (`prepare_full`, `trim_full`, the counters `fulls_made` and `prepared`; PhotoMatch's records 0034 and 0035).
- **In `problem.rs`:** `NeedsWindowsExtension`'s `codec_only`, for a HEIC whose HEVC codec Windows lacks (PhotoMatch's record 0028).

### PhotoMatch's records behind the code

The code moves as it is ([0004](../spec/decisions/0004-photomatch-s-code-as-it-is-is-the-starting-point.md)), and these records of PhotoMatch's say why it's as it is:

| Record | Title | Behind |
|---|---|---|
| 0007 | Read RAW files with LibRaw, behind our own interface | `photo.rs`, `raw.rs` |
| 0010 | Read image files too, behind the same interface | `image_file.rs` |
| 0012 | HEIC and AVIF through the OS's own decoders | `os_image.rs` |
| 0013 | Build LibRaw 0.22.3, from a pinned copy | `rsraw-sys`, the submodule |
| 0014 | Hand off ratings through XMP sidecars beside RAW files | `sidecar.rs`, `ratings.rs` |
| 0015 | Viewing quality before speed | `thumbs.rs`, developing at full size |
| 0016 | Read only the part of a RAW file a view needs | `raw.rs`, `rsraw`'s `open_file` |
| 0022 | Errors as kinds from the core, worded in one file of the interface | `problem.rs` |
| 0028 | Windows checked on the owner's PC; CI on tags and by hand | `os_image.rs`'s WIC, `problem.rs` |
| 0031 | A library measured by a switch in the app; no content hash until the photo database | `rsraw`'s `open_file` on Windows |
| 0033 | Full-size development keeps AHD; the wait is for developing ahead to shorten | `raw.rs` |
| 0034 | The large view develops a photo's full size ahead of a zoom, once it has stayed on it | `thumbs.rs` |
| 0035 | The large view zooms by small steps, with the wheel, a pinch and keys | `thumbs.rs`'s counter `prepared` |

## PhotoDev's copy

PhotoDev copied the first seven files at PhotoMatch's commit `9217996`, into `app/core/src/library/` (PhotoDev's commit `a539dc7`), 1,668 lines.

Compared with PhotoMatch's files at `b959990` on 2026-11-20, after the same path changes, they differ only by PhotoDev's own small changes:
- `photo.rs`, `raw.rs`, `image_file.rs`, `files.rs`: no line differs.
- `os_image.rs`: 4 lines, two paths in nested modules.
- `thumbs.rs`: 3 lines, `upright` made visible, with a comment.
- `problem.rs`: 6 lines, paths in its test module.

So PhotoMatch's seven files didn't change between `9217996` and `b959990`.

PhotoDev's own library code, written for it, may move in too:
- `folder.rs`, folder listing;
- `edits.rs`, edits files beside photos.

The first belongs in the library. The second is PhotoDev's.

## The two `rsraw` copies

Both are copies of `rsraw` 0.1.1 and `rsraw-sys` 0.1.1 (MIT, `hexilee/rsraw`), with LibRaw 0.22.3 as a git submodule, pinned to commit `cf02d66`.

- **PhotoMatch's additions,** from the comments marking them in `vendor/rsraw/src/`:
  - `open_file`, through LibRaw's own reader, closing the handle when opening fails;
  - `list_thumbs`, `extract_thumb` and `ThumbListing`;
  - the error type, exported;
  - `open_file` on Windows, through LibRaw's wide-character call `libraw_open_wfile`, so that a path with any letter opens (its record 0031, plan step 2.2). Its binding exists only when bindgen runs for Windows: the checked-in `src/bindings.rs`, made on a Mac, lacks it.

  Its plan steps 2.24 and 2.2.
- **PhotoDev's additions,** in its `vendor/rsraw/src/raw.rs`, each marked:
  - LibRaw's processing options: `set_output_color`, `set_output_bps`, `set_gamma`, `set_no_auto_bright`, `set_highlight` and `set_demosaic`;
  - `dcraw_process`, `output_size` and `write_tiff`;
  - `color_data`, `dng_baseline_exposure`, `decoder` and `libraw_version`.

  Its plan steps 1.2 to 2.1.
- **PhotoDev's copy holds PhotoMatch's additions too,** as it was copied from PhotoMatch's, but from its commit `c12880a`, older than the rest of PhotoDev's copy: it lacks PhotoMatch's `open_file` on Windows (its record 0031). So the merged `rsraw` is PhotoMatch's, at its commit `391fd74`, with PhotoDev's block of eleven functions taken in from its commit `d95ff89`, each addition marked by whose it was (step 1.2). Otherwise the two differed only by comments.
- **`rsraw-sys`:** the two build scripts and manifests differ by 6 lines, PhotoDev's header comment.
- **The library's own, since,** each marked: `glue/shot_details.cpp` in `rsraw-sys`, a callback on LibRaw's EXIF reading that keeps SubSecTimeOriginal, built with LibRaw, and `RawImage::subsec_time_original` in `rsraw` (record [0023](../spec/decisions/0023-the-time-s-milliseconds-the-drive-mode-and-the-camera-s-serial-number-for-finding-bursts.md), step 2.18, 2026-11-27).

## PhotoBook's photo module

PhotoBook's `app/src-tauri/src/photo/`: `mod.rs` and `tests.rs`, 338 lines, from `wc -l` on 2026-11-20. It reads JPEG and PNG files with their EXIF orientation, derived from PhotoMatch's. It moves in next, after PhotoMatch and PhotoDev ([`product.md`](../spec/product.md#scope)).

## Licences of what moves in

From PhotoMatch's `docs/licences.md`, read on 2026-11-20, and PhotoDev's checks of the same versions:

| Dependency | Version | Licence | Allows MIT or Apache 2.0 publishing, and closed use |
|---|---|---|---|
| `rsraw`, `rsraw-sys` | 0.1.1, our copies | MIT | Yes |
| LibRaw | 0.22.3 | CDDL 1.0 or LGPL 2.1, used under CDDL 1.0 | Yes: CDDL is file by file. Its source must be offered with binaries, as PhotoMatch does (its `docs/licences.md`) |
| `image` | 0.25.10 | MIT or Apache 2.0 | Yes |
| `jpeg-decoder` | 0.3.2 | MIT or Apache 2.0 | Yes |
| `kamadak-exif` | 0.6.1 | BSD 2-Clause | Yes |
| `blake3` | 1.8.7 | CC0 1.0, Apache 2.0, or Apache 2.0 with LLVM's exception | Yes |
| `xmp_toolkit` | 1.12.1 | MIT or Apache 2.0; it builds Adobe's XMP Toolkit, BSD 3-Clause, with expat and zlib (PhotoMatch's `docs/licences.md`) | Yes (unchecked for the toolkit's own terms beyond its notices) |
| `serde`, `serde_json` | 1.0.229, 1.0.154 | MIT or Apache 2.0 | Yes |
| `windows`, on Windows | 0.62.2 | MIT or Apache 2.0 (unchecked here) | Yes |
| The Focus Points plugin's maps of Nikon's AF points, built in by `af.rs` (record [0022](../spec/decisions/0022-canon-s-and-nikon-s-focus-points-from-their-af-blocks-nikon-s-named-points-by-the-focus-points-plugin-s-maps.md)), added on 2026-11-26 | `9e00882` | Apache 2.0, its licence in `src/af_maps/LICENSE` | Yes: the licence kept beside them, and in PhotoMatch's third-party notices |

None is GPL or AGPL.

### The skeleton's whole graph

What plan step 1.1 builds: `photo-library`, the vendored `rsraw` and `rsraw-sys`, and 63 packages from crates.io, with the versions PhotoMatch's `Cargo.lock` has at commit `391fd74`, from which the lockfile was seeded. Their licences, from `cargo metadata` on 2026-11-21:
- **MIT or Apache 2.0, one or both:** 55 packages, among them `cc` 1.10.0, `libc` 0.2.191, `chrono` 0.4.45, `serde` 1.0.229 and `regex` 1.13.1. `tracing` 0.1.44, `nom` 7.1.3 and `slab` 0.4.12 are MIT alone; `unicode-ident` adds Unicode 3.0.
- **BSD 3-Clause:** `bindgen` 0.71.1, a build tool that writes `rsraw-sys`'s bindings.
- **Apache 2.0:** `clang-sys` 1.9.1, which `bindgen` uses.
- **ISC:** `libloading` 0.8.9.
- **Unlicense or MIT:** `aho-corasick` 1.1.5 and `memchr` 2.8.3.
- **MIT, Apache 2.0, or LGPL 2.1 or later:** `r-efi` 6.0.0, a dependency of `getrandom` for UEFI targets, used under MIT or Apache 2.0.

Every one allows MIT or Apache 2.0 publishing and closed use.

The feature `places` (record 0010) adds no package: `flate2` 1.1.10, MIT or Apache 2.0, is in the build already, through `png` and `tiff`. It builds in `data/places.tsv.gz`, GeoNames' towns of over 1,000 people, regions and countries, of 2026-11-21, under CC BY 4.0, which allows a closed, paid app to use it with credit; the list is cut to six columns, which the credit says. An app with the feature credits GeoNames: "Place names from GeoNames (geonames.org), under CC BY 4.0 (creativecommons.org/licenses/by/4.0), cut to the columns a lookup needs."

Step 1.4 adds `xmp_toolkit` 1.12.1, MIT or Apache 2.0, which builds Adobe's XMP Toolkit, BSD 3-Clause, with expat and zlib (PhotoMatch's `docs/licences.md`), and 14 more packages for it, among them `thiserror`, `num_enum`, `fs_extra` and `toml_edit`: each MIT, Apache 2.0 or BSD 3-Clause, from `cargo metadata` on 2026-11-21; 123 packages from crates.io in all, every one at PhotoMatch's version.

Step 1.3 adds `walkdir` 2.5.0 and `same-file` 1.0.6, both Unlicense or MIT, and on Windows `winapi-util` 0.1.11, Unlicense or MIT, and `windows-sys` 0.61.2, MIT or Apache 2.0: 109 packages from crates.io in all, from `cargo metadata` on 2026-11-21, at PhotoMatch's versions.

Step 2.9, the Trash (record 0015), adds 12 packages, from the lockfiles at `1c767a9` and `0ad433e` and `cargo metadata` on 2026-11-24, recorded after the step's commit:
- **On a Mac:** `objc2` 0.6.5, `objc2-encode` 4.1.0 and `objc2-foundation` 0.3.2, MIT, the versions Tauri brings an app already.
- **On Windows and Linux:** `trash` 5.4.0, MIT, with `scopeguard` 1.2.0, `percent-encoding` 2.3.2, `portable-atomic` 1.15.0 and `portable-atomic-util` 0.2.8, MIT or Apache 2.0; `jiff` 1.0.3, `jiff-core` 1.0.2 and `jiff-static` 1.0.3, Unlicense or MIT; and `urlencoding` 2.1.3, MIT. On Windows, `trash` takes the `windows` crate at the library's 0.62.

Every one allows MIT or Apache 2.0 publishing and closed use.

Step 2.10, moving and copying (record 0016), adds no package: `libc` 0.2.191, MIT or Apache 2.0, already in the graph, becomes a direct dependency on a Mac, for `renamex_np`; `windows` 0.62.2 gains the feature `Win32_Storage_FileSystem`, for `MoveFileExW`. From `cargo metadata` on 2026-11-24.

Step 2.11, renaming (record 0017), adds no package: `same-file` 1.0.6, Unlicense or MIT, already in the graph through `walkdir`, becomes a direct dependency, for a change of case alone. From `cargo tree -i same-file` on 2026-11-24.

## What moved, and what changed on the way

Plan step 1.2, on 2026-11-21, from PhotoMatch's commit `391fd74`: `photo.rs`, `raw.rs`, `image_file.rs`, `os_image.rs`, `thumbs.rs`, `problem.rs`, and `files.rs` with them, as `thumbs.rs` writes its files through it. Each moved as it was, with its tests, but for these, each marked in the code:
- **`Problem` is `#[non_exhaustive]`** ([0005](../spec/decisions/0005-a-workspace-of-three-packages-libraw-always-built-photomatch-s-modules.md)): an app's `match` on it needs a wildcard arm.
- **`thumbs::upright`, `thumbs::decode` and `thumbs::encode` are public:** PhotoDev uses them, and could only because its copy was inside its own crate. In PhotoMatch they were the crate's own.
- **`rsraw` and `rsraw_sys` are re-exported** at the crate's root, so an app reaches the library's own copy and needs no dependency of its own on them. Rust's API guidelines say a dependency whose types a crate's public API uses is part of that API (C-STABLE); they say nothing of re-exporting, so this is the library's choice.
- **The dependencies** came in at PhotoMatch's versions ([0006](../spec/decisions/0006-dependencies-as-default-requirements-the-lockfile-for-the-library-s-own-builds.md)).

The thumbnail cache's format, `CACHE_VERSION` included, and `Problem`'s kinds and their JSON are unchanged.

## For the apps

What an app needs, as of step 1.4:
- **The modules are PhotoMatch's,** under the crate's name: `photo_library::photo`, `::raw`, `::image_file`, `::os_image`, `::thumbs`, `::problem`, `::files`, and `photo_library::rsraw` for LibRaw. And `photo_library::folder`, both apps' listing made one ([0007](../spec/decisions/0007-one-folder-listing-from-both-apps-hidden-files-left-out.md)): `list(folder)` gives a `Listing`, the photos as `Entry` (path, companion, `raw`) and the paths that couldn't be opened.
- **`photo_library::ratings` and `::sidecar`,** PhotoMatch's as they were ([0008](../spec/decisions/0008-ratings-the-model-the-store-and-the-sidecars-move-whole.md)): an app opens its own store, `Ratings::open(file)`, at a file in its data folder, and rates through it; a RAW file's rating reaches its sidecar, and comes back from it when the other app changed it. An image file's rating stays in the app that gave it.
- **PhotoDev,** in place of its `folder.rs`: it sets `edited` itself from its edits files, and takes the library's kinds for a folder's problems, `FolderMissing`, `FolderNotAllowed` and `FolderUnreadable`, in place of its `NotFound` and `Unreadable`.
- **PhotoMatch** is on the library since 2026-11-21, at `9e1b65d` (its commit `251ea86`, its record 0038), the library's `folder::list` in place of its own `list`: the same walk and report, hidden files and folders left out. Every name in PhotoDev's list of 2026-11-20 is public, which [`tests/public_api.rs`](../tests/public_api.rs) checks.
- **To build:** the library by git at a commit, nothing else of LibRaw's: Cargo fetches its submodule with it (the Cargo book). And on the machine, a C and C++ compiler, and libclang for `bindgen`: on a Mac, Xcode's Command Line Tools.
- **A `match` on `Problem`** gets a wildcard arm.
- **A photo's position** ([0010](../spec/decisions/0010-a-photo-s-position-and-its-place-named-offline-from-geonames.md)), from its file: `PhotoInfo::position`; from its sidecar, read fresh: `sidecar::position(photo)`. `Want` has a fifth way, `Details`, so a `match` on it needs its arm. Details cached before it are read again once, without a preview; `PhotoInfo::details_version` says which.
- **The photographer's tags** ([0011](../spec/decisions/0011-the-photographer-s-tags-in-the-store-beside-the-rating.md)), in each app's store beside the rating: `Ratings::tags(photo)`, `retag(photos, &TagChange)`, which adds, removes or renames and returns the tags before and after, and `set_tags` for undo; `ratings::tags_from(text)` reads them as typed. In the sidecars too, as Lightroom writes keywords, both ways ([0012](../spec/decisions/0012-tags-in-the-sidecars-as-lightroom-writes-keywords-both-ways.md)): `sidecar::write(path, rating, tags)` takes them, `sidecar::read_with_tags` gives them; `Synced::retagged` says which photos' tags a sync took, `Changed::tags` the tags after a key.
- **Its place,** with the feature `places`: `places::place_of(position)`, a `Place` with its town, region and country, in English. The list takes about 10 MB of memory once read, in 61 to 74 ms on the planning Mac, a lookup 3 to 50 µs after. An app with it credits GeoNames (the licences, above).

## Open questions

- Does PhotoMatch answer its thumbnail requests in a way that can abort, as PhotoDev's did? Step 2.1, in PhotoMatch's code.
- How PhotoMatch's CI fetches the private library ([0002](../spec/decisions/0002-one-rust-crate-in-its-own-repository-pinned-by-each-app.md)). PhotoMatch's installers are built by CI, so its next release waits on it.

## The metadata reader, from PhotoExif, 2026-12-03

PhotoExif's reader moved here as `metadata` ([record 0026](../spec/decisions/0026-every-exif-xmp-and-iptc-detail-read-by-the-file-s-own-structure-from-photoexif.md)), for PhotoMatch's plan step 6.2. Measured on the planning Mac, a MacBook Air (Mac15,12), Apple M3, 8 GB, macOS 14.3, with ExifTool 13.55 from Homebrew.

- **What moved:** `containers.rs`, `iptc.rs`, `mod.rs`, `source.rs`, `tags.rs`, `tiff.rs` and `xmp.rs`, from PhotoExif's `app/core/src/metadata/` at `34bfad6`. Changed on the way: a problem is the library's `PhotoGone`, `PhotoNotAllowed` or `Damaged`; the notes a reply carries no longer name PhotoExif or a record; comments point to this record. 23 tests come with it; the library's 121 pass.
- **The comparison:**

  ```sh
  cargo build --release --example read_metadata
  python3 -I scripts/compare_exiftool.py --cache <exiftool.json> target/release/examples/read_metadata <results.json> ~/Pictures/photomatch-samples/{sony-arw,other-makers,image-files,raw-jpeg-pair,broken-files,older-formats,places}
  ```

  77 photos of 37 types: ExifTool's 6,693 fields in the groups both list; **6,636 found (99.1%), 6,443 with the same value (96.3%)**, 187 shown differently, 6 different, 57 missing (47 in the X3F, which isn't walked), 84 ours only, none failed. The same as PhotoExif measured on 2026-11-30. The 6 different: a Lightroom retouch stroke listed whole where ExifTool gives its last point; IPTC's coded character set repeated; a Kodak tag's bytes; two Samsung white levels and a byte order. ExifTool's run took most of 7 minutes; the reader's 4 ms in the median file, 12 ms at most (a CR3), the program's start included.
- **The names,** compared for the first time: of EXIF's fields matched by number, 161 pairs of names differ from ExifTool's. 128 are tags the reader leaves unnamed, `Tag0x9217` and the like, mostly makers' private tags that ExifTool also names `Exif_0x…`; among them four TIFF/EP tags Exiv2 names, `FocalPlaneResolutionUnit`, `ImageNumber`, `ExposureIndex` and `SensingMethod`. 33 are names of ours where ExifTool uses its own, `DateTime` for its `ModifyDate`, `PixelXDimension` for `ExifImageWidth`. Against [Exiv2's list of Exif 2.3's tags](https://exiv2.org/tags.html), read on 2026-12-03: 26 the same word for word; 6 where the page came back summarised, not checked (`InteroperabilityIndex`, `InteroperabilityVersion`, `FocalLengthIn35mmFilm`, `CameraOwnerName`, `BodySerialNumber`, `LensSpecification`); and 0x8827, ours `PhotographicSensitivity`, Exiv2's `ISOSpeedRatings`.


## Texts written, 2026-12-05

A photo's title, caption, author and copyright written into every copy a file holds ([record 0031](../spec/decisions/0031-a-title-caption-author-or-copyright-written-into-every-copy-a-file-holds-iptc-only-where-present.md)), for PhotoMatch's plan step 6.8. Measured on the planning Mac, a MacBook Air (Mac15,12), Apple M3, 8 GB, macOS 14.3, with ExifTool 13.55 from Homebrew.

- **The run,** on copies of the nine sample JPEGs, 33.4 MB, each text in turn:

  ```sh
  cargo run --release --example set_text -- <copies> title "Elétrico 28 — Alfama, Lisboa"
  cargo run --release --example set_text -- <copies> caption "O elétrico sobe à Graça."
  cargo run --release --example set_text -- <copies> author "Ana Gonçalves de Albuquerque e Castro"
  cargo run --release --example set_text -- <copies> copyright "© 2026 Ana Gonçalves"
  ```

  9 of 9 written each time: the title in 820 ms, the caption in 798, the author in 798, the copyright in 826; 39 to 154 ms a photo. The journal grew by about 575 KB a text, 2.6 MB after the four.
- **What ExifTool read after:** each text in every copy the file had, and in dc and EXIF's first directory where it had none. IPTC marked UTF-8, 1:00 and 1:90 added, in the four files whose IPTC wasn't: the Canon 400D's, the α7 III's `.JPG`, the lone JPEG's and the Nikon D300's. The RX10's Korean caption, in IPTC in another encoding, replaced, and its block marked UTF-8, as that caption was its only text that wasn't ASCII. The By-line cut to its 32 bytes, "Ana Gonçalves de Albuquerque e". Sony's "Pierre Blache" replaced in EXIF, IPTC, XMP's dc and its TIFF copy.
- **ExifTool's `-validate`** before and after, on the nine: no warning new in any file; the α7 III's `.jpg` went from 16 warnings to 14, its Artist and Copyright no longer at odd offsets.
- **The tests:** 158 pass, 163 with `places`; 8 new, 3 of them for the writer: every sample JPEG takes each of the four texts, 36 writes, changes only its copies as ExifTool reads them, writes nothing the second time, and undoes and redoes byte for byte; a text removed goes from every copy; an IPTC block in Latin-1, made by ExifTool, keeps its other texts readable.

## Locations removed, 2026-12-05

A photo's location removed from a sidecar or a JPEG, the position and the place's name ([record 0032](../spec/decisions/0032-a-location-removed-whole-from-a-sidecar-or-a-jpeg-its-bytes-zeroed-put-back-as-written.md)), for PhotoMatch's plan step 6.10. Measured on the planning Mac, a MacBook Air (Mac15,12), Apple M3, 8 GB, macOS 14.3, with ExifTool 13.55 from Homebrew.

- **What's removed,** from ExifTool 13.55's tables (`exiftool -listx`, the tags in its family-2 group "Location"): EXIF's whole GPS directory, its date and time stamps with it; 27 XMP `exif:GPS…` properties; `photoshop:City`, `State` and `Country`; `Iptc4xmpCore:Location` and `CountryCode`; `Iptc4xmpExt:LocationCreated` and `LocationShown`; IPTC's datasets 2:26, 2:27, 2:90, 2:92, 2:95, 2:100 and 2:101; DJI's `drone-dji` position. The list is `src/location.rs`.
- **The run,** on copies of the nine sample JPEGs, 33.4 MB, each first given a location by ExifTool, a position and an altitude in EXIF, a latitude in XMP, a city in IPTC and XMP, a sublocation, and a city in IPTC's Extension:

  ```sh
  exiftool -o <copies>/<name> -GPSLatitude=38.7223 -GPSLatitudeRef=N -GPSLongitude=9.1394 -GPSLongitudeRef=W -GPSAltitude=87.5 \
    -XMP-exif:GPSLatitude=38.7223 -IPTC:City=Lisboa -XMP-photoshop:City=Lisboa -XMP-iptcCore:Location=Alfama \
    -XMP-iptcExt:LocationShownCity=Lisboa <sample>
  cargo run --release --example remove_location -- <copies>
  ```

  9 of 9 written in 888 ms, 45 to 154 ms a photo; the journal 637 KB, about 71 KB a photo. Run again, nothing to remove: 0 written, 67 ms for the nine.
- **ExifTool's `-validate`** before and after, on the nine: no warning new. Five went: four "IPTCDigest is not current", as ExifTool's own digest, stale once it added the city, matches again once it's gone; and the iPhone's "Missing required JPEG GPS tag GPSVersionID", its GPS directory gone.
- **Bytes left behind:** the EXIF editor left a moved or removed value's old bytes in the block, unreferenced, for every edit since step 2.24: an altitude a new position removed, a caption removed, a title longer than the one it replaced. It now zeroes them, and a directory losing an entry shrinks where it lies. The tests search each written file for the old latitude's rationals, in both byte orders, and for the names: none found.
- **An emptied packet:** the iPhone's copy, its XMP all location, was left with a packet of empty descriptions, which Adobe's XMP Toolkit refuses ("x:xmpmeta element not found"); the writer's check caught it as `x:xmptk` changed. The reader now reads such a packet as empty, as the sidecars already did.
- **The tests:** 164 pass, 169 with `places`; 6 new: nothing removed stays in an EXIF block; a property put back as written, a structure too, and refused where its prefix isn't bound; a sidecar's location removed whole, the rating kept, and put back; every sample JPEG's location removed and undone byte for byte; a JPEG with no location left as it is; an emptied packet read as empty.

## DNGs written, 2026-12-06

A DNG's details written into the file where they lie, what grows added after its image data, and the journal keeping what changed ([record 0033](../spec/decisions/0033-a-dng-s-details-written-where-they-lie-what-grows-after-its-image-the-journal-keeping-what-changed.md)), for PhotoMatch's plan step 6.11. Measured on the planning Mac, a MacBook Air (Mac15,12), Apple M3, 8 GB, macOS 14.3, with ExifTool 13.55 from Homebrew.

- **The samples:** the 12 DNGs of `other-makers/` and `places/`, 280.9 MB, 10 to 87 MB each: three iPhones, five Pixels, a DJI drone, a Leica M10-R and Q2, a Ricoh GR IIIx. Before the edits, each had its directories and values first, 3 to 163 KB, then its image data, nothing after it.
- **The runs,** on copies, one after the other, each timed for the 12:

  ```sh
  cargo run --release --example shift_jpeg -- <copies> <minutes>
  cargo run --release --example set_text -- <copies> title "Elétrico 28"
  cargo run --release --example remove_location -- <copies>
  cargo run --release --features places --example set_place -- <copies> Lisbon
  cargo run --release --example set_text -- <copies> author "Ana Gonçalves"
  cargo run --release --example set_text -- <copies> copyright "© Ana Gonçalves"
  cargo run --release --example set_text -- <copies> caption "Lisboa, de manhã"
  ```

  | Edit | Written | Time for all |
  |---|---|---|
  | Shift Time | 12 of 12 | 1,769 ms, 52 to 473 ms a photo; again later, 1,579 and 1,488 ms |
  | Title | 12 of 12 | 1,406 ms |
  | Remove Location | 9 of 12, three with none | 604 ms |
  | Set Place, Lisbon | 12 of 12 | 1,263 ms |
  | Remove Location | 12 of 12 | 1,152 ms |
  | Author | 12 of 12 | 2,846 ms |
  | Copyright | 12 of 12 | 1,244 ms |
  | Caption | 12 of 12 | 1,189 ms |

- **Growth:** the 12 files 58.5 KB larger after those ten edits, about 4.9 KB each; every one now has IFD0, or the Exif directory, after its image data, by the script that walked them before.
- **The journal:** 1,653 KB for the 117 writes, about 14 KB a write, where a whole DNG would be 10 to 87 MB.
- **Memory:** 331 to 495 MB at the peak, the maximum resident set size, for a run over the 12, the 87 MB Leica Q2 among them; 331 to 438 MB for the last four runs, once the written file was compared in 1 MB pieces and its XMP read from it in place, rather than parsed again from a copy.
- **ExifTool's `-validate`,** before and after, on the 12: no warning new. Four went, the Pixel 3a's GPS directory, its position 0/0 with undefined references, removed. The warnings left are the cameras' own: odd offsets in the iPhone XS's Exif directory, the DJI's maker notes' offsets, the Leica M10-R's DateTimeOriginal in IFD0, the Leica Q2's XMP of type UNDEFINED, and large arrays not decoded.
- **macOS's reader,** ImageIO, Preview's, through `sips` and a Swift script: every edited DNG opens, its pixels the same as the original's, `sips -s format bmp -Z 400` byte for byte; its author, copyright, time and XMP title read as written, no position once removed.
- **The tests:** 167 pass, 172 with `places`; 3 new: each side of a journal entry comes back from the other and its bytes apart; every sample DNG takes each edit, keeps its strips, tiles, maker notes and DNGPrivateData byte for byte, reads in ExifTool with no warning new and Lisbon's latitude gone from its bytes once removed, then undoes and redoes byte for byte; a journal entry written before, with only its head, still undoes.

## HEICs written, 2026-12-06

A HEIC's Exif and XMP items written where they lie, or at the file's end, and made where missing ([record 0034](../spec/decisions/0034-a-heic-s-exif-and-xmp-items-written-where-they-lie-or-at-its-end-made-where-missing.md)), for PhotoMatch's plan step 6.11. Measured on the planning Mac, a MacBook Air (Mac15,12), Apple M3, 8 GB, macOS 14.3, with ExifTool 13.55 from Homebrew.

- **The files,** 12.5 MB: the two sample HEICs of `image-files/`, made by `sips` from an iPhone 13's JPEG and a Sony α7 III's; for each, three copies by ExifTool, its XMP removed (`-xmp:all=`), its EXIF (`-exif:all=`), and both (`-all=`), which leave the items with an empty extent; and `bare.heic`, made by `sips -s format heic` from the iPhone's JPEG once `exiftool -all=` had emptied it, with no Exif or XMP item at all. No HEIC from a phone or a camera yet.
- **The runs,** on copies, one after the other, each timed for the nine:

  ```sh
  cargo run --release --example shift_jpeg -- <copies> 90 +05:30
  cargo run --release --example set_text -- <copies> title "Elétrico 28"
  cargo run --release --features places --example set_place -- <copies> Lisbon
  cargo run --release --example set_text -- <copies> author "Ana Gonçalves"
  cargo run --release --example remove_location -- <copies>
  ```

  | Edit | Written | Time for all | Peak memory |
  |---|---|---|---|
  | Shift Time | 6 of 9, three with no time | 1,745 ms | 335 MB |
  | Title | 9 of 9 | 2,394 ms | 351 MB |
  | Set Place, Lisbon | 9 of 9 | 2,432 ms | 376 MB |
  | Author | 9 of 9 | 2,479 ms | 335 MB |
  | Remove Location | 9 of 9 | 2,403 ms | 422 MB |

  About 250 ms a photo, most of it the check's decode of the photo at 4,096 pixels and its JPEG, as the app reads a HEIC; the peak memory is the maximum resident set size, the footprint's peak 223 to 240 MB.
- **Where the data went:** the XMP packet in place, its padding holding the title and author; the Exif item at the end of the file's last "mdat", which grew, when the place outgrew its room; the items made in `bare.heic`, "meta" 122 bytes longer, every tile's offset moved by as much. Every file still ends with its one "mdat".
- **Growth:** the nine 33.0 KB larger after the five edits, about 3.7 KB each. **The journal:** 500 KB for the 42 writes, about 12 KB a write.
- **ExifTool's `-validate`,** before and after, on the nine: "OK" for each, no warning new. Besides the details asked, ExifTool reads only "QuickTime:MediaDataSize" and "MediaDataOffset" changed, and "File:ExifByteOrder" where an Exif item was made, little-endian.
- **macOS's reader,** ImageIO, through `sips -s format bmp -Z 400` and a Swift script: every edited HEIC opens, its pixels byte for byte the original's, its time, title and position read as written.
- **Memory held by ImageIO:** the first runs peaked at 654 to 928 MB. A loop of ten decodes of the iPhone's HEIC at 4,096 pixels showed why: about 95 MB more each, up to about 620 MB, on a thread with no autorelease pool of its own, against 243 to 288 MB with one emptied after each decode. `os_image::decode` now makes its own pool on macOS; ten reads through `Readers` on a thread of its own then stayed at 244 to 337 MB.
- **The tests:** 168 pass, 173 with `places`; 1 new, run on the nine files `heics` makes where ExifTool and `sips` are installed: each takes Shift Time where it has a time, Set Place, a title, an author and Remove Location, its image items byte for byte the same, ExifTool reading only what was asked as changed and no warning new, Lisbon's latitude in neither byte order left once removed; then undoes and redoes byte for byte.

## Panasonic's focus point, 2026-12-06

Panasonic's `AFPointPosition` and `AFAreaSize` read from the maker notes in an RW2's embedded JPEG ([record 0035](../spec/decisions/0035-panasonic-s-focus-point-read-from-its-maker-notes-in-the-rw2-s-embedded-jpeg-on-the-sensor-s-frame.md)), for PhotoMatch's owner, whose Lumix S9's files showed none. Measured on the planning Mac, a MacBook Air (Mac15,12), Apple M3, 8 GB, macOS 14.3, with ExifTool 13.55.

- **The files:** the two sample RW2s, `other-makers/Panasonic-DC-S5M2.RW2` and `Panasonic-DC-GH7.RW2`; `older-formats/Panasonic-DMC-FZ8.RAW`; and two of the owner's from a DC-S9, a portrait photo, Orientation "Rotate 90 CW", focused in Zone AF, and one focused by hand. Not in the samples: the owner's own.
- **The run,** on clones of the five:

  ```sh
  cargo run --release --example focus_points -- <out> <folder>
  ```

  | File | ExifTool's AFPointPosition · AFAreaSize | Read, upright · box | Verdict, Mid, in |
  |---|---|---|---|
  | S9, portrait, Zone AF | 0.54 0.44 · 0.0449 0.0586 | 0.559, 0.545 · 0.059 × 0.045 | in focus, 246 ms |
  | S9, manual focus | n/a · n/a | none | |
  | GH7, 1-area | 0.5 0.5 · 0.0498 0.0742 | 0.500, 0.502 · 0.050 × 0.074 | in focus, 274 ms |
  | S5 II, Full Area | 0.5 0.5 · 0.0205 0.0313 | 0.500, 0.500 · 0.021 × 0.031 | in focus, 263 ms |
  | FZ8, 2007 | none | none | |

- **Which frame:** the S9's point drawn over its focus marks both ways, on the sensor's frame turned with the photo, and on the upright photo's: the first on the ornament's sharp pattern, the second on its neck's edge. The areas are square on the sensor's frame, 123 × 125 pixels for the S5 II, 288 × 322 for the GH7, 270 × 234 for the S9, against 180 × 352 for the S9 upright. The Focus Points plugin reads them on the frame before it's turned, too.
- **What's read:** the RW2's header and IFD0, then the embedded JPEG's first 256 KB at most, for its APP1; the raw data isn't. The verdict's time is the RAW file's unpacking, as for every maker.
- **The tests:** the reader on made-up EXIF blocks in both byte orders, "n/a", "none" and zeros as none, an area missing; an RW2's start made in a test; the samples' points where they're found. 171 tests pass, 176 with `places`.

## An iPhone's HEICs, 2026-12-06

Four photos from PhotoMatch's owner's iPhone 14 Pro, for record 0034's second assumption; not in the samples. Measured on the planning Mac, a MacBook Air (Mac15,12), Apple M3, 8 GB, macOS 14.3, with ExifTool 13.55.

- **The files:** each a grid of 48 tiles, 4032 × 3024, with an HDR gain map as an auxiliary image (`urn:com:apple:photo:2020:aux:hdrgainmap`) and one Exif item and one XMP packet describing the photo. Among them: a plain photo, whose gain map has XMP of its own (HDRGainMap version 0.2.0.0); a high-contrast scene; a Portrait, whose disparity map is an auxiliary image with XMP of its own; and a Live Photo, its `ContentIdentifier` in Apple's maker notes. Each XMP packet names what it describes through a "cdsc" reference: the photo's names the primary item, the gain map's the gain map (ExifTool's `-v3`).
- **Before the change:** the plain photo and the Portrait refused, "has two XMP packets, which PhotoMatch doesn't write yet"; the other two written.
- **The library's test,** `every_sample_heic_takes_each_edit_keeps_its_image_and_undoes_byte_for_byte`, with `PHOTO_SAMPLES` at a folder whose `image-files` held copies of the four: passed on the four and the 12 copies it makes without their XMP, their Exif or both, each through Shift Time, Set Place, a title, an author and Remove Location; every other item byte for byte, the gain maps' and the depth map's XMP among them; ExifTool reading only what was asked as changed, no warning new; undone and redone byte for byte. 38 s, 779 MB at most.
- **Every edit left in place,** with the examples, on copies: Shift Time 1:30 later at UTC+05:30, Remove Location, Set Place Lisbon, then the four texts; each 4 of 4, 1.2 to 1.5 s for the four. The files 16.2 to 19.1 KB larger; the journal 557 KB for the 28 writes.
- **Read by macOS's ImageIO,** through Python's Quartz bindings: each photo's pixels decoded at full size, its gain map's data and the Portrait's disparity map byte for byte the originals'; of the property groups, only `{Exif}`'s four times and zones, `{TIFF}`'s Artist, Copyright and ImageDescription, `{GPS}` and `{IPTC}` changed, `{MakerApple}` the same. ImageIO on macOS 14.3 has no ISO gain map type to ask for.
- **ExifTool:** `-validate` OK before and after; each edit read back as written; the Live Photo's `ContentIdentifier`, the HDR headroom and gain the same.
- **Not checked here:** Apple's Photos, below; Windows' reader, at PhotoMatch's Windows test.
- **Renamed by PhotoMatch, then in Photos, 2026-12-09:** the Portrait and the Live Photo below, renamed `Lisbon_{Sequence}` by PhotoMatch's File → Rename… at this library's `1e5f1a0`, became `Lisbon_001.HEIC`, `Lisbon_E001.heic`, `Lisbon_001.AAE`, `Lisbon_O001.AAE`, `Lisbon_002.HEIC` and `Lisbon_002.MOV`, each byte for byte its original. Imported by PhotoMatch's owner into a new library of Photos on the Mac: the Portrait's depth and focus could be changed, and the Live Photo played (record 0038).

## An iPhone's Portrait and Live Photo in Photos, 2026-12-06

Record 0034's second assumption, checked by PhotoMatch's owner in Apple's Photos on the Mac. Edited on the planning Mac, a MacBook Air (Mac15,12), Apple M3, 8 GB, macOS 14.3, with the examples and ExifTool 13.55.

- **Sent alone, a HEIC loses both, edited or not:** the four photos above came by AirDrop without its All Photos Data option, the HEIC alone. Imported into Photos, the Portrait showed as one but its blur couldn't be changed, and the Live Photo didn't play, the original as much as each edited copy.
- **What a Portrait and a Live Photo are, sent whole,** by AirDrop with All Photos Data on, from an iPhone 14 Pro: the Portrait, `IMG_6594.HEIC` with its depth map, `IMG_E6594.heic`, the photo as the iPhone renders it, blurred, and two `.AAE` files, property lists whose `adjustmentData`, deflated, holds the edit's settings: `DepthEffect` and `PortraitEffect`, the aperture, the focus area, the faces, and the image's `masterWidth`, `masterHeight` and orientation, no date; the Live Photo, `IMG_6742.HEIC` and `IMG_6742.MOV`, one `ContentIdentifier` in both, Apple's maker notes and the movie's Keys.
- **The test:** each in three folders, unchanged; a title alone; and every edit, Shift Time 1:30 later at UTC+05:30, Remove Location, Set Place Lisbon and the four texts, which put the photo's time 7 hours from the movie's. Only the HEICs written, both of the Portrait's; the `.AAE` files and the movie byte for byte; each HEIC's `-validate` OK, its own Exif and XMP alone changed, the `ContentIdentifier` kept.
- **In Photos,** each folder imported by itself into an empty library: the Portrait's depth and focus could be changed in all three, and the Live Photo played in all three.
- **Found on the way:** the Portrait's blur lives in the `.AAE` beside the HEIC, and the Live Photo's motion in the `.MOV`, each found by the photo's name. An app that renames, moves or deletes the HEIC alone parts them.

## Manual focus, 2026-12-06

A file focused by hand read as such, from its maker's focus mode ([record 0036](../spec/decisions/0036-manual-focus-read-from-each-maker-s-focus-mode-and-told-in-place-of-any-point-the-file-keeps.md)), for PhotoMatch's owner, whose Lumix S9's file focused by hand showed "No focus point in this file". Measured on the planning Mac, a MacBook Air (Mac15,12), Apple M3, 8 GB, macOS 14.3, with ExifTool 13.55.

- **What ExifTool reads,** `exiftool -T -FileName -Make -Model -FocusMode` over the samples' three RAW folders: "Manual" in the D850, the P1000 and the α9 III, "Manual Focus (3)" in the PowerShot G1; AF or no mode in every other file, among them "AF-S" and "AF-C" in the Z 6II and the Z 8, "Auto" in the X-T5 and the X100VI, "Single AF; S-AF" in the OM-1, "AF-S (Focus-priority)" in the K-3 III, "Auto, Continuous" in the S5 II. The owner's S9: PGSS3459 "Manual", PGSS3458 AF.
- **What the library reads,** `focus::recorded`, through the test `the_samples_manual_focus_is_read_where_exiftool_reads_it` and the example:

  ```sh
  cargo run --release --example focus_points -- <out> <files>
  ```

  | File | Read |
  |---|---|
  | D850, P1000, α9 III, PowerShot G1, S9 PGSS3459 | manual focus |
  | S9 PGSS3458 | its point, 0.559, 0.545, in focus |
  | Z 6II | its point, 0.500, 0.500, can't tell |
  | S5 II, α1 | their points at the middle, in focus |

  Before, the D850's and the α9 III's points at the middle were drawn and judged, "can't tell" and "in focus", though focused by hand.
- **What Nikon's costs:** the metadata reader's walk of the file to find its maker notes, under 10 ms for the D850, the Z 8 and the P1000, the reading example's whole run included, the files in the disk's cache.
- **The tests:** Panasonic's focus mode beside its point, in both byte orders; Nikon's text, held in its entry or past it, in both byte orders, padded with spaces, another kind of maker notes and a cut-off one; the samples' Nikons and RW2s. 178 tests pass, 183 with `places`.
- **Not checked:** a Fujifilm, Olympus, OM System, Pentax or Ricoh file focused by hand, and Canon's 6; no sample has one.

## The camera's details written, 2026-12-06

The camera's maker, model, lens, aperture, shutter speed, ISO and focal length written ([record 0037](../spec/decisions/0037-the-camera-s-details-written-in-every-place-each-lies-a-raw-file-s-in-its-sidecar.md)), for PhotoMatch's plan step 6.8b. Measured on the planning Mac, a MacBook Air (Mac15,12), Apple M3, 8 GB, macOS 14.3, with ExifTool 13.55 from Homebrew.

- **The tests:** 188 pass with `places`, `cargo test --release --lib --features places`, in 69 s; 5 new: what's typed read, or refused past any camera's; each copy following the value, the APEX values and the 35 mm focal length; every sample JPEG taking each of the seven details, only its copies changed, ExifTool reading them as written, undone byte for byte; a detail removed from every copy; a sidecar taking them and giving them back. The DNG and HEIC tests now take a lens, an aperture, an ISO and a focal length with their other edits, and pass: every other byte of the image the same, undone byte for byte; 305 s and 302 s in a debug build.
- **On copies, with the example,** of the 10 ARWs of `sony-arw/`, the 3 DNGs of `other-makers/` and the 7 JPEGs and 2 HEICs of `image-files/`, 582 MB:

  ```sh
  cargo run --release --example set_camera -- <copies> make Zenit
  ```

  then `model Zenit-E`, `lens Helios 44-2 58mm f/2`, `aperture f/2`, `shutter 1/125`, `iso 400` and `focal 58 mm`: 22 of 22 written each time, 21 for the ISO, one JPEG at 400 already; 2.0 to 2.6 s for the 22. The 12 files 3,151 bytes larger after the seven, the journal 4.4 MB for their 83 writes.
- **What ExifTool reads after:** each value as written, in EXIF, in XMP where the file had it, and in each sidecar, the lens as both `exifEX:LensModel` and `aux:Lens`; `ApertureValue` 2 and `ShutterSpeedValue` 0.008 where the file had them; the 35 mm focal length scaled with the crop, 28 to 58 in the Leica Q2, 26 to 296 in the iPhone 13's; the Ricoh GR IIIx's `StandardOutputSensitivity` 400 with its ISO.
- **Untouched:** each file's image data, by `ImageDataHash` as SHA-256, the same as its original's in 12 of 12; the ARWs byte for byte.
- **ExifTool's `-validate`,** new warnings against the originals: the iPhone 13's JPEG and HEIC, "Bad format (16) for MakerNotes entry 15" and 22, its Apple maker notes read by another table once its maker is Zenit, record 0037's consequence; the Canon 400D's and the Nikon D300's JPEGs, "LensModel requires ExifVersion 0230 or higher", their EXIF being 2.21 and 2.2. ExifTool itself, `exiftool -LensModel=…` on a copy of the 400D's, writes it the same way and gives the same warning; its version is left as the camera wrote it.

## An iPhone's files with its photo, 2026-12-06

An iPhone's adjustments, Live Photo movie and edited render going wherever its photo goes ([record 0038](../spec/decisions/0038-an-iphone-s-files-go-with-its-photo-found-by-apple-s-names-its-edited-render-shown-as-one-with-it.md)), for PhotoMatch's plan step 6.12b. On the planning Mac, a MacBook Air (Mac15,12), Apple M3, 8 GB, macOS 14.3.

- **The tests:** 195 pass with `places`, `cargo test --release --lib --features places`, in 76 s; 7 new, on files made in the test with the owner's files' names: Apple's letters placed and kept through two renames; a photo's `.AAE` files and a Live Photo's movie found, a RAW file's movie not, a name found in the folder's own case; an edited render listed as one with its original, the render without an `.AAE` as a photo of its own; `files_of` giving a Portrait's four files and a Live Photo's two; a Portrait and a Live Photo renamed, `Paris_001.HEIC`, `Paris_E001.heic`, `Paris_001.AAE`, `Paris_O001.AAE`, `Lisbon.HEIC` and `Lisbon.MOV`, the render paired again by its new name, named back, then moved with Keep Both, `IMG_6742-2.HEIC` and `IMG_6742-2.MOV`, and copied whole; a render's new name another file has, taken, and numbered with the photo's.
- **Not yet tried:** whether Photos pairs a Portrait and a Live Photo renamed so, record 0038's assumptions, for the owner.

## A capture time set, 2026-12-11

For PhotoMatch's plan step 6.8c ([record 0040](../spec/decisions/0040-a-capture-time-set-the-time-taken-in-every-copy-the-time-digitized-only-where-missing.md)).

- **`edit::set_time`,** beside `shift_time`: the time taken written in every copy, EXIF's DateTimeOriginal made where missing, with the EXIF block; IFD0's, XMP's and IPTC's where the file holds them; SubSecTimeOriginal removed. EXIF's CreateDate only where neither EXIF nor XMP holds a time digitized. A zone into OffsetTimeOriginal, OffsetTimeDigitized where CreateDate is made, and the XMP and IPTC times. Two helpers in `edit/time.rs`, `xmp_set` and `iptc_set`, keep the zone a copy holds where none is given.
- **The tests,** 202 with `places`, on the planning Mac (MacBook Air, Apple M3, 8 GB, macOS 14.3), with ExifTool 13.55 as a second opinion:
  - every sample JPEG, 8, given `2021-06-15 09:30:00` at `+01:00`: only its times changed, as ExifTool reads them; its time digitized kept where it had one; XMP's and IPTC's copies where it had them; no warning new; the same time again writes nothing; undone and redone byte for byte;
  - a JPEG stripped by ExifTool's `-all=`: an EXIF block made after its JFIF segment, with DateTimeOriginal and CreateDate;
  - a day that doesn't exist, a date alone, hour 25 and a zone of `+5:30` refused, nothing written;
  - the 12 sample DNGs and the HEICs, and the HEIC copies with no Exif item, given the time in the loops of every edit.
- **The example,** `cargo run --release --example set_time -- <copies> "2019-10-04 12:00:00"`, on copies of PhotoMatch's owner's Tumblr JPEGs, 81 files and 28 MB, none with EXIF: 81 written in 3,739 ms, about 46 ms a photo; each gained DateTimeOriginal and CreateDate; the journal 635 KB; peak memory 135 MB (`/usr/bin/time -l`). ExifTool's `-validate` gives the same warnings for each before and after: five or six "required" EXIF tags missing, as they were with no EXIF at all.
- **A DNG's time read, 2026-12-11.** PhotoMatch's self-check gave copies of a Leica M10-R's and a DJI FC4382's DNG a time: the files held it, the grid kept the old one. LibRaw 0.22.3 reads EXIF's 0x9003 and 0x9004 into one timestamp, the last read winning (`src/metadata/exif_gps.cpp`, lines 199 to 201), and 0x9004, the time digitized, which a time set keeps, comes last. The glue (`vendor/rsraw-sys/glue/shot_details.cpp`) now keeps DateTimeOriginal as it keeps SubSecTimeOriginal, from LibRaw's own reading, with no second read of the file; `raw.rs` takes it where it's a real time.
  - `cargo run --release --example shot_details` on `sony-arw`, `other-makers`, `image-files`, `raw-jpeg-pair`, `broken-files`, `older-formats` and `places`, 73 files, before and after: every time the same.
  - Copies of 6 DNGs, the Leica M10-R and Q2, the Ricoh GR IIIx, the DJI FC4382, the Pixel 7 Pro and the iPhone XS, given `2021-06-15 09:30:00` by `set_time`: 6 written in 1,125 ms; each read as `2021-06-15 09:30:00` by `shot_details`; ExifTool reads each one's CreateDate as it was.
  - The DNG loop now checks the time read once set: 202 tests pass with `places`.

## A capture time moved by seconds, 2026-12-12

For PhotoMatch's plan step 6.9, Match Clocks ([record 0041](../spec/decisions/0041-a-capture-time-moved-by-seconds-its-amount-a-type-of-its-own.md)).

- **`Seconds`,** in `sidecar` and re-exported by `edit`: how far a time moves, `Seconds::from_minutes` for minutes. `sidecar::shift_time` counts in seconds; `edit/time.rs` moves EXIF's, XMP's and IPTC's forms by it; an XMP time without seconds gains them only where the move leaves some.
- **The tests,** 204 with `places`, on the planning Mac (MacBook Air, Apple M3, 8 GB, macOS 14.3), in 362 s: the sample loops, JPEG, DNG and HEIC, shift by 1 h 30 min 15 s; two new tests move each form by seconds, across midnight, a year and a leap day, and keep a leap second unmoved.
- **The example,** `cargo run --release --example shift_jpeg -- <copies> 3735 +01:00`, now in seconds, on copies of 8 sample JPEGs from `image-files`, `raw-jpeg-pair`, `other-makers` and `places`, 32.7 MB: 8 written in 759 ms; ExifTool 13.55 reads every DateTimeOriginal 1 h 2 min 15 s later, the iPhone 13's `16:09:25` as `17:11:40`, the zone `+01:00`, IPTC's TimeCreated with it, and no warning.

## A GPS track read from GPX, 2026-12-12

For PhotoMatch's plan step 6.7b, Place from Track ([record 0042](../spec/decisions/0042-a-gps-track-read-from-gpx-and-a-position-found-on-it-by-exiftool-s-rule.md)).

- **`track`:** `Track::read` and `Track::from_gpx`, GPX 1.0 and 1.1 by quick-xml 0.42.0, MIT, already a dependency; `Track::locate`, between two points at most `MAX_GAP` apart, else the nearest within `MAX_OFF`, both 1,800 s, as ExifTool's GeoMaxIntSecs and GeoMaxExtSecs; `parse_time`, an XML Schema `dateTime`. No new dependency.
- **The tests,** 211 with `places`, 7 new, on the planning Mac (MacBook Air, Apple M3, 8 GB, macOS 14.3), in 405 s: times with fractions and offsets, a leap day; GPX 1.1 with a waypoint, metadata, a point with no time, one out of range and an empty segment; GPX 1.0 with its course and speed; prefixed elements and a byte-order mark; KML, text and an empty file refused; a missing file; positions in proportion, at a point, in a long gap, beyond the ends, across two segments never bridged, overlapping tracks, and across 180°.
- **The example,** `cargo run --release --example read_track -- day.gpx --every 1`, on a made-up day in Lisbon, one point a second from 07:00 to 19:00 UTC with a 45-minute break at noon: 40,500 points in 2 segments, 3.9 MB, read in 23 ms; 46,802 moments, one a second from 30 minutes before to 30 minutes after, located in 2 ms, 40,500 between two points, 6,300 at the nearest, 2 none. A moment 20 minutes into the break takes the point before it, 1,201 s away; one an hour before the track, none.

## A copy without details, 2026-12-12

For PhotoMatch's plan step 6.10b, Save Copies Without Details… ([record 0043](../spec/decisions/0043-a-copy-without-details-the-picture-byte-for-byte-with-only-what-shows-it-as-it-is.md)).

- **`edit::save_without_details`,** with `Kept`, `Saved`, `without_details` and `copies_without_details`, in `src/edit/bare.rs`: a JPEG's image segments, ICC profile, Adobe's transform and JFIF without a thumbnail kept, its first image to its end-of-image marker (`jpeg::image_end`), a new EXIF block with only the orientation, the colour space, its gamma and Interop's index, and the tags EXIF requires with them; a HEIC's primary image and its tiles, its item properties, written anew (`heif::bare`, `heif::Image`). The author and copyright through `put_text`, `set_text`'s work on details in memory. The EXIF block gains Interop's directory (`Dir::Interop`). `moving::Placed::copy_made`, for an app to undo a copy made so. No new dependency.
- **The tests,** 216 with `places`, 5 new, on the planning Mac (MacBook Air, Apple M3, 8 GB, macOS 14.3), in 371 s, at most 845 MB: a JPEG with a camera's EXIF, a GPS position, XMP, IPTC in Photoshop's resources, a comment, an ICC profile, Adobe's segment, JFIF with a thumbnail, a Multi-Picture segment, a second image and a trailer, copied with its picture byte for byte, its orientation, Adobe RGB's colour space and "R03" kept, nothing else; the author and copyright kept, each alone; a JPEG with nothing to show given no EXIF; a first image's end past stuffed zeros, restarts, fill bytes and a second scan; a HEIC's grid and tiles kept and its Exif, XMP, gain map and the gain map's XMP gone, from the item list and the bytes.
- **The example,** `cargo run --release --example bare_copies -- <out> ~/Pictures/photomatch-samples`, over every sample JPEG and HEIC, 13 files: 12 copied, 36,888,421 bytes to 36,099,492, in 0.28 s, 4.5 to 35.9 ms each; `Truncated.jpg` refused, "has a segment that reaches past its end", as the edits refuse it. With `--author "Ana Ribeiro" --copyright "© 2024 Ana Ribeiro"`, the same 12, 36,128,434 bytes.
- **ExifTool 13.55 on the copies:** each copy's image data the original's, by its SHA-256 (`-api ImageHashType=SHA256 -ImageDataHash`), 12 of 12, with and without the author; no Make, Model, time, GPS, maker notes, IPTC, XMP or thumbnail, `exiftool -a -G1 -s` listing only the File, JFIF, ICC, Adobe, QuickTime and Meta structure, the orientation, the colour space, its gamma and Interop's index, and the tags EXIF requires; with the author, IFD0's Artist and Copyright and XMP-dc's Creator and Rights too. `-validate`: 22 of 24 OK, the 2 others `ILCE-7M3.JPG`'s copies, missing a colour space as its original does. The ICC profiles keep their own maker and date: Hewlett-Packard's sRGB of 1998, Apple's Display P3 of 2022.

## A time removed, 2026-12-14

For PhotoMatch's plan step 6.8d, Remove Time ([record 0044](../spec/decisions/0044-a-time-removed-every-date-of-a-photo-s-making-the-edit-history-and-maker-notes-kept.md)).

- **`edit::remove_time`,** beside `set_time`: EXIF's DateTime, DateTimeOriginal and DateTimeDigitized, with their three zones and three fractions of a second, from IFD0, the Exif directory and IFD1; GPS's date and time stamps; XMP's `exif:DateTimeOriginal`, `exif:DateTimeDigitized`, `exif:GPSTimeStamp`, `xmp:CreateDate`, `xmp:ModifyDate`, `xmp:MetadataDate`, `photoshop:DateCreated` and `tiff:DateTime`; IPTC's date and time created and digital creation date and time. `None` where none is there. The EXIF block's `Dir::Ifd1`, the thumbnail's directory, found from IFD0's next pointer, is edited only to take a date out.
- **The tests,** 218 with `places`, on the planning Mac (MacBook Air, Apple M3, 8 GB, macOS 14.3), with ExifTool 13.55 as a second opinion:
  - every sample JPEG, 8, given `1987:03:04 05:06:07` in every form ExifTool writes, 20 date tags or more: none left as ExifTool reads it, nor `1987:03:04`, `1987-03-04` or `19870304` in its bytes; every other tag the same; no warning new; the library reading no time; nothing left to remove a second time; undone and redone byte for byte;
  - every sample JPEG as its camera wrote it: its own dates removed, the Sony DSC-RX10's IFD1 ModifyDate among them, every other tag the same;
  - the 12 sample DNGs and the HEICs, and the HEIC copies, have their time removed in the loops of every edit, after it's set: the image data byte for byte, only the dates changed by ExifTool, and each DNG reads no time.
- **The example,** `cargo run --release --example remove_time -- <copies>`:
  - on copies of PhotoMatch's owner's 5 Tumblr JPEGs that hold a time, four of them given one by an AI tool on 2026-12-14, 2.1 MB: 5 written in 273 ms; the journal 39 KB; peak memory 48 MB (`/usr/bin/time -l`); ExifTool reads 15 dates before, 5 after, each an ICC profile's;
  - on copies of 21 sample JPEGs, HEICs and DNGs from `image-files`, `other-makers` and `places`, 313 MB: 21 written in 3,639 ms; the journal 762 KB; peak memory 393 MB; ExifTool reads 202 dates before, and after only those kept: 7 ICC profiles' dates, 5 `xmpMM:History` times, and Pentax's and Sony's maker notes' 4; its two warnings the originals' own.

## A sidecar for every photo, 2026-12-18

For the suite's rule of 2026-12-18, PhotoDev's record 0056 and PhotoMatch's record 0120 ([record 0045](../spec/decisions/0045-a-sidecar-for-every-photo-a-raw-file-s-named-by-its-stem-any-other-s-by-its-whole-name.md)).

- **The names,** from the manuals read 2026-12-18:
  - darktable 5.8's `<basename>.<extension>.xmp`, written on import by default, with Lightroom's `basename.xmp` read but never written ([sidecar files](https://docs.darktable.org/usermanual/stable/en/overview/sidecar-files/sidecar/), [importing sidecar files generated by other applications](https://docs.darktable.org/usermanual/5.8/en/overview/sidecar-files/sidecar-import/));
  - digiKam 9.3.0's default `filename.ext.xmp` ([metadata settings](https://docs.digikam.org/en/setup_application/metadata_settings.html));
  - Adobe's help page refused the fetch (HTTP 403): whether Lightroom Classic reads `IMG_1.DNG.xmp` is untried.
- **`sidecar`:**
  - `has_sidecar`: every photo `photo::is_supported` takes.
  - `edits_in_sidecar`: the old rule, a RAW file but a DNG. It routes metadata edits, the Lightroom digest, `position` and `described`.
  - `path_for`: a RAW file's but a DNG's `DSC01234.xmp`; any other's whole name and `.xmp`; an upper-case `.XMP` already there used.
  - `named_whole`: whether a file is such a sidecar of a photo.
- **`moving`:** a whole-name sidecar renamed and numbered after its photo's new name: `Paris_001.JPG.xmp`, `IMG_1-2.JPG.xmp`.
- **`ratings`:** a rating kept before, with no sidecar, is written at the folder's next `sync`, as a rated RAW file's missing sidecar was.
  - `Ratings::forget` drops the entries of photos gone for good.
  - Found by PhotoMatch's self-check: a copy undone kept its 3 stars. A copy without details later saved at its path, `Burst-A1-2.jpg`, then got `Burst-A1-2.jpg.xmp` with them.
- **The tests,** 222 with `places`, 4 new, on the planning Mac (MacBook Air, Apple M3, 8 GB, macOS 14.3), in 393 s: every photo's sidecar named by the rule, the HEIC and the JPEG of one name kept apart, an upper-case `.XMP` found; a JPEG's rating and tags written and read back, with no Lightroom digest and no details read from it; a JPEG and a DNG renamed, named back, numbered for Keep Both and moved back with their sidecars, a HEIC of the same name and a Lightroom-named `IMG_1.xmp` left; the ratings of a DNG and a JPEG from an older ratings file written out at the first sync, and only once.
