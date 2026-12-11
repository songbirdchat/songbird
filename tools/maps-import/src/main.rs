//! `songbird-maps-import`: an `OpenStreetMap` `PMTiles` archive into `RustFS` (D-0142, D-0318).
//!
//! ```text
//! planetiler --osm-path=europe.osm.pbf --download --output=europe.pmtiles --maxzoom=14
//! SONGBIRD_S3_ACCESS_KEY=… SONGBIRD_S3_SECRET_KEY=… \
//!   songbird-maps-import --pmtiles europe.pmtiles --s3 127.0.0.1:47900 --bucket songbird-media
//! ```
//!
//! The archive (`OpenMapTiles` schema, vector tiles, gzip or uncompressed) goes in whole, as one
//! object (`maps/v2/tiles.pmtiles`), in a multipart upload; the api reads it by byte ranges and
//! picks a new one up within ten minutes. One object, not one per tile: tens of millions of
//! small objects would exhaust the store's file system. The data is © `OpenStreetMap`
//! contributors under the `ODbL`: apps show that attribution on every map.
#![forbid(unsafe_code)]

use std::io::Read as _;

use bytes::Bytes;
use clap::Parser;
use songbird_types::Secret;

/// Where the api reads the archive (`songbird_api::maps::ARCHIVE`).
const OBJECT: &str = "maps/v2/tiles.pmtiles";
/// Bytes per uploaded part.
const PART: u64 = 256 << 20;

#[derive(Parser, Debug)]
struct Args {
    /// The `PMTiles` v3 archive.
    #[arg(long)]
    pmtiles: std::path::PathBuf,
    /// `RustFS` (S3) `host:port`.
    #[arg(long)]
    s3: String,
    /// The bucket the api serves media from.
    #[arg(long)]
    bucket: String,
}

/// Checks the archive is one the api serves: `PMTiles` v3, vector tiles, gzip or no
/// compression, zooms within 0–14.
fn check_header(h: &[u8]) -> Result<(), String> {
    let at = |i: usize| h.get(i).copied().unwrap_or(0);
    if h.len() < 127 || h.get(..7) != Some(b"PMTiles".as_slice()) || at(7) != 3 {
        return Err("not a PMTiles v3 archive".into());
    }
    if !matches!(at(97), 1 | 2) || !matches!(at(98), 1 | 2) {
        return Err("only gzip or uncompressed archives are served".into());
    }
    if at(99) != 1 {
        return Err("the archive doesn't hold vector tiles".into());
    }
    if at(100) > at(101) || at(101) > 14 {
        return Err("zooms must lie within 0 to 14".into());
    }
    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), String> {
    let args = Args::parse();
    let env = |n: &str| std::env::var(n).map_err(|_| format!("{n} is not set"));
    let s3 = songbird_s3::Client::new(songbird_s3::Config::new(
        args.s3.clone(),
        args.bucket.clone(),
        Secret::new(env("SONGBIRD_S3_ACCESS_KEY")?),
        Secret::new(env("SONGBIRD_S3_SECRET_KEY")?),
    ))
    .map_err(|e| format!("s3: {e}"))?;
    let mut file = std::fs::File::open(&args.pmtiles).map_err(|e| format!("pmtiles: {e}"))?;
    let size = file.metadata().map_err(|e| format!("pmtiles: {e}"))?.len();
    let mut header = [0u8; 127];
    file.read_exact(&mut header)
        .map_err(|e| format!("pmtiles: {e}"))?;
    check_header(&header)?;
    let file = std::fs::File::open(&args.pmtiles).map_err(|e| format!("pmtiles: {e}"))?;
    let upload = s3
        .create_multipart_upload(OBJECT)
        .await
        .map_err(|e| format!("s3: {e}"))?;
    let result = async {
        let mut reader = std::io::BufReader::with_capacity(8 << 20, file);
        let mut sent = 0u64;
        let mut number = 0u16;
        let mut parts = Vec::new();
        while sent < size {
            let len = PART.min(size - sent);
            let mut buf = vec![0u8; usize::try_from(len).map_err(|e| e.to_string())?];
            reader
                .read_exact(&mut buf)
                .map_err(|e| format!("pmtiles: {e}"))?;
            number = number.checked_add(1).ok_or("too many parts")?;
            let body = futures_util::stream::iter([Ok::<_, std::io::Error>(Bytes::from(buf))]);
            let etag = s3
                .upload_part(OBJECT, &upload, number, len, body)
                .await
                .map_err(|e| format!("s3 part {number}: {e}"))?;
            parts.push(songbird_s3::multipart::Part {
                number,
                size: len,
                etag,
            });
            sent += len;
            #[allow(clippy::print_stderr, reason = "an operator tool's progress")]
            {
                eprintln!("{} of {} MiB", sent >> 20, size >> 20);
            }
        }
        s3.complete_multipart_upload(OBJECT, &upload, &parts)
            .await
            .map_err(|e| format!("s3: {e}"))
    }
    .await;
    if result.is_err() {
        let _ = s3.abort_multipart_upload(OBJECT, &upload).await;
    }
    result?;
    #[allow(clippy::print_stdout, reason = "an operator tool's report")]
    {
        println!(
            "{} MiB loaded into {}/{OBJECT}; the api serves it within ten minutes",
            size >> 20,
            args.bucket
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_servable_archives_are_loaded() {
        let mut h = [0u8; 127];
        h[..7].copy_from_slice(b"PMTiles");
        h[7] = 3;
        h[97] = 2;
        h[98] = 2;
        h[99] = 1;
        h[101] = 14;
        assert_eq!(check_header(&h), Ok(()));
        let mut bad = h;
        bad[98] = 3;
        assert!(check_header(&bad).is_err());
        let mut bad = h;
        bad[99] = 2;
        assert!(check_header(&bad).is_err());
        let mut bad = h;
        bad[101] = 15;
        assert!(check_header(&bad).is_err());
        assert!(check_header(b"MBTiles").is_err());
    }
}
