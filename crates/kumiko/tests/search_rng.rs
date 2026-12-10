//! 探索の乱数が `std::mt19937_64` の列を出し、`below` が `next % n`、`unit` が `(next >> 11) × 2^-53` であることを確かめる。

use kumiko::search::Rng;

/// 規格 (C++ の [rand.predef]) が定める値: 既定の種 5489 の 10,000 個目。
#[test]
fn ten_thousandth_value_of_the_default_seed_is_the_standard_one() {
    let mut rng = Rng::new(5489);
    let mut value = 0;
    for _ in 0..10_000 {
        value = rng.next_u64();
    }
    assert_eq!(value, 9_981_545_732_273_789_042);
}

/// 探索の種は、`seed × 0x9E3779B97F4A7C15 + 1` に混ぜてから乱数に渡る。
#[test]
fn a_search_seed_is_mixed_before_it_seeds_the_generator() {
    for seed in [0, 1, 7, u64::MAX] {
        let mixed = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(1);
        let (mut searched, mut plain) = (Rng::from_search_seed(seed), Rng::new(mixed));
        for _ in 0..50 {
            assert_eq!(searched.next_u64(), plain.next_u64(), "seed {seed}");
        }
    }
    assert_ne!(
        Rng::from_search_seed(5489).next_u64(),
        Rng::new(5489).next_u64()
    );
}

#[test]
fn below_is_the_remainder_of_the_next_value() {
    let (mut drawn, mut raw) = (Rng::new(20_261_211), Rng::new(20_261_211));
    for n in [1usize, 2, 3, 7, 22, 270, 1 << 20, (1 << 32) + 5] {
        for _ in 0..200 {
            assert_eq!(
                drawn.below(n),
                (raw.next_u64() % n as u64) as u32,
                "n = {n}"
            );
        }
    }
}

#[test]
fn unit_is_the_top_53_bits_scaled_into_the_unit_interval() {
    let (mut drawn, mut raw) = (Rng::new(7), Rng::new(7));
    for _ in 0..2_000 {
        let u = drawn.unit();
        assert_eq!(
            u,
            (raw.next_u64() >> 11) as f64 * (1.0 / 9_007_199_254_740_992.0)
        );
        assert!((0.0..1.0).contains(&u));
    }
}

#[test]
fn the_sequence_depends_only_on_the_seed() {
    let sequence = |seed| {
        let mut rng = Rng::new(seed);
        (0..1_000).map(|_| rng.next_u64()).collect::<Vec<_>>()
    };
    assert_eq!(sequence(42), sequence(42));
    assert_ne!(sequence(42), sequence(43));
}

#[test]
#[should_panic(expected = "Rng::below(0)")]
fn below_zero_has_nothing_to_draw() {
    Rng::new(1).below(0);
}
