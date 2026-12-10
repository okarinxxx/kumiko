//! 照合の口には、呼べる順がある。確定している状態から `after_try_move` で手を当てた後になり、
//! `after_commit` か `after_rollback` で確定している状態へ戻る。`after_full_evaluate` は確定している状態でだけ呼べる。
//! 順を外した呼び出しと、報告 (不一致か不明) を出した後の呼び出しは、不明として `Err` になり、一致と数えない。

mod check_support;
mod search_model;
mod solve_model;

use std::cell::Cell;

use check_support::{default_tolerance, drive};
use kumiko::check::{Call, Check, Detail, Finding, Phase, Reason};
use kumiko::search::{Evaluator, Rng, Trial};
use kumiko::spec::{Assignment, AssignmentError};
use search_model::{Fault, Model, Shop, config, model};

fn start(model: &Model, fault: Fault) -> (Shop, Check<'_>) {
    let shop = Shop::new(model, fault);
    let check = Check::new(&model.spec, &shop, default_tolerance()).expect("初期解は写せる");
    (shop, check)
}

/// 口の順を外した不明であることを確かめて、呼んだ口と、そのときの状態を返す。
#[track_caller]
fn out_of_order(result: Result<(), Box<Finding>>) -> (Call, Phase) {
    let finding = result.expect_err("呼べない順なので、一致にしない");
    assert!(finding.is_unknown() && !finding.is_mismatch(), "{finding}");
    let Detail::Unknown(Reason::OutOfOrder { call, phase }) = &finding.detail else {
        panic!("{finding}");
    };
    assert_eq!(finding.site.after, *call, "{finding}");
    assert!(
        finding.to_string().contains("呼ぶ順が違います"),
        "{finding}"
    );
    (*call, *phase)
}

/// 手を当てていないのに、確定の後や取り消しの後の口を呼ぶと、何とも比べずに受け入れず、不明になる。
#[test]
fn a_commit_or_rollback_without_a_move_is_out_of_order() {
    let model = model();
    let (shop, mut check) = start(&model, Fault::None);
    assert_eq!(
        out_of_order(check.after_commit(&shop)),
        (Call::Commit, Phase::Committed)
    );
    let (shop, mut check) = start(&model, Fault::None);
    assert_eq!(
        out_of_order(check.after_rollback(&shop)),
        (Call::Rollback, Phase::Committed)
    );
    assert_eq!(check.matched_trials(), 0);
}

/// 手を当てた後に、次の手を当てた後の口や一からの評価の後の口を呼ぶと、不明になる。
#[test]
fn a_try_move_or_full_evaluation_while_a_move_is_applied_is_out_of_order() {
    let model = model();
    let mut rng = Rng::from_search_seed(config(1).seed);

    let (mut shop, mut check) = start(&model, Fault::None);
    let trial = shop.try_move(&mut rng);
    check.after_try_move(&shop, trial).expect("一致");
    assert_eq!(
        out_of_order(check.after_try_move(&shop, trial)),
        (Call::TryMove, Phase::Applied)
    );

    let (mut shop, mut check) = start(&model, Fault::None);
    let trial = shop.try_move(&mut rng);
    check.after_try_move(&shop, trial).expect("一致");
    shop.rollback();
    let returned = shop.full_evaluate();
    assert_eq!(
        out_of_order(check.after_full_evaluate(&shop, returned)),
        (Call::FullEvaluate, Phase::Applied)
    );
}

/// 報告を出した後は、どの口も不明になる。評価器が正しい状態へ戻っていても、続けられない。
#[test]
fn nothing_is_accepted_after_a_report() {
    let model = model();
    let (mut shop, mut check) = start(&model, Fault::DropsOpenTerm);
    let driven = drive(&mut check, &mut shop, 1, 200, Shop::machine_of);
    assert!(driven.first().finding.is_mismatch());
    let matched = check.matched_trials();

    let mut rng = Rng::from_search_seed(7);
    shop.rollback();
    let trial = shop.try_move(&mut rng);
    for (result, call) in [
        (check.after_try_move(&shop, trial), Call::TryMove),
        (check.after_commit(&shop), Call::Commit),
        (check.after_rollback(&shop), Call::Rollback),
    ] {
        assert_eq!(out_of_order(result), (call, Phase::Finished));
    }
    shop.rollback();
    let returned = shop.full_evaluate();
    assert_eq!(
        out_of_order(check.after_full_evaluate(&shop, returned)),
        (Call::FullEvaluate, Phase::Finished)
    );
    assert_eq!(check.matched_trials(), matched, "一致と数えない");
}

/// 手を当てた後に決定変数を写せなかった評価器。
struct Mute {
    shop: Shop,
    fails: Cell<bool>,
}

impl Evaluator for Mute {
    fn try_move(&mut self, rng: &mut Rng) -> Trial {
        self.shop.try_move(rng)
    }

    fn commit(&mut self) {
        self.shop.commit();
    }

    fn rollback(&mut self) {
        self.shop.rollback();
    }

    fn full_evaluate(&mut self) -> Option<f64> {
        self.shop.full_evaluate()
    }

    fn write_assignment(&self, into: &mut Assignment) -> Result<(), AssignmentError> {
        if self.fails.get() {
            return Err(AssignmentError::ForeignHandle { position: 0 });
        }
        self.shop.write_assignment(into)
    }
}

/// 手を当てた後の写しが取れなかったら、その場で不明を返して終わる。後の口で、写しの無い確定を受け入れて
/// 評価し直すことはしない。
#[test]
fn an_unwritable_move_ends_the_check_instead_of_going_on_to_the_commit() {
    let model = model();
    let mut mute = Mute {
        shop: Shop::new(&model, Fault::None),
        fails: Cell::new(false),
    };
    let mut check = Check::new(&model.spec, &mute, default_tolerance()).expect("初めは写せる");
    let mut rng = Rng::from_search_seed(config(1).seed);
    let trial = mute.try_move(&mut rng);
    mute.fails.set(true);
    let finding = check
        .after_try_move(&mute, trial)
        .expect_err("写せないので、確かめられない");
    assert!(
        matches!(finding.detail, Detail::Unknown(Reason::WriteFailed(_))),
        "{finding}"
    );

    mute.fails.set(false);
    mute.shop.rollback();
    assert_eq!(
        out_of_order(check.after_rollback(&mute)),
        (Call::Rollback, Phase::Finished)
    );
    assert_eq!(check.matched_trials(), 0);
    assert_eq!(
        check.evaluations(),
        2,
        "初期解の 1 回と、手を当てた後の 1 回"
    );
}
