//! 来歴の記録の型・読み書き・ソースのハッシュ。依存を持たない小さなクレートである。
//!
//! 評価器のクレートが `provenance.toml` を持ち、探索のログ (`kumiko::provenance`) が、評価器がどの検査を
//! 通ったかを書く。人は解だけを見ても、その解がどの検査を通った評価器から出たかが分からない。
//!
//! - 記録は `cargo xtask provenance record -p <パッケージ>` が書く。
//! - 記録のソースのハッシュの対象は、`hash.rs` の先頭に書く ([`Source::read`])。
//!   評価器のクレートの `build.rs` が、ビルドの時のハッシュを埋め ([`emit_source_hash`])、
//!   評価器が [`embedded`] で記録と比べる。合わなければ、探索のログは、記録に由来する項目
//!   (ソースのハッシュ・乱歩・変異の検出率・`unsafe` の禁止) を全て「不明」と出す。
//!   `cargo xtask provenance check` (`cargo xtask verify` の段) は、合わないときに変わったファイルを名指しして落ちる。
//! - 記録が保証する範囲は、[`Standing`] の doc に書く。
//!
//! `cargo xtask` は kumiko に依存せず、このクレートを使う。kumiko がコンパイルできないときも、検査の段の見出しは出る。
#![forbid(unsafe_code)]

mod build_script;
mod hash;
mod record;
mod standing;
mod text;
mod walk;

pub use build_script::emit_source_hash;
pub use hash::{Change, RECORD_FILE, fnv1a64};
pub use record::{Classes, MutationSummary, Provenance, Source, WalkSummary};
pub use standing::{BUILT_HASH_ENV, Fit, Standing, embedded};
pub use text::ParseError;
pub use walk::{WalkResult, walk_result_path};
