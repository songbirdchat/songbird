//! Map tiles (D-0142, D-0318): `OpenStreetMap` vector tiles (the `OpenMapTiles` schema, built with
//! Planetiler as one `PMTiles` archive and loaded into `RustFS` by `tools/maps-import`), served from
//! Songbird's own EU storage so no map company learns where anyone looks.
//!
//! `GET /v1/maps/v1/<z>/<x>/<y>`, unsigned like attachment downloads (D-0079): a tile request
//! names no account and no device, only the area, and is budgeted per IP range (the media
//! serving budget, kind `t`). The answer is the Mapbox Vector Tile, 200 (gzip-encoded when the
//! client accepts it, else inflated here); 204 for a tile with nothing in it (open sea, beyond
//! the imported region). Tiles are public data, cacheable.
//!
//! The archive is read by byte ranges: its header and root directory once (again every
//! [`RELOAD`], so a new import is picked up without a restart), leaf directories through a
//! bounded cache, then the tile's own bytes.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::Body as Incoming;
use bytes::Bytes;
use http_body_util::{BodyExt as _, Full};
use hyper::header::{
    ACCEPT_ENCODING, CACHE_CONTROL, CONTENT_ENCODING, CONTENT_TYPE, HeaderValue, VARY,
};
use hyper::{Method, Request, Response, StatusCode};

use crate::pmtiles::{self, Compression, Entry, Found, Header};
use crate::{App, Body, Refusal};

/// Deepest zoom served (the import's maximum; clients over-zoom beyond it).
pub const MAX_ZOOM: u8 = 14;
/// The archive's object in the media bucket.
pub const ARCHIVE: &str = "maps/v2/tiles.pmtiles";
/// How often the header and root directory are read again.
pub const RELOAD: Duration = Duration::from_secs(600);
/// Leaf directories kept in memory.
const LEAVES: usize = 256;

/// Parses `<z>/<x>/<y>`, refusing anything outside the tile grid.
#[must_use]
pub fn parse(rest: &str) -> Option<(u8, u32, u32)> {
    let mut it = rest.split('/');
    let z: u8 = it.next()?.parse().ok()?;
    let x: u32 = it.next()?.parse().ok()?;
    let y: u32 = it.next()?.parse().ok()?;
    if it.next().is_some() || z > MAX_ZOOM {
        return None;
    }
    let n = 1u32 << z;
    (x < n && y < n).then_some((z, x, y))
}

/// Leaf directories by their place (offset, length).
type Leaves = HashMap<(u64, u64), Arc<Vec<Entry>>>;

struct Root {
    header: Header,
    entries: Arc<Vec<Entry>>,
    read: Instant,
}

/// The archive's header and directories, as far as read.
#[derive(Default)]
pub struct Archive {
    root: Mutex<Option<Arc<Root>>>,
    leaves: Mutex<Leaves>,
}

impl std::fmt::Debug for Archive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Archive").finish_non_exhaustive()
    }
}

/// Why a tile couldn't be read.
enum Miss {
    /// No archive in the bucket yet: every tile is empty.
    NoArchive,
    /// Storage failed, or the archive is damaged.
    Unavailable,
}

async fn range(s3: &songbird_s3::Client, at: u64, len: u64) -> Result<Bytes, Miss> {
    if len == 0 {
        return Ok(Bytes::new());
    }
    let got = match s3.get_object(ARCHIVE, Some((at, at + len - 1))).await {
        Ok(g) => g,
        Err(songbird_s3::Error::NotFound) => return Err(Miss::NoArchive),
        Err(_) => return Err(Miss::Unavailable),
    };
    let mut out = Vec::with_capacity(usize::try_from(len).map_err(|_| Miss::Unavailable)?);
    let mut body = got.body;
    while let Some(chunk) = futures_util_next(&mut body).await {
        let chunk = chunk.map_err(|_| Miss::Unavailable)?;
        if pmtiles::len64(out.len() + chunk.len()) > len {
            return Err(Miss::Unavailable);
        }
        out.extend_from_slice(&chunk);
    }
    if pmtiles::len64(out.len()) != len {
        return Err(Miss::Unavailable);
    }
    Ok(Bytes::from(out))
}

/// The next chunk of an object body.
async fn futures_util_next(
    body: &mut songbird_s3::ObjectBody,
) -> Option<Result<Bytes, songbird_s3::Error>> {
    std::future::poll_fn(|cx| futures_core::Stream::poll_next(std::pin::Pin::new(&mut *body), cx))
        .await
}

impl Archive {
    async fn root(&self, s3: &songbird_s3::Client) -> Result<Arc<Root>, Miss> {
        if let Some(r) = self.root.lock().ok().and_then(|g| g.clone())
            && r.read.elapsed() < RELOAD
        {
            return Ok(r);
        }
        let head = range(s3, 0, pmtiles::len64(pmtiles::HEADER_LEN)).await?;
        let header = Header::parse(&head).map_err(|_| Miss::Unavailable)?;
        let dir = range(s3, header.root.0, header.root.1).await?;
        let entries = pmtiles::directory(&dir, header.internal).map_err(|_| Miss::Unavailable)?;
        let root = Arc::new(Root {
            header,
            entries: Arc::new(entries),
            read: Instant::now(),
        });
        if let Ok(mut g) = self.root.lock() {
            // A new archive may lay its leaves out differently.
            if g.as_ref().is_none_or(|old| old.header != header)
                && let Ok(mut l) = self.leaves.lock()
            {
                l.clear();
            }
            *g = Some(Arc::clone(&root));
        }
        Ok(root)
    }

    async fn leaf(
        &self,
        s3: &songbird_s3::Client,
        h: &Header,
        offset: u64,
        len: u64,
    ) -> Result<Arc<Vec<Entry>>, Miss> {
        if let Some(e) = self
            .leaves
            .lock()
            .ok()
            .and_then(|g| g.get(&(offset, len)).cloned())
        {
            return Ok(e);
        }
        if len > pmtiles::MAX_DIRECTORY || offset.saturating_add(len) > h.leaves.1 {
            return Err(Miss::Unavailable);
        }
        let bytes = range(s3, h.leaves.0 + offset, len).await?;
        let entries =
            Arc::new(pmtiles::directory(&bytes, h.internal).map_err(|_| Miss::Unavailable)?);
        if let Ok(mut g) = self.leaves.lock() {
            if g.len() >= LEAVES {
                g.clear();
            }
            g.insert((offset, len), Arc::clone(&entries));
        }
        Ok(entries)
    }

    /// A tile's stored bytes (as the archive compresses them) and that compression; `None`
    /// for a tile the archive doesn't have.
    async fn tile(
        &self,
        s3: &songbird_s3::Client,
        z: u8,
        x: u32,
        y: u32,
    ) -> Result<Option<(Bytes, Compression)>, Miss> {
        let root = self.root(s3).await?;
        let h = root.header;
        if z < h.min_zoom || z > h.max_zoom {
            return Ok(None);
        }
        let id = pmtiles::tile_id(z, x, y);
        let mut entries = Arc::clone(&root.entries);
        for _ in 0..=pmtiles::MAX_DEPTH {
            match pmtiles::find(&entries, id) {
                Found::Missing => return Ok(None),
                Found::Tile(offset, len) => {
                    if len == 0 {
                        return Ok(None);
                    }
                    if len > pmtiles::MAX_TILE || offset.saturating_add(len) > h.data.1 {
                        return Err(Miss::Unavailable);
                    }
                    let bytes = range(s3, h.data.0 + offset, len).await?;
                    return Ok(Some((bytes, h.tiles)));
                }
                Found::Leaf(offset, len) => entries = self.leaf(s3, &h, offset, len).await?,
            }
        }
        Err(Miss::Unavailable)
    }
}

fn no_tile() -> Response<Body> {
    let mut r = crate::empty(StatusCode::NO_CONTENT);
    r.headers_mut().insert(
        CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=604800"),
    );
    r
}

fn accepts_gzip(req: &Request<Incoming>) -> bool {
    req.headers()
        .get_all(ACCEPT_ENCODING)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|e| {
            let mut parts = e.split(';');
            parts
                .next()
                .is_some_and(|n| n.trim().eq_ignore_ascii_case("gzip"))
                && !parts.any(|q| q.trim().replace(' ', "") == "q=0")
        })
}

#[allow(clippy::many_single_char_names, reason = "the tile grid's z, x and y")]
pub(crate) async fn route(
    app: &Arc<App>,
    req: Request<Incoming>,
) -> Result<Response<Body>, Refusal> {
    let status = |s| Refusal::Status(s);
    if req.method() != Method::GET {
        return Err(status(StatusCode::NOT_FOUND));
    }
    let Some((z, x, y)) = req
        .uri()
        .path()
        .strip_prefix("/v1/maps/v1/")
        .and_then(parse)
    else {
        return Err(status(StatusCode::NOT_FOUND));
    };
    let media = app
        .media
        .as_ref()
        .ok_or(status(StatusCode::SERVICE_UNAVAILABLE))?;
    if let Some(r) = crate::media::throttle(app, media, "t", crate::media::peer(&req)?).await {
        return Ok(r);
    }
    let (bytes, compression) = match media.maps().tile(&app.s3, z, x, y).await {
        Ok(Some(t)) => t,
        Ok(None) | Err(Miss::NoArchive) => return Ok(no_tile()),
        Err(Miss::Unavailable) => return Err(status(StatusCode::SERVICE_UNAVAILABLE)),
    };
    let gzip = compression == Compression::Gzip;
    let (bytes, encoded) = if gzip && !accepts_gzip(&req) {
        let raw = pmtiles::inflate(&bytes, Compression::Gzip, pmtiles::MAX_TILE)
            .map_err(|_| status(StatusCode::SERVICE_UNAVAILABLE))?;
        (Bytes::from(raw), false)
    } else {
        (bytes, gzip)
    };
    let mut r = Response::new(
        Full::new(bytes)
            .map_err(|never| match never {})
            .boxed_unsync(),
    );
    let h = r.headers_mut();
    h.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/vnd.mapbox-vector-tile"),
    );
    if encoded {
        h.insert(CONTENT_ENCODING, HeaderValue::from_static("gzip"));
    }
    h.insert(VARY, HeaderValue::from_static("Accept-Encoding"));
    h.insert(
        CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=604800"),
    );
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_tile_grid_is_served() {
        assert_eq!(parse("0/0/0"), Some((0, 0, 0)));
        assert_eq!(parse("14/9000/5000"), Some((14, 9000, 5000)));
        for bad in [
            "1/2/0", "15/0/0", "3/1", "3/1/1/1", "a/b/c", "2/-1/0", "../../x",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }
}
