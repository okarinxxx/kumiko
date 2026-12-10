//! 仕様 (正本) の宣言。
//!
//! 仕様は、問題の構造を名前の付いた宣言として書いたものである。
//! [`SpecBuilder`] に 7 種類の宣言 (キー空間・定数・決定変数・量・制約・目的の項・手) を足し、
//! [`SpecBuilder::finish`] で検査済みの [`Spec`] にする。
//!
//! - **名前。** どの宣言も名前を [`Name`] で受ける。`Name` は空の名前を表せない。
//! - **式。** 量・制約・目的の項の式は、閉じた語彙 ([`vocabulary::Op`]) だけで組む。
//!   組むのは [`Expr`] の演算子とメソッド、[`select`]・[`first_match`]・[`if_else`]・[`literal`] である。
//! - **誤り。** 型で止められる誤りはコンパイルで止まる。残りは宣言の時点か `finish` で、
//!   宣言の種類と名前を挙げた [`SpecError`] になる。
//!
//! ```
//! use kumiko::name;
//! use kumiko::spec::{Key, SpecBuilder, SpecError, Writes, select};
//!
//! struct Machine;
//! struct Job;
//!
//! fn build() -> Result<kumiko::spec::Spec, SpecError> {
//!     let mut spec = SpecBuilder::new();
//!     spec.key_space::<Machine>(name!("機械"), 2)?;
//!     spec.key_space::<Job>(name!("作業"), 3)?;
//!     let load = spec.constant_table::<Job, i64>(name!("負荷"), vec![4, 5, 6])?;
//!     let jobs_of = spec.partition::<Machine, Job>(name!("割当"))?;
//!
//!     let machine_load = spec.define(name!("機械の負荷"), select(&load, &jobs_of).sum())?;
//!     spec.constraint(name!("負荷の上限"), machine_load.le(10))?;
//!     spec.objective_term(
//!         name!("最大の負荷"),
//!         1.0,
//!         machine_load.at(Key::<Machine>::new(0)).to_real(),
//!     )?;
//!     spec.declare_move(name!("付け替え"), [Writes::all(&jobs_of)])?;
//!     spec.finish()
//! }
//!
//! let spec = build().expect("誤りの無い仕様");
//! assert_eq!(spec.quantities()[0].name.as_str(), "機械の負荷");
//! ```

/// 文書テストの前置き。小さな仕様を組み立て中のまま `spec` に置く。
macro_rules! doctest_setup {
    () => {
        "# use kumiko::name;
# use kumiko::spec::*;
# struct Machine;
# struct Job;
# let mut spec = SpecBuilder::new();
# spec.key_space::<Machine>(name!(\"機械\"), 2)?;
# spec.key_space::<Job>(name!(\"作業\"), 3)?;
# let load = spec.constant_table::<Job, i64>(name!(\"負荷\"), vec![4, 5, 6])?;
# let jobs_of = spec.partition::<Machine, Job>(name!(\"割当\"))?;
# let job_count = spec.define(name!(\"作業数\"), jobs_of.size())?;
"
    };
}

/// 対の文書テストを作る。同じ前置きの上で、`ok` はコンパイルが通って走り、`ng` はコンパイルが通らない。
///
/// 対にするのは、`ng` が狙いと別の理由で落ちていないことを、1 か所だけ違う `ok` で示すためである。
/// 安定版の rustdoc は誤りのコードを照らさない。
macro_rules! paired_doctest {
    ($code:literal, ok: $ok:literal, ng: $ng:literal $(,)?) => {
        concat!(
            "通る:\n\n```\n",
            doctest_setup!(),
            $ok,
            "\n# Ok::<(), SpecError>(())\n```\n\n通らない:\n\n```compile_fail,",
            $code,
            "\n",
            doctest_setup!(),
            $ng,
            "\n# Ok::<(), SpecError>(())\n```"
        )
    };
}

mod aggregate;
mod builder;
mod error;
mod expr;
mod key;
mod model;
mod name;
mod types;
pub mod vocabulary;

pub use aggregate::{Matrix, Row, SelectFrom, Selection, SetTable, Where, first_match, select};
pub use builder::{SpecBuilder, Writes};
pub use error::{
    Axis, CellPlace, DeclKind, DeclPosition, DeclRef, DuplicateName, KeyPlace, SpecError,
};
pub use expr::{
    ConstantHandle, DecisionHandle, Expr, Operand, Partition, Quantity, QuantityHandle, Role,
    Table, Unnamed, if_else, literal,
};
pub use key::{Key, KeySet};
pub use model::{
    ConstantData, ConstantDecl, ConstraintDecl, DecisionDecl, KeySpaceDecl, MoveDecl,
    ObjectiveTermDecl, QuantityDecl, Spec, WriteDecl,
};
pub use name::{Name, NameError};
pub use types::{
    Base, Branch, Domain, Logical, LookupBy, Numeric, Plain, Scalar, SetCell, Unify, Value,
};
