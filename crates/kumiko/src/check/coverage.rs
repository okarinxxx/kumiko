use std::collections::HashSet;
use std::fmt;

use crate::spec::{Evaluation, Name, Spec};

/// 制約 1 つの行。数えるのは、手を当てた後の状態である。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConstraintRow {
    pub name: Name,
    /// どれかのキーで違反した状態の数。
    pub violated: u64,
    /// 違反した制約がこの 1 つだけの状態の数。`violated` の内数である。
    ///
    /// 照合が比べるのは、実行可能かどうかと、実行可能なときの目的関数値だけである。ほかの制約も破れた状態では、
    /// 評価器がこの制約を見なくても、別の制約を理由に実行不能と答えて一致になる。この制約の判定が実行可能かどうかの答えを
    /// 決める唯一の状態が、この制約だけが破れた状態である。
    pub violated_alone: u64,
    /// 全てのキーで成立した状態の数。ほかの制約で実行不能な状態も入る。
    pub held: u64,
}

/// 目的の項 1 つの行。値は重みを掛ける前の値で、0 かどうかは `== 0.0` で見る。
///
/// 数えるのは、仕様で実行可能な状態だけである。実行不能な状態では、照合は目的関数値を比べない。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TermRow {
    pub name: Name,
    pub zero: u64,
    pub nonzero: u64,
}

/// 手の種類 1 つの行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveRow {
    pub name: Name,
    /// 引いた数。評価器が申告した手の種類で数える。
    pub drawn: u64,
    /// 手を当てた後の状態が、仕様で実行可能だった数。乱歩は、実行可能な手を全て確定する。
    pub feasible: u64,
}

/// 行の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    Constraint,
    Term,
    Move,
}

impl fmt::Display for RowKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Constraint => "制約",
            Self::Term => "目的の項",
            Self::Move => "手",
        })
    }
}

/// 足し合わせる 2 つの表の、片方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// 足す側の表 (引数で渡した表)。
    Added,
    /// 足される側の表 (すでにある表)。
    Existing,
}

impl fmt::Display for Side {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Added => "足す側",
            Self::Existing => "足される側",
        })
    }
}

/// 2 つの表の行が合わず、足し合わせられない。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowMismatch {
    pub kind: RowKind,
    pub name: Name,
    /// この行がある側の表。もう片方の表には無い。
    pub only_in: Side,
}

impl fmt::Display for RowMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "網羅の表を足し合わせられません。{} \"{}\" は、{}の表にしかありません。別の仕様の表です。",
            self.kind, self.name, self.only_in
        )
    }
}

impl std::error::Error for RowMismatch {}

/// 網羅の表。乱歩が試した状態を、仕様の宣言ごとに数える。
///
/// 行は仕様の宣言から作る (評価器の申告からは作らない)。数えるのは、照合が全構築した、手を当てた後の状態である
/// ([`Check::applied_evaluation`](super::Check::applied_evaluation))。照合が実際に見ている状態だけを数える。
///
/// - **制約ごと。** 違反した状態の数 (どれかのキーで違反)、単独で違反した状態の数 (違反した制約がその 1 つだけ)、
///   成立した状態の数 (全てのキーで成立)。
/// - **目的の項ごと。** 仕様で実行可能な状態のうち、値が 0 の数と 0 以外の数。実行不能な状態では、
///   照合は目的関数値を比べないので、数えない。
/// - **手の種類ごと。** 引いた数と、実行可能の数。
///
/// 複数のデータ (インスタンス) の表は、行の名前で [`add`](Self::add) して足し合わせられる。
/// 合格かどうかは、足し合わせた表を [`Requirement::judge`](super::Requirement::judge) にかけて決める。
///
/// # 読み方
///
/// - **数えるのは試行の数で、異なる状態の数ではない。** 同じ状態を何度も数えうる ([`states`](Self::states))。
/// - **単独の違反が要る理由。** 照合が比べるのは、実行可能かどうかと、実行可能なときの目的関数値だけである。
///   制約 X と Y が一緒に破れた状態では、評価器が X を全く見なくても、Y を理由に実行不能と答えて一致になる。
///   評価器の X の判定が答えを決める唯一の状態は、X だけが破れた状態である。だから「違反」の数は、
///   X が試されたことを示さない。
/// - **「成立」には、ほかの制約で実行不能な状態も入る。** 全てのキーで成立した状態の数で、実行可能な状態の数ではない。
/// - **手の表は、評価器が申告した手の種類で数える。** `Writes::all` の手では、照合は手の種類を確かめられない。
/// - **境の値でだけ効く誤りは、表に出ない。** 上限との差が極めて小さい状態でだけ判定が変わる誤りは、
///   違反と成立の数が足りていても、試されたことにならない。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Coverage {
    states: u64,
    constraints: Vec<ConstraintRow>,
    terms: Vec<TermRow>,
    moves: Vec<MoveRow>,
}

impl Coverage {
    /// 仕様の宣言から、数が全て 0 の表を作る。
    #[must_use]
    pub fn new(spec: &Spec) -> Self {
        Self {
            states: 0,
            constraints: spec
                .constraints()
                .iter()
                .map(|decl| ConstraintRow {
                    name: decl.name.clone(),
                    violated: 0,
                    violated_alone: 0,
                    held: 0,
                })
                .collect(),
            terms: spec
                .objective_terms()
                .iter()
                .map(|decl| TermRow {
                    name: decl.name.clone(),
                    zero: 0,
                    nonzero: 0,
                })
                .collect(),
            moves: spec
                .moves()
                .iter()
                .map(|decl| MoveRow {
                    name: decl.name.clone(),
                    drawn: 0,
                    feasible: 0,
                })
                .collect(),
        }
    }

    /// 数えた試行の数 (手を当てた後の状態の数。初期解は数えない)。同じ状態を何度も数えうるので、異なる状態の数ではない。
    #[must_use]
    pub fn states(&self) -> u64 {
        self.states
    }

    #[must_use]
    pub fn constraints(&self) -> &[ConstraintRow] {
        &self.constraints
    }

    #[must_use]
    pub fn terms(&self) -> &[TermRow] {
        &self.terms
    }

    #[must_use]
    pub fn moves(&self) -> &[MoveRow] {
        &self.moves
    }

    /// 手を当てた後の状態 1 つを数える。`position` は仕様の手の宣言の位置。
    pub(super) fn record(&mut self, position: usize, evaluation: &Evaluation) {
        self.states += 1;
        let mut violated = vec![false; self.constraints.len()];
        let mut last = 0;
        for violation in evaluation.violations() {
            if self.constraints[last].name != violation.constraint {
                match self
                    .constraints
                    .iter()
                    .position(|row| row.name == violation.constraint)
                {
                    Some(found) => last = found,
                    None => continue,
                }
            }
            violated[last] = true;
        }
        let broken = violated.iter().filter(|&&violated| violated).count();
        for (row, violated) in self.constraints.iter_mut().zip(violated) {
            if violated {
                row.violated += 1;
                if broken == 1 {
                    row.violated_alone += 1;
                }
            } else {
                row.held += 1;
            }
        }
        let feasible = evaluation.is_feasible();
        if feasible {
            for (row, term) in self.terms.iter_mut().zip(evaluation.terms()) {
                if term.value == 0.0 {
                    row.zero += 1;
                } else {
                    row.nonzero += 1;
                }
            }
        }
        let row = &mut self.moves[position];
        row.drawn += 1;
        if feasible {
            row.feasible += 1;
        }
    }

    /// 別の表を、行の名前で足す。両方の表に、同じ名前の行が同じだけあるときだけ足せる。
    ///
    /// # Errors
    ///
    /// 片方にしかない行があるとき (別の仕様の表)。そのとき、足される側の表は変えない。
    pub fn add(&mut self, other: &Self) -> Result<(), RowMismatch> {
        check_rows(
            RowKind::Constraint,
            self.constraints.iter().map(|row| &row.name),
            other.constraints.iter().map(|row| &row.name),
        )?;
        check_rows(
            RowKind::Term,
            self.terms.iter().map(|row| &row.name),
            other.terms.iter().map(|row| &row.name),
        )?;
        check_rows(
            RowKind::Move,
            self.moves.iter().map(|row| &row.name),
            other.moves.iter().map(|row| &row.name),
        )?;
        self.states += other.states;
        for row in &other.constraints {
            let mine = self
                .constraints
                .iter_mut()
                .find(|mine| mine.name == row.name)
                .expect("行の名前は確かめてある");
            mine.violated += row.violated;
            mine.violated_alone += row.violated_alone;
            mine.held += row.held;
        }
        for row in &other.terms {
            let mine = self
                .terms
                .iter_mut()
                .find(|mine| mine.name == row.name)
                .expect("行の名前は確かめてある");
            mine.zero += row.zero;
            mine.nonzero += row.nonzero;
        }
        for row in &other.moves {
            let mine = self
                .moves
                .iter_mut()
                .find(|mine| mine.name == row.name)
                .expect("行の名前は確かめてある");
            mine.drawn += row.drawn;
            mine.feasible += row.feasible;
        }
        Ok(())
    }

    pub(super) fn constraint(&self, name: &Name) -> Option<&ConstraintRow> {
        self.constraints.iter().find(|row| &row.name == name)
    }

    pub(super) fn term(&self, name: &Name) -> Option<&TermRow> {
        self.terms.iter().find(|row| &row.name == name)
    }

    pub(super) fn mv(&self, name: &Name) -> Option<&MoveRow> {
        self.moves.iter().find(|row| &row.name == name)
    }
}

fn check_rows<'a>(
    kind: RowKind,
    mut mine: impl Iterator<Item = &'a Name> + Clone,
    other: impl Iterator<Item = &'a Name> + Clone,
) -> Result<(), RowMismatch> {
    let lookup: HashSet<&Name> = mine.clone().collect();
    if let Some(name) = other.clone().find(|name| !lookup.contains(*name)) {
        return Err(RowMismatch {
            kind,
            name: name.clone(),
            only_in: Side::Added,
        });
    }
    let theirs: HashSet<&Name> = other.collect();
    if let Some(name) = mine.find(|name| !theirs.contains(*name)) {
        return Err(RowMismatch {
            kind,
            name: name.clone(),
            only_in: Side::Existing,
        });
    }
    Ok(())
}

/// 3 桁ごとにコンマを入れる。
pub(super) fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// 表示の幅の近似。UTF-8 で 2 バイト以上の文字を 2、1 バイトの文字を 1 と数える。
/// 全角でない 2 バイト以上の文字 (アクセント付きの文字など) も 2 と数えるので、そうした文字では幅がずれる。
pub(super) fn width(text: &str) -> usize {
    text.chars()
        .map(|c| if c.len_utf8() > 1 { 2 } else { 1 })
        .sum()
}

pub(super) fn pad_right(text: &str, to: usize) -> String {
    format!("{text}{}", " ".repeat(to.saturating_sub(width(text))))
}

pub(super) fn pad_left(text: &str, to: usize) -> String {
    format!("{}{text}", " ".repeat(to.saturating_sub(width(text))))
}

/// 見出しと行を、列の幅をそろえて書く。最初の列は左寄せ、あとは右寄せ。`last_is_note` なら、最後の列は添え書きで、
/// 左寄せにして、後ろに空白を足さない。
pub(super) fn write_table(
    f: &mut fmt::Formatter<'_>,
    header: &[String],
    rows: &[Vec<String>],
    last_is_note: bool,
) -> fmt::Result {
    let mut widths: Vec<usize> = header.iter().map(|cell| width(cell)).collect();
    for row in rows {
        for (column, cell) in row.iter().enumerate() {
            widths[column] = widths[column].max(width(cell));
        }
    }
    let line = |f: &mut fmt::Formatter<'_>, cells: &[String]| -> fmt::Result {
        let mut text = String::from("  ");
        for (column, cell) in cells.iter().enumerate() {
            if column == 0 {
                text.push_str(&pad_right(cell, widths[column]));
            } else if last_is_note && column + 1 == cells.len() {
                if !cell.is_empty() {
                    text.push_str("  ");
                    text.push_str(cell);
                }
            } else {
                text.push_str("  ");
                text.push_str(&pad_left(cell, widths[column]));
            }
        }
        writeln!(f, "{text}")
    };
    line(f, header)?;
    for row in rows {
        line(f, row)?;
    }
    Ok(())
}

impl fmt::Display for Coverage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "網羅の表 (試行 {})", grouped(self.states))?;
        write_sections(f, self, &|_, _| None)
    }
}

/// 表の 3 つの節を書く。`note` は、行の種類と名前から、行の後ろに添える言葉を返す。
pub(super) fn write_sections(
    f: &mut fmt::Formatter<'_>,
    coverage: &Coverage,
    note: &dyn Fn(RowKind, &Name) -> Option<String>,
) -> fmt::Result {
    let with_note = |kind: RowKind, name: &Name, mut cells: Vec<String>| {
        cells.insert(0, name.to_string());
        cells.push(note(kind, name).unwrap_or_default());
        cells
    };
    writeln!(f, "制約 ({}):", coverage.constraints.len())?;
    let rows: Vec<Vec<String>> = coverage
        .constraints
        .iter()
        .map(|row| {
            with_note(
                RowKind::Constraint,
                &row.name,
                vec![
                    grouped(row.violated),
                    grouped(row.violated_alone),
                    grouped(row.held),
                ],
            )
        })
        .collect();
    write_table(
        f,
        &[
            "名前".into(),
            "違反".into(),
            "単独の違反".into(),
            "成立".into(),
            String::new(),
        ],
        &rows,
        true,
    )?;
    writeln!(
        f,
        "目的の項 ({}。実行可能な状態だけを数える):",
        coverage.terms.len()
    )?;
    let rows: Vec<Vec<String>> = coverage
        .terms
        .iter()
        .map(|row| {
            with_note(
                RowKind::Term,
                &row.name,
                vec![grouped(row.zero), grouped(row.nonzero)],
            )
        })
        .collect();
    write_table(
        f,
        &["名前".into(), "0".into(), "0 以外".into(), String::new()],
        &rows,
        true,
    )?;
    writeln!(f, "手 ({}):", coverage.moves.len())?;
    let rows: Vec<Vec<String>> = coverage
        .moves
        .iter()
        .map(|row| {
            with_note(
                RowKind::Move,
                &row.name,
                vec![grouped(row.drawn), grouped(row.feasible)],
            )
        })
        .collect();
    write_table(
        f,
        &[
            "名前".into(),
            "引いた".into(),
            "実行可能".into(),
            String::new(),
        ],
        &rows,
        true,
    )
}

/// データごとの網羅の表と、その合計。
///
/// データの名前をつけて表を足していく。合計は、全ての表を名前で足し合わせたものである。
/// `Display` は、合計の表と、データごとの内訳を書く。
#[derive(Debug, Clone, Default)]
pub struct CoverageSet {
    parts: Vec<(String, Coverage)>,
    total: Option<Coverage>,
}

impl CoverageSet {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// データの名前をつけて、表を足す。
    ///
    /// # Errors
    ///
    /// 先に足した表と、行が合わないとき。そのとき、何も足さない。
    pub fn push(
        &mut self,
        label: impl Into<String>,
        coverage: Coverage,
    ) -> Result<(), RowMismatch> {
        match &mut self.total {
            Some(total) => total.add(&coverage)?,
            None => self.total = Some(coverage.clone()),
        }
        self.parts.push((label.into(), coverage));
        Ok(())
    }

    /// 足し合わせた表。表が 1 つも無ければ `None`。
    #[must_use]
    pub fn total(&self) -> Option<&Coverage> {
        self.total.as_ref()
    }

    /// データごとの表 (足した順)。
    #[must_use]
    pub fn parts(&self) -> &[(String, Coverage)] {
        &self.parts
    }

    /// データごとの内訳を、行ごとに 1 列ずつ書く。
    fn write_breakdown(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Some(total) = &self.total else {
            return Ok(());
        };
        let mut header = vec!["名前".to_owned()];
        header.extend(self.parts.iter().map(|(label, _)| label.clone()));
        let pair = |a: u64, b: u64| format!("{}/{}", grouped(a), grouped(b));
        let triple =
            |a: u64, b: u64, c: u64| format!("{}/{}/{}", grouped(a), grouped(b), grouped(c));
        let row_of = |name: &Name, cell: &dyn Fn(&Coverage) -> String| {
            let mut row = vec![name.to_string()];
            row.extend(self.parts.iter().map(|(_, part)| cell(part)));
            row
        };
        writeln!(f, "データごとの内訳")?;
        let mut states = vec!["試行".to_owned()];
        states.extend(self.parts.iter().map(|(_, part)| grouped(part.states)));
        write_table(f, &header, &[states], false)?;
        writeln!(f, "制約 (違反/単独の違反/成立):")?;
        let rows: Vec<Vec<String>> = total
            .constraints
            .iter()
            .map(|row| {
                row_of(&row.name, &|part| {
                    part.constraint(&row.name).map_or_else(String::new, |mine| {
                        triple(mine.violated, mine.violated_alone, mine.held)
                    })
                })
            })
            .collect();
        write_table(f, &header, &rows, false)?;
        writeln!(f, "目的の項 (0/0 以外。実行可能な状態だけ):")?;
        let rows: Vec<Vec<String>> = total
            .terms
            .iter()
            .map(|row| {
                row_of(&row.name, &|part| {
                    part.term(&row.name)
                        .map_or_else(String::new, |mine| pair(mine.zero, mine.nonzero))
                })
            })
            .collect();
        write_table(f, &header, &rows, false)?;
        writeln!(f, "手 (引いた/実行可能):")?;
        let rows: Vec<Vec<String>> = total
            .moves
            .iter()
            .map(|row| {
                row_of(&row.name, &|part| {
                    part.mv(&row.name)
                        .map_or_else(String::new, |mine| pair(mine.drawn, mine.feasible))
                })
            })
            .collect();
        write_table(f, &header, &rows, false)
    }
}

impl fmt::Display for CoverageSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.total {
            Some(total) => {
                writeln!(f, "合計 ({} 件のデータ)", self.parts.len())?;
                write!(f, "{total}")?;
                self.write_breakdown(f)
            }
            None => f.write_str("網羅の表はありません (データが 1 つもありません)。\n"),
        }
    }
}
