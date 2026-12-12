//! A capture time moved by seconds, in each format a JPEG keeps it: EXIF's `YYYY:MM:DD HH:MM:SS`,
//! XMP's ISO 8601 with its fraction and zone, IPTC's date and time apart (record 0029). Each copy
//! is moved from its own value, keeping its own form; a zone given replaces the one it has.

use crate::sidecar::{shift_time, Seconds};

/// EXIF's `YYYY:MM:DD HH:MM:SS` moved `by` so many seconds; none if it isn't such a time.
pub(crate) fn exif(text: &str, by: Seconds) -> Option<String> {
    let b = text.as_bytes();
    if b.len() != 19 || b[4] != b':' || b[7] != b':' || b[10] != b' ' {
        return None;
    }
    let iso = format!("{}-{}-{}", &text[0..4], &text[5..7], &text[8..]);
    let moved = shift_time(&iso, by)?;
    Some(format!("{}:{}:{}", &moved[0..4], &moved[5..7], &moved[8..]))
}

/// XMP's `YYYY-MM-DDTHH:MM[:SS][.fraction][zone]` moved `by` so many seconds, its fraction kept, its
/// zone kept or replaced by `zone` (`+05:30`); none for a date alone, which carries no time to
/// move. A time without seconds stays so, unless the move leaves it some.
pub(crate) fn xmp(text: &str, by: Seconds, zone: Option<&str>) -> Option<String> {
    let b = text.as_bytes();
    if b.len() < 16 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' {
        return None;
    }
    let with_seconds = b.len() >= 19 && b[16] == b':' && b[17].is_ascii_digit() && b[18].is_ascii_digit();
    let (clock, rest) = if with_seconds { (text[11..19].to_string(), &text[19..]) } else { (format!("{}:00", &text[11..16]), &text[16..]) };
    let moved = shift_time(&format!("{} {clock}", &text[0..10]), by)?;
    let (fraction, own_zone) = match rest.find(['Z', '+', '-']) {
        Some(at) => rest.split_at(at),
        None => (rest, ""),
    };
    if !fraction.is_empty() && !(fraction.starts_with('.') && fraction[1..].bytes().all(|c| c.is_ascii_digit())) {
        return None;
    }
    let clock = if with_seconds || &moved[17..19] != "00" { &moved[11..19] } else { &moved[11..16] };
    Some(format!("{}T{clock}{fraction}{}", &moved[0..10], zone.unwrap_or(own_zone)))
}

/// IPTC's date, `YYYYMMDD`, and time, `HHMMSS` or `HHMMSS±HHMM`, moved together `by` so many
/// seconds; the time's offset kept, or set to `zone` (`+05:30` becomes `+0530`).
pub(crate) fn iptc(date: &str, time: &str, by: Seconds, zone: Option<&str>) -> Option<(String, String)> {
    let digits = |s: &str| s.bytes().all(|c| c.is_ascii_digit());
    if date.len() != 8 || !digits(date) || time.len() < 6 || !digits(&time[..6]) {
        return None;
    }
    let offset = &time[6..];
    if !(offset.is_empty() || (offset.len() == 5 && (offset.starts_with('+') || offset.starts_with('-')) && digits(&offset[1..]))) {
        return None;
    }
    let moved = shift_time(&format!("{}-{}-{} {}:{}:{}", &date[0..4], &date[4..6], &date[6..8], &time[0..2], &time[2..4], &time[4..6]), by)?;
    let offset = match zone {
        Some(z) => z.replace(':', ""),
        None => offset.to_string(),
    };
    Some((moved[0..10].replace('-', ""), format!("{}{}", moved[11..19].replace(':', ""), offset)))
}

/// Whether `zone` is a time zone as the writer takes it: `+05:30`, `-03:00`, `+00:00`.
pub(crate) fn zone_ok(zone: &str) -> bool {
    let b = zone.as_bytes();
    b.len() == 6 && (b[0] == b'+' || b[0] == b'-') && b[3] == b':' && [1, 2, 4, 5].iter().all(|&i| b[i].is_ascii_digit()) && &zone[1..3] <= "14" && &zone[4..6] <= "59"
}

/// XMP's time for `at`, `YYYY-MM-DD HH:MM:SS`, as Set Time writes it over `was` (the library's
/// record 0040): to the second, with `zone` where given, else the zone `was` carries, if any.
pub(crate) fn xmp_set(was: &str, at: &str, zone: Option<&str>) -> String {
    let own = was.get(16..).and_then(|rest| rest.find(['Z', '+', '-']).map(|i| &rest[i..])).unwrap_or("");
    format!("{}T{}{}", &at[0..10], &at[11..19], zone.unwrap_or(own))
}

/// IPTC's date and time for `at`, as Set Time writes them over the time `was`: `YYYYMMDD`, and
/// `HHMMSS` with `zone` (`+05:30` becomes `+0530`) where given, else the offset `was` carries.
pub(crate) fn iptc_set(was: Option<&str>, at: &str, zone: Option<&str>) -> (String, String) {
    let own = was.and_then(|t| t.get(6..)).filter(|o| o.len() == 5 && (o.starts_with('+') || o.starts_with('-')) && o[1..].bytes().all(|c| c.is_ascii_digit())).unwrap_or("");
    let offset = zone.map(|z| z.replace(':', "")).unwrap_or_else(|| own.to_string());
    (at[0..10].replace('-', ""), format!("{}{offset}", at[11..19].replace(':', "")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_form_moves_and_keeps_its_own_shape() {
        let m = Seconds::from_minutes;
        assert_eq!(exif("2017:05:07 18:34:33", m(90)).as_deref(), Some("2017:05:07 20:04:33"));
        assert_eq!(exif("2017:12:31 23:30:00", m(60)).as_deref(), Some("2018:01:01 00:30:00"), "across a year");
        assert_eq!(exif("    :  :     :  :  ", m(60)), None, "a blank time, as some cameras write");
        assert_eq!(xmp("2009-01-24T18:21:27+01:00", m(-30), None).as_deref(), Some("2009-01-24T17:51:27+01:00"));
        assert_eq!(xmp("2024-10-08T16:09:25.344-07:00", m(60), Some("+05:30")).as_deref(), Some("2024-10-08T17:09:25.344+05:30"));
        assert_eq!(xmp("2017-05-07T18:34:33", m(0), Some("+05:30")).as_deref(), Some("2017-05-07T18:34:33+05:30"));
        assert_eq!(xmp("2017-05-07T18:34Z", m(61), None).as_deref(), Some("2017-05-07T19:35Z"), "no seconds stays so");
        assert_eq!(xmp("2017-05-07", m(60), None), None, "a date alone");
        assert_eq!(iptc("20170507", "183433", m(90), None), Some(("20170507".into(), "200433".into())));
        assert_eq!(iptc("20170507", "233433+0700", m(60), Some("+05:30")), Some(("20170508".into(), "003433+0530".into())));
        assert_eq!(iptc("2017050", "183433", m(60), None), None);
    }

    #[test]
    fn each_form_moves_by_seconds() {
        let by = Seconds(3735);
        assert_eq!(exif("2017:05:07 18:34:33", by).as_deref(), Some("2017:05:07 19:36:48"), "1 h 2 min 15 s");
        assert_eq!(exif("2017:05:07 18:34:33", Seconds(-34)).as_deref(), Some("2017:05:07 18:33:59"));
        assert_eq!(xmp("2024-10-08T16:09:25.344-07:00", by, None).as_deref(), Some("2024-10-08T17:11:40.344-07:00"), "its fraction kept");
        assert_eq!(xmp("2017-05-07T18:34Z", by, None).as_deref(), Some("2017-05-07T19:36:15Z"), "seconds added where the move leaves some");
        assert_eq!(xmp("2017-05-07T18:34Z", Seconds(120), None).as_deref(), Some("2017-05-07T18:36Z"), "and none where it leaves none");
        assert_eq!(iptc("20170507", "233433+0700", by, None), Some(("20170508".into(), "003648+0700".into())), "across midnight");
    }

    #[test]
    fn a_time_set_keeps_the_zone_it_had_unless_given_one() {
        assert_eq!(xmp_set("2024-10-08T16:09:25.344-07:00", "2021-06-15 09:30:00", None), "2021-06-15T09:30:00-07:00", "its fraction goes");
        assert_eq!(xmp_set("2017-05-07T18:34Z", "2021-06-15 09:30:00", None), "2021-06-15T09:30:00Z");
        assert_eq!(xmp_set("2017-05-07", "2021-06-15 09:30:00", Some("+01:00")), "2021-06-15T09:30:00+01:00");
        assert_eq!(iptc_set(Some("183433+0700"), "2021-06-15 09:30:00", None), ("20210615".into(), "093000+0700".into()));
        assert_eq!(iptc_set(Some("183433"), "2021-06-15 09:30:00", Some("+05:30")), ("20210615".into(), "093000+0530".into()));
        assert!(zone_ok("+05:30") && zone_ok("-03:00") && !zone_ok("+5:30") && !zone_ok("+15:00") && !zone_ok("05:30"));
    }
}
