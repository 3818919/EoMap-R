use std::{fs, io, path::Path};

use encoding_rs::WINDOWS_1252;

const EIF_KEY_TYPE: usize = 9;

#[derive(Clone, Copy)]
pub enum Kind {
    Npc,
    Item,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Npc => "NPC",
            Self::Item => "Item",
        }
    }

    pub fn filename(self) -> &'static str {
        match self {
            Self::Npc => "dtn001.enf",
            Self::Item => "dat001.eif",
        }
    }

    pub fn decode(self, bytes: &[u8]) -> Option<Vec<Entry>> {
        let (signature, record_size) = match self {
            Self::Npc => (b"ENF", 39),
            Self::Item => (b"EIF", 58),
        };
        if !bytes.starts_with(signature) {
            return None;
        }
        let count = number(bytes.get(7..9)?)?;
        let mut stream = bytes.get(10..)?;
        let mut entries = Vec::new();
        for id in 1..=count {
            let name_len = number(stream.get(..1)?)?;
            let name = stream.get(1..name_len + 1)?;
            let record = stream.get(name_len + 1..name_len + 1 + record_size)?;
            let graphic = number(&record[..2])? as u32;
            // The first special field stores a key's door code, independently of its PUB ID.
            let door_code =
                if matches!(self, Self::Item) && number(&record[2..3]) == Some(EIF_KEY_TYPE) {
                    number(&record[32..35])
                        .filter(|code| (1..=64008).contains(code))
                        .map(|code| code as u16)
                } else {
                    None
                };
            if name != b"eof" {
                let (name, _) = WINDOWS_1252.decode_without_bom_handling(name);
                entries.push(Entry {
                    id: id as u16,
                    name: name.into_owned(),
                    graphic,
                    door_code,
                });
            }
            stream = stream.get(name_len + 1 + record_size..)?;
        }
        Some(entries)
    }

    fn read(self, directory: &Path) -> Result<Option<Vec<Entry>>, String> {
        let path = directory.join(self.filename());
        match fs::read(&path) {
            Ok(bytes) => self.decode(&bytes).map(Some).ok_or_else(|| {
                format!(
                    "{} is not a valid {} catalog.",
                    path.display(),
                    self.label()
                )
            }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(format!("{} · {error}", path.display())),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: u16,
    pub name: String,
    pub graphic: u32,
    pub door_code: Option<u16>,
}

pub fn entry(entries: &[Entry], id: u16) -> Option<&Entry> {
    entries
        .binary_search_by_key(&id, |record| record.id)
        .ok()
        .map(|index| &entries[index])
}

#[derive(Default)]
pub struct Catalogs {
    pub npcs: Option<Vec<Entry>>,
    pub items: Option<Vec<Entry>>,
}

impl Catalogs {
    pub fn records(&self, kind: Kind) -> Option<&[Entry]> {
        match kind {
            Kind::Npc => self.npcs.as_deref(),
            Kind::Item => self.items.as_deref(),
        }
    }

    pub fn selected(directory: &Path) -> Result<Self, String> {
        let npcs = Kind::Npc.read(directory)?;
        let items = Kind::Item.read(directory)?;
        if npcs.is_none() && items.is_none() {
            return Err(format!(
                "{} has no dtn001.enf or dat001.eif.",
                directory.display()
            ));
        }
        Ok(Self { npcs, items })
    }

    pub fn near_map(path: &Path) -> Self {
        let Some(root) = path.parent().and_then(Path::parent) else {
            return Self::default();
        };
        let folder = root.join("pub");
        Self {
            npcs: Kind::Npc.read(&folder).ok().flatten(),
            items: Kind::Item.read(&folder).ok().flatten(),
        }
    }
}

fn number(bytes: &[u8]) -> Option<usize> {
    bytes.iter().rev().try_fold(0, |value, &digit| {
        let digit = match digit {
            1..=253 => usize::from(digit - 1),
            254 => 0,
            _ => return None,
        };
        Some(value * eomap_rust::emf::BASE + digit)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_names_and_graphics_without_shifting_pub_ids() {
        for (kind, signature, size) in [(Kind::Npc, b"ENF", 39), (Kind::Item, b"EIF", 58)] {
            let mut bytes = signature.to_vec();
            bytes.extend_from_slice(b"\x01\xfe\x01\xfe\x04\xfe\x03");
            for (name, graphic) in [
                (b"Rat".as_slice(), 2),
                (b"eof".as_slice(), 0),
                (b"Caf\xe9".as_slice(), 3),
            ] {
                bytes.push(name.len() as u8 + 1);
                bytes.extend_from_slice(name);
                let mut record = vec![254; size];
                record[0] = graphic + 1;
                if matches!(kind, Kind::Item) && name == b"Caf\xe9" {
                    record[2] = 10;
                    record[32] = 3;
                }
                bytes.extend_from_slice(&record);
            }
            let entries = kind.decode(&bytes).unwrap();
            assert_eq!(
                entries,
                [
                    Entry {
                        id: 1,
                        name: "Rat".into(),
                        graphic: 2,
                        door_code: None,
                    },
                    Entry {
                        id: 3,
                        name: "Café".into(),
                        graphic: 3,
                        door_code: matches!(kind, Kind::Item).then_some(2),
                    },
                ]
            );
            assert!(entry(&entries, 2).is_none());
            assert!(kind.decode(&bytes[..bytes.len() - 1]).is_none());
        }
    }
}
