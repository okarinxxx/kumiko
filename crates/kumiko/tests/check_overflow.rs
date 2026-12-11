//! 整数のあふれ。Release のビルドは、あふれを黙って回り込ませる。評価器の和や積があふれても、値が合ったり
//! 合わなかったりするだけで、原因が見えない。あふれの検査を有効にしたビルド (Debug と、プロファイル `checked`) では、
//! あふれた演算で panic して止まる。検査の無いビルドでは panic せず、評価器の値が仕様の値と食い違う
//! (照合が値の食い違いとして報告するだけで、あふれとは言わない)。
//!
//! ビルドの種類は、あふれる和を実際に走らせて分ける (`cfg!(overflow_checks)` は安定していない)。`cargo xtask verify` は、このテストを 3 つのビルドで走らせる。
//! Debug と `checked` では止まる側、Release では回り込む側が通る。`checked` のプロファイルから
//! `overflow-checks` が消えると、止まる側が通らなくなるように、段が環境変数 `KUMIKO_EXPECT_OVERFLOW_CHECKS` を渡す。

mod search_model;
mod solve_model;

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};

use kumiko::check::{Cause, Detail, Finding, Walk, Walked};
use search_model::{Fault, Shop, model};

/// 手を引いた回数の数え (`u8`) が、あふれる試行の数。
const OVERFLOWING_TRIAL: u64 = 256;

/// このビルドが整数のあふれを検査するか。あふれる和を実際に走らせて見る。
fn overflow_checks_are_on() -> bool {
    catch_unwind(|| std::hint::black_box(u8::MAX) + std::hint::black_box(1)).is_err()
}

fn panic_text(payload: &(dyn Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "(文字列ではない panic)".to_owned())
}

#[test]
fn an_integer_that_overflows_stops_the_walk_where_the_checks_are_on_and_wraps_silently_where_they_are_off()
 {
    if std::env::var_os("KUMIKO_EXPECT_OVERFLOW_CHECKS").is_some() {
        assert!(
            overflow_checks_are_on(),
            "この段は、整数のあふれの検査を有効にしたビルドのはずです。プロファイルに overflow-checks = true がありません"
        );
    }
    let model = model();
    let trials = 3 * OVERFLOWING_TRIAL;
    let mut shop = Shop::new(&model, Fault::OverflowsMoveCounter);
    let walked: std::thread::Result<Result<Walked, Box<Finding>>> =
        catch_unwind(AssertUnwindSafe(|| {
            Walk::new(1, trials).run(&model.spec, &mut shop)
        }));

    if overflow_checks_are_on() {
        let payload = walked.expect_err("あふれの検査が有効なら、あふれた演算で止まる");
        let text = panic_text(&*payload);
        assert!(text.contains("overflow"), "{text}");
        assert_eq!(
            u64::from(shop.drawn()),
            OVERFLOWING_TRIAL - 1,
            "255 回目まで数えて、256 回目の和で止まった"
        );
    } else {
        let walked = walked.expect("検査が無ければ、あふれても panic しない");
        let finding = walked
            .expect_err("あふれた数えが評価値に入るので、照合が仕様の値との食い違いを報告する");
        let Detail::Mismatch(Cause::Objective {
            evaluator, spec, ..
        }) = &finding.detail
        else {
            panic!("目的関数値の食い違いのはずでした:\n{finding}");
        };
        assert_eq!(
            evaluator - spec.objective,
            OVERFLOWING_TRIAL as f64,
            "256 で 0 に戻った数えと、本当の回数の差が、評価値に入った"
        );
        assert!(
            finding.site.trial >= OVERFLOWING_TRIAL,
            "あふれる前の試行は、値が合う: {}",
            finding.site.trial
        );
        assert_eq!(
            u64::from(shop.drawn()),
            finding.site.trial % OVERFLOWING_TRIAL,
            "256 で 0 に戻って、数えが黙って狂った"
        );
    }
}

/// 対照: あふれない評価器は、どのビルドでも最後まで歩く。
#[test]
fn an_evaluator_that_does_not_overflow_walks_to_the_end_in_every_build() {
    let model = model();
    let mut shop = Shop::new(&model, Fault::None);
    let walked = Walk::new(1, 3 * OVERFLOWING_TRIAL)
        .run(&model.spec, &mut shop)
        .expect("照合が一致する");
    assert_eq!(walked.evaluations, 3 * OVERFLOWING_TRIAL + 1);
    assert_eq!(shop.drawn(), 0);
}
