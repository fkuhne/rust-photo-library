# 0038. An iPhone's files go with its photo, found by Apple's names; its edited render shown as one with it

- Status: Accepted
- Date: 2026-12-06

## Context

PhotoMatch's owner tried an iPhone 14 Pro's Portrait and Live Photo in Apple's Photos on 2026-12-06 (the inventory, "An iPhone's Portrait and Live Photo in Photos, 2026-12-06"). Sent whole by AirDrop, a Portrait came as `IMG_6594.HEIC` with `IMG_E6594.heic`, the photo as the iPhone renders it once edited, and two property lists, `IMG_6594.AAE` and `IMG_O6594.AAE`, holding the blur's settings; a Live Photo as `IMG_6742.HEIC` and its movie, `IMG_6742.MOV`. `trashing::files_of`, through which Rename, Move, Copy and the Trash go, took a photo with its JPEG and its sidecar only: a HEIC renamed or moved would part from its adjustments and its movie, and the listing showed the render as a photo of its own. The owner, asked the same day, picked each of the options below marked as chosen.

What was known on 2026-12-06:
- **Apple documents none of it.** Search results' summaries of Apple Community threads, the threads not read: Photos pairs an `.AAE` with its photo by the matching name; an `O` added to an `.AAE`'s name kept one from pairing until it was taken out; a render without its `.AAE` imports as a photo of its own; `IMG_E` files appear for a crop as for an edit. A Live Photo's still and movie are joined by the `ContentIdentifier` in both, the names needing to match by some threads and not by others.
- **Lightroom Classic,** by Adobe Community threads' summaries, unread: it takes a `.MOV` and a still of one name as one item, the movie first, unless "Treat JPEG files next to raw files as separate photos" is on.
- **Photo Mechanic,** its Files Preferences page, read on 2026-12-06: files it can't read go with an image "when you rename, move, or copy" it, by the file types ticked under "Manage file associations".
- **What the owner's files hold:** the `.AAE` files' deflated `adjustmentData` names no file and no date (the inventory).

## Decision

**An iPhone's files go with their photo wherever it goes, found by the names Apple gives them: `IMG_6594.AAE` and `IMG_O6594.AAE` beside `IMG_6594.*`, and `IMG_6742.MOV` beside a HEIC or a JPEG of its name. An edited render, `IMG_E6594.*`, is listed as one photo with its original, as a JPEG with its RAW file, where Apple's adjustments lie beside the original. Renamed, each keeps Apple's letter after the new name's last underscore: `Paris_001.HEIC`, `Paris_E001.heic`, `Paris_001.AAE`, `Paris_O001.AAE`.**

- **`apple`:** `lettered(stem, letter)`, Apple's `E` or `O` after the last underscore, or before a name with none; `renamed`, the stem each of a photo's files takes; `files_beside`, a photo's `.AAE` files and its Live Photo's movie, as the folder names them, in capitals or small letters; `adjusted`, whether an `.AAE` lies beside it.
- **`photo::pair`:** an image named as another's render, `IMG_E6594.heic` beside `IMG_6594.HEIC`, becomes that photo's companion where the photo has none yet and is `adjusted`; without an `.AAE`, an `E` in a name is no render, and both are listed.
- **`trashing::files_of`:** the photo, its companion, its sidecar, then its `.AAE` files and its movie; so Rename, Move, Copy, the Trash and their undo take them all, never one alone.
- **`moving::Renaming::to_stem`:** each file by `apple::renamed`; `taken` and `number_taken` look at every new name a photo's files take, a render's too, and Keep Both numbers them alike, `Paris_001-2.HEIC` with `Paris_E001-2.heic`.
- **What it reads:** names alone; nothing in an `.AAE` or a movie.

## Alternatives considered

| Option | Why we didn't choose it |
|---|---|
| Every file of the photo's name, whatever its extension | Takes a camera's `.WAV` memo and `.THM` too, but also any file a photographer named alike; not asked for |
| A list of extensions in an app's settings, as Photo Mechanic | One more setting to explain, for files Apple names one way |
| The render shown, its original going with it | Its thumbnail is what Photos shows, but PhotoMatch shows a RAW file over its JPEG, the camera's file over its render |
| Both listed, as before | A photo moved would take another photo listed beside it |
| The render's and the `O` file's names kept as they are on Rename | Photos would find no render nor original adjustments for the renamed photo, whose name they no longer share |
| Rename refused for an edited photo | It renames everything else; Apple's letters keep the pattern |
| A Live Photo's movie found by its `ContentIdentifier` | Reading a movie's metadata for every photo; Apple names both alike, and Lightroom joins them by name |

## Consequences

- **An iPhone's Portrait and Live Photo** stay whole through Rename, Move, Copy and the Trash, and back.
- **A render listed before as a photo of its own** is now its original's companion: a rating or tag an app kept for the render, by its path, is no longer shown.
- **An app writing a photo's details** can write them into its render as it does into a RAW file's JPEG.
- **Each move, rename or trashing** asks the folder for up to three more names a photo, in capitals then small letters, up to six `stat` calls (computed), and reads the folder once only where an `.AAE` or a movie is there, for its name's case.

## Assumptions to verify

- [x] Photos pairs a renamed photo's `.AAE`, its `O` file and its render, `Paris_001.HEIC`, `Paris_001.AAE`, `Paris_O001.AAE` and `Paris_E001.heic`: PhotoMatch's owner, 2026-12-09, the iPhone 14 Pro's Portrait renamed `Lisbon_001` by PhotoMatch (its files `Lisbon_001.HEIC`, `Lisbon_E001.heic`, `Lisbon_001.AAE`, `Lisbon_O001.AAE`, each byte for byte its original) and imported into a new library of Photos on the Mac: its depth and focus could be changed. The `.AAE` files name no photo inside them, so the names alone pair them.
- [x] Photos plays a Live Photo whose still and movie were renamed together: the same, 2026-12-09, `Lisbon_002.HEIC` and `Lisbon_002.MOV`: it played.

## Sources

- The owner's AirDrop of an iPhone 14 Pro's Portrait and Live Photo, the inventory, 2026-12-06.
- Web searches of 2026-12-06, their summaries only, on Photos pairing `.AAE` and `IMG_E` files, on a Live Photo's pairing, and on Lightroom Classic and Live Photos; among the threads named, `discussions.apple.com/thread/256044626`, `discussions.apple.com/thread/251879470`, `exiftool.org/forum/index.php?msg=83983`.
- Camera Bits, Photo Mechanic's Files Preferences, `docs.camerabits.com/en/support/solutions/articles/48001145359`, read 2026-12-06.
- PhotoMatch's record 0104, the owner's picks.
