# 0042. A GPS track read from GPX, and a position found on it by ExifTool's rule

- Status: Accepted
- Date: 2026-12-12

## Context

PhotoMatch's plan step 6.7b, its record 0112: Place from Track, each photo placed where a GPX track shows the photographer was at the photo's time. Its owner's picks of 2026-12-12 match by ExifTool's rule, with its defaults, and write the latitude and longitude only. The library writes positions already (`edit::set_position`, [0030](0030-a-position-set-in-a-sidecar-or-a-jpeg-its-altitude-removed-towns-found-by-name-and-positions-read-as-pasted.md)), and depends on quick-xml 0.42.0, MIT, for XMP ([0027](0027-xmp-sidecars-edited-as-text-and-a-sidecar-s-time-and-description-read.md)).

Read on 2026-12-12:
- GPX's schemas, [1.1](https://www.topografix.com/GPX/1/1/gpx.xsd) and [1.0](https://www.topografix.com/GPX/1/0/gpx.xsd): `trk`, `trkseg`, `trkpt` with `lat` and `lon` and its `time`, "in Univeral Coordinated Time (UTC), not local time!" (sic), "Fractional seconds are allowed for millisecond timing in tracklogs"; a new segment "for each continuous span of track data"; 1.0's tracks built the same way, under `http://www.topografix.com/GPX/1/0`.
- [ExifTool's geotagging](https://exiftool.org/geotag.html): "linear interpolation is used to determine the GPS position at the time of the image"; GeoMaxIntSecs, "Maximum interpolation time in seconds", and GeoMaxExtSecs, "Maximum extrapolation time in seconds", both 1,800 by default; within GeoMaxExtSecs of the track, "the coordinates of the nearest fix are taken"; beyond it, "Geotagging fails".

## Decision

**`track::Track` reads a GPX file's track points, and `Track::locate` finds a moment's position on them by ExifTool's rule, with its defaults.**

- **Read:** GPX 1.0 and 1.1, by quick-xml, each element by its local name, whatever its prefix. A track point counts with a position in range and a time; a time with an offset is taken at it, one without as UTC. Waypoints, routes and elevations are left out. Each segment is kept in time order; several files make one `Track` through `extend`.
- **Located:** between two points of a segment at most `MAX_GAP`, 1,800 s, apart, the position in proportion to the time, the longitude the short way across 180°; else the nearest point at most `MAX_OFF`, 1,800 s, away; else none. A segment is never bridged. Where segments overlap, the shortest gap wins, then the nearest point.
- **Why a file gave no track:** `NotRead::Unreadable`, `NotGpx` or `NoPoints`, each a sentence for an app to show.
- **`track::parse_time`** reads an XML Schema `dateTime`, for an app's checks.

## Alternatives considered

| Option | Why we didn't choose it |
|---|---|
| The track read in each app | PhotoMatch's, PhotoDev's and PhotoBook's photos are the library's; so is where they were taken |
| A GPX crate | quick-xml is here already; GPX's track points are a few elements |
| The elevation read too | PhotoMatch writes the latitude and longitude only, its owner's pick |
| A segment bridged, as one run | GPX starts a new one where reception was lost |

## Consequences

- **PhotoMatch** reads its tracks through the library, in a new `rev`.
- **An example,** `read_track`, times reading and locating.

## Assumptions to verify

- [x] A day's track is read and located quickly: a made-up day in Lisbon, one point a second, 12 hours with a 45-minute break, 40,500 points in 2 segments, 3.9 MB, read in 23 ms, and 46,802 moments located in 2 ms, on the planning Mac, 2026-12-12 (the inventory, "A GPS track read from GPX, 2026-12-12").
- [ ] A real logger's and a phone app's GPX files read: in PhotoMatch, on its owner's tracks.

## Sources

- PhotoMatch's record 0112 and its owner's picks of 2026-12-12.
- The pages listed under Context, read on 2026-12-12.
- `src/track.rs` and `examples/read_track.rs`.
