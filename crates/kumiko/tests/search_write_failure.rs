//! 照合が写せた解を、焼きなましが関門へ出すときに評価器が写せなかったら、焼きなましはその試行で
//! 「写せなかった」と止める。写せなかった解は関門へ出ず、一致とも数えない。

mod search_model;
mod solve_model;

use std::cell::Cell;

use kumiko::search::{End, Evaluator, Report, Rng, Stop, Trial, anneal};
use kumiko::solve::{Budget, Outcome, solve};
use kumiko::spec::{Assignment, AssignmentError};
use search_model::{DECISION, Fault, JOBS, Model, Shop, config, model};

/// 写すのを `quota` 回だけ正しく行い、その後は全て、要素が 1 つ足りない表で写して誤りを返す評価器。
struct Flaky {
    shop: Shop,
    short: Shop,
    quota: u64,
    writes: Cell<u64>,
}

impl Evaluator for Flaky {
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
        let writes = self.writes.get();
        self.writes.set(writes + 1);
        if writes < self.quota {
            self.shop.write_assignment(into)
        } else {
            self.short.write_assignment(into)
        }
    }
}

/// Debug のビルドだけ、照合が初期解を写す。正しく写す回数を 0 から増やし、関門へ出す写しで初めて失敗する実行を返す。
fn stopped_at_the_write_for_the_gate(model: &Model) -> (u64, u64, Outcome<Report>) {
    for quota in 0..8 {
        let mut evaluator = Flaky {
            shop: Shop::new(model, Fault::None),
            short: Shop::new(model, Fault::WritesShortTable),
            quota,
            writes: Cell::new(0),
        };
        let outcome = solve(&model.spec, Budget::unlimited(), |gate| {
            anneal(gate, &mut evaluator, &config(1))
        });
        if matches!(
            outcome.report().end,
            End::Stopped {
                reason: Stop::WriteFailed(_),
                ..
            }
        ) {
            return (quota, evaluator.writes.get(), outcome);
        }
    }
    panic!("関門へ出す写しで止まる実行がありません");
}

#[test]
fn a_write_that_fails_when_the_start_goes_to_the_gate_stops_the_search_at_trial_zero() {
    let model = model();
    let (quota, writes, outcome) = stopped_at_the_write_for_the_gate(&model);
    let report = outcome.report();
    let End::Stopped { trial, reason } = &report.end else {
        panic!("止まりませんでした:\n{report}");
    };
    let Stop::WriteFailed(AssignmentError::SizeMismatch {
        decision,
        expected,
        actual,
    }) = reason
    else {
        panic!("止めた理由が違います: {reason:?}\n{report}");
    };
    assert_eq!(
        (decision.as_str(), *expected, *actual, *trial),
        (DECISION, JOBS, JOBS - 1, 0),
        "関門へ出す初期解の写しで止まる"
    );
    assert_eq!(writes, quota + 1, "写せなかった後は、もう写さない");
    assert_eq!(
        outcome.gate().submitted(),
        0,
        "写せなかった解は、関門へ出ない"
    );
    assert!(outcome.best().is_none(), "結果に最良解は無い");
    assert!(
        reason.to_string().contains("一致ではありません"),
        "{reason}"
    );
}
