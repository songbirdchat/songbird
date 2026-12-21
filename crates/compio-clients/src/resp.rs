//! Bound RESP2 headers, depth and aggregate length before handing an exact frame to redis-rs.
use crate::{Error, Result, transport::Socket};
use bytes::{Buf as _, BytesMut};
use compio::buf::{IntoInner as _, IoBuf as _};
use redis::Value;

pub(crate) const MAX_BYTES: usize = 8 << 20;
const MAX_LINE: usize = 4096;
const MAX_ITEMS: usize = 65_536;
const MAX_DEPTH: usize = 16;

fn integer(b: &[u8]) -> Result<i64> {
    std::str::from_utf8(b)
        .ok()
        .and_then(|v| v.parse().ok())
        .ok_or(Error::Protocol)
}

async fn more(s: &mut Socket, b: &mut BytesMut, max: usize) -> Result<()> {
    let n = max.saturating_sub(b.len()).min(32 * 1024);
    if n == 0 {
        return Err(Error::Limit);
    }
    let start = b.len();
    b.reserve(n);
    let slice = std::mem::take(b).slice(start..start + n);
    *b = s.read(slice).await?.into_inner();
    Ok(())
}

pub(crate) async fn read(s: &mut Socket, b: &mut BytesMut, budget: &mut usize) -> Result<Value> {
    let mut remaining = [0usize; MAX_DEPTH];
    let mut depth = 0;
    remaining[0] = 1;
    let mut items = 1;
    let mut pos = 0;
    loop {
        let start = pos;
        let mut scan = start;
        let end = loop {
            if let Some(at) = b
                .get(scan..)
                .ok_or(Error::Protocol)?
                .iter()
                .position(|v| *v == b'\n')
            {
                break scan + at;
            }
            if b.len() - start > MAX_LINE {
                return Err(Error::Limit);
            }
            scan = b.len();
            more(s, b, *budget).await?;
        };
        if end - start > MAX_LINE || end >= *budget {
            return Err(Error::Limit);
        }
        if end < start + 2 || b.get(end - 1) != Some(&b'\r') {
            return Err(Error::Protocol);
        }
        let arg = b.get(start + 1..end - 1).ok_or(Error::Protocol)?;
        pos = end + 1;
        *remaining.get_mut(depth).ok_or(Error::Limit)? -= 1;
        match *b.get(start).ok_or(Error::Protocol)? {
            b'+' | b'-' if !arg.contains(&b'\r') => {}
            b':' => {
                let n = integer(arg)?;
                if depth == 0 {
                    *budget -= pos;
                    b.advance(pos);
                    return Ok(Value::Int(n));
                }
            }
            b'$' | b'*' if arg == b"-1" => {}
            b'$' => {
                let len = usize::try_from(integer(arg)?).map_err(|_| Error::Protocol)?;
                pos = pos
                    .checked_add(len)
                    .and_then(|x| x.checked_add(2))
                    .filter(|n| *n <= *budget)
                    .ok_or(Error::Limit)?;
                while b.len() < pos {
                    more(s, b, *budget).await?;
                }
                if b.get(pos - 2..pos).ok_or(Error::Protocol)? != b"\r\n" {
                    return Err(Error::Protocol);
                }
            }
            b'*' => {
                let n = usize::try_from(integer(arg)?).map_err(|_| Error::Protocol)?;
                if n > MAX_ITEMS - items || depth + 1 >= MAX_DEPTH {
                    return Err(Error::Limit);
                }
                items += n;
                depth += 1;
                *remaining.get_mut(depth).ok_or(Error::Limit)? = n;
            }
            _ => return Err(Error::Protocol),
        }
        while depth > 0 && remaining.get(depth) == Some(&0) {
            depth -= 1;
        }
        if remaining.get(depth) == Some(&0) {
            break;
        }
    }
    *budget -= pos;
    let v = match b.get(..pos).ok_or(Error::Protocol)? {
        b"+OK\r\n" => Value::Okay,
        b"$-1\r\n" | b"*-1\r\n" => Value::Nil,
        raw => redis::parse_redis_value(raw).map_err(|_| Error::Protocol)?,
    };
    b.advance(pos);
    Ok(v)
}
