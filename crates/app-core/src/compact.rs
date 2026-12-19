//! Negotiated HTTP bodies. Choose a decoder from the transport's content type only.
use crate::{
    Error, Result,
    messenger::{json, unhex},
};
use songbird_proto::{
    compact::{Device, Devices},
    devices::MAX_LIST_DEVICES,
};

/// A successful read has exactly one representation. No second request on decode failure.
pub enum ReadBody {
    /// Original JSON response, also used by hosts without negotiation.
    Json(Vec<u8>),
    /// The binary representation assigned to this read.
    Binary(Vec<u8>),
}
impl std::fmt::Debug for ReadBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Binary(_) => "Binary(..)",
            Self::Json(_) => "Json(..)",
        })
    }
}

impl ReadBody {
    /// Decode the account's own devices for both linking and list publication.
    ///
    /// # Errors
    /// Malformed keys, lengths or wire data.
    pub fn devices(self) -> Result<Devices> {
        let b = match self {
            Self::Binary(b) => return Devices::parse(b.into()).ok_or(Error::Malformed),
            Self::Json(b) => b,
        };
        let v = json(&b)?;
        let rows = v
            .get("devices")
            .and_then(serde_json::Value::as_array)
            .ok_or(Error::Malformed)?;
        if !(1..=MAX_LIST_DEVICES).contains(&rows.len()) {
            return Err(Error::Malformed);
        }
        let devices = rows
            .iter()
            .map(|d| {
                let field = |k: &str| {
                    d.get(k)
                        .and_then(serde_json::Value::as_str)
                        .ok_or(Error::Malformed)
                };
                let optional = |k: &str| match d.get(k) {
                    None | Some(serde_json::Value::Null) => Ok(None),
                    Some(value) => value.as_str().map(Some).ok_or(Error::Malformed),
                };
                Ok(Device {
                    device: unhex::<16>(field("device")?)?.to_vec(),
                    auth_key: unhex::<32>(field("auth_key")?)?.to_vec(),
                    identity_key: optional("identity_key")?
                        .map(unhex::<33>)
                        .transpose()?
                        .map(|k| k.to_vec()),
                    primary: d
                        .get("primary")
                        .and_then(serde_json::Value::as_bool)
                        .ok_or(Error::Malformed)?,
                    pending: d
                        .get("pending")
                        .map(|v| v.as_bool().ok_or(Error::Malformed))
                        .transpose()?
                        .unwrap_or(false),
                    confirm: optional("confirm")?
                        .map(unhex::<32>)
                        .transpose()?
                        .map(|k| k.to_vec()),
                })
            })
            .collect::<Result<_>>()?;
        Ok(Devices {
            devices,
            list_version: v
                .get("list_version")
                .filter(|v| !v.is_null())
                .map(|v| v.as_u64().ok_or(Error::Malformed))
                .transpose()?,
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test fixtures")]
    use super::*;
    #[test]
    fn legacy_devices_allow_missing_keys_but_reject_wrong_types() {
        let decode = |key: serde_json::Value| {
            let v = serde_json::json!({"devices":[{
                "device":"01".repeat(16),"auth_key":"02".repeat(32),
                "identity_key":key,"primary":true
            }]});
            ReadBody::Json(v.to_string().into_bytes()).devices()
        };
        let list = decode(serde_json::Value::Null).unwrap();
        assert_eq!(list.list_version, None);
        assert_eq!(list.devices.first().unwrap().identity_key, None);
        assert!(decode(serde_json::json!(17)).is_err());
        assert!(decode(serde_json::json!("00")).is_err());
    }

    #[test]
    fn both_device_formats_keep_pending_confirmations() {
        let v = serde_json::json!({"list_version":4,"devices":[{
            "device":"01".repeat(16),"auth_key":"02".repeat(32),"identity_key":"03".repeat(33),
            "primary":false,"pending":true,"confirm":"04".repeat(32)
        }]});
        let list = ReadBody::Json(v.to_string().into_bytes())
            .devices()
            .unwrap();
        let other = ReadBody::Binary(list.encode_body().to_vec())
            .devices()
            .unwrap();
        assert_eq!(list, other);
        assert!(other.devices.first().unwrap().pending);
        assert_eq!(other.devices.first().unwrap().confirm, Some(vec![4; 32]));
        assert!(
            ReadBody::Binary(v.to_string().into_bytes())
                .devices()
                .is_err()
        );
    }
}
