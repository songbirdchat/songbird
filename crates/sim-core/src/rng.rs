//! Named random streams. Workload, timing and faults only: nothing here is, or feeds, a key, a
//! nonce or an identity.

/// `SplitMix64`: small, portable, and the same on every target.
#[derive(Debug, Clone)]
pub struct Stream(u64);

impl Stream {
    /// The stream `name` of `seed`. Streams are independent: drawing from one never moves another.
    #[must_use]
    pub fn new(seed: u64, name: &str) -> Self {
        let mut s = Self(seed ^ fold(name.as_bytes()));
        s.draw();
        s
    }

    /// The next 64 bits.
    pub const fn draw(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in `0..n` (0 when `n` is 0).
    pub const fn below(&mut self, n: u64) -> u64 {
        if n == 0 { 0 } else { self.draw() % n }
    }

    /// Uniform in `[0, 1)`, from 32 bits, so it is exact on every target.
    pub fn unit(&mut self) -> f64 {
        let hi = u32::try_from(self.draw() >> 32).unwrap_or(0);
        f64::from(hi) / (f64::from(u32::MAX) + 1.0)
    }

    /// `true` with a chance of `percent` in 100.
    pub fn chance(&mut self, percent: u8) -> bool {
        percent > 0 && self.below(100) < u64::from(percent)
    }
}

fn fold(b: &[u8]) -> u64 {
    b.iter().fold(0xCBF2_9CE4_8422_2325, |h, x| {
        (h ^ u64::from(*x)).wrapping_mul(0x0000_0100_0000_01B3)
    })
}

/// A 128-bit FNV-1a digest of a trace, as hex: tells two runs apart. It is not a cryptographic
/// hash and proves nothing against someone who wants a collision.
#[derive(Debug, Clone)]
pub struct Digest(u128);

impl Default for Digest {
    fn default() -> Self {
        Self(0x6C62_272E_07BB_0142_62B8_2175_6295_C58D)
    }
}

impl Digest {
    /// Adds bytes.
    pub fn add(&mut self, b: &[u8]) {
        for x in b {
            self.0 =
                (self.0 ^ u128::from(*x)).wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013B);
        }
    }

    /// As 32 hex digits.
    #[must_use]
    pub fn hex(&self) -> String {
        format!("{:032x}", self.0)
    }

    /// Of one buffer.
    #[must_use]
    pub fn of(b: &[u8]) -> String {
        let mut d = Self::default();
        d.add(b);
        d.hex()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streams_are_named_repeatable_and_independent() {
        let mut a = Stream::new(4207, "net");
        let mut b = Stream::new(4207, "net");
        let mut c = Stream::new(4207, "store");
        let x: Vec<u64> = (0..4).map(|_| a.draw()).collect();
        assert_eq!(x, (0..4).map(|_| b.draw()).collect::<Vec<_>>());
        assert_ne!(x, (0..4).map(|_| c.draw()).collect::<Vec<_>>());
        assert!((0..1000).all(|_| (0.0..1.0).contains(&a.unit())));
    }

    #[test]
    fn the_digest_is_fnv1a_128() {
        // Published FNV-1a 128 vectors.
        assert_eq!(Digest::of(b""), "6c62272e07bb014262b821756295c58d");
        assert_eq!(Digest::of(b"a"), "d228cb696f1a8caf78912b704e4a8964");
    }
}
