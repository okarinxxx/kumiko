use std::fmt;

use crate::solve::{SHOWN_VIOLATIONS, Tolerance, write_violations};
use crate::spec::{AssignmentError, EvalError, Evaluation, Name, TermValue, Violation};

/// 文に挙げる、変わった要素の数の上限。残りは件数で言う。
pub(super) const SHOWN_CHANGES: usize = 8;

/// 評価器のどの口を呼んだ直後に、食い違ったか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Call {
    /// 照合を始めたとき (初期解を写したとき)。
    Start,
    /// `try_move` の後 (手を当てた後)。
    TryMove,
    /// `commit` の後。
    Commit,
    /// `rollback` の後。
    Rollback,
    /// `full_evaluate` の後。
    FullEvaluate,
}

/// 試行の終わり方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Settled {
    Committed,
    RolledBack,
}

/// 直前に終えた試行。取り消しが合計を戻さない誤りは、次の試行の値の食い違いとして現れるので、
/// 報告に添える。
#[derive(Debug, Clone, PartialEq)]
pub struct Previous {
    /// 何試行目か。
    pub trial: u64,
    /// 手の種類の名前 (仕様の手の宣言の名前)。
    pub move_name: Name,
    pub settled: Settled,
}

/// 食い違いが出た場所。
#[derive(Debug, Clone, PartialEq)]
pub struct Site {
    /// 何試行目か。0 は初期解。`FullEvaluate` では、直前に終えた試行の番号 (初期解なら 0)。
    pub trial: u64,
    pub after: Call,
    /// 当てている手の種類の名前。`FullEvaluate` では `None`。
    pub move_name: Option<Name>,
    /// この呼び出しの前に終えていた、直前の試行。初めての試行では `None`。
    pub previous: Option<Previous>,
}

/// 仕様の全構築の値。違反は先頭の数個だけ持ち、総数を別に持つ。
#[derive(Debug, Clone, PartialEq)]
pub struct SpecValues {
    pub objective: f64,
    /// 違反の先頭 (制約の宣言の順、キーの昇順)。
    pub violations: Vec<Violation>,
    pub violation_total: usize,
    /// 目的の項ごとの値 (宣言の順)。
    pub terms: Vec<TermValue>,
}

impl SpecValues {
    pub(super) fn of(evaluation: &Evaluation) -> Self {
        let violations = evaluation.violations();
        Self {
            objective: evaluation.objective(),
            violations: violations.iter().take(SHOWN_VIOLATIONS).cloned().collect(),
            violation_total: violations.len(),
            terms: evaluation.terms().to_vec(),
        }
    }

    #[must_use]
    pub fn is_feasible(&self) -> bool {
        self.violation_total == 0
    }
}

/// 表が違う要素 1 つ。`from` と `to` は、比べた 2 つの表でのブロックである。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    pub element: usize,
    pub from: usize,
    pub to: usize,
}

/// 表が違う要素。先頭の数個だけ持ち、総数を別に持つ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changes {
    pub shown: Vec<Change>,
    pub total: usize,
}

/// 2 つの表で、ブロックが違う要素。
pub(super) fn changed<'t>(from: &'t [usize], to: &'t [usize]) -> impl Iterator<Item = Change> + 't {
    from.iter()
        .zip(to)
        .enumerate()
        .filter(|(_, (from, to))| from != to)
        .map(|(element, (&from, &to))| Change { element, from, to })
}

impl Changes {
    /// 1 つもなければ `None`。
    pub(super) fn collect(mut changes: impl Iterator<Item = Change>) -> Option<Self> {
        let shown: Vec<Change> = changes.by_ref().take(SHOWN_CHANGES).collect();
        let total = shown.len() + changes.count();
        (total > 0).then_some(Self { shown, total })
    }
}

/// 状態を比べた 2 つの写しのうち、評価器の状態があるべきだった方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expected {
    /// `commit` の後。手を当てた後の写し。
    AfterMove,
    /// `rollback` の後。確定の写し。
    Committed,
}

/// 決定変数 1 つの、表の違い。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableDifference {
    pub decision: Name,
    /// `from` は写しのブロック、`to` は評価器のブロック。
    pub changes: Changes,
}

/// 食い違いの中身。
#[derive(Debug, Clone, PartialEq)]
pub enum Cause {
    /// 実行可能かどうかが違う (どちらの向きも)。`evaluator` は `None` なら実行不能と返した。
    Feasibility {
        evaluator: Option<f64>,
        spec: SpecValues,
    },
    /// 実行可能かどうかは合ったが、目的関数値が許容差を越えて違う。評価器の値が有限でないときも含む。
    Objective {
        evaluator: f64,
        spec: SpecValues,
        tolerance: Tolerance,
    },
    /// 手の種類の宣言に無い決定変数の表が、手を当てて変わった。`from` は確定の写し、`to` は当てた後。
    UndeclaredWrite { decision: Name, changes: Changes },
    /// `movable` が真でない (手を当てる前の状態で) 要素の、属するブロックが変わった。
    /// `from` は確定の写し、`to` は当てた後。
    NotMovable { decision: Name, changes: Changes },
    /// `commit` か `rollback` の後の状態が、あるべき写しと違う。
    StateDiffers {
        expected: Expected,
        differences: Vec<TableDifference>,
    },
}

/// 確かめられなかった理由。
#[derive(Debug, Clone, PartialEq)]
pub enum Reason {
    /// 評価器が、決定変数を割当へ写す途中で誤りを返した。
    WriteFailed(AssignmentError),
    /// 評価器が写した割当を、仕様が評価できなかった (決定変数が欠けるときを含む)。
    SpecEvaluation(EvalError),
    /// 評価器が返した手の種類が、仕様の手の宣言の外を指している。
    UnknownMoveKind { position: usize, declared: usize },
}

/// 判定が一致でなかった理由。
#[derive(Debug, Clone, PartialEq)]
pub enum Detail {
    /// 不一致。
    Mismatch(Cause),
    /// 不明。確かめられなかったので、一致ではない。
    Unknown(Reason),
}

/// 一致でなかった判定の報告。`Display` で、人が読む文になる。
#[derive(Debug, Clone, PartialEq)]
#[must_use]
pub struct Finding {
    pub site: Site,
    pub detail: Detail,
}

impl Finding {
    #[must_use]
    pub fn is_mismatch(&self) -> bool {
        matches!(self.detail, Detail::Mismatch(_))
    }

    #[must_use]
    pub fn is_unknown(&self) -> bool {
        matches!(self.detail, Detail::Unknown(_))
    }
}

impl std::error::Error for Finding {}

impl fmt::Display for Call {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Start => "初期解を写したとき",
            Self::TryMove => "手を当てた後",
            Self::Commit => "確定の後",
            Self::Rollback => "取り消しの後",
            Self::FullEvaluate => "一からの評価の後",
        })
    }
}

impl fmt::Display for Settled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Committed => "確定した",
            Self::RolledBack => "取り消した",
        })
    }
}

impl fmt::Display for Previous {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "試行 {}、手 \"{}\"、{}",
            self.trial, self.move_name, self.settled
        )
    }
}

impl fmt::Display for Site {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.trial {
            0 => f.write_str("初期解")?,
            trial => write!(f, "試行 {trial}")?,
        }
        if let Some(name) = &self.move_name {
            write!(f, "、手 \"{name}\"")?;
        }
        write!(f, "、{}", self.after)
    }
}

fn write_feasibility(f: &mut fmt::Formatter<'_>, objective: Option<f64>) -> fmt::Result {
    match objective {
        Some(value) => write!(f, "実行可能 (目的関数値 {value})"),
        None => f.write_str("実行不能"),
    }
}

fn write_spec_values(f: &mut fmt::Formatter<'_>, spec: &SpecValues) -> fmt::Result {
    if !spec.is_feasible() {
        f.write_str("\n仕様の違反:")?;
        write_violations(f, &spec.violations, spec.violation_total)?;
    }
    f.write_str("\n仕様の目的の項:")?;
    for (i, term) in spec.terms.iter().enumerate() {
        let separator = if i == 0 { " " } else { "、" };
        write!(
            f,
            "{separator}\"{}\" 重み {} × 値 {}",
            term.name, term.weight, term.value
        )?;
    }
    if spec.terms.is_empty() {
        f.write_str(" (無し)")?;
    }
    f.write_str("。")
}

fn write_changes(f: &mut fmt::Formatter<'_>, changes: &Changes) -> fmt::Result {
    for (i, change) in changes.shown.iter().enumerate() {
        let separator = if i == 0 { " " } else { "、" };
        write!(
            f,
            "{separator}要素 {} (ブロック {} → {})",
            change.element, change.from, change.to
        )?;
    }
    match changes.total.saturating_sub(changes.shown.len()) {
        0 => f.write_str("。"),
        rest => write!(f, "、ほか {rest} 件。"),
    }
}

impl fmt::Display for Cause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Feasibility { evaluator, spec } => {
                f.write_str("実行可能かどうかが違います。評価器: ")?;
                write_feasibility(f, *evaluator)?;
                f.write_str("、仕様: ")?;
                let state = if spec.is_feasible() {
                    "実行可能"
                } else {
                    "実行不能"
                };
                write!(f, "{state} (目的関数値 {})。", spec.objective)?;
                write_spec_values(f, spec)
            }
            Self::Objective {
                evaluator,
                spec,
                tolerance,
            } => {
                write!(
                    f,
                    "目的関数値が食い違っています。評価器 {evaluator}、仕様 {} (差 {}。許容差は相対 {}・絶対 {})。",
                    spec.objective,
                    (evaluator - spec.objective).abs(),
                    tolerance.relative,
                    tolerance.absolute
                )?;
                write_spec_values(f, spec)
            }
            Self::UndeclaredWrite { decision, changes } => {
                write!(
                    f,
                    "手の宣言に無い決定変数 \"{decision}\" の表が、手を当てて変わりました ({} 要素):",
                    changes.total
                )?;
                write_changes(f, changes)
            }
            Self::NotMovable { decision, changes } => {
                write!(
                    f,
                    "動かせない要素 (手を当てる前の状態で movable が真でない) の、決定変数 \"{decision}\" のブロックが変わりました ({} 要素):",
                    changes.total
                )?;
                write_changes(f, changes)
            }
            Self::StateDiffers {
                expected,
                differences,
            } => {
                f.write_str(match expected {
                    Expected::AfterMove => {
                        "確定の後の評価器の状態が、手を当てた後の写しと違います (矢印の左が写し、右が評価器)。"
                    }
                    Expected::Committed => {
                        "取り消しの後の評価器の状態が、確定の写しと違います (矢印の左が写し、右が評価器)。"
                    }
                })?;
                for difference in differences {
                    write!(
                        f,
                        "\n決定変数 \"{}\" ({} 要素):",
                        difference.decision, difference.changes.total
                    )?;
                    write_changes(f, &difference.changes)?;
                }
                Ok(())
            }
        }
    }
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WriteFailed(error) => {
                write!(f, "評価器が決定変数を割当へ写せませんでした: {error}")
            }
            Self::SpecEvaluation(error) => {
                write!(
                    f,
                    "評価器が写した割当を、仕様が評価できませんでした: {error}"
                )
            }
            Self::UnknownMoveKind { position, declared } => write!(
                f,
                "評価器が返した手の種類の位置 {position} は、仕様の手の宣言 ({declared} 個) の外です。"
            ),
        }
    }
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.detail {
            Detail::Mismatch(cause) => {
                write!(f, "照合が食い違いました ({})。\n{cause}", self.site)?;
            }
            Detail::Unknown(reason) => {
                write!(
                    f,
                    "照合で確かめられませんでした (一致ではありません) ({})。\n{reason}",
                    self.site
                )?;
            }
        }
        match &self.site.previous {
            Some(previous) => write!(f, "\n直前の試行: {previous}。"),
            None => f.write_str("\n直前の試行: 無し。"),
        }
    }
}
