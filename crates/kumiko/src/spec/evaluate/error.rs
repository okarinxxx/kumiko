use std::fmt;

use crate::spec::{DeclRef, Name};

/// 整数の桁あふれが起きた算術の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArithmeticOp {
    Add,
    Subtract,
    Multiply,
    Divide,
}

/// 評価の途中で、式が値を出せなかった理由。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fault {
    /// 整数の演算が `i64` に収まらない (割り算は、最小値を -1 で割るとき)。
    IntegerOverflow {
        op: ArithmeticOp,
        lhs: i64,
        rhs: i64,
    },
    /// 整数の最小値は、符号を反転できない。
    NegateMinimum,
    IntegerDivideByZero {
        lhs: i64,
    },
    RealDivideByZero {
        lhs: f64,
    },
    /// 実数の演算の結果が有限でない。
    NonFiniteReal {
        value: f64,
    },
    /// 整数が `f64` で正確に表せない。
    InexactToReal {
        value: i64,
    },
    /// 実数を 0 の方向へ切り捨てた値が `i64` に収まらない。
    ToIntOutOfRange {
        value: f64,
    },
    /// 仕様の不変条件が破れている (確定した仕様では起きない。起きたら kumiko の不具合である)。
    BrokenSpec(&'static str),
}

/// 評価の誤り。制約の違反は誤りではなく、[`Evaluation`](super::Evaluation) の結果に載る。
#[derive(Debug, Clone, PartialEq)]
pub enum EvalError {
    /// 別の仕様で作った割当が渡された。
    ForeignAssignment,
    /// 割当に、表の無い決定変数がある。
    Unassigned { decision: Name },
    /// 量・制約・目的の項の評価で、`key` (定義域の何番目のキーか。スカラーは 0) のとき止まった。
    Computation {
        decl: DeclRef,
        key: usize,
        fault: Fault,
    },
    /// 目的の項の `重み × 値` が有限でない。
    NonFiniteObjectiveTerm { term: Name, weight: f64, value: f64 },
    /// 目的の項を足した合計が有限でない。`term` まで足したときに溢れた。
    NonFiniteObjective { term: Name },
}

impl fmt::Display for ArithmeticOp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Add => "加算",
            Self::Subtract => "減算",
            Self::Multiply => "乗算",
            Self::Divide => "除算",
        })
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IntegerOverflow { op, lhs, rhs } => {
                write!(f, "整数の{op}が桁あふれします ({lhs} と {rhs})")
            }
            Self::NegateMinimum => f.write_str("整数の最小値は符号を反転できません (桁あふれ)"),
            Self::IntegerDivideByZero { lhs } => write!(f, "整数を 0 で割っています ({lhs} / 0)"),
            Self::RealDivideByZero { lhs } => write!(f, "実数を 0 で割っています ({lhs} / 0.0)"),
            Self::NonFiniteReal { value } => {
                write!(f, "実数の結果が有限ではありません ({value})")
            }
            Self::InexactToReal { value } => {
                write!(f, "整数 {value} は実数で正確に表せません (精度の喪失)")
            }
            Self::ToIntOutOfRange { value } => {
                write!(f, "実数 {value} は整数に切り捨てて収まりません (範囲外)")
            }
            Self::BrokenSpec(what) => write!(
                f,
                "仕様の不変条件が破れています ({what})。kumiko の不具合です"
            ),
        }
    }
}

impl fmt::Display for EvalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ForeignAssignment => f.write_str(
                "別の仕様で作った割当が渡されました。割当は、評価する仕様から作ってください。",
            ),
            Self::Unassigned { decision } => write!(
                f,
                "決定変数 \"{decision}\" に割当の表がありません。全ての決定変数に表を設定してください。"
            ),
            Self::Computation { decl, key, fault } => {
                write!(f, "{decl} のキーの位置 {key} の評価で、{fault}。")
            }
            Self::NonFiniteObjectiveTerm {
                term,
                weight,
                value,
            } => write!(
                f,
                "目的の項 \"{term}\" の重み付けした値が有限ではありません (重み {weight}、値 {value})。"
            ),
            Self::NonFiniteObjective { term } => write!(
                f,
                "目的関数値が有限ではなくなりました (目的の項 \"{term}\" まで足したとき)。"
            ),
        }
    }
}

impl std::error::Error for EvalError {}

/// 割当の組み立ての誤り。どの決定変数かを名前で挙げる。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssignmentError {
    /// 別の仕様の取っ手。別の仕様の取っ手は名前を引けないので、宣言の順の位置で挙げる。
    ForeignHandle { position: usize },
    /// 表の長さが、要素のキー空間の大きさと違う。
    SizeMismatch {
        decision: Name,
        expected: usize,
        actual: usize,
    },
    /// 要素のブロックが、ブロックのキー空間の範囲外である。
    BlockOutOfRange {
        decision: Name,
        element: usize,
        block: usize,
        blocks: usize,
    },
}

impl fmt::Display for AssignmentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ForeignHandle { position } => write!(
                f,
                "別の仕様の決定変数の取っ手です (宣言の順の位置 {position})。割当は、評価する仕様の取っ手で設定してください。"
            ),
            Self::SizeMismatch {
                decision,
                expected,
                actual,
            } => write!(
                f,
                "決定変数 \"{decision}\" の表の長さ {actual} が、要素のキー空間の大きさ {expected} と違います。"
            ),
            Self::BlockOutOfRange {
                decision,
                element,
                block,
                blocks,
            } => write!(
                f,
                "決定変数 \"{decision}\" の要素 {element} のブロック {block} が範囲外です (ブロックのキー空間の大きさ {blocks})。"
            ),
        }
    }
}

impl std::error::Error for AssignmentError {}

/// 量の値を読み返せなかった理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadError {
    /// 別の仕様の量の取っ手。
    ForeignQuantity,
    /// 結果の形が量の型と合わない (確定した仕様では起きない)。
    BrokenResult,
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ForeignQuantity => "別の仕様の量の取っ手です。評価した仕様の量で読んでください。",
            Self::BrokenResult => "評価の結果の形が量の型と合いません。kumiko の不具合です。",
        })
    }
}

impl std::error::Error for ReadError {}
