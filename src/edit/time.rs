//! A capture time moved by minutes, in each format a JPEG keeps it: EXIF's `YYYY:MM:DD HH:MM:SS`,
//! XMP's ISO 8601 with its fraction and zone, IPTC's date and time apart (record 0029). Each copy
//! is moved from its own value, keeping its own form; a zone given replaces the one it has.

use crate::sidecar::shift_time;

/// EXIF's `YYYY:MM:DD HH:MM:SS` moved by `minutes`; none if it isn't such a time.
pub(crate) fn exif(text: &str, minutes: i64) -> Option<String> {
    let b = text.as_bytes();
    if b.len() != 19 || b[4] != b':' || b[7] != b':' || b[10] != b' ' {
        return None;
    }
    let iso = format!("{}-{}-{}", &text[0..4], &text[5..7], &text[8..]);
    let moved = shift_time(&iso, minutes)?;
    Some(format!("{}:{}:{}", &moved[0..4], &moved[5..7], &moved[8..]))
}

/// XMP's `YYYY-MM-DDTHH:MM[:SS][.fraction][zone]` moved by `minutes`, its fraction kept, its zone
/// kept or replaced by `zone` (`+05:30`); none for a date alone, which carries no time to move.
pub(crate) fn xmp(text: &str, minutes: i64, zone: Option<&str>) -> Option<String> {
    let b = text.as_bytes();
    if b.len() < 16 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' {
        return None;
    }
    let with_seconds = b.len() >= 19 && b[16] == b':' && b[17].is_ascii_digit() && b[18].is_ascii_digit();
    let (clock, rest) = if with_seconds { (text[11..19].to_string(), &text[19..]) } else { (format!("{}:00", &text[11..16]), &text[16..]) };
    let moved = shift_time(&format!("{} {clock}", &text[0..10]), minutes)?;
    let (fraction, own_zone) = match rest.find(['Z', '+', '-']) {
        Some(at) => rest.split_at(at),
        None => (rest, ""),
    };
    if !fraction.is_empty() && !(fraction.starts_with('.') && fraction[1..].bytes().all(|c| c.is_ascii_digit())) {
        return None;
    }
    let clock = if with_seconds { &moved[11..19] } else { &moved[11..16] };
    Some(format!("{}T{clock}{fraction}{}", &moved[0..10], zone.unwrap_or(own_zone)))
}

/// IPTC's date, `YYYYMMDD`, and time, `HHMMSS` or `HHMMSS±HHMM`, moved together by `minutes`; the
/// time's offset kept, or set to `zone` (`+05:30` becomes `+0530`).
pub(crate) fn iptc(date: &str, time: &str, minutes: i64, zone: Option<&str>) -> Option<(String, String)> {
    let digits = |s: &str| s.bytes().all(|c| c.is_ascii_digit());
    if date.len() != 8 || !digits(date) || time.len() < 6 || !digits(&time[..6]) {
        return None;
    }
    let offset = &time[6..];
    if !(offset.is_empty() || (offset.len() == 5 && (offset.starts_with('+') || offset.starts_with('-')) && digits(&offset[1..]))) {
        return None;
    }
    let moved = shift_time(&format!("{}-{}-{} {}:{}:{}", &date[0..4], &date[4..6], &date[6..8], &time[0..2], &time[2..4], &time[4..6]), minutes)?;
    let offset = match zone {
        Some(z) => z.replace(':', ""),
        None => offset.to_string(),
    };
    Some((moved[0..10].replace('-', ""), format!("{}{}", moved[11..19].replace(':', ""), offset)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_form_moves_and_keeps_its_own_shape() {
        assert_eq!(exif("2017:05:07 18:34:33", 90).as_deref(), Some("2017:05:07 20:04:33"));
        assert_eq!(exif("2017:12:31 23:30:00", 60).as_deref(), Some("2018:01:01 00:30:00"), "across a year");
        assert_eq!(exif("    :  :     :  :  ", 60), None, "a blank time, as some cameras write");
        assert_eq!(xmp("2009-01-24T18:21:27+01:00", -30, None).as_deref(), Some("2009-01-24T17:51:27+01:00"));
        assert_eq!(xmp("2024-10-08T16:09:25.344-07:00", 60, Some("+05:30")).as_deref(), Some("2024-10-08T17:09:25.344+05:30"));
        assert_eq!(xmp("2017-05-07T18:34:33", 0, Some("+05:30")).as_deref(), Some("2017-05-07T18:34:33+05:30"));
        assert_eq!(xmp("2017-05-07T18:34Z", 61, None).as_deref(), Some("2017-05-07T19:35Z"), "no seconds stays so");
        assert_eq!(xmp("2017-05-07", 60, None), None, "a date alone");
        assert_eq!(iptc("20170507", "183433", 90, None), Some(("20170507".into(), "200433".into())));
        assert_eq!(iptc("20170507", "233433+0700", 60, Some("+05:30")), Some(("20170508".into(), "003433+0530".into())));
        assert_eq!(iptc("2017050", "183433", 60, None), None);
    }
}
