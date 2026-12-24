use super::{GRID, Result};

const EARTH_KM: f64 = 6371.0088;
const CELL_CAP: i32 = 256;

pub fn valid(lon: f64, lat: f64) -> bool {
    (-180.0..=180.0).contains(&lon) && (-90.0..=90.0).contains(&lat)
}

fn col(grid: f64, lon: f64) -> i32 {
    (((lon + 180.) * grid).floor() as i32).clamp(0, (360. * grid) as i32 - 1)
}

fn row(grid: f64, lat: f64) -> i32 {
    (((lat + 90.) * grid).floor() as i32).clamp(0, (180. * grid) as i32 - 1)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Cell {
    prefix: &'static str,
    x: i32,
    y: i32,
}

impl Cell {
    // All keys fit in 15 bytes. Reuse an existing term buffer even for a
    // reverse lookup spanning the full 256-cell budget.
    pub(super) fn write_key(self, out: &mut String) -> &str {
        out.clear();
        out.push_str(self.prefix);
        let mut decimal = itoa::Buffer::new();
        out.push_str(decimal.format(self.x));
        out.push(':');
        out.push_str(decimal.format(self.y));
        out
    }
}

pub(super) fn cell((grid, prefix): (f64, &'static str), lon: f64, lat: f64) -> Cell {
    Cell {
        prefix,
        x: col(grid, lon),
        y: row(grid, lat),
    }
}

/// The bounded, wrapped rectangle is expanded only as its postings are read.
#[derive(Clone, Copy)]
pub(super) struct Cover {
    prefix: &'static str,
    width: i32,
    left: i32,
    columns: i32,
    start: i32,
    end: i32,
}

impl Cover {
    pub(super) fn cells(self) -> impl Iterator<Item = Cell> {
        (self.left..self.left + self.columns).flat_map(move |x| {
            let x = x.rem_euclid(self.width);
            (self.start..=self.end).map(move |y| Cell {
                prefix: self.prefix,
                x,
                y,
            })
        })
    }
}

// Return a conservative spherical cap envelope. A pole in the cap means
// *all* longitudes are candidates. Modular columns wrap on the antimeridian.
pub fn around(lon: f64, lat: f64, radius: f64) -> Result<Cover> {
    if !valid(lon, lat) || !radius.is_finite() || radius <= 0. {
        return Err("invalid reverse coordinates or radius".into());
    }
    let arc = radius / EARTH_KM;
    let dy = arc.to_degrees() + 1e-10;
    let dx = if lat.abs() + dy >= 90. {
        180.
    } else {
        (arc.sin() / lat.to_radians().cos())
            .min(1.)
            .asin()
            .to_degrees()
            + 1e-10
    };
    cover(lat - dy, lat + dy, |grid| {
        (
            ((lon + 180. - dx) * grid).floor() as i32,
            ((lon + 180. + dx) * grid).floor() as i32,
        )
    })
    .ok_or_else(|| "reverse search area too large".into())
}

pub fn bbox([w, s, e, n]: [f64; 4]) -> Result<Option<Cover>> {
    if !valid(w, s) || !valid(e, n) || w > e || s > n {
        return Err("invalid search bounds".into());
    }
    // A very large bounding box provides no useful pruning. The mandatory
    // text/category terms and exact fast-field checks still apply.
    Ok(cover(s, n, |grid| (col(grid, w), col(grid, e))))
}

fn cover(s: f64, n: f64, columns: impl Fn(f64) -> (i32, i32)) -> Option<Cover> {
    for (grid, prefix) in GRID {
        let start = row(grid, s);
        let end = row(grid, n);
        let width = (360. * grid) as i32;
        let (left, right) = columns(grid);
        let count = (right - left + 1).min(width);
        let total = (end - start + 1) * count;
        if total > CELL_CAP {
            continue;
        }
        return Some(Cover {
            prefix,
            width,
            left,
            columns: count,
            start,
            end,
        });
    }
    None
}

pub fn distance((lon, lat): (f64, f64), x: f64, y: f64) -> f64 {
    let dy = ((y - lat).to_radians() / 2.).sin();
    let dx = ((x - lon).to_radians() / 2.).sin();
    let a = dy * dy + lat.to_radians().cos() * y.to_radians().cos() * dx * dx;
    2. * EARTH_KM * a.sqrt().min(1.).asin()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cells_reuse_one_buffer_and_match_the_existing_disk_index() {
        let mut buf = String::with_capacity(16);
        let capacity = buf.capacity();
        for grid in GRID {
            for (x, y) in [(180., 90.), (-180., -90.), (0., 0.), (26.1, 44.43)] {
                let key = cell(grid, x, y);
                let old = format!("g:{}:{}:{}", grid.0, col(grid.0, x), row(grid.0, y));
                assert_eq!(key.write_key(&mut buf), old);
                assert_eq!(buf.capacity(), capacity);
            }
        }
    }
}
