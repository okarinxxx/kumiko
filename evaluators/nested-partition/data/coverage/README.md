# 網羅のデータ

`evaluators/nested-partition/tests/coverage.rs` が読む。乱歩 (`kumiko::check::Walk`) が試した状態を、仕様の制約・目的の項・手ごとに数え、
データの組で合格の条件 (`kumiko::check::Requirement` の説明を読む) を満たすことを確かめる。

既にある 6 構成 (`../instances/`) だけでは、一度も破れない制約と、破れてもその制約だけが破れた状態の無い制約が残る
(名前と数は、`tests/coverage.rs` の `g3_the_generator_data_alone_fail_naming_the_constraints_never_broken` が固定している)。
そこで、既にある構成から出発して、制約ごとに「破れる状態に乱歩が届く」ように、上限・下限・表の値を詰めたデータを足す。
1 つのデータで変える値は 1 つだけにして、その制約が、ほかの制約と一緒でなく、それだけで破れた状態が出るようにする。
出たかどうかは、表の「単独の違反」の列で確かめる。
全ての制約を 1 つのデータで満たすことはしない。足し合わせた表で満たす。

合成のデータだけで、案件の識別子とデータは入っていない。形式は `../instances/` と同じ。

## 作り方

全てのデータで、製品を減らす (個数は `tools/np-bench/src/coverage_data.rs` の `PRODUCTS`。注文と取り数の行は変えない)。
1 試行の仕様の全構築の費用が、製品の数にほぼ比例して減る。
初期解は、製品 `i` を VP `i` へ置き、VP・SP・USP・スラブは同じ番号へ置く。ブロックは製品の数より 1 つ多く、空なのは最後の VP だけである。
最後の SP・USP・スラブは、その空の VP だけを持つ。次の表の「変えたこと」を、その上に当てる。

この表の行は、`coverage_data.rs` の作り方と同じ文である。`tools/np-bench/tests/coverage_data.rs` が一致を確かめる。

| ファイル | 出発点 | 変えたこと | 狙う制約・手 |
|---|---|---|---|
| `defray_rows_cut.txt` | small_100_10 | 切り揃えの行のうち、幅の下限が 1,300 以上の行を空にする (上限を下限と同じにする) | 制約 `sp_has_defray_row` |
| `defray_weight_cap.txt` | small_100_10 | 切り揃えの重さの上限 `defray_weight_max` を、全ての行で 80 にする | 制約 `sp_weight_within_defray` |
| `order_width_cap.txt` | small_100_10 | 注文の幅の上限 `width_up` を、全ての注文で 1,400 にする | 制約 `sp_width_in_order_range` |
| `order_weight_cap.txt` | small_100_10 | 注文の重さの上限 `weight_up` を、全ての注文で 80 にする | 制約 `sp_weight_within_order` |
| `usplen_rows_cut.txt` | small_100_10 | USP の長さの行のうち、幅の下限が 1,300 以上の行を空にする | 制約 `vp_has_usplen_row` |
| `furnace_rows_cut.txt` | small_100_10 | 炉の行のうち、幅の下限が 1,300 以上の行を空にする | 制約 `slab_has_furnace_row` |
| `furnace_length_cap.txt` | small_100_10 | 炉の行のうち、幅の下限が 1,300 以上の行の長さの上限 `furnace_length_up` を 100 にする | 制約 `slab_length_within_furnace` |
| `furnace_weight_cap.txt` | small_100_10 | 炉の重さの上限 `furnace_weight_up` を、全ての行で 450 にする | 制約 `slab_weight_within_furnace` |
| `hot_width_cap.txt` | small_100_10 | 注文の熱間の幅の上限 `hot_width_up` を、全ての注文で 1,400 にする | 制約 `slab_width_in_order_range` |
| `slab_conflicts.txt` | small_100_10 | 同じスラブに載せられない注文の対 `cant_slab` を足す (SP・USP の対に無い対だけ。`(first * 7 + second * 3) % 4 == 0` の対) | 制約 `slab_no_conflict` |
| `scattered_orders.txt` | small_100_10 | 注文ごとの表を散らす。幅の下限 `width_lo`・`hot_width_lo` を 600・620・640 に、`length_up` を 0.4〜1.0 倍に、`enter_side_up` を 3 注文に 1 つ立て、`weight_up` を 80〜120 にし、偶数番と次の注文の重力と厚みの許容を同じにし、面削り `face_cut` を注文 1 は 0、注文 2 は 50 にする | 注文の集合の上の最大・最小・同値の選び方、炉の行の厚みの境 |
| `grid_widths.txt` | small_100_10 | 熱間の幅の表 `vo_hot_width` のうち、製品が 1 つの VP (取り数 1 で、注文と同じ幅) の行以外を、600・1,200・1,300・1,700・2,000 のどれかにし、幅の下限 `width_lo`・`hot_width_lo` を 600・620・640 に、`width_up`・`hot_width_up` を全ての注文で 2,000 にする | 幅の行の境 (`>` と `>=`)、注文の幅の範囲の境 |
| `integer_lengths.txt` | small_100_10 | 長さの表 (`aim_length`・`spare_length`・`heat_shrink`・`usp_length_min`・`length_lo`・`length_up`・`defray_length_max`・`defray_sp_length_min`) を 10 の倍数にし、`furnace_length_up` を 50 の倍数にする | 長さの丸め・上限との等しさ |
| `one_order_sp_width.txt` | small_100_10 | 製品を全て注文 0 にし、`width_up` を全ての注文で 1,000 に、`furnace_weight_up` を全ての行で 450 にする | 注文の集合が {0} のときの SP の幅の判定・スラブの重さの判定 |
| `one_order_slab_width.txt` | small_100_10 | 製品を全て注文 0 にし、`hot_width_up` を全ての注文で 1,000 にする | 注文の集合が {0} のときのスラブの幅の判定 |
| `short_vps.txt` | small_100_10 | 製品の狙いの長さ `aim_length` を 0.15〜0.3 倍 (10 の倍数) にする | VP が複数ある SP の、充填の VP の複製と選び方 |
| `scattered_furnace.txt` | small_100_10 | 炉の行ごとに、長さの上限 `furnace_length_up` を 3,500〜4,950 に、重さの上限 `furnace_weight_up` を 400〜780 に散らす | 炉の行の探索 (厚みと幅の条件) の取り違え |
| `one_order.txt` | large_100_10 | 製品を全て注文 0 にする。VP は 1 つの注文の製品だけを持つので、VP を解消する手・分ける手が通る状態が増える。VP の入れ替えは、同じ注文の製品を入れ替えない手なので、このデータでは引かれない | 手 `vp_dissolve`・`vp_split` |
| `two_orders.txt` | large_100_10 | 製品を注文 0 と 1 に交互に割り当てる。VP の入れ替えを引ける最小の注文の数で、VP の手が通る状態を足す | 手 `vp_swap`・`vp_dissolve` |

値は、初期解が実行可能なまま (評価器の構築が止まらない) で、その制約が破れる状態が数百出る値として、走らせて決めた。
境の幅など、値の意味は `coverage_data.rs` の定数の説明にある。
出発点は、制約に関わらない表が同じなら、どの構成でもよい。上限の表が違う 3 構成のうち、上限の緩い `large_100_10` を、VP の手を通すデータに使った
(試した範囲では、`medium_100_10` より、VP を解消する手が通る状態が多かった)。それ以外は `small_100_10` である。

## 作り直し方

```
cargo run -p np-bench -- coverage-data
```

作り方は `tools/np-bench/src/coverage_data.rs` にある。`tools/np-bench/tests/coverage_data.rs` が、このフォルダのファイルが作り方どおりであることを確かめる。
書き出した文は、読み込む側 (`../../src/instance.rs`) の逆で、既にある 6 構成のファイルを同じ文に書き戻せる (`tools/np-bench/tests/instance_text.rs`)。

## 試行の数と除外

データごとの試行の数 (Release。Debug は 1/10 にして、合格の判定は Release だけで行う) は、`tests/coverage.rs` の `COVERAGE_DATA` にある。
数が多いデータは、条件のマスに届く状態が少ないものである。理由はその定数の説明にある。
乱歩が届かないマスの除外と理由は、同じテストの `requirement` にある。除外したマスに届いたら、除外の理由が古いので、テストが落ちる。
表は、テストを `--nocapture` で走らせると出る。
