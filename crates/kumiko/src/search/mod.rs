//! 既定の求解: 手書きの評価器を差す焼きなまし。
//!
//! [`solve`](crate::solve::solve) の求解として動く。最良解は持たず、関門 ([`Gate`](crate::solve::Gate))
//! へ出す。出した解を仕様の全構築で確かめ、最良を持つのは関門である。
//!
//! - **評価器。** 決定変数の状態と手の生成は、案件ごとに書く [`Evaluator`] が持つ。
//!   [`anneal`] は口を 5 つだけ呼び、焼きなましの受理・温度・停止・観測を持つ。
//! - **関門へ出す。** 最良の更新 (初期解を含む) は、評価器の現在解を仕様の割当へ写し、
//!   評価器の一からの値を主張として出す ([`Gate::submit_claiming`](crate::solve::Gate::submit_claiming))。
//!   主張が仕様と食い違うか、確かめられなければ、そこで止める ([`Stop::Rejected`])。
//! - **照合。** Debug のビルドでは、評価器の口を呼んだ直後に照合 ([`Check`](crate::check::Check)) を呼ぶ。
//!   評価器の状態と値を、試行ごとに仕様の全構築と比べ、不一致か不明が出たら、そこで止める ([`Stop::Check`])。
//!   切る口は無い。Release のビルドでは、既定では呼ばない。関門が見るのは最良の候補だけなので、関門に届かない誤りは
//!   Debug のビルドの照合が見る。Release のビルドでは、[`Config::sample_every`] が有れば、N 試行に 1 回だけ、
//!   その試行を照合にかける (抜き取り)。抜き取りは試行と受理の列を変えず、数は [`Stats::sampling`] に出る。
//! - **多段階。** 1 つの `solve` の中で、他の求解が出した解の後に [`anneal`] を回せる。関門が既に
//!   もっと良い解を持っているときは、その値も下回らなければ一からの評価を呼ばない。
//! - **予算。** 関門に時間の上限があるときだけ、256 段ごとに予算を見る。尽きたら止まる ([`End::OutOfBudget`])。
//! - **結果。** [`anneal`] は [`Report`] を返す。終わり方は [`End`]、止めた理由は [`Stop`] で分岐できる。
//!   [`Report`] を `{}` で描くと、人が読む観測の文になる。

mod anneal;
mod config;
mod evaluator;
mod rng;
mod stats;

pub use anneal::{End, Report, Stop, anneal};
pub use config::{Config, ConfigError};
pub use evaluator::{Evaluator, MoveKind, Trial, UnknownMove};
pub use rng::Rng;
pub use stats::{Checking, FullEvaluations, Improvement, MoveStats, Sampling, Stats};
