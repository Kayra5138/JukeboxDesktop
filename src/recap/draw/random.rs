//! Kotlin's `Random(seed)`, which the phone's patterns are placed by (GroundView.kt, EmblemView.kt):
//! its XorWow generator and the ways it is asked for a boolean, a float and a whole number
//! below a bound, so that the same album makes the same picture here as on the phone.

pub struct KotlinRandom {
    x: i32,
    y: i32,
    z: i32,
    w: i32,
    v: i32,
    addend: i32,
}

impl KotlinRandom {
    /// `Random(seed)`: XorWowRandom(seed, seed shr 31), its first 64 numbers thrown away.
    pub fn new(seed: i32) -> KotlinRandom {
        let (seed1, seed2) = (seed, seed >> 31);
        let mut random = KotlinRandom { x: seed1, y: seed2, z: 0, w: 0, v: !seed1, addend: (seed1 << 10) ^ ((seed2 as u32) >> 4) as i32 };
        for _ in 0..64 {
            random.next_int();
        }
        random
    }

    pub fn next_int(&mut self) -> i32 {
        let mut t = self.x;
        t ^= ((t as u32) >> 2) as i32;
        self.x = self.y;
        self.y = self.z;
        self.z = self.w;
        let v0 = self.v;
        self.w = v0;
        t = (t ^ (t << 1)) ^ v0 ^ (v0 << 4);
        self.v = t;
        self.addend = self.addend.wrapping_add(362437);
        t.wrapping_add(self.addend)
    }

    fn next_bits(&mut self, count: u32) -> i32 {
        let value = self.next_int();
        (((value as u32) >> (32 - count)) as i32) & (-(count as i32) >> 31)
    }

    pub fn next_boolean(&mut self) -> bool {
        self.next_bits(1) != 0
    }

    pub fn next_float(&mut self) -> f32 {
        self.next_bits(24) as f32 / (1 << 24) as f32
    }

    /// `nextDouble()`: 26 bits and 27 more, as a share of 2⁵³ (Kotlin's `doubleFromParts`).
    pub fn next_double(&mut self) -> f64 {
        let high = i64::from(self.next_bits(26));
        let low = i64::from(self.next_bits(27));
        ((high << 27) + low) as f64 / (1i64 << 53) as f64
    }

    /// A whole number from nought up to [until].
    pub fn next_below(&mut self, until: i32) -> i32 {
        if until & -until == until {
            return self.next_bits(31 - until.leading_zeros());
        }
        loop {
            let bits = ((self.next_int() as u32) >> 1) as i32;
            let value = bits % until;
            if bits.wrapping_sub(value).wrapping_add(until - 1) >= 0 {
                return value;
            }
        }
    }
}

/// The number the phone makes of a card's album id to seed its pattern by: `fold(7) { sum * 31 +
/// char }` over its UTF-16 units, wrapping as an Int does.
pub fn seed_of(id: &str) -> i32 {
    id.encode_utf16().fold(7i32, |sum, unit| sum.wrapping_mul(31).wrapping_add(i32::from(unit)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Kotlin's own answers (kotlin-stdlib 2.2.21, asked from Java) for a boolean, a float, a
    /// number under four, a float, a boolean and a number under seven.
    #[test]
    fn draws_as_kotlin_does() {
        let cases: [(i32, bool, f32, i32, f32, bool, i32); 5] = [
            (7, true, 0.0027709007, 2, 0.37255895, false, 5),
            (0, true, 0.32810485, 3, 0.6613528, true, 4),
            (-5, false, 0.46636927, 3, 0.92416316, false, 0),
            (123456789, true, 0.17128998, 1, 0.21765637, false, 5),
            (96354, true, 0.48454934, 0, 0.70579344, true, 6),
        ];
        for (seed, b1, f1, i4, f2, b2, i7) in cases {
            let mut r = KotlinRandom::new(seed);
            assert_eq!(r.next_boolean(), b1, "{seed}");
            assert_eq!(r.next_float(), f1, "{seed}");
            assert_eq!(r.next_below(4), i4, "{seed}");
            assert_eq!(r.next_float(), f2, "{seed}");
            assert_eq!(r.next_boolean(), b2, "{seed}");
            assert_eq!(r.next_below(7), i7, "{seed}");
        }
        assert_eq!(seed_of("abc"), 7 * 31 * 31 * 31 + 97 * 31 * 31 + 98 * 31 + 99);
    }
}
