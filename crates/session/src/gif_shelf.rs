//! Device-local GIFs. Each bounded shelf is one atomic record in the account's
//! `SQLCipher` store. Proxy paths expire and are never part of these records.
use crate::{Core, CoreError, stickers::MAX_GIF_BYTES};
use prost::Message;

const BUDGET: usize = 16 * 1024 * 1024;
const MAX_COUNT: usize = 24;
const DAMAGED: CoreError = CoreError::Invalid("couldn’t read saved GIFs");

/// A cached GIF; dimensions come from its logical screen descriptor.
#[derive(Clone, PartialEq, Message)]
pub struct SavedGif {
    /// Provider identifier, never a search term or URL.
    #[prost(string, tag = "1")]
    pub id: String,
    /// Original compressed animation.
    #[prost(bytes = "vec", tag = "2")]
    pub bytes: Vec<u8>,
}

impl SavedGif {
    fn valid(&self) -> bool {
        let b = self.bytes.as_slice();
        let [_, _, _, _, _, _, w0, w1, h0, h1, ..] = b else {
            return false;
        };
        !self.id.is_empty()
            && self.id.len() <= 64
            && self
                .id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
            && (13..=MAX_GIF_BYTES).contains(&b.len())
            && (b.starts_with(b"GIF89a") || b.starts_with(b"GIF87a"))
            && (1..=4096).contains(&u16::from_le_bytes([*w0, *w1]))
            && (1..=4096).contains(&u16::from_le_bytes([*h0, *h1]))
    }
}

#[derive(Clone, PartialEq, Message)]
struct Shelf {
    #[prost(message, repeated, tag = "1")]
    items: Vec<SavedGif>,
}

impl Shelf {
    fn read(data: &[u8]) -> Result<Self, CoreError> {
        if data.len() > BUDGET + 4096 {
            return Err(DAMAGED);
        }
        let shelf = Self::decode(data).map_err(|_| DAMAGED)?;
        if shelf.items.len() > MAX_COUNT
            || !shelf.items.iter().all(SavedGif::valid)
            || shelf.items.iter().map(|g| g.bytes.len()).sum::<usize>() > BUDGET
        {
            return Err(DAMAGED);
        }
        Ok(shelf)
    }

    fn edit(&mut self, id: String, bytes: Vec<u8>) -> Result<(), CoreError> {
        if id.is_empty() && bytes.is_empty() {
            self.items.clear();
            return Ok(());
        }
        let gif = SavedGif { id, bytes };
        if !gif.bytes.is_empty() && !gif.valid() {
            return Err(CoreError::Invalid("invalid GIF"));
        }
        self.items.retain(|g| g.id != gif.id);
        if !gif.bytes.is_empty() {
            self.items.insert(0, gif);
            let mut size = 0;
            let keep = self
                .items
                .iter()
                .take(MAX_COUNT)
                .take_while(|g| {
                    size += g.bytes.len();
                    size <= BUDGET
                })
                .count();
            self.items.truncate(keep);
        }
        Ok(())
    }
}

impl Core {
    /// Load, or atomically update, the current device’s favorites or recent GIFs.
    /// A named empty value removes one entry. An empty name and value clear the shelf.
    ///
    /// # Errors
    /// Invalid GIF, unreadable store, or an account change during the operation.
    pub async fn gif_shelf(
        &self,
        account: [u8; 16],
        favorites: bool,
        change: Option<(String, Vec<u8>)>,
    ) -> Result<Vec<SavedGif>, CoreError> {
        let key = if favorites {
            "app.gif_stars.v1"
        } else {
            "app.gif_recent.v1"
        };
        self.session()?
            .actor
            .with(move |m| {
                if m.local().account != account {
                    return Err(CoreError::NoAccount);
                }
                let mut saved = match m.store.secret(key)? {
                    Some(data) => Shelf::read(&data)?,
                    None => Shelf::default(),
                };
                if let Some((id, bytes)) = change {
                    saved.edit(id, bytes)?;
                    m.store.put_secret(key, &saved.encode_to_vec())?;
                }
                Ok(saved.items)
            })
            .await?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn gif() -> Vec<u8> {
        b"GIF89a\x01\0\x01\0\0\0\0".to_vec()
    }

    #[test]
    fn bounded_order_remove_and_clear() {
        let mut s = Shelf::default();
        for n in 0..30 {
            s.edit(n.to_string(), gif()).unwrap();
        }
        let mut s = Shelf::read(&s.encode_to_vec()).unwrap();
        assert_eq!(s.items.len(), 24);
        assert_eq!(s.items[23].id, "6");
        s.edit("7".into(), gif()).unwrap();
        assert_eq!(s.items[0].id, "7");
        s.edit("7".into(), vec![]).unwrap();
        assert_eq!(s.items.len(), 23);
        let mut big = gif();
        big.resize(BUDGET / 2 + 1, 0);
        s.edit("A".into(), big.clone()).unwrap();
        s.edit("B".into(), big).unwrap();
        assert_eq!(s.items.len(), 1);
        s.edit(String::new(), vec![]).unwrap();
        assert_eq!(
            Shelf::read(&s.encode_to_vec()).unwrap().items,
            Vec::<SavedGif>::new()
        );
    }
    #[test]
    fn refuses_bad_records_and_paths() {
        let mut s = Shelf::default();
        assert!(s.edit("/v1/gifs/media/secret".into(), gif()).is_err());
        assert!(s.edit("bad".into(), vec![1, 2]).is_err());
        assert!(Shelf::read(&[255]).is_err());
    }
}
