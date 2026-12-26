#[cfg(test)]
pub(crate) struct Xorshift(u64);

#[cfg(test)]
impl Xorshift {
    pub(crate) fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    pub(crate) fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

const MT_WORDS: usize = 624;
const MT_SHIFT: usize = 397;

/// `std::mt19937`, with the draws of the Visual C++ library's `std::sample` and its uniform index adaptor.
pub(crate) struct Mt19937 {
    words: [u32; MT_WORDS],
    next: usize,
}

impl Mt19937 {
    pub(crate) fn new(seed: u32) -> Self {
        let mut words = [0u32; MT_WORDS];
        words[0] = seed;
        for at in 1..MT_WORDS {
            let previous = words[at - 1];
            words[at] = 1_812_433_253u32.wrapping_mul(previous ^ (previous >> 30)).wrapping_add(at as u32);
        }
        Self { words, next: MT_WORDS }
    }

    fn twist(&mut self) {
        for at in 0..MT_WORDS {
            let joined = (self.words[at] & 0x8000_0000) | (self.words[(at + 1) % MT_WORDS] & 0x7fff_ffff);
            let mixed = (joined >> 1) ^ if joined & 1 == 0 { 0 } else { 0x9908_b0df };
            self.words[at] = self.words[(at + MT_SHIFT) % MT_WORDS] ^ mixed;
        }
        self.next = 0;
    }

    pub(crate) fn next(&mut self) -> u32 {
        if self.next == MT_WORDS {
            self.twist();
        }
        let mut word = self.words[self.next];
        self.next += 1;
        word ^= word >> 11;
        word ^= (word << 7) & 0x9d2c_5680;
        word ^= (word << 15) & 0xefc6_0000;
        word ^ (word >> 18)
    }

    /// A value below `bound` as the library's adaptor draws it; a bound of 1 draws nothing.
    fn below(&mut self, bound: u32) -> u32 {
        loop {
            let (value, mask) = if bound > 1 { (self.next(), u32::MAX) } else { (0, 0) };
            if value / bound < mask / bound || mask % bound == bound - 1 {
                return value % bound;
            }
        }
    }

    /// The position `std::sample` copies one element from: selection sampling, which draws for every element.
    pub(crate) fn sample_one(&mut self, count: usize) -> usize {
        let count = count.min(u32::MAX as usize) as u32;
        let mut chosen = 0;
        let mut wanted = 1;
        for at in 0..count {
            if self.below(count - at) < wanted {
                wanted = 0;
                chosen = at as usize;
            }
        }
        chosen
    }
}

/// The Visual C++ runtime's `rand`, seeded as `srand` seeds it.
pub(crate) struct CrtRand(u32);

impl CrtRand {
    pub(crate) fn new(seed: u32) -> Self {
        Self(seed)
    }

    pub(crate) fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(214_013).wrapping_add(2_531_011);
        (self.0 >> 16) & 0x7fff
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZES: [usize; 7] = [1, 2, 3, 5, 7, 10, 50];

    /// Printed by a Visual C++ build (x86 and x64 alike): `mt.seed(seed)`, three draws; again `mt.seed(seed)`, then for each
    /// size in turn six `std::sample(pool.begin(), pool.end(), &chosen, 1, mt)` on the same engine.
    const SAMPLED: [(i32, [u32; 3], [[usize; 6]; 7]); 7] = [
        (
            0,
            [2357136044, 2546248239, 3071714933],
            [[0; 6], [0, 1, 1, 0, 1, 1], [2, 2, 1, 0, 1, 0], [4, 4, 2, 1, 0, 1], [0, 2, 6, 5, 0, 4], [9, 3, 6, 0, 9, 2], [11, 45, 18, 44, 35, 43]],
        ),
        (
            1,
            [1791095845, 4282876139, 3093770124],
            [[0; 6], [1, 1, 0, 0, 1, 1], [2, 1, 2, 2, 1, 0], [1, 1, 1, 1, 3, 2], [4, 5, 4, 4, 3, 3], [5, 7, 8, 9, 5, 3], [14, 38, 46, 9, 40, 36]],
        ),
        (
            5489,
            [3499211612, 581869302, 3890346734],
            [[0; 6], [0, 0, 0, 1, 0, 1], [2, 0, 2, 0, 1, 0], [4, 2, 4, 3, 4, 1], [1, 5, 1, 3, 1, 5], [3, 1, 2, 0, 1, 1], [45, 35, 27, 8, 7, 19]],
        ),
        (
            12345,
            [3992670690, 3823185381, 1358822685],
            [[0; 6], [0, 1, 1, 1, 0, 1], [1, 0, 0, 2, 1, 2], [3, 3, 4, 0, 4, 3], [2, 6, 4, 6, 0, 4], [1, 7, 5, 6, 6, 4], [18, 43, 3, 23, 13, 48]],
        ),
        (
            -1,
            [419326371, 479346978, 3918654476],
            [[0; 6], [1, 0, 0, 1, 0, 0], [1, 0, 2, 2, 0, 0], [0, 2, 1, 0, 0, 1], [0, 2, 4, 5, 2, 2], [4, 2, 2, 2, 3, 2], [6, 32, 32, 43, 32, 22]],
        ),
        (
            -123456789,
            [569059418, 1163756339, 702920800],
            [[0; 6], [0, 1, 0, 1, 0, 1], [2, 1, 2, 2, 0, 0], [4, 3, 2, 0, 1, 0], [2, 6, 2, 1, 4, 5], [2, 8, 7, 6, 9, 7], [45, 47, 41, 6, 45, 0]],
        ),
        (
            2147483646,
            [109505139, 1895862688, 3371694007],
            [[0; 6], [1, 0, 1, 1, 0, 1], [1, 2, 0, 1, 1, 2], [3, 3, 0, 1, 4, 3], [6, 3, 1, 1, 4, 5], [9, 3, 9, 8, 1, 9], [9, 11, 37, 13, 4, 29]],
        ),
    ];

    #[test]
    fn a_seed_draws_and_samples_as_the_visual_cpp_library() {
        for (seed, raw, sampled) in SAMPLED {
            let mut engine = Mt19937::new(seed as u32);
            assert_eq!([engine.next(), engine.next(), engine.next()], raw, "seed {seed}");
            let mut engine = Mt19937::new(seed as u32);
            for (size, expected) in SIZES.iter().zip(sampled) {
                let drawn: Vec<usize> = (0..6).map(|_| engine.sample_one(*size)).collect();
                assert_eq!(drawn, expected, "seed {seed} size {size}");
            }
        }
    }

    #[test]
    fn the_default_seed_reaches_the_standard_value() {
        let mut engine = Mt19937::new(5489);
        let value = (0..10_000).map(|_| engine.next()).last();
        assert_eq!(value, Some(4_123_659_995));
    }

    #[test]
    fn rand_follows_srand_as_the_visual_cpp_runtime() {
        let mut rand = CrtRand::new(1234);
        assert_eq!([rand.next(), rand.next(), rand.next()], [4068, 213, 12761]);
    }
}
