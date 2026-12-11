# 変異の検出率: nested-partition

検査のテスト: mutation_checks (変異なしで 18.02 秒、変異 1 つの上限 190.2 秒)

## 対象

- src/hand.rs: 変異 593 個 (向けなかった範囲: `const fn` の本体 0 個、マクロの引数 9 個、`const`・`static` 8 個、`#[test]`・`#[cfg(test)]` 0 個)
- src/moves.rs: 変異 323 個 (向けなかった範囲: `const fn` の本体 0 個、マクロの引数 5 個、`const`・`static` 3 個、`#[test]`・`#[cfg(test)]` 0 個)
- src/evaluator.rs: 変異 9 個 (向けなかった範囲: `const fn` の本体 0 個、マクロの引数 0 個、`const`・`static` 0 個、`#[test]`・`#[cfg(test)]` 0 個)
- 合計: 変異 925 個 (コンパイル不可 0 個を除くと 925 個)
- 向けなかった範囲の合計: `const fn` の本体 0 個、マクロの引数 14 個、`const`・`static` 11 個、`#[test]`・`#[cfg(test)]` 0 個。以下の率は、変異を向けた範囲の内の変異だけの割合で、この範囲の中は含まない

## 演算子ごと

| 演算子 | 数 | 検出 | 生き残り | 時間切れ | コンパイル不可 |
|---|---|---|---|---|---|
| 比較 | 175 | 107 | 64 | 4 | 0 |
| 算術 | 144 | 132 | 11 | 1 | 0 |
| 複合の代入 | 23 | 22 | 1 | 0 | 0 |
| 論理 | 28 | 22 | 4 | 2 | 0 |
| 否定の除去 | 20 | 15 | 5 | 0 | 0 |
| リテラル | 258 | 188 | 62 | 8 | 0 |
| 条件 | 172 | 127 | 38 | 7 | 0 |
| min・max | 5 | 3 | 2 | 0 | 0 |
| 文の削除 | 100 | 86 | 13 | 1 | 0 |
| 合計 | 925 | 702 | 200 | 23 | 0 |

## テストの名前ごとの検出

- 名前に `g2` を含むテストが捕まえた変異: 650 個
- 名前に `g3` を含むテストが捕まえた変異: 695 個

| テスト | 落とした変異の数 |
|---|---|
| `coverage::g3_the_coverage_data_together_satisfy_the_requirement` | 691 |
| `check::g2_small_270_36_matches_the_spec_in_every_trial` | 629 |
| `check::g2_small_100_10_matches_the_spec_in_every_trial` | 627 |
| `check::g2_medium_270_36_matches_the_spec_in_every_trial` | 618 |
| `check::g2_medium_100_10_matches_the_spec_in_every_trial` | 617 |
| `check::g2_large_270_36_matches_the_spec_in_every_trial` | 611 |
| `check::g2_large_100_10_matches_the_spec_in_every_trial` | 606 |
| `coverage::g3_the_generator_data_alone_fail_naming_the_constraints_never_broken` | 584 |
| `coverage::g3_the_same_seed_gives_the_same_table` | 530 |

- 異常終了 1 個: 落ちたテストの名前が取れない落ち方 (スタックあふれなど)。単独で走らせ直しても同じだったので、検出に数えるが、この表には入れていません
- 時間切れ 23 個は、検出に数えないので、この表にも入れていません

## 検出率

- 全体: 75.9% (702 / 925) (検出 702 + 終わらなくなると分類した時間切れ 0、コンパイル不可は数えない)
- 同値を除く: 75.9% (702 / 925) (同値 0 個を分母から外す)
- 生き残り 200 個と時間切れ 23 個の分類: 同値 0、終わらない 0、届かない 0、見逃し 0、未分類 223
- 並列で時間切れか異常終了になった 24 個を、単独で上限 570.5 秒にして走らせ直した。0 個は時間切れでも異常終了でもなくなり、残り 24 個は同じだった

## 生き残り

| 番号 | 位置 | 囲む関数 | 演算子 | 元 → 変異 | 分類 | 理由 |
|---|---|---|---|---|---|---|
| 3 | src/hand.rs:23:10 | `cmax` | `<→<=` | `if a < b {…} else {…}` → `if a <= b {…} else {…}` |  |  |
