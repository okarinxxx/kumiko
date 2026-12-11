//! 変異の道具 (`cargo xtask mutate`) が走らせる検査の束。照合 (`check.rs` の `g2`)・網羅 (`coverage.rs` の `g3`)・手の生成の動き (`moves.rs` の `g3`) を
//! 1 つの実行ファイルにまとめる。道具は検査のテストを 1 つの実行ファイルとして 1 回だけ作るため。
//!
//! 中身は 2 つのファイルそのもので、ここにテストは足さない。Debug では空にする (`cargo test` で 2 重に走らせない)。
#![cfg(not(debug_assertions))]
#![forbid(unsafe_code)]

#[path = "check.rs"]
mod check;
#[path = "coverage.rs"]
mod coverage;
#[path = "moves.rs"]
mod moves;
