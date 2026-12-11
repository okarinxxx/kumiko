//! 題材 (4 段の入れ子の分割) の仕様・インスタンス・手書きの評価器。
#![forbid(unsafe_code)]

mod evaluator;
mod hand;
pub mod instance;
pub mod model;
pub mod moves;

pub use evaluator::NestedPartition;

/// この評価器のクレートの来歴の記録 (`provenance.toml`) と、それがこのビルドのソースと合うか。
/// 探索の結果に [`Report::with_provenance`](kumiko::search::Report::with_provenance) で付けると、
/// 探索のログの先頭に出る。合わなければ、ログは記録に由来する項目を全て「不明」と出す。
///
/// 記録は `cargo xtask provenance record -p nested-partition` が書き、ソースと合うことは
/// `cargo xtask provenance check` が確かめる。ビルドの時のソースのハッシュは、`build.rs` が埋める。
/// 記録が保証するのは、このクレートの中だけである (kumiko の側が変わったことは分からない)。
///
/// # Panics
///
/// 記録のファイルが読めない形のとき。
#[must_use]
pub fn provenance() -> kumiko::provenance::Standing {
    kumiko::provenance::embedded(
        include_str!("../provenance.toml"),
        env!("KUMIKO_SOURCE_HASH"),
    )
}
