//! 求解・探索のテストが共有する小さなモデル (仕様だけ。評価器は持たない)。
//!
//! 作業 7 個を機械 3 台へ分ける。機械の負荷に上限があり、目的は「相性の費用」と「稼働の費用」の 2 項、
//! 手は「付け替え」と「入れ替え」の 2 種類である。負荷の合計は 17 で上限は 8 なので、実行可能な解は
//! 機械を 3 台とも使う。上限を見なければ、2 台に寄せた方が安い。
//!
//! 費用は 1/64 の倍数にして、差分の足し引きに丸めを出さない (評価器と素の駆動を、同じ値の列で比べるため)。

#![allow(dead_code, reason = "テストのバイナリごとに、使う部分が違う")]

use kumiko::name;
use kumiko::spec::{
    Assignment, Key, Partition, Quantity, Scalar, Spec, SpecBuilder, Writes, evaluate, if_else,
    literal, select,
};

pub struct Machine;
pub struct Job;

pub const MACHINES: usize = 3;
pub const JOBS: usize = 7;
pub const LOAD: [i64; JOBS] = [4, 3, 3, 2, 2, 2, 1];
pub const CAPACITY: i64 = 8;
pub const OPEN_WEIGHT: f64 = 2.5;
/// 作業 0 と作業 1 の相性の費用。ほかの対 (1/64〜8/64) より桁違いに高い。
pub const COSTLY_PAIR: f64 = 5.0;
/// 実行可能な初期解 (負荷は 7・5・5)。作業 0 と作業 1 は別の機械にある。
pub const START: [usize; JOBS] = [0, 1, 2, 0, 1, 2, 0];

pub const RELOCATE: &str = "付け替え";
pub const SWAP: &str = "入れ替え";
pub const CAPACITY_CONSTRAINT: &str = "負荷の上限";
pub const DECISION: &str = "割当";

/// 作業の対の相性の費用。対称で、1/64 の倍数である。
pub fn pair_cost(a: usize, b: usize) -> f64 {
    let (i, j) = (a.min(b), a.max(b));
    if (i, j) == (0, 1) {
        return COSTLY_PAIR;
    }
    ((i * 7 + j * 3) % 8 + 1) as f64 / 64.0
}

pub struct Model {
    pub spec: Spec,
    pub part: Partition<Machine, Job>,
    pub machine_load: Quantity<Key<Machine>, i64>,
    /// 作業ごとの、属する機械。
    pub home: Quantity<Key<Job>, Key<Machine>>,
}

#[track_caller]
pub fn ok<T, E: std::fmt::Debug>(result: Result<T, E>) -> T {
    result.expect("正しい宣言")
}

/// モデルの作り方。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Plain,
    FailingQuantity,
    IdleDeclarations,
    ShadowedConstraint,
}

pub fn model() -> Model {
    build(Shape::Plain)
}

/// 機械を 3 台とも使う解で、仕様の評価が 0 での割り算の誤りを返すモデル。
/// 割る量は制約にも目的にも入らないので、評価器からは見えない。
pub fn model_with_failing_quantity() -> Model {
    build(Shape::FailingQuantity)
}

/// 乱歩が届かない宣言を 2 つ足したモデル。機械は 3 台なので「稼働する機械の数が 3 以下」は破れず、
/// 「予備の費用」の項は常に 0 である。どちらも評価器の値を変えないので、手書きの評価器はそのまま合う。
pub fn model_with_idle_declarations() -> Model {
    build(Shape::IdleDeclarations)
}

/// 制約 1 つ (「大きな負荷の上限」) が、別の制約 (「負荷の上限」) と一緒にしか破れないモデル。
/// 負荷が 9 を越えれば 8 も越えるので、「大きな負荷の上限」が破れた状態では、いつも「負荷の上限」も破れている。
/// 手書きの評価器は「負荷の上限」だけを見るので、そのまま合う (「大きな負荷の上限」の判定を持たない評価器と同じ)。
pub fn model_with_shadowed_constraint() -> Model {
    build(Shape::ShadowedConstraint)
}

pub const SHADOWED_CONSTRAINT: &str = "大きな負荷の上限";
/// 「大きな負荷の上限」の上限。「負荷の上限」の [`CAPACITY`] より大きい。
pub const SHADOWED_CAPACITY: i64 = 9;

pub const IDLE_CONSTRAINT: &str = "稼働の上限";
pub const IDLE_TERM: &str = "予備の費用";

fn build(shape: Shape) -> Model {
    let mut spec = SpecBuilder::new();
    ok(spec.key_space::<Machine>(name!("機械"), MACHINES));
    ok(spec.key_space::<Job>(name!("作業"), JOBS));
    let load = ok(spec.constant_table::<Job, i64>(name!("負荷"), LOAD.to_vec()));
    let costs = ok(spec.constant_matrix::<Job, Job, f64>(
        name!("相性"),
        (0..JOBS)
            .map(|i| {
                (0..JOBS)
                    .map(|j| if i == j { 0.0 } else { pair_cost(i, j) })
                    .collect()
            })
            .collect(),
    ));
    let part = ok(spec.partition::<Machine, Job>(name!("割当")));
    let machine_load = ok(spec.define(name!("機械の負荷"), select(&load, &part).sum()));
    let machine_pairs = ok(spec.define(name!("機械の相性"), part.pairwise_sum(&costs)));
    let home = ok(spec.define(name!("所属"), part.reverse_map()));
    let open = ok(spec.define(
        name!("稼働する機械の数"),
        if_else(part.size().gt(0), 1, 0).sum_all_keys(),
    ));
    if shape == Shape::FailingQuantity {
        ok(spec.define(name!("休む機械あたりの作業"), JOBS as i64 / (3 - &open)));
    }
    ok(spec.constraint(name!("負荷の上限"), machine_load.le(CAPACITY)));
    ok(spec.objective_term(name!("相性の費用"), 1.0, machine_pairs.sum_all_keys()));
    ok(spec.objective_term(name!("稼働の費用"), OPEN_WEIGHT, open.to_real()));
    if shape == Shape::ShadowedConstraint {
        ok(spec.constraint(
            name!("大きな負荷の上限"),
            machine_load.le(SHADOWED_CAPACITY),
        ));
    }
    if shape == Shape::IdleDeclarations {
        ok(spec.constraint(name!("稼働の上限"), open.le(MACHINES as i64)));
        ok(spec.objective_term(name!("予備の費用"), 1.0, literal::<Scalar, f64>(0.0)));
    }
    ok(spec.declare_move(name!("付け替え"), [Writes::all(&part)]));
    ok(spec.declare_move(name!("入れ替え"), [Writes::all(&part)]));
    Model {
        spec: ok(spec.finish()),
        part,
        machine_load,
        home,
    }
}

pub fn assignment(model: &Model, machine_of: [usize; JOBS]) -> Assignment {
    let mut assignment = Assignment::new(&model.spec);
    ok(assignment.set(&model.part, machine_of.map(Key::new).to_vec()));
    assignment
}

/// 実行可能な全ての割当 (3^7 通りから) の、仕様の目的関数値の最小。求解を通さない。
pub fn brute_force_optimum(model: &Model) -> f64 {
    brute_force_best(model).1
}

/// 実行可能な全ての割当から、仕様の目的関数値が最小のもの (同じなら最初のもの) と、その値。
pub fn brute_force_best(model: &Model) -> ([usize; JOBS], f64) {
    let mut best = ([0; JOBS], f64::INFINITY);
    for machine_of in all_machine_ofs() {
        let evaluation = ok(evaluate(&model.spec, &assignment(model, machine_of)));
        if evaluation.is_feasible() && evaluation.objective() < best.1 {
            best = (machine_of, evaluation.objective());
        }
    }
    best
}

/// 割当を、仕様で評価した目的関数値。
#[track_caller]
pub fn spec_objective(model: &Model, machine_of: [usize; JOBS]) -> f64 {
    ok(evaluate(&model.spec, &assignment(model, machine_of))).objective()
}

/// 作業ごとの機械の番号を、`3^7` 通りの全てについて順に返す。
pub fn all_machine_ofs() -> impl Iterator<Item = [usize; JOBS]> {
    (0..MACHINES.pow(JOBS as u32)).map(|code| {
        let mut machine_of = [0; JOBS];
        let mut rest = code;
        for machine in &mut machine_of {
            *machine = rest % MACHINES;
            rest /= MACHINES;
        }
        machine_of
    })
}

/// 機械ごとの負荷を、仕様を通さずに数える。
pub fn loads(machine_of: [usize; JOBS]) -> [i64; MACHINES] {
    let mut loads = [0; MACHINES];
    for (job, &machine) in machine_of.iter().enumerate() {
        loads[machine] += LOAD[job];
    }
    loads
}
