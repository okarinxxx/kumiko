use std::fmt;

use super::name::Name;

/// 宣言の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DeclKind {
    KeySpace,
    Constant,
    Decision,
    Quantity,
    Constraint,
    ObjectiveTerm,
    Move,
}

/// 誤りが起きた宣言。種類と名前で指す。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclRef {
    pub kind: DeclKind,
    pub name: Name,
}

/// 種類ごとの、宣言の順の位置 (0 から)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeclPosition {
    pub kind: DeclKind,
    pub position: usize,
}

/// 2 つ以上の宣言に付いた名前と、その名前を持つ宣言の全て。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateName {
    pub name: Name,
    /// 宣言の種類の順、種類の中では宣言の順。必ず 2 つ以上ある。
    pub holders: Vec<DeclPosition>,
}

/// 定数の表の、大きさが合わなかった辺。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// 行の数 (外側の長さ)。
    Rows,
    /// 行 `row` の列の数 (2 次元の表の内側の長さ)。
    ColumnsOfRow { row: usize },
}

/// 定数の表のセルの場所。行と列は 0 から数える。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellPlace {
    /// 1 次元の表の、行 `row` のセル。
    Table { row: usize },
    /// 2 次元の表の、行 `row`・列 `column` のセル。
    Matrix { row: usize, column: usize },
}

/// 範囲外のキーがあった場所。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyPlace {
    /// キーを値に持つ定数のセル。
    Cell(CellPlace),
    /// 集合のセルの要素 (集合の表の行 `row`)。
    SetElement { row: usize },
    /// 式のリテラル。
    Literal,
}

/// 仕様の宣言と確定の誤り。どの宣言の何が誤りかを持つ。
#[derive(Debug, Clone, PartialEq)]
pub enum SpecError {
    /// 宣言が、宣言されていないキー空間を使った。`key_type` は印の型の Rust の名前。
    KeySpaceUndeclared {
        decl: DeclRef,
        key_type: &'static str,
    },
    /// 同じ印の型のキー空間を、もう一度宣言した (大きさが同じでも誤り)。
    KeySpaceRedeclared { decl: DeclRef, declared_as: Name },
    /// 定数の表の大きさが、キー空間の大きさと違う。
    SizeMismatch {
        decl: DeclRef,
        axis: Axis,
        key_space: Name,
        expected: usize,
        actual: usize,
    },
    /// キー (定数のセル・集合のセルの要素・式のリテラル) が、キー空間の範囲外である。
    KeyOutOfRange {
        decl: DeclRef,
        place: KeyPlace,
        key_space: Name,
        size: usize,
        index: usize,
    },
    /// 定数のセルの実数が非有限である。
    NonFiniteConstant {
        decl: DeclRef,
        place: CellPlace,
        value: f64,
    },
    /// 式の実数のリテラルが非有限である。
    NonFiniteLiteral { decl: DeclRef, value: f64 },
    /// 目的の項の重みが非有限である。
    NonFiniteWeight { decl: DeclRef, value: f64 },
    /// 別の仕様の取っ手か、別の仕様の取っ手から組んだ式が混ざっている。
    ForeignHandle { decl: DeclRef },
    /// 手が、同じ決定変数を 2 度書いている。
    DecisionWrittenTwice { decl: DeclRef, decision: Name },
    /// 同じ名前が 2 つ以上の宣言に付いている。名前は、種類をまたいで仕様の全体で 1 つに定まる。
    DuplicateNames { duplicates: Vec<DuplicateName> },
}

impl DeclRef {
    pub(crate) fn new(kind: DeclKind, name: &Name) -> Self {
        Self {
            kind,
            name: name.clone(),
        }
    }
}

impl fmt::Display for DeclKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::KeySpace => "キー空間",
            Self::Constant => "定数",
            Self::Decision => "決定変数",
            Self::Quantity => "量",
            Self::Constraint => "制約",
            Self::ObjectiveTerm => "目的の項",
            Self::Move => "手",
        })
    }
}

impl fmt::Display for DeclRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} \"{}\"", self.kind, self.name)
    }
}

impl fmt::Display for CellPlace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Table { row } => write!(f, "行 {row} のセル"),
            Self::Matrix { row, column } => write!(f, "行 {row}・列 {column} のセル"),
        }
    }
}

impl fmt::Display for KeyPlace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cell(cell) => cell.fmt(f),
            Self::SetElement { row } => write!(f, "行 {row} の集合の要素"),
            Self::Literal => f.write_str("式のリテラル"),
        }
    }
}

impl fmt::Display for DeclPosition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} #{}", self.kind, self.position)
    }
}

impl fmt::Display for DuplicateName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "\"{}\" (", self.name)?;
        for (i, holder) in self.holders.iter().enumerate() {
            if i > 0 {
                f.write_str("、")?;
            }
            write!(f, "{holder}")?;
        }
        f.write_str(")")
    }
}

impl fmt::Display for SpecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::KeySpaceUndeclared { decl, key_type } => write!(
                f,
                "{decl}: キー空間が宣言されていません (キーの印の型 `{key_type}`)。key_space で先に宣言してください。"
            ),
            Self::KeySpaceRedeclared { decl, declared_as } => write!(
                f,
                "{decl}: 同じキーの印の型が、キー空間 \"{declared_as}\" として宣言済みです。同じ印の型は再宣言できません。"
            ),
            Self::SizeMismatch {
                decl,
                axis,
                key_space,
                expected,
                actual,
            } => match axis {
                Axis::Rows => write!(
                    f,
                    "{decl}: 行の数 {actual} が、行のキー空間 \"{key_space}\" の大きさ {expected} と違います。"
                ),
                Axis::ColumnsOfRow { row } => write!(
                    f,
                    "{decl}: 行 {row} の列の数 {actual} が、列のキー空間 \"{key_space}\" の大きさ {expected} と違います。"
                ),
            },
            Self::KeyOutOfRange {
                decl,
                place,
                key_space,
                size,
                index,
            } => write!(
                f,
                "{decl} の {place}: キーが範囲外です。キー空間 \"{key_space}\" の大きさ {size} に対し、位置 {index} です。"
            ),
            Self::NonFiniteConstant { decl, place, value } => {
                write!(f, "{decl} の {place}: 実数が非有限 ({value}) です。")
            }
            Self::NonFiniteLiteral { decl, value } => write!(
                f,
                "{decl}: 式の実数のリテラルが非有限 ({value}) です。有限の値で書いてください。"
            ),
            Self::NonFiniteWeight { decl, value } => {
                write!(f, "{decl}: 重みが非有限 ({value}) です。")
            }
            Self::ForeignHandle { decl } => write!(
                f,
                "{decl}: 別の仕様の取っ手か式が混ざっています。式は、同じ仕様の宣言だけから組んでください。"
            ),
            Self::DecisionWrittenTwice { decl, decision } => {
                write!(
                    f,
                    "{decl}: 同じ決定変数 \"{decision}\" を 2 度書いています。"
                )
            }
            Self::DuplicateNames { duplicates } => {
                f.write_str(
                    "同じ名前が複数の宣言に付いています。名前は仕様の全体で 1 つに定まる必要があります: ",
                )?;
                for (i, duplicate) in duplicates.iter().enumerate() {
                    if i > 0 {
                        f.write_str("、")?;
                    }
                    write!(f, "{duplicate}")?;
                }
                f.write_str("。")
            }
        }
    }
}

impl std::error::Error for SpecError {}
