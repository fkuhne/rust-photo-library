//! An XMP packet, parsed by Adobe's XMP Toolkit, through `xmp_toolkit`, already in the build for
//! the sidecars (record 0026). Each top-level property becomes a field in the group `XMP-<prefix>`,
//! as ExifTool names them; its value is text, or a list or a set of named values for arrays and
//! structures.

use serde_json::{Map, Value};
use xmp_toolkit::{FromStrOptions, IterOptions, XmpErrorType, XmpMeta};

use super::{Field, Found};

/// Reads an XMP packet that lies at `at` in the file.
pub(crate) fn read(packet: &[u8], at: u64, found: &mut Found) {
    let text = String::from_utf8_lossy(packet);
    let text = text.trim_end_matches(['\0', ' ', '\n', '\r', '\t']);
    // An empty packet, as Hasselblad's 3FR holds, `<x:xmpmeta …></x:xmpmeta>`, has nothing to read.
    if !text.contains("rdf:RDF") {
        return;
    }
    // The toolkit reads damaged XML as an empty packet, unless it's told to require `x:xmpmeta`
    // (PhotoMatch's record 0014); a packet may also be a bare `rdf:RDF`, which is read as it is.
    let options = if text.contains("<x:xmpmeta") { FromStrOptions::default().require_xmp_meta() } else { FromStrOptions::default() };
    let meta = match XmpMeta::from_str_with_options(text, options) {
        Ok(meta) => meta,
        // The toolkit finds no `x:xmpmeta` in a packet with no property, as one is left when its
        // last property is removed (record 0032): a packet still, by the text editor's reading, so
        // read as empty, as the sidecars are. Text that isn't one stays a note.
        Err(e) if e.error_type == XmpErrorType::XmpMetaElementMissing && crate::xmp_text::Packet::parse(text.to_string()).is_ok() => match XmpMeta::from_str_with_options(text, FromStrOptions::default()) {
            Ok(meta) => meta,
            Err(e) => {
                found.note(format!("An XMP packet couldn't be read: {e}."));
                return;
            }
        },
        Err(e) => {
            found.note(format!("An XMP packet couldn't be read: {e}."));
            return;
        }
    };
    // Each top-level property, in the order the packet gives them: (group, name, value).
    let mut tops: Vec<(String, String, Value)> = Vec::new();
    for property in meta.iter(IterOptions::default().omit_qualifiers()) {
        let value = &property.value;
        if value.is_schema_node() || value.is_array() || value.is_struct() || property.name.is_empty() {
            continue;
        }
        let steps = path(&property.name);
        let Some(Step::Name(top)) = steps.first() else { continue };
        let prefix = XmpMeta::namespace_prefix(&property.schema_ns).map_or_else(|| "unknown".to_string(), |p| p.trim_end_matches(':').to_string());
        let group = format!("XMP-{prefix}");
        let index = match tops.iter().position(|(g, n, _)| *g == group && n == top) {
            Some(index) => index,
            None => {
                tops.push((group, top.clone(), Value::Null));
                tops.len() - 1
            }
        };
        insert(&mut tops[index].2, &steps[1..], Value::String(value.value.clone()));
    }
    // The packet's own attributes, as ExifTool lists them: the toolkit that wrote it, and what
    // it describes, when that isn't empty.
    for (group, name, attribute) in [("XMP-x", "x:xmptk", "x:xmptk="), ("XMP-rdf", "rdf:about", "rdf:about=")] {
        if let Some(value) = attribute_value(text, attribute).filter(|v| !v.is_empty()) {
            tops.insert(0, (group.to_string(), name.to_string(), Value::String(value)));
        }
    }
    // The toolkit merges each alias into the property it stands for, keeping one value where the
    // two differ (its `XMPMeta.cpp`, `RegisterAlias`): what it merged is named in a note.
    let merged: Vec<&str> = ALIASES.iter().copied().filter(|alias| text.contains(&format!("{alias}=")) || text.contains(&format!("<{alias}>"))).collect();
    if !merged.is_empty() {
        found.note(format!("Adobe's XMP Toolkit merges aliases into the properties they stand for, so the packet's {} {} listed under {} own name only.", merged.join(", "), if merged.len() == 1 { "is" } else { "are" }, if merged.len() == 1 { "its" } else { "their" }));
    }
    for (group, name, value) in tops {
        found.fields.push(Field { group, tag: None, name, kind: "xmp", count: None, value, at: Some(at) });
    }
}

/// The aliases Adobe's XMP Toolkit registers, with the prefixes their namespaces usually have
/// (`XMPCore/source/XMPMeta.cpp`, lines 637 to 679, in `xmp_toolkit` 1.12.1).
const ALIASES: [&str; 35] = [
    "xmp:Author", "xmp:Authors", "xmp:Description", "xmp:Format", "xmp:Keywords", "xmp:Locale", "xmp:Title", "xmpRights:Copyright",
    "pdf:Author", "pdf:BaseURL", "pdf:CreationDate", "pdf:Creator", "pdf:ModDate", "pdf:Subject", "pdf:Title",
    "photoshop:Author", "photoshop:Caption", "photoshop:Copyright", "photoshop:Keywords", "photoshop:Marked", "photoshop:Title", "photoshop:WebStatement",
    "tiff:Artist", "tiff:Copyright", "tiff:DateTime", "exif:DateTimeDigitized", "tiff:ImageDescription", "tiff:Software",
    "png:Author", "png:Copyright", "png:CreationTime", "png:Description", "png:ModificationTime", "png:Software", "png:Title",
];

/// The first value of an XML attribute, `name="value"` or `name='value'`, as written.
fn attribute_value(text: &str, name: &str) -> Option<String> {
    let rest = &text[text.find(name)? + name.len()..];
    let quote = rest.chars().next().filter(|c| *c == '"' || *c == '\'')?;
    let value = &rest[1..];
    Some(value[..value.find(quote)?].to_string())
}

#[derive(Debug, PartialEq, Eq)]
enum Step {
    Name(String),
    Index(usize),
}

/// A property's path, as the toolkit writes it: `dc:subject[2]`, `exif:Flash/exif:Fired`.
fn path(name: &str) -> Vec<Step> {
    let mut steps = Vec::new();
    for part in name.split('/') {
        let (head, mut rest) = part.split_once('[').map_or((part, ""), |(h, r)| (h, r));
        if !head.is_empty() {
            steps.push(Step::Name(head.to_string()));
        }
        while let Some((index, after)) = rest.split_once(']') {
            if let Ok(i) = index.parse() {
                steps.push(Step::Index(i));
            }
            rest = after.strip_prefix('[').unwrap_or(after);
        }
    }
    steps
}

/// Puts `leaf` at `steps` within `node`, making lists and sets of named values on the way.
fn insert(node: &mut Value, steps: &[Step], leaf: Value) {
    let Some(step) = steps.first() else {
        *node = leaf;
        return;
    };
    match step {
        Step::Name(key) => {
            if !node.is_object() {
                *node = Value::Object(Map::new());
            }
            if let Value::Object(map) = node {
                insert(map.entry(key.clone()).or_insert(Value::Null), &steps[1..], leaf);
            }
        }
        Step::Index(i) => {
            if !node.is_array() {
                *node = Value::Array(Vec::new());
            }
            if let Value::Array(items) = node {
                let i = (*i).max(1);
                if items.len() < i {
                    items.resize(i, Value::Null);
                }
                insert(&mut items[i - 1], &steps[1..], leaf);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const PACKET: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
      <rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:exif="http://ns.adobe.com/exif/1.0/"
        xmp:Rating="3">
        <dc:subject><rdf:Bag><rdf:li>Paris</rdf:li><rdf:li>Seine</rdf:li></rdf:Bag></dc:subject>
        <dc:title><rdf:Alt><rdf:li xml:lang="x-default">Bridge</rdf:li></rdf:Alt></dc:title>
        <exif:Flash rdf:parseType="Resource"><exif:Fired>False</exif:Fired><exif:Mode>2</exif:Mode></exif:Flash>
      </rdf:Description></rdf:RDF></x:xmpmeta>"#;

    #[test]
    fn a_packet_becomes_one_field_for_each_property() {
        let mut found = Found::default();
        read(PACKET.as_bytes(), 100, &mut found);
        let get = |group: &str, name: &str| found.fields.iter().find(|f| f.group == group && f.name == name).map(|f| f.value.clone());
        assert_eq!(get("XMP-xmp", "xmp:Rating"), Some(json!("3")));
        assert_eq!(get("XMP-dc", "dc:subject"), Some(json!(["Paris", "Seine"])));
        assert_eq!(get("XMP-dc", "dc:title"), Some(json!(["Bridge"])));
        assert_eq!(get("XMP-exif", "exif:Flash"), Some(json!({"exif:Fired": "False", "exif:Mode": "2"})));
        assert!(found.fields.iter().all(|f| f.at == Some(100)));
    }

    #[test]
    fn an_empty_packet_gives_nothing_and_no_note() {
        let mut found = Found::default();
        read(b"<x:xmpmeta xmlns:x='adobe:ns:meta/'></x:xmpmeta>", 0, &mut found);
        assert!(found.fields.is_empty() && found.notes.is_empty());
    }

    #[test]
    fn the_packet_s_toolkit_is_listed() {
        let mut found = Found::default();
        read(PACKET.replace("xmlns:x=\"adobe:ns:meta/\"", "xmlns:x=\"adobe:ns:meta/\" x:xmptk=\"XMP Core 6.0.0\"").as_bytes(), 0, &mut found);
        assert_eq!(found.fields[0].name, "x:xmptk");
        assert_eq!(found.fields[0].value, json!("XMP Core 6.0.0"));
    }

    #[test]
    fn an_alias_the_toolkit_merges_is_noted() {
        let mut found = Found::default();
        read(PACKET.replace("xmp:Rating=\"3\"", "xmp:Rating=\"3\" xmp:CreateDate=\"2009-02-09\" exif:DateTimeDigitized=\"2009-01-28\"").as_bytes(), 0, &mut found);
        assert!(found.fields.iter().all(|f| f.name != "exif:DateTimeDigitized"));
        assert!(found.notes.iter().any(|n| n.contains("exif:DateTimeDigitized")), "{:?}", found.notes);
    }

    /// A packet whose last property was removed, its descriptions left empty, reads as empty, its
    /// toolkit still listed, and no note (record 0032).
    #[test]
    fn a_packet_with_no_property_left_reads_as_empty() {
        let emptied = "<?xpacket begin='\u{feff}' id='W5M0MpCehiHzreSzNTczkc9d'?>\n<x:xmpmeta xmlns:x='adobe:ns:meta/' x:xmptk='Image::ExifTool 13.55'>\n<rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>\n <rdf:Description rdf:about=''\n  xmlns:exif='http://ns.adobe.com/exif/1.0/'>\n </rdf:Description>\n</rdf:RDF>\n</x:xmpmeta>\n<?xpacket end='w'?>";
        let mut found = Found::default();
        read(emptied.as_bytes(), 0, &mut found);
        assert!(found.notes.is_empty(), "{:?}", found.notes);
        assert_eq!(found.fields.len(), 1, "{:?}", found.fields);
        assert_eq!(found.fields[0].name, "x:xmptk");
    }

    #[test]
    fn a_damaged_packet_is_noted() {
        let mut found = Found::default();
        read(b"<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF", 0, &mut found);
        assert!(found.fields.is_empty());
        assert_eq!(found.notes.len(), 1);
    }

    #[test]
    fn paths_split_into_names_and_indices() {
        assert_eq!(path("xmpMM:History[2]/stEvt:action"), vec![Step::Name("xmpMM:History".into()), Step::Index(2), Step::Name("stEvt:action".into())]);
    }
}
