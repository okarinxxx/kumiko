use std::fmt;
use std::num::NonZeroU64;

use super::coverage::{Coverage, RowKind, grouped, write_sections};
use crate::spec::Name;

/// 網羅の表のマス 1 つ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cell {
    /// 制約が、どれかのキーで違反した状態の数。
    ConstraintViolated(Name),
    /// 制約が、全てのキーで成立した状態の数。
    ConstraintHeld(Name),
    /// 目的の項が、0 以外だった状態の数。
    TermNonzero(Name),
    /// 手の種類を引いた数。除外できない。
    MoveDrawn(Name),
    /// 手の種類が、実行可能だった数。
    MoveFeasible(Name),
}

impl Cell {
    fn name(&self) -> &Name {
        match self {
            Self::ConstraintViolated(name)
            | Self::ConstraintHeld(name)
            | Self::TermNonzero(name)
            | Self::MoveDrawn(name)
            | Self::MoveFeasible(name) => name,
        }
    }

    fn kind(&self) -> RowKind {
        match self {
            Self::ConstraintViolated(_) | Self::ConstraintHeld(_) => RowKind::Constraint,
            Self::TermNonzero(_) => RowKind::Term,
            Self::MoveDrawn(_) | Self::MoveFeasible(_) => RowKind::Move,
        }
    }

    /// 表でのこのマスの数。仕様に無い名前なら `None`。
    fn count(&self, coverage: &Coverage) -> Option<u64> {
        match self {
            Self::ConstraintViolated(name) => coverage.constraint(name).map(|row| row.violated),
            Self::ConstraintHeld(name) => coverage.constraint(name).map(|row| row.held),
            Self::TermNonzero(name) => coverage.term(name).map(|row| row.nonzero),
            Self::MoveDrawn(name) => coverage.mv(name).map(|row| row.drawn),
            Self::MoveFeasible(name) => coverage.mv(name).map(|row| row.feasible),
        }
    }

    /// 同じ行の、反対側の数。文に添える。
    fn other(&self, coverage: &Coverage) -> Option<u64> {
        match self {
            Self::ConstraintViolated(name) => coverage.constraint(name).map(|row| row.held),
            Self::ConstraintHeld(name) => coverage.constraint(name).map(|row| row.violated),
            Self::TermNonzero(name) => coverage.term(name).map(|row| row.zero),
            Self::MoveDrawn(_) => None,
            Self::MoveFeasible(name) => coverage.mv(name).map(|row| row.drawn),
        }
    }

    /// 「何が」の言い方。
    fn subject(&self) -> String {
        format!("{} \"{}\"", self.kind(), self.name())
    }

    fn what(&self) -> &'static str {
        match self {
            Self::ConstraintViolated(_) => "違反",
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

    /// 制約が一度も破れないことを宣言する。
    ///
    /// # Errors
    ///
    /// 理由が空か、空白だけのとき。
    pub fn never_violated(constraint: Name, reason: &str) -> Result<Self, EmptyReason> {
        Self::new(Cell::ConstraintViolated(constraint), reason)
    }

    /// 制約が一度も成立しないことを宣言する。
    ///
    /// # Errors
    ///
    /// 理由が空か、空白だけのとき。
    pub fn never_held(constraint: Name, reason: &str) -> Result<Self, EmptyReason> {
        Self::new(Cell::ConstraintHeld(constraint), reason)
    }

    /// 目的の項が、常に 0 であることを宣言する。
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
/// - 制約ごとに、違反が [`minimum`](Self::with_minimum) 回以上、成立が同じ回数以上。
/// - 目的の項ごとに、0 以外が同じ回数以上 (0 の数は表に出すが、条件にしない。体積のように、常に正の項がある)。
/// - 手の種類ごとに、引いた数と実行可能の数が同じ回数以上。
///
/// 最小の回数の既定は 10 である。1 回では、たまたま届いただけの状態と区別できない。
/// 満たさない所は、全て名指しして落とす。[`exclude`](Self::exclude) したマスは、要求から外れ、数が 0 でなければ誤りになる。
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
    /// 最小の回数の既定。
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

    /// 表が条件を満たすか。満たさない所を全て挙げる (最初の 1 つで止めない)。
    ///
    /// # Errors
    ///
    /// 要求に足りないマス・数が 0 でない除外・仕様に無い名前の除外が 1 つでもあるとき。
    pub fn judge(&self, coverage: &Coverage) -> Result<(), Shortfalls> {
        let minimum = self.minimum.get();
        let mut items = Vec::new();
        let demanded = coverage
            .constraints()
            .iter()
            .flat_map(|row| {
                [
                    Cell::ConstraintViolated(row.name.clone()),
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
            if self.excluded(&cell).is_some() {
                continue;
            }
            let count = cell.count(coverage).unwrap_or(0);
            if count < minimum {
                items.push(Shortfall::Lacking {
                    other: cell.other(coverage),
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
            Ok(())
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
            "網羅の表 (手を当てた後の状態 {}、最小の回数 {})",
            grouped(coverage.states()),
            requirement.minimum
        )?;
        let note = |kind: RowKind, name: &Name| -> Option<String> {
            let cells: Vec<Cell> = match kind {
                RowKind::Constraint => vec![
                    Cell::ConstraintViolated(name.clone()),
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
                    (count < requirement.minimum.get()).then(|| format!("不足 ({})", cell.what()))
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
    /// 数が最小の回数に足りない。`other` は同じ行の反対側の数 (成立・違反・0 の数・引いた数。引いた数には無い)。
    Lacking {
        cell: Cell,
        count: u64,
        minimum: u64,
        other: Option<u64>,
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

    /// 表が数えた状態の数。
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
            "網羅が足りません ({} 件。手を当てた後の状態 {}、最小の回数 {})。",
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
                other,
            } => {
                let states = grouped(self.states);
                let subject = cell.subject();
                let counted = grouped(*count);
                let other = other.map(grouped);
                match (cell, *count) {
                    (Cell::ConstraintViolated(_), 0) => write!(
                        f,
                        "{subject} は {states} 状態で一度も破れなかった (成立 {})。",
                        other.unwrap_or_default()
                    ),
                    (Cell::ConstraintHeld(_), 0) => write!(
                        f,
                        "{subject} は {states} 状態で一度も成立しなかった (違反 {})。",
                        other.unwrap_or_default()
                    ),
                    (Cell::TermNonzero(_), 0) => write!(
                        f,
                        "{subject} は {states} 状態で一度も 0 以外にならなかった (0 の状態 {})。",
                        other.unwrap_or_default()
                    ),
                    (Cell::MoveDrawn(_), 0) => {
                        write!(f, "{subject} は {states} 状態で一度も引かれなかった。")
                    }
                    (Cell::MoveFeasible(_), 0) => write!(
                        f,
                        "{subject} は {} 回引かれたが、一度も実行可能にならなかった。",
                        other.unwrap_or_default()
                    ),
                    _ => {
                        write!(
                            f,
                            "{subject} の {} は {counted} 状態で、最小の回数 {} に足りない",
                            cell.what(),
                            grouped(*minimum)
                        )?;
                        match other {
                            Some(other) => write!(f, " (反対側の数 {other})。"),
                            None => f.write_str("。"),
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
                "除外の理由が古い。{} の {} を除外したが、{} 状態で届いた (理由: {reason})。除外を外してください。",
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
