use base64::{Engine as _, engine::general_purpose::STANDARD};
use prost::Message;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::DeserializeOwned};
use std::cell::Cell;

thread_local! { static BASE64: Cell<bool> = const { Cell::new(false) }; }

fn text(b: &[u8]) -> String {
    if BASE64.get() {
        STANDARD.encode(b)
    } else {
        hex::encode(b)
    }
}

fn parse<E: serde::de::Error>(s: &str) -> Result<Vec<u8>, E> {
    if BASE64.get() {
        STANDARD.decode(s).map_err(E::custom)
    } else {
        hex::decode(s).map_err(E::custom)
    }
}

pub mod blob {
    use super::*;
    pub fn serialize<S: Serializer>(value: &[u8], s: S) -> Result<S::Ok, S::Error> {
        if s.is_human_readable() {
            s.serialize_str(&text(value))
        } else {
            s.serialize_bytes(value)
        }
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        if d.is_human_readable() {
            parse(<&str>::deserialize(d)?)
        } else {
            serde_bytes::deserialize(d)
        }
    }
}

pub mod optional_blob {
    use super::*;
    pub fn serialize<S: Serializer>(value: &Option<Vec<u8>>, s: S) -> Result<S::Ok, S::Error> {
        if s.is_human_readable() {
            value.as_deref().map(text).serialize(s)
        } else {
            value.as_deref().map(serde_bytes::Bytes::new).serialize(s)
        }
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<u8>>, D::Error> {
        if d.is_human_readable() {
            Option::<&str>::deserialize(d)?.map(parse).transpose()
        } else {
            Ok(Option::<serde_bytes::ByteBuf>::deserialize(d)?.map(serde_bytes::ByteBuf::into_vec))
        }
    }
}

pub trait Body: Message + Default + Serialize + DeserializeOwned + PartialEq + 'static {}
impl<T: Message + Default + Serialize + DeserializeOwned + PartialEq + 'static> Body for T {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Codec {
    JsonHex,
    Json64,
    MsgMap,
    MsgArray,
    Protobuf,
    Postcard,
}

impl Codec {
    pub const ALL: [Self; 6] = [
        Self::JsonHex,
        Self::Json64,
        Self::MsgMap,
        Self::MsgArray,
        Self::Protobuf,
        Self::Postcard,
    ];
    pub fn mime(self) -> &'static str {
        match self {
            Self::JsonHex | Self::Json64 => "application/json",
            Self::MsgMap | Self::MsgArray => "application/msgpack",
            Self::Protobuf => "application/protobuf",
            Self::Postcard => "application/octet-stream",
        }
    }
    pub fn encode(self, value: &impl Body) -> Vec<u8> {
        match self {
            Self::JsonHex | Self::Json64 => {
                BASE64.set(self == Self::Json64);
                serde_json::to_vec(value).unwrap()
            }
            Self::MsgMap => rmp_serde::to_vec_named(value).unwrap(),
            Self::MsgArray => rmp_serde::to_vec(value).unwrap(),
            Self::Protobuf => value.encode_to_vec(),
            Self::Postcard => postcard::to_stdvec(value).unwrap(),
        }
    }
    pub fn decode<T: Body>(self, body: &[u8]) -> T {
        match self {
            Self::JsonHex | Self::Json64 => {
                BASE64.set(self == Self::Json64);
                serde_json::from_slice(body).unwrap()
            }
            Self::MsgMap | Self::MsgArray => rmp_serde::from_slice(body).unwrap(),
            Self::Protobuf => T::decode(body).unwrap(),
            Self::Postcard => postcard::from_bytes(body).unwrap(),
        }
    }
}
