//! A bounded reader for one `PMTiles` v3 archive (D-0318): the header, the root and leaf
//! directories, and where a tile's bytes are. The archive is one object in `RustFS`; the api reads
//! it by byte ranges, so tens of millions of tiles cost one object, not one each (which would
//! exhaust a file system's inodes).
//!
//! Specification: <https://github.com/protomaps/PMTiles/blob/main/spec/v3/spec.md>. Everything
//! read from the archive is bounded before allocation (invariant 7): directory sizes, entry
//! counts, inflated sizes and the leaf depth.

use std::io::Read as _;

/// Bytes in a v3 header.
pub const HEADER_LEN: usize = 127;
/// Largest directory read (compressed), root or leaf.
pub const MAX_DIRECTORY: u64 = 4 << 20;
/// Largest directory once inflated.
const MAX_INFLATED_DIRECTORY: u64 = 16 << 20;
/// Most entries in one directory.
const MAX_ENTRIES: u64 = 1 << 20;
/// Most leaf levels followed (the specification's writers use one).
pub const MAX_DEPTH: usize = 3;
/// Largest tile served.
pub const MAX_TILE: u64 = 4 << 20;

/// How the archive compresses its directories or its tiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compression {
    /// Stored as is.
    None,
    /// gzip.
    Gzip,
}

/// What the header says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    /// The root directory's place.
    pub root: (u64, u64),
    /// Where the leaf directories start, and their total length.
    pub leaves: (u64, u64),
    /// Where tile data starts, and its total length.
    pub data: (u64, u64),
    /// How directories are compressed.
    pub internal: Compression,
    /// How tiles are compressed.
    pub tiles: Compression,
    /// The shallowest and deepest zoom.
    pub min_zoom: u8,
    /// The deepest zoom.
    pub max_zoom: u8,
}

/// Why an archive (or a piece of it) is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Invalid {
    /// Not a `PMTiles` v3 header.
    Header,
    /// Compression this reader doesn't do (brotli, zstd, unknown).
    Compression,
    /// Not Mapbox Vector Tiles.
    TileType,
    /// A directory that doesn't decode, or is too large.
    Directory,
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    b.get(at..at + 8)
        .and_then(|s| <[u8; 8]>::try_from(s).ok())
        .map_or(0, u64::from_le_bytes)
}

fn byte(b: &[u8], at: usize) -> u8 {
    b.get(at).copied().unwrap_or(0)
}

/// A length as `u64` (lossless on every supported target).
#[must_use]
pub fn len64(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

fn compression(b: u8) -> Result<Compression, Invalid> {
    match b {
        1 => Ok(Compression::None),
        2 => Ok(Compression::Gzip),
        _ => Err(Invalid::Compression),
    }
}

impl Header {
    /// Parses the first 127 bytes.
    ///
    /// # Errors
    /// [`Invalid`] for anything but a v3 archive of gzip or uncompressed vector tiles whose
    /// sections lie where a reader can trust them.
    pub fn parse(b: &[u8]) -> Result<Self, Invalid> {
        if b.len() < HEADER_LEN || b.get(..7) != Some(b"PMTiles".as_slice()) || byte(b, 7) != 3 {
            return Err(Invalid::Header);
        }
        let h = Self {
            root: (u64_at(b, 8), u64_at(b, 16)),
            leaves: (u64_at(b, 40), u64_at(b, 48)),
            data: (u64_at(b, 56), u64_at(b, 64)),
            internal: compression(byte(b, 97))?,
            tiles: compression(byte(b, 98))?,
            min_zoom: byte(b, 100),
            max_zoom: byte(b, 101),
        };
        if byte(b, 99) != 1 {
            return Err(Invalid::TileType);
        }
        let fits = |(o, l): (u64, u64)| o.checked_add(l).is_some();
        if h.root.1 == 0
            || h.root.1 > MAX_DIRECTORY
            || !fits(h.root)
            || !fits(h.leaves)
            || !fits(h.data)
            || h.min_zoom > h.max_zoom
            || h.max_zoom > 31
        {
            return Err(Invalid::Header);
        }
        Ok(h)
    }
}

/// One directory entry: a run of tiles, or (`run_length` 0) a leaf directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    /// The first tile's ID.
    pub tile_id: u64,
    /// Bytes from the start of the tile data (or of the leaf directories).
    pub offset: u64,
    /// Bytes.
    pub length: u64,
    /// Tiles that share these bytes; 0 for a leaf directory.
    pub run_length: u64,
}

/// Where to look next for a tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Found {
    /// The tile's bytes: offset from the tile data's start, length.
    Tile(u64, u64),
    /// A leaf directory: offset from the leaf directories' start, length.
    Leaf(u64, u64),
    /// The archive has no such tile.
    Missing,
}

fn varint(b: &[u8], at: &mut usize) -> Result<u64, Invalid> {
    let mut v = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = *b.get(*at).ok_or(Invalid::Directory)?;
        *at += 1;
        v |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Ok(v);
        }
    }
    Err(Invalid::Directory)
}

/// Inflates `bytes` as `c` says, at most `max` bytes out.
///
/// # Errors
/// [`Invalid::Directory`] for a stream that doesn't inflate or inflates past `max`.
pub fn inflate(bytes: &[u8], c: Compression, max: u64) -> Result<Vec<u8>, Invalid> {
    match c {
        Compression::None => {
            if len64(bytes.len()) > max {
                return Err(Invalid::Directory);
            }
            Ok(bytes.to_vec())
        }
        Compression::Gzip => {
            let mut out = Vec::new();
            flate2::read::GzDecoder::new(bytes)
                .take(max + 1)
                .read_to_end(&mut out)
                .map_err(|_| Invalid::Directory)?;
            if len64(out.len()) > max {
                return Err(Invalid::Directory);
            }
            Ok(out)
        }
    }
}

/// Decodes a directory (already read; inflated here as the header says).
///
/// # Errors
/// [`Invalid::Directory`].
pub fn directory(bytes: &[u8], compression: Compression) -> Result<Vec<Entry>, Invalid> {
    let raw = inflate(bytes, compression, MAX_INFLATED_DIRECTORY)?;
    let mut at = 0;
    let count = varint(&raw, &mut at)?;
    // Each entry takes at least four bytes, so a count beyond that is a lie.
    if count > MAX_ENTRIES || count > len64(raw.len()) / 4 + 1 {
        return Err(Invalid::Directory);
    }
    let count = usize::try_from(count).map_err(|_| Invalid::Directory)?;
    let blank = Entry {
        tile_id: 0,
        offset: 0,
        length: 0,
        run_length: 0,
    };
    let mut entries = vec![blank; count];
    let mut last = 0u64;
    for e in &mut entries {
        last = last
            .checked_add(varint(&raw, &mut at)?)
            .ok_or(Invalid::Directory)?;
        e.tile_id = last;
    }
    for e in &mut entries {
        e.run_length = varint(&raw, &mut at)?;
    }
    for e in &mut entries {
        e.length = varint(&raw, &mut at)?;
    }
    let mut previous: Option<Entry> = None;
    for e in &mut entries {
        let v = varint(&raw, &mut at)?;
        e.offset = match previous {
            Some(p) if v == 0 => p.offset.checked_add(p.length).ok_or(Invalid::Directory)?,
            _ => v.checked_sub(1).ok_or(Invalid::Directory)?,
        };
        previous = Some(*e);
    }
    Ok(entries)
}

/// Where `tile_id` is, according to one directory.
#[must_use]
pub fn find(entries: &[Entry], tile_id: u64) -> Found {
    let i = entries.partition_point(|e| e.tile_id <= tile_id);
    let Some(e) = i.checked_sub(1).and_then(|i| entries.get(i)) else {
        return Found::Missing;
    };
    if e.run_length == 0 {
        Found::Leaf(e.offset, e.length)
    } else if tile_id - e.tile_id < e.run_length {
        Found::Tile(e.offset, e.length)
    } else {
        Found::Missing
    }
}

/// A tile's ID: the tiles of every shallower zoom, then its place on the Hilbert curve.
#[must_use]
#[allow(clippy::many_single_char_names, reason = "the tile grid's z, x and y")]
pub fn tile_id(z: u8, x: u32, y: u32) -> u64 {
    let z = u32::from(z.min(31));
    let before = ((1u64 << (2 * z)) - 1) / 3;
    let n = 1u64 << z;
    let (mut x, mut y) = (u64::from(x), u64::from(y));
    let mut d = 0u64;
    let mut s = n / 2;
    while s > 0 {
        let rx = u64::from(x & s > 0);
        let ry = u64::from(y & s > 0);
        d += s * s * ((3 * rx) ^ ry);
        if ry == 0 {
            if rx == 1 {
                x = n - 1 - x;
                y = n - 1 - y;
            }
            std::mem::swap(&mut x, &mut y);
        }
        s /= 2;
    }
    before + d
}

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let b = u8::try_from(v & 0x7f).unwrap_or(0);
        v >>= 7;
        if v == 0 {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

/// A directory as the specification's writers make it (uncompressed).
#[must_use]
pub fn encode(entries: &[Entry]) -> Vec<u8> {
    let mut out = Vec::new();
    put_varint(&mut out, len64(entries.len()));
    let mut last = 0;
    for e in entries {
        put_varint(&mut out, e.tile_id.saturating_sub(last));
        last = e.tile_id;
    }
    for e in entries {
        put_varint(&mut out, e.run_length);
    }
    for e in entries {
        put_varint(&mut out, e.length);
    }
    for (i, e) in entries.iter().enumerate() {
        let follows = i
            .checked_sub(1)
            .and_then(|j| entries.get(j))
            .is_some_and(|p| e.offset == p.offset.saturating_add(p.length));
        put_varint(
            &mut out,
            if follows {
                0
            } else {
                e.offset.saturating_add(1)
            },
        );
    }
    out
}

/// A small archive with one root directory: the tiles given as `(z, x, y, raw MVT)`, stored
/// gzip as Planetiler stores them. For tests and fixtures (`tools/maps-import` uploads what
/// Planetiler built); a real map's directory needs leaves past 4 MiB.
#[must_use]
pub fn write(tiles: &[(u8, u32, u32, Vec<u8>)]) -> Vec<u8> {
    let mut sorted: Vec<(u64, u8, &[u8])> = tiles
        .iter()
        .map(|(z, x, y, b)| (tile_id(*z, *x, *y), *z, b.as_slice()))
        .collect();
    sorted.sort_by_key(|t| t.0);
    let mut data = Vec::new();
    let mut entries = Vec::new();
    for (id, _, raw) in &sorted {
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        let gz = std::io::Write::write_all(&mut gz, raw)
            .and_then(|()| gz.finish())
            .unwrap_or_default();
        entries.push(Entry {
            tile_id: *id,
            offset: len64(data.len()),
            length: len64(gz.len()),
            run_length: 1,
        });
        data.extend_from_slice(&gz);
    }
    let root = encode(&entries);
    let zooms = sorted.iter().map(|t| t.1);
    let (min_zoom, max_zoom) = (zooms.clone().min().unwrap_or(0), zooms.max().unwrap_or(0));
    let root_at = len64(HEADER_LEN);
    let after_root = root_at.saturating_add(len64(root.len()));
    let mut out = vec![0u8; HEADER_LEN];
    let mut put = |at: usize, v: u64| {
        if let Some(slot) = out.get_mut(at..at.saturating_add(8)) {
            slot.copy_from_slice(&v.to_le_bytes());
        }
    };
    put(8, root_at);
    put(16, len64(root.len()));
    put(24, after_root); // no metadata
    put(40, after_root); // no leaves
    put(56, after_root);
    put(64, len64(data.len()));
    put(72, len64(entries.len()));
    put(80, len64(entries.len()));
    put(88, len64(entries.len()));
    for (at, v) in [
        (7, 3),
        (96, 1),
        (97, 1),
        (98, 2),
        (99, 1),
        (100, min_zoom),
        (101, max_zoom),
    ] {
        if let Some(b) = out.get_mut(at) {
            *b = v;
        }
    }
    if let Some(m) = out.get_mut(..7) {
        m.copy_from_slice(b"PMTiles");
    }
    out.extend_from_slice(&root);
    out.extend_from_slice(&data);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_ids_follow_the_specification() {
        // The specification's examples: zoom 0, then the four tiles of zoom 1 on the curve.
        assert_eq!(tile_id(0, 0, 0), 0);
        assert_eq!(tile_id(1, 0, 0), 1);
        assert_eq!(tile_id(1, 0, 1), 2);
        assert_eq!(tile_id(1, 1, 1), 3);
        assert_eq!(tile_id(1, 1, 0), 4);
        assert_eq!(tile_id(2, 0, 0), 5);
        // go-pmtiles' and the JavaScript reader's test vector.
        assert_eq!(tile_id(12, 3423, 1763), 19_078_479);
        // Every ID of a zoom is used once.
        let mut seen: Vec<u64> = (0..8u32)
            .flat_map(|x| (0..8u32).map(move |y| tile_id(3, x, y)))
            .collect();
        seen.sort_unstable();
        assert_eq!(seen, (21..85).collect::<Vec<u64>>());
    }

    #[test]
    fn directories_round_trip_and_find_tiles_runs_and_leaves() {
        let entries = vec![
            Entry {
                tile_id: 0,
                offset: 0,
                length: 10,
                run_length: 1,
            },
            Entry {
                tile_id: 5,
                offset: 10,
                length: 7,
                run_length: 3,
            },
            Entry {
                tile_id: 100,
                offset: 400,
                length: 90,
                run_length: 0,
            },
        ];
        let raw = encode(&entries);
        assert_eq!(directory(&raw, Compression::None), Ok(entries.clone()));
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut gz, &raw).unwrap_or_default();
        let gz = gz.finish().unwrap_or_default();
        assert_eq!(directory(&gz, Compression::Gzip), Ok(entries.clone()));

        assert_eq!(find(&entries, 0), Found::Tile(0, 10));
        assert_eq!(find(&entries, 1), Found::Missing);
        assert_eq!(find(&entries, 7), Found::Tile(10, 7));
        assert_eq!(find(&entries, 8), Found::Missing);
        assert_eq!(find(&entries, 100), Found::Leaf(400, 90));
        assert_eq!(find(&entries, 5_000), Found::Leaf(400, 90));
        assert_eq!(find(&[], 3), Found::Missing);
    }

    #[test]
    fn a_written_archive_reads_back() {
        let a = write(&[(1, 1, 0, b"one".to_vec()), (0, 0, 0, b"zero".to_vec())]);
        let h = Header::parse(&a).unwrap_or_else(|_| panic!("header"));
        assert_eq!((h.tiles, h.min_zoom, h.max_zoom), (Compression::Gzip, 0, 1));
        let root = a
            .get(127..127 + usize::try_from(h.root.1).unwrap_or(0))
            .unwrap_or_default();
        let entries = directory(root, h.internal).unwrap_or_default();
        let Found::Tile(off, len) = find(&entries, tile_id(1, 1, 0)) else {
            panic!("the tile")
        };
        let start = usize::try_from(h.data.0 + off).unwrap_or(0);
        let gz = a
            .get(start..start + usize::try_from(len).unwrap_or(0))
            .unwrap_or_default();
        assert_eq!(
            inflate(gz, Compression::Gzip, MAX_TILE),
            Ok(b"one".to_vec())
        );
        assert_eq!(find(&entries, tile_id(1, 0, 0)), Found::Missing);
    }

    #[test]
    fn hostile_directories_are_refused() {
        // A count far beyond the bytes there.
        let mut b = Vec::new();
        put_varint(&mut b, 1 << 40);
        assert_eq!(directory(&b, Compression::None), Err(Invalid::Directory));
        // Truncated.
        assert_eq!(
            directory(&[3, 1], Compression::None),
            Err(Invalid::Directory)
        );
        // A varint that never ends.
        assert_eq!(
            directory(&[0xff; 12], Compression::None),
            Err(Invalid::Directory)
        );
        // Not gzip.
        assert_eq!(
            directory(b"nope", Compression::Gzip),
            Err(Invalid::Directory)
        );
        // A first offset of 0 (it must be offset + 1).
        let mut b = Vec::new();
        for v in [1, 0, 1, 5, 0] {
            put_varint(&mut b, v);
        }
        assert_eq!(directory(&b, Compression::None), Err(Invalid::Directory));
    }

    #[test]
    fn headers_are_checked() {
        let mut h = vec![0u8; HEADER_LEN];
        h[..7].copy_from_slice(b"PMTiles");
        h[7] = 3;
        h[8..16].copy_from_slice(&127u64.to_le_bytes());
        h[16..24].copy_from_slice(&50u64.to_le_bytes());
        h[97] = 2;
        h[98] = 2;
        h[99] = 1;
        h[101] = 14;
        let parsed = Header::parse(&h);
        assert_eq!(
            parsed.map(|p| (p.root, p.tiles, p.max_zoom)),
            Ok(((127, 50), Compression::Gzip, 14))
        );
        let mut v2 = h.clone();
        v2[7] = 2;
        assert_eq!(Header::parse(&v2), Err(Invalid::Header));
        let mut zstd = h.clone();
        zstd[98] = 4;
        assert_eq!(Header::parse(&zstd), Err(Invalid::Compression));
        let mut png = h.clone();
        png[99] = 2;
        assert_eq!(Header::parse(&png), Err(Invalid::TileType));
        let mut huge = h;
        huge[16..24].copy_from_slice(&(MAX_DIRECTORY + 1).to_le_bytes());
        assert_eq!(Header::parse(&huge), Err(Invalid::Header));
    }
}
