# 0028. A sidecar's capture time shifted into every time field, and put back as it was

- Status: Accepted
- Date: 2026-12-04

## Context

PhotoMatch's plan step 6.5, its record 0095: Shift Time for RAW files, the new time in each one's sidecar ([0027](0027-xmp-sidecars-edited-as-text-and-a-sidecar-s-time-and-description-read.md)). Read on 2026-12-04, community reports only, as neither Adobe nor Capture One documents the fields: Lightroom Classic's Edit Capture Time changes `exif:DateTimeOriginal` and `xmp:CreateDate`, and Lightroom seems to prefer `photoshop:DateCreated`; Photo Mechanic's Adjust Capture Times updates the digitized time too; Capture One mishandles a zone's offset in a sidecar's date. PhotoMatch's owner picked: every time field, the zone only where the photographer sets one, one shift for every photo, and undo as ratings have it.

## Decision

**`sidecar::time_fields` reads a sidecar's `exif:DateTimeOriginal`, `photoshop:DateCreated`, `xmp:CreateDate` and `exif:DateTimeDigitized` as written, through `xmp_text`, as the toolkit takes the last for an alias of the third; `with_time` sets a time, its fraction and zone in the first three, and in the fourth where it's there; `write_time_fields` writes them, or removes those `None`, all else kept; `shift_time` moves a `YYYY-MM-DD HH:MM:SS` time by minutes, on the calendar alone. `Ratings::edit_sidecar` runs such an edit under the lock rating writes take, and keeps the new stamp.**

## Alternatives considered

| Option | Why we didn't choose it |
|---|---|
| `exif:DateTimeOriginal` alone | An app reading `photoshop:DateCreated` first would show the old time |
| The time through the toolkit | It merges `exif:DateTimeDigitized` into `xmp:CreateDate`, so the fields couldn't be put back as they were |
| Shift by a date library | No dependency for a few lines of the proleptic Gregorian calendar (Howard Hinnant's `days_from_civil`) |

## Consequences

- **Undo writes the fields back as they were,** absent ones removed.
- **An edit and a rating never write one sidecar at once.**
- **Undo can leave a sidecar with no property,** when the shift made it: Adobe's toolkit refuses such a packet (`XmpMetaElementMissing`), so `parse` reads it as empty when `xmp_text` finds a packet there (2026-12-04, found by PhotoMatch's self-check on its `nested` folder).

## Assumptions to verify

- [ ] Lightroom Classic and Capture One show the shifted time from these fields: PhotoMatch's plan step 5.3.

## Sources

- PhotoMatch's record 0095 and its notes; Adobe Community and Capture One's community threads named there, read 2026-12-04.
