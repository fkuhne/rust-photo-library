//! A GPS track log read from GPX, and a photo's position found on it by the photo's time (record
//! 0042, PhotoMatch's plan step 6.7b).
//!
//! - **GPX 1.0 and 1.1,** their track points: `trk`, `trkseg`, `trkpt` with `lat` and `lon`, and its
//!   `time`, which GPX 1.1's schema says is "in Univeral Coordinated Time (UTC), not local time!",
//!   fractional seconds allowed (topografix.com/GPX/1/1/gpx.xsd, read on 2026-12-12). A time
//!   with an offset is taken at that offset; one without, as UTC. Elements are matched by their
//!   local names, whatever prefix the file gives them. Waypoints, routes and elevations are left out.
//! - **A segment is a run the logger recorded without a break:** GPX starts a new one where
//!   reception was lost, so a position is never worked out between two segments.
//! - **ExifTool's rule, its defaults** (exiftool.org/geotag.html, read on 2026-12-12): between two
//!   points of a segment at most [`MAX_GAP`] apart, the position in proportion to the time; else the
//!   nearest point, if it is at most [`MAX_OFF`] from the time; else none.

use std::path::Path;

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

use crate::photo::Position;

/// The longest gap between two points, in seconds, across which a position is worked out in
/// between: ExifTool's GeoMaxIntSecs, 1,800 by default.
pub const MAX_GAP: f64 = 1800.0;

/// The farthest a time may lie from the nearest point, in seconds, for that point to be taken,
/// beyond a track's ends or in a longer gap: ExifTool's GeoMaxExtSecs, 1,800 by default.
pub const MAX_OFF: f64 = 1800.0;

/// A point of a track: when, in seconds since 1970-01-01 UTC, and where.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub time: f64,
    pub at: Position,
}

/// A track log's points, in segments, each in time order. Several files read make one track.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Track {
    pub segments: Vec<Vec<Point>>,
}

/// Where a time falls on a track.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Located {
    /// Between two points of a segment `gap` seconds apart, at most [`MAX_GAP`]: the position in
    /// between, in proportion to the time; a point's own where the time is its.
    Between { at: Position, gap: f64 },
    /// The nearest point, `off` seconds from the time, at most [`MAX_OFF`]: beyond a segment's
    /// ends, or in a longer gap.
    Nearest { at: Position, off: f64 },
}

impl Located {
    /// The position found.
    pub fn at(&self) -> Position {
        match self {
            Located::Between { at, .. } | Located::Nearest { at, .. } => *at,
        }
    }
}

/// Why a file gave no track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotRead {
    /// The file can't be opened or read, with the system's words.
    Unreadable(String),
    /// It isn't GPX: not XML, or its outermost element isn't `gpx`.
    NotGpx,
    /// It is GPX, but none of its track points has both a position and a time.
    NoPoints,
}

impl std::fmt::Display for NotRead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NotRead::Unreadable(cause) => write!(f, "can't be read: {cause}"),
            NotRead::NotGpx => f.write_str("isn't a GPX file"),
            NotRead::NoPoints => f.write_str("holds no track points with a time"),
        }
    }
}

impl std::error::Error for NotRead {}

impl Track {
    /// A GPX file's track.
    pub fn read(path: &Path) -> Result<Track, NotRead> {
        let bytes = std::fs::read(path).map_err(|e| NotRead::Unreadable(e.to_string()))?;
        Track::from_gpx(&String::from_utf8_lossy(&bytes))
    }

    /// The track of a GPX file's text: every track point with a position and a time, by segment,
    /// each segment in time order.
    pub fn from_gpx(text: &str) -> Result<Track, NotRead> {
        let mut reader = Reader::from_str(text.trim_start_matches('\u{feff}'));
        reader.config_mut().trim_text(true);
        let mut track = Track::default();
        let mut segment: Vec<Point> = Vec::new();
        let mut root = false;
        // The track point being read: its position, and its time once read.
        let mut point: Option<(Option<Position>, Option<f64>)> = None;
        let mut in_time = false;
        loop {
            let event = reader.read_event().map_err(|_| NotRead::NotGpx)?;
            match &event {
                Event::Start(e) | Event::Empty(e) => {
                    let empty = matches!(event, Event::Empty(_));
                    let name = local(e);
                    if !root {
                        if name != "gpx" {
                            return Err(NotRead::NotGpx);
                        }
                        root = true;
                        continue;
                    }
                    match name.as_str() {
                        "trkseg" => finish(&mut track, &mut segment),
                        "trkpt" => {
                            point = Some((position_of(e), None));
                            if empty {
                                point = None;
                            }
                        }
                        "time" if point.is_some() && !empty => in_time = true,
                        _ => {}
                    }
                }
                Event::Text(t) if in_time => {
                    if let Some((_, time)) = point.as_mut() {
                        *time = parse_time(t.as_ref());
                    }
                }
                Event::End(e) => match local_end(e.name().as_ref()) {
                    "time" => in_time = false,
                    "trkpt" => {
                        if let Some((Some(at), Some(time))) = point.take() {
                            segment.push(Point { time, at });
                        }
                    }
                    "trkseg" | "trk" => finish(&mut track, &mut segment),
                    _ => {}
                },
                Event::Eof => break,
                _ => {}
            }
        }
        if !root {
            return Err(NotRead::NotGpx);
        }
        finish(&mut track, &mut segment);
        if track.segments.is_empty() {
            return Err(NotRead::NoPoints);
        }
        Ok(track)
    }

    /// Another track's segments added to this one's, as from several files.
    pub fn extend(&mut self, other: Track) {
        self.segments.extend(other.segments);
    }

    /// How many points it has.
    pub fn points(&self) -> usize {
        self.segments.iter().map(Vec::len).sum()
    }

    /// Its first and last times, in seconds since 1970 UTC; none if it has no points.
    pub fn span(&self) -> Option<(f64, f64)> {
        let first = self.segments.iter().filter_map(|s| s.first()).map(|p| p.time).reduce(f64::min)?;
        let last = self.segments.iter().filter_map(|s| s.last()).map(|p| p.time).reduce(f64::max)?;
        Some((first, last))
    }

    /// Where `time`, in seconds since 1970 UTC, falls on the track, by ExifTool's rule: between
    /// two points at most [`MAX_GAP`] apart, the position in between; else the nearest point at most
    /// [`MAX_OFF`] away; else none. Where segments overlap, the shortest gap wins, then the nearest
    /// point.
    pub fn locate(&self, time: f64) -> Option<Located> {
        if !time.is_finite() {
            return None;
        }
        let mut between: Option<(f64, Position)> = None;
        let mut nearest: Option<(f64, Position)> = None;
        for segment in &self.segments {
            let i = segment.partition_point(|p| p.time < time);
            if let Some(p) = segment.get(i).filter(|p| p.time == time) {
                between = Some((0.0, p.at));
                continue;
            }
            if i > 0 && i < segment.len() {
                let (a, b) = (segment[i - 1], segment[i]);
                let gap = b.time - a.time;
                if gap <= MAX_GAP && between.is_none_or(|(g, _)| gap < g) {
                    between = Some((gap, in_between(a, b, time)));
                }
            }
            for p in [i.checked_sub(1).and_then(|j| segment.get(j)), segment.get(i)].into_iter().flatten() {
                let off = (p.time - time).abs();
                if off <= MAX_OFF && nearest.is_none_or(|(o, _)| off < o) {
                    nearest = Some((off, p.at));
                }
            }
        }
        match (between, nearest) {
            (Some((gap, at)), _) => Some(Located::Between { at, gap }),
            (None, Some((off, at))) => Some(Located::Nearest { at, off }),
            (None, None) => None,
        }
    }
}

/// A segment ended: kept, in time order, if it has points.
fn finish(track: &mut Track, segment: &mut Vec<Point>) {
    if !segment.is_empty() {
        let mut points = std::mem::take(segment);
        points.sort_by(|a, b| a.time.total_cmp(&b.time));
        track.segments.push(points);
    }
}

/// An element's name without its prefix.
fn local(e: &BytesStart) -> String {
    e.local_name().as_ref().to_string()
}

/// An end tag's name without its prefix.
fn local_end(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// A track point's position, from its `lat` and `lon`; none where either is missing or out of range.
fn position_of(e: &BytesStart) -> Option<Position> {
    let (mut lat, mut lon) = (None, None);
    for a in e.attributes().flatten() {
        let value = a.value.trim().parse::<f64>().ok();
        match a.key.local_name().as_ref() {
            "lat" => lat = value,
            "lon" => lon = value,
            _ => {}
        }
    }
    Position::new(lat?, lon?)
}

/// The position at `time` between `a` and `b`, in proportion; the longitude the short way round,
/// across 180°.
fn in_between(a: Point, b: Point, time: f64) -> Position {
    let f = (time - a.time) / (b.time - a.time);
    let mut east = b.at.longitude - a.at.longitude;
    if east > 180.0 {
        east -= 360.0;
    } else if east < -180.0 {
        east += 360.0;
    }
    let mut longitude = a.at.longitude + east * f;
    if longitude > 180.0 {
        longitude -= 360.0;
    } else if longitude < -180.0 {
        longitude += 360.0;
    }
    Position { latitude: a.at.latitude + (b.at.latitude - a.at.latitude) * f, longitude }
}

/// An XML Schema `dateTime`, `2026-07-01T12:34:56.5Z` or with an offset, `+01:00`, in seconds since
/// 1970 UTC; without a zone, as UTC, which GPX's times are.
pub fn parse_time(text: &str) -> Option<f64> {
    let t = text.trim();
    let b = t.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || !matches!(b[10], b'T' | b't' | b' ') || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let num = |r: std::ops::Range<usize>| t.get(r).filter(|s| s.bytes().all(|c| c.is_ascii_digit())).and_then(|s| s.parse::<i64>().ok());
    let (y, mo, d, h, mi, s) = (num(0..4)?, num(5..7)?, num(8..10)?, num(11..13)?, num(14..16)?, num(17..19)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 24 || mi > 59 || s > 60 {
        return None;
    }
    let mut rest = &t[19..];
    let mut fraction = 0.0;
    if let Some(after) = rest.strip_prefix('.') {
        let digits = after.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        fraction = format!("0.{}", &after[..digits]).parse().ok()?;
        rest = &after[digits..];
    }
    let offset = match rest {
        "" | "Z" | "z" => 0,
        _ => {
            let (sign, hhmm) = match rest.as_bytes()[0] {
                b'+' => (1, &rest[1..]),
                b'-' => (-1, &rest[1..]),
                _ => return None,
            };
            let (oh, om) = hhmm.split_once(':').unwrap_or((hhmm.get(..2)?, hhmm.get(2..)?));
            let (oh, om) = (oh.parse::<i64>().ok()?, om.parse::<i64>().ok()?);
            if oh > 14 || om > 59 {
                return None;
            }
            sign * (oh * 3600 + om * 60)
        }
    };
    let seconds = days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + s - offset;
    Some(seconds as f64 + fraction)
}

/// Days from 1970-01-01, by Howard Hinnant's `days_from_civil`.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2000-01-01T00:00:00Z.
    const Y2K: f64 = 946_684_800.0;

    fn at(latitude: f64, longitude: f64) -> Position {
        Position { latitude, longitude }
    }

    #[test]
    fn a_time_is_read_with_its_fraction_and_offset() {
        assert_eq!(parse_time("2000-01-01T00:00:00Z"), Some(Y2K));
        assert_eq!(parse_time("2000-01-01T00:00:00"), Some(Y2K), "no zone: UTC, as GPX's are");
        assert_eq!(parse_time("2000-01-01T01:00:00+01:00"), Some(Y2K));
        assert_eq!(parse_time("1999-12-31T19:30:00-0430"), Some(Y2K));
        assert_eq!(parse_time(" 2000-01-01T00:00:00.250Z\n"), Some(Y2K + 0.25));
        assert_eq!(parse_time("2026-07-01T12:00:00Z"), Some(1_782_907_200.0));
        assert_eq!(parse_time("2024-02-29T00:00:00Z"), Some(1_709_164_800.0), "a leap day");
        for bad in ["", "2000-01-01", "2000-13-01T00:00:00Z", "2000-01-01T00:00:00.Z", "2000-01-01T00:00:00 UTC", "yesterday"] {
            assert_eq!(parse_time(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_gpx_1_1_track_is_read_by_segment_in_time_order() {
        let gpx = r#"<?xml version="1.0" encoding="UTF-8"?>
<gpx version="1.1" creator="test" xmlns="http://www.topografix.com/GPX/1/1">
  <metadata><time>2026-07-01T08:00:00Z</time></metadata>
  <wpt lat="1" lon="1"><time>2026-07-01T08:00:00Z</time></wpt>
  <trk><name>Walk</name>
    <trkseg>
      <trkpt lat="38.7139" lon="-9.1394"><ele>45.2</ele><time>2026-07-01T10:00:10Z</time></trkpt>
      <trkpt lat="38.7100" lon="-9.1300"><ele>40</ele><time>2026-07-01T10:00:00.5Z</time></trkpt>
      <trkpt lat="38.7" lon="-9.1"/>
      <trkpt lat="95" lon="0"><time>2026-07-01T10:00:20Z</time></trkpt>
      <trkpt lat="38.7" lon="-9.1"><time>never</time></trkpt>
    </trkseg>
    <trkseg>
      <trkpt lat="38.72" lon="-9.15"><time>2026-07-01T11:00:00+01:00</time></trkpt>
    </trkseg>
    <trkseg/>
  </trk>
</gpx>"#;
        let track = Track::from_gpx(gpx).unwrap();
        let ten = 1_782_907_200.0 - 2.0 * 3600.0;
        assert_eq!(track.segments.len(), 2, "the empty segment left out");
        assert_eq!(track.segments[0], vec![Point { time: ten + 0.5, at: at(38.71, -9.13) }, Point { time: ten + 10.0, at: at(38.7139, -9.1394) }]);
        assert_eq!(track.segments[1], vec![Point { time: ten, at: at(38.72, -9.15) }]);
        assert_eq!(track.points(), 3);
        assert_eq!(track.span(), Some((ten, ten + 10.0)));
    }

    #[test]
    fn a_gpx_1_0_track_and_one_with_prefixes_are_read() {
        let v10 = r#"<gpx version="1.0" xmlns="http://www.topografix.com/GPX/1/0"><trk><trkseg>
            <trkpt lat="-23.5505" lon="-46.6333"><ele>760</ele><time>2026-07-01T12:00:00Z</time><course>90</course><speed>1.2</speed></trkpt>
        </trkseg></trk></gpx>"#;
        assert_eq!(Track::from_gpx(v10).unwrap().segments, vec![vec![Point { time: 1_782_907_200.0, at: at(-23.5505, -46.6333) }]]);
        let prefixed = "\u{feff}<g:gpx xmlns:g=\"http://www.topografix.com/GPX/1/1\"><g:trk><g:trkseg><g:trkpt lat=\"10\" lon=\"20\"><g:time>2026-07-01T12:00:00Z</g:time></g:trkpt></g:trkseg></g:trk></g:gpx>";
        assert_eq!(Track::from_gpx(prefixed).unwrap().points(), 1);
    }

    #[test]
    fn a_file_that_isnt_gpx_or_has_no_times_says_so() {
        assert_eq!(Track::from_gpx(r#"<kml xmlns="http://www.opengis.net/kml/2.2"><Document/></kml>"#), Err(NotRead::NotGpx));
        assert_eq!(Track::from_gpx("not xml at all"), Err(NotRead::NotGpx));
        assert_eq!(Track::from_gpx(""), Err(NotRead::NotGpx));
        assert_eq!(Track::from_gpx(r#"<gpx><trk><trkseg><trkpt lat="1" lon="2"><ele>3</ele></trkpt></trkseg></trk></gpx>"#), Err(NotRead::NoPoints));
        assert!(matches!(Track::read(Path::new("/no/such/track.gpx")), Err(NotRead::Unreadable(_))));
    }

    fn track(segments: &[&[(f64, f64, f64)]]) -> Track {
        Track { segments: segments.iter().map(|s| s.iter().map(|&(time, la, lo)| Point { time, at: at(la, lo) }).collect()).collect() }
    }

    #[test]
    fn a_time_is_located_by_exiftools_rule() {
        let t = track(&[&[(0.0, 10.0, 20.0), (100.0, 11.0, 22.0), (100.0 + MAX_GAP + 1.0, 50.0, 50.0), (10_000.0, 60.0, 60.0)]]);
        assert_eq!(t.locate(25.0), Some(Located::Between { at: at(10.25, 20.5), gap: 100.0 }), "in proportion");
        assert_eq!(t.locate(100.0), Some(Located::Between { at: at(11.0, 22.0), gap: 0.0 }), "a point's own");
        // A gap longer than 30 minutes: the nearest point, if it's within 30 minutes.
        assert_eq!(t.locate(400.0), Some(Located::Nearest { at: at(11.0, 22.0), off: 300.0 }));
        assert_eq!(t.locate(1800.0), Some(Located::Nearest { at: at(50.0, 50.0), off: 101.0 }));
        // Before and after the track.
        assert_eq!(t.locate(-MAX_OFF), Some(Located::Nearest { at: at(10.0, 20.0), off: MAX_OFF }));
        assert_eq!(t.locate(-MAX_OFF - 1.0), None);
        assert_eq!(t.locate(10_000.0 + MAX_OFF + 0.5), None);
        // In the middle of a long gap, more than 30 minutes from either end.
        let far = track(&[&[(0.0, 1.0, 1.0), (4.0 * 3600.0, 2.0, 2.0)]]);
        assert_eq!(far.locate(2.0 * 3600.0), None);
        assert_eq!(far.locate(f64::NAN), None);
    }

    #[test]
    fn segments_are_never_bridged_and_the_shortest_gap_wins() {
        // Two segments 60 s apart: a time between them takes the nearest end, not a position between.
        let t = track(&[&[(0.0, 1.0, 1.0), (10.0, 1.0, 1.0)], &[(70.0, 3.0, 3.0), (80.0, 3.0, 3.0)]]);
        assert_eq!(t.locate(30.0), Some(Located::Nearest { at: at(1.0, 1.0), off: 20.0 }));
        assert_eq!(t.locate(55.0), Some(Located::Nearest { at: at(3.0, 3.0), off: 15.0 }));
        // Two files' segments overlapping: the one with the closer points.
        let mut both = track(&[&[(0.0, 0.0, 10.0), (1000.0, 0.0, 20.0)]]);
        both.extend(track(&[&[(400.0, 5.0, 5.0), (600.0, 7.0, 5.0)]]));
        assert_eq!(both.locate(500.0), Some(Located::Between { at: at(6.0, 5.0), gap: 200.0 }));
    }

    #[test]
    fn a_position_between_two_points_goes_the_short_way_across_180_degrees() {
        let t = track(&[&[(0.0, 0.0, 179.0), (100.0, 0.0, -179.0)]]);
        let Some(Located::Between { at: p, .. }) = t.locate(75.0) else { panic!("between") };
        assert!((p.longitude - -179.5).abs() < 1e-9, "{p:?}");
    }
}
