//! 集約・対の和・群ごとの和・逆写像・全キーの和を、小さいキー空間の全ての分割で、
//! テストの中に素朴に書いた別の計算と照らす。素朴な計算は、評価の実装を呼ばない。
//!
//! 要素 4 個をブロック 3 個に分ける 81 通りの全てで、全てのブロックの値を比べる (空のブロックを含む)。

use std::collections::BTreeSet;

use kumiko::name;
use kumiko::spec::{Assignment, Key, KeySet, Quantity, Spec, SpecBuilder, evaluate, select};

struct Cell;
struct Block;
struct Group;

const ELEMENTS: usize = 4;
const BLOCKS: usize = 3;

/// 同値を含む整数。
const INTS: [i64; ELEMENTS] = [3, 5, 3, 5];
const OPTIONAL_INTS: [Option<i64>; ELEMENTS] = [Some(2), None, Some(2), Some(7)];
/// 足す順で丸めが変わる実数。
const REALS: [f64; ELEMENTS] = [1e16, 1.0, -1e16, 1.0];
/// 値無しのある実数と、値無しのある群。
const OPTIONAL_REALS: [Option<f64>; ELEMENTS] = [Some(1e16), None, Some(-1e16), Some(1.0)];
const OPTIONAL_GROUP_OF: [Option<usize>; ELEMENTS] = [Some(2), Some(0), None, Some(2)];
const FLAGS: [bool; ELEMENTS] = [true, false, true, true];
const GROUP_OF: [usize; ELEMENTS] = [0, 1, 1, 0];
const BLOCK_OF_CONSTANT: [usize; ELEMENTS] = [2, 0, 1, 0];

fn pair_cost(i: usize, j: usize) -> Option<f64> {
    (!matches!((i, j), (0, 3) | (1, 2))).then(|| 0.1 * (4 * i + j) as f64)
}

struct Fixture {
    spec: Spec,
    part: kumiko::spec::Partition<Block, Cell>,
    sum: Quantity<Key<Block>, i64>,
    optional_sum: Quantity<Key<Block>, i64>,
    real_sum: Quantity<Key<Block>, f64>,
    max: Quantity<Key<Block>, Option<i64>>,
    min: Quantity<Key<Block>, Option<i64>>,
    arg_max: Quantity<Key<Block>, Option<Key<Cell>>>,
    arg_min: Quantity<Key<Block>, Option<Key<Cell>>>,
    optional_arg_max: Quantity<Key<Block>, Option<Key<Cell>>>,
    optional_arg_min: Quantity<Key<Block>, Option<Key<Cell>>>,
    count_if: Quantity<Key<Block>, i64>,
    any_of: Quantity<Key<Block>, bool>,
    count_distinct: Quantity<Key<Block>, i64>,
    optional_count_distinct: Quantity<Key<Block>, i64>,
    all_equal: Quantity<Key<Block>, bool>,
    optional_all_equal: Quantity<Key<Block>, bool>,
    distinct: Quantity<Key<Block>, KeySet<Group>>,
    reached: Quantity<Key<Block>, KeySet<Block>>,
    union: Quantity<Key<Block>, KeySet<Cell>>,
    pairwise: Quantity<Key<Block>, f64>,
    sum_by: Quantity<Key<Block>, f64>,
    sum_by_optional_values: Quantity<Key<Block>, f64>,
    sum_by_optional_groups: Quantity<Key<Block>, f64>,
    reverse_map: Quantity<Key<Cell>, Key<Block>>,
    sum_all: Quantity<kumiko::spec::Scalar, f64>,
}

#[track_caller]
fn ok<T, E: std::fmt::Debug>(result: Result<T, E>) -> T {
    result.expect("正しい宣言")
}

fn fixture() -> Fixture {
    let mut spec = SpecBuilder::new();
    ok(spec.key_space::<Cell>(name!("セル"), ELEMENTS));
    ok(spec.key_space::<Block>(name!("ブロック"), BLOCKS));
    ok(spec.key_space::<Group>(name!("群"), 2));
    let ints = ok(spec.constant_table::<Cell, i64>(name!("整数"), INTS.to_vec()));
    let optional = ok(
        spec.constant_table::<Cell, Option<i64>>(name!("値無しのある整数"), OPTIONAL_INTS.to_vec())
    );
    let reals = ok(spec.constant_table::<Cell, f64>(name!("実数"), REALS.to_vec()));
    let optional_reals = ok(spec
        .constant_table::<Cell, Option<f64>>(name!("値無しのある実数"), OPTIONAL_REALS.to_vec()));
    let optional_groups = ok(spec.constant_table::<Cell, Option<Key<Block>>>(
        name!("値無しのある群"),
        OPTIONAL_GROUP_OF.map(|g| g.map(Key::new)).to_vec(),
    ));
    let flags = ok(spec.constant_table::<Cell, bool>(name!("真偽"), FLAGS.to_vec()));
    let groups =
        ok(spec
            .constant_table::<Cell, Key<Group>>(name!("群の表"), GROUP_OF.map(Key::new).to_vec()));
    let blocks = ok(spec.constant_table::<Cell, Key<Block>>(
        name!("ブロックの表"),
        BLOCK_OF_CONSTANT.map(Key::new).to_vec(),
    ));
    let costs = ok(spec.constant_matrix::<Cell, Cell, Option<f64>>(
        name!("相性"),
        (0..ELEMENTS)
            .map(|i| (0..ELEMENTS).map(|j| pair_cost(i, j)).collect())
            .collect(),
    ));
    let part = ok(spec.partition::<Block, Cell>(name!("割当")));
    let reverse_map = ok(spec.define(name!("所属"), part.reverse_map()));
    let reached = ok(spec.define(name!("届くブロック"), select(&blocks, &part).distinct()));
    Fixture {
        sum: ok(spec.define(name!("和"), select(&ints, &part).sum())),
        optional_sum: ok(spec.define(name!("値無しを飛ばす和"), select(&optional, &part).sum())),
        real_sum: ok(spec.define(name!("実数の和"), select(&reals, &part).sum())),
        max: ok(spec.define(name!("最大"), select(&ints, &part).max())),
        min: ok(spec.define(name!("最小"), select(&ints, &part).min())),
        arg_max: ok(spec.define(name!("最大の要素"), select(&ints, &part).arg_max())),
        arg_min: ok(spec.define(name!("最小の要素"), select(&ints, &part).arg_min())),
        optional_arg_max: ok(spec.define(
            name!("値無しを飛ばす最大の要素"),
            select(&optional, &part).arg_max(),
        )),
        optional_arg_min: ok(spec.define(
            name!("値無しを飛ばす最小の要素"),
            select(&optional, &part).arg_min(),
        )),
        count_if: ok(spec.define(name!("真の数"), select(&flags, &part).count_if())),
        any_of: ok(spec.define(name!("真がある"), select(&flags, &part).any_of())),
        count_distinct: ok(spec.define(name!("値の種類"), select(&ints, &part).count_distinct())),
        optional_count_distinct: ok(spec.define(
            name!("値無しを飛ばす種類"),
            select(&optional, &part).count_distinct(),
        )),
        all_equal: ok(spec.define(name!("値が揃う"), select(&ints, &part).all_equal())),
        optional_all_equal: ok(spec.define(
            name!("値無しを飛ばして揃う"),
            select(&optional, &part).all_equal(),
        )),
        distinct: ok(spec.define(name!("群の集合"), select(&groups, &part).distinct())),
        union: ok(spec.define(name!("和集合"), select(&part, &reached).union())),
        pairwise: ok(spec.define(name!("対の和"), part.pairwise_sum(&costs))),
        sum_by: ok(spec.define(name!("群ごとの和"), reals.sum_by(&reverse_map))),
        sum_by_optional_values: ok(spec.define(
            name!("値無しの値の群ごとの和"),
            optional_reals.sum_by(&reverse_map),
        )),
        sum_by_optional_groups: ok(spec.define(
            name!("値無しの群の群ごとの和"),
            reals.sum_by(&optional_groups),
        )),
        sum_all: ok(spec.define(name!("全キーの和"), reals.sum_all_keys())),
        reached,
        reverse_map,
        part: part.clone(),
        spec: ok(spec.finish()),
    }
}

/// 81 通りの全ての分割。
fn every_partition() -> impl Iterator<Item = [usize; ELEMENTS]> {
    (0..BLOCKS.pow(ELEMENTS as u32)).map(|code| {
        let mut digits = [0; ELEMENTS];
        let mut rest = code;
        for digit in &mut digits {
            *digit = rest % BLOCKS;
            rest /= BLOCKS;
        }
        digits
    })
}

fn members(block_of: &[usize; ELEMENTS], block: usize) -> Vec<usize> {
    (0..ELEMENTS).filter(|&e| block_of[e] == block).collect()
}

fn per_block<T>(block_of: &[usize; ELEMENTS], each: impl Fn(Vec<usize>) -> T) -> Vec<T> {
    (0..BLOCKS).map(|b| each(members(block_of, b))).collect()
}

fn keys<K>(indices: impl IntoIterator<Item = usize>) -> KeySet<K> {
    indices.into_iter().map(Key::new).collect()
}

fn bits(values: &[f64]) -> Vec<u64> {
    values.iter().map(|v| v.to_bits()).collect()
}

fn first_with<T: PartialEq + Copy>(
    members: &[usize],
    value: impl Fn(usize) -> Option<T>,
    want: Option<T>,
) -> Option<Key<Cell>> {
    let want = want?;
    members
        .iter()
        .copied()
        .find(|&e| value(e) == Some(want))
        .map(Key::new)
}

fn distinct_count<T: Ord>(values: impl Iterator<Item = T>) -> usize {
    values.collect::<BTreeSet<_>>().len()
}

#[test]
fn every_partition_matches_the_naive_computation() {
    let f = fixture();
    let mut checked = 0;
    for block_of in every_partition() {
        let mut assignment = Assignment::new(&f.spec);
        ok(assignment.set(&f.part, block_of.map(Key::new).to_vec()));
        let ev = ok(evaluate(&f.spec, &assignment));

        assert_eq!(
            ev.get(&f.reverse_map),
            Ok(block_of.map(Key::new).to_vec()),
            "分割 {block_of:?} の所属"
        );
        let ctx = format!("分割 {block_of:?}");
        assert_eq!(
            ev.get(&f.sum),
            Ok(per_block(&block_of, |m| m
                .iter()
                .map(|&e| INTS[e])
                .sum::<i64>())),
            "{ctx} の和"
        );
        assert_eq!(
            ev.get(&f.optional_sum),
            Ok(per_block(&block_of, |m| m
                .iter()
                .filter_map(|&e| OPTIONAL_INTS[e])
                .sum::<i64>())),
            "{ctx} の値無しを飛ばす和"
        );
        let real_sums = per_block(&block_of, |m| m.iter().fold(0.0, |sum, &e| sum + REALS[e]));
        assert_eq!(
            bits(&ev.get(&f.real_sum).unwrap()),
            bits(&real_sums),
            "{ctx} の実数の和 (キーの昇順に 0.0 から足す)"
        );
        assert_eq!(
            ev.get(&f.max),
            Ok(per_block(&block_of, |m| m.iter().map(|&e| INTS[e]).max())),
            "{ctx} の最大"
        );
        assert_eq!(
            ev.get(&f.min),
            Ok(per_block(&block_of, |m| m.iter().map(|&e| INTS[e]).min())),
            "{ctx} の最小"
        );
        assert_eq!(
            ev.get(&f.arg_max),
            Ok(per_block(&block_of, |m| {
                let best = m.iter().map(|&e| INTS[e]).max();
                first_with(&m, |e| Some(INTS[e]), best)
            })),
            "{ctx} の最大の要素 (同値は小さいキー)"
        );
        assert_eq!(
            ev.get(&f.arg_min),
            Ok(per_block(&block_of, |m| {
                let best = m.iter().map(|&e| INTS[e]).min();
                first_with(&m, |e| Some(INTS[e]), best)
            })),
            "{ctx} の最小の要素 (同値は小さいキー)"
        );
        assert_eq!(
            ev.get(&f.optional_arg_max),
            Ok(per_block(&block_of, |m| {
                let best = m.iter().filter_map(|&e| OPTIONAL_INTS[e]).max();
                first_with(&m, |e| OPTIONAL_INTS[e], best)
            })),
            "{ctx} の値無しを飛ばす最大の要素"
        );
        assert_eq!(
            ev.get(&f.optional_arg_min),
            Ok(per_block(&block_of, |m| {
                let best = m.iter().filter_map(|&e| OPTIONAL_INTS[e]).min();
                first_with(&m, |e| OPTIONAL_INTS[e], best)
            })),
            "{ctx} の値無しを飛ばす最小の要素"
        );
        assert_eq!(
            ev.get(&f.count_if),
            Ok(per_block(
                &block_of,
                |m| m.iter().filter(|&&e| FLAGS[e]).count() as i64
            )),
            "{ctx} の真の数"
        );
        assert_eq!(
            ev.get(&f.any_of),
            Ok(per_block(&block_of, |m| m.iter().any(|&e| FLAGS[e]))),
            "{ctx} の真がある"
        );
        assert_eq!(
            ev.get(&f.count_distinct),
            Ok(per_block(
                &block_of,
                |m| distinct_count(m.iter().map(|&e| INTS[e])) as i64
            )),
            "{ctx} の値の種類"
        );
        assert_eq!(
            ev.get(&f.optional_count_distinct),
            Ok(per_block(&block_of, |m| {
                distinct_count(m.iter().filter_map(|&e| OPTIONAL_INTS[e])) as i64
            })),
            "{ctx} の値無しを飛ばす種類"
        );
        assert_eq!(
            ev.get(&f.all_equal),
            Ok(per_block(&block_of, |m| distinct_count(
                m.iter().map(|&e| INTS[e])
            ) <= 1)),
            "{ctx} の値が揃う"
        );
        assert_eq!(
            ev.get(&f.optional_all_equal),
            Ok(per_block(&block_of, |m| {
                distinct_count(m.iter().filter_map(|&e| OPTIONAL_INTS[e])) <= 1
            })),
            "{ctx} の値無しを飛ばして揃う"
        );
        assert_eq!(
            ev.get(&f.distinct),
            Ok(per_block(&block_of, |m| keys::<Group>(
                m.iter().map(|&e| GROUP_OF[e])
            ))),
            "{ctx} の群の集合"
        );
        assert_eq!(
            ev.get(&f.reached),
            Ok(per_block(&block_of, |m| keys::<Block>(
                m.iter().map(|&e| BLOCK_OF_CONSTANT[e])
            ))),
            "{ctx} の届くブロック"
        );
        assert_eq!(
            ev.get(&f.union),
            Ok(per_block(&block_of, |m| {
                let reached: BTreeSet<usize> = m.iter().map(|&e| BLOCK_OF_CONSTANT[e]).collect();
                keys::<Cell>(reached.into_iter().flat_map(|b| members(&block_of, b)))
            })),
            "{ctx} の和集合"
        );
        let pairwise = per_block(&block_of, |m| {
            let mut sum = 0.0;
            for (position, &i) in m.iter().enumerate() {
                for &j in &m[position + 1..] {
                    if let Some(cost) = pair_cost(i, j) {
                        sum += cost;
                    }
                }
            }
            sum
        });
        assert_eq!(
            bits(&ev.get(&f.pairwise).unwrap()),
            bits(&pairwise),
            "{ctx} の対の和 (i < j の側だけを、昇順に足す)"
        );
        assert_eq!(
            bits(&ev.get(&f.sum_by).unwrap()),
            bits(&real_sums),
            "{ctx} の群ごとの和 (群は要素のブロック)"
        );
        // 値が値無しの行も、群が値無しの行も、飛ばして足す。
        let sums_over = |rows: Vec<(usize, f64)>| -> Vec<f64> {
            (0..BLOCKS)
                .map(|g| {
                    rows.iter()
                        .filter(|&&(group, _)| group == g)
                        .fold(0.0, |sum, &(_, v)| sum + v)
                })
                .collect()
        };
        let present_values = sums_over(
            (0..ELEMENTS)
                .filter_map(|e| OPTIONAL_REALS[e].map(|v| (block_of[e], v)))
                .collect(),
        );
        assert_eq!(
            bits(&ev.get(&f.sum_by_optional_values).unwrap()),
            bits(&present_values),
            "{ctx} の値無しの値を飛ばす群ごとの和"
        );
        let present_groups = sums_over(
            (0..ELEMENTS)
                .filter_map(|e| OPTIONAL_GROUP_OF[e].map(|g| (g, REALS[e])))
                .collect(),
        );
        assert_eq!(
            bits(&ev.get(&f.sum_by_optional_groups).unwrap()),
            bits(&present_groups),
            "{ctx} の値無しの群を飛ばす群ごとの和"
        );
        assert_eq!(
            ev.get(&f.sum_all).map(f64::to_bits),
            Ok(REALS.iter().fold(0.0, |sum, v| sum + v).to_bits()),
            "{ctx} の全キーの和"
        );
        checked += 1;
    }
    assert_eq!(checked, 81);
}

/// 実数の和が、足す順で変わる入力であること。変わらない入力だと、順を壊した実装を見逃す。
#[test]
fn the_real_fixture_is_sensitive_to_the_order_of_addition() {
    let differs = every_partition().any(|block_of| {
        (0..BLOCKS).any(|b| {
            let m = members(&block_of, b);
            let ascending = m.iter().fold(0.0, |sum, &e| sum + REALS[e]);
            let descending = m.iter().rev().fold(0.0, |sum, &e| sum + REALS[e]);
            ascending.to_bits() != descending.to_bits()
        })
    });
    assert!(differs);
}
