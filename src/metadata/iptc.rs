//! IPTC's Information Interchange Model, as JPEG, TIFF and Photoshop's resources hold it: datasets of
//! a marker, 0x1C, a record, a number and a length, then the data (IIM 4.2, section 1.5). A dataset
//! that repeats, such as the keywords, becomes one field with a list (record 0026).

use serde_json::{Value, json};

use super::tags;
use super::{Field, Found};

/// Reads IPTC datasets that lie at `at` in the file. A second block is the group IPTC2, a third
/// IPTC3, as ExifTool names them.
pub(crate) fn read(data: &[u8], at: u64, found: &mut Found) {
    found.iptc_blocks += 1;
    let group = if found.iptc_blocks == 1 { "IPTC".to_string() } else { format!("IPTC{}", found.iptc_blocks) };
    let utf8 = says_utf8(data);
    let mut i = 0;
    let mut fields: Vec<Field> = Vec::new();
    while i + 5 <= data.len() {
        if data[i] != 0x1C {
            if data[i..].iter().any(|&b| b != 0) {
                found.note("IPTC data with bytes that aren't a dataset; the rest wasn't read.");
            }
            break;
        }
        let (record, dataset) = (data[i + 1], data[i + 2]);
        let mut len = usize::from(u16::from_be_bytes([data[i + 3], data[i + 4]]));
        let mut start = i + 5;
        if len & 0x8000 != 0 {
            // An extended length: the next (len & 0x7FFF) bytes hold the length itself.
            let n = len & 0x7FFF;
            if n == 0 || n > 4 || start + n > data.len() {
                found.note("An IPTC dataset with a length that can't be read.");
                break;
            }
            len = data[start..start + n].iter().fold(0, |v, &b| (v << 8) | usize::from(b));
            start += n;
        }
        let Some(bytes) = data.get(start..start + len) else {
            found.note("An IPTC dataset reaches past its block.");
            break;
        };
        // The record versions are numbers; everything else here is text.
        let value = if dataset == 0 && bytes.len() == 2 { json!(u16::from_be_bytes([bytes[0], bytes[1]])) } else { json!(decode_text(bytes, utf8).trim_end_matches('\0')) };
        match fields.iter_mut().find(|f| f.tag == Some(u32::from(dataset)) && f.name == tags::iptc(record, dataset)) {
            // A dataset seen again: its values become a list.
            Some(field) => match &mut field.value {
                Value::Array(items) => items.push(value),
                other => *other = json!([other.take(), value]),
            },
            None => fields.push(Field { group: group.clone(), tag: Some(u32::from(dataset)), name: tags::iptc(record, dataset), kind: "iptc", count: None, value, at: Some(at + start as u64) }),
        }
        i = start + len;
    }
    found.fields.extend(fields);
}

/// Whether the block's coded character set, dataset 1:90, is UTF-8: ESC % G (IIM 4.2, section
/// 1.5.2, as ISO 2022 names it).
fn says_utf8(data: &[u8]) -> bool {
    data.windows(8).any(|w| w[0] == 0x1C && w[1] == 1 && w[2] == 90 && w[5..8] == [0x1B, b'%', b'G'])
}

/// IPTC's text: UTF-8 if the block says so; else each byte as one character, ISO 8859-1, which
/// keeps every byte for the writer, whatever the encoding was.
fn decode_text(bytes: &[u8], utf8: bool) -> String {
    match (utf8, std::str::from_utf8(bytes)) {
        (true, Ok(text)) => text.to_owned(),
        _ => bytes.iter().map(|&b| char::from(b)).collect(),
    }
}

/// Photoshop's image resources, "8BIM" blocks, as JPEG's APP13 and TIFF's tag 0x8649 hold them;
/// resource 0x0404 is IPTC's.
pub(crate) fn from_photoshop(data: &[u8], at: u64, found: &mut Found) {
    let mut i = 0;
    while i + 12 <= data.len() && &data[i..i + 4] == b"8BIM" {
        let id = u16::from_be_bytes([data[i + 4], data[i + 5]]);
        // A Pascal string, its length byte included, padded to an even size.
        let name_len = usize::from(data[i + 6]);
        let name_size = (1 + name_len + 1) & !1;
        let size_at = i + 6 + name_size;
        let Some(size) = data.get(size_at..size_at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize) else { break };
        let start = size_at + 4;
        let Some(block) = data.get(start..start + size) else {
            found.note("A Photoshop resource reaches past its block.");
            break;
        };
        if id == 0x0404 {
            read(block, at + start as u64, found);
        }
        i = start + ((size + 1) & !1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dataset(record: u8, number: u8, value: &[u8]) -> Vec<u8> {
        let mut d = vec![0x1C, record, number];
        d.extend((value.len() as u16).to_be_bytes());
        d.extend(value);
        d
    }

    #[test]
    fn datasets_become_fields_and_repeats_a_list() {
        let data = [dataset(2, 0, &[0, 4]), dataset(2, 25, b"Paris"), dataset(2, 25, b"Seine"), dataset(2, 116, b"(c) Me")].concat();
        let mut found = Found::default();
        read(&data, 10, &mut found);
        let get = |name: &str| found.fields.iter().find(|f| f.name == name).map(|f| f.value.clone());
        assert_eq!(get("ApplicationRecordVersion"), Some(json!(4)));
        assert_eq!(get("Keywords"), Some(json!(["Paris", "Seine"])));
        assert_eq!(get("CopyrightNotice"), Some(json!("(c) Me")));
        assert!(found.notes.is_empty());
    }

    #[test]
    fn text_is_latin_1_unless_the_block_says_utf_8() {
        let mut found = Found::default();
        read(&dataset(2, 120, b"Caf\xE9"), 0, &mut found);
        assert_eq!(found.fields[0].value, json!("Caf\u{e9}"));
        let utf8 = [dataset(1, 90, b"\x1B%G"), dataset(2, 120, "Café".as_bytes())].concat();
        read(&utf8, 0, &mut found);
        assert_eq!(found.fields.last().unwrap().value, json!("Caf\u{e9}"));
        assert_eq!(found.fields.last().unwrap().group, "IPTC2");
    }

    #[test]
    fn photoshop_resources_lead_to_iptc() {
        let iptc = dataset(2, 5, b"Title");
        let mut data = b"8BIM\x04\x04\0\0".to_vec();
        data.extend((iptc.len() as u32).to_be_bytes());
        data.extend(&iptc);
        let mut found = Found::default();
        from_photoshop(&data, 0, &mut found);
        assert_eq!(found.fields[0].name, "ObjectName");
        assert_eq!(found.fields[0].value, json!("Title"));
    }
}
