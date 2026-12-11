//! 手の生成 (`moves.rs`) が引く手が、手の名前どおりの手であることを確かめる。
//!
//! 照合 (`check.rs`) は、引いた手について評価器が仕様と同じ値を返すかを見る。手が何も動かさない (空の手)・
//! 要素を今のブロックへ移す (動かない)・生きた要素を 1 つも動かさない、といった手でも、評価器の値は仕様と合う。
//! 網羅の表は、その手を「引いた・実行可能」と数える。手の種類が、名前の動きをしていなくても合格してしまう。
//! ここでは、引いた手ごとに、乱歩を使わず、分割の写しを自分で持って、手の名前が言う動きを確かめる。
//!
//! 確かめるのは動きの定義だけで、どの手をどの確率で引くか (分布) や、引いた手の列は固定しない。
//!
//! - どの手も、1 つ以上の要素を、今のブロックと別のブロックへ移す。
//! - 移す要素の中に、生きた要素 (製品を持つ VP など) が 1 つ以上ある。
//! - 挿入は 1 つの要素。入れ替えは 2 つの要素で、互いのブロックへ移す (製品の入れ替えは、注文が違う製品どうし)。
//! - 併合は、ブロックの全ての要素を 1 つのブロックへ移し、元のブロックが空になる。
//! - 分割は、ブロックの一部だけを空のブロックへ移し、元のブロックに要素が残る。
//! - 解消は、ブロックの全ての要素を、ほかの空でないブロックへ移し、元のブロックが空になる。
//! - 入れ子の解消は、生きた要素を、親の違うブロックへ移す。
#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use kumiko::search::{Evaluator, Rng};
use nested_partition::NestedPartition;
use nested_partition::instance::{self, Instance, data_path};
use nested_partition::model;
use nested_partition::moves::{MOVE_NAMES, Transfer};

/// 試行の数 (データごと)。
const TRIALS: usize = if cfg!(debug_assertions) { 600 } else { 6_000 };
const SEED: u64 = 7;

/// 分割の写し。段 `l` の要素 `e` の親は `parent[l][e]`、ブロック `b` の要素は `kids[l][b]`。
struct Shadow {
    parent: [Vec<usize>; 4],
    kids: [Vec<BTreeSet<usize>>; 4],
}

impl Shadow {
    fn new(instance: &Instance) -> Self {
        let blocks = instance.products + 1;
        let mut shadow = Shadow {
            parent: std::array::from_fn(|l| {
                vec![usize::MAX; if l == 0 { instance.products } else { blocks }]
            }),
            kids: std::array::from_fn(|_| vec![BTreeSet::new(); blocks]),
        };
        for level in 0..4 {
            for (block, elements) in instance.partition[level].iter().enumerate() {
                for &element in elements {
                    shadow.parent[level][element] = block;
                    shadow.kids[level][block].insert(element);
                }
            }
        }
        shadow
    }

    /// 段 `level` の要素 `element` が生きているか (製品を持つか)。
    fn live(&self, level: usize, element: usize) -> bool {
        level == 0
            || self.kids[level - 1][element]
                .iter()
                .any(|&kid| self.live(level - 1, kid))
    }

    fn apply(&mut self, level: usize, element: usize, to: usize) {
        let from = self.parent[level][element];
        self.kids[level][from].remove(&element);
        self.kids[level][to].insert(element);
        self.parent[level][element] = to;
    }
}

/// 当てた手 1 つの、移した要素と、移す前の元・先。
struct Move {
    level: usize,
    element: usize,
    from: usize,
    to: usize,
}

fn name_of(kind: usize) -> &'static str {
    MOVE_NAMES[kind]
}

/// 手 `kind` が動かす段。
fn level_of(kind: usize) -> usize {
    match kind {
        20 => 2,
        21 => 1,
        _ => kind / 5,
    }
}

fn check_move(
    context: &str,
    instance: &Instance,
    shadow: &Shadow,
    kind: usize,
    transfers: &[Transfer],
) -> Vec<Move> {
    let name = name_of(kind);
    let level = level_of(kind);
    assert!(
        !transfers.is_empty(),
        "{context}: 手 {name} が、何も動かさない空の手です"
    );
    // 移す前の元と先を、順に適用しながら読む (同じ要素を 2 度動かす手は無い)。
    let mut trial = Shadow {
        parent: shadow.parent.clone(),
        kids: shadow.kids.clone(),
    };
    let mut moves = Vec::new();
    let mut moved = BTreeSet::new();
    for transfer in transfers {
        assert_eq!(
            usize::from(transfer.level),
            level,
            "{context}: 手 {name} が動かす段が違います"
        );
        let element = transfer.element as usize;
        let to = transfer.to_block as usize;
        assert!(
            moved.insert(element),
            "{context}: 手 {name} が、要素 {element} を 2 度動かしています"
        );
        let from = trial.parent[level][element];
        assert_ne!(
            from, to,
            "{context}: 手 {name} が、要素 {element} を今のブロック {from} へ移しています (動きません)"
        );
        trial.apply(level, element, to);
        moves.push(Move {
            level,
            element,
            from,
            to,
        });
    }
    assert!(
        moves.iter().any(|m| shadow.live(m.level, m.element)),
        "{context}: 手 {name} が、生きた要素を 1 つも動かしていません"
    );
    let first = &moves[0];
    let same_from = moves.iter().all(|m| m.from == first.from);
    let same_to = moves.iter().all(|m| m.to == first.to);
    let size_before = shadow.kids[level][first.from].len();
    match kind {
        20 | 21 => {
            for m in &moves {
                assert!(
                    shadow.live(m.level, m.element),
                    "{context}: 手 {name} が、生きていない要素 {} を動かしています",
                    m.element
                );
                assert_ne!(
                    shadow.parent[level + 1][m.from],
                    shadow.parent[level + 1][m.to],
                    "{context}: 手 {name} が、要素 {} を同じ親の下のブロックへ移しています",
                    m.element
                );
                assert_eq!(
                    shadow.parent[level + 1][m.from],
                    shadow.parent[level + 1][first.from],
                    "{context}: 手 {name} が、複数の親の下のブロックから動かしています",
                );
                assert!(
                    shadow.kids[level][m.to]
                        .iter()
                        .any(|&e| shadow.live(level, e)),
                    "{context}: 手 {name} の先のブロック {} に、生きた要素がありません",
                    m.to
                );
            }
            // 元の親の下で生きた要素を持つブロックは、その生きた要素を全て動かす。
            let source = shadow.parent[level + 1][first.from];
            for &block in &shadow.kids[level + 1][source] {
                let live = shadow.kids[level][block]
                    .iter()
                    .filter(|&&e| shadow.live(level, e))
                    .count();
                let moved_out = moves.iter().filter(|m| m.from == block).count();
                assert_eq!(
                    moved_out, live,
                    "{context}: 手 {name} が、ブロック {block} の生きた要素 {live} 個のうち {moved_out} 個しか動かしていません",
                );
            }
        }
        _ => match kind % 5 {
            0 => assert_eq!(
                moves.len(),
                1,
                "{context}: 挿入 {name} は 1 つの要素だけを動かす"
            ),
            1 => {
                assert_eq!(
                    moves.len(),
                    2,
                    "{context}: 入れ替え {name} は 2 つの要素を動かす"
                );
                assert!(
                    moves[0].to == moves[1].from && moves[1].to == moves[0].from,
                    "{context}: 入れ替え {name} が、互いのブロックへ移していません"
                );
                if level == 0 {
                    assert_ne!(
                        instance.order_of_product[moves[0].element],
                        instance.order_of_product[moves[1].element],
                        "{context}: 製品の入れ替え {name} が、同じ注文の製品を入れ替えています"
                    );
                }
            }
            2 => {
                assert!(
                    same_from && same_to,
                    "{context}: 併合 {name} が、1 つのブロックから 1 つのブロックへ移していません"
                );
                assert_eq!(
                    moves.len(),
                    size_before,
                    "{context}: 併合 {name} が、元のブロックの全ての要素を移していません"
                );
            }
            3 => {
                assert!(
                    same_from && same_to,
                    "{context}: 分割 {name} が、1 つのブロックから 1 つのブロックへ移していません"
                );
                assert!(
                    shadow.kids[level][first.to].is_empty(),
                    "{context}: 分割 {name} の先が、空のブロックではありません"
                );
                assert!(
                    moves.len() < size_before,
                    "{context}: 分割 {name} が、元のブロックの全ての要素を移しています (元に残りません)"
                );
            }
            _ => {
                assert!(
                    same_from,
                    "{context}: 解消 {name} が、1 つのブロックの要素だけを移していません"
                );
                assert_eq!(
                    moves.len(),
                    size_before,
                    "{context}: 解消 {name} が、元のブロックの全ての要素を移していません"
                );
                for m in &moves {
                    assert!(
                        !shadow.kids[level][m.to].is_empty(),
                        "{context}: 解消 {name} の先が、空のブロックです"
                    );
                }
            }
        },
    }
    moves
}

/// 乱歩なしで手を引き続け、手ごとの決まりを確かめる。引けずに引き直した回数 (`draw_failures`) を返す。
fn drive(name: &str, instance: &Instance) -> usize {
    let model =
        model::build(instance).unwrap_or_else(|e| panic!("{name}: 仕様を確定できません: {e:?}"));
    let mut evaluator =
        NestedPartition::new(&model, instance).unwrap_or_else(|e| panic!("{name}: {e}"));
    let mut shadow = Shadow::new(instance);
    let mut rng = Rng::new(SEED);
    let mut seen = [0usize; MOVE_NAMES.len()];
    assert_eq!(
        evaluator.draw_failures(),
        0,
        "{name}: 手を 1 つも引かないうちに、引き直しの回数が 0 でない"
    );
    let mut failures = 0;
    for trial_index in 0..TRIALS {
        let trial = evaluator.try_move(&mut rng);
        let now = evaluator.draw_failures();
        assert!(
            now >= failures,
            "{name} の {} 試行目: 引き直しの回数が {failures} から {now} へ減りました",
            trial_index + 1
        );
        failures = now;
        let kind = trial.kind.position();
        seen[kind] += 1;
        let transfers = evaluator.last_transfers().to_vec();
        let context = format!("{name} の {} 試行目", trial_index + 1);
        let moves = check_move(&context, instance, &shadow, kind, &transfers);
        if trial.objective.is_some() {
            evaluator.commit();
            for m in &moves {
                shadow.apply(m.level, m.element, m.to);
            }
        } else {
            evaluator.rollback();
        }
    }
    eprintln!("{name}: 手の種類ごとの回数 {seen:?}、引き直し {failures} 回");
    assert!(
        failures < TRIALS * 1_000,
        "{name}: 引き直しの回数 {failures} が、試行 {TRIALS} 回に対して多すぎます"
    );
    failures
}

fn load_coverage(name: &str) -> Instance {
    let path = data_path(&format!("coverage/{name}.txt"));
    let text = instance::read_file(&path).unwrap_or_else(|e| panic!("{e}"));
    instance::parse(&path.display().to_string(), name, &text).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn g3_every_drawn_move_does_what_its_name_says_on_the_generator_data() {
    for name in ["small_100_10", "medium_270_36"] {
        let instance = instance::load(name).unwrap_or_else(|e| panic!("{e}"));
        let _ = drive(name, &instance);
    }
}

#[test]
fn g3_every_drawn_move_does_what_its_name_says_on_the_coverage_data() {
    for name in ["one_order", "two_orders", "slab_conflicts"] {
        let failures = drive(name, &load_coverage(name));
        if name == "one_order" {
            // 全ての製品が同じ注文なので、製品の入れ替えは必ず引けず、引き直しが起きる。
            assert!(
                failures > 0,
                "{name}: 引けない手があるのに、引き直しを数えていない"
            );
        }
    }
}
