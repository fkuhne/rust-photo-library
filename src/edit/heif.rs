//! A HEIF file's Exif and XMP items, as the edits write them (the library's record 0034): the
//! items found through the "meta" box's "iinf" and "iloc" (ISO/IEC 23008-12, as libheif's `box.cc`
//! reads them); an item's new data written where it lay when it fits, else added at the file's end,
//! inside its last "mdat" or a new one, and the item pointed at it, its old bytes zeroed; an item
//! the file lacks made, with its "infe", its "iloc" entry and a "cdsc" reference to the primary
//! image, "meta" growing and every offset past it moved with it. The image's items are never
//! moved within the file but by that growth, and never changed. The items written are those
//! describing the primary image by their "cdsc" reference: an iPhone's gain map and depth map
//! have XMP of their own, left with the image's data.

/// A box: its four-letter kind, where it starts, where its content starts, and where it ends.
#[derive(Clone, Copy, Debug)]
struct Bx {
    kind: [u8; 4],
    start: usize,
    content: usize,
    end: usize,
}

/// The boxes between `from` and `to`; a box of 64-bit size or one running to the end refused, as
/// none is written so here.
fn boxes(b: &[u8], from: usize, to: usize) -> Result<Vec<Bx>, String> {
    let mut out = Vec::new();
    let mut at = from;
    while at + 8 <= to {
        let size = u32::from_be_bytes(b[at..at + 4].try_into().unwrap()) as usize;
        let kind: [u8; 4] = b[at + 4..at + 8].try_into().unwrap();
        let (content, size) = match size {
            0 => (at + 8, to - at),
            1 => {
                let large = b.get(at + 8..at + 16).ok_or_else(layout)?;
                (at + 16, usize::try_from(u64::from_be_bytes(large.try_into().unwrap())).map_err(|_| layout())?)
            }
            n => (at + 8, n),
        };
        if size < content - at || at + size > to {
            return Err(layout());
        }
        out.push(Bx { kind, start: at, content, end: at + size });
        at += size;
    }
    Ok(out)
}

fn layout() -> String {
    "has a layout of boxes PhotoMatch can't write".into()
}

/// Reads `n` bytes at `*at` as a big-endian number, moving on.
fn number(b: &[u8], at: &mut usize, n: u8) -> Result<u64, String> {
    let bytes = b.get(*at..*at + usize::from(n)).ok_or_else(layout)?;
    *at += usize::from(n);
    Ok(bytes.iter().fold(0, |v, &x| (v << 8) | u64::from(x)))
}

/// Writes `value` as `n` big-endian bytes, if it fits.
fn put(out: &mut Vec<u8>, value: u64, n: u8) -> Result<(), String> {
    if n < 8 && value >> (8 * u32::from(n)) != 0 {
        return Err("would need an offset past what its item list can hold".into());
    }
    out.extend((0..n).rev().map(|i| (value >> (8 * u32::from(i))) as u8));
    Ok(())
}

/// An "iloc" entry: its item, the word holding its construction method, its data reference, its
/// base offset and its extents, each (index, offset, length).
#[derive(Clone, Debug, PartialEq)]
struct Location {
    id: u32,
    method_word: u16,
    data_reference: u16,
    base: u64,
    extents: Vec<(u64, u64, u64)>,
}

impl Location {
    fn method(&self) -> u16 {
        self.method_word & 0x0F
    }
}

/// The "iloc" box as read, written again the same way.
#[derive(Clone, Debug)]
struct Iloc {
    version: u8,
    flags: [u8; 3],
    offset_size: u8,
    length_size: u8,
    base_size: u8,
    /// The byte after the sizes as read: the base offset's size and the index's, or reserved bits.
    sizes_byte: u8,
    index_size: u8,
    entries: Vec<Location>,
}

impl Iloc {
    fn parse(b: &[u8]) -> Result<Iloc, String> {
        let version = *b.first().ok_or_else(layout)?;
        if version > 2 {
            return Err(layout());
        }
        let flags = [b[1], b[2], b[3]];
        let sizes = *b.get(4).ok_or_else(layout)?;
        let sizes_byte = *b.get(5).ok_or_else(layout)?;
        let (offset_size, length_size, base_size) = (sizes >> 4, sizes & 0x0F, sizes_byte >> 4);
        let index_size = if version >= 1 { sizes_byte & 0x0F } else { 0 };
        if [offset_size, length_size, base_size, index_size].iter().any(|s| ![0, 4, 8].contains(s)) {
            return Err(layout());
        }
        let mut at = 6;
        let count = number(b, &mut at, if version < 2 { 2 } else { 4 })?;
        let mut entries = Vec::new();
        for _ in 0..count {
            let id = number(b, &mut at, if version < 2 { 2 } else { 4 })? as u32;
            let method_word = if version >= 1 { number(b, &mut at, 2)? as u16 } else { 0 };
            let data_reference = number(b, &mut at, 2)? as u16;
            let base = number(b, &mut at, base_size)?;
            let n = number(b, &mut at, 2)?;
            let mut extents = Vec::new();
            for _ in 0..n {
                let index = if version >= 1 { number(b, &mut at, index_size)? } else { 0 };
                extents.push((index, number(b, &mut at, offset_size)?, number(b, &mut at, length_size)?));
            }
            entries.push(Location { id, method_word, data_reference, base, extents });
        }
        if at != b.len() {
            return Err(layout());
        }
        Ok(Iloc { version, flags, offset_size, length_size, base_size, sizes_byte, index_size, entries })
    }

    /// The box, header and all.
    fn assemble(&self) -> Result<Vec<u8>, String> {
        let wide = if self.version < 2 { 2 } else { 4 };
        let mut c = vec![self.version, self.flags[0], self.flags[1], self.flags[2], (self.offset_size << 4) | self.length_size, self.sizes_byte];
        put(&mut c, self.entries.len() as u64, wide)?;
        for e in &self.entries {
            put(&mut c, u64::from(e.id), wide)?;
            if self.version >= 1 {
                put(&mut c, u64::from(e.method_word), 2)?;
            }
            put(&mut c, u64::from(e.data_reference), 2)?;
            put(&mut c, e.base, self.base_size)?;
            put(&mut c, e.extents.len() as u64, 2)?;
            for &(index, offset, length) in &e.extents {
                if self.version >= 1 {
                    put(&mut c, index, self.index_size)?;
                }
                put(&mut c, offset, self.offset_size)?;
                put(&mut c, length, self.length_size)?;
            }
        }
        Ok(boxed(b"iloc", &c))
    }
}

/// A box of `kind` around `content`.
fn boxed(kind: &[u8; 4], content: &[u8]) -> Vec<u8> {
    let mut out = ((content.len() + 8) as u32).to_be_bytes().to_vec();
    out.extend(kind);
    out.extend(content);
    out
}

/// An item's information: its ID, its type, its content type and encoding for a "mime" item, and
/// its protection index.
#[derive(Clone, Debug)]
struct Info {
    id: u32,
    kind: [u8; 4],
    content_type: String,
    encoding: String,
    protected: bool,
}

fn item_info(b: &[u8]) -> Option<Info> {
    let version = *b.first()?;
    if version < 2 {
        return None;
    }
    let (id, rest) = if version == 2 { (u32::from(u16::from_be_bytes([b[4], b[5]])), b.get(6..)?) } else { (u32::from_be_bytes(b.get(4..8)?.try_into().ok()?), b.get(8..)?) };
    let protected = u16::from_be_bytes([*rest.first()?, *rest.get(1)?]) != 0;
    let kind: [u8; 4] = rest.get(2..6)?.try_into().ok()?;
    let mut names = rest[6..].split(|&c| c == 0).map(|s| String::from_utf8_lossy(s).into_owned());
    let _name = names.next();
    let (content_type, encoding) = if &kind == b"mime" { (names.next().unwrap_or_default(), names.next().unwrap_or_default()) } else { (String::new(), String::new()) };
    Some(Info { id, kind, content_type, encoding, protected })
}

/// "iref"'s references, each `(kind, from, to)`: item IDs of 16 bits in its version 0, of 32 in 1
/// (ISO/IEC 23008-12, as libheif's `box.cc` reads them).
fn references(b: &[u8], iref: Bx) -> Result<Vec<([u8; 4], u32, Vec<u32>)>, String> {
    let wide = match b.get(iref.content) {
        Some(0) => 2,
        Some(1) => 4,
        _ => return Err(layout()),
    };
    let mut out = Vec::new();
    for x in boxes(b, iref.content + 4, iref.end)? {
        let mut at = x.content;
        let from = number(b, &mut at, wide)? as u32;
        let count = number(b, &mut at, 2)?;
        let mut to = Vec::new();
        for _ in 0..count {
            to.push(number(b, &mut at, wide)? as u32);
        }
        if at > x.end {
            return Err(layout());
        }
        out.push((x.kind, from, to));
    }
    Ok(out)
}

/// The item of a kind that holds the primary image's details: the one whose "cdsc" reference
/// names it, as an iPhone's photo has its own XMP beside its gain map's and its depth map's, each
/// naming its own image; else the one item of that kind naming nothing, as a file without
/// references has; else none, for the edit to make one. Those describing another image are left
/// as they are, with the image's data. Two that could each be the photo's are refused.
fn describing<'a>(infos: &'a [Info], refs: &[([u8; 4], u32, Vec<u32>)], primary: u32, of_kind: impl Fn(&Info) -> bool) -> Result<Option<&'a Info>, ()> {
    let names = |id: u32| refs.iter().filter(|(kind, from, _)| kind == b"cdsc" && *from == id).flat_map(|(_, _, to)| to.iter().copied()).collect::<Vec<u32>>();
    let all: Vec<&Info> = infos.iter().filter(|i| of_kind(i)).collect();
    let own: Vec<&Info> = all.iter().copied().filter(|i| names(i.id).contains(&primary)).collect();
    let loose: Vec<&Info> = all.iter().copied().filter(|i| names(i.id).is_empty()).collect();
    match (own.len(), loose.len()) {
        (1, _) => Ok(Some(own[0])),
        (0, 0) => Ok(None),
        (0, 1) => Ok(Some(loose[0])),
        _ => Err(()),
    }
}

/// One of the items the edits write: its ID, its data, and where it lay, `(start in the file,
/// length)`, in one extent.
#[derive(Clone, Debug)]
pub(crate) struct Item {
    pub id: u32,
    pub data: Vec<u8>,
    at: usize,
}

/// A HEIF file's structure, as far as the edits need it.
#[derive(Clone, Debug)]
pub(crate) struct Heif {
    meta: Bx,
    inner: Vec<Bx>,
    iloc: Iloc,
    iinf_version: u8,
    /// "iref"'s version, where the file has one.
    iref_version: Option<u8>,
    /// Where "idat"'s data starts, where the file has one.
    idat: Option<usize>,
    primary: u32,
    /// The file's last box, if it's an "mdat" ending the file: its start and header's length.
    last_mdat: Option<(usize, usize)>,
    /// Whether the file has a "moov" box, an image sequence's, whose offsets wouldn't move.
    moov: bool,
    pub exif: Option<Item>,
    pub xmp: Option<Item>,
}

/// Whether the bytes are a HEIF file's, by its "ftyp" box and brands.
pub(crate) fn is_heif(bytes: &[u8]) -> bool {
    if bytes.get(4..8) != Some(b"ftyp") {
        return false;
    }
    let size = bytes.get(0..4).map_or(0, |s| u32::from_be_bytes(s.try_into().unwrap()) as usize).min(bytes.len());
    // The major brand, the minor version, then the compatible brands.
    let brands = bytes.get(8..12).into_iter().chain(bytes.get(16..size).unwrap_or_default().chunks_exact(4));
    brands.into_iter().any(|b| [b"heic", b"heix", b"heim", b"heis", b"mif1", b"msf1"].iter().any(|k| b == *k))
}

impl Heif {
    pub(crate) fn parse(b: &[u8]) -> Result<Heif, String> {
        let top = boxes(b, 0, b.len())?;
        let meta = *top.iter().find(|x| &x.kind == b"meta").ok_or("has no \"meta\" box")?;
        if meta.content != meta.start + 8 {
            return Err(layout());
        }
        // "meta" is a full box: its version and flags come first.
        let inner = boxes(b, meta.content + 4, meta.end)?;
        if inner.iter().any(|x| x.content != x.start + 8) {
            return Err(layout());
        }
        let find = |kind: &[u8; 4]| inner.iter().find(|x| &x.kind == kind).copied();
        let iloc_box = find(b"iloc").ok_or("has no item locations")?;
        let iloc = Iloc::parse(&b[iloc_box.content..iloc_box.end])?;
        // The item list must come back the same once written again, or it's left alone.
        if iloc.assemble()? != b[iloc_box.start..iloc_box.end] {
            return Err(layout());
        }
        let iinf = find(b"iinf").ok_or("has no item information")?;
        let iinf_version = b[iinf.content];
        let infos: Vec<Info> = boxes(b, iinf.content + if iinf_version == 0 { 6 } else { 8 }, iinf.end)?
            .iter()
            .filter(|x| &x.kind == b"infe")
            .filter_map(|x| item_info(&b[x.content..x.end]))
            .collect();
        let pitm = find(b"pitm").ok_or("has no primary image")?;
        let mut at = pitm.content;
        let primary = if b[at] == 0 {
            at += 4;
            number(b, &mut at, 2)?
        } else {
            at += 4;
            number(b, &mut at, 4)?
        } as u32;
        let iref_version = find(b"iref").map(|x| b[x.content]);
        let idat = find(b"idat").map(|x| x.content);
        let last = top.last().copied();
        let last_mdat = last.filter(|x| &x.kind == b"mdat" && x.end == b.len()).map(|x| (x.start, x.content - x.start));
        let moov = top.iter().any(|x| &x.kind == b"moov");

        let refs = match find(b"iref") {
            Some(iref) => references(b, iref)?,
            None => Vec::new(),
        };
        let exif = describing(&infos, &refs, primary, |i| &i.kind == b"Exif").map_err(|()| "has two Exif items, which PhotoMatch doesn't write yet")?;
        let xmp = describing(&infos, &refs, primary, |i| &i.kind == b"mime" && i.content_type == "application/rdf+xml").map_err(|()| "has two XMP packets, which PhotoMatch doesn't write yet")?;
        if xmp.is_some_and(|i| !i.encoding.is_empty()) {
            return Err("has its XMP packet compressed, which PhotoMatch doesn't write yet".into());
        }
        let mut heif = Heif { meta, inner, iloc, iinf_version, iref_version, idat, primary, last_mdat, moov, exif: None, xmp: None };
        heif.exif = exif.map(|i| heif.item(b, i)).transpose()?;
        heif.xmp = xmp.map(|i| heif.item(b, i)).transpose()?;
        Ok(heif)
    }

    /// An item's data, if it lies in one extent of this file; none where its extent is empty, as
    /// ExifTool leaves an item whose details it removed.
    fn item(&self, b: &[u8], info: &Info) -> Result<Item, String> {
        if info.protected {
            return Err("has a protected item, which PhotoMatch doesn't write".into());
        }
        let place = self.iloc.entries.iter().find(|e| e.id == info.id).ok_or("has an item with no location")?;
        let [(_, offset, length)] = place.extents[..] else {
            return Err("has an item in several pieces, which PhotoMatch doesn't write yet".into());
        };
        if place.data_reference != 0 {
            return Err("has an item in another file, which PhotoMatch doesn't write".into());
        }
        let at = match place.method() {
            0 => 0,
            1 => self.idat.ok_or_else(layout)?,
            _ => return Err("has an item made of others, which PhotoMatch doesn't write".into()),
        } + (place.base + offset) as usize;
        let data = b.get(at..at + length as usize).ok_or("has an item past its end")?.to_vec();
        Ok(Item { id: info.id, data, at })
    }

    /// Every item's data but the Exif and XMP items', by its ID, for the tests.
    #[cfg(test)]
    pub(crate) fn image_items(&self, b: &[u8]) -> Vec<(u32, Vec<u8>)> {
        let skip = [self.exif.as_ref().map(|i| i.id), self.xmp.as_ref().map(|i| i.id)];
        self.iloc
            .entries
            .iter()
            .filter(|e| !skip.contains(&Some(e.id)) && e.data_reference == 0 && e.method() <= 1)
            .map(|e| {
                let base = if e.method() == 1 { self.idat.unwrap_or(0) } else { 0 };
                let data = e.extents.iter().filter(|x| x.2 > 0).flat_map(|&(_, offset, length)| {
                    let at = base + (e.base + offset) as usize;
                    b[at..at + length as usize].to_vec()
                });
                (e.id, data.collect())
            })
            .collect()
    }

    /// Where each item's data lies in the file, but the Exif and XMP items': every extent,
    /// `(start, length)`, that the edits must keep byte for byte.
    fn others(&self) -> Vec<(usize, usize)> {
        let skip = [self.exif.as_ref().map(|i| i.id), self.xmp.as_ref().map(|i| i.id)];
        let mut out = Vec::new();
        for e in self.iloc.entries.iter().filter(|e| !skip.contains(&Some(e.id)) && e.data_reference == 0) {
            let base = match e.method() {
                0 => 0,
                1 => match self.idat {
                    Some(at) => at,
                    None => continue,
                },
                _ => continue,
            };
            out.extend(e.extents.iter().filter(|x| x.2 > 0).map(|&(_, offset, length)| (base + (e.base + offset) as usize, length as usize)));
        }
        out
    }

    /// The file with the Exif item's new data, `exif`, and the XMP item's, `xmp`, where given,
    /// each item made where missing; the windows where it lines up with `old`, for the journal;
    /// and the stretches kept byte for byte, `(start in old, start in new, length)`, for the checks.
    #[allow(clippy::type_complexity)]
    pub(crate) fn assemble(&self, old: &[u8], exif: Option<Vec<u8>>, xmp: Option<Vec<u8>>) -> Result<(Vec<u8>, Vec<(usize, usize, usize)>, Vec<(usize, usize, usize)>), String> {
        // Each item written: its item where it lies, if any, its new data, its type.
        let writes: Vec<(Option<&Item>, Vec<u8>, &[u8; 4])> = [(self.exif.as_ref(), exif, b"Exif"), (self.xmp.as_ref(), xmp, b"mime")].into_iter().filter_map(|(item, data, kind)| data.map(|d| (item, d, kind))).collect();
        let made: Vec<&[u8; 4]> = writes.iter().filter(|w| w.0.is_none()).map(|w| w.2).collect();

        // New items' IDs, after the highest; their information and their references.
        let mut next = self.iloc.entries.iter().map(|e| e.id).max().unwrap_or(0);
        let mut new_ids = Vec::new();
        for _ in &made {
            next += 1;
            new_ids.push(next);
        }
        let narrow = self.iloc.version < 2;
        if narrow && next > 0xFFFF {
            return Err(layout());
        }
        let infes: Vec<Vec<u8>> = made
            .iter()
            .zip(&new_ids)
            .map(|(kind, &id)| {
                let mut c = if id <= 0xFFFF { [vec![2, 0, 0, 0], (id as u16).to_be_bytes().to_vec()].concat() } else { [vec![3, 0, 0, 0], id.to_be_bytes().to_vec()].concat() };
                c.extend([0, 0]);
                c.extend(*kind);
                c.push(0);
                if *kind == b"mime" {
                    c.extend(b"application/rdf+xml\0");
                }
                boxed(b"infe", &c)
            })
            .collect();
        let wide_ref = self.iref_version == Some(1) || next > 0xFFFF;
        if wide_ref && self.iref_version == Some(0) {
            return Err(layout());
        }
        let refs: Vec<u8> = new_ids
            .iter()
            .flat_map(|&id| {
                let mut c = Vec::new();
                if wide_ref {
                    c.extend(id.to_be_bytes());
                    c.extend(1u16.to_be_bytes());
                    c.extend(self.primary.to_be_bytes());
                } else {
                    c.extend((id as u16).to_be_bytes());
                    c.extend(1u16.to_be_bytes());
                    c.extend((self.primary as u16).to_be_bytes());
                }
                boxed(b"cdsc", &c)
            })
            .collect();
        if !made.is_empty() && self.moov {
            return Err("is an image sequence, whose details PhotoMatch doesn't write yet".into());
        }

        // The item list as it will be, its values set below once "meta"'s growth is known.
        let mut iloc = self.iloc.clone();
        for &id in &new_ids {
            iloc.entries.push(Location { id, method_word: 0, data_reference: 0, base: 0, extents: vec![(0, 0, 0)] });
        }
        let meta_of = |iloc: &Iloc| -> Result<(Vec<u8>, Vec<(usize, usize)>), String> {
            let mut content = old[self.meta.content..self.meta.content + 4].to_vec();
            // Each box's start, in the old "meta" and the new.
            let mut moved = Vec::new();
            for x in &self.inner {
                let at = self.meta.start + 8 + content.len();
                moved.push((x.start, at));
                match &x.kind {
                    b"iloc" => content.extend(iloc.assemble()?),
                    b"iinf" if !infes.is_empty() => {
                        let count_at = x.content + 4;
                        let wide = if self.iinf_version == 0 { 2 } else { 4 };
                        let mut at = count_at;
                        let count = number(old, &mut at, wide)? + infes.len() as u64;
                        let mut c = old[x.content..count_at].to_vec();
                        put(&mut c, count, wide)?;
                        c.extend(&old[at..x.end]);
                        c.extend(infes.concat());
                        content.extend(boxed(b"iinf", &c));
                    }
                    b"iref" if !refs.is_empty() => content.extend(boxed(b"iref", &[&old[x.content..x.end], &refs[..]].concat())),
                    _ => content.extend(&old[x.start..x.end]),
                }
            }
            if self.iref_version.is_none() && !refs.is_empty() {
                content.extend(boxed(b"iref", &[&[u8::from(wide_ref), 0, 0, 0][..], &refs[..]].concat()));
            }
            Ok((boxed(b"meta", &content), moved))
        };
        let (first, inner_moved) = meta_of(&iloc)?;
        let growth = first.len() - (self.meta.end - self.meta.start);
        let meta_end = self.meta.end;
        // Where a byte of the old file lies in the new: inside "meta", by its box's move.
        let place = |at: usize| -> usize {
            if at >= meta_end {
                at + growth
            } else if at >= self.meta.start {
                inner_moved.iter().rev().find(|(s, _)| *s <= at).map_or(at, |(s, n)| n + (at - s))
            } else {
                at
            }
        };

        // Every offset into this file past "meta" moves with its growth.
        if growth > 0 {
            for e in iloc.entries.iter_mut().filter(|e| e.method() == 0 && e.data_reference == 0 && !new_ids.contains(&e.id)) {
                if self.iloc.base_size > 0 && e.base > 0 {
                    if e.base as usize >= meta_end {
                        e.base += growth as u64;
                    } else {
                        for x in e.extents.iter_mut().filter(|x| (e.base + x.1) as usize >= meta_end) {
                            x.1 += growth as u64;
                        }
                    }
                } else {
                    for x in e.extents.iter_mut().filter(|x| x.1 as usize >= meta_end) {
                        x.1 += growth as u64;
                    }
                }
            }
        }

        // Each item's data: in place where it fits, else at the end.
        let mut end_data = Vec::new();
        let mut in_place: Vec<(usize, Vec<u8>, usize)> = Vec::new();
        let mut zeroed: Vec<(usize, usize)> = Vec::new();
        let (end_start, new_mdat) = match self.last_mdat {
            Some(_) => (old.len() + growth, false),
            None => (old.len() + growth + 8, true),
        };
        let mut new_iter = new_ids.iter();
        for (item, data, _) in &writes {
            let id = match item {
                Some(i) => i.id,
                None => *new_iter.next().unwrap(),
            };
            let entry = iloc.entries.iter_mut().find(|e| e.id == id).unwrap();
            match item {
                Some(i) if data.len() <= i.data.len() => {
                    in_place.push((place(i.at), data.clone(), i.data.len()));
                    entry.extents[0].2 = data.len() as u64;
                }
                _ => {
                    if let Some(i) = item {
                        zeroed.push((place(i.at), i.data.len()));
                    }
                    let at = (end_start + end_data.len()) as u64;
                    if iloc.version >= 1 {
                        entry.method_word &= !0x0F;
                    }
                    if iloc.base_size > 0 {
                        entry.base = 0;
                    } else if iloc.offset_size == 0 {
                        return Err(layout());
                    }
                    entry.extents[0].1 = at;
                    entry.extents[0].2 = data.len() as u64;
                    end_data.extend(data);
                }
            }
        }
        let (meta, moved) = meta_of(&iloc)?;
        if meta.len() != first.len() || moved != inner_moved {
            return Err(layout());
        }

        let mut new = Vec::with_capacity(old.len() + growth + end_data.len() + 8);
        new.extend(&old[..self.meta.start]);
        new.extend(&meta);
        new.extend(&old[meta_end..]);
        for (at, data, room) in &in_place {
            new[*at..*at + data.len()].copy_from_slice(data);
            new[*at + data.len()..*at + room].fill(0);
        }
        for &(at, len) in &zeroed {
            new[at..at + len].fill(0);
        }
        if !end_data.is_empty() {
            if new_mdat {
                new.extend(((end_data.len() + 8) as u32).to_be_bytes());
                new.extend(b"mdat");
            } else if let Some((start, header)) = self.last_mdat {
                let at = start + growth;
                match header {
                    8 if new[at..at + 4] != [0, 0, 0, 0] => {
                        let size = u32::from_be_bytes(new[at..at + 4].try_into().unwrap()) as u64 + end_data.len() as u64;
                        let size = u32::try_from(size).map_err(|_| layout())?;
                        new[at..at + 4].copy_from_slice(&size.to_be_bytes());
                    }
                    16 => {
                        let size = u64::from_be_bytes(new[at + 8..at + 16].try_into().unwrap()) + end_data.len() as u64;
                        new[at + 8..at + 16].copy_from_slice(&size.to_be_bytes());
                    }
                    _ => {}
                }
            }
            new.extend(&end_data);
        }

        let windows = if growth == 0 { vec![(0, 0, old.len())] } else { vec![(0, 0, self.meta.start), (meta_end, meta_end + growth, old.len() - meta_end)] };
        let kept = self.others().into_iter().map(|(at, len)| (at, place(at), len)).collect();
        Ok((new, windows, kept))
    }
}

/// A HEIF file's photo alone, for a copy without its details (PhotoMatch's record 0113): the
/// primary image and the items it's made of, a grid's tiles by its "dimg" references, each
/// item's data byte for byte; every item's property, "ipco", kept as it was, so the colour
/// profile, "colr", and the rotation, "irot" and "imir", with it; "ipma" naming the items kept.
/// The Exif and XMP items go, a thumbnail, an auxiliary image, a gain map or a depth map, with
/// whatever "grpl" groups; "meta"'s other boxes but "hdlr", "dinf" and "pitm", and the file's
/// other boxes but "ftyp". Written anew: "ftyp", "meta", then one "mdat" holding each item kept
/// in turn, in one extent; "idat"'s items in a new "idat".
pub(crate) fn bare(b: &[u8]) -> Result<Vec<u8>, String> {
    let image = Image::of(b)?;
    let top = boxes(b, 0, b.len())?;
    let ftyp = top.iter().find(|x| &x.kind == b"ftyp").ok_or("has no \"ftyp\" box")?;
    let meta = top.iter().find(|x| &x.kind == b"meta").ok_or("has no \"meta\" box")?;
    let inner = boxes(b, meta.content + 4, meta.end)?;
    let find = |kind: &[u8; 4]| inner.iter().find(|x| &x.kind == kind).copied();
    let kept = |id: u32| image.items.iter().any(|(i, _)| *i == id);

    // "iinf": the kept items' "infe" boxes, as they were.
    let iinf = find(b"iinf").ok_or("has no item information")?;
    let wide = if b[iinf.content] == 0 { 2 } else { 4 };
    let infes: Vec<Bx> = boxes(b, iinf.content + 4 + wide, iinf.end)?.into_iter().filter(|x| &x.kind == b"infe" && item_info(&b[x.content..x.end]).is_some_and(|i| kept(i.id))).collect();
    let mut c = b[iinf.content..iinf.content + 4].to_vec();
    put(&mut c, infes.len() as u64, wide as u8)?;
    infes.iter().for_each(|x| c.extend(&b[x.start..x.end]));
    let iinf_box = boxed(b"iinf", &c);

    // "iref": references between kept items, in "iref"'s own width.
    let iref_box = match find(b"iref") {
        Some(iref) => {
            let wide = if b[iref.content] == 0 { 2 } else { 4 };
            let mut c = b[iref.content..iref.content + 4].to_vec();
            for (kind, from, to) in references(b, iref)? {
                let to: Vec<u32> = to.into_iter().filter(|&t| kept(t)).collect();
                if !kept(from) || to.is_empty() {
                    continue;
                }
                let mut r = Vec::new();
                put(&mut r, u64::from(from), wide)?;
                put(&mut r, to.len() as u64, 2)?;
                for t in to {
                    put(&mut r, u64::from(t), wide)?;
                }
                c.extend(boxed(&kind, &r));
            }
            (c.len() > 4).then(|| boxed(b"iref", &c))
        }
        None => None,
    };

    // "iprp": "ipco" as it was, each "ipma" naming the kept items only.
    let iprp_box = match find(b"iprp") {
        Some(iprp) => {
            let mut c = Vec::new();
            for x in boxes(b, iprp.content, iprp.end)? {
                match &x.kind {
                    b"ipma" => c.extend(associations_kept(b, x, &kept)?),
                    _ => c.extend(&b[x.start..x.end]),
                }
            }
            boxed(b"iprp", &c)
        }
        None => Vec::new(),
    };

    // The data: in "idat" for an item read from it, else in "mdat"; each item's place set once
    // "meta"'s length is known.
    let iloc_box = find(b"iloc").ok_or("has no item locations")?;
    let old_iloc = Iloc::parse(&b[iloc_box.content..iloc_box.end])?;
    let in_idat = |id: u32| old_iloc.entries.iter().any(|e| e.id == id && e.method() == 1);
    let any_idat = image.items.iter().any(|(id, _)| in_idat(*id));
    let version = if any_idat { old_iloc.version.max(1) } else { old_iloc.version };
    let mut idat: Vec<u8> = Vec::new();
    let mut mdat: Vec<u8> = Vec::new();
    let mut entries = Vec::new();
    for (id, data) in &image.items {
        let old = old_iloc.entries.iter().find(|e| e.id == *id).ok_or("has an item with no location")?;
        let (method_word, offset) = if in_idat(*id) {
            idat.extend(data);
            ((old.method_word & !0x0F) | 1, idat.len() - data.len())
        } else {
            mdat.extend(data);
            (old.method_word & !0x0F, mdat.len() - data.len())
        };
        entries.push(Location { id: *id, method_word: if version >= 1 { method_word } else { 0 }, data_reference: 0, base: 0, extents: vec![(0, offset as u64, data.len() as u64)] });
    }
    let iloc_of = |entries: Vec<Location>| Iloc { version, flags: [0, 0, 0], offset_size: 4, length_size: 4, base_size: 0, sizes_byte: 0, index_size: 0, entries };
    let meta_of = |iloc: &Iloc| -> Result<Vec<u8>, String> {
        let mut c = b[meta.content..meta.content + 4].to_vec();
        for x in &inner {
            match &x.kind {
                b"hdlr" | b"dinf" | b"pitm" => c.extend(&b[x.start..x.end]),
                b"iinf" => c.extend(&iinf_box),
                b"iref" => c.extend(iref_box.iter().flatten()),
                b"iprp" => c.extend(&iprp_box),
                b"iloc" => c.extend(iloc.assemble()?),
                b"idat" => {}
                _ => {}
            }
        }
        if !idat.is_empty() {
            c.extend(boxed(b"idat", &idat));
        }
        Ok(boxed(b"meta", &c))
    };
    let first = meta_of(&iloc_of(entries.clone()))?;
    let mdat_start = (ftyp.end - ftyp.start) + first.len() + 8;
    for e in entries.iter_mut().filter(|e| e.method() == 0) {
        e.extents[0].1 += mdat_start as u64;
    }
    if entries.iter().any(|e| e.extents[0].1 + e.extents[0].2 > u64::from(u32::MAX)) || mdat.len() + 8 > u32::MAX as usize {
        return Err("is too large for its copy's item list".into());
    }
    let meta_box = meta_of(&iloc_of(entries))?;
    let mut out = b[ftyp.start..ftyp.end].to_vec();
    out.extend(meta_box);
    out.extend(((mdat.len() + 8) as u32).to_be_bytes());
    out.extend(b"mdat");
    out.extend(mdat);
    Ok(out)
}

/// An "ipma" box with only the entries of the items `kept` names, each as it was.
fn associations_kept(b: &[u8], ipma: Bx, kept: &dyn Fn(u32) -> bool) -> Result<Vec<u8>, String> {
    let version = *b.get(ipma.content).ok_or_else(layout)?;
    let wide_props = b.get(ipma.content + 3).ok_or_else(layout)? & 1 == 1;
    let mut at = ipma.content + 4;
    let count = number(b, &mut at, 4)?;
    let mut list: Vec<u8> = Vec::new();
    let mut kept_count = 0u32;
    for _ in 0..count {
        let start = at;
        let id = number(b, &mut at, if version < 1 { 2 } else { 4 })? as u32;
        let n = number(b, &mut at, 1)?;
        at += n as usize * if wide_props { 2 } else { 1 };
        if at > ipma.end {
            return Err(layout());
        }
        if kept(id) {
            list.extend(&b[start..at]);
            kept_count += 1;
        }
    }
    let mut c = b[ipma.content..ipma.content + 4].to_vec();
    c.extend(kept_count.to_be_bytes());
    c.extend(list);
    Ok(boxed(b"ipma", &c))
}

/// A HEIF file's photo: its primary image's ID, and that image's items, the primary and those it's
/// made of by "dimg", in that order, each with its data; and its properties, "ipco", as they
/// are. Two copies are the same photo when these are the same.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Image {
    pub primary: u32,
    pub items: Vec<(u32, Vec<u8>)>,
    pub properties: Vec<u8>,
}

impl Image {
    pub(crate) fn of(b: &[u8]) -> Result<Image, String> {
        let top = boxes(b, 0, b.len())?;
        if top.iter().any(|x| &x.kind == b"moov") {
            return Err("is an image sequence, which PhotoMatch doesn't copy without details yet".into());
        }
        let meta = *top.iter().find(|x| &x.kind == b"meta").ok_or("has no \"meta\" box")?;
        if meta.content != meta.start + 8 {
            return Err(layout());
        }
        let inner = boxes(b, meta.content + 4, meta.end)?;
        let find = |kind: &[u8; 4]| inner.iter().find(|x| &x.kind == kind).copied();
        let pitm = find(b"pitm").ok_or("has no primary image")?;
        let mut at = pitm.content + 4;
        let primary = number(b, &mut at, if b[pitm.content] == 0 { 2 } else { 4 })? as u32;
        let refs = match find(b"iref") {
            Some(iref) => references(b, iref)?,
            None => Vec::new(),
        };
        let mut ids = vec![primary];
        let mut i = 0;
        while i < ids.len() {
            let of = ids[i];
            for (_, _, to) in refs.iter().filter(|(kind, from, _)| kind == b"dimg" && *from == of) {
                for &t in to {
                    if !ids.contains(&t) {
                        ids.push(t);
                    }
                }
            }
            i += 1;
        }
        let iinf = find(b"iinf").ok_or("has no item information")?;
        let infos: Vec<Info> = boxes(b, iinf.content + if b[iinf.content] == 0 { 6 } else { 8 }, iinf.end)?
            .iter()
            .filter(|x| &x.kind == b"infe")
            .filter_map(|x| item_info(&b[x.content..x.end]))
            .collect();
        let iloc_box = find(b"iloc").ok_or("has no item locations")?;
        let iloc = Iloc::parse(&b[iloc_box.content..iloc_box.end])?;
        let idat = find(b"idat").map(|x| (x.content, x.end));
        let mut items = Vec::new();
        for id in ids {
            let info = infos.iter().find(|i| i.id == id).ok_or("has an image item with no information")?;
            if info.protected {
                return Err("has a protected image, which PhotoMatch doesn't copy".into());
            }
            let place = iloc.entries.iter().find(|e| e.id == id).ok_or("has an image item with no location")?;
            if place.data_reference != 0 {
                return Err("has an image in another file, which PhotoMatch doesn't copy".into());
            }
            let (base, end) = match place.method() {
                0 => (0, b.len()),
                1 => idat.ok_or_else(layout)?,
                _ => return Err("has an image item made of others' data, which PhotoMatch doesn't copy yet".into()),
            };
            let mut data = Vec::new();
            for &(_, offset, length) in &place.extents {
                let from = base + (place.base + offset) as usize;
                // A length of nought runs to the end of the data, in ISO/IEC 14496-12's "iloc".
                let to = if length == 0 { end } else { from + length as usize };
                data.extend(b.get(from..to).filter(|_| to <= end).ok_or("has an image item past its end")?);
            }
            items.push((id, data));
        }
        let properties = match find(b"iprp") {
            Some(iprp) => boxes(b, iprp.content, iprp.end)?.into_iter().find(|x| &x.kind == b"ipco").map(|x| b[x.start..x.end].to_vec()).unwrap_or_default(),
            None => Vec::new(),
        };
        Ok(Image { primary, items, properties })
    }
}

/// An Exif item's data split as HEIF has it: the four bytes giving the TIFF header's offset and
/// what comes before the header, then the TIFF block.
pub(crate) fn exif_parts(data: &[u8]) -> Result<(Vec<u8>, Vec<u8>), String> {
    let skip = data.get(0..4).map(|s| u32::from_be_bytes(s.try_into().unwrap()) as usize).ok_or("has an Exif item too short to read")?;
    let tiff = data.get(4 + skip..).ok_or("has an Exif item too short to read")?;
    Ok((data[..4 + skip].to_vec(), tiff.to_vec()))
}

/// The start of an Exif item made: the TIFF header's offset, past "Exif\0\0", as Apple writes it.
pub(crate) const EXIF_PREFIX: &[u8] = b"\0\0\0\x06Exif\0\0";

#[cfg(test)]
mod tests {
    use super::*;

    /// A HEIF file made of `items`, each `(id, type, data)`, a "mime" item an XMP packet, item 1
    /// the primary image; and `refs`, each `(kind, from, to)`, in "iref" where there are any.
    fn made(items: &[(u32, &[u8; 4], &[u8])], refs: &[(&[u8; 4], u32, u32)]) -> Vec<u8> {
        let ftyp = boxed(b"ftyp", b"heic\0\0\0\0mif1heic");
        let pitm = boxed(b"pitm", &[0, 0, 0, 0, 0, 1]);
        let mut iinf = vec![0, 0, 0, 0];
        iinf.extend((items.len() as u16).to_be_bytes());
        for &(id, kind, _) in items {
            let mut c = vec![2, 0, 0, 0];
            c.extend((id as u16).to_be_bytes());
            c.extend([0, 0]);
            c.extend(kind);
            c.push(0);
            if kind == b"mime" {
                c.extend(b"application/rdf+xml\0");
            }
            iinf.extend(boxed(b"infe", &c));
        }
        let iinf = boxed(b"iinf", &iinf);
        let iref = if refs.is_empty() {
            Vec::new()
        } else {
            let list: Vec<u8> = refs.iter().flat_map(|&(kind, from, to)| boxed(kind, &[(from as u16).to_be_bytes(), 1u16.to_be_bytes(), (to as u16).to_be_bytes()].concat())).collect();
            boxed(b"iref", &[&[0, 0, 0, 0][..], &list].concat())
        };
        // "iloc" of version 0: offsets and lengths of four bytes, no base offset, one extent each.
        let meta_len = 12 + pitm.len() + iinf.len() + iref.len() + 16 + items.len() * 14;
        let mut at = ftyp.len() + meta_len + 8;
        let mut iloc = vec![0, 0, 0, 0, 0x44, 0];
        iloc.extend((items.len() as u16).to_be_bytes());
        for &(id, _, data) in items {
            iloc.extend((id as u16).to_be_bytes());
            iloc.extend([0, 0, 0, 1]);
            iloc.extend((at as u32).to_be_bytes());
            iloc.extend((data.len() as u32).to_be_bytes());
            at += data.len();
        }
        let meta = boxed(b"meta", &[&[0, 0, 0, 0][..], &pitm, &iinf, &iref, &boxed(b"iloc", &iloc)].concat());
        assert_eq!(meta.len(), meta_len);
        let mdat = boxed(b"mdat", &items.iter().flat_map(|i| i.2.to_vec()).collect::<Vec<u8>>());
        [ftyp, meta, mdat].concat()
    }

    const PHOTO: (u32, &[u8; 4], &[u8]) = (1, b"hvc1", b"the photo's pixels");
    const EXIF: (u32, &[u8; 4], &[u8]) = (2, b"Exif", b"\0\0\0\x06Exif\0\0MM\0*\0\0\0\x08\0\0\0\0\0\0");
    const ITS_XMP: (u32, &[u8; 4], &[u8]) = (3, b"mime", b"<x:xmpmeta>the photo's</x:xmpmeta>");
    const GAIN_MAP: (u32, &[u8; 4], &[u8]) = (4, b"hvc1", b"the gain map's pixels");
    const GAIN_MAP_XMP: (u32, &[u8; 4], &[u8]) = (5, b"mime", b"<x:xmpmeta>the gain map's</x:xmpmeta>");

    /// An iPhone's photo: its Exif and XMP describe it, a gain map is its auxiliary image, and the
    /// gain map's own XMP describes the gain map. The photo's XMP is the one written, the gain
    /// map's left byte for byte, wherever each lies in the item list.
    #[test]
    fn the_photo_s_own_xmp_is_written_and_its_gain_map_s_left() {
        for (own, other) in [(3, 5), (5, 3)] {
            let refs = [(b"cdsc", 2, 1), (b"cdsc", own, 1), (b"auxl", 4, 1), (b"cdsc", other, 4)];
            let file = made(&[PHOTO, EXIF, ITS_XMP, GAIN_MAP, GAIN_MAP_XMP], &refs);
            let heif = Heif::parse(&file).unwrap();
            assert_eq!(heif.exif.as_ref().map(|i| i.id), Some(2));
            assert_eq!(heif.xmp.as_ref().map(|i| i.id), Some(own));

            let longer = b"<x:xmpmeta>the photo's, with a title long enough to move</x:xmpmeta>".to_vec();
            let (new, _, _) = heif.assemble(&file, None, Some(longer.clone())).unwrap();
            let again = Heif::parse(&new).unwrap();
            assert_eq!(again.xmp.as_ref().map(|i| (i.id, i.data.clone())), Some((own, longer)));
            assert_eq!(again.image_items(&new), heif.image_items(&file), "the gain map's XMP and every image item the same");
        }
    }

    /// Where only the gain map has XMP, the photo's is made, describing the photo, and the gain
    /// map's is left as it is.
    #[test]
    fn the_photo_s_xmp_is_made_where_only_its_gain_map_has_one() {
        let file = made(&[PHOTO, EXIF, GAIN_MAP, GAIN_MAP_XMP], &[(b"cdsc", 2, 1), (b"auxl", 4, 1), (b"cdsc", 5, 4)]);
        let heif = Heif::parse(&file).unwrap();
        assert!(heif.xmp.is_none());
        let xmp = b"<x:xmpmeta>made</x:xmpmeta>".to_vec();
        let (new, _, _) = heif.assemble(&file, None, Some(xmp.clone())).unwrap();
        let again = Heif::parse(&new).unwrap();
        assert_eq!(again.xmp.as_ref().map(|i| (i.id, i.data.clone())), Some((6, xmp)));
        assert_eq!(again.image_items(&new), heif.image_items(&file));
    }

    /// The photo alone: the primary image and its grid's tiles, each byte for byte; its Exif, its
    /// XMP, its gain map and the gain map's XMP gone, from the item list and from the file's bytes.
    #[test]
    fn the_photo_alone_keeps_its_image_and_tiles_and_nothing_else() {
        const TILE_ONE: (u32, &[u8; 4], &[u8]) = (6, b"hvc1", b"the first tile's pixels");
        const TILE_TWO: (u32, &[u8; 4], &[u8]) = (7, b"hvc1", b"the second tile's pixels");
        let grid: (u32, &[u8; 4], &[u8]) = (1, b"grid", b"\0\0\0\x01\0\x10\0\x08");
        let refs = [(b"dimg", 1, 6), (b"dimg", 1, 7), (b"cdsc", 2, 1), (b"cdsc", 3, 1), (b"auxl", 4, 1), (b"cdsc", 5, 4)];
        let file = made(&[grid, EXIF, ITS_XMP, GAIN_MAP, GAIN_MAP_XMP, TILE_ONE, TILE_TWO], &refs);
        let before = Image::of(&file).unwrap();
        assert_eq!(before.items.iter().map(|i| i.0).collect::<Vec<_>>(), [1, 6, 7]);
        let new = bare(&file).unwrap();
        assert_eq!(Image::of(&new).unwrap(), before, "the same photo");
        let heif = Heif::parse(&new).unwrap();
        assert!(heif.exif.is_none() && heif.xmp.is_none());
        assert_eq!(heif.iloc.entries.iter().map(|e| e.id).collect::<Vec<_>>(), [1, 6, 7]);
        let found = |needle: &[u8]| new.windows(needle.len()).any(|w| w == needle);
        assert!(!found(b"Exif") && !found(b"xmpmeta") && !found(b"gain map") && !found(b"auxl") && !found(b"cdsc"));
        assert!(found(b"first tile") && found(b"dimg"));
        assert_eq!(bare(&new).unwrap(), new, "nothing more to take out");
    }

    /// A file without references: its one XMP packet is the photo's; two are refused, as two
    /// that each describe the photo are.
    #[test]
    fn an_xmp_naming_nothing_is_the_photo_s_and_two_are_refused() {
        let file = made(&[PHOTO, EXIF, ITS_XMP], &[]);
        assert_eq!(Heif::parse(&file).unwrap().xmp.map(|i| i.id), Some(3));
        let two = |refs: &[(&[u8; 4], u32, u32)]| Heif::parse(&made(&[PHOTO, EXIF, ITS_XMP, GAIN_MAP, GAIN_MAP_XMP], refs)).unwrap_err();
        assert!(two(&[]).contains("two XMP packets"));
        assert!(two(&[(b"cdsc", 3, 1), (b"cdsc", 5, 1)]).contains("two XMP packets"));
    }
}
