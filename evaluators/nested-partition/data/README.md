# 題材 (4 段の入れ子の分割) のデータ

`evaluators/nested-partition/tests/expected_values.rs` が読む。

- `instances/*.txt`: 合成のインスタンス 6 構成 (small・medium・large × 製品 100 注文 10 と製品 270 注文 36)。行ごとに「項目名 値…」で、実数は倍精度のビット列の 16 進、値無しは `-`。
- `expected/*.expect.txt`: インスタンスごとの期待値。解 3 時点 (焼きなましの世代 0・1000・2500) と、各時点で受理される手と拒否される手の試行。目的関数値は、試作の手書きの評価器の一からの評価 (`full_evaluate`) のビット列である。
- `coverage/`: 網羅のデータ 12 個 (合成)。既にある構成から、制約ごとに破れる状態に届くよう値を詰めて作る。`tests/coverage.rs` が読む。作り方は `coverage/README.md`。
- `provenance/`: 期待値の出どころ。`expect-gen.patch` は試作に足した書き出しの口 (評価の式は触っていない)。`rustcmp-rs.sha256` は、試作の元のファイルのハッシュ。

識別子 (slab・usp・sp・vp・joutori・defray など) と合成のインスタンスは、公開の木に入っている。

## 作り直し方

試作 `tmp/rustcmp/rs` (管理外) の写しに `provenance/expect-gen.patch` を当て、`rustcmp-rs.sha256` と元のファイルのハッシュが合うことを確かめてから、次を走らせる。

```
cargo run --release -q -p expect -- <インスタンスのフォルダ> <出力のフォルダ> short
cargo run --release -q -p expect -- <インスタンスのフォルダ> <出力のフォルダ> long
```

`short` が木に置く分である。`long` は時点を 5 つ、試行を約 16,000 とした長い掃引で、木に入れない。次のように環境変数でフォルダを渡して、`#[ignore]` のテストで再生する。

```
KUMIKO_NP_EXPECT_DIR=<longの出力のフォルダ> cargo test --release -p nested-partition --test expected_values -- --ignored
```
