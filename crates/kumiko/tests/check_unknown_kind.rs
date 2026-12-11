//! 照合の報告のうち、手の種類が仕様の手の宣言の外のとき・口の順を外したとき (どちらも不明) と、
//! 文に挙げる上限を越えて要素が変わったとき (不一致) を、報告の値と全文で確かめる。

use kumiko::check::{
    Call, Cause, Change, Changes, Check, Detail, Expected, Phase, Reason, TableDifference,
};
use kumiko::name;
use kumiko::search::{Evaluator, MoveKind, Rng, Trial};
use kumiko::solve::Tolerance;
use kumiko::spec::{
    Assignment, AssignmentError, Key, Name, Partition, Scalar, Spec, SpecBuilder, Writes, literal,
};

struct Bin;
struct Thing;

/// 文に挙げる上限の 8 個より多い。
const THINGS: usize = 10;

fn shelf(moves: &[&str]) -> (Spec, Partition<Bin, Thing>) {
    let mut spec = SpecBuilder::new();
    spec.key_space::<Bin>(name!("箱"), 2).expect("宣言");
    spec.key_space::<Thing>(name!("物"), THINGS).expect("宣言");
    let part = spec.partition::<Bin, Thing>(name!("入れ方")).expect("宣言");
    spec.objective_term(name!("固定の費用"), 1.0, literal::<Scalar, f64>(1.0))
        .expect("宣言");
    for name in moves {
        spec.declare_move(Name::parse(name).expect("名前"), [Writes::all(&part)])
            .expect("宣言");
    }
    (spec.finish().expect("確定"), part)
}

/// 決定変数を写すだけの評価器。物ごとの箱を、テストが直に書き換える。
struct Fixed {
    part: Partition<Bin, Thing>,
    bins: [usize; THINGS],
}

impl Evaluator for Fixed {
    fn try_move(&mut self, _rng: &mut Rng) -> Trial {
        unreachable!("このテストは try_move を呼ばない")
    }

    fn commit(&mut self) {
        unreachable!("このテストは commit を呼ばない")
    }

    fn rollback(&mut self) {
        unreachable!("このテストは rollback を呼ばない")
    }

    fn full_evaluate(&mut self) -> Option<f64> {
        unreachable!("このテストは full_evaluate を呼ばない")
    }

    fn write_assignment(&self, into: &mut Assignment) -> Result<(), AssignmentError> {
        into.set(&self.part, self.bins.map(Key::new).to_vec())
    }
}

#[test]
fn a_move_kind_just_past_the_declared_moves_is_unknown_and_names_no_move() {
    let (spec, part) = shelf(&["付け替え", "入れ替え"]);
    let (wider, _) = shelf(&["付け替え", "入れ替え", "戻し"]);
    let evaluator = Fixed {
        part,
        bins: [0; THINGS],
    };
    let mut check = Check::new(&spec, &evaluator, Tolerance::default()).expect("写せる");
    let finding = check
        .after_try_move(
            &evaluator,
            Trial {
                kind: MoveKind::named(&wider, "戻し").expect("宣言した手"),
                objective: None,
            },
        )
        .expect_err("位置 2 は、手が 2 つの仕様の宣言の外");
    assert!(finding.is_unknown() && !finding.is_mismatch(), "{finding}");
    assert_eq!(
        finding.detail,
        Detail::Unknown(Reason::UnknownMoveKind {
            position: 2,
            declared: 2
        })
    );
    assert_eq!((finding.site.trial, finding.site.after), (1, Call::TryMove));
    assert_eq!(finding.site.move_name, None, "宣言の外の手には、名前が無い");
    assert_eq!(
        finding.to_string(),
        concat!(
            "照合で確かめられませんでした (一致ではありません) (試行 1、手を当てた後)。\n",
            "評価器が返した手の種類の位置 2 は、仕様の手の宣言 (2 個) の外です。\n",
            "直前の試行: 無し。",
        )
    );
    assert_eq!(check.matched_trials(), 0, "不明の試行は一致と数えない");
}

#[test]
fn every_changed_element_is_counted_even_beyond_the_eight_the_report_lists() {
    let (spec, part) = shelf(&["付け替え"]);
    let mut evaluator = Fixed {
        part,
        bins: [0; THINGS],
    };
    let mut check = Check::new(&spec, &evaluator, Tolerance::default()).expect("写せる");
    evaluator.bins = [1; THINGS];
    let finding = check
        .after_full_evaluate(&evaluator, Some(1.0))
        .expect_err("10 個の物が全て箱を変えた");
    assert!(finding.is_mismatch() && !finding.is_unknown(), "{finding}");
    let listed: Vec<Change> = (0..8)
        .map(|element| Change {
            element,
            from: 0,
            to: 1,
        })
        .collect();
    assert_eq!(
        finding.detail,
        Detail::Mismatch(Cause::StateDiffers {
            expected: Expected::Committed,
            differences: vec![TableDifference {
                decision: name!("入れ方"),
                changes: Changes {
                    shown: listed,
                    total: THINGS,
                },
            }],
        }),
        "挙げるのは先頭の 8 個で、総数は 10 個"
    );
    assert_eq!(
        finding.to_string(),
        concat!(
            "照合が食い違いました (初期解、一からの評価の後)。\n",
            "評価器の状態が、確定の写しと違います (矢印の左が写し、右が評価器)。\n",
            "決定変数 \"入れ方\" (10 要素):",
            " 要素 0 (ブロック 0 → 1)、要素 1 (ブロック 0 → 1)、要素 2 (ブロック 0 → 1)、",
            "要素 3 (ブロック 0 → 1)、要素 4 (ブロック 0 → 1)、要素 5 (ブロック 0 → 1)、",
            "要素 6 (ブロック 0 → 1)、要素 7 (ブロック 0 → 1)、ほか 2 件。\n",
            "直前の試行: 無し。",
        )
    );
}

#[test]
fn a_commit_before_any_move_is_unknown_and_the_report_says_the_phase_it_came_in() {
    let (spec, part) = shelf(&["付け替え"]);
    let evaluator = Fixed {
        part,
        bins: [0; THINGS],
    };
    let mut check = Check::new(&spec, &evaluator, Tolerance::default()).expect("写せる");
    let finding = check
        .after_commit(&evaluator)
        .expect_err("手を当てていない");
    assert!(finding.is_unknown() && !finding.is_mismatch(), "{finding}");
    assert_eq!(
        finding.detail,
        Detail::Unknown(Reason::OutOfOrder {
            call: Call::Commit,
            phase: Phase::Committed
        })
    );
    assert_eq!(
        finding.to_string(),
        concat!(
            "照合で確かめられませんでした (一致ではありません) (初期解、確定の後)。\n",
            "照合の口を呼ぶ順が違います。確定の後の口は、確定の状態 (手を当てていない)には呼べません。",
            "try_move の後の口で手を当て、commit か rollback の後の口で終えてから、次の口を呼んでください。",
            "報告が出た後は続けられません。\n",
            "直前の試行: 無し。",
        )
    );
}
