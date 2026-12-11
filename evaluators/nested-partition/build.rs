#![forbid(unsafe_code)]
//! ビルドの時のソースのハッシュを埋める。探索のログの来歴の節が、記録とビルドのソースが合うかを見るのに使う。

fn main() {
    kumiko_provenance::emit_source_hash();
}
