//! 題材 (4 段の入れ子の分割) の仕様・インスタンス・手書きの評価器。
#![forbid(unsafe_code)]

mod evaluator;
mod hand;
pub mod instance;
pub mod model;
pub mod moves;

pub use evaluator::NestedPartition;

/// この評価器のクレートの来歴の記録 (`provenance.toml`)。ソースのハッシュ・乱歩の結果・変異の検出率・
/// `unsafe` の禁止を持つ。探索の結果に [`Report::with_provenance`](kumiko::search::Report::with_provenance) で付けると、
/// 探索のログの先頭に出る。記録は `cargo xtask provenance record -p nested-partition` が書き、
/// ソースと合うことは `cargo xtask provenance check` が確かめる。
///
/// # Panics
///
/// 記録のファイルが読めない形のとき。記録は道具が書くので、手で壊したときだけ起きる。
#[must_use]
pub fn provenance() -> kumiko::provenance::Provenance {
    kumiko::provenance::Provenance::parse(include_str!("../provenance.toml"))
        .unwrap_or_else(|error| panic!("provenance.toml を読めません: {error}"))
}
