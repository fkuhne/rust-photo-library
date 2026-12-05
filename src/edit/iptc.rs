//! IPTC edited inside Photoshop's resources, as a JPEG's APP13 holds them (PhotoExif's record 0012,
//! the library's record 0029): each resource a signature, an ID, a padded name, a size and its data,
//! padded to an even length; IPTC is resource 0x0404, its datasets as IIM 4.2 lays them out. Only
//! the datasets asked change; the other resources and datasets are kept as they were. Photoshop's
//! digest of the IPTC, resource 0x0425, is made again when it matched the old IPTC, as ExifTool
//! does, so that Lightroom and Photoshop don't take the change for another app's.

use super::md5;

const IPTC: u16 = 0x0404;
const DIGEST: u16 = 0x0425;

#[derive(Clone, Debug)]
struct Resource {
    signature: [u8; 4],
    id: u16,
    /// The name as written: its length byte, its text and its padding.
    name: Vec<u8>,
    data: Vec<u8>,
}

/// Photoshop's resources, from the data after "Photoshop 3.0\0".
pub(crate) struct Resources {
    list: Vec<Resource>,
}

impl Resources {
    pub(crate) fn parse(data: &[u8]) -> Result<Resources, String> {
        let mut list = Vec::new();
        let mut i = 0;
        while i < data.len() {
            if data.len() - i < 4 || data[i..].iter().all(|&b| b == 0) {
                break;
            }
            let bad = || "has Photoshop resources PhotoMatch can't read".to_string();
            let signature: [u8; 4] = data.get(i..i + 4).ok_or_else(bad)?.try_into().unwrap();
            let id = u16::from_be_bytes(data.get(i + 4..i + 6).ok_or_else(bad)?.try_into().unwrap());
            let name_len = usize::from(*data.get(i + 6).ok_or_else(bad)?);
            let name_total = (1 + name_len).next_multiple_of(2);
            let name = data.get(i + 6..i + 6 + name_total).ok_or_else(bad)?.to_vec();
            let size_at = i + 6 + name_total;
            let size = u32::from_be_bytes(data.get(size_at..size_at + 4).ok_or_else(bad)?.try_into().unwrap()) as usize;
            let body = data.get(size_at + 4..size_at + 4 + size).ok_or_else(bad)?.to_vec();
            list.push(Resource { signature, id, name, data: body });
            i = size_at + 4 + size.next_multiple_of(2);
        }
        Ok(Resources { list })
    }

    pub(crate) fn assemble(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for r in &self.list {
            out.extend_from_slice(&r.signature);
            out.extend_from_slice(&r.id.to_be_bytes());
            out.extend_from_slice(&r.name);
            out.extend_from_slice(&(r.data.len() as u32).to_be_bytes());
            out.extend_from_slice(&r.data);
            if r.data.len() % 2 == 1 {
                out.push(0);
            }
        }
        out
    }

    pub(crate) fn iptc(&self) -> Option<&[u8]> {
        self.list.iter().find(|r| r.id == IPTC).map(|r| r.data.as_slice())
    }

    /// The IPTC block replaced by `new`, and the digest with it where it matched the old one.
    pub(crate) fn set_iptc(&mut self, new: Vec<u8>) {
        let Some(at) = self.list.iter().position(|r| r.id == IPTC) else { return };
        let old = std::mem::replace(&mut self.list[at].data, new);
        let new_digest = md5::digest(&self.list[at].data).to_vec();
        if let Some(digest) = self.list.iter_mut().find(|r| r.id == DIGEST) {
            if digest.data == md5::digest(&old) {
                digest.data = new_digest;
            }
        }
    }
}

/// IPTC's datasets, each kept as written but for those changed.
pub(crate) struct Datasets {
    list: Vec<Dataset>,
    /// What follows the last dataset, padding as a rule, kept.
    rest: Vec<u8>,
}

#[derive(Clone, Debug)]
struct Dataset {
    record: u8,
    number: u8,
    /// The dataset as written, its marker and length included: kept unless it changes.
    raw: Vec<u8>,
    data_at: usize,
}

impl Dataset {
    /// A dataset as IIM writes it: its marker, record, number and length, an extended one past
    /// 32,767 bytes, then its data.
    fn new(record: u8, number: u8, bytes: &[u8]) -> Dataset {
        let mut raw = vec![0x1C, record, number];
        if bytes.len() < 0x8000 {
            raw.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
        } else {
            raw.extend_from_slice(&[0x80, 0x04]);
            raw.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
        }
        let data_at = raw.len();
        raw.extend_from_slice(bytes);
        Dataset { record, number, raw, data_at }
    }
}

impl Datasets {
    pub(crate) fn parse(data: &[u8]) -> Result<Datasets, String> {
        let mut list = Vec::new();
        let mut i = 0;
        while i + 5 <= data.len() && data[i] == 0x1C {
            let mut len = usize::from(u16::from_be_bytes([data[i + 3], data[i + 4]]));
            let mut start = i + 5;
            if len & 0x8000 != 0 {
                let n = len & 0x7FFF;
                if n == 0 || n > 4 || start + n > data.len() {
                    return Err("has an IPTC dataset PhotoMatch can't read".into());
                }
                len = data[start..start + n].iter().fold(0, |v, &b| (v << 8) | usize::from(b));
                start += n;
            }
            if start + len > data.len() {
                return Err("has an IPTC dataset that reaches past its block".into());
            }
            list.push(Dataset { record: data[i + 1], number: data[i + 2], raw: data[i..start + len].to_vec(), data_at: start - i });
            i = start + len;
        }
        Ok(Datasets { list, rest: data[i..].to_vec() })
    }

    /// The first dataset's text, if the block has it.
    pub(crate) fn get(&self, record: u8, number: u8) -> Option<String> {
        let d = self.list.iter().find(|d| d.record == record && d.number == number)?;
        String::from_utf8(d.raw[d.data_at..].to_vec()).ok().map(|s| s.trim_end_matches('\0').to_string())
    }

    /// The first dataset's value replaced; nothing if the block hasn't it.
    pub(crate) fn set(&mut self, record: u8, number: u8, value: &str) {
        let Some(d) = self.list.iter_mut().find(|d| d.record == record && d.number == number) else { return };
        *d = Dataset::new(record, number, value.as_bytes());
    }

    /// Whether the block says its text is UTF-8: dataset 1:90 holding ESC % G (IIM 4.2, 1.5.2).
    pub(crate) fn says_utf8(&self) -> bool {
        self.list.iter().any(|d| d.record == 1 && d.number == 90 && d.raw[d.data_at..] == [0x1B, b'%', b'G'])
    }

    /// Whether every text of record 2 but dataset `except`'s is ASCII, so that the block may be
    /// marked UTF-8 as it is, the dataset `except` being replaced.
    pub(crate) fn text_is_ascii(&self, except: u8) -> bool {
        self.list.iter().filter(|d| d.record == 2 && d.number != 0 && d.number != except).all(|d| d.raw[d.data_at..].is_ascii())
    }

    /// Each value of a dataset, as the reader decodes them: UTF-8 where the block says so, else a
    /// character a byte.
    pub(crate) fn texts(&self, record: u8, number: u8) -> Vec<String> {
        let utf8 = self.says_utf8();
        self.list
            .iter()
            .filter(|d| d.record == record && d.number == number)
            .map(|d| {
                let bytes = &d.raw[d.data_at..];
                let text = match (utf8, std::str::from_utf8(bytes)) {
                    (true, Ok(t)) => t.to_string(),
                    _ => bytes.iter().map(|&b| char::from(b)).collect(),
                };
                text.trim_end_matches('\0').to_string()
            })
            .collect()
    }

    /// One value for a dataset: the first replaced and its repeats removed, or, where the block
    /// hasn't it, one put in its place, the datasets kept in the order of their record and number.
    pub(crate) fn put(&mut self, record: u8, number: u8, value: &[u8]) {
        let new = Dataset::new(record, number, value);
        match self.list.iter().position(|d| d.record == record && d.number == number) {
            Some(first) => {
                self.list[first] = new;
                let mut i = first + 1;
                while i < self.list.len() {
                    if self.list[i].record == record && self.list[i].number == number {
                        self.list.remove(i);
                    } else {
                        i += 1;
                    }
                }
            }
            None => {
                let at = self.list.iter().position(|d| (d.record, d.number) > (record, number)).unwrap_or(self.list.len());
                self.list.insert(at, new);
            }
        }
    }

    /// Removes every value of a dataset; whether there was one.
    pub(crate) fn remove(&mut self, record: u8, number: u8) -> bool {
        let before = self.list.len();
        self.list.retain(|d| !(d.record == record && d.number == number));
        self.list.len() != before
    }

    /// Marks the block's text UTF-8, with the envelope's version where it has none, as ExifTool
    /// does: the datasets added, by the reader's names and values.
    pub(crate) fn mark_utf8(&mut self) -> Vec<(&'static str, String)> {
        let mut added = Vec::new();
        if !self.list.iter().any(|d| d.record == 1 && d.number == 0) {
            self.put(1, 0, &[0, 4]);
            added.push(("EnvelopeRecordVersion", "4".to_string()));
        }
        self.put(1, 90, &[0x1B, b'%', b'G']);
        added.push(("CodedCharacterSet", "\u{1B}%G".to_string()));
        added
    }

    pub(crate) fn assemble(&self) -> Vec<u8> {
        let mut out: Vec<u8> = self.list.iter().flat_map(|d| d.raw.iter().copied()).collect();
        out.extend_from_slice(&self.rest);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dataset_changes_and_the_digest_follows_where_it_matched() {
        let iptc = [b"\x1C\x02\x00\x00\x02\x00\x04".as_slice(), b"\x1C\x02\x37\x00\x0820170507", b"\x1C\x02\x3C\x00\x06183433"].concat();
        let mut data = Vec::new();
        for (id, body) in [(0x03ED_u16, vec![1u8, 2, 3]), (IPTC, iptc.clone()), (DIGEST, md5::digest(&iptc).to_vec())] {
            data.extend_from_slice(b"8BIM");
            data.extend_from_slice(&id.to_be_bytes());
            data.extend_from_slice(&[0, 0]);
            data.extend_from_slice(&(body.len() as u32).to_be_bytes());
            data.extend_from_slice(&body);
            if body.len() % 2 == 1 {
                data.push(0);
            }
        }
        let mut resources = Resources::parse(&data).unwrap();
        assert_eq!(resources.assemble(), data, "back byte for byte");
        let mut sets = Datasets::parse(resources.iptc().unwrap()).unwrap();
        assert_eq!(sets.assemble(), iptc);
        assert_eq!(sets.get(2, 60).as_deref(), Some("183433"));
        sets.set(2, 60, "200433+0530");
        sets.set(2, 99, "not there");
        let new = sets.assemble();
        resources.set_iptc(new.clone());
        let again = Resources::parse(&resources.assemble()).unwrap();
        assert_eq!(Datasets::parse(again.iptc().unwrap()).unwrap().get(2, 60).as_deref(), Some("200433+0530"));
        assert_eq!(again.list.iter().find(|r| r.id == DIGEST).unwrap().data, md5::digest(&new).to_vec());
        assert_eq!(again.list[0].data, [1, 2, 3], "another resource kept");
    }

    #[test]
    fn a_text_is_put_in_order_its_repeats_removed_and_the_block_marked_utf8() {
        let block = [b"\x1C\x02\x00\x00\x02\x00\x04".as_slice(), b"\x1C\x02\x50\x00\x03Ana", b"\x1C\x02\x50\x00\x02Bo", b"\x1C\x02\x74\x00\x04(c)A"].concat();
        let mut sets = Datasets::parse(&block).unwrap();
        assert!(!sets.says_utf8() && sets.text_is_ascii(80));
        assert_eq!(sets.texts(2, 80), ["Ana", "Bo"]);
        sets.put(2, 80, "Ana Gonçalves".as_bytes());
        sets.put(2, 5, b"Tram 28");
        assert_eq!(sets.mark_utf8().len(), 2);
        assert!(sets.says_utf8());
        let order: Vec<(u8, u8)> = sets.list.iter().map(|d| (d.record, d.number)).collect();
        assert_eq!(order, [(1, 0), (1, 90), (2, 0), (2, 5), (2, 80), (2, 116)]);
        assert_eq!(sets.texts(2, 80), ["Ana Gonçalves"]);
        assert!(sets.remove(2, 116) && !sets.remove(2, 116));
        let again = Datasets::parse(&sets.assemble()).unwrap();
        assert_eq!(again.texts(2, 5), ["Tram 28"]);
        assert!(again.texts(2, 116).is_empty());
    }
}
