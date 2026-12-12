# 0041. A capture time moved by seconds, its amount a type of its own

- Status: Accepted
- Date: 2026-12-12

## Context

PhotoMatch's plan step 6.9, its record 0111: Match Clocks, a camera's clock matched to a phone's from two photos of the same moment, or a time typed for a photo of a clock. Its owner's pick of 2026-12-12 matches to the second. `sidecar::shift_time` and `edit::shift_time` ([0028](0028-a-sidecar-s-capture-time-shifted-into-every-time-field-and-put-back-as-it-was.md), [0029](0029-a-jpeg-s-details-written-into-the-file-edited-where-they-lie-checked-then-put-in-its-place-undone-from-a-journal.md)) moved a time by whole minutes, an `i64`.

Read on 2026-12-11 and 12:
- [ExifTool's geotagging](https://exiftool.org/geotag.html): a camera's clock found "32 seconds slow" from a photo of a GPS display; fractional seconds allowed.
- Rust's API guidelines, [C-NEWTYPE](https://rust-lang.github.io/api-guidelines/type-safety.html): "Newtypes can statically distinguish between different interpretations of an underlying type", its example miles and kilometres.

## Decision

**A capture time moves by `Seconds`, a type of its own, in `sidecar::shift_time` and `edit::shift_time`.** `Seconds(i64)`, later or, below zero, earlier; `Seconds::from_minutes` for an amount in minutes. A caller that passed minutes no longer compiles, rather than moving a photo sixty times less.

- **Every form moves by seconds:** EXIF's `YYYY:MM:DD HH:MM:SS`, XMP's ISO 8601 with its fraction and zone kept, IPTC's date and time together.
- **An XMP time without seconds** stays so, unless the move leaves it some: `18:34` moved by 1 h 2 min 15 s is `19:36:15`.
- **A leap second, `:60`,** stays as it is when nothing moves, as callers check a time by moving it by `Seconds(0)`; it counts as `:59` otherwise.
- `edit::Seconds` is the same type, re-exported.

## Alternatives considered

| Option | Why we didn't choose it |
|---|---|
| The `i64` kept, its unit changed to seconds | A caller passing minutes would still compile, and move photos sixty times less |
| `std::time::Duration` | Never below zero; a shift earlier would need a second argument |
| A second function beside the old one, by seconds | Two ways to do one thing |

## Consequences

- **PhotoMatch** passes Shift Time's minutes through `Seconds::from_minutes`, and Match Clocks' seconds as they are, in a new `rev`.
- **The tests** shift every sample by 1 h 30 min 15 s, so that every form moves by seconds too.

## Assumptions to verify

- [x] Every form moves by seconds, and nothing else changes: 204 tests pass with `places`, 2 new, the sample loops shifting by 1 h 30 min 15 s; 8 sample JPEGs shifted by 3,735 s with the example, ExifTool reading each time 1 h 2 min 15 s later, with no warning, 2026-12-12.

## Sources

- PhotoMatch's record 0111 and its owner's picks of 2026-12-12.
- The pages under Context.
- `src/sidecar.rs`, `src/edit/time.rs`, `src/edit/mod.rs`, `examples/shift_jpeg.rs`.
