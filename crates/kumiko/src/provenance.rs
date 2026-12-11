//! 来歴: 評価器がどの検査を通ったかの記録と、探索のログへ出す節。
//!
//! 人は解だけを見ても、その解がどの検査を通った評価器から出たかが分からない。評価器のクレートが
//! 記録のファイル (`provenance.toml`) を持ち、探索のログ ([`Disclosure`]) がそれを読んで、
//! 検査の水準を書く。記録に無い項目は、省かずに「不明」と書く。
//!
//! 記録は `cargo xtask provenance record -p <パッケージ>` が書く。記録のソースのハッシュは、評価器のクレートの
//! 根の下の全てのファイル (`src/`・`tests/`・`data/`・`Cargo.toml`・`build.rs` など。記録そのものと `target/` を除く) から取る。
//! 評価器のクレートの `build.rs` が、ビルドの時のハッシュを埋め ([`emit_source_hash`])、評価器が [`embedded`] で
//! 記録と比べる。**合わなければ、探索のログは、記録に由来する項目を全て「不明」と出す**。ビルドのあとで記録を
//! 書き直さなければ、古い値が通った値として出ることはない。`cargo xtask provenance check` (`cargo xtask verify` の段) は、
//! 合わないときに、変わったファイルを名指しして落ちる。
//!
//! 記録が保証するのは、評価器のクレートの中だけである。kumiko の側 (乱歩・照合・関門) が変わったことは、
//! この記録では分からない。
//!
//! 記録を求解へ渡す口は、評価器の口 ([`Evaluator`](crate::search::Evaluator)) には無い。
//! 評価器のクレートが [`embedded`] で [`Standing`] を作る関数を持ち、
//! 求解の報告へ [`Report::with_provenance`](crate::search::Report::with_provenance) で付ける。
//! `build.rs` の無いクレートは、`env!` がコンパイルできないので、記録を出せない。
//!
//! 記録の型・読み書き・ハッシュは、依存の無い小さなクレート `kumiko-provenance` にある (`cargo xtask` が、
//! kumiko に依存せずに使う)。ここはそれを再輸出し、探索のログの節を足す。

mod section;

pub use kumiko_provenance::*;
pub use section::Disclosure;

use crate::check::Pass;

impl From<&Pass> for WalkSummary {
    fn from(pass: &Pass) -> Self {
        Self {
            trials: pass.states(),
            cells: pass.cells(),
            exclusions: pass.exclusions(),
            minimum: pass.minimum(),
        }
    }
}
