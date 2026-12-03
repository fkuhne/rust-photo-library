"""Compares `metadata::read` with ExifTool's listing of the same files (record 0026; from PhotoExif's
plan step 1.2 and its record 0010).

    cargo build --release --example read_metadata
    python3 -I scripts/compare_exiftool.py [--cache <exiftool.json>] target/release/examples/read_metadata <results.json> <folder>...

For each photo in the folders (XMP sidecars and notes left out), it runs the reader, and
`exiftool -json -G1 -a -u -n -D` once for them all, and compares the fields of the groups both list: IFD0 and its
chain, ExifIFD, GPS, InteropIFD, SubIFD, XMP-* and IPTC. ExifTool's other groups, the makers' own
notes it decodes and its file and composite tags, aren't the reader's to list (record 0026).

A field matches by its group and tag number, or for XMP by its group and its name as ExifTool
flattens structures ("exif:Flash/exif:Fired" is FlashFired). Values compare token by token, numbers
to a relative 1e-6. With -n, ExifTool still converts a few values, by the EXIF standard's own
definitions, and the same conversions are made to ours before comparing: ApertureValue and
MaxApertureValue to an f-number, 2^(Av/2); ShutterSpeedValue to seconds, 2^(-Tv); GPS's latitudes
and longitudes to degrees; GPSTimeStamp to seconds of the day.

Some values ExifTool shows its own way, and these are counted apart, as "shown differently", not
as the same nor as different: a block of bytes on either side, where ExifTool says "(Binary data
N bytes)" or the reader `{"bytes": n}`; a value ExifTool converts beyond the standard's own
definitions (`CONVERTED` below); and a rational over 0, which ExifTool shows as "inf" or "undef"
and the reader as null. XMP's and IPTC's dates, XMP's rationals and its booleans are compared after
writing them as ExifTool does.

The reader's `JpgFromRaw:` groups, the EXIF of the JPEG inside a Panasonic RW2, are compared only
where the RW2's own directories lack the field: ExifTool lists one of the two.

XMP is compared property by property: ExifTool gives a list of structures one entry for each item,
the reader one value, a list; both are taken whole, in their order.

It prints a table by file type, and writes every difference to <results.json>. Where a field of
EXIF's directories matches by its number, its name is compared with ExifTool's too, and each pair
of names that differ is listed once: ExifTool's names aren't always the standard's (it says
ModifyDate where TIFF says DateTime), so the list is read by eye against the standards. With --cache,
ExifTool's listing is kept in that file and read from it the next time. It only reads the photos.
It needs ExifTool on the PATH; ExifTool is never shipped (record 0026).
"""

import json
import math
import re
import subprocess
import sys
import time
from collections import Counter, defaultdict
from pathlib import Path

COMPARED = ("IFD", "ExifIFD", "GPS", "InteropIFD", "SubIFD", "XMP-", "IPTC")
# Tags that hold a block of another kind, which the reader lists by its size and reads as what it
# is, and ExifTool doesn't list as a field: maker notes, XMP, IPTC, Photoshop's resources, DNG's
# private data, Print Image Matching, Panasonic's embedded JPEG.
BLOCKS = {0x927C, 0x02BC, 0x83BB, 0x8649, 0x8773, 0xC634, 0xC4A5, 0x002E}
# Tags whose value ExifTool converts even with -n, beyond the standard's own definitions: EXIF's
# CFAPattern decoded; a thumbnail's or a JPEG's offset given from the file's start, not the TIFF
# header's; Canon's CR2 CFA pattern; Panasonic's ISO multipliers divided by 256, and a byte list
# shown as text.
CONVERTED = {0xA302, 0x0201, 0xC5E0, 0x0018, 0x0019, 0x001A, 0x0039}


def compared(group):
    if group == "IFD" or not group.startswith(COMPARED):
        return False
    return not group.startswith("IFD") or group[3:].isdigit()


def tokens(value):
    """A value as a list of tokens: words and numbers, lists flattened; a block as ('bytes', n)."""
    if value is None:
        return []
    if isinstance(value, dict):
        return [("bytes", value.get("bytes"))] if "bytes" in value else [json.dumps(value, sort_keys=True)]
    if isinstance(value, list):
        return [t for v in value for t in tokens(v)]
    if isinstance(value, bool):
        return [str(value)]
    if isinstance(value, (int, float)):
        return [value]
    text = str(value).strip()
    if text.startswith("(Binary data ") and " bytes" in text:
        return [("bytes", int(text[len("(Binary data "):].split()[0].rstrip(",")))]
    return text.split()


def number(t):
    if isinstance(t, (int, float)) and not isinstance(t, bool):
        return float(t)
    try:
        return float(t)
    except (TypeError, ValueError):
        return None


ISO_DATE = re.compile(r"^(\d{4})-(\d{2})-(\d{2})(?:T(\d{2}:\d{2}(?::\d{2}(?:\.\d+)?)?))?(Z|[+-]\d{2}:\d{2})?$")
RATIONAL = re.compile(r"^-?\d+/\d+$")


def as_exiftool(value):
    """An XMP value as ExifTool's -n writes it: dates with colons, rationals divided, booleans."""
    if isinstance(value, list):
        return [as_exiftool(v) for v in value]
    if not isinstance(value, str):
        return value
    m = ISO_DATE.match(value)
    if m:
        date = f"{m[1]}:{m[2]}:{m[3]}"
        if m[4]:
            date += " " + m[4]
        return date + (m[5] or "")
    if value.split() and all(RATIONAL.match(v) for v in value.split()):
        out = [int(n) / int(d) if int(d) else v for v, (n, d) in ((v, v.split("/")) for v in value.split())]
        return out[0] if len(out) == 1 else out
    if value in ("True", "False", "true", "false"):
        return value.lower() == "true"
    return value


def digits(value):
    return "".join(c for c in str(value) if c.isdigit())


def kind_of_difference(kind, group, key, ours, theirs):
    """ "same", "shown differently" or "different"."""
    if group.startswith("XMP-"):
        theirs = as_exiftool(theirs)
    if same(ours, theirs):
        return "same"
    if kind in ("rw2", "raw") and group == "IFD0":
        # Panasonic's IFD0 gives TIFF's numbers its own meanings, which ExifTool decodes.
        return "shown differently"
    if group.startswith("XMP-") and isinstance(ours, list) and not isinstance(theirs, list) and any(same(o, theirs) for o in tokens(ours) + list(ours)):
        # A list within a list of structures, which ExifTool gives as one of its items.
        return "shown differently"
    blocks = any(isinstance(t, tuple) for t in tokens(ours) + tokens(theirs))
    if blocks or (isinstance(key, int) and key in CONVERTED and not group.startswith("XMP")):
        return "shown differently"
    if ours is None and theirs in ("inf", "undef"):
        return "shown differently"
    our_tokens = tokens(ours)
    if isinstance(ours, list) and None in ours:
        return "shown differently"
    if isinstance(ours, list) and all(isinstance(b, int) and 0 <= b < 256 for b in ours) and isinstance(theirs, str):
        # Bytes ExifTool shows as hex, or as empty text when all are 0.
        if theirs.lower() == bytes(ours).hex() or (theirs == "" and not any(ours)):
            return "shown differently"
    del our_tokens
    if group == "IPTC" and digits(ours) and digits(ours) == digits(theirs):
        return "same"
    return "different"


def same(a, b):
    ta, tb = tokens(a), tokens(b)
    if len(ta) != len(tb):
        return False
    for x, y in zip(ta, tb):
        nx, ny = number(x), number(y)
        if nx is not None and ny is not None:
            if not math.isclose(nx, ny, rel_tol=1e-6, abs_tol=1e-9):
                return False
        elif str(x) != str(y):
            return False
    return True


def converted(group, tag, value):
    """Ours, as ExifTool's -n gives the tags it still converts."""
    try:
        exif_like = not group.startswith(("GPS", "Interop", "IPTC", "XMP"))
        if exif_like and tag in (0x9202, 0x9205) and value is not None:
            return 2 ** (float(value) / 2)
        if exif_like and tag == 0x9201 and value is not None:
            return 2 ** (-float(value))
        if group == "GPS" and tag in (0x02, 0x04, 0x14, 0x16) and isinstance(value, list) and len(value) == 3:
            return value[0] + value[1] / 60 + value[2] / 3600
        if group == "GPS" and tag == 0x07 and isinstance(value, list) and len(value) == 3:
            return value[0] * 3600 + value[1] * 60 + value[2]
    except (TypeError, ValueError):
        pass
    return value


def exiftool_time(group, tag, value):
    """ExifTool's GPSTimeStamp, "h:m:s", as seconds of the day."""
    if group == "GPS" and tag == 0x07 and isinstance(value, str) and value.count(":") == 2:
        h, m, s = value.split(":")
        return float(h) * 3600 + float(m) * 60 + float(s)
    return value


def flatten(name, value):
    """An XMP property as ExifTool names its tags: structures' fields joined to the name, each
    word capitalised, a list of structures giving each field's values as a list."""
    local = name.split(":")[-1]
    head = local[:1].upper() + local[1:]
    out = {}
    if isinstance(value, dict):
        for k, v in value.items():
            out.update(flatten(head + k.split(":")[-1][:1].upper() + k.split(":")[-1][1:], v))
        return {k: v for k, v in out.items()}
    if isinstance(value, list) and value and all(isinstance(v, dict) for v in value):
        merged = defaultdict(list)
        for item in value:
            for k, v in flatten(head, item).items():
                merged[k].append(v)
        return dict(merged)
    if isinstance(value, list) and len(value) == 1:
        value = value[0]
    return {head: value}


APEX_XMP = {"aperturevalue": lambda v: 2 ** (v / 2), "maxaperturevalue": lambda v: 2 ** (v / 2), "shutterspeedvalue": lambda v: 2 ** (-v)}


def ours_by_key(reply):
    """Our fields, as {(group, key): [values]}; and the blocks, which aren't compared."""
    fields, inner, blocks = defaultdict(list), defaultdict(list), 0
    for f in reply.get("fields", []):
        group = f["group"]
        target = fields
        if group.startswith("JpgFromRaw:"):
            group, target = group.split(":", 1)[1], inner
        if not compared(group):
            continue
        if f.get("tag") in BLOCKS and group.startswith(("IFD", "ExifIFD", "SubIFD")):
            blocks += 1
            continue
        if f.get("type") == "xmp":
            for k, v in flatten(f["name"], f["value"]).items():
                v = as_exiftool(v)
                if k.lower() in APEX_XMP and isinstance(v, (int, float)):
                    v = APEX_XMP[k.lower()](v)
                target[(group, k.lower())].append(v)
        else:
            target[(group, f["tag"])].append(converted(group, f["tag"], f["value"]))
    for key, values in inner.items():
        fields.setdefault(key, values)
    # XMP whole, property by property.
    for key in [k for k in fields if k[0].startswith("XMP-")]:
        fields[key] = [fields[key] if len(fields[key]) > 1 else fields[key][0]]
    return fields, blocks


def theirs_by_key(pairs):
    fields = defaultdict(list)
    for key, entry in pairs:
        # The pairs keep ExifTool's duplicates; each entry is itself a list of pairs.
        entry = dict(entry) if isinstance(entry, list) else entry
        if ":" not in key or not isinstance(entry, dict):
            continue
        group, name = key.split(":", 1)
        if not compared(group):
            continue
        if group.startswith("XMP-"):
            # ExifTool's ID for an XMP tag is the property's own name, which it may rename.
            ident = entry.get("id") if isinstance(entry.get("id"), str) else name
            fields[(group, ident.split(":")[-1].lower())].append(entry.get("val"))
            continue
        elif isinstance(entry.get("id"), int):
            if entry["id"] in BLOCKS and group.startswith(("IFD", "ExifIFD", "SubIFD")):
                continue
            fields[(group, entry["id"])].append(exiftool_time(group, entry["id"], entry.get("val")))
    for key in [k for k in fields if k[0].startswith("XMP-")]:
        fields[key] = [fields[key] if len(fields[key]) > 1 else fields[key][0]]
    return fields


def main():
    if len(sys.argv) < 4:
        sys.exit(__doc__)
    args = sys.argv[1:]
    cache = None
    if args[:1] == ["--cache"]:
        cache, args = Path(args[1]), args[2:]
    if len(args) < 3:
        sys.exit(__doc__)
    cli, results_path, folders = args[0], Path(args[1]), [Path(f) for f in args[2:]]
    photos = sorted(p for folder in folders for p in folder.rglob("*") if p.is_file() and p.suffix.lower() not in (".xmp", ".md") and not p.name.startswith("."))
    # ExifTool once for every photo, as starting Perl for each one costs seconds.
    if cache and cache.exists():
        listing = cache.read_text()
    else:
        listing = subprocess.run(["exiftool", "-json", "-G1", "-a", "-u", "-n", "-D", *map(str, photos)], capture_output=True, text=True).stdout
        if cache:
            cache.write_text(listing)
    exiftool = {}
    for pairs in json.loads(listing or "[]", object_pairs_hook=lambda p: p):
        source = dict(pairs).get("SourceFile")
        exiftool[str(Path(source))] = pairs
    rows = defaultdict(Counter)
    differences, missing, extra, failures, times, notes, names = [], Counter(), Counter(), [], [], Counter(), Counter()
    for photo in photos:
        kind = photo.suffix.lower().lstrip(".")
        started = time.perf_counter()
        run = subprocess.run([cli, str(photo)], capture_output=True, text=True)
        times.append((time.perf_counter() - started, photo.name))
        if run.returncode != 0:
            failures.append((str(photo), run.stdout.strip() or run.stderr.strip()))
            rows[kind]["failed"] += 1
            continue
        reply = json.loads(run.stdout)
        for n in reply.get("notes", []):
            notes[n] += 1
        pairs = exiftool.get(str(photo), [])
        ours, blocks = ours_by_key(reply)
        theirs = theirs_by_key(pairs)
        # Names, by number, for EXIF's directories.
        our_names = {(f["group"], f["tag"]): f["name"] for f in reply.get("fields", []) if f.get("type") != "xmp" and isinstance(f.get("tag"), int) and compared(f["group"])}
        for key, entry in pairs:
            entry = dict(entry) if isinstance(entry, list) else entry
            if ":" not in key or not isinstance(entry, dict) or not isinstance(entry.get("id"), int):
                continue
            group, name = key.split(":", 1)
            ours_name = our_names.get((group, entry["id"]))
            if ours_name and not group.startswith(("XMP-", "IPTC")) and ours_name != name:
                names[(f"0x{entry['id']:04X}", ours_name, name)] += 1
        row = rows[kind]
        row["files"] += 1
        row["format " + reply["format"]] += 1
        row["blocks"] += blocks
        for key, their_values in theirs.items():
            our_values = ours.get(key, [])
            row["exiftool"] += len(their_values)
            for i, theirs_value in enumerate(their_values):
                if i >= len(our_values):
                    row["missing"] += 1
                    missing[(kind, key[0], str(key[1]))] += 1
                    continue
                row["found"] += 1
                verdict = kind_of_difference(kind, key[0], key[1], our_values[i], theirs_value)
                row[verdict] += 1
                if verdict != "same":
                    differences.append({"photo": photo.name, "verdict": verdict, "group": key[0], "key": key[1], "ours": our_values[i], "exiftool": theirs_value})
        for key, our_values in ours.items():
            surplus = len(our_values) - len(theirs.get(key, []))
            if surplus > 0:
                row["extra"] += surplus
                extra[(kind, key[0], str(key[1]), photo.name)] += surplus

    print("| Type | Files | ExifTool's fields | Found | Same value | Shown differently | Different | Missing | Ours only | Failed |")
    print("|---|---|---|---|---|---|---|---|---|---|")
    total = Counter()
    for kind in sorted(rows):
        r = rows[kind]
        total.update(r)
        print(f"| {kind} | {r['files']} | {r['exiftool']} | {r['found']} | {r['same']} | {r['shown differently']} | {r['different']} | {r['missing']} | {r['extra']} | {r['failed']} |")
    t = total
    print(f"| **All** | {t['files']} | {t['exiftool']} | {t['found']} | {t['same']} | {t['shown differently']} | {t['different']} | {t['missing']} | {t['extra']} | {t['failed']} |")
    times.sort()
    print(f"\nread: {len(times)} files, median {times[len(times) // 2][0] * 1000:.0f} ms, slowest {times[-1][0] * 1000:.0f} ms ({times[-1][1]}), the CLI's start included")
    results_path.write_text(json.dumps({
        "rows": rows, "failures": failures,
        "missing": [[*k, n] for k, n in missing.most_common()],
        "extra": [[*k, n] for k, n in extra.most_common()],
        "differences": differences, "notes": notes.most_common(),
        "times": [[round(s, 4), name] for s, name in times],
        "names": [[*k, n] for k, n in sorted(names.items())],
    }, indent=1, default=str))
    print(f"names: {len(names)} pairs differ from ExifTool's, by tag number")
    for (tag, ours, theirs), n in sorted(names.items()):
        print(f"  {tag}  ours {ours:32} ExifTool {theirs}  ({n})")
    print(f"details in {results_path}")


if __name__ == "__main__":
    main()
