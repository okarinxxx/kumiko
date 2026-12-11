use std::fmt;
use std::num::NonZeroU64;

use super::coverage::{Coverage, RowKind, grouped, write_sections};
use crate::spec::Name;

/// 網羅の表のマス 1 つ (行の名前と、列の組)。マスの値は、その列に数えた数である。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cell {
    /// 制約の「違反」の列。どれかのキーで違反した状態を数える。
    ConstraintViolated(Name),
    /// 制約の「単独の違反」の列。違反した制約がその 1 つだけの状態を数える。
    ConstraintViolatedAlone(Name),
    /// 制約の「成立」の列。全てのキーで成立した状態を数える。
    ConstraintHeld(Name),
    /// 目的の項の「0 以外」の列。仕様で実行可能な状態だけを数える。
    TermNonzero(Name),
    /// 手の種類の「引いた」の列。除外できない。
    MoveDrawn(Name),
    /// 手の種類の「実行可能」の列。
    MoveFeasible(Name),
}

/// 同じ行の、別の列の数。文に添えて、何が足りないかを読めるようにする。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Beside {
    /// 列の名前 (表の見出しと同じ)。
    pub column: &'static str,
    pub count: u64,
}

impl Cell {
    fn name(&self) -> &Name {
        match self {
            Self::ConstraintViolated(name)
            | Self::ConstraintViolatedAlone(name)
            | Self::ConstraintHeld(name)
            | Self::TermNonzero(name)
            | Self::MoveDrawn(name)
            | Self::MoveFeasible(name) => name,
        }
    }

    fn kind(&self) -> RowKind {
        match self {
            Self::ConstraintViolated(_)
            | Self::ConstraintViolatedAlone(_)
            | Self::ConstraintHeld(_) => RowKind::Constraint,
            Self::TermNonzero(_) => RowKind::Term,
            Self::MoveDrawn(_) | Self::MoveFeasible(_) => RowKind::Move,
        }
    }

    /// 表でのこのマスの数。仕様に無い名前なら `None`。
    fn count(&self, coverage: &Coverage) -> Option<u64> {
        match self {
            Self::ConstraintViolated(name) => coverage.constraint(name).map(|row| row.violated),
            Self::ConstraintViolatedAlone(name) => {
                coverage.constraint(name).map(|row| row.violated_alone)
            }
            Self::ConstraintHeld(name) => coverage.constraint(name).map(|row| row.held),
            Self::TermNonzero(name) => coverage.term(name).map(|row| row.nonzero),
            Self::MoveDrawn(name) => coverage.mv(name).map(|row| row.drawn),
            Self::MoveFeasible(name) => coverage.mv(name).map(|row| row.feasible),
        }
    }

    /// 文に添える、同じ行の別の列の数。
    fn beside(&self, coverage: &Coverage) -> Option<Beside> {
        let (column, count) = match self {
            Self::ConstraintViolated(name) => ("成立", coverage.constraint(name)?.held),
            Self::ConstraintViolatedAlone(name) => ("違反", coverage.constraint(name)?.violated),
            Self::ConstraintHeld(name) => ("違反", coverage.constraint(name)?.violated),
            Self::TermNonzero(name) => ("0", coverage.term(name)?.zero),
            Self::MoveDrawn(_) => return None,
            Self::MoveFeasible(name) => ("引いた", coverage.mv(name)?.drawn),
        };
        Some(Beside { column, count })
    }

    /// 「何が」の言い方。
    fn subject(&self) -> String {
        format!("{} \"{}\"", self.kind(), self.name())
    }

    fn what(&self) -> &'static str {
        match self {
            Self::ConstraintViolated(_) => "違反",
            Self::ConstraintViolatedAlone(_) => "単独の違反",
            Self::ConstraintHeld(_) => "成立",
            Self::TermNonzero(_) => "0 以外",
            Self::MoveDrawn(_) => "引いた",
            Self::MoveFeasible(_) => "実行可能",
        }
    }
}

/// 理由が空 (空白だけを含む) の除外は作れない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmptyReason;

impl fmt::Display for EmptyReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(
            "除外の理由が空です。届かない理由を、仕様かデータの作り方から言える文で書いてください。",
        )
    }
}

impl std::error::Error for EmptyReason {}

/// 網羅の表のマスを、理由つきで要求から外す宣言。
///
/// 外したマスは、数が 0 でなければならない。届いたら、除外の理由が古いので誤りになる。
/// 仕様に無い名前の除外も誤りである。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exclusion {
    cell: Cell,
    reason: String,
}

impl Exclusion {
    fn new(cell: Cell, reason: &str) -> Result<Self, EmptyReason> {
        if reason.trim().is_empty() {
            return Err(EmptyReason);
        }
        Ok(Self {
            cell,
            reason: reason.to_owned(),
        })
    }

    /// 制約が一度も破れないことを宣言する。単独の違反も、同じ理由で一度も無いので、要求から外れる。
    ///
    /// # Errors
    ///
    /// 理由が空か、空白だけのとき。
    pub fn never_violated(constraint: Name, reason: &str) -> Result<Self, EmptyReason> {
        Self::new(Cell::ConstraintViolated(constraint), reason)
    }

    /// 制約が、ほかの制約が破れていない状態では、一度も破れないことを宣言する。
    ///
    /// 制約が一度も破れないこと ([`never_violated`](Self::never_violated)) を宣言すれば、この宣言は要らない。
    ///
    /// # Errors
    ///
    /// 理由が空か、空白だけのとき。
    pub fn never_violated_alone(constraint: Name, reason: &str) -> Result<Self, EmptyReason> {
        Self::new(Cell::ConstraintViolatedAlone(constraint), reason)
    }

    /// 制約が一度も成立しないことを宣言する。
    ///
    /// # Errors
    ///
    /// 理由が空か、空白だけのとき。
    pub fn never_held(constraint: Name, reason: &str) -> Result<Self, EmptyReason> {
        Self::new(Cell::ConstraintHeld(constraint), reason)
    }

    /// 目的の項が、実行可能な状態では常に 0 であることを宣言する。
    ///
    /// # Errors
    ///
    /// 理由が空か、空白だけのとき。
    pub fn always_zero(term: Name, reason: &str) -> Result<Self, EmptyReason> {
        Self::new(Cell::TermNonzero(term), reason)
    }

    /// 手の種類が、一度も実行可能にならないことを宣言する。
    ///
    /// # Errors
    ///
    /// 理由が空か、空白だけのとき。
    pub fn never_feasible(move_kind: Name, reason: &str) -> Result<Self, EmptyReason> {
        Self::new(Cell::MoveFeasible(move_kind), reason)
    }

    #[must_use]
    pub fn cell(&self) -> &Cell {
        &self.cell
    }

    #[must_use]
    pub fn reason(&self) -> &str {
        &self.reason
    }
}

/// 網羅の合格の条件。
///
/// - 制約ごとに、違反・単独の違反・成立が、それぞれ [`minimum`](Self::with_minimum) 回以上。
///   単独の違反は、評価器のその制約の判定が、実行可能かどうかの答えを決める唯一の状態の数である
///   (ほかの制約と一緒に破れた状態では、評価器がその制約を見なくても照合は一致する)。
/// - 目的の項ごとに、仕様で実行可能な状態で 0 以外が同じ回数以上 (0 の数は表に出すが、条件にしない。
///   体積のように、常に正の項がある)。実行不能な状態では、照合は目的関数値を比べないので、数えない。
/// - 手の種類ごとに、引いた数と実行可能の数が同じ回数以上。
///
/// 満たさない所は、全て名指しして落とす。[`exclude`](Self::exclude) したマスは、要求から外れ、数が 0 でなければ誤りになる。
///
/// # 読み方
///
/// - **最小の回数は、足し合わせた表に掛かる。** 1 つのデータだけで満たしてもよい。
/// - **最小の回数の既定 10 は、仮に置いた値である。** 言えるのは、1 回では、たまたま届いただけの状態と区別できない、までである。
/// - **数えるのは試行の数で、異なる状態の数ではない。** 同じ状態を何度も数えうる。
/// - **「成立」には、ほかの制約で実行不能な状態も入る。**
/// - **手の表は、評価器が申告した手の種類で数える。** `Writes::all` の手では、照合は手の種類を確かめられない。
/// - **境の値でだけ効く誤りは、表に出ない。** この条件を満たしても、そうした誤りは見つからない。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Requirement {
    minimum: NonZeroU64,
    exclusions: Vec<Exclusion>,
}

impl Default for Requirement {
    fn default() -> Self {
        Self::new()
    }
}

impl Requirement {
    /// 最小の回数の既定。仮に置いた値である。1 回では、たまたま届いただけの状態と区別できない、までしか言えない。
    pub const DEFAULT_MINIMUM: NonZeroU64 = NonZeroU64::new(10).unwrap();

    #[must_use]
    pub fn new() -> Self {
        Self {
            minimum: Self::DEFAULT_MINIMUM,
            exclusions: Vec::new(),
        }
    }

    #[must_use]
    pub fn with_minimum(mut self, minimum: NonZeroU64) -> Self {
        self.minimum = minimum;
        self
    }

    #[must_use]
    pub fn exclude(mut self, exclusion: Exclusion) -> Self {
        self.exclusions.push(exclusion);
        self
    }

    #[must_use]
    pub fn minimum(&self) -> u64 {
        self.minimum.get()
    }

    #[must_use]
    pub fn exclusions(&self) -> &[Exclusion] {
        &self.exclusions
    }

    fn excluded(&self, cell: &Cell) -> Option<&Exclusion> {
        self.exclusions
            .iter()
            .find(|exclusion| &exclusion.cell == cell)
    }

    /// このマスに最小の回数を要求するか。除外したマスは要求しない。親のマスが 0 か除外のときも要求しない
    /// (単独の違反は違反の内数、実行可能は引いた数の内数なので、親の文がすでに「一度も無い」と言う)。
    fn demands(&self, cell: &Cell, coverage: &Coverage) -> bool {
        if self.excluded(cell).is_some() {
            return false;
        }
        match cell {
            Cell::ConstraintViolatedAlone(name) => {
                let parent = Cell::ConstraintViolated(name.clone());
                self.excluded(&parent).is_none() && parent.count(coverage) != Some(0)
            }
            Cell::MoveFeasible(name) => Cell::MoveDrawn(name.clone()).count(coverage) != Some(0),
            _ => true,
        }
    }

    /// 表が条件を満たすか。満たさない所を全て挙げる (最初の 1 つで止めない)。
    ///
    /// # Errors
    ///
    /// 要求に足りないマス・数が 0 でない除外・仕様に無い名前の除外が 1 つでもあるとき。
    pub fn judge(&self, coverage: &Coverage) -> Result<(), Shortfalls> {
        self.judged(coverage).map(|_| ())
    }

    /// [`judge`](Self::judge) と同じ判定で、合格のときに数を返す。数は、来歴の記録 ([`crate::provenance`]) に載せる。
    ///
    /// # Errors
    ///
    /// [`judge`](Self::judge) と同じ。
    pub fn judged(&self, coverage: &Coverage) -> Result<Pass, Shortfalls> {
        let minimum = self.minimum.get();
        let mut items = Vec::new();
        let mut cells = 0;
        let demanded = coverage
            .constraints()
            .iter()
            .flat_map(|row| {
                [
                    Cell::ConstraintViolated(row.name.clone()),
                    Cell::ConstraintViolatedAlone(row.name.clone()),
                    Cell::ConstraintHeld(row.name.clone()),
                ]
            })
            .chain(
                coverage
                    .terms()
                    .iter()
                    .map(|row| Cell::TermNonzero(row.name.clone())),
            )
            .chain(coverage.moves().iter().flat_map(|row| {
                [
                    Cell::MoveDrawn(row.name.clone()),
                    Cell::MoveFeasible(row.name.clone()),
                ]
            }));
        for cell in demanded {
            if !self.demands(&cell, coverage) {
                continue;
            }
            cells += 1;
            let count = cell.count(coverage).unwrap_or(0);
            if count < minimum {
                items.push(Shortfall::Lacking {
                    beside: cell.beside(coverage),
                    cell,
                    count,
                    minimum,
                });
            }
        }
        for exclusion in &self.exclusions {
            match exclusion.cell.count(coverage) {
                None => items.push(Shortfall::UnknownExclusion {
                    cell: exclusion.cell.clone(),
                    reason: exclusion.reason.clone(),
                }),
                Some(0) => {}
                Some(count) => items.push(Shortfall::StaleExclusion {
                    cell: exclusion.cell.clone(),
                    reason: exclusion.reason.clone(),
                    count,
                }),
            }
        }
        if items.is_empty() {
            Ok(Pass {
                states: coverage.states(),
                minimum,
                cells,
                exclusions: self.exclusions.len() as u64,
            })
        } else {
            Err(Shortfalls {
                states: coverage.states(),
                minimum,
                items,
            })
        }
    }

    /// 表を、除外したマスと理由を添えて書く。要求に足りない行にも印を付ける。
    #[must_use]
    pub fn table<'a>(&'a self, coverage: &'a Coverage) -> Table<'a> {
        Table {
            requirement: self,
            coverage,
        }
    }
}

/// 合格した判定の数。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pass {
    states: u64,
    minimum: u64,
    cells: u64,
    exclusions: u64,
}

impl Pass {
    /// 表に数えた試行の数 (足し合わせた表の合計)。
    #[must_use]
    pub fn states(&self) -> u64 {
        self.states
    }

    /// 要求した最小の回数。
    #[must_use]
    pub fn minimum(&self) -> u64 {
        self.minimum
    }

    /// 最小の回数を要求して、満たしたマスの数。除外したマスと、親のマスが 0 の子のマスは入らない。
    /// 単独の違反のマスは、親の違反のマスが除外されたときも入らない。
    #[must_use]
    pub fn cells(&self) -> u64 {
        self.cells
    }

    /// 理由つきで除外したマスの数。
    #[must_use]
    pub fn exclusions(&self) -> u64 {
        self.exclusions
    }
}

/// 要求に照らして書いた網羅の表。
pub struct Table<'a> {
    requirement: &'a Requirement,
    coverage: &'a Coverage,
}

impl fmt::Display for Table<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Table {
            requirement,
            coverage,
        } = *self;
        writeln!(
            f,
            "網羅の表 (試行 {}、最小の回数 {})",
            grouped(coverage.states()),
            requirement.minimum
        )?;
        let note = |kind: RowKind, name: &Name| -> Option<String> {
            let cells: Vec<Cell> = match kind {
                RowKind::Constraint => vec![
                    Cell::ConstraintViolated(name.clone()),
                    Cell::ConstraintViolatedAlone(name.clone()),
                    Cell::ConstraintHeld(name.clone()),
                ],
                RowKind::Term => vec![Cell::TermNonzero(name.clone())],
                RowKind::Move => vec![
                    Cell::MoveDrawn(name.clone()),
                    Cell::MoveFeasible(name.clone()),
                ],
            };
            let notes: Vec<String> = cells
                .iter()
                .filter_map(|cell| {
                    if requirement.excluded(cell).is_some() {
                        return Some(format!("除外 ({})", cell.what()));
                    }
                    let count = cell.count(coverage)?;
                    (requirement.demands(cell, coverage) && count < requirement.minimum.get())
                        .then(|| format!("不足 ({})", cell.what()))
                })
                .collect();
            (!notes.is_empty()).then(|| notes.join("、"))
        };
        write_sections(f, coverage, &note)?;
        if requirement.exclusions.is_empty() {
            return writeln!(f, "除外: 無し");
        }
        writeln!(f, "除外 ({}):", requirement.exclusions.len())?;
        for exclusion in &requirement.exclusions {
            let count = exclusion
                .cell
                .count(coverage)
                .map_or_else(|| "仕様に無い名前".to_owned(), grouped);
            writeln!(
                f,
                "  {} の {} (数 {count}): {}",
                exclusion.cell.subject(),
                exclusion.cell.what(),
                exclusion.reason
            )?;
        }
        Ok(())
    }
}

/// 要求を満たさなかった所の 1 つ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shortfall {
    /// 数が最小の回数に足りない。`beside` は、同じ行の別の列の数 (引いた数には無い)。
    Lacking {
        cell: Cell,
        count: u64,
        minimum: u64,
        beside: Option<Beside>,
    },
    /// 除外したマスに届いた。除外の理由が古い。
    StaleExclusion {
        cell: Cell,
        reason: String,
        count: u64,
    },
    /// 仕様に無い名前の除外。
    UnknownExclusion { cell: Cell, reason: String },
}

/// 要求を満たさなかった所の全て。`Display` は 1 つずつ書く。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortfalls {
    states: u64,
    minimum: u64,
    items: Vec<Shortfall>,
}

impl Shortfalls {
    #[must_use]
    pub fn items(&self) -> &[Shortfall] {
        &self.items
    }

    /// 表が数えた試行の数。
    #[must_use]
    pub fn states(&self) -> u64 {
        self.states
    }

    #[must_use]
    pub fn minimum(&self) -> u64 {
        self.minimum
    }
}

impl std::error::Error for Shortfalls {}

impl fmt::Display for Shortfalls {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "網羅が足りません ({} 件。試行 {}、最小の回数 {})。",
            self.items.len(),
            grouped(self.states),
            self.minimum
        )?;
        for item in &self.items {
            f.write_str("\n- ")?;
            self.write_item(f, item)?;
        }
        Ok(())
    }
}

impl Shortfalls {
    fn write_item(&self, f: &mut fmt::Formatter<'_>, item: &Shortfall) -> fmt::Result {
        match item {
            Shortfall::Lacking {
                cell,
                count,
                minimum,
                beside,
            } => {
                let states = grouped(self.states);
                let subject = cell.subject();
                let beside_text = beside
                    .map(|beside| format!("{} {}", beside.column, grouped(beside.count)))
                    .unwrap_or_default();
                match (cell, *count) {
                    (Cell::ConstraintViolated(_), 0) => write!(
                        f,
                        "{subject} は {states} 試行で一度も破れなかった ({beside_text})。"
                    ),
                    (Cell::ConstraintViolatedAlone(_), 0) => write!(
                        f,
                        "{subject} は {states} 試行で、その制約だけが破れた状態が一度も無かった ({beside_text})。"
                    ),
                    (Cell::ConstraintHeld(_), 0) => write!(
                        f,
                        "{subject} は {states} 試行で一度も成立しなかった ({beside_text})。"
                    ),
                    (Cell::TermNonzero(_), 0) => write!(
                        f,
                        "{subject} は、実行可能な状態で一度も 0 以外にならなかった (0 だった状態 {})。",
                        beside.map_or_else(String::new, |beside| grouped(beside.count))
                    ),
                    (Cell::MoveDrawn(_), 0) => {
                        write!(f, "{subject} は {states} 試行で一度も引かれなかった。")
                    }
                    (Cell::MoveFeasible(_), 0) => write!(
                        f,
                        "{subject} は {} 回引かれたが、一度も実行可能にならなかった。",
                        beside.map_or_else(String::new, |beside| grouped(beside.count))
                    ),
                    _ => {
                        write!(
                            f,
                            "{subject} の {} は {} 回で、最小の回数 {} に足りない",
                            cell.what(),
                            grouped(*count),
                            grouped(*minimum)
                        )?;
                        if beside_text.is_empty() {
                            f.write_str("。")
                        } else {
                            write!(f, " ({beside_text})。")
                        }
                    }
                }
            }
            Shortfall::StaleExclusion {
                cell,
                reason,
                count,
            } => write!(
                f,
                "除外の理由が古い。{} の {} を除外したが、{} 回届いた (理由: {reason})。除外を外してください。",
                cell.subject(),
                cell.what(),
                grouped(*count)
            ),
            Shortfall::UnknownExclusion { cell, reason } => write!(
                f,
                "除外の名前が仕様に無い。{} の {} を除外しているが、その名前の{}は仕様に宣言されていない (理由: {reason})。",
                cell.subject(),
                cell.what(),
                cell.kind()
            ),
        }
    }
}
