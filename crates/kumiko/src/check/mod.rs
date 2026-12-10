//! 評価器の試行を、1 つずつ仕様の全構築と比べる照合。
//!
//! 出力の関門 ([`Gate`](crate::solve::Gate)) が見るのは、求解が出した最良の候補だけである。評価器が実行可能な手を
//! 誤って実行不能と返す誤りや、取り消しが合計を戻さない誤りは、関門に届かない。[`Check`] は、評価器の
//! 口 ([`Evaluator`](crate::search::Evaluator)) を呼んだ直後に 1 つずつ呼び、評価器の状態を仕様の
//! 全構築と比べて、その誤りを試行ごとに捕まえる。
//!
//! 仕様と評価器の確定の状態の写しを持ち、評価器は持たない (呼び出し側が `&E` を渡す)。
//! だから、既定の求解 ([`anneal`](crate::search::anneal)) も、乱歩のテストも、自分で書いた求解も、
//! 同じ部品を使える。[`anneal`](crate::search::anneal) は、Debug のビルドでは全ての試行にかける
//! (切る口は無い)。Release のビルドでは呼ばない。
//!
//! 判定は 3 値である。**一致** は `Ok(())`、**不一致** と **不明** は [`Finding`] で返る。
//! 不明は、評価器が決定変数を写せないか、仕様の評価が誤りを返すときで、合格にしない。
//! 取り消しが合計を戻さない誤りは、決定変数は戻るので、取り消しの後の照合では見えない。
//! 次の試行の値が食い違って見えるので、[`Finding`] は直前の試行 (手の種類と、確定したか取り消したか)
//! を添える。`Display` は、コードを開かなくても、何試行目のどの口の後で何が違ったかが分かる文になる。

mod checker;
mod finding;

pub use checker::Check;
pub use finding::{
    Call, Cause, Change, Changes, Detail, Expected, Finding, Previous, Reason, Settled, Site,
    SpecValues, TableDifference,
};
