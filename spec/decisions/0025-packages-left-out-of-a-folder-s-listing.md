# 0025. Packages left out of a folder's listing

- Status: Accepted
- Date: 2026-12-02

## Context

PhotoMatch's owner opened `~/Pictures` on 2026-12-02: its 205 photos held the Photos library's own copies, from inside `Photos Library.photoslibrary/resources/derivatives/`, the same faces several times over, one shown with its path in the photo view. `list` left hidden folders out, but walked into packages, folders macOS shows as one file. PhotoMatch's Folders panel already keeps packages closed, by Apple's `NSURLIsPackageKey`, "true for packaged directories" (PhotoMatch's `folders.rs`, its record 0067). The owner, asked: "yes, skip the Photos library".

## Decision

`list` leaves packages out as it leaves hidden folders out, on a Mac, by `NSURLIsPackageKey`, as Finder takes them; a package opened itself is still listed, as a hidden folder opened itself is.

- **What it leaves out:** the Photos library, Photo Booth's, and any app's package of copies and previews, which are the app's to manage, not the photographer's originals.
- **Elsewhere,** Windows and Linux have no packages, and nothing changes.

## Alternatives considered

| Option | Why we didn't choose it |
|---|---|
| Leave out `.photoslibrary` alone, by its name | Photo Booth's library is a package by its bundle bit, not its name, and other apps keep their copies in packages too |
| List them, as before | The app's copies shown as the photographer's photos, several times over |

## Consequences

- **Easier:** a folder of photos lists the photographer's photos, not an app's store.
- **Harder:** a photographer who keeps originals inside a package must open the package itself. PhotoMatch's Folders panel keeps packages closed, so it's opened from File → Open Folder….
- **Work created:** a test, a Photos library left out of the folder above it and listed when opened itself; one resource lookup for each folder walked, on a Mac.

## Assumptions to verify

- [ ] The lookup for each folder adds no time worth measuring on a large library: unmeasured.

## Sources

- Apple, `NSURLIsPackageKey`; PhotoMatch's `app/src-tauri/src/folders.rs` and its record 0067.
- `src/folder.rs`, its test `leaves_a_photos_library_out_unless_it_s_the_folder_opened`.
