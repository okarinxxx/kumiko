//! 既定の求解 (基盤あり) の検査。
//!
//! - 6 構成で「完了」で終わり、関門の最良解があり、焼きなましが出した最後の主張 (評価器の一からの値) が
//!   仕様の値とビット列で一致し、試行・実行可能・受理の数が素の駆動と同じである。
//! - 関門の最良解から、量・制約ごとの違反・目的の項ごとの値が、仕様の口で読める。
//!
//! 時間がかかるので、Debug では小さい構成だけを 150 段で、Release では 6 構成を 30,000 段 (読めることの検査は 3,000 段) で走らせる
//! (計測の段の数 30,000〜120,000 で、同じ数になることは、`np-bench measure` の表が見せる)。
#![forbid(unsafe_code)]

use std::cell::RefCell;

use kumiko::search::{Evaluator, Rng, Trial};
use kumiko::spec::{Assignment, AssignmentError};
use nested_partition::NestedPartition;
use nested_partition::instance::Instance;
use nested_partition::model::{self, Model};
use np_bench::{Setting, bare, foundation, load_instance};

const SEED: u64 = 1;
/// Debug で回す段の数。
const DEBUG_STAGES: u64 = 150;
/// Release で回す段の数 (計測の段の数は 30,000〜120,000。短くても、温度は同じ式で最後まで下がる)。
const CHECK_STAGES: u64 = 30_000;
/// ずれを戻す直前の差分の値と一からの値の相対差の、許す最大 (Release)。照合の許容差 (相対 1e-9) の 10 分の 1。
const MAX_DRIFT: f64 = 1e-10;
/// 読めることの検査で回す段の数 (Release)。
const READ_STAGES: u64 = 3_000;

struct Case {
    name: &'static str,
    small: bool,
}

const CASES: [Case; 6] = [
    Case {
        name: "small_100_10",
        small: true,
    },
    Case {
        name: "small_270_36",
        small: true,
    },
    Case {
        name: "medium_100_10",
        small: false,
    },
    Case {
        name: "medium_270_36",
        small: false,
    },
    Case {
        name: "large_100_10",
        small: false,
    },
    Case {
        name: "large_270_36",
        small: false,
    },
];

/// Debug では、小さい構成だけを走らせる。
fn skipped(case: &Case) -> bool {
    let skip = cfg!(debug_assertions) && !case.small;
    if skip {
        eprintln!("{}: Debug では走らせない (Release で走らせる)", case.name);
    }
    skip
}

fn build(name: &str) -> (Instance, Model, NestedPartition) {
    let path = nested_partition::instance::data_path(&format!("instances/{name}.txt"));
    let instance = load_instance(&path).unwrap_or_else(|e| panic!("{e}"));
    let model = model::build(&instance).unwrap_or_else(|e| panic!("仕様を確定できません: {e:?}"));
    let evaluator = NestedPartition::new(&model, &instance).unwrap_or_else(|e| panic!("{e}"));
    (instance, model, evaluator)
}

/// 焼きなましが関門へ出す写しの前に、一からの評価の直後で `write_assignment` が呼ばれる回数。
/// Debug では、照合 (`after_full_evaluate`) が決定変数を 1 回写す。
const WRITES_BEFORE_CLAIM: u32 = if cfg!(debug_assertions) { 1 } else { 0 };

/// 一からの評価の値と、その直後に `write_assignment` が呼ばれた回数。
struct UnclaimedFull {
    value: Option<f64>,
    writes: u32,
}

/// 評価器を包み、関門へ出した主張 (出す直前の一からの値) を記録する。評価器の口は何も変えない。
struct Recording {
    inner: NestedPartition,
    /// 一からの評価の値で、まだ主張にしていないもの。一からの評価の直後に、照合の写しが
    /// `WRITES_BEFORE_CLAIM` 回あった後の写しだけが、関門へ出す写しである。
    /// 関門へ出さない一からの評価 (空振り・周期) の値は、次の `try_move` で捨てる。
    unclaimed_full: RefCell<Option<UnclaimedFull>>,
    claims: RefCell<Vec<Option<f64>>>,
}

impl Evaluator for Recording {
    fn try_move(&mut self, rng: &mut Rng) -> Trial {
        *self.unclaimed_full.borrow_mut() = None;
        self.inner.try_move(rng)
    }

    fn commit(&mut self) {
        self.inner.commit();
    }

    fn rollback(&mut self) {
        self.inner.rollback();
    }

    fn full_evaluate(&mut self) -> Option<f64> {
        let value = self.inner.full_evaluate();
        *self.unclaimed_full.borrow_mut() = Some(UnclaimedFull { value, writes: 0 });
        value
    }

    /// 焼きなましが関門へ出すときの写しは、一からの評価の直後にある。その値が主張になる。
    fn write_assignment(&self, into: &mut Assignment) -> Result<(), AssignmentError> {
        let mut unclaimed = self.unclaimed_full.borrow_mut();
        if let Some(full) = unclaimed.as_mut() {
            if full.writes == WRITES_BEFORE_CLAIM {
                self.claims.borrow_mut().push(full.value);
                *unclaimed = None;
            } else {
                full.writes += 1;
            }
        }
        drop(unclaimed);
        self.inner.write_assignment(into)
    }
}

fn check_foundation(case: &Case) {
    if skipped(case) {
        return;
    }
    let stages = if cfg!(debug_assertions) {
        DEBUG_STAGES
    } else {
        CHECK_STAGES
    };
    let setting = Setting::new(stages, SEED);
    let name = case.name;

    let (instance, model, inner) = build(name);
    let mut recording = Recording {
        inner,
        unclaimed_full: RefCell::new(None),
        claims: RefCell::new(Vec::new()),
    };
    let outcome = foundation::run(&model.spec, &mut recording, instance.unit, &setting);
    let run = foundation::Run::of(&outcome)
        .unwrap_or_else(|why| panic!("{name}: 既定の求解が「完了」で終わりませんでした。\n{why}"));

    // 関門の最良解がある。通らなかった候補は無い。
    let best = outcome.best().expect("関門を通った解がある");
    assert!(
        best.evaluation().is_feasible(),
        "{name}: 関門の最良解が仕様で実行不能です"
    );
    assert_eq!(
        outcome.gate().not_passed(),
        0,
        "{name}: 関門が通さなかった候補があります。\n{}",
        outcome.gate()
    );
    assert_eq!(run.stages, stages, "{name}: 回した段の数");
    eprintln!(
        "{name}: 段 {stages}、試行 {}、実行可能 {}、受理 {}",
        run.trials, run.feasible, run.accepted
    );
    // ずれを戻す直前の、差分の値と一からの値の相対差の最大。照合の許容差 (相対 1e-9) に 1 桁の余裕がある。
    // Debug は段が短く、照合も回るので、Release だけで見る。
    let max_drift = outcome.report().report.stats.max_drift;
    eprintln!("{name}: 差分の値と一からの値の相対差の最大 {max_drift:e}");
    if !cfg!(debug_assertions) {
        assert!(
            max_drift <= MAX_DRIFT,
            "{name}: 相対差の最大 {max_drift:e} が {MAX_DRIFT:e} を越えました (照合の許容差は相対 1e-9)"
        );
    }

    // 焼きなましが出した主張 (評価器の一からの値) の中の最良が、仕様の値とビット列で一致する。
    let claims: Vec<f64> = recording
        .claims
        .borrow()
        .iter()
        .map(|claim| claim.expect("関門へ出す前に、一からの評価が実行可能と返している"))
        .collect();
    assert_eq!(
        claims.len() as u64,
        run.gate_submitted,
        "{name}: 主張の数と、関門へ出した回数"
    );
    let best_claim = claims
        .iter()
        .copied()
        .min_by(f64::total_cmp)
        .expect("初期解の主張がある");
    assert_eq!(
        best_claim.to_bits(),
        best.objective().to_bits(),
        "{name}: 最良の主張 {best_claim:?} (評価器の一からの値) と、仕様の値 {:?} がビット列で違います",
        best.objective()
    );

    // 素の駆動と、同じ種・同じ段の数で、同じ試行・実行可能・受理の数になる。
    let (_, _, mut bare_evaluator) = build(name);
    let plain = bare::run::<false>(&mut bare_evaluator, instance.unit, &setting, 0);
    assert_eq!(
        (plain.trials, plain.feasible, plain.accepted),
        (run.trials, run.feasible, run.accepted),
        "{name}: 試行・実行可能・受理の数が、素の駆動 (左) と既定の求解 (右) で違います"
    );
}

/// 関門の最良解から、量・制約ごとの違反・目的の項ごとの値を、仕様の口で読む。
fn check_readable(case: &Case) {
    if skipped(case) {
        return;
    }
    let stages = if cfg!(debug_assertions) {
        DEBUG_STAGES
    } else {
        READ_STAGES
    };
    let name = case.name;
    let (instance, model, mut evaluator) = build(name);
    let outcome = foundation::run(
        &model.spec,
        &mut evaluator,
        instance.unit,
        &Setting::new(stages, SEED),
    );
    foundation::Run::of(&outcome)
        .unwrap_or_else(|why| panic!("{name}: 既定の求解が「完了」で終わりませんでした。\n{why}"));
    let best = outcome.best().expect("関門を通った解がある");
    let evaluation = best.evaluation();

    // 量: どの製品も、ちょうど 1 つの VP に入っている。
    let counts = evaluation
        .get(&model.vp_product_count)
        .unwrap_or_else(|e| panic!("{name}: 量 vp_product_count を読めません: {e}"));
    assert_eq!(
        counts.iter().sum::<i64>(),
        instance.products as i64,
        "{name}: VP ごとの製品数の合計が、製品の数と違います"
    );
    assert!(
        counts.iter().all(|&count| count >= 0),
        "{name}: 負の製品数があります"
    );

    // 制約: どの制約にも違反が無い。制約ごとに数を読める。
    assert!(
        evaluation.violations().is_empty(),
        "{name}: 関門の最良解に違反があります: {:?}",
        evaluation.violations().iter().take(5).collect::<Vec<_>>()
    );
    let spec = &model.spec;
    assert_eq!(spec.constraints().len(), 21);
    for constraint in spec.constraints() {
        let violated = evaluation
            .violations()
            .iter()
            .filter(|violation| violation.constraint == constraint.name)
            .count();
        assert_eq!(violated, 0, "{name}: 制約 {} の違反の数", constraint.name);
    }

    // 目的の項: 宣言の名前と重みで、値を読める。重みを掛けて宣言の順に足すと、目的関数値になる。
    let terms = evaluation.terms();
    let declared: Vec<(&str, f64)> = spec
        .objective_terms()
        .iter()
        .map(|term| (term.name.as_str(), term.weight))
        .collect();
    let read: Vec<(&str, f64)> = terms
        .iter()
        .map(|term| (term.name.as_str(), term.weight))
        .collect();
    assert_eq!(read, declared, "{name}: 目的の項の名前と重み");
    assert_eq!(
        read.iter().map(|term| term.0).collect::<Vec<_>>(),
        ["volume", "setup", "surplus", "length_shortage"]
    );
    let sum = terms
        .iter()
        .fold(0.0, |sum, term| sum + term.weight * term.value);
    assert_eq!(
        sum.to_bits(),
        best.objective().to_bits(),
        "{name}: 項の和 {sum:?} と目的関数値 {:?}",
        best.objective()
    );

    // 関門の最良解は、割当そのものからも同じ値を読み返せる。
    let again = kumiko::spec::evaluate(&model.spec, best.assignment()).expect("評価できる");
    assert_eq!(again.objective().to_bits(), best.objective().to_bits());
}

macro_rules! cases {
    ($($test:ident => $index:expr),+ $(,)?) => {$(
        mod $test {
            use super::*;

            #[test]
            fn the_default_solve_completes_and_its_claim_matches_the_spec() {
                check_foundation(&CASES[$index]);
            }

            #[test]
            fn the_best_solution_reads_back_through_the_spec() {
                check_readable(&CASES[$index]);
            }
        }
    )+};
}

cases!(
    small_100_10 => 0,
    small_270_36 => 1,
    medium_100_10 => 2,
    medium_270_36 => 3,
    large_100_10 => 4,
    large_270_36 => 5,
);
