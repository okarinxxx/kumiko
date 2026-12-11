//! 網羅の合格の判定が人へ出す文と数。
//!
//! 決めた順に状態を返す評価器で乱歩し、表の数を手で数えられるようにする。合格の数、
//! 足りない所の文、要求に照らした表を、全文で確かめる。

mod solve_model;

use std::num::NonZeroU64;

use kumiko::check::{Coverage, EmptyReason, Exclusion, Requirement, Walk, Walked};
use kumiko::name;
use kumiko::search::{Evaluator, MoveKind, Rng, Trial};
use kumiko::spec::{Assignment, AssignmentError, Key, evaluate};
use solve_model::{
    JOBS, Model, RELOCATE, START, SWAP, assignment, model, model_with_idle_declarations, ok,
};

/// 負荷は 17・0・0 で、負荷の上限を破る。稼働する機械は 1 台。
const OVERLOADED: [usize; JOBS] = [0; JOBS];

const IDLE_CONSTRAINT_REASON: &str = "機械は 3 台で、稼働する機械の数が 3 を越える割当が無い";
const IDLE_TERM_REASON: &str = "式が定数 0 である";

/// 決めた順に、手の種類と、手を当てた後の割当を返す評価器。目的関数値は仕様で評価する。
struct Scripted<'a> {
    model: &'a Model,
    script: Vec<(MoveKind, [usize; JOBS])>,
    next: usize,
    current: [usize; JOBS],
    saved: [usize; JOBS],
}

impl Scripted<'_> {
    fn objective(&self) -> Option<f64> {
        let evaluation = ok(evaluate(
            &self.model.spec,
            &assignment(self.model, self.current),
        ));
        evaluation.is_feasible().then(|| evaluation.objective())
    }
}

impl Evaluator for Scripted<'_> {
    fn try_move(&mut self, _rng: &mut Rng) -> Trial {
        let (kind, machine_of) = self.script[self.next];
        self.next += 1;
        self.saved = self.current;
        self.current = machine_of;
        Trial {
            kind,
            objective: self.objective(),
        }
    }

    fn commit(&mut self) {}

    fn rollback(&mut self) {
        self.current = self.saved;
    }

    fn full_evaluate(&mut self) -> Option<f64> {
        self.objective()
    }

    fn write_assignment(&self, into: &mut Assignment) -> Result<(), AssignmentError> {
        into.set(&self.model.part, self.current.map(Key::new).to_vec())
    }
}

fn walk_script(model: &Model, script: &[(&str, [usize; JOBS])]) -> Walked {
    let script: Vec<(MoveKind, [usize; JOBS])> = script
        .iter()
        .map(|&(kind, machine_of)| (ok(MoveKind::named(&model.spec, kind)), machine_of))
        .collect();
    let trials = script.len() as u64;
    let mut evaluator = Scripted {
        model,
        script,
        next: 0,
        current: START,
        saved: START,
    };
    Walk::new(7, trials)
        .run(&model.spec, &mut evaluator)
        .unwrap_or_else(|finding| panic!("仕様で評価する評価器は、照合と一致するはず:\n{finding}"))
}

/// 7 試行。実行可能 5 (付け替え 3・入れ替え 2)、負荷の上限だけが破れた状態 2 (付け替え 1・入れ替え 1)。
///
/// 表は次のとおり。負荷の上限: 違反 2・単独の違反 2・成立 5。稼働の上限: 違反 0・単独の違反 0・成立 7。
/// 相性の費用と稼働の費用: 0 が 0・0 以外が 5。予備の費用: 0 が 5・0 以外が 0。
/// 付け替え: 引いた 4・実行可能 3。入れ替え: 引いた 3・実行可能 2。
fn walk_idle_model_seven_trials(model: &Model) -> Walked {
    walk_script(
        model,
        &[
            (RELOCATE, START),
            (RELOCATE, START),
            (SWAP, START),
            (SWAP, OVERLOADED),
            (RELOCATE, OVERLOADED),
            (RELOCATE, START),
            (SWAP, START),
        ],
    )
}

fn idle_exclusions() -> [Exclusion; 2] {
    [
        Exclusion::never_violated(name!("稼働の上限"), IDLE_CONSTRAINT_REASON).expect("理由がある"),
        Exclusion::always_zero(name!("予備の費用"), IDLE_TERM_REASON).expect("理由がある"),
    ]
}

fn idle_requirement(minimum: u64) -> Requirement {
    let [constraint, term] = idle_exclusions();
    Requirement::new()
        .with_minimum(NonZeroU64::new(minimum).expect("0 でない"))
        .exclude(constraint)
        .exclude(term)
}

/// 理由が空の除外を断る文は、何を書けばよいかを言う。
#[test]
fn an_empty_reason_is_refused_with_a_sentence_that_says_what_to_write() {
    let refused = Exclusion::never_held(name!("負荷の上限"), " ").expect_err("理由が空白だけ");
    assert_eq!(refused, EmptyReason);
    assert_eq!(
        refused.to_string(),
        "除外の理由が空です。届かない理由を、仕様かデータの作り方から言える文で書いてください。"
    );
}

/// 既定の要求は、`new` と同じで、最小の回数 10、除外は無い。
#[test]
fn the_default_requirement_is_the_new_one_with_minimum_ten_and_no_exclusions() {
    let requirement = Requirement::default();
    assert_eq!(requirement, Requirement::new());
    assert_eq!(requirement.minimum(), 10, "既定の最小の回数は 10");
    assert!(
        requirement.exclusions().is_empty(),
        "既定の要求に除外は無い"
    );
}

/// 数がちょうど最小の回数のマスは、足りている。合格の数は、試行・最小の回数・要求したマス・除外したマスの数を返す。
#[test]
fn a_cell_counted_exactly_the_minimum_passes_and_the_pass_reports_its_counts() {
    let model = model_with_idle_declarations();
    let walked = walk_idle_model_seven_trials(&model);
    let requirement = idle_requirement(2);
    assert_eq!(
        requirement.exclusions(),
        idle_exclusions(),
        "除外は宣言した順に残る"
    );
    let pass = requirement
        .judged(&walked.coverage)
        .unwrap_or_else(|shortfalls| {
            panic!("数が 2 のマスは、最小の回数 2 を満たすはず:\n{shortfalls}")
        });
    assert_eq!(pass.states(), 7, "試行の数");
    assert_eq!(pass.minimum(), 2, "要求した最小の回数");
    // 負荷の上限 3 + 稼働の上限の成立 1 + 目的の項 2 + 手 2 つ × 2。稼働の上限の違反と単独の違反、予備の費用は入らない。
    assert_eq!(pass.cells(), 10, "最小の回数を要求したマスの数");
    assert_eq!(pass.exclusions(), 2, "除外したマスの数");
}

/// 合格した表には、除外の印だけが付き、不足の印は付かない。数がちょうど最小の回数のマスにも付かない。
#[test]
fn a_passing_table_marks_only_the_excluded_cells() {
    let model = model_with_idle_declarations();
    let walked = walk_idle_model_seven_trials(&model);
    let table = idle_requirement(2).table(&walked.coverage).to_string();
    let expected = [
        "網羅の表 (試行 7、最小の回数 2)",
        "制約 (2):",
        "  名前        違反  単独の違反  成立",
        "  負荷の上限     2           2     5",
        "  稼働の上限     0           0     7  除外 (違反)",
        "目的の項 (3。実行可能な状態だけを数える):",
        "  名前        0  0 以外",
        "  相性の費用  0       5",
        "  稼働の費用  0       5",
        "  予備の費用  5       0  除外 (0 以外)",
        "手 (2):",
        "  名前      引いた  実行可能",
        "  付け替え       4         3",
        "  入れ替え       3         2",
        "除外 (2):",
        format!("  制約 \"稼働の上限\" の 違反 (数 0): {IDLE_CONSTRAINT_REASON}").as_str(),
        format!("  目的の項 \"予備の費用\" の 0 以外 (数 0): {IDLE_TERM_REASON}").as_str(),
        "",
    ]
    .join("\n");
    assert_eq!(table, expected, "合格した表の全文");
}

/// 最小の回数に届かないマスは、数と最小の回数と、同じ行の別の列の数を添えて名指しする。引いた数には添えない。
#[test]
fn cells_below_the_minimum_are_named_with_their_count_and_the_column_beside() {
    let model = model_with_idle_declarations();
    let walked = walk_idle_model_seven_trials(&model);
    let shortfalls = idle_requirement(4)
        .judge(&walked.coverage)
        .expect_err("最小の回数 4 に足りないマスがある");
    assert_eq!(shortfalls.states(), 7, "試行の数");
    assert_eq!(shortfalls.minimum(), 4, "要求した最小の回数");
    assert_eq!(
        shortfalls.to_string(),
        [
            "網羅が足りません (5 件。試行 7、最小の回数 4)。",
            "- 制約 \"負荷の上限\" の 違反 は 2 回で、最小の回数 4 に足りない (成立 5)。",
            "- 制約 \"負荷の上限\" の 単独の違反 は 2 回で、最小の回数 4 に足りない (違反 2)。",
            "- 手 \"付け替え\" の 実行可能 は 3 回で、最小の回数 4 に足りない (引いた 4)。",
            "- 手 \"入れ替え\" の 引いた は 3 回で、最小の回数 4 に足りない。",
            "- 手 \"入れ替え\" の 実行可能 は 2 回で、最小の回数 4 に足りない (引いた 3)。",
        ]
        .join("\n"),
        "足りない所の全文"
    );
}

/// 実行可能な状態が一度も無い乱歩では、一度も成立しない制約、一度も実行可能にならない手、一度も引かれない手を、
/// それぞれの文で名指しする。仕様に無い名前の除外も名指しする。
#[test]
fn a_walk_that_never_reaches_a_feasible_state_names_each_missing_cell_in_its_own_sentence() {
    let model = model_with_idle_declarations();
    let walked = walk_script(
        &model,
        &[
            (RELOCATE, OVERLOADED),
            (RELOCATE, OVERLOADED),
            (RELOCATE, OVERLOADED),
        ],
    );
    let shortfalls = Requirement::new()
        .with_minimum(NonZeroU64::new(3).expect("0 でない"))
        .exclude(Exclusion::always_zero(name!("無い項"), "理由").expect("理由がある"))
        .judge(&walked.coverage)
        .expect_err("実行可能な状態が無い");
    assert_eq!(shortfalls.states(), 3, "試行の数");
    assert_eq!(shortfalls.minimum(), 3, "要求した最小の回数");
    assert_eq!(
        shortfalls.to_string(),
        [
            "網羅が足りません (8 件。試行 3、最小の回数 3)。",
            "- 制約 \"負荷の上限\" は 3 試行で一度も成立しなかった (違反 3)。",
            "- 制約 \"稼働の上限\" は 3 試行で一度も破れなかった (成立 3)。",
            "- 目的の項 \"相性の費用\" は、実行可能な状態で一度も 0 以外にならなかった (0 だった状態 0)。",
            "- 目的の項 \"稼働の費用\" は、実行可能な状態で一度も 0 以外にならなかった (0 だった状態 0)。",
            "- 目的の項 \"予備の費用\" は、実行可能な状態で一度も 0 以外にならなかった (0 だった状態 0)。",
            "- 手 \"付け替え\" は 3 回引かれたが、一度も実行可能にならなかった。",
            "- 手 \"入れ替え\" は 3 試行で一度も引かれなかった。",
            "- 除外の名前が仕様に無い。目的の項 \"無い項\" の 0 以外 を除外しているが、その名前の目的の項は仕様に宣言されていない (理由: 理由)。",
        ]
        .join("\n"),
        "足りない所の全文"
    );
}

/// 表は、仕様に無い名前の除外を、数の代わりに「仕様に無い名前」と書く。一度も引かれない手の実行可能には、不足の印を付けない。
#[test]
fn the_table_says_when_an_excluded_name_is_not_in_the_spec() {
    let model = model();
    let coverage = Coverage::new(&model.spec);
    let table = Requirement::new()
        .exclude(Exclusion::never_feasible(name!("無い手"), "理由").expect("理由がある"))
        .table(&coverage)
        .to_string();
    let expected = [
        "網羅の表 (試行 0、最小の回数 10)",
        "制約 (1):",
        "  名前        違反  単独の違反  成立",
        "  負荷の上限     0           0     0  不足 (違反)、不足 (成立)",
        "目的の項 (2。実行可能な状態だけを数える):",
        "  名前        0  0 以外",
        "  相性の費用  0       0  不足 (0 以外)",
        "  稼働の費用  0       0  不足 (0 以外)",
        "手 (2):",
        "  名前      引いた  実行可能",
        "  付け替え       0         0  不足 (引いた)",
        "  入れ替え       0         0  不足 (引いた)",
        "除外 (1):",
        "  手 \"無い手\" の 実行可能 (数 仕様に無い名前): 理由",
        "",
    ]
    .join("\n");
    assert_eq!(table, expected, "表の全文");
}
