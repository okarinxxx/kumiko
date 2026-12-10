# 網羅のデータ

`evaluators/nested-partition/tests/coverage.rs` が読む。乱歩 (`kumiko::check::Walk`) が試した状態を、仕様の制約・目的の項・手ごとに数え、
データの組で合格の条件 (違反・成立・0 以外・実行可能が、それぞれ 10 状態以上) を満たすことを確かめる。

既にある 6 構成 (`../instances/`) だけでは、制約 21 本のうち 10 本が一度も破れない (表のデータの値が、破れる状態を作らない)。
そこで、既にある構成から出発して、制約ごとに「破れる状態に乱歩が届く」ように、上限・下限・表の値を詰めたデータを足す。
1 つのデータで変える値は 1 つだけにして、その制約が、ほかの制約と一緒でなく、それだけで破れた状態が出るようにする。
全ての制約を 1 つのデータで満たすことはしない。足し合わせた表で満たす。

合成のデータだけで、案件の識別子とデータは入っていない。形式は `../instances/` と同じ。

## 作り方

全てのデータで、製品を 100 個から 40 個に減らす (注文は 10、取り数の行は 30 のまま)。1 試行の仕様の全構築の費用が、製品の数にほぼ比例して減る。
初期解は、製品 `i` を VP `i`、VP・SP・USP・スラブは同じ番号へ置く (最後のブロックは空)。次の表の「変えたこと」を、その上に当てる。

| ファイル | 出発点 | 変えたこと | 破れるようにした制約 (または通るようにした手) |
|---|---|---|---|
| `defray_rows_cut.txt` | small_100_10 | 切り揃えの行のうち、幅の下限が 1,300 以上の行を空にする (上限を下限と同じにする) | `sp_has_defray_row` |
| `defray_weight_cap.txt` | small_100_10 | 切り揃えの重さの上限 `defray_weight_max` を、全ての行で 80 にする | `sp_weight_within_defray` |
| `order_width_cap.txt` | small_100_10 | 注文の幅の上限 `width_up` を、全ての注文で 1,400 にする | `sp_width_in_order_range` |
| `order_weight_cap.txt` | small_100_10 | 注文の重さの上限 `weight_up` を、全ての注文で 80 にする | `sp_weight_within_order` |
| `usplen_rows_cut.txt` | small_100_10 | USP の長さの行のうち、幅の下限が 1,300 以上の行を空にする | `vp_has_usplen_row` |
| `furnace_rows_cut.txt` | small_100_10 | 炉の行のうち、幅の下限が 1,300 以上の行を空にする | `slab_has_furnace_row` |
| `furnace_length_cap.txt` | small_100_10 | 炉の行のうち、幅の下限が 1,300 以上の行の長さの上限 `furnace_length_up` を 100 にする | `slab_length_within_furnace` |
| `furnace_weight_cap.txt` | small_100_10 | 炉の重さの上限 `furnace_weight_up` を、全ての行で 450 にする | `slab_weight_within_furnace` |
| `hot_width_cap.txt` | small_100_10 | 注文の熱間の幅の上限 `hot_width_up` を、全ての注文で 1,400 にする | `slab_width_in_order_range` |
| `slab_conflicts.txt` | small_100_10 | 同じスラブに載せられない注文の対 `cant_slab` を足す (SP・USP の対に無い対だけ。`(first * 7 + second * 3) % 4 == 0` の対) | `slab_no_conflict` |
| `one_order.txt` | large_100_10 | 製品を全て注文 0 にする。VP は 1 つの注文の製品だけを持つ (`vp_single_order_with_type`) ので、VP を解消する手・分ける手が通る状態が増える。VP の入れ替え (`vp_swap`) は、同じ注文の製品を入れ替えない手なので、このデータでは引かれない | `vp_dissolve`・`vp_split` を実行可能にする |
| `two_orders.txt` | large_100_10 | 製品を注文 0 と 1 に交互に割り当てる。VP の入れ替えを引ける最小の注文の数で、VP の手が通る状態を足す | `vp_dissolve` の実行可能の数を足す |

値 (1,300・1,400・80・450・100) は、初期解が実行可能なまま (評価器の構築が止まらない)、その制約が破れる状態が数百出る値として、走らせて決めた。
出発点は、制約に関わらない表が同じなら、どの構成でもよい。上限の表が違う 3 構成のうち、上限の緩い `large_100_10` を、VP の手を通すデータに使った
(試した範囲では、`medium_100_10` より、VP を解消する手が通る状態が多かった)。それ以外は `small_100_10` である。

## 作り直し方

```
cargo run -p np-bench -- coverage-data
```

作り方は `tools/np-bench/src/coverage_data.rs` にある。`tools/np-bench/tests/coverage_data.rs` が、このフォルダのファイルが作り方どおりであることを確かめる。
書き出した文は、読み込む側 (`../../src/instance.rs`) の逆で、既にある 6 構成のファイルを同じ文に書き戻せる (`tools/np-bench/tests/instance_text.rs`)。

## 試行の数

テストが、データごとに乱歩を回す試行の数 (Release)。Debug は 1/10 にして、合格の判定は Release だけで行う。

| データ | 試行 | 理由 |
|---|---|---|
| 上の表の 10 個 (`one_order`・`two_orders` 以外) | 3,000 | 破れる制約が 1 本ずつなので、破れる状態は数百ある |
| `one_order` | 12,000 | VP を解消する手は引く確率が低く (試行の 0.4%)、通る率も低いので、10 状態に届くまで多く要る |
| `two_orders` | 6,000 | 同上 |

## 除外

乱歩が届かないマスは、除外として理由を書く。除外したマスに届いたら、除外の理由が古いので、テストが落ちる。

| マス | 理由 |
|---|---|
| 制約 `usp_has_orders` の違反 | USP が生きるには生きた SP が、SP が生きるには生きた VP が要り、生きた VP は注文を持つ。USP の注文の集合は SP の注文の集合の和なので、生きた USP の注文の集合は空にならず、代表の注文が必ずある。データの値を変えても、破れない |
