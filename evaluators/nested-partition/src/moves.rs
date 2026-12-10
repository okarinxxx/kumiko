//! 手の生成。分割の写し (`Mirror`) を持ち、乱数を引く順を変えずに手を 1 つ引いて写しへ当てる。

use kumiko::search::Rng;

use crate::instance::Instance;

/// 段 `level` の要素を別のブロックへ移す。段 0 = 製品→VP、1 = VP→SP、2 = SP→USP、3 = USP→スラブ。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transfer {
    pub level: u8,
    pub element: u32,
    pub to_block: u32,
}

/// 手の宣言の名前。[`MoveGen::draw`] が返す位置で引く。段 (VP・SP・USP・スラブ) ごとに 5 つ、続けて入れ子の解消 2 つ。
pub const MOVE_NAMES: [&str; 22] = [
    "vp_insert",
    "vp_swap",
    "vp_merge",
    "vp_split",
    "vp_dissolve",
    "sp_insert",
    "sp_swap",
    "sp_merge",
    "sp_split",
    "sp_dissolve",
    "usp_insert",
    "usp_swap",
    "usp_merge",
    "usp_split",
    "usp_dissolve",
    "slab_insert",
    "slab_swap",
    "slab_merge",
    "slab_split",
    "slab_dissolve",
    "nested_dissolve_slab",
    "nested_dissolve_usp",
];

const ABSENT: u32 = 0xffff_ffff;

/// 添字の集合 (O(1) の出し入れと一様な抽選)
pub struct IndexSet {
    pub items: Vec<u32>,
    pos: Vec<u32>,
}

impl IndexSet {
    fn new(n: usize) -> Self {
        IndexSet {
            items: Vec::new(),
            pos: vec![ABSENT; n],
        }
    }
    #[inline(always)]
    pub fn has(&self, x: u32) -> bool {
        self.pos[x as usize] != ABSENT
    }
    #[inline(always)]
    fn add(&mut self, x: u32) {
        if self.has(x) {
            return;
        }
        self.pos[x as usize] = self.items.len() as u32;
        self.items.push(x);
    }
    #[inline(always)]
    fn remove(&mut self, x: u32) {
        if !self.has(x) {
            return;
        }
        let i = self.pos[x as usize];
        let last = *self.items.last().unwrap();
        self.items[i as usize] = last;
        self.pos[last as usize] = i;
        self.items.pop();
        self.pos[x as usize] = ABSENT;
    }
}

pub struct Mirror {
    parent: [Vec<u32>; 4],
    pos: [Vec<u32>; 4],
    live_count: [Vec<u32>; 4],
    kids: [Vec<Vec<u32>>; 4],
    nonempty: [IndexSet; 4],
    blocks: usize,
}

impl Mirror {
    pub fn new(inst: &Instance) -> Self {
        let n = inst.products;
        let blocks = n + 1;
        let elems = |l: usize| if l == 0 { n } else { blocks };
        let mut m = Mirror {
            parent: std::array::from_fn(|l| vec![0; elems(l)]),
            pos: std::array::from_fn(|l| vec![0; elems(l)]),
            live_count: std::array::from_fn(|_| vec![0; blocks]),
            kids: std::array::from_fn(|_| vec![Vec::new(); blocks]),
            nonempty: std::array::from_fn(|_| IndexSet::new(blocks)),
            blocks,
        };
        for b in 0..blocks {
            for l in 0..4 {
                for &e in &inst.partition[l][b] {
                    m.place(l, e as u32, b as u32);
                }
            }
        }
        for l in 0..4 {
            for b in 0..blocks {
                let mut c = 0;
                for &e in &m.kids[l][b] {
                    if m.live(l, e) {
                        c += 1;
                    }
                }
                m.live_count[l][b] = c;
            }
        }
        m
    }

    #[inline(always)]
    fn live(&self, l: usize, e: u32) -> bool {
        l == 0 || self.live_count[(l - 1) & 3][e as usize] > 0
    }

    #[inline(always)]
    fn mv(&mut self, l: usize, e: u32, to: u32) -> u32 {
        let from = self.parent[l & 3][e as usize];
        let i = self.pos[l & 3][e as usize];
        let a = &mut self.kids[l & 3][from as usize];
        let last = *a.last().unwrap();
        a[i as usize] = last;
        self.pos[l & 3][last as usize] = i;
        a.pop();
        if a.is_empty() {
            self.nonempty[l & 3].remove(from);
        }
        self.place(l, e, to);
        if self.live(l, e) {
            self.adjust_live(l, from, -1);
            self.adjust_live(l, to, 1);
        }
        from
    }

    #[inline(always)]
    fn place(&mut self, l: usize, e: u32, b: u32) {
        self.parent[l & 3][e as usize] = b;
        let k = &mut self.kids[l & 3][b as usize];
        self.pos[l & 3][e as usize] = k.len() as u32;
        k.push(e);
        self.nonempty[l & 3].add(b);
    }

    fn adjust_live(&mut self, l: usize, b: u32, delta: i32) {
        let before = self.live_count[l & 3][b as usize];
        let now = (before as i32 + delta) as u32;
        self.live_count[l & 3][b as usize] = now;
        if l < 3 && (before == 0) != (now == 0) {
            let p = self.parent[(l + 1) & 3][b as usize];
            self.adjust_live(l + 1, p, if now > 0 { 1 } else { -1 });
        }
    }
}

struct UndoEntry {
    level: usize,
    element: u32,
    from: u32,
}

const REDRAW: usize = 100;

/// 手の生成。乱数を引く順は、`np-bench` の `tests/bare_trace.rs` の期待値が固定する。
pub struct MoveGen {
    m: Mirror,
    order: Vec<u32>,
    scratch: Vec<u32>,
    targets: Vec<u32>,
    parents: Vec<u32>,
    own: Vec<u32>,
    others: Vec<u32>,
    undo: Vec<UndoEntry>,
    pub draw_failures: usize,
}

impl MoveGen {
    pub fn new(inst: &Instance, m: Mirror) -> Self {
        MoveGen {
            m,
            order: inst.order_of_product.iter().map(|&o| o as u32).collect(),
            scratch: Vec::new(),
            targets: Vec::new(),
            parents: Vec::new(),
            own: Vec::new(),
            others: Vec::new(),
            undo: Vec::new(),
            draw_failures: 0,
        }
    }

    /// 手を 1 つ引いて写しへ当て、`trial` に移した要素を並べる。返すのは [`MOVE_NAMES`] の位置。
    /// 引けなかった回は引き直す (`draw_failures` に数える)。
    pub fn draw(&mut self, rng: &mut Rng, trial: &mut Vec<Transfer>) -> usize {
        loop {
            trial.clear();
            let r = rng.unit() * 4.6;
            let (kind, ok) = if r < 4.0 {
                let level = r as usize;
                let k = r - level as f64;
                let (shape, ok) = if k < 0.43 {
                    (0, self.insert(rng, level, trial))
                } else if k < 0.86 {
                    (1, self.swap(rng, level, trial))
                } else if k < 0.96 {
                    (2, self.merge(rng, level, trial))
                } else if k < 0.98 {
                    (3, self.split(rng, level, trial))
                } else {
                    (4, self.dissolve(rng, level, trial))
                };
                (level * 5 + shape, ok)
            } else if r < 4.3 {
                (20, self.nested(rng, 3, trial))
            } else {
                (21, self.nested(rng, 2, trial))
            };
            if ok {
                return kind;
            }
            self.draw_failures += 1;
        }
    }

    pub fn undo(&mut self) {
        for i in (0..self.undo.len()).rev() {
            let (level, element, from) = {
                let u = &self.undo[i];
                (u.level, u.element, u.from)
            };
            self.m.mv(level, element, from);
        }
        self.undo.clear();
    }

    pub fn keep(&mut self) {
        self.undo.clear();
    }

    #[inline(always)]
    fn apply(&mut self, trial: &mut Vec<Transfer>, l: usize, e: u32, to: u32) {
        trial.push(Transfer {
            level: l as u8,
            element: e,
            to_block: to,
        });
        let from = self.m.mv(l, e, to);
        self.undo.push(UndoEntry {
            level: l,
            element: e,
            from,
        });
    }

    #[inline(always)]
    fn pick_nonempty(&self, rng: &mut Rng, l: usize) -> u32 {
        let items = &self.m.nonempty[l & 3].items;
        items[rng.below(items.len()) as usize]
    }

    #[inline(always)]
    fn pick_nonempty_except(&self, rng: &mut Rng, l: usize, a: u32) -> u32 {
        loop {
            let b = self.pick_nonempty(rng, l);
            if b != a {
                return b;
            }
        }
    }

    fn pick_empty(&self, rng: &mut Rng, l: usize) -> u32 {
        loop {
            let b = rng.below(self.m.blocks);
            if !self.m.nonempty[l & 3].has(b) {
                return b;
            }
        }
    }

    fn any_live(&self, l: usize, es: &[u32]) -> bool {
        es.iter().any(|&e| self.m.live(l, e))
    }

    fn copy_kids_to_scratch(&mut self, l: usize, a: u32) {
        self.scratch.clear();
        self.scratch
            .extend_from_slice(&self.m.kids[l & 3][a as usize]);
    }

    fn insert(&mut self, rng: &mut Rng, l: usize, trial: &mut Vec<Transfer>) -> bool {
        for _ in 0..REDRAW {
            let a = self.pick_nonempty(rng, l);
            let e = {
                let ka = &self.m.kids[l & 3][a as usize];
                ka[rng.below(ka.len()) as usize]
            };
            let mut to = rng.below(self.m.blocks - 1);
            if to >= a {
                to += 1;
            }
            if !self.m.nonempty[l & 3].has(to) && rng.unit() >= 0.2 {
                if self.m.nonempty[l & 3].items.len() < 2 {
                    return false;
                }
                to = self.pick_nonempty_except(rng, l, a);
            }
            if !self.m.live(l, e) {
                continue;
            }
            self.apply(trial, l, e, to);
            return true;
        }
        false
    }

    fn swap(&mut self, rng: &mut Rng, l: usize, trial: &mut Vec<Transfer>) -> bool {
        if self.m.nonempty[l & 3].items.len() < 2 {
            return false;
        }
        for _ in 0..REDRAW {
            let a = self.pick_nonempty(rng, l);
            let b = self.pick_nonempty_except(rng, l, a);
            let (x, y) = {
                let ka = &self.m.kids[l & 3][a as usize];
                let kb = &self.m.kids[l & 3][b as usize];
                let x = ka[rng.below(ka.len()) as usize];
                let y = kb[rng.below(kb.len()) as usize];
                (x, y)
            };
            if !(self.m.live(l, x) || self.m.live(l, y)) {
                continue;
            }
            if l == 0 && self.order[x as usize] == self.order[y as usize] {
                continue;
            }
            self.apply(trial, l, x, b);
            self.apply(trial, l, y, a);
            return true;
        }
        false
    }

    fn merge(&mut self, rng: &mut Rng, l: usize, trial: &mut Vec<Transfer>) -> bool {
        for _ in 0..REDRAW {
            let a = self.pick_nonempty(rng, l);
            self.copy_kids_to_scratch(l, a);
            if !self.any_live(l, &self.scratch) {
                continue;
            }
            let to = if self.m.nonempty[l & 3].items.len() >= 2 {
                self.pick_nonempty_except(rng, l, a)
            } else {
                self.pick_empty(rng, l)
            };
            let scratch = std::mem::take(&mut self.scratch);
            for &e in &scratch {
                self.apply(trial, l, e, to);
            }
            self.scratch = scratch;
            return true;
        }
        false
    }

    fn split(&mut self, rng: &mut Rng, l: usize, trial: &mut Vec<Transfer>) -> bool {
        if self.m.nonempty[l & 3].items.len() == self.m.blocks {
            return false;
        }
        for _ in 0..REDRAW {
            let a = self.pick_nonempty(rng, l);
            let size = self.m.kids[l & 3][a as usize].len();
            if size < 2 {
                continue;
            }
            self.copy_kids_to_scratch(l, a);
            let s = 1 + rng.below(size - 1) as usize;
            for i in 0..s {
                let j = i + rng.below(size - i) as usize;
                self.scratch.swap(i, j);
            }
            self.scratch.truncate(s);
            if !self.any_live(l, &self.scratch) {
                continue;
            }
            let to = self.pick_empty(rng, l);
            let scratch = std::mem::take(&mut self.scratch);
            for &e in &scratch {
                self.apply(trial, l, e, to);
            }
            self.scratch = scratch;
            return true;
        }
        false
    }

    fn dissolve(&mut self, rng: &mut Rng, l: usize, trial: &mut Vec<Transfer>) -> bool {
        if self.m.nonempty[l & 3].items.len() < 2 {
            return false;
        }
        for _ in 0..REDRAW {
            let a = self.pick_nonempty(rng, l);
            self.copy_kids_to_scratch(l, a);
            if !self.any_live(l, &self.scratch) {
                continue;
            }
            self.targets.clear();
            for &b in &self.m.nonempty[l & 3].items {
                if b != a {
                    self.targets.push(b);
                }
            }
            let scratch = std::mem::take(&mut self.scratch);
            let targets = std::mem::take(&mut self.targets);
            for &e in &scratch {
                let to = targets[rng.below(targets.len()) as usize];
                self.apply(trial, l, e, to);
            }
            self.scratch = scratch;
            self.targets = targets;
            return true;
        }
        false
    }

    fn nested(&mut self, rng: &mut Rng, u: usize, trial: &mut Vec<Transfer>) -> bool {
        let low = u - 1;
        self.parents.clear();
        for &k in &self.m.nonempty[u & 3].items {
            for &c in self.m.kids[u & 3][k as usize].iter() {
                if self.m.live_count[low & 3][c as usize] > 0 {
                    self.parents.push(k);
                    break;
                }
            }
        }
        if self.parents.len() < 2 {
            return false;
        }
        let target = self.parents[rng.below(self.parents.len()) as usize];
        self.own.clear();
        self.others.clear();
        for &k in &self.parents {
            for &c in self.m.kids[u & 3][k as usize].iter() {
                if self.m.live_count[low & 3][c as usize] > 0 {
                    if k == target {
                        self.own.push(c);
                    } else {
                        self.others.push(c);
                    }
                }
            }
        }
        if self.others.is_empty() {
            return false;
        }
        let own = std::mem::take(&mut self.own);
        let others = std::mem::take(&mut self.others);
        let mut scratch = std::mem::take(&mut self.scratch);
        for &c in &own {
            scratch.clear();
            for &e in self.m.kids[low & 3][c as usize].iter() {
                if self.m.live(low, e) {
                    scratch.push(e);
                }
            }
            for &e in &scratch {
                let mut to = others[rng.below(others.len()) as usize];
                let alt = others[rng.below(others.len()) as usize];
                if self.m.live_count[low & 3][alt as usize]
                    < self.m.live_count[low & 3][to as usize]
                {
                    to = alt;
                }
                self.apply(trial, low, e, to);
            }
        }
        self.own = own;
        self.others = others;
        self.scratch = scratch;
        !trial.is_empty()
    }
}
