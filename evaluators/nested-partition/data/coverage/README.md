# 網羅のデータ

`evaluators/nested-partition/tests/coverage.rs` が読む。乱歩 (`kumiko::check::Walk`) が試した状態を、仕様の制約・目的の項・手ごとに数え、
データの組で合格の条件 (`kumiko::check::Requirement` の説明を読む) を満たすことを確かめる。

既にある 6 構成 (`../instances/`) だけでは、一度も破れない制約と、破れてもその制約だけが破れた状態の無い制約が残る
(名前と数は、`tests/coverage.rs` の `g3_the_generator_data_alone_fail_naming_the_constraints_never_broken` が固定している)。
そこで、既にある構成から出発して、制約ごとに「破れる状態に乱歩が届く」ように、上限・下限・表の値を詰めたデータを足す。
表の最初の 10 行 (`defray_rows_cut` から `slab_conflicts`) は、制約を狙う。1 つのデータで変える値は 1 つだけにして、その制約が、
ほかの制約と一緒でなく、それだけで破れた状態が出るようにする。出たかどうかは、表の「単独の違反」の列で確かめる。
それ以降の行は、評価器の誤り (変異) を、照合が捕まえられる状態を足すためのデータで、複数の値を変える。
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
| `scattered_orders.txt` | small_100_10 | 注文ごとの表を散らす。幅の下限 `width_lo`・`hot_width_lo` を 600・620・640 に、`length_up` を 0.4〜1.0 倍に、`enter_side_up` を、番号から決まる注文 (10 注文のうち 4 つ) で立て、`weight_up` を 80〜120 にし、偶数番と次の注文の重力と厚みの許容を同じにし、面削り `face_cut` を注文 1 は 0、注文 2 は 50 にする | 注文の集合の上の最大・最小・同値の選び方、炉の行の厚みの境 |
| `grid_widths.txt` | small_100_10 | 熱間の幅の表 `vo_hot_width` のうち、製品が 1 つの VP (取り数 1 で、その行の注文の列) 以外を、600・1,200・1,300・1,700・2,000 のどれかにし、幅の下限 `width_lo`・`hot_width_lo` を 600・620・640 に、`width_up`・`hot_width_up` を全ての注文で 2,000 にする | 幅の行の境 (`>` と `>=`)、注文の幅の範囲の境 |
| `integer_lengths.txt` | small_100_10 | 長さの表 (`aim_length`・`spare_length`・`heat_shrink`・`usp_length_min`・`length_lo`・`length_up`・`defray_length_max`・`defray_sp_length_min`) を 10 の倍数にし、`furnace_length_up` を 50 の倍数にする | 長さの丸め・上限との等しさ |
| `one_order_sp_width.txt` | small_100_10 | 製品を全て注文 0 にし、`width_up` を全ての注文で 1,000 に、`furnace_weight_up` を全ての行で 450 にする | 注文の集合が {0} のときの SP の幅の判定・スラブの重さの判定 |
| `one_order_slab_width.txt` | small_100_10 | 製品を全て注文 0 にし、`hot_width_up` を全ての注文で 1,000 にする | 注文の集合が {0} のときのスラブの幅の判定 |
| `short_vps.txt` | small_100_10 | 製品の狙いの長さ `aim_length` を 0.15〜0.3 倍 (10 の倍数) にする | VP が複数ある SP の、充填の VP の複製と選び方 |
| `scattered_furnace.txt` | small_100_10 | 炉の行ごとに、長さの上限 `furnace_length_up` を 3,500〜4,950 に、重さの上限 `furnace_weight_up` を 400〜780 に散らす | 炉の行の探索 (厚みと幅の条件) の取り違え |
| `one_order.txt` | large_100_10 | 製品を全て注文 0 にする。VP は 1 つの注文の製品だけを持つので、VP を解消する手・分ける手が通る状態が増える。VP の入れ替えは、同じ注文の製品を入れ替えない手なので、このデータでは引かれない | 手 `vp_dissolve`・`vp_split` |
| `two_orders.txt` | large_100_10 | 製品を注文 0 と 1 に交互に割り当てる。VP の入れ替えを引ける最小の注文の数で、VP の手が通る状態を足す | 手 `vp_swap`・`vp_dissolve` |
| `boundary_rows.txt` | small_100_10 | 全ての注文の面削り `face_cut` を 0 にし、取り数 1 の VP の熱間の幅を注文 0 は 1,000、注文 1 は 1,300、注文 2 以降は 640 + 20 × 注文 にし、注文 0 の `width_lo` を 1,000 にする。炉の行 (厚みの組ごと) と USP の長さの行 (注文の集合の組ごと) を逆順にし、厚みの上限が 500 の炉の行、幅の下限が 1,400 の厚み 500 の炉の行、幅の下限が 1,000 の USP の長さの行を、実行不能な値 (長さの上限 100、`usplen_normal`・`usplen_single` を 100) にする | 炉の行・USP の長さの行・注文の幅の範囲の、境の値で別の行に当たる誤り |
| `tight_caps.txt` | small_100_10 | 熱収縮 `heat_shrink` と余りの長さ `spare_length` を 10 の倍数にし、初期解で使われる行の上限 (切り揃えの長さ `defray_length_max`・切り揃えの重さ `defray_weight_max`・注文の重さ `weight_up`・USP の長さの `usplen_normal` と `usplen_single`・炉の重さ `furnace_weight_up`) を、初期解でその制約が破れない最小の値にする。初期解で使われず詰められない USP の長さの行も、`usplen_normal` と `usplen_single` を大きい方にそろえる | 長さ・重さが上限とちょうど等しいときの比べ (制約 `sp_length_within_defray`・`sp_weight_within_defray`・`sp_weight_within_order`・`usp_length_within_max`・`slab_weight_within_furnace`) |
| `unsorted_start.txt` | small_100_10 | 初期解の VP 0 を、製品 10 と 0 を (この降順で) 持つ VP にする。VP 10 は空になる | 初期の分割のブロックの中が昇順でない入力 |
| `edge_lengths.txt` | small_100_10 | 全ての注文を、狙いの長さ 1,000・余り 100・熱収縮 20・熱間の幅 1,050・面削り 0 にそろえ、上限の表を大きくする。注文 0 は SP の長さの隙間 0 と余地 1、注文 1・2 は USP の隙間が増分の 1 倍・2 倍、注文 2 は USP の余地 1、注文 3・5 はスラブの隙間が 0・増分の 1 倍、注文 4 は長さの対応が無く、注文 7 の USP 2 つが 1 つのスラブに載る | 長さの丸め・複製の数の境 (SP・USP・スラブの隙間と余地)、長さの対応が無い注文 |
| `edge_ties.txt` | small_100_10 | edge_lengths と共通のそろえ (`normalize`。全ての注文を同じ値にする部分だけで、注文ごとの値は含まない) の後に、充填の選びが同値になる組を初期解に置く。1 つの SP に、注文 0 の VP (製品 1 つ、狙いの長さ 1,000) と注文 1 の VP (製品 3 つ、狙いの長さ 3,000)。1 つの USP に、注文 2 の SP (長さ 1,100) と注文 3 の SP (製品 2 つ、長さ 2,200)。1 つのスラブに、注文 4 の USP (体積 441) と注文 5 の USP (製品 2 つ、体積 882) | 充填の VP・SP・USP の選び (1 本あたりの製品の数が等しいとき、先のものを選ぶ) |
| `edge_micro.txt` | small_100_10 | edge_lengths と共通のそろえ (`normalize`。全ての注文を同じ値にする部分だけで、注文ごとの値は含まない) の後に、全ての注文の `one_sp` を偽にし、注文 0 の狙いの長さを 1e-6、余りを 0、長さの下限を 1 にする。SP の隙間がちょうど -1e-6 になる | 長さの比べの許容 1e-6 ちょうどの隙間 |
| `one_order_tight_weight.txt` | small_100_10 | 製品を全て注文 0 にし、本数の上限 `count_limit` を全ての行で 1 にして、炉の重さの上限 `furnace_weight_up` を、初期解で制約 `slab_weight_within_furnace` が破れない最小の値にする | 注文の集合が {0} のスラブの、炉の重さの上限の判定 |
| `no_count_row.txt` | small_100_10 | 本数の行の幅の下限 `count_width_lo` を、全ての行で 100,000 にする (どの USP も、本数の行に当たらない) | 本数の上限が決まらないスラブ (複製の数が決まらない) |
| `mixed_width_lo_sp.txt` | small_100_10 | SP の注文の幅の下限 `width_lo` を、偶数番の注文は 600、奇数番の注文は 1,100 にし、取り数 1 の VP の熱間の幅を偶数番は 700、奇数番は 1,200 にする。偶数番の注文と同じスラブに載る奇数番の注文の熱間の幅は 700 (`align_width` の対応と熱間の幅の表) | 注文の集合の下限を最大で決める SP の幅の判定 (制約 `sp_width_in_order_range`) |
| `mixed_width_lo_slab.txt` | small_100_10 | mixed_width_lo_sp と同じ作りで、変えるのは SP の `width_lo` でなくスラブの熱間の幅の下限 `hot_width_lo` | 注文の集合の下限を最大で決めるスラブの幅の判定 (制約 `slab_width_in_order_range`) |

最初の 10 行の値は、初期解が実行可能なまま (評価器の構築が止まらない) で、その制約が破れる状態が数百出る値として、走らせて決めた。
それ以降の行の値は、各行の「変えたこと」と、`tools/np-bench/src/edge_data.rs` の説明のとおりに決めた。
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
