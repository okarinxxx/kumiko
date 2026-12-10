use std::fmt;

use super::rng::Rng;
use crate::spec::{Assignment, AssignmentError, Name, Spec};

/// 手の種類。仕様の手の宣言 ([`Spec::moves`]) の位置である。
///
/// 評価器は、作るときに 1 度だけ [`MoveKind::named`] で名前から引いて持ち、
/// [`Trial`] に載せて返す。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MoveKind(usize);

impl MoveKind {
    /// 手の宣言を名前で引く。
    ///
    /// # Errors
    ///
    /// その名前の手が仕様に無ければ [`UnknownMove`] (宣言されている手の名前を挙げる)。
    pub fn named(spec: &Spec, name: &str) -> Result<Self, UnknownMove> {
        spec.moves()
            .iter()
            .position(|declared| declared.name.as_str() == name)
            .map(Self)
            .ok_or_else(|| UnknownMove {
                name: name.to_owned(),
                declared: spec.moves().iter().map(|m| m.name.clone()).collect(),
            })
    }

    /// [`Spec::moves`] の中の位置。
    #[must_use]
    pub const fn position(self) -> usize {
        self.0
    }
}

/// [`MoveKind::named`] が引けなかった名前と、仕様に宣言されている手の名前。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownMove {
    pub name: String,
    pub declared: Vec<Name>,
}

impl fmt::Display for UnknownMove {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "手 \"{}\" は仕様に宣言されていません。宣言されている手:",
            self.name
        )?;
        if self.declared.is_empty() {
            return f.write_str(" (無し)");
        }
        for name in &self.declared {
            write!(f, " \"{name}\"")?;
        }
        Ok(())
    }
}

impl std::error::Error for UnknownMove {}

/// 試行 1 つの結果。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Trial {
    pub kind: MoveKind,
    /// 手を当てた後の目的関数値。実行不能なら `None`。
    pub objective: Option<f64>,
}

/// 手書きの評価器の口。決定変数の状態と手の生成は、評価器が持つ。
///
/// 状態は 2 つある。**確定** (当てたままの手が無い) と、**手を当てた後** である。
///
/// | 口 | 呼ぶ状態 | 後の状態 |
/// |---|---|---|
/// | [`try_move`](Self::try_move) | 確定 | 手を当てた後 (実行不能でも) |
/// | [`commit`](Self::commit) | 手を当てた後 | 確定 (手を残す) |
/// | [`rollback`](Self::rollback) | 手を当てた後 | 確定 (手を当てる前に戻す) |
/// | [`full_evaluate`](Self::full_evaluate) | 確定 | 確定 |
/// | [`write_assignment`](Self::write_assignment) | どちらでも | 変えない |
///
/// 焼きなまし ([`anneal`](super::anneal)) はこの順を守って呼ぶ。作った直後の評価器は、初期解を持つ確定の状態である。
pub trait Evaluator {
    /// 手を 1 つ引いて当て、差分で評価する。
    ///
    /// 手を引く乱数は `rng` だけを使う。実行不能でも、状態は手を当てた後のままにする
    /// (焼きなましが必ず [`rollback`](Self::rollback) を呼ぶ)。実行可能なら、目的関数値は有限の値を返す。
    /// 有限でない値を返すと、焼きなましはその試行を取り消して止める ([`Stop::NonFiniteTrial`](super::Stop::NonFiniteTrial))。
    fn try_move(&mut self, rng: &mut Rng) -> Trial;

    /// 当てた手を確定する。
    fn commit(&mut self);

    /// 当てた手を取り消し、当てる前の状態に戻す。
    fn rollback(&mut self);

    /// 現在解を一から評価する。実行可能なら目的関数値、実行不能なら `None`。
    ///
    /// 差分で持つ合計は、この呼び出しで一からの値に合わせ直す (浮動小数のずれを戻す)。
    /// 次の [`try_move`](Self::try_move) の値は、ここで返した値からの差分になる。
    fn full_evaluate(&mut self) -> Option<f64>;

    /// 現在の状態の決定変数を、仕様の割当へ写す。全ての決定変数を写す。
    ///
    /// 手を当てた後に呼ばれたら、当てた後の状態を写す。評価器の状態は変えない。
    /// `into` は、呼ぶたびに関門の仕様から作った空の割当である。
    ///
    /// # Errors
    ///
    /// [`Assignment::set`] が返した誤りを、そのまま返す。
    fn write_assignment(&self, into: &mut Assignment) -> Result<(), AssignmentError>;
}
