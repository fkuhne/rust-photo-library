# 0036. Manual focus, read from each maker's focus mode, and told in place of any point the file keeps

- Status: Accepted
- Date: 2026-12-06

## Context

`focus::point` gave the point a RAW file's camera focused on, or `None` ([0021](0021-the-camera-s-focus-point-from-its-maker-notes-and-whether-the-photo-is-in-focus-there.md), [0022](0022-canon-s-and-nikon-s-focus-points-from-their-af-blocks-nikon-s-named-points-by-the-focus-points-plugin-s-maps.md), [0035](0035-panasonic-s-focus-point-read-from-its-maker-notes-in-the-rw2-s-embedded-jpeg-on-the-sensor-s-frame.md)), which PhotoMatch words as "No focus point in this file". Its owner, on 2026-12-06, about a Lumix S9 file focused by hand: "About the manual focus, if we have the information, yes, say something direct like "manual focus"".

What was known on 2026-12-06:
- **Most makers record the focus mode,** each its own way (ExifTool 13.55's tables, read on the planning Mac), and LibRaw 0.22.3 keeps most of them:

  | Maker | Where | Manual | LibRaw keeps it in |
  |---|---|---|---|
  | Canon | CameraSettings, value 7 | 3 or 6, "Manual Focus (3)" and "(6)" | `shootinginfo.FocusMode` |
  | Sony | several tags, by body | 0, `LIBRAW_SONY_FOCUSMODE_MF`; DMF is 6, Semi-MF 105 | `shootinginfo.FocusMode` |
  | Fujifilm | 0x1021 | 1, "Manual" | `makernotes.fuji.FocusMode` |
  | Olympus, OM System | 0x0301, its first value | 10, "MF"; S-AF+MF is 0 there | `makernotes.olympus.FocusMode[0]`, an older body's 0x100B "Manual" made 10 |
  | Pentax, Ricoh | 0x000D | 3, "Manual"; 0x8003, "Manual (Macro)" | `makernotes.pentax.FocusMode[0]` |
  | Panasonic | 0x0007 | 2, "Manual" | not kept |
  | Nikon | 0x0007, text | "MANUAL"; else "AF-S", "AF-C" and the like | not kept |

  LibRaw starts `shootinginfo.FocusMode` at -1 and its makers' own fields at 0xFFFF (`init_close_utils.cpp`), so that a mode not recorded is never one of these. Asahi's older Pentax codes, where 3 is Infinity, don't arise: LibRaw names no Asahi camera.
- **A file focused by hand may still keep a point:** the D850's AF block a point at the middle, judged "can't tell"; the α9 III's `FocusLocation` at the middle, judged in focus. Neither is where the photographer focused. The S9's records "n/a".
- **The samples, by ExifTool:** manual focus in the D850, the P1000, the α9 III and the PowerShot G1; AF, or no mode, in every other RAW file of `sony-arw`, `other-makers` and `older-formats`. PhotoMatch's owner's S9: PGSS3459 manual, PGSS3458 AF.
- **Nikon's maker notes,** the third kind, which every camera from the D100 on writes, start "Nikon\0\x02", a TIFF header 10 bytes in, its offsets from that header (`MakerNotes.pm`). The metadata reader already finds them in NEF and NRW files, the Exif directory's tag 0x927C, with where they lie: the D850's at 13,500, as ExifTool's `-v3` says.

## Decision

**`focus::recorded` says what a RAW file records of its focus: `Recorded::Point`, `Manual` or `Nothing`. Manual comes first, where the file's focus mode says so, whatever point it keeps. `ThumbCache::focus_point` gives `focus::Found`: the point with its verdict, `Manual` or `Nothing`, kept at the cache's version 4.**

- **Each maker's code** as in the table; LibRaw's fields where it keeps them.
- **Panasonic's** read by `panasonic` with its point, from the same maker notes in one read.
- **Nikon's** read by `nikon`: the maker notes found by the metadata reader, then their directory walked for 0x0007. The byte reading Panasonic's reader had moves to `ifd`, which both use.
- **Not manual:** Sony's DMF and Semi-MF, and Olympus's S-AF+MF, which focus by AF first.
- **`focus::point` stays,** `None` for manual focus, for an app that wants only the point.
- **Not read:** Leica, Samsung, Sigma, Kodak and the other makers, nor Nikon's first two kinds of maker notes, from before the D100.

## Alternatives considered

| Option | Why we didn't choose it |
|---|---|
| Manual focus shown with the point the file keeps | The D850's and the α9 III's middle point isn't where the photographer focused; a box there, judged, would mislead |
| Panasonic alone, as the owner's file is one | The owner asked for it wherever the information is; six makers' files have it, five in LibRaw's own fields |
| LibRaw patched to keep Nikon's and Panasonic's focus mode | A change to vendored C code, kept across LibRaw's releases, for one value each |
| Nikon's maker notes found by a walk of its own, as Panasonic's in the embedded JPEG are | The metadata reader already finds them, in NEF and NRW; one walker fewer to keep right |
| `focus_point` keeping its `Option`, and a second call for manual focus | Two reads of the file and two cache files for one answer |

## Consequences

- **PhotoMatch can say "Manual focus"** and draw no box, once it takes this commit; its call to `focus_point` changes with the type.
- **Every photo's focus is judged once more,** as the cache's version changed: a RAW file's unpacking, about 250 ms, when the photo is next shown with its focus point.
- **A Nikon file's focus mode costs a read of its metadata:** under 10 ms a file for the D850, the Z 8 and the P1000, the reading example's whole run included.

## Assumptions to verify

- [x] Manual focus read exactly where ExifTool reads it, in every RAW sample, and in the owner's S9 file, and its other file's point kept: `focus::tests::the_samples_manual_focus_is_read_where_exiftool_reads_it`, `nikon`'s and `panasonic`'s tests, and `examples/focus_points.rs`, 2026-12-06.
- [ ] Fujifilm's, Olympus's, OM System's, Pentax's and Ricoh's manual focus, and Canon's 6: no sample focused by hand; the codes are ExifTool's.

## Sources

- ExifTool 13.55, read 2026-12-06 on the planning Mac: `Canon.pm`'s CameraSettings, FocusMode at value 7; `FujiFilm.pm`'s 0x1021; `Olympus.pm`'s 0x0301; `Pentax.pm`'s 0x000D; `Panasonic.pm`'s 0x07; `Nikon.pm`'s 0x0007; `MakerNotes.pm`'s `MakerNoteNikon`. And its `-v3` on the D850.
- LibRaw 0.22.3, vendored: `libraw_const.h`'s `LIBRAW_SONY_FOCUSMODEmodes`; `init_close_utils.cpp`; `canon.cpp`, `sony.cpp`, `fuji.cpp`, `olympus.cpp` and `pentax.cpp` where they set the focus mode.
- The samples and PhotoMatch's owner's two S9 files, read by ExifTool and by the examples, 2026-12-06.
