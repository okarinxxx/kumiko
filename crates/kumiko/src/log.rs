//! 確定した仕様から、人が読めるモデル定義のログと、解の報告を出す。
//!
//! - **モデル定義のログ。** [`model_log`]。量・制約・目的の項・定数・手を、宣言から機械が導いた数式の形で出す。
//!   書き手の説明 ([`Descriptions`]) は、機械が導いた文とは別の行に出す。
//! - **解の報告。** [`solution_report`]。割当を全構築で評価して、目的の項ごとの値と制約の違反を出す。
//!
//! 出力は決定的である。同じ仕様と入力からは、同じバイト列が出る。

mod describe;
mod model;
mod notation;
mod render;
mod report;
mod show;
mod violation;

pub use describe::{DescriptionError, Descriptions, UnknownDescriptions};
pub use model::model_log;
pub use report::solution_report;
