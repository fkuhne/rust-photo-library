# 0039. A sidecar says the digest of its RAW file's embedded XMP, as Lightroom's do

- Status: Accepted
- Date: 2026-12-09

## Context

PhotoMatch's owner tried the sidecars this library writes in Lightroom, 2026-12-08 and 09 (PhotoMatch's record 0106 and its notes, `docs/metadata.md`):

- **Lightroom Classic 8.2.1** read the label, the lens and the date of a sidecar, and not its stars. It read the stars of a sidecar it wrote itself, and of ours once it held Lightroom's `photoshop:EmbeddedXMPDigest`; the digest alone was enough, and a made-up one wasn't read.
- **The digest** is the MD5, in 32 capital hex digits, of the XMP packet embedded in the RAW file: Lightroom's `4900BC77CB0DBCA80610989F7ACC9AF8` for a Sony α7 III's ARW is the MD5 of the 4,096 bytes `exiftool -b -xmp` gives. A Sony camera's packet holds `<xmp:Rating>0</xmp:Rating>`, which Lightroom Classic takes over a sidecar that doesn't say it was written for it. Adobe doesn't document the field.
- **The cloud-based Lightroom 10.0.1** read the stars, labels, picks and rejects of our sidecars with or without it.
- **LibRaw** keeps the packet it finds in `idata.xmpdata` and `xmplen` ("pointer to extracted XMP packet"), for TIFF-based files from tag 0x02BC, for a CR3 from its XMP `uuid` box, for a RAF from its JPEG's APP1. In the TIFF and CR3 cases `xmplen` counts a zero byte LibRaw adds; in the RAF case it's the packet's own length (LibRaw 0.22.3's `tiff.cpp`, `cr3_parser.cpp` and `fuji.cpp`).

## Decision

Every sidecar `sidecar` writes carries `photoshop:EmbeddedXMPDigest`, the MD5 of the RAW file's embedded XMP packet, where it has none and the RAW file beside it holds a packet. One already there, Lightroom's or another app's, is never changed.

- **The packet:** `raw::embedded_xmp`, LibRaw's copy, without the zero byte LibRaw adds; byte for byte what ExifTool 13.55 gives, for an ARW, a CR2, a CR3, a NEF, a RAF, an ORF and an RW2 among the samples.
- **The RAW file:** the one beside the sidecar, of its name and any RAW extension that gets a sidecar, in lower or upper case, `sidecar::photo_of`.
- **Where:** every writer, `write` and the six `write_*_fields`, through one `save`.
- **The MD5:** the `md5` crate, 0.8.1, Apache-2.0 OR MIT, no dependencies.

## Alternatives considered

| Option | Why we didn't choose it |
|---|---|
| The packet from tag 0x02BC through `kamadak-exif` | Reads ARW, CR2 and NEF; refuses ORF and RW2, whose headers differ; CR3 and RAF aren't TIFF files |
| `md-5` 0.11.0, RustCrypto's | Brings the `digest` crates for the same digits |
| The digest on Sony's ARW alone | PhotoMatch's owner chose every format, each checked against Lightroom Classic's own sidecar before PhotoMatch ships it |
| Taking the photo's path in each writer | Every caller would change; the sidecar's name gives the photo |

## Consequences

- Lightroom Classic reads the stars of a sidecar written for a RAW file whose camera embeds a rating.
- A write where the sidecar has no digest yet opens the RAW file with LibRaw: 0.3 to 1.0 ms for a Sony ARW on PhotoMatch's planning Mac (its `stages_bench`).
- A sidecar beside no RAW file, or beside one with no packet, gets no digest.

## Assumptions to verify

- [ ] For each format, the digest Lightroom Classic writes is the MD5 of the packet as ExifTool gives it: checked for an ARW only, with Lightroom Classic 8.2.1. A RAF's packet ends with a zero byte of the file's, kept here as ExifTool keeps it.

## Sources

- PhotoMatch's record 0106 and `docs/metadata.md`, the owner's checks of 2026-12-08 and 09.
- LibRaw's data structures: [libraw.org](https://www.libraw.org/node/31), read 2026-12-09; LibRaw 0.22.3's `src/metadata/tiff.cpp`, `cr3_parser.cpp` and `fuji.cpp`, in `vendor/rsraw-sys`.
- `md5` on crates.io, read 2026-12-08.
- The tests `a_sidecar_written_beside_a_samples_raw_file_says_its_embedded_xmps_digest` and `a_digest_already_there_is_kept`.
