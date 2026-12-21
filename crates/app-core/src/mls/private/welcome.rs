//! Welcome payload inside an authenticated one-to-one session. The outer
//! mailbox class is checked separately, before decryption.
use crate::{Error, Result, attachments, messenger::Net};
use prost::Message as _;
use songbird_content::schema::AttachmentPointer;
use songbird_proto::private_group::{MAX_ENTRY, VERSION};
use zeroize::Zeroizing;
const INLINE: usize = 56 * 1024;
const MAX_POINTER: usize = 256;

pub enum Invitation {
    Inline(Zeroizing<Vec<u8>>),
    Remote(AttachmentPointer),
}
impl std::fmt::Debug for Invitation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Invitation([redacted])")
    }
}

impl Invitation {
    /// An existing attachment grant is for a single fetch. Uploads are
    /// signed and can reveal the uploader and timing to the object service.
    pub async fn prepare(net: &impl Net, body: &[u8]) -> Result<Self> {
        match body.len() {
            0 => Err(Error::Malformed),
            1..=INLINE => Ok(Self::Inline(Zeroizing::new(body.to_vec()))),
            n if n <= MAX_ENTRY => {
                let (mut p, blob) = attachments::encrypt(body, &attachments::FileMeta::default())?;
                p.object_id = attachments::upload(net, &blob, 1).await?.to_vec();
                Ok(Self::Remote(p))
            }
            _ => Err(Error::Malformed),
        }
    }

    pub fn encode(&self) -> Result<Zeroizing<Vec<u8>>> {
        let mut data = Zeroizing::new(vec![VERSION]);
        match self {
            Self::Inline(b) if (1..=INLINE).contains(&b.len()) => {
                data.push(0);
                data.extend_from_slice(b);
            }
            Self::Remote(p) if p.encoded_len() <= MAX_POINTER && valid(p) => {
                data.push(1);
                p.encode(&mut *data).map_err(|_| Error::Malformed)?;
            }
            _ => return Err(Error::Malformed),
        }
        Ok(data)
    }

    pub fn decode(data: &[u8]) -> Result<Self> {
        match data {
            [VERSION, 0, b @ ..] if (1..=INLINE).contains(&b.len()) => {
                Ok(Self::Inline(Zeroizing::new(b.to_vec())))
            }
            [VERSION, 1, b @ ..] if b.len() <= MAX_POINTER => {
                let p = AttachmentPointer::decode(b).map_err(|_| Error::Malformed)?;
                if !valid(&p) || p.encode_to_vec() != b {
                    return Err(Error::Malformed);
                }
                Ok(Self::Remote(p))
            }
            _ => Err(Error::Malformed),
        }
    }

    pub fn resolve(&self, object: Option<&[u8]>) -> Result<Zeroizing<Vec<u8>>> {
        match (self, object) {
            (Self::Inline(b), None) => Ok(b.clone()),
            (Self::Remote(p), Some(blob)) if valid(p) && blob.len() <= MAX_ENTRY + 65536 => {
                attachments::decrypt(p, blob)
            }
            _ => Err(Error::Malformed),
        }
    }

    pub async fn download(&self, net: &impl Net) -> Result<Zeroizing<Vec<u8>>> {
        match self {
            Self::Remote(p) if valid(p) => attachments::download(net, p).await,
            _ => self.resolve(None),
        }
    }
}

fn valid(p: &AttachmentPointer) -> bool {
    p.object_id.len() == 32
        && p.key.len() == songbird_content::attachment::KEY_LEN
        && p.digest.len() == songbird_content::attachment::DIGEST_LEN
        && usize::try_from(p.size).is_ok_and(|n| n > INLINE && n <= MAX_ENTRY)
}
