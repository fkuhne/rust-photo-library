//! A position as text, both ways (record 0030): written as XMP's `GPSCoordinate`, `DDD,MM.mmk`
//! (the EXIF 2.32 XMP appendix, as ExifTool's GPS page and its forum quote it), and as EXIF's
//! degrees, minutes and seconds; read from what a photographer pastes: decimal degrees as Google
//! Maps copies them, latitude first; degrees, minutes and seconds with their hemispheres; or a link
//! from Google Maps or Apple Maps.

use crate::photo::Position;

/// `value`, degrees, as XMP writes a GPS coordinate: whole degrees, a comma, minutes to six
/// places, then the hemisphere, `positive` or `negative`: `37,48.490200N`.
pub fn xmp_coordinate(value: f64, positive: char, negative: char) -> String {
    let hemisphere = if value < 0.0 { negative } else { positive };
    // In millionths of a minute, so that rounding carries into the minutes and the degrees.
    let total = (value.abs() * 60.0 * 1_000_000.0).round() as u64;
    let (degrees, rest) = (total / 60_000_000, total % 60_000_000);
    format!("{degrees},{}.{:06}{hemisphere}", rest / 1_000_000, rest % 1_000_000)
}

/// `value`, degrees, as EXIF's three rationals, whole degrees, whole minutes and seconds to four
/// places, and its hemisphere, `positive` or `negative`.
pub(crate) fn exif_rationals(value: f64, positive: char, negative: char) -> ([(u32, u32); 3], char) {
    let hemisphere = if value < 0.0 { negative } else { positive };
    // In ten-thousandths of a second, so that rounding carries.
    let total = (value.abs() * 3600.0 * 10_000.0).round() as u64;
    let (degrees, rest) = (total / 36_000_000, total % 36_000_000);
    ([(degrees as u32, 1), ((rest / 600_000) as u32, 1), ((rest % 600_000) as u32, 10_000)], hemisphere)
}

/// A position in what a photographer pastes or types; none if it isn't one:
/// - decimal degrees, latitude first: `-23.5505, -46.6333`, `48.8584 N 2.2945 E`;
/// - degrees, minutes and seconds, or degrees and minutes: `23°33'01.9"S 46°37'59.9"W`;
/// - a Google Maps link, its pin (`!3d…!4d…`) or else its centre (`@lat,lon`), or a link with
///   `q=`, `ll=`, `sll=`, `center=` or `coordinate=`, as Apple Maps' are.
pub fn parse_position(text: &str) -> Option<Position> {
    let text = text.trim();
    if let (Some(lat), Some(lon)) = (after_marker(text, "!3d"), after_marker(text, "!4d")) {
        return Position::new(lat, lon);
    }
    if text.contains("://") || text.starts_with("maps.") || text.starts_with("www.") {
        if let Some(at) = text.find('@') {
            if let Some(p) = pair(&text[at + 1..]) {
                return Some(p);
            }
        }
        for key in ["ll=", "sll=", "q=", "query=", "center=", "coordinate=", "daddr="] {
            for (i, _) in text.match_indices(key) {
                let starts_param = i == 0 || matches!(text.as_bytes()[i - 1], b'?' | b'&');
                if starts_param {
                    let value = text[i + key.len()..].split('&').next().unwrap_or("").replace("%2C", ",").replace("%2c", ",").replace("%20", " ").replace('+', " ");
                    if let Some(p) = coordinates(&value) {
                        return Some(p);
                    }
                }
            }
        }
        return None;
    }
    coordinates(text)
}

/// The number after `marker`.
fn after_marker(text: &str, marker: &str) -> Option<f64> {
    let rest = &text[text.find(marker)? + marker.len()..];
    let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).unwrap_or(rest.len());
    rest[..end].parse().ok()
}

/// Two decimal numbers at the start of `text`, `lat,lon`.
fn pair(text: &str) -> Option<Position> {
    let mut numbers = text.split(',').take(2).map(|n| n.trim().parse::<f64>().ok());
    Position::new(numbers.next()??, numbers.next()??)
}

#[derive(Debug, PartialEq)]
enum Token {
    Number(f64),
    Hemisphere(char),
    Comma,
}

fn tokens(text: &str) -> Option<Vec<Token>> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_ascii_digit() || c == '-' || c == '+' || c == '.' || c == '−' {
            let mut number = String::new();
            while let Some(&d) = chars.peek() {
                if d.is_ascii_digit() || d == '.' || (number.is_empty() && matches!(d, '-' | '+' | '−')) {
                    number.push(if d == '−' { '-' } else { d });
                    chars.next();
                } else {
                    break;
                }
            }
            out.push(Token::Number(number.parse().ok()?));
            continue;
        }
        chars.next();
        match c.to_ascii_uppercase() {
            'N' | 'S' | 'E' | 'W' => out.push(Token::Hemisphere(c.to_ascii_uppercase())),
            ',' | ';' => out.push(Token::Comma),
            // Degrees, minutes and seconds marks, and spaces, only separate numbers.
            '°' | 'º' | '\'' | '"' | '′' | '″' | '’' | '”' | ' ' | '\t' | '(' | ')' => {}
            _ => return None,
        }
    }
    Some(out)
}

/// Degrees from up to three numbers, degrees, minutes and seconds.
fn degrees(parts: &[f64]) -> Option<f64> {
    let (d, rest) = parts.split_first()?;
    if rest.len() > 2 || rest.iter().any(|&v| !(0.0..60.0).contains(&v)) || (!rest.is_empty() && d.fract() != 0.0) {
        return None;
    }
    let magnitude = d.abs() + rest.first().copied().unwrap_or(0.0) / 60.0 + rest.get(1).copied().unwrap_or(0.0) / 3600.0;
    Some(if d.is_sign_negative() { -magnitude } else { magnitude })
}

/// A latitude and a longitude in text: two groups of numbers, apart by a hemisphere's letter, a
/// comma, or their count alone (2, 4 or 6 numbers).
fn coordinates(text: &str) -> Option<Position> {
    let tokens = tokens(text)?;
    let mut groups: Vec<(Vec<f64>, Option<char>)> = Vec::new();
    let mut current: (Vec<f64>, Option<char>) = (Vec::new(), None);
    let has_letters = tokens.iter().any(|t| matches!(t, Token::Hemisphere(_)));
    let mut pending: Option<char> = None;
    for token in tokens {
        match token {
            Token::Number(n) => {
                if current.0.is_empty() {
                    current.1 = pending.take();
                }
                current.0.push(n);
            }
            Token::Hemisphere(h) => {
                if current.0.is_empty() {
                    pending = Some(h);
                } else if current.1.is_none() {
                    current.1 = Some(h);
                    groups.push(std::mem::take(&mut current));
                } else {
                    groups.push(std::mem::take(&mut current));
                    pending = Some(h);
                }
            }
            Token::Comma => {
                if !current.0.is_empty() {
                    groups.push(std::mem::take(&mut current));
                }
            }
        }
    }
    if !current.0.is_empty() {
        groups.push(current);
    }
    if groups.len() == 1 && !has_letters {
        // No letter and no comma: split the numbers evenly, as `48 51 30 2 17 40`.
        let numbers = groups.pop()?.0;
        if !matches!(numbers.len(), 2 | 4 | 6) {
            return None;
        }
        let (a, b) = numbers.split_at(numbers.len() / 2);
        groups = vec![(a.to_vec(), None), (b.to_vec(), None)];
    }
    let [(lat, lat_h), (lon, lon_h)] = <[_; 2]>::try_from(groups).ok()?;
    let (mut latitude, mut longitude) = (degrees(&lat)?, degrees(&lon)?);
    // Letters given the other way round, longitude first: put back in order.
    if matches!(lat_h, Some('E' | 'W')) && matches!(lon_h, Some('N' | 'S')) {
        return coordinates_from(longitude, lon_h, latitude, lat_h);
    }
    if matches!(lat_h, Some('E' | 'W')) || matches!(lon_h, Some('N' | 'S')) {
        return None;
    }
    if lat_h == Some('S') {
        latitude = -latitude.abs();
    }
    if lon_h == Some('W') {
        longitude = -longitude.abs();
    }
    Position::new(latitude, longitude)
}

fn coordinates_from(latitude: f64, lat_h: Option<char>, longitude: f64, lon_h: Option<char>) -> Option<Position> {
    let latitude = if lat_h == Some('S') { -latitude.abs() } else { latitude };
    let longitude = if lon_h == Some('W') { -longitude.abs() } else { longitude };
    Position::new(latitude, longitude)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(p: Option<Position>, latitude: f64, longitude: f64) -> bool {
        p.is_some_and(|p| (p.latitude - latitude).abs() < 1e-5 && (p.longitude - longitude).abs() < 1e-5)
    }

    #[test]
    fn a_coordinate_is_written_as_xmp_and_exif_have_it() {
        assert_eq!(xmp_coordinate(37.808167, 'N', 'S'), "37,48.490020N");
        assert_eq!(xmp_coordinate(-122.475722, 'E', 'W'), "122,28.543320W");
        assert_eq!(xmp_coordinate(9.9999999999, 'N', 'S'), "10,0.000000N", "rounding carries into the degrees");
        let lat = xmp_coordinate(-23.5505, 'N', 'S');
        let back = xmp_toolkit::xmp_gps::exif_latitude_to_decimal(&lat).unwrap();
        assert!((back + 23.5505).abs() < 1e-7, "Adobe's toolkit reads it back: {lat} as {back}");
        assert_eq!(exif_rationals(37.808167, 'N', 'S'), ([(37, 1), (48, 1), (294_012, 10_000)], 'N'));
        assert_eq!(exif_rationals(-0.5, 'E', 'W'), ([(0, 1), (30, 1), (0, 10_000)], 'W'));
        assert_eq!(exif_rationals(59.99999999, 'N', 'S').0[0], (60, 1), "rounding carries");
    }

    #[test]
    fn positions_are_read_as_photographers_paste_them() {
        assert!(near(parse_position("-23.5505, -46.6333"), -23.5505, -46.6333), "Google Maps' right click");
        assert!(near(parse_position("48.8584 2.2945"), 48.8584, 2.2945));
        assert!(near(parse_position("48.8584° N, 2.2945° E"), 48.8584, 2.2945));
        assert!(near(parse_position("23°33'01.9\"S 46°37'59.9\"W"), -(23.0 + 33.0 / 60.0 + 1.9 / 3600.0), -(46.0 + 37.0 / 60.0 + 59.9 / 3600.0)), "Google's degrees, minutes and seconds");
        assert!(near(parse_position("N 37° 48.490' W 122° 28.543'"), 37.0 + 48.490 / 60.0, -(122.0 + 28.543 / 60.0)), "letters first, degrees and minutes");
        assert!(near(parse_position("2°17′40″E 48°51′30″N"), 48.0 + 51.0 / 60.0 + 30.0 / 3600.0, 2.0 + 17.0 / 60.0 + 40.0 / 3600.0), "longitude first, by its letters");
        assert!(near(parse_position("https://www.google.com/maps/place/Eiffel+Tower/@48.8583701,2.2919064,17z/data=!3m1!4b1!4m6!3m5!1s0x0:0x0!8m2!3d48.8583701!4d2.2944813"), 48.8583701, 2.2944813), "Google's pin, not its centre");
        assert!(near(parse_position("https://www.google.com/maps/@-22.9519,-43.2105,15z"), -22.9519, -43.2105), "Google's centre");
        assert!(near(parse_position("https://maps.apple.com/?ll=50.894967,4.341626&q=Atomium"), 50.894967, 4.341626), "Apple's Map Links");
        assert!(near(parse_position("https://maps.apple.com/place?coordinate=35.6586%2C139.7454&name=Tokyo%20Tower"), 35.6586, 139.7454));
        assert!(near(parse_position("https://www.google.com/maps?q=-33.8568,151.2153"), -33.8568, 151.2153));
        for not in ["Paris", "", "12", "95, 10", "10, 190", "0, 0", "1 2 3", "48°61' N 2° E", "https://example.com/page", "48.85 N 2.29 S"] {
            assert_eq!(parse_position(not), None, "{not:?}");
        }
    }
}
