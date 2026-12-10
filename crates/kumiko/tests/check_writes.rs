//! 照合は、手が書いた決定変数を、手の種類の宣言と照らす。確定の写しと比べて表が変わった決定変数が、
//! 宣言に入っていること。`movable` のある宣言では、ブロックが変わった要素の `movable` が、
//! 手を当てる前の状態で真であること。

use std::cell::Cell;

use kumiko::check::{Call, Cause, Check, Detail, Reason};
use kumiko::name;
use kumiko::search::{Evaluator, MoveKind, Rng, Trial};
use kumiko::solve::Tolerance;
use kumiko::spec::{
    Assignment, AssignmentError, Key, Partition, Scalar, Spec, SpecBuilder, Writes, literal,
};

struct Thing;
struct Bin;
struct Shade;

const THINGS: usize = 4;
const MOVE: &str = "動かす";
const PAINT: &str = "塗る";

/// 物 4 つを箱 2 つへ分ける「配置」と、色 2 つへ分ける「色」。手は 2 つある。
///
/// - 「動かす」は、配置だけを書く。動かせるのは、今、箱 0 にある物だけである (`左にある`)。
/// - 「塗る」は、色だけを書く。
fn model() -> (Spec, Partition<Bin, Thing>, Partition<Shade, Thing>) {
    let mut spec = SpecBuilder::new();
    spec.key_space::<Thing>(name!("物"), THINGS).expect("宣言");
    spec.key_space::<Bin>(name!("箱"), 2).expect("宣言");
    spec.key_space::<Shade>(name!("色の種類"), 2).expect("宣言");
    let place = spec.partition::<Bin, Thing>(name!("配置")).expect("宣言");
    let color = spec.partition::<Shade, Thing>(name!("色")).expect("宣言");
    let home = spec
        .define(name!("所属"), place.reverse_map())
        .expect("宣言");
    let on_left = spec
        .define(name!("左にある"), home.eq(Key::<Bin>::new(0)))
        .expect("宣言");
    spec.objective_term(name!("固定の費用"), 10.0, literal::<Scalar, f64>(1.0))
        .expect("宣言");
    spec.declare_move(name!("動かす"), [Writes::only(&place, &on_left)])
        .expect("宣言");
    spec.declare_move(name!("塗る"), [Writes::all(&color)])
        .expect("宣言");
    (spec.finish().expect("確定"), place, color)
}

#[derive(Clone, Copy)]
enum Edit {
    /// 配置の要素を、箱へ移す。
    Place(usize, usize),
    /// 色の要素を、色へ移す。
    Paint(usize, usize),
}

/// 台本どおりの手を当てる評価器。手の種類は、台本の側が選ぶ (宣言と食い違えられる)。
/// 目的関数値は、いつも仕様と同じ 10 である。
struct Scripted {
    place: Partition<Bin, Thing>,
    color: Partition<Shade, Thing>,
    place_of: [usize; THINGS],
    color_of: [usize; THINGS],
    saved: ([usize; THINGS], [usize; THINGS]),
    kinds: [MoveKind; 2],
    /// 真なら、色の表を写さない。
    hides_color: Cell<bool>,
}

impl Scripted {
    fn new(spec: &Spec, place: Partition<Bin, Thing>, color: Partition<Shade, Thing>) -> Self {
        Self {
            place,
            color,
            place_of: [0, 1, 0, 1],
            color_of: [0, 0, 0, 0],
            saved: ([0; THINGS], [0; THINGS]),
            kinds: [
                MoveKind::named(spec, MOVE).expect("宣言した手"),
                MoveKind::named(spec, PAINT).expect("宣言した手"),
            ],
            hides_color: Cell::new(false),
        }
    }

    /// `edits` を全て当てて、手の種類 `kind` (0 は「動かす」、1 は「塗る」) の試行を返す。
    fn apply(&mut self, kind: usize, edits: &[Edit]) -> Trial {
        self.saved = (self.place_of, self.color_of);
        for edit in edits {
            match *edit {
                Edit::Place(element, block) => self.place_of[element] = block,
                Edit::Paint(element, shade) => self.color_of[element] = shade,
            }
        }
        Trial {
            kind: self.kinds[kind],
            objective: Some(10.0),
        }
    }
}

impl Evaluator for Scripted {
    fn try_move(&mut self, _rng: &mut Rng) -> Trial {
        unreachable!("台本の `apply` で手を当てる")
    }

    fn commit(&mut self) {}

    fn rollback(&mut self) {
        (self.place_of, self.color_of) = self.saved;
    }

    fn full_evaluate(&mut self) -> Option<f64> {
        Some(10.0)
    }

    fn write_assignment(&self, into: &mut Assignment) -> Result<(), AssignmentError> {
        into.set(&self.place, self.place_of.map(Key::new).to_vec())?;
        if self.hides_color.get() {
            return Ok(());
        }
        into.set(&self.color, self.color_of.map(Key::new).to_vec())
    }
}

fn start() -> (Spec, Scripted) {
    let (spec, place, color) = model();
    let evaluator = Scripted::new(&spec, place, color);
    (spec, evaluator)
}

fn check<'a>(spec: &'a Spec, evaluator: &Scripted) -> Check<'a> {
    Check::new(spec, evaluator, Tolerance::default()).expect("初期解は写せる")
}

#[test]
fn a_move_that_writes_only_what_it_declares_matches() {
    let (spec, mut evaluator) = start();
    let mut check = check(&spec, &evaluator);

    // 「動かす」は、今、箱 0 にある物 (0 と 2) を動かせる。
    let trial = evaluator.apply(0, &[Edit::Place(0, 1), Edit::Place(2, 1)]);
    check.after_try_move(&evaluator, trial).expect("一致");
    evaluator.commit();
    check.after_commit(&evaluator).expect("一致");

    // 「塗る」は、色を書く。
    let trial = evaluator.apply(1, &[Edit::Paint(1, 1), Edit::Paint(3, 1)]);
    check.after_try_move(&evaluator, trial).expect("一致");
    evaluator.rollback();
    check.after_rollback(&evaluator).expect("一致");

    // 何も変えない手も、一致する。
    let trial = evaluator.apply(0, &[]);
    check.after_try_move(&evaluator, trial).expect("一致");
    assert_eq!(check.trials(), 3);
}

#[test]
fn a_move_that_writes_an_undeclared_decision_is_named_with_its_elements() {
    let (spec, mut evaluator) = start();
    let mut check = check(&spec, &evaluator);

    // 「動かす」は色を書くと宣言していない。
    let trial = evaluator.apply(0, &[Edit::Paint(2, 1), Edit::Paint(3, 1)]);
    let finding = check
        .after_try_move(&evaluator, trial)
        .expect_err("宣言に無い決定変数を書いた");
    assert_eq!((finding.site.trial, finding.site.after), (1, Call::TryMove));
    assert_eq!(
        finding.site.move_name.as_ref().map(|name| name.as_str()),
        Some(MOVE)
    );
    let Detail::Mismatch(Cause::UndeclaredWrite { decision, changes }) = &finding.detail else {
        panic!("{finding}");
    };
    assert_eq!(decision.as_str(), "色");
    assert_eq!(changes.total, 2);
    assert_eq!(
        changes
            .shown
            .iter()
            .map(|c| (c.element, c.from, c.to))
            .collect::<Vec<_>>(),
        [(2, 0, 1), (3, 0, 1)]
    );
    let text = finding.to_string();
    for expected in [
        "試行 1、手 \"動かす\"、手を当てた後",
        "手の宣言に無い決定変数 \"色\" の表が、手を当てて変わりました (2 要素):",
        "要素 2 (ブロック 0 → 1)、要素 3 (ブロック 0 → 1)。",
    ] {
        assert!(text.contains(expected), "{expected:?} が無い:\n{text}");
    }
}

#[test]
fn a_move_that_moves_an_element_that_is_not_movable_is_named_with_the_decision_and_element() {
    let (spec, mut evaluator) = start();
    let mut check = check(&spec, &evaluator);

    // 物 1 は箱 1 にある (`左にある` が偽)。物 2 は箱 0 にあるので動かせる。
    let trial = evaluator.apply(0, &[Edit::Place(1, 0), Edit::Place(2, 1)]);
    let finding = check
        .after_try_move(&evaluator, trial)
        .expect_err("動かせない要素を動かした");
    let Detail::Mismatch(Cause::NotMovable { decision, changes }) = &finding.detail else {
        panic!("{finding}");
    };
    assert_eq!(decision.as_str(), "配置");
    assert_eq!(
        changes
            .shown
            .iter()
            .map(|c| (c.element, c.from, c.to))
            .collect::<Vec<_>>(),
        [(1, 1, 0)],
        "動かせる物 2 は挙げない"
    );
    let text = finding.to_string();
    assert!(
        text.contains(
            "決定変数 \"配置\" のブロックが変わりました (1 要素): 要素 1 (ブロック 1 → 0)。"
        ),
        "{text}"
    );
}

/// `movable` は、手を当てる前の状態で見る。手を当てて動かせなくなった要素を動かしても、
/// その手は誤りではない。確定した後の状態では、動かせない。
#[test]
fn movable_is_read_before_the_move_is_applied() {
    let (spec, mut evaluator) = start();
    let mut check = check(&spec, &evaluator);

    // 物 0 は箱 0 にある。箱 1 へ移すと `左にある` は偽になるが、手を当てる前は真だった。
    let trial = evaluator.apply(0, &[Edit::Place(0, 1)]);
    check
        .after_try_move(&evaluator, trial)
        .expect("当てる前に動かせたので、誤りではない");
    evaluator.commit();
    check.after_commit(&evaluator).expect("一致");

    // 確定した後は、物 0 は箱 1 にあって、動かせない。
    let trial = evaluator.apply(0, &[Edit::Place(0, 0)]);
    let finding = check
        .after_try_move(&evaluator, trial)
        .expect_err("確定した後の状態で、動かせない");
    let Detail::Mismatch(Cause::NotMovable { changes, .. }) = &finding.detail else {
        panic!("{finding}");
    };
    assert_eq!(changes.shown.len(), 1);
    assert_eq!(changes.shown[0].element, 0);
    assert_eq!(finding.site.trial, 2);
    let previous = finding.site.previous.as_ref().expect("直前の試行");
    assert_eq!((previous.trial, previous.move_name.as_str()), (1, MOVE));
}

/// 確定か取り消しの後だけ決定変数を 1 つ写さない評価器は、その口で不明になる。比べられなかった表を、
/// 一致とは数えず、次の試行まで遅らせない。
#[test]
fn a_decision_that_is_not_written_after_commit_or_rollback_is_unknown_in_that_call() {
    for (call, commits) in [(Call::Commit, true), (Call::Rollback, false)] {
        let (spec, mut evaluator) = start();
        let mut check = check(&spec, &evaluator);
        let trial = evaluator.apply(0, &[Edit::Place(0, 1)]);
        check.after_try_move(&evaluator, trial).expect("一致");
        evaluator.hides_color.set(true);
        let finding = if commits {
            evaluator.commit();
            check.after_commit(&evaluator)
        } else {
            evaluator.rollback();
            check.after_rollback(&evaluator)
        }
        .expect_err("写されなかった表は、確かめられない");
        assert!(finding.is_unknown(), "{finding}");
        assert_eq!((finding.site.trial, finding.site.after), (1, call));
        let Detail::Unknown(Reason::NotWritten { decision }) = &finding.detail else {
            panic!("{finding}");
        };
        assert_eq!(decision.as_str(), "色");
        assert_eq!(check.matched_trials(), 0, "{call:?}: 一致と数えない");
        assert!(finding.to_string().contains("\"色\""), "{finding}");
    }
}

/// 一からの評価の後も同じ。写さなかった決定変数は、その口で不明になる。
#[test]
fn a_decision_that_is_not_written_after_a_full_evaluation_is_unknown_in_that_call() {
    let (spec, mut evaluator) = start();
    let mut check = check(&spec, &evaluator);
    evaluator.hides_color.set(true);
    let returned = evaluator.full_evaluate();
    let finding = check
        .after_full_evaluate(&evaluator, returned)
        .expect_err("写されなかった表は、確かめられない");
    assert_eq!(finding.site.after, Call::FullEvaluate);
    assert!(
        matches!(&finding.detail, Detail::Unknown(Reason::NotWritten { decision }) if decision.as_str() == "色"),
        "{finding}"
    );
}
