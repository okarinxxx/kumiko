//! 手書きの評価器の本体。手が触れたスラブの量を局所の配列で一から計算し直し、スラブごとの要約だけを差し替える。
//! 式の順と値の無い場合の扱いは、仕様 (`model.rs`) の宣言と同じにする。

use crate::instance::Instance;
use crate::moves::Transfer;

type OD = Option<f64>;
type OI = Option<i64>;
type OU = Option<u32>;

const JOUTORI_MAX: u32 = 3;
const ROUND_UNIT: f64 = 10.0;
const SLAB_ROUND_UNIT: f64 = 50.0;
const GRAVITY: f64 = 2.7;
const SUM_SLACK: f64 = 1e-6;
const NO_UPPER_LIMIT: f64 = 1.0e9;
const SURPLUS_WEIGHT: f64 = 1.0;
const LOWER_BOUND_WEIGHT: f64 = 50.0;

/// std::max(a, b) / std::min(a, b) と同じ選び方 (同値なら左)。
#[inline(always)]
fn cmax(a: f64, b: f64) -> f64 {
    if a < b { b } else { a }
}
#[inline(always)]
fn cmin(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}

/// 二項の Max / Min (どちらかが None なら None、同値なら左)
#[inline(always)]
fn max2(a: OD, b: OD) -> OD {
    match (a, b) {
        (Some(x), Some(y)) => Some(if y > x { y } else { x }),
        _ => None,
    }
}
#[inline(always)]
fn min2(a: OD, b: OD) -> OD {
    match (a, b) {
        (Some(x), Some(y)) => Some(if y < x { y } else { x }),
        _ => None,
    }
}

/// マスクの立っているビットを昇順に出す。
#[derive(Clone, Copy)]
struct Bits(u64);
impl Iterator for Bits {
    type Item = u32;
    #[inline(always)]
    fn next(&mut self) -> Option<u32> {
        if self.0 == 0 {
            None
        } else {
            let o = self.0.trailing_zeros();
            self.0 &= self.0 - 1;
            Some(o)
        }
    }
}

/// 注文の集合の上の ArgMin (昇順、None を飛ばす、同値なら小さいキー)
#[inline(always)]
fn arg_min_orders(mask: u64, get: impl Fn(u32) -> OD) -> OU {
    let mut best: OU = None;
    let mut bv = 0.0;
    for o in Bits(mask) {
        let Some(v) = get(o) else { continue };
        if best.is_none() || v < bv {
            best = Some(o);
            bv = v;
        }
    }
    best
}

#[inline(always)]
fn cant_any(mask: u64, cant: &[u64]) -> bool {
    let mut any = false;
    for o in Bits(mask) {
        any = any || (cant[o as usize] & mask) != 0;
    }
    any
}

#[inline(always)]
fn alloy_count(mask: u64, alloy: &[u32]) -> u32 {
    let mut seen = 0u32;
    for o in Bits(mask) {
        seen |= 1u32 << alloy[o as usize];
    }
    seen.count_ones()
}

#[derive(Clone, Copy, Default)]
pub struct Sums {
    volume: f64,
    setup: f64,
    penalty: f64,
    pieces: i64,
}

struct UndoMove {
    level: u8,
    element: u32,
    from: u32,
    to: u32,
}

struct UndoSummary {
    slab: u32,
    old: Sums,
}

// 局所の配列 (スラブの中の位置で引く)
#[derive(Default)]
#[allow(dead_code)]
struct VpL {
    id: u32,
    sp: u32,
    order: OU,
    vo: OU,
    width_order: OU,
    length_order: OU,
    live: bool,
    joutori: OI,
    hot_width: OI,
    usplen_normal: OI,
    usplen_single: OI,
    aim_length: OD,
    pieces_per_mm: OD,
}

#[derive(Default)]
#[allow(dead_code)]
struct SpL {
    id: u32,
    usp: u32,
    vp_begin: u32,
    vp_end: u32,
    orders: u64,
    live_count: i64,
    copies: i64,
    pieces: i64,
    thick_order: OU,
    aim_thick_order: OU,
    filler_vp: OU,
    defray_row: OU,
    thick: OD,
    blade: OD,
    spare: OD,
    base: OD,
    step: OD,
    length_min: OD,
    length_max: OD,
    length: OD,
    weight: OD,
    width: OI,
    live: bool,
}

#[derive(Default)]
#[allow(dead_code)]
struct UspL {
    id: u32,
    sp_begin: u32,
    sp_end: u32,
    orders: u64,
    live_count: i64,
    copies: i64,
    filler_sp: OU,
    length_min: OD,
    hot: OD,
    cold_volume_opt: OD,
    cold_volume: f64,
    width: OI,
    count_limit: OI,
    pieces: OI,
    live: bool,
}

/// 問題の定数 (構築の後は変わらない)
struct Tables {
    orders: usize,
    unit: f64,
    total_demand: i64,
    order_of_product: Vec<u32>,
    aim_length: Vec<f64>,
    aim_thick: Vec<f64>,
    thick_tol: Vec<f64>,
    gravity: Vec<f64>,
    heat_shrink: Vec<f64>,
    spare_length: Vec<f64>,
    blade: Vec<f64>,
    length_lo: Vec<f64>,
    length_up: Vec<f64>,
    weight_up: Vec<f64>,
    usp_length_min: Vec<f64>,
    alloy: Vec<u32>,
    width_lo: Vec<i64>,
    width_up: Vec<i64>,
    hot_width_lo: Vec<i64>,
    hot_width_up: Vec<i64>,
    face_cut: Vec<i64>,
    one_sp: Vec<bool>,
    enter_side_up: Vec<bool>,
    cant_sp: Vec<u64>,
    cant_usp: Vec<u64>,
    cant_slab: Vec<u64>,
    align_thick: Vec<OD>,
    align_width: Vec<OD>,
    align_length: Vec<OD>,
    vo_joutori: Vec<i64>,
    vo_hot_width: Vec<OI>,
    defray_mask: Vec<u64>,
    defray_width_lo: Vec<i64>,
    defray_width_up: Vec<i64>,
    defray_length_max: Vec<f64>,
    defray_weight_max: Vec<f64>,
    defray_sp_length_min: Vec<OD>,
    usplen_mask: Vec<u64>,
    usplen_width_lo: Vec<i64>,
    usplen_width_up: Vec<i64>,
    usplen_normal: Vec<i64>,
    usplen_single: Vec<i64>,
    furnace_thick_lo: Vec<i64>,
    furnace_thick_up: Vec<i64>,
    furnace_width_lo: Vec<i64>,
    furnace_width_up: Vec<i64>,
    furnace_length_lo: Vec<i64>,
    furnace_length_up: Vec<i64>,
    furnace_weight_up: Vec<f64>,
    count_alloys: Vec<Option<u64>>,
    count_width_lo: Vec<OI>,
    count_width_up: Vec<OI>,
    count_limit: Vec<i64>,
}

pub struct Hand {
    tab: Tables,
    blocks: usize,
    parent: [Vec<u32>; 4],
    kids: [Vec<Vec<u32>>; 4],
    summary: Vec<Sums>,
    totals: Sums,
    saved_totals: Sums,
    dirty: Vec<u32>,
    undo_moves: Vec<UndoMove>,
    undo_summaries: Vec<UndoSummary>,
    vps: Vec<VpL>,
    sps: Vec<SpL>,
    usps: Vec<UspL>,
}

impl Hand {
    pub fn new(inst: &Instance) -> Self {
        let n = inst.products;
        let blocks = n + 1;
        let orders = inst.orders;
        assert!(orders <= 64, "hand: 注文は 64 まで");
        assert!(
            inst.alloy.iter().all(|&alloy| alloy < 32),
            "hand: 合金の番号は 31 まで"
        );
        // 取り数の行を「注文 × 3 + 取り数 − 1」で引くので、表がその並びでないインスタンスは、仕様と違う行を引く。
        let per_order = JOUTORI_MAX as usize;
        assert!(
            inst.vo_types == orders * per_order
                && (0..inst.vo_types).all(|vo| {
                    inst.vo_order[vo] == vo / per_order
                        && inst.vo_joutori[vo] == (vo % per_order) as i64 + 1
                }),
            "hand: 取り数の表は、注文ごとに取り数 1・2・3 の 3 行が、この順に並ぶ形だけ"
        );
        let cant_mask = |m: &[i64]| -> Vec<u64> {
            (0..orders)
                .map(|o| {
                    let mut bits = 0u64;
                    for j in 0..orders {
                        if m[o * orders + j] > 0 && j != o {
                            bits |= 1u64 << j;
                        }
                    }
                    bits
                })
                .collect()
        };
        let tab = Tables {
            orders,
            unit: inst.unit,
            total_demand: inst.demand.iter().sum(),
            order_of_product: inst.order_of_product.iter().map(|&o| o as u32).collect(),
            aim_length: inst.aim_length.clone(),
            aim_thick: inst.aim_thick.clone(),
            thick_tol: inst.thick_tol.clone(),
            gravity: inst.gravity.clone(),
            heat_shrink: inst.heat_shrink.clone(),
            spare_length: inst.spare_length.clone(),
            blade: inst.blade.clone(),
            length_lo: inst.length_lo.clone(),
            length_up: inst.length_up.clone(),
            weight_up: inst.weight_up.clone(),
            usp_length_min: inst.usp_length_min.clone(),
            alloy: inst.alloy.iter().map(|&a| a as u32).collect(),
            width_lo: inst.width_lo.clone(),
            width_up: inst.width_up.clone(),
            hot_width_lo: inst.hot_width_lo.clone(),
            hot_width_up: inst.hot_width_up.clone(),
            face_cut: inst.face_cut.clone(),
            one_sp: inst.one_sp.clone(),
            enter_side_up: inst.enter_side_up.clone(),
            cant_sp: cant_mask(&inst.cant_sp),
            cant_usp: cant_mask(&inst.cant_usp),
            cant_slab: cant_mask(&inst.cant_slab),
            align_thick: inst.align_thick.clone(),
            align_width: inst.align_width.clone(),
            align_length: inst.align_length.clone(),
            vo_joutori: inst.vo_joutori.clone(),
            vo_hot_width: inst.vo_hot_width.clone(),
            defray_mask: inst.defray_mask.clone(),
            defray_width_lo: inst.defray_width_lo.clone(),
            defray_width_up: inst.defray_width_up.clone(),
            defray_length_max: inst.defray_length_max.clone(),
            defray_weight_max: inst.defray_weight_max.clone(),
            defray_sp_length_min: inst.defray_sp_length_min.clone(),
            usplen_mask: inst.usplen_mask.clone(),
            usplen_width_lo: inst.usplen_width_lo.clone(),
            usplen_width_up: inst.usplen_width_up.clone(),
            usplen_normal: inst.usplen_normal.clone(),
            usplen_single: inst.usplen_single.clone(),
            furnace_thick_lo: inst.furnace_thick_lo.clone(),
            furnace_thick_up: inst.furnace_thick_up.clone(),
            furnace_width_lo: inst.furnace_width_lo.clone(),
            furnace_width_up: inst.furnace_width_up.clone(),
            furnace_length_lo: inst.furnace_length_lo.clone(),
            furnace_length_up: inst.furnace_length_up.clone(),
            furnace_weight_up: inst.furnace_weight_up.clone(),
            count_alloys: inst.count_alloys.clone(),
            count_width_lo: inst.count_width_lo.clone(),
            count_width_up: inst.count_width_up.clone(),
            count_limit: inst.count_limit.clone(),
        };
        let mut parent: [Vec<u32>; 4] = [
            vec![0; n],
            vec![0; blocks],
            vec![0; blocks],
            vec![0; blocks],
        ];
        let mut kids: [Vec<Vec<u32>>; 4] = std::array::from_fn(|l| {
            inst.partition[l]
                .iter()
                .map(|block| block.iter().map(|&e| e as u32).collect())
                .collect()
        });
        for (l, level) in kids.iter_mut().enumerate() {
            for (b, block) in level.iter_mut().enumerate() {
                block.sort_unstable();
                for &e in block.iter() {
                    parent[l][e as usize] = b as u32;
                }
            }
        }
        let mut ev = Hand {
            tab,
            blocks,
            parent,
            kids,
            summary: vec![Sums::default(); blocks],
            totals: Sums::default(),
            saved_totals: Sums::default(),
            dirty: Vec::new(),
            undo_moves: Vec::new(),
            undo_summaries: Vec::new(),
            vps: Vec::new(),
            sps: Vec::new(),
            usps: Vec::new(),
        };
        for s in 0..blocks {
            let mut x = Sums::default();
            assert!(
                ev.eval(s as u32, &mut x),
                "hand: 初期解がハード制約に違反しています"
            );
            ev.summary[s] = x;
            ev.add_summary(x, 1);
        }
        ev
    }

    /// 手を当てて評価する。ハード制約を全て満たせば目的関数値を返す。
    /// 実行不能 (`None`) でも状態は「手を当てた後」のままで、呼び出し側が必ず rollback を呼ぶ。
    pub fn try_move(&mut self, trial: &[Transfer]) -> Option<f64> {
        self.saved_totals = self.totals;
        self.dirty.clear();
        for t in trial {
            let l = t.level as usize;
            let from = self.parent[l & 3][t.element as usize];
            self.undo_moves.push(UndoMove {
                level: t.level,
                element: t.element,
                from,
                to: t.to_block,
            });
            let s_from = self.slab_of_block(l, from);
            self.mark_dirty(s_from);
            let s_to = self.slab_of_block(l, t.to_block);
            self.mark_dirty(s_to);
            self.move_element(l, t.element, from, t.to_block);
        }
        for i in 0..self.dirty.len() {
            let s = self.dirty[i];
            let mut next = Sums::default();
            if !self.eval(s, &mut next) {
                return None;
            }
            let old = self.summary[s as usize];
            self.undo_summaries.push(UndoSummary { slab: s, old });
            self.add_summary(old, -1);
            self.summary[s as usize] = next;
            self.add_summary(next, 1);
        }
        Some(self.objective(&self.totals))
    }

    pub fn commit(&mut self) {
        self.undo_moves.clear();
        self.undo_summaries.clear();
    }

    pub fn rollback(&mut self) {
        for u in self.undo_summaries.iter().rev() {
            self.summary[u.slab as usize] = u.old;
        }
        self.totals = self.saved_totals;
        for i in (0..self.undo_moves.len()).rev() {
            let (level, element, from, to) = {
                let u = &self.undo_moves[i];
                (u.level as usize, u.element, u.from, u.to)
            };
            self.move_element(level, element, to, from);
        }
        self.undo_moves.clear();
        self.undo_summaries.clear();
    }

    /// 確定した状態を一から評価し直す。実行可能なら、差分で持つ合計と要約を一からの値に合わせ直す。
    /// 合計はスラブの昇順に足す。実行不能なら `None` を返し、状態は変えない。
    pub fn full_evaluate(&mut self) -> Option<f64> {
        let mut fresh = Vec::with_capacity(self.blocks);
        let mut totals = Sums::default();
        for s in 0..self.blocks {
            let mut x = Sums::default();
            if !self.eval(s as u32, &mut x) {
                return None;
            }
            totals.volume += x.volume;
            totals.setup += x.setup;
            totals.penalty += x.penalty;
            totals.pieces += x.pieces;
            fresh.push(x);
        }
        self.summary = fresh;
        self.totals = totals;
        Some(self.objective(&totals))
    }

    /// 段 `level` の、要素ごとの属するブロック。手を当てた後の状態も映す。
    pub fn blocks_of(&self, level: usize) -> &[u32] {
        &self.parent[level]
    }

    /// 熱い関数の番地 (配置の複製が効いているかを見るため)
    pub fn probe_addr() -> usize {
        eval_slab as *const () as usize
    }

    #[inline(always)]
    fn objective(&self, t: &Sums) -> f64 {
        let surplus = (t.pieces - self.tab.total_demand) as f64;
        t.volume
            + 0.01 * t.setup
            + SURPLUS_WEIGHT * self.tab.unit * surplus
            + LOWER_BOUND_WEIGHT * self.tab.unit * t.penalty
    }

    #[inline(always)]
    fn add_summary(&mut self, s: Sums, sign: i32) {
        self.totals.volume += sign as f64 * s.volume;
        self.totals.setup += sign as f64 * s.setup;
        self.totals.penalty += sign as f64 * s.penalty;
        self.totals.pieces += sign as i64 * s.pieces;
    }

    #[inline(always)]
    fn slab_of_block(&self, level: usize, mut b: u32) -> u32 {
        for l in level + 1..4 {
            b = self.parent[l & 3][b as usize];
        }
        b
    }

    #[inline(always)]
    fn mark_dirty(&mut self, s: u32) {
        if !self.dirty.contains(&s) {
            self.dirty.push(s);
        }
    }

    #[inline(always)]
    fn move_element(&mut self, level: usize, e: u32, from: u32, to: u32) {
        let a = &mut self.kids[level & 3][from as usize];
        let i = a.partition_point(|&x| x < e);
        a.remove(i);
        let b = &mut self.kids[level & 3][to as usize];
        let j = b.partition_point(|&x| x < e);
        b.insert(j, e);
        self.parent[level & 3][e as usize] = to;
    }

    #[inline(always)]
    fn eval(&mut self, s: u32, out: &mut Sums) -> bool {
        eval_slab(
            &self.tab,
            &self.kids,
            &mut self.vps,
            &mut self.sps,
            &mut self.usps,
            s,
            out,
        )
    }
}

fn eval_slab(
    tab: &Tables,
    kids: &[Vec<Vec<u32>>; 4],
    vps: &mut Vec<VpL>,
    sps: &mut Vec<SpL>,
    usps: &mut Vec<UspL>,
    s: u32,
    out: &mut Sums,
) -> bool {
    let orders = tab.orders;
    vps.clear();
    sps.clear();
    usps.clear();
    // 段 A: VP の基本量 (スラブによらない) と制約 vp_single_order_with_type。
    for &u in kids[3][s as usize].iter() {
        let mut ul = UspL {
            id: u,
            sp_begin: sps.len() as u32,
            ..UspL::default()
        };
        for &sp in kids[2][u as usize].iter() {
            let mut sl = SpL {
                id: sp,
                usp: usps.len() as u32,
                vp_begin: vps.len() as u32,
                ..SpL::default()
            };
            for &v in kids[1][sp as usize].iter() {
                let mut vl = VpL {
                    id: v,
                    sp: sps.len() as u32,
                    ..VpL::default()
                };
                let prods = &kids[0][v as usize];
                let count = prods.len() as i64;
                let mut single = true;
                if let Some(&p0) = prods.first() {
                    let o = tab.order_of_product[p0 as usize];
                    vl.order = Some(o);
                    for &p in prods.iter() {
                        single = single && tab.order_of_product[p as usize] == o;
                    }
                    if count <= JOUTORI_MAX as i64 {
                        let vo = o * JOUTORI_MAX + (count - 1) as u32;
                        vl.vo = Some(vo);
                        vl.joutori = Some(tab.vo_joutori[vo as usize]);
                    }
                }
                vl.live = vl.vo.is_some();
                if count > 0 && !(single && vl.vo.is_some()) {
                    return false; // vp_single_order_with_type
                }
                vps.push(vl);
            }
            sl.vp_end = vps.len() as u32;
            sps.push(sl);
        }
        ul.sp_end = sps.len() as u32;
        usps.push(ul);
    }
    // 段 B: 注文の集合と生死、注文だけで決まる制約。
    let mut slab_orders = 0u64;
    let mut slab_live_count = 0i64;
    for ul in usps.iter_mut() {
        for sl in sps[ul.sp_begin as usize..ul.sp_end as usize].iter_mut() {
            for v in vps[sl.vp_begin as usize..sl.vp_end as usize].iter() {
                if let Some(o) = v.order {
                    sl.orders |= 1u64 << o;
                }
                sl.live_count += v.live as i64;
            }
            sl.live = sl.live_count > 0;
            if cant_any(sl.orders, &tab.cant_sp) {
                return false; // sp_no_conflict
            }
            if alloy_count(sl.orders, &tab.alloy) > 2 {
                return false; // sp_alloys_at_most_two
            }
            ul.orders |= sl.orders;
            ul.live_count += sl.live as i64;
        }
        ul.live = ul.live_count > 0;
        if cant_any(ul.orders, &tab.cant_usp) {
            return false; // usp_no_conflict
        }
        if alloy_count(ul.orders, &tab.alloy) > 2 {
            return false; // usp_alloys_at_most_two
        }
        if ul.live && ul.orders == 0 {
            return false; // usp_has_orders
        }
        slab_orders |= ul.orders;
        slab_live_count += ul.live as i64;
    }
    let slab_live = slab_live_count > 0;
    if cant_any(slab_orders, &tab.cant_slab) {
        return false; // slab_no_conflict
    }
    if alloy_count(slab_orders, &tab.alloy) > 2 {
        return false; // slab_alloys_at_most_two
    }

    // 段 C: スラブの注文に依る VP の量と幅。
    let mut slab_hw: OI = None;
    for sl in sps.iter_mut() {
        for v in vps[sl.vp_begin as usize..sl.vp_end as usize].iter_mut() {
            if let Some(ord) = v.order {
                v.width_order = arg_min_orders(slab_orders, |o| {
                    tab.align_width[ord as usize * orders + o as usize]
                });
                v.length_order = arg_min_orders(slab_orders, |o| {
                    tab.align_length[ord as usize * orders + o as usize]
                });
            }
            if let Some(lo) = v.length_order {
                v.aim_length = Some(tab.aim_length[lo as usize]);
            }
            if let (Some(vo), Some(wo)) = (v.vo, v.width_order) {
                v.hot_width = tab.vo_hot_width[vo as usize * orders + wo as usize];
            }
            if let (Some(j), Some(al)) = (v.joutori, v.aim_length) {
                v.pieces_per_mm = Some(j as f64 / al);
            }
            if let Some(hw) = v.hot_width
                && sl.width.is_none_or(|w| hw > w)
            {
                sl.width = v.hot_width;
            }
        }
    }
    for ul in usps.iter_mut() {
        for sl in sps[ul.sp_begin as usize..ul.sp_end as usize].iter() {
            if let Some(w) = sl.width
                && ul.width.is_none_or(|x| w > x)
            {
                ul.width = sl.width;
            }
        }
        if let Some(w) = ul.width
            && slab_hw.is_none_or(|x| w > x)
        {
            slab_hw = ul.width;
        }
    }
    // slab_width_in_order_range
    if let Some(hw) = slab_hw
        && slab_orders != 0
    {
        let mut lo = i64::MIN;
        let mut up = i64::MAX;
        for o in Bits(slab_orders) {
            lo = lo.max(tab.hot_width_lo[o as usize]);
            up = up.min(tab.hot_width_up[o as usize]);
        }
        if hw < lo || hw > up {
            return false;
        }
    }
    // スラブの厚みと幅、炉の行 (slab_has_furnace_row)
    let mut face_cut = 0i64;
    if slab_orders != 0 {
        face_cut = i64::MIN;
        for o in Bits(slab_orders) {
            face_cut = face_cut.max(tab.face_cut[o as usize]);
        }
    }
    let slab_thick = (500i64 - 2i64 * face_cut) as f64;
    let slab_width = match slab_hw {
        Some(hw) => (hw + 100) as f64,
        None => 0.0,
    };
    let area = slab_thick * slab_width / 1.0e6;
    let thick_int = slab_thick as i64;
    let width_int = slab_width as i64;
    let furnace: Option<usize> = tab
        .furnace_thick_lo
        .iter()
        .zip(&tab.furnace_thick_up)
        .zip(&tab.furnace_width_lo)
        .zip(&tab.furnace_width_up)
        .position(|(((&tlo, &tup), &wlo), &wup)| {
            thick_int >= tlo && thick_int < tup && width_int > wlo && width_int <= wup
        });
    if slab_live && furnace.is_none() {
        return false; // slab_has_furnace_row
    }
    // VP の usplen の行 (vp_has_usplen_row)
    for v in vps.iter_mut() {
        let (Some(ord), Some(hw)) = (v.order, slab_hw) else {
            if v.live {
                return false;
            }
            continue;
        };
        let row = tab
            .usplen_mask
            .iter()
            .zip(&tab.usplen_width_lo)
            .zip(&tab.usplen_width_up)
            .position(|((&m, &lo), &up)| (m >> ord & 1) != 0 && hw > lo && hw <= up);
        if v.live && row.is_none() {
            return false; // vp_has_usplen_row
        }
        if let Some(r) = row {
            v.usplen_normal = Some(tab.usplen_normal[r]);
            v.usplen_single = Some(tab.usplen_single[r]);
        }
    }

    // 段 D: SP の長さと重さ。
    for sl in sps.iter_mut() {
        sl.thick_order = arg_min_orders(sl.orders, |o| Some(tab.thick_tol[o as usize]));
        if let Some(to) = sl.thick_order {
            sl.aim_thick_order = arg_min_orders(slab_orders, |o| {
                tab.align_thick[to as usize * orders + o as usize]
            });
        }
        if let Some(a) = sl.aim_thick_order {
            sl.thick = Some(tab.aim_thick[a as usize]);
        }
        // sp_width_in_order_range
        if let Some(hw) = slab_hw
            && sl.orders != 0
        {
            let mut lo = i64::MIN;
            let mut up = i64::MAX;
            for o in Bits(sl.orders) {
                lo = lo.max(tab.width_lo[o as usize]);
                up = up.min(tab.width_up[o as usize]);
            }
            if hw < lo || hw > up {
                return false;
            }
        }
        // 切り揃えの行 (sp_has_defray_row)
        if let (Some(to), Some(hw)) = (sl.thick_order, slab_hw) {
            sl.defray_row = tab
                .defray_mask
                .iter()
                .zip(&tab.defray_width_lo)
                .zip(&tab.defray_width_up)
                .position(|((&m, &lo), &up)| (m >> to & 1) != 0 && hw >= lo && hw < up)
                .map(|r| r as u32);
        }
        if sl.live && sl.defray_row.is_none() {
            return false; // sp_has_defray_row
        }
        let mut max_length_lo: OD = None;
        let mut min_length_up: OD = None;
        let mut min_weight_up: OD = None;
        if sl.orders != 0 {
            let mut b = f64::NEG_INFINITY;
            let mut sp = f64::NEG_INFINITY;
            let mut llo = f64::NEG_INFINITY;
            let mut lup = f64::INFINITY;
            let mut wup = f64::INFINITY;
            for o in Bits(sl.orders) {
                b = cmax(b, tab.blade[o as usize]);
                sp = cmax(sp, tab.spare_length[o as usize]);
                llo = cmax(llo, tab.length_lo[o as usize]);
                lup = cmin(lup, tab.length_up[o as usize]);
                wup = cmin(wup, tab.weight_up[o as usize]);
            }
            sl.blade = Some(b);
            sl.spare = Some(sp);
            max_length_lo = Some(llo);
            min_length_up = Some(lup);
            min_weight_up = Some(wup);
        }
        let mut sum_aim = 0.0;
        let mut sum_j = 0i64;
        let mut best_ppm: OD = None;
        for (off, v) in vps[sl.vp_begin as usize..sl.vp_end as usize]
            .iter()
            .enumerate()
        {
            if let Some(a) = v.aim_length {
                sum_aim += a;
            }
            if let Some(j) = v.joutori {
                sum_j += j;
            }
            if let Some(p) = v.pieces_per_mm
                && best_ppm.is_none_or(|bp| p < bp)
            {
                best_ppm = v.pieces_per_mm;
                sl.filler_vp = Some(sl.vp_begin + off as u32);
            }
        }
        let filler: Option<&VpL> = match sl.filler_vp {
            Some(k) => Some(&vps[k as usize]),
            None => None,
        };
        if let (Some(b), Some(sp)) = (sl.blade, sl.spare) {
            sl.base = Some(sum_aim + b * (sl.live_count - 1) as f64 + sp);
        }
        if let Some(fv) = filler
            && let (Some(al), Some(b)) = (fv.aim_length, sl.blade)
        {
            sl.step = Some(al + b);
        }
        if max_length_lo.is_some() {
            let mut dmin: OD = None;
            if let (Some(dr), Some(to)) = (sl.defray_row, sl.thick_order) {
                dmin = tab.defray_sp_length_min[dr as usize * orders + to as usize];
            }
            sl.length_min = max2(max_length_lo, Some(dmin.unwrap_or(0.0)));
            let cap = match sl.defray_row {
                Some(dr) => tab.defray_length_max[dr as usize],
                None => NO_UPPER_LIMIT,
            };
            sl.length_max = min2(Some(cap), min_length_up);
        }
        let mut gap: OD = None;
        let mut room: OD = None;
        if let (Some(lm), Some(base)) = (sl.length_min, sl.base) {
            gap = Some(((lm / ROUND_UNIT).ceil() - 1.0) * ROUND_UNIT - base);
        }
        if let (Some(lmax), Some(base), Some(step)) = (sl.length_max, sl.base, sl.step) {
            room = Some((lmax - ROUND_UNIT - base) / step);
        }
        let mut a: OD = Some(0.0);
        if let Some(g) = gap
            && g >= -SUM_SLACK
        {
            a = sl.step.map(|st| (g / st + SUM_SLACK).floor() + 1.0);
        }
        let b: OD = match room {
            Some(r) => max2(Some((r + SUM_SLACK).floor()), Some(0.0)),
            None => None,
        };
        let m = min2(a, b);
        sl.copies = match m {
            Some(x) => x as i64,
            None => 0,
        };
        if let (Some(base), Some(step)) = (sl.base, sl.step) {
            let raw = base + sl.copies as f64 * step;
            sl.length =
                Some(((raw - SUM_SLACK).ceil() / ROUND_UNIT - SUM_SLACK).ceil() * ROUND_UNIT);
        }
        if let (Some(t), Some(hw), Some(len)) = (sl.thick, slab_hw, sl.length) {
            sl.weight = Some(t * hw as f64 * len * GRAVITY / 1.0e6);
        }
        if let (Some(dr), Some(w)) = (sl.defray_row, sl.weight)
            && w > tab.defray_weight_max[dr as usize]
        {
            return false; // sp_weight_within_defray
        }
        if let (Some(dr), Some(len)) = (sl.defray_row, sl.length)
            && len > tab.defray_length_max[dr as usize]
        {
            return false; // sp_length_within_defray
        }
        if let (Some(w), Some(wup)) = (sl.weight, min_weight_up)
            && w > wup
        {
            return false; // sp_weight_within_order
        }
        sl.pieces = 0;
        if let Some(fv) = filler
            && let Some(j) = fv.joutori
        {
            sl.pieces = sum_j + sl.copies * j;
        }
    }

    // 段 E: USP の長さ。
    for ul in usps.iter_mut() {
        let thick_order = arg_min_orders(ul.orders, |o| Some(tab.thick_tol[o as usize]));
        let mut aim_thick_order: OU = None;
        if let Some(to) = thick_order {
            aim_thick_order = arg_min_orders(slab_orders, |o| {
                tab.align_thick[to as usize * orders + o as usize]
            });
        }
        let thick: OD = aim_thick_order.map(|a| tab.aim_thick[a as usize]);
        let mut heat: OD = None;
        let mut spare: OD = None;
        let mut rep_order: OU = None;
        let mut rep_g = 0.0;
        let mut has_enter = false;
        let mut one_sp = false;
        if ul.orders != 0 {
            let mut h = f64::NEG_INFINITY;
            let mut sp = f64::NEG_INFINITY;
            let mut lmin = f64::NEG_INFINITY;
            for o in Bits(ul.orders) {
                h = cmax(h, tab.heat_shrink[o as usize]);
                sp = cmax(sp, tab.spare_length[o as usize]);
                lmin = cmax(lmin, tab.usp_length_min[o as usize]);
                has_enter = has_enter || tab.enter_side_up[o as usize];
                one_sp = one_sp || tab.one_sp[o as usize];
                let g = tab.gravity[o as usize];
                if rep_order.is_none() || g > rep_g {
                    rep_order = Some(o);
                    rep_g = g;
                }
            }
            heat = Some(h);
            spare = Some(sp);
            ul.length_min = Some(lmin);
        }
        let mut normal: OI = None;
        let mut single: OI = None;
        let mut sum_len = 0.0;
        let mut sum_pieces = 0i64;
        let mut best_ppm: OD = None;
        for (off, sl) in sps[ul.sp_begin as usize..ul.sp_end as usize]
            .iter()
            .enumerate()
        {
            for v in vps[sl.vp_begin as usize..sl.vp_end as usize].iter() {
                if let Some(x) = v.usplen_normal
                    && normal.is_none_or(|n| x < n)
                {
                    normal = v.usplen_normal;
                }
                if let Some(x) = v.usplen_single
                    && single.is_none_or(|n| x < n)
                {
                    single = v.usplen_single;
                }
            }
            if let Some(len) = sl.length {
                sum_len += len;
            }
            sum_pieces += sl.pieces;
            if let Some(len) = sl.length {
                let ppm = sl.pieces as f64 / len;
                if best_ppm.is_none_or(|bp| ppm < bp) {
                    best_ppm = Some(ppm);
                    ul.filler_sp = Some(ul.sp_begin + off as u32);
                }
            }
        }
        let filler: Option<&SpL> = match ul.filler_sp {
            Some(i) => Some(&sps[i as usize]),
            None => None,
        };
        let mut length_max: OI = None;
        if has_enter {
            length_max = normal;
        } else if let (Some(n), Some(sg)) = (normal, single) {
            length_max = Some(if sg > n { sg } else { n });
        }
        let mut base: OD = None;
        if let (Some(h), Some(sp)) = (heat, spare) {
            base = Some(sum_len + h * ul.live_count as f64 + sp);
        }
        let filler_length: OD = match filler {
            Some(f) => f.length,
            None => None,
        };
        let per: OD = match (filler_length, heat) {
            (Some(fl), Some(h)) => Some(fl + h),
            _ => None,
        };
        let mut gap: OD = None;
        if one_sp {
            gap = Some(0.0);
        } else if let (Some(lm), Some(b)) = (ul.length_min, base) {
            gap = Some(lm - b);
        }
        let mut room: OD = None;
        if let (Some(lm), Some(b), Some(p)) = (length_max, base, per) {
            room = Some((lm as f64 - b) / p);
        }
        let mut a: OD = Some(0.0);
        if let Some(g) = gap
            && g > SUM_SLACK
        {
            a = per.map(|p| (g / p - SUM_SLACK).ceil());
        }
        let b: OD = match room {
            Some(r) => max2(Some((r + SUM_SLACK).floor()), Some(0.0)),
            None => None,
        };
        let m = min2(a, b);
        ul.copies = match m {
            Some(x) => x as i64,
            None => 0,
        };
        if let (Some(b), Some(p)) = (base, per) {
            ul.hot = Some(b + ul.copies as f64 * p);
        }
        let mut cold: OD = None;
        if let (Some(sp), Some(fl)) = (spare, filler_length) {
            cold = Some(sum_len + sp + ul.copies as f64 * fl);
        }
        if let (Some(hot), Some(lm)) = (ul.hot, length_max)
            && hot > lm as f64
        {
            return false; // usp_length_within_max
        }
        if one_sp && ul.live_count + ul.copies > 1 {
            return false; // usp_single_sp
        }
        if let Some(f) = filler {
            ul.pieces = Some(sum_pieces + ul.copies * f.pieces);
        }
        ul.cold_volume = match (slab_hw, cold, thick) {
            (Some(hw), Some(c), Some(t)) => hw as f64 * c * t / 1.0e6,
            _ => 0.0,
        };
        // 本数の行
        let rep_alloy: OU = rep_order.map(|o| tab.alloy[o as usize]);
        let rows = tab
            .count_alloys
            .iter()
            .zip(&tab.count_width_lo)
            .zip(&tab.count_width_up)
            .zip(&tab.count_limit);
        for (((&alloys, &wlo), &wup), &limit) in rows {
            if let Some(ca) = alloys
                && rep_alloy.is_none_or(|ra| (ca >> ra & 1) == 0)
            {
                continue;
            }
            if let Some(lo) = wlo
                && slab_hw.is_none_or(|hw| hw <= lo)
            {
                continue;
            }
            if let Some(up) = wup
                && slab_hw.is_none_or(|hw| hw >= up)
            {
                continue;
            }
            ul.count_limit = Some(limit);
            break;
        }
    }

    // 段 F: スラブ。
    let mut base_need = 0.0;
    let mut filler_usp: OU = None;
    let mut best_ppv: OD = None;
    let mut count_limit: OI = None;
    for (i, ul) in usps.iter().enumerate() {
        base_need += ul.cold_volume;
        if let Some(p) = ul.pieces {
            let ppv = p as f64 / ul.cold_volume;
            if best_ppv.is_none_or(|bp| ppv < bp) {
                best_ppv = Some(ppv);
                filler_usp = Some(i as u32);
            }
        }
        if let Some(cl) = ul.count_limit
            && count_limit.is_none_or(|x| cl < x)
        {
            count_limit = ul.count_limit;
        }
    }
    let length_min = cmax(
        3000.0,
        match furnace {
            Some(f) => tab.furnace_length_lo[f] as f64,
            None => 0.0,
        },
    );
    let gap = if !slab_live {
        -1.0
    } else {
        ((length_min / SLAB_ROUND_UNIT).ceil() - 1.0) * SLAB_ROUND_UNIT * area - base_need
    };
    let per: OD = filler_usp.map(|i| usps[i as usize].cold_volume);
    let room: OD = count_limit.map(|cl| (cl - slab_live_count) as f64);
    let mut a: OD = Some(0.0);
    if gap >= -SUM_SLACK {
        a = per.map(|p| (gap / p + SUM_SLACK).floor() + 1.0);
    }
    let b: OD = match room {
        Some(r) => max2(Some((r + SUM_SLACK).floor()), Some(0.0)),
        None => None,
    };
    let m = min2(a, b);
    let copies: i64 = match m {
        Some(x) => x as i64,
        None => 0,
    };
    if let Some(cl) = count_limit
        && slab_live_count + copies > cl
    {
        return false; // slab_usp_count_within_limit
    }
    let need = match per {
        Some(p) => base_need + copies as f64 * p,
        None => 0.0,
    };
    let length = if area > 0.0 {
        ((need / area - SUM_SLACK).ceil() / SLAB_ROUND_UNIT - SUM_SLACK).ceil() * SLAB_ROUND_UNIT
    } else {
        0.0
    };
    if let (true, Some(f)) = (slab_live, furnace) {
        if length > tab.furnace_length_up[f] as f64 {
            return false; // slab_length_within_furnace
        }
        if slab_orders != 0 {
            let mut g = f64::NEG_INFINITY;
            for o in Bits(slab_orders) {
                g = cmax(g, tab.gravity[o as usize]);
            }
            if need * g > tab.furnace_weight_up[f] {
                return false; // slab_weight_within_furnace
            }
        }
    }

    // 段 G: 目的関数の項。
    out.volume = slab_thick * slab_width * length / 1.0e6;
    out.setup = slab_live_count as f64;
    // 罰則は仕様の入れ子の和 (usp_penalty = Σ_sp 不足 + usp の不足、slab_penalty = Σ_usp usp_penalty + スラブの不足)。
    let mut usp_sum = 0.0;
    let mut pieces = 0i64;
    for (i, ul) in usps.iter().enumerate() {
        let mut usp_penalty = 0.0;
        let usp_mult = 1 + if filler_usp == Some(i as u32) {
            copies
        } else {
            0
        };
        for (off, sl) in sps[ul.sp_begin as usize..ul.sp_end as usize]
            .iter()
            .enumerate()
        {
            let j = ul.sp_begin + off as u32;
            let sp_mult = 1 + if ul.filler_sp == Some(j) {
                ul.copies
            } else {
                0
            };
            let total_mult = sp_mult * usp_mult;
            for (voff, v) in vps[sl.vp_begin as usize..sl.vp_end as usize]
                .iter()
                .enumerate()
            {
                let Some(vo) = v.vo else { continue };
                let k = sl.vp_begin + voff as u32;
                let repeat = if v.live {
                    1 + if sl.filler_vp == Some(k) {
                        sl.copies
                    } else {
                        0
                    }
                } else {
                    0
                };
                pieces += repeat * total_mult * tab.vo_joutori[vo as usize];
            }
            if let (Some(lm), Some(len)) = (sl.length_min, sl.length) {
                usp_penalty += cmax(lm - len, 0.0) / cmax(lm, 1.0);
            }
        }
        if let (Some(lm), Some(hot)) = (ul.length_min, ul.hot) {
            usp_penalty += cmax(lm - hot, 0.0) / cmax(lm, 1.0);
        }
        usp_sum += usp_penalty;
    }
    let lower = if slab_live { length_min } else { 0.0 };
    out.penalty = usp_sum + cmax(lower - length, 0.0) / cmax(lower, 1.0);
    out.pieces = pieces;
    true
}
