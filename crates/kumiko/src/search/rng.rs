const STATE: usize = 312;
const SHIFT: usize = 156;
const MATRIX_A: u64 = 0xB502_6F5A_A966_19E9;
const UPPER: u64 = 0xFFFF_FFFF_8000_0000;
const LOWER: u64 = 0x7FFF_FFFF;

/// 探索の乱数。`std::mt19937_64` と同じ列を出す。
///
/// 焼きなましが探索の種から作り ([`Rng::from_search_seed`])、評価器の
/// [`try_move`](super::Evaluator::try_move) へ渡す。評価器は、手を引くのにこの乱数だけを使う
/// (同じ種で同じ探索になる)。
///
/// ```
/// use kumiko::search::Rng;
///
/// let mut rng = Rng::new(5489);
/// assert_eq!(rng.next_u64(), 14514284786278117030);
/// ```
#[derive(Debug, Clone)]
pub struct Rng {
    state: [u64; STATE],
    next: usize,
}

impl Rng {
    #[must_use]
    pub fn new(seed: u64) -> Self {
        let mut state = [0u64; STATE];
        state[0] = seed;
        for i in 1..STATE {
            let previous = state[i - 1];
            state[i] = 6_364_136_223_846_793_005u64
                .wrapping_mul(previous ^ (previous >> 62))
                .wrapping_add(i as u64);
        }
        Self { state, next: STATE }
    }

    /// 探索の種から作る。種を `seed × 0x9E3779B97F4A7C15 + 1` に混ぜる。
    #[must_use]
    pub fn from_search_seed(seed: u64) -> Self {
        Self::new(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(1))
    }

    #[cold]
    fn twist(&mut self) {
        for i in 0..STATE {
            let x = (self.state[i] & UPPER) | (self.state[(i + 1) % STATE] & LOWER);
            let mut shifted = x >> 1;
            if x & 1 != 0 {
                shifted ^= MATRIX_A;
            }
            self.state[i] = self.state[(i + SHIFT) % STATE] ^ shifted;
        }
        self.next = 0;
    }

    /// 列の次の 64 ビット。
    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        if self.next >= STATE {
            self.twist();
        }
        let mut x = self.state[self.next];
        self.next += 1;
        x ^= (x >> 29) & 0x5555_5555_5555_5555;
        x ^= (x << 17) & 0x71D6_7FFF_EDA6_0000;
        x ^= (x << 37) & 0xFFF7_EEE0_0000_0000;
        x ^= x >> 43;
        x
    }

    /// `[0, n)` の整数。式は `(next_u64() % n) as u32` で、列を 1 つ進める。
    ///
    /// # Panics
    ///
    /// `n` が 0 のとき (引ける値が無い)。
    #[inline]
    pub fn below(&mut self, n: usize) -> u32 {
        assert!(
            n != 0,
            "Rng::below(0) は引けません。空の候補から手を引いています。"
        );
        (self.next_u64() % n as u64) as u32
    }

    /// `[0, 1)` の実数。式は `(next_u64() >> 11) × 2⁻⁵³` で、列を 1 つ進める。
    #[inline]
    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / 9_007_199_254_740_992.0)
    }
}
