//! An XMP packet edited as text (record 0027): only the properties asked for change, and every other
//! byte of the packet stays as it was. Adobe's XMP Toolkit, which reads the packets, merges the
//! aliases it knows as it parses and writes the whole packet again, so a sidecar rewritten through
//! it lost `tiff:Artist` beside `dc:creator`, and the alias's value where the two differed
//! (PhotoMatch's `docs/photo-browser.md`, 2026-12-03). Here a property is found wherever RDF puts it,
//! as an attribute of an `rdf:Description` or as an element inside one, by its namespace's URI,
//! whatever prefix the packet gives it; a namespace is declared only where the packet lacks it.
//! The packet is tokenised by quick-xml; the attributes' places are read from the text itself.

use quick_xml::events::Event;
use quick_xml::Reader;

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";

/// A property's value, as RDF writes it; kept whole for undo (record 0031).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Value {
    /// A simple value, written as an attribute of the description.
    Text(String),
    /// An unordered list, `rdf:Bag`, such as keywords.
    Bag(Vec<String>),
    /// An ordered list, `rdf:Seq`, such as authors.
    Seq(Vec<String>),
    /// A text in its default language, `rdf:Alt` with `xml:lang="x-default"`, such as a title.
    Alt(String),
}

impl Value {
    /// The value as one text: a list's items apart by ", ", as the Metadata section shows them.
    pub fn text(&self) -> String {
        match self {
            Value::Text(t) | Value::Alt(t) => t.clone(),
            Value::Bag(items) | Value::Seq(items) => items.join(", "),
        }
    }
}

/// A property as written, kept whole to be put back (record 0032): an attribute, `prefix:name="…"`,
/// or an element, with whatever it holds, structures too; and the description it was in, by its
/// place among the packet's descriptions.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Raw {
    pub description: usize,
    pub element: bool,
    pub text: String,
}

/// An XMP packet, its text kept as it came.
#[derive(Clone, Debug)]
pub struct Packet {
    text: String,
}

/// A namespace binding in scope.
#[derive(Clone, Debug)]
struct Binding {
    prefix: String,
    uri: String,
}

/// An attribute in a start tag: its name, its value as written, and where it lies in the text,
/// the white space before it included.
#[derive(Clone, Debug)]
struct Attribute {
    name: String,
    value: String,
    span: (usize, usize),
}

/// An `rdf:Description`, where its start tag lies, whether it closes itself, its tag's name as
/// written, the bindings in scope inside it, and its attributes.
#[derive(Clone, Debug)]
struct Description {
    start: (usize, usize),
    empty: bool,
    tag: String,
    scope: Vec<Binding>,
    attributes: Vec<Attribute>,
}

/// Where a property was found.
#[derive(Clone, Debug)]
enum Found {
    /// An attribute of the description, its span the white space before it included.
    Attribute { span: (usize, usize) },
    /// An element inside the description, from its start tag to its end, the white space before it
    /// included.
    Element { span: (usize, usize) },
}

/// What a scan finds: the descriptions, the properties asked for, and the `rdf:RDF` element's
/// start tag, where a description can go when there's none.
#[derive(Debug, Default)]
struct Scan {
    descriptions: Vec<Description>,
    found: Vec<Found>,
    rdf_start: Option<(usize, usize)>,
}

impl Packet {
    /// An empty packet, as a new sidecar starts.
    pub fn new() -> Packet {
        Packet {
            text: concat!(
                "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\" x:xmptk=\"photo-library\">\n",
                " <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n",
                "  <rdf:Description rdf:about=\"\"/>\n",
                " </rdf:RDF>\n",
                "</x:xmpmeta>\n"
            )
            .to_string(),
        }
    }

    /// A packet from its text, which must hold an `rdf:RDF` element.
    pub fn parse(text: String) -> Result<Packet, String> {
        let packet = Packet { text };
        let scan = packet.scan(None)?;
        if scan.rdf_start.is_none() {
            return Err("no rdf:RDF element".into());
        }
        Ok(packet)
    }

    /// The packet's text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Sets the property `name` in the namespace `uri` to `value`, where it is, or in the first
    /// description; `prefix` is used only if the packet has none for `uri`. An empty list removes it.
    pub fn set(&mut self, uri: &str, prefix: &str, name: &str, value: &Value) -> Result<(), String> {
        if matches!(value, Value::Bag(items) | Value::Seq(items) if items.is_empty()) {
            return self.remove(uri, name);
        }
        self.ensure_description()?;
        let scan = self.scan(Some((uri, name)))?;
        // Extra copies go first, from the last, so that the first's place holds.
        for found in scan.found.iter().skip(1).rev() {
            self.cut(found_span(found));
        }
        let scan = self.scan(Some((uri, name)))?;
        let (index, at) = match scan.found.first() {
            Some(Found::Attribute { span }) if matches!(value, Value::Text(_)) => {
                // An attribute keeps its place and its prefix; only its value changes.
                let quote_open = self.text[span.0..span.1].find(['"', '\'']).ok_or("an attribute without a quote")? + span.0;
                let quote = &self.text[quote_open..quote_open + 1];
                let Value::Text(text) = value else { unreachable!() };
                self.text.replace_range(quote_open..span.1, &format!("{quote}{}{quote}", escape(text)));
                return Ok(());
            }
            Some(found) => {
                let span = found_span(found);
                let description = description_holding(&scan, span.0).unwrap_or(0);
                self.cut(span);
                (description, Some(span.0))
            }
            None => (0, None),
        };
        let scan = self.scan(None)?;
        let description = scan.descriptions.get(index).or(scan.descriptions.first()).ok_or("no description")?.clone();
        let qualified = self.declare(&description, uri, prefix)?;
        // Declaring a namespace grew the start tag: scan again for the places.
        let scan = self.scan(None)?;
        let description = scan.descriptions.iter().find(|d| d.start.0 == description.start.0).ok_or("a description lost")?.clone();
        let rdf = description.scope.iter().rev().find(|b| b.uri == RDF).map(|b| b.prefix.clone()).unwrap_or_else(|| "rdf".into());
        let qname = format!("{qualified}:{name}");
        match value {
            Value::Text(text) if at.is_none() => {
                // A new simple value as an attribute, as Lightroom writes them, before the tag closes.
                let close = description.start.1 - if description.empty { 2 } else { 1 };
                let before = self.text[..close].trim_end().len();
                let indent = attribute_indent(&self.text, &description);
                self.text.insert_str(before, &format!("{indent}{qname}=\"{}\"", escape(text)));
            }
            _ => {
                let indent = element_indent(&self.text, &description);
                let element = element_text(&qname, &rdf, value, &indent);
                match at {
                    // Where the old one was, so that the order stays.
                    Some(at) if at > description.start.1 => self.text.insert_str(at, &format!("\n{indent}{element}")),
                    _ => self.insert_child(&description, &format!("{indent}{element}"))?,
                }
            }
        }
        Ok(())
    }

    /// A simple property's value as written, unescaped: an attribute's, or an element's text; none
    /// where it isn't there, or isn't simple. Read here, not through the toolkit, which would give
    /// an alias's base instead.
    pub fn get(&self, uri: &str, name: &str) -> Option<String> {
        let scan = self.scan(Some((uri, name))).ok()?;
        let span = found_span(scan.found.first()?);
        let raw = self.text[span.0..span.1].trim_start();
        if raw.starts_with('<') {
            let open_end = raw.find('>')?;
            if raw[..open_end].ends_with('/') {
                return Some(String::new());
            }
            let close = raw.rfind("</")?;
            let inner = &raw[open_end + 1..close];
            if inner.contains('<') {
                return None;
            }
            Some(unescape(inner))
        } else {
            let quote_at = raw.find(['"', '\''])?;
            let quote = &raw[quote_at..quote_at + 1];
            let value = &raw[quote_at + 1..raw.rfind(quote)?];
            Some(unescape(value))
        }
    }

    /// A property's value, simple or a list: an `rdf:Alt`'s default text, `x-default` or else its
    /// first; an `rdf:Seq`'s or an `rdf:Bag`'s items. None where it isn't there, or has a structure
    /// this doesn't read, as a list of structures.
    pub fn value(&self, uri: &str, name: &str) -> Option<Value> {
        if let Some(text) = self.get(uri, name) {
            return Some(Value::Text(text));
        }
        let scan = self.scan(Some((uri, name))).ok()?;
        let span = found_span(scan.found.first()?);
        let raw = self.text[span.0..span.1].trim_start();
        if !raw.starts_with('<') {
            return None;
        }
        let mut reader = Reader::from_str(raw);
        reader.config_mut().trim_text(false);
        reader.config_mut().expand_empty_elements = false;
        let local = |qname: &str| qname.rsplit(':').next().unwrap_or(qname).to_string();
        let lang = |attributes: &[Attribute]| attributes.iter().find(|a| a.name == "xml:lang").map(|a| unescape(&a.value));
        let mut kind: Option<String> = None;
        let mut items: Vec<(Option<String>, String)> = Vec::new();
        let mut item: Option<(Option<String>, String)> = None;
        loop {
            let before = reader.buffer_position() as usize;
            let event = reader.read_event().ok()?;
            let after = reader.buffer_position() as usize;
            let text = &raw[before..after];
            match event {
                Event::Start(_) | Event::Empty(_) => {
                    let empty = matches!(event, Event::Empty(_));
                    let (name, attributes) = parse_tag(text, 0).ok()?;
                    let name = local(&name);
                    if item.is_some() {
                        return None;
                    }
                    if name == "li" {
                        item = Some((lang(&attributes), String::new()));
                        if empty {
                            items.push(item.take()?);
                        }
                    } else if matches!(name.as_str(), "Alt" | "Seq" | "Bag") && kind.is_none() {
                        kind = Some(name);
                    }
                }
                Event::Text(_) | Event::GeneralRef(_) => {
                    if let Some((_, t)) = &mut item {
                        t.push_str(&unescape(text));
                    }
                }
                Event::CData(_) => {
                    if let Some((_, t)) = &mut item {
                        t.push_str(text.trim_start_matches("<![CDATA[").trim_end_matches("]]>"));
                    }
                }
                Event::End(_) if local(text.trim_start_matches("</").trim_end_matches('>').trim()) == "li" => items.push(item.take()?),
                Event::Eof => break,
                _ => {}
            }
        }
        let texts = |items: Vec<(Option<String>, String)>| items.into_iter().map(|(_, t)| t).collect::<Vec<_>>();
        match kind?.as_str() {
            "Alt" => {
                let default = items.iter().position(|(lang, _)| lang.as_deref() == Some("x-default")).unwrap_or(0);
                items.into_iter().nth(default).map(|(_, t)| Value::Alt(t))
            }
            "Seq" => Some(Value::Seq(texts(items))),
            _ => Some(Value::Bag(texts(items))),
        }
    }

    /// Every copy of the property `name` in the namespace `uri`, as written; none where it isn't.
    pub fn raws(&self, uri: &str, name: &str) -> Vec<Raw> {
        let Ok(scan) = self.scan(Some((uri, name))) else { return Vec::new() };
        scan.found
            .iter()
            .filter_map(|found| {
                let span = found_span(found);
                let description = description_holding(&scan, span.0)?;
                Some(Raw { description, element: matches!(found, Found::Element { .. }), text: self.text[span.0..span.1].trim_start().to_string() })
            })
            .collect()
    }

    /// Puts a property back as it was written, `raw`, into the description it was in, beside any
    /// copy the packet holds. Refused, the packet left as it was, where that description is gone
    /// or the property doesn't read back, its prefix no longer bound there.
    pub fn put_raw(&mut self, uri: &str, name: &str, raw: &Raw) -> Result<(), String> {
        let saved = self.text.clone();
        let put = (|| {
            let scan = self.scan(None)?;
            let description = scan.descriptions.get(raw.description).ok_or("the description it was in is gone")?.clone();
            if raw.element {
                let indent = element_indent(&self.text, &description);
                self.insert_child(&description, &format!("{indent}{}", raw.text))?;
            } else {
                let close = description.start.1 - if description.empty { 2 } else { 1 };
                let before = self.text[..close].trim_end().len();
                let indent = attribute_indent(&self.text, &description);
                self.text.insert_str(before, &format!("{indent}{}", raw.text));
            }
            if self.raws(uri, name).iter().any(|r| r.text == raw.text) { Ok(()) } else { Err(format!("{name} can't be put back where it was")) }
        })();
        if put.is_err() {
            self.text = saved;
        }
        put
    }

    /// Removes the property `name` in the namespace `uri`, wherever it is.
    pub fn remove(&mut self, uri: &str, name: &str) -> Result<(), String> {
        let scan = self.scan(Some((uri, name)))?;
        for found in scan.found.iter().rev() {
            self.cut(found_span(found));
        }
        Ok(())
    }

    /// Cuts `span` out of the text.
    fn cut(&mut self, span: (usize, usize)) {
        self.text.replace_range(span.0..span.1, "");
    }

    /// A description, made in `rdf:RDF` when the packet has none.
    fn ensure_description(&mut self) -> Result<(), String> {
        let scan = self.scan(None)?;
        if !scan.descriptions.is_empty() {
            return Ok(());
        }
        let rdf = scan.rdf_start.ok_or("no rdf:RDF element")?;
        let tag = &self.text[rdf.0..rdf.1];
        if tag.ends_with("/>") {
            let name = tag_name(tag);
            self.text.replace_range(rdf.1 - 2..rdf.1, &format!(">\n  <{0}:Description {0}:about=\"\"/>\n </{name}>", prefix_of(name)));
        } else {
            self.text.insert_str(rdf.1, &format!("\n  <{}:Description {}:about=\"\"/>", prefix_of(tag_name(tag)), prefix_of(tag_name(tag))));
        }
        Ok(())
    }

    /// The prefix the packet gives `uri` inside `description`, or `prefix` declared on it, made
    /// unique if another namespace has it.
    fn declare(&mut self, description: &Description, uri: &str, prefix: &str) -> Result<String, String> {
        if let Some(bound) = description.scope.iter().rev().find(|b| b.uri == uri) {
            return Ok(bound.prefix.clone());
        }
        let taken = |p: &str| description.scope.iter().any(|b| b.prefix == p);
        let mut chosen = prefix.to_string();
        let mut n = 2;
        while taken(&chosen) {
            chosen = format!("{prefix}{n}");
            n += 1;
        }
        let close = description.start.1 - if description.empty { 2 } else { 1 };
        let before = self.text[..close].trim_end().len();
        let indent = attribute_indent(&self.text, description);
        self.text.insert_str(before, &format!("{indent}xmlns:{chosen}=\"{}\"", escape(uri)));
        Ok(chosen)
    }

    /// Puts `child` first inside `description`, opening it if it closes itself.
    fn insert_child(&mut self, description: &Description, child: &str) -> Result<(), String> {
        let parent_indent = line_indent(&self.text, description.start.0);
        if description.empty {
            let end = description.start.1;
            self.text.replace_range(end - 2..end, &format!(">\n{child}\n{parent_indent}</{}>", description.tag));
        } else {
            self.text.insert_str(description.start.1, &format!("\n{child}"));
        }
        Ok(())
    }

    /// Walks the packet: its descriptions, and where the property `wanted` is, if one is asked.
    fn scan(&self, wanted: Option<(&str, &str)>) -> Result<Scan, String> {
        let mut reader = Reader::from_str(&self.text);
        reader.config_mut().trim_text(false);
        reader.config_mut().expand_empty_elements = false;
        let mut scan = Scan::default();
        let mut scopes: Vec<Vec<Binding>> = vec![vec![Binding { prefix: "xml".into(), uri: "http://www.w3.org/XML/1998/namespace".into() }]];
        // The open elements: their depth, whether each is a description (its index), and where a
        // wanted property's element began.
        let mut open: Vec<(Option<usize>, Option<usize>)> = Vec::new();
        loop {
            let before = reader.buffer_position() as usize;
            let event = reader.read_event().map_err(|e| format!("the XMP can't be read: {e}"))?;
            let after = reader.buffer_position() as usize;
            match event {
                Event::Start(_) | Event::Empty(_) => {
                    let empty = matches!(event, Event::Empty(_));
                    let raw = &self.text[before..after];
                    let (name, attributes) = parse_tag(raw, before)?;
                    let mut scope = scopes.last().cloned().unwrap_or_default();
                    for a in &attributes {
                        if a.name == "xmlns" {
                            scope.push(Binding { prefix: String::new(), uri: unescape(&a.value) });
                        } else if let Some(p) = a.name.strip_prefix("xmlns:") {
                            scope.push(Binding { prefix: p.into(), uri: unescape(&a.value) });
                        }
                    }
                    let (uri, local) = resolve(&scope, &name);
                    let parent_description = open.last().and_then(|(d, _)| *d);
                    let mut this_description = None;
                    let mut property_start = None;
                    if uri == RDF && local == "RDF" && scan.rdf_start.is_none() {
                        scan.rdf_start = Some((before, after));
                    }
                    if uri == RDF && local == "Description" {
                        scan.descriptions.push(Description { start: (before, after), empty, tag: name.clone(), scope: scope.clone(), attributes: attributes.clone() });
                        let index = scan.descriptions.len() - 1;
                        this_description = Some(index);
                        if let Some((want_uri, want_name)) = wanted {
                            for a in attributes.iter().filter(|a| !a.name.starts_with("xmlns")) {
                                let (au, al) = resolve_attribute(&scope, &a.name);
                                if au == want_uri && al == want_name {
                                    scan.found.push(Found::Attribute { span: a.span });
                                }
                            }
                        }
                    } else if parent_description.is_some() {
                        if let Some((want_uri, want_name)) = wanted {
                            if uri == want_uri && local == want_name {
                                let from = with_space_before(&self.text, before);
                                if empty {
                                    scan.found.push(Found::Element { span: (from, after) });
                                } else {
                                    property_start = Some(from);
                                }
                            }
                        }
                    }
                    if !empty {
                        scopes.push(scope);
                        open.push((this_description, property_start));
                    }
                }
                Event::End(_) => {
                    scopes.pop();
                    if let Some((_, Some(from))) = open.pop() {
                        scan.found.push(Found::Element { span: (from, after) });
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }
        scan.found.sort_by_key(|f| found_span(f).0);
        Ok(scan)
    }
}

impl Default for Packet {
    fn default() -> Self {
        Packet::new()
    }
}

fn found_span(found: &Found) -> (usize, usize) {
    match found {
        Found::Attribute { span } | Found::Element { span } => *span,
    }
}

/// The description whose element holds the text at `at`.
fn description_holding(scan: &Scan, at: usize) -> Option<usize> {
    scan.descriptions.iter().rposition(|d| d.start.0 <= at)
}

/// A start tag's name and attributes, read from its text, `<` to `>`; `offset` is where it begins.
fn parse_tag(raw: &str, offset: usize) -> Result<(String, Vec<Attribute>), String> {
    let bytes = raw.as_bytes();
    let mut i = 1;
    while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' && bytes[i] != b'/' {
        i += 1;
    }
    let name = raw[1..i].to_string();
    let mut attributes = Vec::new();
    loop {
        let space_start = i;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] == b'>' || bytes[i] == b'/' {
            break;
        }
        let name_start = i;
        while i < bytes.len() && bytes[i] != b'=' && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let attribute_name = raw[name_start..i].to_string();
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'=') {
            i += 1;
        }
        let quote = *bytes.get(i).ok_or("an attribute without a value")?;
        if quote != b'"' && quote != b'\'' {
            return Err(format!("an attribute without quotes in {name}"));
        }
        let value_start = i + 1;
        let value_end = raw[value_start..].find(quote as char).ok_or("an attribute's value without its end")? + value_start;
        i = value_end + 1;
        attributes.push(Attribute { name: attribute_name, value: raw[value_start..value_end].to_string(), span: (offset + space_start, offset + i) });
    }
    Ok((name, attributes))
}

/// An element's namespace and local name: its prefix's binding, or the default namespace's.
fn resolve(scope: &[Binding], name: &str) -> (String, String) {
    let (prefix, local) = name.split_once(':').unwrap_or(("", name));
    let uri = scope.iter().rev().find(|b| b.prefix == prefix).map(|b| b.uri.clone()).unwrap_or_default();
    (uri, local.to_string())
}

/// An attribute's namespace and local name: an attribute without a prefix has no namespace.
fn resolve_attribute(scope: &[Binding], name: &str) -> (String, String) {
    match name.split_once(':') {
        Some(_) => resolve(scope, name),
        None => (String::new(), name.to_string()),
    }
}

fn tag_name(tag: &str) -> &str {
    let rest = &tag[1..];
    let end = rest.find(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/').unwrap_or(rest.len());
    &rest[..end]
}

fn prefix_of(name: &str) -> &str {
    name.split_once(':').map_or("", |(p, _)| p)
}

/// From `at` back over the white space before it, so that a cut leaves no blank line.
fn with_space_before(text: &str, at: usize) -> usize {
    let trimmed = text[..at].trim_end_matches([' ', '\t', '\n', '\r']);
    trimmed.len()
}

/// The white space that begins the line holding `at`.
fn line_indent(text: &str, at: usize) -> String {
    let line_start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    text[line_start..].chars().take_while(|c| *c == ' ' || *c == '\t').collect()
}

/// How the description's children are indented: as its first child element, else one space more
/// than the description.
fn element_indent(text: &str, description: &Description) -> String {
    let after = &text[description.start.1..];
    if !description.empty {
        if let Some(line) = after.strip_prefix('\n').or_else(|| after.strip_prefix("\r\n")) {
            let indent: String = line.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
            if line[indent.len()..].starts_with('<') && !line[indent.len()..].starts_with("</") {
                return indent;
            }
        }
    }
    format!("{} ", line_indent(text, description.start.0))
}

/// How a new attribute begins: as the description's last attribute does, on its own line or not.
fn attribute_indent(text: &str, description: &Description) -> String {
    match description.attributes.last() {
        Some(a) => {
            let space = &text[a.span.0..a.span.1];
            let leading: String = space.chars().take_while(|c| c.is_whitespace()).collect();
            if leading.is_empty() { " ".into() } else { leading }
        }
        None => " ".into(),
    }
}

/// A property as an element, its lines indented under `indent`.
fn element_text(qname: &str, rdf: &str, value: &Value, indent: &str) -> String {
    let list = |kind: &str, items: &[String]| {
        let mut s = format!("<{qname}>\n{indent} <{rdf}:{kind}>\n");
        for item in items {
            s.push_str(&format!("{indent}  <{rdf}:li>{}</{rdf}:li>\n", escape(item)));
        }
        s.push_str(&format!("{indent} </{rdf}:{kind}>\n{indent}</{qname}>"));
        s
    };
    match value {
        Value::Text(text) => format!("<{qname}>{}</{qname}>", escape(text)),
        Value::Bag(items) => list("Bag", items),
        Value::Seq(items) => list("Seq", items),
        Value::Alt(text) => format!(
            "<{qname}>\n{indent} <{rdf}:Alt>\n{indent}  <{rdf}:li xml:lang=\"x-default\">{}</{rdf}:li>\n{indent} </{rdf}:Alt>\n{indent}</{qname}>",
            escape(text)
        ),
    }
}

/// Text as XML writes it, in an element or a double-quoted attribute.
pub fn escape(text: &str) -> String {
    // A new line as a character reference, as an attribute's would read as a space.
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\r', "&#xD;").replace('\n', "&#xA;")
}

/// Text as XML wrote it, its entities and character references, `&#xA;` for a new line, read.
fn unescape(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let after = &rest[at..];
        let Some(end) = after.find(';').filter(|&e| e <= 12) else {
            out.push('&');
            rest = &after[1..];
            continue;
        };
        let entity = &after[1..end];
        let char = match entity {
            "quot" => Some('"'),
            "apos" => Some('\''),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            _ => entity
                .strip_prefix("#x")
                .or_else(|| entity.strip_prefix("#X"))
                .map(|hex| u32::from_str_radix(hex, 16))
                .or_else(|| entity.strip_prefix('#').map(|dec| dec.parse::<u32>()))
                .and_then(Result::ok)
                .and_then(char::from_u32),
        };
        match char {
            Some(c) => {
                out.push(c);
                rest = &after[end + 1..];
            }
            None => {
                out.push('&');
                rest = &after[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use xmp_toolkit::{FromStrOptions, XmpMeta};

    const XMP: &str = "http://ns.adobe.com/xap/1.0/";
    const DC: &str = "http://purl.org/dc/elements/1.1/";
    const TIFF: &str = "http://ns.adobe.com/tiff/1.0/";

    /// A sidecar from another app, with aliases the toolkit would merge, an element-form rating
    /// under another prefix, and a property PhotoMatch never touches.
    const OTHER: &str = r#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:ap="http://ns.adobe.com/xap/1.0/"
    xmlns:tiff="http://ns.adobe.com/tiff/1.0/"
    xmlns:dc="http://purl.org/dc/elements/1.1/"
    xmlns:c1="http://example.com/c1/"
   tiff:Artist="Bob" c1:Kept="untouched &amp; whole">
   <ap:Rating>2</ap:Rating>
   <dc:creator><rdf:Seq><rdf:li>Alice</rdf:li></rdf:Seq></dc:creator>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
<?xpacket end="w"?>"#;

    fn read(text: &str) -> XmpMeta {
        XmpMeta::from_str_with_options(text, FromStrOptions::default().require_xmp_meta()).unwrap()
    }

    /// A property taken as written, removed, then put back reads as it did, attribute or element,
    /// a structure too; one whose prefix isn't bound there any more is refused, the packet unchanged.
    #[test]
    fn a_property_removed_is_put_back_as_it_was_written() {
        const EXT: &str = "http://iptc.org/std/Iptc4xmpExt/2008-02-29/";
        const PS: &str = "http://ns.adobe.com/photoshop/1.0/";
        let original = OTHER
            .replace("xmlns:c1=", "xmlns:photoshop=\"http://ns.adobe.com/photoshop/1.0/\"\n    xmlns:Iptc4xmpExt=\"http://iptc.org/std/Iptc4xmpExt/2008-02-29/\"\n    xmlns:c1=")
            .replace("c1:Kept=", "photoshop:City=\"Lisboa\" c1:Kept=")
            .replace("   <ap:Rating>", "   <Iptc4xmpExt:LocationShown><rdf:Bag><rdf:li rdf:parseType=\"Resource\"><Iptc4xmpExt:City>Lisboa</Iptc4xmpExt:City></rdf:li></rdf:Bag></Iptc4xmpExt:LocationShown>\n   <ap:Rating>");
        let mut packet = Packet::parse(original.clone()).unwrap();
        let city = packet.raws(PS, "City");
        let shown = packet.raws(EXT, "LocationShown");
        assert_eq!(city, [Raw { description: 0, element: false, text: "photoshop:City=\"Lisboa\"".into() }]);
        assert!(shown.len() == 1 && shown[0].element && shown[0].text.contains("<Iptc4xmpExt:City>Lisboa"), "{shown:?}");
        packet.remove(PS, "City").unwrap();
        packet.remove(EXT, "LocationShown").unwrap();
        assert!(!packet.text().contains("Lisboa"));
        packet.put_raw(EXT, "LocationShown", &shown[0]).unwrap();
        packet.put_raw(PS, "City", &city[0]).unwrap();
        let meta = read(packet.text());
        assert_eq!(meta.property(PS, "City").map(|p| p.value).as_deref(), Some("Lisboa"));
        assert_eq!(meta.property(EXT, "LocationShown[1]/Iptc4xmpExt:City").map(|p| p.value).as_deref(), Some("Lisboa"));
        assert_eq!(packet.get("http://example.com/c1/", "Kept").as_deref(), Some("untouched & whole"), "the rest kept");
        assert_eq!(packet.value(DC, "creator"), Some(Value::Seq(vec!["Alice".into()])));

        let unbound = Raw { description: 0, element: false, text: "nowhere:City=\"Porto\"".into() };
        let before = packet.text().to_string();
        assert!(packet.put_raw(PS, "City", &unbound).is_err());
        assert_eq!(packet.text(), before, "left as it was");
        assert!(packet.put_raw(PS, "City", &Raw { description: 3, ..city[0].clone() }).is_err(), "no such description");
    }

    #[test]
    fn a_value_changes_in_its_place_and_nothing_else_does() {
        let mut p = Packet::parse(OTHER.into()).unwrap();
        p.set(XMP, "xmp", "Rating", &Value::Text("4".into())).unwrap();
        let text = p.text();
        assert!(text.contains("tiff:Artist=\"Bob\"") && text.contains("c1:Kept=\"untouched &amp; whole\""), "{text}");
        assert!(text.contains("<?xpacket begin") && text.contains("<?xpacket end=\"w\"?>"));
        assert!(!text.contains("xmlns:xmp="), "the packet's own prefix is used, ap:\n{text}");
        assert_eq!(read(text).property(XMP, "Rating").unwrap().value, "4");
        // Every byte but the value's is as it was.
        assert_eq!(text, OTHER.replace("<ap:Rating>2</ap:Rating>", "<ap:Rating>4</ap:Rating>"));
    }

    #[test]
    fn an_alias_and_its_base_both_stay() {
        let mut p = Packet::parse(OTHER.into()).unwrap();
        p.set(XMP, "xmp", "Label", &Value::Text("Red".into())).unwrap();
        let text = p.text();
        assert!(text.contains("tiff:Artist=\"Bob\"") && text.contains("<rdf:li>Alice</rdf:li>"), "{text}");
    }

    #[test]
    fn an_attribute_s_value_is_replaced_where_it_is() {
        let mut p = Packet::parse(OTHER.into()).unwrap();
        p.set(TIFF, "tiff", "Artist", &Value::Text("Carol <C> \"Q\"".into())).unwrap();
        assert!(p.text().contains("tiff:Artist=\"Carol &lt;C&gt; &quot;Q&quot;\""), "{}", p.text());
    }

    #[test]
    fn lists_and_texts_in_a_language_are_written_as_rdf_has_them() {
        let mut p = Packet::parse(OTHER.into()).unwrap();
        p.set(DC, "dc", "subject", &Value::Bag(vec!["Lisbon".into(), "Tram 28".into()])).unwrap();
        p.set(DC, "dc", "title", &Value::Alt("A title".into())).unwrap();
        p.set(DC, "dc", "creator", &Value::Seq(vec!["Dana".into()])).unwrap();
        let meta = read(p.text());
        let subjects: Vec<String> = meta.property_array(DC, "subject").map(|v| v.value).collect();
        assert_eq!(subjects, ["Lisbon", "Tram 28"]);
        assert_eq!(meta.localized_text(DC, "title", None, "x-default").unwrap().0.value, "A title");
        let creators: Vec<String> = meta.property_array(DC, "creator").map(|v| v.value).collect();
        assert_eq!(creators, ["Dana"], "the old creator replaced, not added to:\n{}", p.text());
        assert!(p.text().contains("tiff:Artist=\"Bob\""));
    }

    #[test]
    fn a_property_is_removed_wherever_it_is() {
        let mut p = Packet::parse(OTHER.into()).unwrap();
        p.remove(XMP, "Rating").unwrap();
        p.remove(TIFF, "Artist").unwrap();
        p.set(DC, "dc", "creator", &Value::Seq(vec![])).unwrap();
        let text = p.text();
        assert!(!text.contains("Rating") && !text.contains("Artist") && !text.contains("creator"), "{text}");
        assert!(text.contains("c1:Kept"));
        read(text);
    }

    #[test]
    fn a_namespace_missing_is_declared_and_a_taken_prefix_is_not_reused() {
        let mut p = Packet::parse(OTHER.replace("xmlns:c1=\"http://example.com/c1/\"", "xmlns:c1=\"http://example.com/c1/\" xmlns:lr=\"http://example.com/not-lightroom/\"")).unwrap();
        p.set("http://ns.adobe.com/lightroom/1.0/", "lr", "hierarchicalSubject", &Value::Bag(vec!["Travel|Lisbon".into()])).unwrap();
        let text = p.text();
        assert!(text.contains("xmlns:lr2=\"http://ns.adobe.com/lightroom/1.0/\""), "{text}");
        let meta = read(text);
        assert_eq!(meta.property_array("http://ns.adobe.com/lightroom/1.0/", "hierarchicalSubject").map(|v| v.value).collect::<Vec<_>>(), ["Travel|Lisbon"]);
    }

    #[test]
    fn a_new_packet_and_a_description_that_closes_itself_take_values() {
        let mut p = Packet::new();
        p.set(XMP, "xmp", "Rating", &Value::Text("5".into())).unwrap();
        p.set(DC, "dc", "subject", &Value::Bag(vec!["One".into()])).unwrap();
        let meta = read(p.text());
        assert_eq!(meta.property(XMP, "Rating").unwrap().value, "5");
        assert_eq!(meta.property_array(DC, "subject").map(|v| v.value).collect::<Vec<_>>(), ["One"]);
    }

    #[test]
    fn a_simple_value_is_read_as_written_attribute_or_element() {
        let p = Packet::parse(OTHER.into()).unwrap();
        assert_eq!(p.get(TIFF, "Artist").as_deref(), Some("Bob"));
        assert_eq!(p.get(XMP, "Rating").as_deref(), Some("2"));
        assert_eq!(p.get("http://example.com/c1/", "Kept").as_deref(), Some("untouched & whole"));
        assert_eq!(p.get(DC, "creator"), None, "a list isn't a simple value");
        assert_eq!(p.get(XMP, "Label"), None);
    }

    #[test]
    fn a_packet_without_rdf_is_refused() {
        assert!(Packet::parse("<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"/>".into()).is_err());
        assert!(Packet::parse("<not xml".into()).is_err());
    }

    #[test]
    fn a_list_and_a_text_in_its_languages_are_read_whole_and_written_back() {
        let text = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:tiff="http://ns.adobe.com/tiff/1.0/" tiff:Artist="Ana &amp; Bo">
   <dc:title><rdf:Alt><rdf:li xml:lang="pt-PT">Elétrico</rdf:li><rdf:li xml:lang="x-default">Tram 28</rdf:li></rdf:Alt></dc:title>
   <dc:description><rdf:Alt><rdf:li xml:lang="x-default">Line one&#xA;line two</rdf:li></rdf:Alt></dc:description>
   <dc:creator><rdf:Seq><rdf:li>Ana</rdf:li><rdf:li>Bo</rdf:li></rdf:Seq></dc:creator>
   <dc:subject><rdf:Bag/></dc:subject>
  </rdf:Description></rdf:RDF></x:xmpmeta>"#;
        let mut packet = Packet::parse(text.into()).unwrap();
        assert_eq!(packet.value(DC, "title"), Some(Value::Alt("Tram 28".into())), "the default language, wherever it lies");
        assert_eq!(packet.value(DC, "description"), Some(Value::Alt("Line one\nline two".into())));
        assert_eq!(packet.value(DC, "creator"), Some(Value::Seq(vec!["Ana".into(), "Bo".into()])));
        assert_eq!(packet.value(DC, "subject"), Some(Value::Bag(vec![])));
        assert_eq!(packet.value(TIFF, "Artist"), Some(Value::Text("Ana & Bo".into())));
        assert_eq!(packet.value(DC, "rights"), None);
        assert_eq!(Value::Seq(vec!["Ana".into(), "Bo".into()]).text(), "Ana, Bo");

        // Written and read back, a new line kept, the toolkit agreeing.
        packet.set(DC, "dc", "rights", &Value::Alt("© 2026 Ana\nAll rights reserved".into())).unwrap();
        packet.set(TIFF, "tiff", "Artist", &Value::Text("Ana\nBo".into())).unwrap();
        assert_eq!(packet.value(DC, "rights"), Some(Value::Alt("© 2026 Ana\nAll rights reserved".into())));
        assert_eq!(packet.value(TIFF, "Artist"), Some(Value::Text("Ana\nBo".into())));
        let meta = XmpMeta::from_str_with_options(packet.text(), FromStrOptions::default()).unwrap();
        assert_eq!(meta.localized_text(DC, "rights", None, "x-default").unwrap().0.value, "© 2026 Ana\nAll rights reserved");
        let json = serde_json::to_string(&Value::Alt("T".into())).unwrap();
        assert_eq!(json, r#"{"kind":"alt","value":"T"}"#);
        assert_eq!(serde_json::from_str::<Value>(&json).unwrap(), Value::Alt("T".into()));
    }

    #[test]
    fn entities_and_character_references_are_read() {
        assert_eq!(unescape("a &amp; b &#xA;c&#10;&lt;&gt;&quot;&apos;"), "a & b \nc\n<>\"'");
        assert_eq!(unescape("R&D; &unknown; &#xZZ; & alone"), "R&D; &unknown; &#xZZ; & alone");
        assert_eq!(unescape(&escape("x\r\n<&>\"")), "x\r\n<&>\"");
    }
}
