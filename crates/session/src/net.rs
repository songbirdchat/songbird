//! Signed HTTP requests and WebSocket delivery for [`CoreNet`].
//! Retry a read sent as a POST once after a connection timeout.
//! Reconnect if the server does not acknowledge a send.

use std::sync::Arc;
use std::time::Duration;

use aws_lc_rs::signature::Ed25519KeyPair;
use songbird_app_core::compact::ReadBody;
use songbird_app_core::messenger::{DeviceIdBytes, Net, Sealed};
use songbird_app_core::{Error as CoreError, Result as CoreResult};
use songbird_proto::compact::Read;
use songbird_proto::frame::{
    ClientFrame, Limits, Recipient, RejectReason, SendFrame, SendHints, SendPayload, SendStatus,
    ServerFrame,
};
use songbird_types::DeviceId;

use crate::delivery::Delivery;
use crate::endpoint::Endpoint;
use crate::group_wakes::Leaving;
use crate::http::{Http, HttpError, Request, Response};
use crate::wire;

/// app-core's calls that only read, though sent as POSTs: a second try after a dead
/// connection wastes at most a fetched key, which is refilled.
const POST_READS: &[&str] = &[
    "/v1/devices/identity",
    "/v1/devices/list/fetch",
    "/v1/gifs/search",
    "/v1/gifs/trending",
    "/v1/keypackages/fetch",
    "/v1/keys/fetch",
    "/v1/kt/audit",
    "/v1/kt/lookup",
    "/v1/kt/roots",
];

/// How long a send over delivery waits for the server's answer before the connection is taken
/// for dead and made again. What wasn't confirmed stays queued and goes again with its key.
pub(crate) const SEND_DEADLINE: Duration = Duration::from_secs(15);

/// Allow 20 seconds plus the body transfer time at 32 KiB/s.
#[must_use]
pub(crate) fn api_deadline(body_len: usize) -> Duration {
    Duration::from_secs(20 + u64::try_from(body_len / (32 << 10)).unwrap_or(u64::MAX / 2))
}

/// How long an attachment's upload or download may take: a minute, and its body's time at a
/// slow 16 KiB/s. Downloads don't know their size first, so they get the most an attachment
/// may be ([`crate::http::MAX_BODY`]) at that rate.
fn transfer_deadline(body_len: usize) -> Duration {
    Duration::from_secs(60 + u64::try_from(body_len / (16 << 10)).unwrap_or(u64::MAX / 2))
}

/// The api as this core reaches it: unsigned (registration, downloads) or signed by a device.
#[derive(Debug, Clone)]
pub struct Api {
    http: Http,
    endpoint: Arc<Endpoint>,
}

impl Api {
    /// The api of `endpoint`, over `http`.
    #[must_use]
    pub fn new(http: Http, endpoint: Arc<Endpoint>) -> Self {
        Self { http, endpoint }
    }

    /// The endpoint.
    #[must_use]
    pub fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }

    pub(crate) fn url(&self, path_or_url: &str) -> String {
        if path_or_url.starts_with("https://") || path_or_url.starts_with("http://") {
            path_or_url.to_owned()
        } else {
            format!("{}{path_or_url}", self.endpoint.api)
        }
    }

    /// A request as it is (a mailbox or ticket call carrying its own bearer header).
    ///
    /// # Errors
    /// [`HttpError`].
    pub(crate) async fn send(
        &self,
        req: Request,
        deadline: Duration,
    ) -> Result<Response, HttpError> {
        self.http.send(req, deadline).await
    }

    /// An unsigned request; a `GET` that runs out of time goes once more (the one that hung
    /// closed its dead connection, so the second gets a fresh one).
    ///
    /// # Errors
    /// [`HttpError`].
    pub async fn unsigned(
        &self,
        method: &str,
        path_or_url: &str,
        body: Option<(&str, Vec<u8>)>,
        deadline: Duration,
    ) -> Result<Response, HttpError> {
        self.unsigned_with(method, path_or_url, body, &[], deadline)
            .await
    }

    /// [`Self::unsigned`] with extra request headers (`accept-encoding` for map tiles).
    ///
    /// # Errors
    /// [`HttpError`].
    pub async fn unsigned_with(
        &self,
        method: &str,
        path_or_url: &str,
        body: Option<(&str, Vec<u8>)>,
        headers: &[(&str, &str)],
        deadline: Duration,
    ) -> Result<Response, HttpError> {
        let mut req = Request::new(method, self.url(path_or_url));
        for (name, value) in headers {
            req = req.header(name, *value);
        }
        if let Some((content_type, body)) = body {
            req = req.header("content-type", content_type).body(body);
        }
        let again = (method == "GET").then(|| req.clone());
        match self.http.send(req, deadline).await {
            Err(HttpError::Timeout) if again.is_some() => match again {
                Some(r) => self.http.send(r, deadline).await,
                None => Err(HttpError::Timeout),
            },
            r => r,
        }
    }
}

/// This device's request-signing key.
pub struct Signer {
    device: [u8; 16],
    key: Ed25519KeyPair,
}

impl std::fmt::Debug for Signer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Signer").finish_non_exhaustive()
    }
}

impl Signer {
    /// From the device's id and its Ed25519 seed; `None` if the seed is refused.
    #[must_use]
    pub fn new(device: [u8; 16], seed: &[u8; 32]) -> Option<Self> {
        Some(Self {
            device,
            key: wire::ed25519(seed)?,
        })
    }
}

/// The network the core's `Messenger` runs on.
#[derive(Debug, Clone)]
pub struct CoreNet {
    pub(crate) downloads: Arc<crate::media::Downloads>,
    api: Api,
    signer: Arc<Signer>,
    delivery: Delivery,
    proofs: Option<tokio::sync::mpsc::Sender<()>>,
    transcripts: Option<tokio::sync::mpsc::Sender<()>>,
    /// Whether the app is being put away: then a lost answer isn't waited for (`group_wakes.rs`).
    leaving: Option<Leaving>,
}

impl CoreNet {
    /// The backend this account is on.
    pub(crate) fn endpoint(&self) -> &Endpoint {
        self.api.endpoint()
    }

    /// Over `api`, signed by `signer`, sending through `delivery`.
    #[must_use]
    pub fn new(api: Api, signer: Arc<Signer>, delivery: Delivery) -> Self {
        Self {
            downloads: Arc::default(),
            api,
            signer,
            delivery,
            proofs: None,
            transcripts: None,
            leaving: None,
        }
    }

    /// Doesn't wait for lost answers once the app is `leaving`.
    pub(crate) fn hurried_by(mut self, leaving: Leaving) -> Self {
        self.leaving = Some(leaving);
        self
    }

    /// The `answer` of the api, or none in time once the app is being put away.
    async fn hurried(
        &self,
        answer: impl Future<Output = Result<Response, HttpError>>,
    ) -> Result<Response, HttpError> {
        self.unless_leaving(answer)
            .await
            .unwrap_or(Err(HttpError::Timeout))
    }

    /// `answer`, or nothing once the app is being put away and has waited long enough for it.
    async fn unless_leaving<T>(&self, answer: impl Future<Output = T>) -> Option<T> {
        let Some(leaving) = self.leaving.clone() else {
            return Some(answer.await);
        };
        tokio::select! {
            biased;
            r = answer => Some(r),
            () = leaving.gives_up(tokio::time::Instant::now()) => None,
        }
    }

    pub(crate) fn with_workers(
        mut self,
        proofs: tokio::sync::mpsc::Sender<()>,
        transcripts: tokio::sync::mpsc::Sender<()>,
    ) -> Self {
        self.proofs = Some(proofs);
        self.transcripts = Some(transcripts);
        self
    }

    /// The api.
    #[must_use]
    pub fn api(&self) -> &Api {
        &self.api
    }

    /// A request signed afresh (the server takes each signature once).
    fn signed_request(&self, method: &str, path: &str, body: Option<Vec<u8>>) -> Request {
        let (auth, digest) = wire::sign_request(
            &self.signer.key,
            &self.signer.device,
            &self.api.endpoint.api_name,
            method,
            path,
            wire::now_ms(),
            body.as_deref(),
        );
        let mut req = Request::new(method, self.api.url(path)).header("authorization", auth);
        if let Some(d) = digest {
            req = req.header("x-songbird-content-sha256", d);
        }
        if let Some(body) = body {
            let json = body.first() == Some(&b'{');
            req = req
                .header(
                    "content-type",
                    if json {
                        "application/json"
                    } else {
                        "application/octet-stream"
                    },
                )
                .body(body);
        }
        req
    }

    /// A signed api request. A read (a `GET`, or a POST in [`POST_READS`]) that runs out of time
    /// goes once more, signed afresh; a write never does (it may not be safe to do twice).
    ///
    /// # Errors
    /// [`HttpError`].
    pub async fn signed(
        &self,
        method: &str,
        path: &str,
        body: Option<Vec<u8>>,
    ) -> Result<Response, HttpError> {
        self.signed_with_format(method, path, body, None).await
    }

    async fn signed_with_format(
        &self,
        method: &str,
        path: &str,
        body: Option<Vec<u8>>,
        compact: Option<Read>,
    ) -> Result<Response, HttpError> {
        if !signed_path_allowed(path) {
            return Err(HttpError::Request);
        }
        let request = |body| {
            let req = self.signed_request(method, path, body);
            if let Some(read) = compact {
                prefer(req, read)
            } else {
                req
            }
        };
        let read = method == "GET" || (method == "POST" && POST_READS.contains(&path));
        let deadline = api_deadline(body.as_ref().map_or(0, Vec::len));
        let again = read.then(|| body.clone());
        let answer = async {
            match self.api.http.send(request(body), deadline).await {
                Err(HttpError::Timeout) if again.is_some() => {
                    let body = again.flatten();
                    self.api.http.send(request(body), deadline).await
                }
                r => r,
            }
        };
        if read {
            self.hurried(answer).await
        } else {
            answer.await // what the user asked to change isn't cut short
        }
    }

    /// `send` over delivery, or a network failure when the server hasn't answered within
    /// [`SEND_DEADLINE`], or sooner as the app is put away: then the connection is made again.
    async fn answered<T>(
        &self,
        send: impl Future<Output = Result<T, songbird_client::ClientError>>,
    ) -> CoreResult<T> {
        let send = tokio::time::timeout(SEND_DEADLINE, send);
        let Some(Ok(r)) = self.unless_leaving(send).await else {
            self.delivery.reconnect();
            return Err(CoreError::Network);
        };
        r.map_err(|_| CoreError::Network)
    }
}

/// Which call, never whose: a path without its ids (hex segments go), for the log.
fn call_of(path: &str) -> String {
    path.split(['/', '?'])
        .filter(|seg| seg.len() < 16 || !seg.bytes().all(|b| b.is_ascii_hexdigit()))
        .collect::<Vec<_>>()
        .join("/")
}

fn network(method: &str, path: &str, e: &HttpError) -> CoreError {
    log::info!("{method} {} failed: {e}", call_of(path));
    CoreError::Network
}

impl CoreNet {
    /// An attachment upload: the body is the client's own ciphertext, held only to its length
    /// (§7.2), so unsigned; `progress` is told as it goes.
    async fn put_ciphertext(
        &self,
        method: &str,
        path: &str,
        body: Vec<u8>,
        progress: Option<songbird_app_core::messenger::Progress>,
    ) -> CoreResult<(u16, Vec<u8>)> {
        if !signed_path_allowed(path) {
            return Err(CoreError::Malformed);
        }
        let (auth, _) = wire::sign_request(
            &self.signer.key,
            &self.signer.device,
            &self.api.endpoint.api_name,
            method,
            path,
            wire::now_ms(),
            None,
        );
        let deadline = transfer_deadline(body.len());
        let req = Request::new(method, self.api.url(path))
            .header("authorization", auth)
            .header("content-type", "application/octet-stream")
            .body(body);
        let req = match progress {
            Some(p) => req.on_progress(p),
            None => req,
        };
        let r = self
            .api
            .http
            .send(req, deadline)
            .await
            .map_err(|e| network(method, path, &e))?;
        Ok((r.status, r.body))
    }
}

// Exact paths only. No signing, cookies, TLS resumption, or use of a messaging burst.
fn proof_request(method: &str, path: &str, url: String, body: Vec<u8>) -> Option<Request> {
    let req = Request::new(method, url).unlinked();
    match (method, path) {
        ("GET", "/v1/kt/keys") if body.is_empty() => Some(req),
        ("POST", "/v1/kt/lookup" | "/v1/kt/roots" | "/v1/kt/audit") => {
            Some(req.header("content-type", "application/json").body(body))
        }
        _ => None,
    }
}

fn prefer(mut req: Request, read: Read) -> Request {
    req.response_limit = Some(read.limit(false));
    req.header("accept", read.accept())
}

fn read_body(read: Read, r: Response) -> CoreResult<(u16, ReadBody)> {
    if r.status != 200 {
        return Ok((r.status, ReadBody::Json(r.body)));
    }
    let mut types = r
        .headers
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case("content-type"));
    let (_, value) = types.next().ok_or(CoreError::Malformed)?;
    if types.next().is_some() {
        return Err(CoreError::Malformed);
    }
    let mime = value.split(';').next().unwrap_or_default().trim();
    let binary = mime.eq_ignore_ascii_case(read.mime());
    if (!binary && !mime.eq_ignore_ascii_case("application/json"))
        || r.body.len() > read.limit(binary)
    {
        return Err(CoreError::Malformed);
    }
    Ok((
        r.status,
        if binary {
            ReadBody::Binary(r.body)
        } else {
            ReadBody::Json(r.body)
        },
    ))
}

// The private protocol never retries behind device authentication.
fn signed_path_allowed(path: &str) -> bool {
    let base = path.split(['?', '#']).next().unwrap_or_default();
    if base == songbird_proto::private_group::rpc::PATH {
        return false;
    }
    !(matches!(
        base,
        "/v3/log" | "/v1/groups" | "/v1/communities" | "/v1/calls/group"
    ) || base.starts_with("/v1/groups/")
        || base.starts_with("/v1/communities/"))
}

fn private_request(url: String, body: Vec<u8>) -> Request {
    let mut req = Request::new("POST", url);
    req.response_limit = Some(songbird_proto::private_group::rpc::MAX_WIRE);
    req.header("content-type", "application/octet-stream")
        .body(body)
        .unlinked()
}

impl Net for CoreNet {
    async fn wait_for_directory(&self) {
        // One default delivery poll interval. Only used after an explicit
        // refusal of a contact acceptance or new group invitation.
        tokio::time::sleep(Duration::from_secs(1)).await;
    }

    async fn private_log(&self, body: Vec<u8>) -> CoreResult<(u16, Vec<u8>)> {
        use songbird_proto::private_group::rpc::{Frame, PATH};
        Frame::parse(&body).ok_or(CoreError::Malformed)?;
        let deadline = api_deadline(body.len());
        let req = private_request(self.api.url(PATH), body);
        let r = self
            .hurried(self.api.send(req, deadline))
            .await
            .map_err(|e| network("POST", PATH, &e))?;
        Ok((r.status, r.body))
    }

    fn delay_transcripts(&self) -> bool {
        self.transcripts.is_some()
    }

    fn wake_transcripts(&self) {
        if let Some(tx) = &self.transcripts {
            let _ = tx.try_send(());
        }
    }

    fn defers_proofs(&self) -> bool {
        self.proofs.is_some()
    }

    fn wake_proofs(&self) {
        if let Some(tx) = &self.proofs {
            let _ = tx.try_send(());
        }
    }

    async fn compact_read(&self, read: Read, body: Vec<u8>) -> CoreResult<(u16, ReadBody)> {
        let (method, path) = read.route();
        let reply = match read {
            Read::Devices => {
                if !body.is_empty() {
                    return Err(CoreError::Malformed);
                }
                self.signed_with_format(method, path, None, Some(read))
                    .await
            }
            Read::Lookup | Read::Audit | Read::Roots => {
                let deadline = api_deadline(body.len());
                let req = proof_request(method, path, self.api.url(path), body)
                    .ok_or(CoreError::Malformed)?;
                self.hurried(self.api.send(prefer(req, read), deadline))
                    .await
            }
        }
        .map_err(|e| network(method, path, &e))?;
        read_body(read, reply)
    }

    async fn api(&self, method: &str, path: &str, body: Vec<u8>) -> CoreResult<(u16, Vec<u8>)> {
        if !signed_path_allowed(path) {
            return Err(CoreError::Malformed);
        }
        if matches!(
            path,
            "/v1/kt/keys" | "/v1/kt/lookup" | "/v1/kt/roots" | "/v1/kt/audit"
        ) {
            let deadline = api_deadline(body.len());
            let req = proof_request(method, path, self.api.url(path), body)
                .ok_or(songbird_app_core::Error::Malformed)?;
            let r = self
                .hurried(self.api.send(req, deadline))
                .await
                .map_err(|e| network(method, path, &e))?;
            return Ok((r.status, r.body));
        }
        let body = (!body.is_empty()).then_some(body);
        let r = self
            .signed(method, path, body)
            .await
            .map_err(|e| network(method, path, &e))?;
        if r.status >= 400 {
            log::info!("{method} {} answered {}", call_of(path), r.status);
        }
        Ok((r.status, r.body))
    }

    async fn upload(&self, method: &str, path: &str, body: Vec<u8>) -> CoreResult<(u16, Vec<u8>)> {
        self.put_ciphertext(method, path, body, None).await
    }

    async fn upload_progress(
        &self,
        method: &str,
        path: &str,
        body: Vec<u8>,
        progress: songbird_app_core::messenger::Progress,
    ) -> CoreResult<(u16, Vec<u8>)> {
        self.put_ciphertext(method, path, body, Some(progress))
            .await
    }

    async fn fetch(&self, path_or_url: &str) -> CoreResult<(u16, Vec<u8>, Option<String>)> {
        let r = self
            .api
            .unsigned(
                "GET",
                path_or_url,
                None,
                transfer_deadline(crate::http::MAX_BODY),
            )
            .await
            .map_err(|e| network("GET", path_or_url, &e))?;
        let location = r.header("location").map(str::to_owned);
        Ok((r.status, r.body, location))
    }

    async fn fetch_post(&self, path: &str) -> CoreResult<u16> {
        let r = self
            .api
            .unsigned("POST", path, None, api_deadline(0))
            .await
            .map_err(|e| network("POST", path, &e))?;
        Ok(r.status)
    }

    async fn ephemeral(&self, device: DeviceIdBytes, payload: Vec<u8>) -> CoreResult<()> {
        let client = self.delivery.client().ok_or(CoreError::Network)?;
        self.delivery.count(payload.len(), 0);
        client
            .ephemeral(DeviceId::from_bytes(device), payload.into())
            .await
            .map_err(|_| CoreError::Network)
    }

    async fn attention(&self, device: DeviceIdBytes, payload: Vec<u8>) -> CoreResult<()> {
        let client = self.delivery.client().ok_or(CoreError::Network)?;
        self.delivery.count(payload.len(), 0);
        client
            .attention(DeviceId::from_bytes(device), payload.into())
            .await
            .map_err(|_| CoreError::Network)
    }

    async fn send(
        &self,
        idempotency_key: [u8; 16],
        hints: SendHints,
        recipients: Vec<(DeviceIdBytes, Vec<u8>)>,
    ) -> CoreResult<SendStatus> {
        let client = self.delivery.client().ok_or(CoreError::Network)?;
        self.delivery
            .count(recipients.iter().map(|(_, e)| e.len() + 16).sum(), 0);
        let r = recipients
            .into_iter()
            .map(|(d, e)| Recipient {
                device: DeviceId::from_bytes(d),
                envelope: e.into(),
            })
            .collect();
        self.answered(client.send_hinted(idempotency_key, hints, r))
            .await
    }

    async fn send_sealed(
        &self,
        idempotency_key: [u8; 16],
        hints: SendHints,
        recipients: Vec<(DeviceIdBytes, Vec<u8>)>,
        access: [u8; 16],
    ) -> CoreResult<Sealed> {
        let payload = SendPayload::PerDevice(
            recipients
                .into_iter()
                .map(|(d, e)| Recipient {
                    device: DeviceId::from_bytes(d),
                    envelope: e.into(),
                })
                .collect(),
        );
        self.put_sealed(idempotency_key, hints, payload, access)
            .await
    }

    async fn ephemeral_sealed(&self, batch: Vec<u8>, access: [u8; 16]) -> CoreResult<bool> {
        self.delivery.count(batch.len(), 0);
        // Typing comes just before a message: the burst's connection.
        let req = Request::new("PUT", self.api.url("/v1/ephemeral/sealed"))
            .header("unidentified-access-key", wire::hex(&access))
            .header("content-type", "application/octet-stream")
            .body(batch)
            .burst();
        let r = self
            .api
            .send(req, SEND_DEADLINE)
            .await
            .map_err(|e| network("PUT", "/v1/ephemeral/sealed", &e))?;
        Ok(r.status == 204)
    }
}

impl CoreNet {
    /// Send to contacts on an unlinked connection using their combined access key.
    async fn put_sealed(
        &self,
        idempotency_key: [u8; 16],
        hints: SendHints,
        payload: SendPayload,
        access: [u8; 16],
    ) -> CoreResult<Sealed> {
        let frame = SendFrame {
            req_id: 0,
            idempotency_key,
            hints,
            payload,
        };
        let body = ClientFrame::Send(frame).to_bytes().to_vec();
        self.delivery.count(body.len(), 0);
        // No signature, and nothing shared with this device's requests.
        let req = Request::new("PUT", self.api.url("/v1/messages/sealed"))
            .header("unidentified-access-key", wire::hex(&access))
            .header("content-type", "application/octet-stream")
            .body(body)
            .burst();
        let deadline = api_deadline(req.body.len()).min(SEND_DEADLINE);
        let r = self
            .api
            .send(req, deadline)
            .await
            .map_err(|e| network("PUT", "/v1/messages/sealed", &e))?;
        sealed_answer(&r)
    }
}

/// What a sealed send's answer means: 401 a refused access key, 404 no sealed sends
/// here, a server error or an unreadable answer a failure to try again (sealed, never
/// identified for a moment's trouble).
fn sealed_answer(r: &Response) -> CoreResult<Sealed> {
    match r.status {
        200 => match ServerFrame::decode(&bytes::Bytes::copy_from_slice(&r.body), &Limits::DEFAULT)
        {
            Ok(ServerFrame::SendResult { status, .. }) => Ok(Sealed::Sent(status)),
            _ => Err(CoreError::Network),
        },
        429 => {
            let secs = r
                .header("retry-after")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(1);
            Ok(Sealed::Sent(SendStatus::Rejected {
                reason: RejectReason::RateLimited,
                retry_after_ms: secs.saturating_mul(1000),
            }))
        }
        401 => Ok(Sealed::Refused),
        500.. => {
            log::info!("PUT /v1/messages/sealed answered {}", r.status);
            Err(CoreError::Network)
        }
        _ => Ok(Sealed::Off),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negotiated_proofs_keep_isolation_and_old_server_support() {
        for read in [Read::Audit, Read::Lookup, Read::Roots] {
            let (method, path) = read.route();
            let req = prefer(
                proof_request(method, path, path.into(), vec![1]).unwrap(),
                read,
            );
            assert!(req.unlinked && !req.burst);
            assert!(
                req.headers.iter().all(|(k, _)| matches!(
                    k.as_str(),
                    "content-type" | "content-length" | "accept"
                ))
            );
            assert_eq!(req.response_limit, Some(read.limit(false)));
            let response = |mime: &str| Response {
                status: 200,
                body: vec![1],
                headers: vec![("content-type".into(), mime.into())],
            };
            assert!(matches!(
                read_body(read, response("application/json; charset=utf-8")),
                Ok((200, ReadBody::Json(_)))
            ));
            assert!(matches!(
                read_body(read, response(read.mime())),
                Ok((200, ReadBody::Binary(_)))
            ));
            assert!(read_body(read, response("text/plain")).is_err());
            let mut r = response(read.mime());
            r.headers
                .push(("content-type".into(), "application/json".into()));
            assert!(read_body(read, r).is_err());
            assert!(matches!(
                read_body(
                    read,
                    Response {
                        status: 404,
                        ..Response::default()
                    }
                ),
                Ok((404, _))
            ));
        }
    }

    #[test]
    fn private_log_never_uses_device_headers_or_shared_connections() {
        assert!(!signed_path_allowed("/v1/log?x"));
        assert!(!signed_path_allowed("/v3/log"));
        for path in [
            "/v1/groups",
            "/v1/groups/state",
            "/v1/groups/avatar/fetch",
            "/v1/calls/group",
        ] {
            assert!(!signed_path_allowed(path));
        }
        assert!(signed_path_allowed("/v1/keypackages/fetch"));
        assert!(signed_path_allowed("/v1/account/groups"));
        let req = private_request("https://example.invalid/v1/log".into(), vec![1, 2]);
        assert!(req.unlinked && !req.burst);
        assert_eq!(
            req.response_limit,
            Some(songbird_proto::private_group::rpc::MAX_WIRE)
        );
        assert_eq!(req.method, "POST");
        assert!(
            req.headers
                .iter()
                .all(|(name, _)| matches!(name.as_str(), "content-type" | "content-length"))
        );
    }

    #[test]
    fn public_proofs_never_share_credentials_or_connections() {
        for (method, path) in [
            ("GET", "/v1/kt/keys"),
            ("POST", "/v1/kt/lookup"),
            ("POST", "/v1/kt/roots"),
            ("POST", "/v1/kt/audit"),
        ] {
            let req = proof_request(method, path, path.into(), vec![]).unwrap();
            assert!(req.unlinked && !req.burst);
            assert!(
                req.headers
                    .iter()
                    .all(|(name, _)| matches!(name.as_str(), "content-type" | "content-length"))
            );
        }
        assert!(proof_request("POST", "/v1/kt/history", String::new(), vec![]).is_none());
        assert!(proof_request("GET", "/v1/kt/lookup", String::new(), vec![]).is_none());
    }

    #[test]
    fn logs_name_the_call_never_an_id() {
        assert_eq!(
            call_of("/v1/devices/list/0123456789abcdef0123456789abcdef"),
            "/v1/devices/list"
        );
        assert_eq!(call_of("/v1/keys"), "/v1/keys");
    }

    #[test]
    fn a_sealed_answer_says_why_it_went_no_further() {
        let answer = |status: u16, headers: Vec<(String, String)>, body: Vec<u8>| {
            sealed_answer(&Response {
                status,
                headers,
                body,
            })
        };
        let result = ServerFrame::SendResult {
            req_id: 0,
            status: SendStatus::Accepted,
        }
        .to_bytes()
        .to_vec();
        assert_eq!(
            answer(200, vec![], result),
            Ok(Sealed::Sent(SendStatus::Accepted))
        );
        // A refused key and a server without sealed sends are told apart.
        assert_eq!(answer(401, vec![], vec![]), Ok(Sealed::Refused));
        for status in [404, 400] {
            assert_eq!(answer(status, vec![], vec![]), Ok(Sealed::Off), "{status}");
        }
        // A server error or an unreadable answer is tried again later, sealed.
        for status in [500, 503] {
            assert_eq!(
                answer(status, vec![], vec![]),
                Err(CoreError::Network),
                "{status}"
            );
        }
        assert_eq!(
            answer(200, vec![], b"not a frame".to_vec()),
            Err(CoreError::Network)
        );
        // A rate limit is waited out, never answered by an identified send.
        assert_eq!(
            answer(429, vec![("retry-after".into(), "3".into())], vec![]),
            Ok(Sealed::Sent(SendStatus::Rejected {
                reason: RejectReason::RateLimited,
                retry_after_ms: 3000,
            }))
        );
    }

    #[test]
    fn deadlines_grow_with_the_body() {
        assert_eq!(api_deadline(0), Duration::from_secs(20));
        assert_eq!(api_deadline(320 << 10), Duration::from_secs(30));
        assert!(transfer_deadline(crate::http::MAX_BODY) > Duration::from_secs(60));
    }
}
