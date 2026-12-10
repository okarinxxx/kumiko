//! 評価器の試行を、1 つずつ仕様の全構築と比べる照合。
//!
//! 出力の関門 ([`Gate`](crate::solve::Gate)) が見るのは、求解が出した最良の候補だけである。評価器が実行可能な手を
//! 誤って実行不能と返す誤りや、取り消しが合計を戻さない誤りは、関門に届かない。[`Check`] は、評価器の
//! 口 ([`Evaluator`](crate::search::Evaluator)) を呼んだ直後に 1 つずつ呼び、評価器の状態と値を、
//! 試行ごとに仕様の全構築と比べる。
//!
//! 仕様と評価器の確定の状態の写しを持ち、評価器は持たない (呼び出し側が `&E` を渡す)。
//! だから、既定の求解 ([`anneal`](crate::search::anneal)) も、乱歩のテストも、自分で書いた求解も、
//! 同じ部品を使える。[`anneal`](crate::search::anneal) は、Debug のビルドでは全ての試行にかける
//! (切る口は無い)。Release のビルドでは呼ばない。
//!
//! 判定は 3 値である。**一致** は `Ok(())`、**不一致** と **不明** は [`Finding`] で返る。
//! 不明は、評価器が決定変数を写せないか、仕様の評価が誤りを返すか、評価器が返した手の種類が仕様の手の宣言の外か、
//! 口の順を外して呼んだときで、合格にしない。
//! 取り消しが合計を戻さない誤りは、決定変数は戻るので、取り消しの後の照合では見えない。
//! 次に評価器と仕様の両方が実行可能とする試行で、値が食い違って見える (その試行が来なければ見えない)。
//! だから [`Finding`] は直前の試行 (手の種類と、確定したか取り消したか) を添える。
//! `Display` は、コードを開かなくても、何試行目のどの口の後で何が違ったかが分かる文になる。
//!
//! # 乱歩と網羅
//!
//! 照合は、試した状態でしか誤りを捕まえない。焼きなましは良い解の近くばかりを歩くので、一度も破れない制約や、
//! 0 のままの目的の項が残り、そこに誤りが隠れる。次の 3 つが、それを見えるようにする。
//!
//! - [`Walk`]: 乱歩。評価器の `try_move` を回し、実行可能なら必ず確定、実行不能なら取り消す。目的関数値は
//!   受理に使わない。全ての試行を照合にかけ、不一致か不明が出たらそこで止めて [`Finding`] を返す。
//!   種と試行の数を設定で受け、同じ種で同じ結果になる。
//! - [`Coverage`]: 網羅の表。行は仕様の宣言から作る。制約ごとの違反と成立、目的の項ごとの 0 と 0 以外、
//!   手の種類ごとの引いた・実行可能・確定の数を、照合が全構築した、手を当てた後の状態で数える。
//!   複数のデータの表は、名前で足し合わせられる ([`CoverageSet`] はデータごとの内訳も持つ)。
//! - [`Requirement`]: 合格の条件。足し合わせた表を判定し、足りない所を全て名指しして落とす ([`Shortfalls`])。
//!   届かない所は、理由つきの [`Exclusion`] で除外する。届いた除外と、仕様に無い名前の除外は誤りである。
//!
//! 網羅が保証しないこと: 照合が見ない所は、網羅でも見えない。上限との差が極めて小さい境の値でだけ効く誤りは、
//! 表に出ない。

mod checker;
mod coverage;
mod finding;
mod requirement;
mod walk;

pub use checker::Check;
pub use coverage::{ConstraintRow, Coverage, CoverageSet, MoveRow, RowKind, RowMismatch, TermRow};
pub use finding::{
    Call, Cause, Change, Changes, Detail, Expected, Finding, Phase, Previous, Reason, Settled,
    Site, SpecValues, TableDifference,
};
pub use requirement::{Cell, EmptyReason, Exclusion, Requirement, Shortfall, Shortfalls, Table};
pub use walk::{Walk, Walked};
