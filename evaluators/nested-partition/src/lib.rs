//! 題材 (4 段の入れ子の分割) の仕様・インスタンス・手書きの評価器。
#![forbid(unsafe_code)]

mod evaluator;
mod hand;
pub mod instance;
pub mod model;
pub mod moves;

pub use evaluator::NestedPartition;
