use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::aggregate::{Matrix, SetTable};
use super::error::{
    Axis, CellPlace, DeclKind, DeclPosition, DeclRef, DuplicateName, KeyPlace, SpecError,
};
use super::expr::{
    ConstantHandle, DecisionHandle, Expr, Operand, Partition, Quantity, QuantityHandle, Table,
};
use super::key::Key;
use super::model::{
    ConstantData, ConstantDecl, ConstraintDecl, DecisionDecl, Declarations, KeySpaceDecl, MoveDecl,
    ObjectiveTermDecl, QuantityDecl, Spec, WriteDecl,
};
use super::name::Name;
use super::types::{Domain, Plain, Scalar, SetCell};
use super::vocabulary::{
    Atom, ConstantId, DecisionId, DomainType, KeyType, Node, Op, PlainType, QuantityId,
    SelectedValues, SpecId, ValueType,
};

/// 組み立て中の仕様。問題の構造を、名前の付いた宣言として書く。
///
/// 宣言は 7 種類ある: キー空間、定数、決定変数、量、制約、目的の項、手。
/// どの宣言も名前を [`Name`] で受ける。誤った宣言は、その場で [`SpecError`] を返し、仕様には入らない。
/// [`finish`](Self::finish) が名前の重複を確かめて、不変の [`Spec`] にする。
/// 組み立て中の仕様を評価する口は無い。
///
/// 式が指せるのは、先に宣言したものだけである (取っ手は宣言が返す)。
/// 取っ手と、取っ手から組んだ式は、それを作った仕様にだけ使える。
#[derive(Debug)]
pub struct SpecBuilder {
    declarations: Declarations,
}

/// 手が書く決定変数 1 つ。[`SpecBuilder::declare_move`] に渡す。
#[derive(Debug, Clone, Copy)]
pub struct Writes {
    decision: DecisionId,
    movable: Option<QuantityId>,
}

impl Writes {
    /// 決定変数を、全要素を動かせるものとして書く。
    pub fn all<B: 'static, E: 'static>(decision: &Partition<B, E>) -> Self {
        Self {
            decision: decision.role().0,
            movable: None,
        }
    }

    /// 決定変数を、動かせる要素を絞って書く。
    ///
    /// `movable` は、要素を定義域に持つ真偽の量で、真になる要素だけを動かせる。
    /// 名前の付いた量だけを受ける (手の定義域を、名前で読めるようにするため)。
    #[doc = paired_doctest!(
        "E0308",
        ok: "let heavy = spec.define(name!(\"重い\"), load.gt(4))?;\nlet write = Writes::only(&jobs_of, &heavy);",
        ng: "let write = Writes::only(&jobs_of, &load.gt(4));"
    )]
    pub fn only<B: 'static, E: 'static>(
        decision: &Partition<B, E>,
        movable: &Quantity<Key<E>, bool>,
    ) -> Self {
        Self {
            decision: decision.role().0,
            movable: Some(movable.role().0),
        }
    }
}

impl SpecBuilder {
    #[must_use]
    pub fn new() -> Self {
        Self {
            declarations: Declarations {
                id: SpecId::fresh(),
                key_spaces: Vec::new(),
                key_space_positions: HashMap::new(),
                constants: Vec::new(),
                decisions: Vec::new(),
                quantities: Vec::new(),
                constraints: Vec::new(),
                objective_terms: Vec::new(),
                moves: Vec::new(),
            },
        }
    }

    /// キー空間 `K` を `[0, size)` として宣言する。定数・決定変数・式が使うキー空間は、先に宣言する。
    ///
    /// # Errors
    ///
    /// 同じ印の型 `K` が宣言済みなら [`SpecError::KeySpaceRedeclared`] (大きさが同じでも)。
    ///
    /// # 名前は `Name` だけを受ける
    #[doc = paired_doctest!(
        "E0308",
        ok: "struct Order;\nspec.key_space::<Order>(name!(\"注文\"), 4)?;",
        ng: "struct Order;\nspec.key_space::<Order>(\"注文\", 4)?;"
    )]
    pub fn key_space<K: 'static>(&mut self, name: Name, size: usize) -> Result<(), SpecError> {
        let key = KeyType::of::<K>();
        if let Some(existing) = self.declarations.key_space(key) {
            return Err(SpecError::KeySpaceRedeclared {
                decl: DeclRef::new(DeclKind::KeySpace, &name),
                declared_as: existing.name.clone(),
            });
        }
        let position = self.declarations.key_spaces.len();
        self.declarations.key_space_positions.insert(key, position);
        self.declarations
            .key_spaces
            .push(KeySpaceDecl { name, key, size });
        Ok(())
    }

    /// 1 次元の定数の表を宣言する。セルは行のキーの順に並べる。
    ///
    /// セルの型は `i64`・`f64`・`bool`・[`Key<J>`]と、それらの `Option` (値無しのあるセル)。
    /// 返る取っ手は、キー空間 `K` を定義域に持つ式として使える。
    ///
    /// # Errors
    ///
    /// - 行のキー空間か、セルのキーのキー空間が未宣言なら [`SpecError::KeySpaceUndeclared`]
    /// - セルの数が行のキー空間の大きさと違えば [`SpecError::SizeMismatch`]
    /// - セルのキーが範囲外なら [`SpecError::KeyOutOfRange`]
    /// - セルの実数が非有限なら [`SpecError::NonFiniteConstant`]
    ///
    /// # 名前は `Name` だけを受ける
    #[doc = paired_doctest!(
        "E0308",
        ok: "let due = spec.constant_table::<Job, f64>(name!(\"納期\"), vec![1.0, 2.0, 3.0])?;",
        ng: "let due = spec.constant_table::<Job, f64>(\"納期\", vec![1.0, 2.0, 3.0])?;"
    )]
    pub fn constant_table<K: 'static, C: Plain>(
        &mut self,
        name: Name,
        cells: Vec<C>,
    ) -> Result<Table<K, C>, SpecError> {
        let decl = DeclRef::new(DeclKind::Constant, &name);
        let rows = KeyType::of::<K>();
        self.check_len(&decl, Axis::Rows, rows, cells.len())?;
        let cell = C::plain_type();
        let cells = self.checked_cells(
            &decl,
            cell,
            cells
                .into_iter()
                .enumerate()
                .map(|(row, value)| (CellPlace::Table { row }, value)),
        )?;
        let id = self.push_constant(ConstantDecl {
            name,
            rows,
            data: ConstantData::Table { cell, cells },
        });
        Ok(Expr::with_role(Op::Constant(id), ConstantHandle(id)))
    }

    /// 集合のセルを持つ 1 次元の定数の表を宣言する。
    ///
    /// セルの型は [`KeySet<J>`](super::KeySet) か、その `Option` (値無しのあるセル)。
    /// 返る取っ手は式としては使えず、[`Where::member`](super::Where::member) の列にだけ使える。
    ///
    /// # Errors
    ///
    /// - 行のキー空間か、要素のキー空間が未宣言なら [`SpecError::KeySpaceUndeclared`]
    /// - セルの数が行のキー空間の大きさと違えば [`SpecError::SizeMismatch`]
    /// - 集合の要素が範囲外なら [`SpecError::KeyOutOfRange`]
    ///
    /// # 名前は `Name` だけを受ける
    #[doc = paired_doctest!(
        "E0308",
        ok: "let allowed = spec.constant_set_table::<Job, KeySet<Machine>>(name!(\"使える機械\"), vec![KeySet::new(); 3])?;",
        ng: "let allowed = spec.constant_set_table::<Job, KeySet<Machine>>(\"使える機械\", vec![KeySet::new(); 3])?;"
    )]
    pub fn constant_set_table<K: 'static, C: SetCell>(
        &mut self,
        name: Name,
        cells: Vec<C>,
    ) -> Result<SetTable<K, C::Element>, SpecError> {
        let decl = DeclRef::new(DeclKind::Constant, &name);
        let rows = KeyType::of::<K>();
        let element = KeyType::of::<C::Element>();
        self.check_len(&decl, Axis::Rows, rows, cells.len())?;
        self.declared_key_space(&decl, element)?;
        let cells = cells
            .into_iter()
            .enumerate()
            .map(|(row, cell)| {
                let elements = cell.into_elements();
                for &index in elements.iter().flatten() {
                    self.check_key(&decl, element, KeyPlace::SetElement { row }, index)?;
                }
                Ok(elements)
            })
            .collect::<Result<Vec<_>, SpecError>>()?;
        let id = self.push_constant(ConstantDecl {
            name,
            rows,
            data: ConstantData::SetTable {
                element,
                optional: C::OPTIONAL,
                cells,
            },
        });
        Ok(SetTable::new(id))
    }

    /// 2 次元の定数の表を宣言する。外側が行 (キー空間 `R`)、内側が列 (キー空間 `C`) である。
    ///
    /// セルの型は 1 次元の表と同じ (集合は置けない)。対称である必要は無い。
    ///
    /// # Errors
    ///
    /// - 行・列・セルのキーのキー空間が未宣言なら [`SpecError::KeySpaceUndeclared`]
    /// - 行の数か、どれかの行の列の数が、キー空間の大きさと違えば [`SpecError::SizeMismatch`]
    /// - セルのキーが範囲外なら [`SpecError::KeyOutOfRange`]
    /// - セルの実数が非有限なら [`SpecError::NonFiniteConstant`]
    ///
    /// # 名前は `Name` だけを受ける
    #[doc = paired_doctest!(
        "E0308",
        ok: "let speed = spec.constant_matrix::<Machine, Job, f64>(name!(\"速さ\"), vec![vec![1.0; 3]; 2])?;",
        ng: "let speed = spec.constant_matrix::<Machine, Job, f64>(\"速さ\", vec![vec![1.0; 3]; 2])?;"
    )]
    pub fn constant_matrix<R: 'static, C: 'static, V: Plain>(
        &mut self,
        name: Name,
        cells: Vec<Vec<V>>,
    ) -> Result<Matrix<R, C, V>, SpecError> {
        let decl = DeclRef::new(DeclKind::Constant, &name);
        let rows = KeyType::of::<R>();
        let columns = KeyType::of::<C>();
        self.check_len(&decl, Axis::Rows, rows, cells.len())?;
        self.declared_key_space(&decl, columns)?;
        for (row, cells_of_row) in cells.iter().enumerate() {
            self.check_len(
                &decl,
                Axis::ColumnsOfRow { row },
                columns,
                cells_of_row.len(),
            )?;
        }
        let cell = V::plain_type();
        let cells = self.checked_cells(
            &decl,
            cell,
            cells
                .into_iter()
                .enumerate()
                .flat_map(|(row, cells_of_row)| {
                    cells_of_row
                        .into_iter()
                        .enumerate()
                        .map(move |(column, value)| (CellPlace::Matrix { row, column }, value))
                }),
        )?;
        let id = self.push_constant(ConstantDecl {
            name,
            rows,
            data: ConstantData::Matrix {
                columns,
                cell,
                cells,
            },
        });
        Ok(Matrix::new(id))
    }

    /// 決定変数 (要素 `E` のブロック `B` への分割) を宣言する。
    ///
    /// # Errors
    ///
    /// ブロックか要素のキー空間が未宣言なら [`SpecError::KeySpaceUndeclared`]。
    ///
    /// # 名前は `Name` だけを受ける
    #[doc = paired_doctest!(
        "E0308",
        ok: "let backup = spec.partition::<Machine, Job>(name!(\"予備の割当\"))?;",
        ng: "let backup = spec.partition::<Machine, Job>(\"予備の割当\")?;"
    )]
    pub fn partition<B: 'static, E: 'static>(
        &mut self,
        name: Name,
    ) -> Result<Partition<B, E>, SpecError> {
        let decl = DeclRef::new(DeclKind::Decision, &name);
        let blocks = KeyType::of::<B>();
        let elements = KeyType::of::<E>();
        self.declared_key_space(&decl, blocks)?;
        self.declared_key_space(&decl, elements)?;
        let id = DecisionId::new(self.declarations.id, self.declarations.decisions.len());
        self.declarations.decisions.push(DecisionDecl {
            name,
            blocks,
            elements,
        });
        Ok(Expr::with_role(Op::Decision(id), DecisionHandle(id)))
    }

    /// 名前の付いた量を宣言する。量の式は、他の量・定数・決定変数の参照までの木として仕様に残る。
    ///
    /// 式を持たない量は宣言できない。式は閉じた語彙で組んだものだけで、クロージャは渡せない。
    /// 返る取っ手は、その量への参照である式として使う。
    ///
    /// # Errors
    ///
    /// - 別の仕様の取っ手が混ざっていれば [`SpecError::ForeignHandle`]
    /// - 式に現れるキー空間が未宣言なら [`SpecError::KeySpaceUndeclared`]
    /// - キーのリテラルが範囲外なら [`SpecError::KeyOutOfRange`]
    /// - 実数のリテラルが非有限なら [`SpecError::NonFiniteLiteral`]
    ///
    /// # 名前は `Name` だけを受ける
    #[doc = paired_doctest!(
        "E0308",
        ok: "let doubled = spec.define(name!(\"負荷の 2 倍\"), &load * 2)?;",
        ng: "let doubled = spec.define(\"負荷の 2 倍\", &load * 2)?;"
    )]
    ///
    /// # 式でないものは量にできない
    #[doc = paired_doctest!(
        "E0277",
        ok: "let doubled = spec.define(name!(\"負荷の 2 倍\"), &load * 2)?;",
        ng: "let doubled = spec.define::<Key<Job>, _>(name!(\"負荷の 2 倍\"), |job: usize| job * 2)?;"
    )]
    pub fn define<D: Domain, O: Operand<D>>(
        &mut self,
        name: Name,
        expr: O,
    ) -> Result<Quantity<D, O::Value>, SpecError> {
        let decl = DeclRef::new(DeclKind::Quantity, &name);
        let expr = self.checked_expr(&decl, expr)?;
        let id = QuantityId::new(self.declarations.id, self.declarations.quantities.len());
        self.declarations
            .quantities
            .push(QuantityDecl { name, expr });
        Ok(Expr::with_role(Op::Quantity(id), QuantityHandle(id)))
    }

    /// 制約を宣言する。式が定義域の全キーで真であることを求める。
    ///
    /// 式は `bool` で、値無しになりうる式は受けない。
    /// 値無しの読み方を、成立なら `value_or(true)`、不成立なら `value_or(false)` で書く。
    ///
    /// # Errors
    ///
    /// [`define`](Self::define) と同じ。
    ///
    /// # 名前は `Name` だけを受ける
    #[doc = paired_doctest!(
        "E0308",
        ok: "spec.constraint(name!(\"上限\"), job_count.le(3))?;",
        ng: "spec.constraint(\"上限\", job_count.le(3))?;"
    )]
    ///
    /// # 値無しになりうる式は制約にできない
    #[doc = paired_doctest!(
        "E0271",
        ok: "spec.constraint(name!(\"先頭は軽い\"), load.at(jobs_of.first()).le(4).value_or(true))?;",
        ng: "spec.constraint(name!(\"先頭は軽い\"), load.at(jobs_of.first()).le(4))?;"
    )]
    pub fn constraint<D: Domain, O: Operand<D, Value = bool>>(
        &mut self,
        name: Name,
        holds: O,
    ) -> Result<(), SpecError> {
        let decl = DeclRef::new(DeclKind::Constraint, &name);
        let holds = self.checked_expr(&decl, holds)?;
        self.declarations
            .constraints
            .push(ConstraintDecl { name, holds });
        Ok(())
    }

    /// 目的の項を宣言する。目的関数値は、項の `weight × value` を宣言の順に 0.0 から足したもの (最小化)。
    ///
    /// `value` はスカラーの実数の式である。
    ///
    /// # Errors
    ///
    /// 重みが非有限なら [`SpecError::NonFiniteWeight`]。ほかは [`define`](Self::define) と同じ。
    ///
    /// # 名前は `Name` だけを受ける
    #[doc = paired_doctest!(
        "E0308",
        ok: "spec.objective_term(name!(\"総量\"), 1.0, load.sum_all_keys().to_real())?;",
        ng: "spec.objective_term(\"総量\", 1.0, load.sum_all_keys().to_real())?;"
    )]
    ///
    /// # スカラーの実数でない式は目的の項にできない
    #[doc = paired_doctest!(
        "E0271",
        ok: "spec.objective_term(name!(\"総量\"), 1.0, load.sum_all_keys().to_real())?;",
        ng: "spec.objective_term(name!(\"総量\"), 1.0, load.sum_all_keys())?;"
    )]
    pub fn objective_term<O: Operand<Scalar, Value = f64>>(
        &mut self,
        name: Name,
        weight: f64,
        value: O,
    ) -> Result<(), SpecError> {
        let decl = DeclRef::new(DeclKind::ObjectiveTerm, &name);
        if !weight.is_finite() {
            return Err(SpecError::NonFiniteWeight {
                decl,
                value: weight,
            });
        }
        let value = self.checked_expr(&decl, value)?;
        self.declarations.objective_terms.push(ObjectiveTermDecl {
            name,
            weight,
            value,
        });
        Ok(())
    }

    /// 手を宣言する。手が書く決定変数と、動かせる要素の絞りを持つ (手の実行はしない)。
    ///
    /// `writes` は [`Writes::all`] か [`Writes::only`] を 1 つ以上。
    ///
    /// # Errors
    ///
    /// - 別の仕様の取っ手が混ざっていれば [`SpecError::ForeignHandle`]
    /// - 同じ決定変数を 2 度書いていれば [`SpecError::DecisionWrittenTwice`]
    ///
    /// # 名前は `Name` だけを受ける
    #[doc = paired_doctest!(
        "E0308",
        ok: "spec.declare_move(name!(\"付け替え\"), [Writes::all(&jobs_of)])?;",
        ng: "spec.declare_move(\"付け替え\", [Writes::all(&jobs_of)])?;"
    )]
    ///
    /// # 何も書かない手は宣言できない
    #[doc = paired_doctest!(
        "E0080",
        ok: "spec.declare_move(name!(\"付け替え\"), [Writes::all(&jobs_of)])?;",
        ng: "spec.declare_move(name!(\"付け替え\"), [])?;"
    )]
    pub fn declare_move<const N: usize>(
        &mut self,
        name: Name,
        writes: [Writes; N],
    ) -> Result<(), SpecError> {
        const {
            assert!(
                N > 0,
                "declare_move には、書く決定変数を Writes で 1 つ以上渡してください。"
            );
        }
        let decl = DeclRef::new(DeclKind::Move, &name);
        let mut declared: Vec<WriteDecl> = Vec::with_capacity(N);
        for write in writes {
            self.check_owner(&decl, write.decision.owner())?;
            if let Some(movable) = write.movable {
                self.check_owner(&decl, movable.owner())?;
            }
            if declared.iter().any(|w| w.decision == write.decision) {
                return Err(SpecError::DecisionWrittenTwice {
                    decl,
                    decision: self.declarations.decisions[write.decision.index()]
                        .name
                        .clone(),
                });
            }
            declared.push(WriteDecl {
                decision: write.decision,
                movable: write.movable,
            });
        }
        self.declarations.moves.push(MoveDecl {
            name,
            writes: declared,
        });
        Ok(())
    }

    /// 宣言を確定して、不変の [`Spec`] を作る。
    ///
    /// # Errors
    ///
    /// 同じ名前が 2 つ以上の宣言に付いていれば [`SpecError::DuplicateNames`]。
    /// 名前の一意は、種類をまたいで仕様の全体で見る。誤りは、重複した名前の全てと、
    /// その名前を持つ宣言の全て (種類と、種類ごとの位置) を挙げる。
    ///
    /// # 確定していない仕様は `Spec` として使えない
    #[doc = paired_doctest!(
        "E0308",
        ok: "let finished: Spec = spec.finish()?;",
        ng: "let finished: Spec = spec;"
    )]
    pub fn finish(self) -> Result<Spec, SpecError> {
        let duplicates = self.duplicate_names();
        if duplicates.is_empty() {
            Ok(Spec::new(self.declarations))
        } else {
            Err(SpecError::DuplicateNames { duplicates })
        }
    }

    fn duplicate_names(&self) -> Vec<DuplicateName> {
        fn list<T>(
            kind: DeclKind,
            decls: &[T],
            name: fn(&T) -> &Name,
        ) -> impl Iterator<Item = (DeclPosition, &Name)> {
            decls
                .iter()
                .enumerate()
                .map(move |(position, decl)| (DeclPosition { kind, position }, name(decl)))
        }
        let d = &self.declarations;
        let all = list(DeclKind::KeySpace, &d.key_spaces, |decl| &decl.name)
            .chain(list(DeclKind::Constant, &d.constants, |decl| &decl.name))
            .chain(list(DeclKind::Decision, &d.decisions, |decl| &decl.name))
            .chain(list(DeclKind::Quantity, &d.quantities, |decl| &decl.name))
            .chain(list(DeclKind::Constraint, &d.constraints, |decl| {
                &decl.name
            }))
            .chain(list(DeclKind::ObjectiveTerm, &d.objective_terms, |decl| {
                &decl.name
            }))
            .chain(list(DeclKind::Move, &d.moves, |decl| &decl.name));

        let mut groups: Vec<DuplicateName> = Vec::new();
        let mut group_of: HashMap<&Name, usize> = HashMap::new();
        for (holder, name) in all {
            let group = *group_of.entry(name).or_insert_with(|| {
                groups.push(DuplicateName {
                    name: name.clone(),
                    holders: Vec::new(),
                });
                groups.len() - 1
            });
            groups[group].holders.push(holder);
        }
        groups.retain(|group| group.holders.len() >= 2);
        groups
    }

    fn push_constant(&mut self, decl: ConstantDecl) -> ConstantId {
        let id = ConstantId::new(self.declarations.id, self.declarations.constants.len());
        self.declarations.constants.push(decl);
        id
    }

    fn declared_key_space(&self, decl: &DeclRef, key: KeyType) -> Result<&KeySpaceDecl, SpecError> {
        self.declarations
            .key_space(key)
            .ok_or_else(|| SpecError::KeySpaceUndeclared {
                decl: decl.clone(),
                key_type: key.rust_name(),
            })
    }

    fn check_len(
        &self,
        decl: &DeclRef,
        axis: Axis,
        key: KeyType,
        actual: usize,
    ) -> Result<(), SpecError> {
        let space = self.declared_key_space(decl, key)?;
        if actual == space.size {
            Ok(())
        } else {
            Err(SpecError::SizeMismatch {
                decl: decl.clone(),
                axis,
                key_space: space.name.clone(),
                expected: space.size,
                actual,
            })
        }
    }

    fn check_key(
        &self,
        decl: &DeclRef,
        key: KeyType,
        place: KeyPlace,
        index: usize,
    ) -> Result<(), SpecError> {
        let space = self.declared_key_space(decl, key)?;
        if index < space.size {
            Ok(())
        } else {
            Err(SpecError::KeyOutOfRange {
                decl: decl.clone(),
                place,
                key_space: space.name.clone(),
                size: space.size,
                index,
            })
        }
    }

    fn check_atom(
        &self,
        decl: &DeclRef,
        key_space: Option<KeyType>,
        atom: Atom,
        place: KeyPlace,
        non_finite: impl FnOnce(f64) -> SpecError,
    ) -> Result<(), SpecError> {
        match (atom, key_space) {
            (Atom::Real(value), _) if !value.is_finite() => Err(non_finite(value)),
            (Atom::Key(index), Some(key)) => self.check_key(decl, key, place, index),
            _ => Ok(()),
        }
    }

    fn checked_cells<C: Plain>(
        &self,
        decl: &DeclRef,
        cell: PlainType,
        cells: impl IntoIterator<Item = (CellPlace, C)>,
    ) -> Result<Vec<Option<Atom>>, SpecError> {
        let key_space = ValueType::Plain(cell).key_type();
        if let Some(key) = key_space {
            self.declared_key_space(decl, key)?;
        }
        cells
            .into_iter()
            .map(|(place, value)| {
                let atom = value.into_cell();
                if let Some(atom) = atom {
                    self.check_atom(decl, key_space, atom, KeyPlace::Cell(place), |value| {
                        SpecError::NonFiniteConstant {
                            decl: decl.clone(),
                            place,
                            value,
                        }
                    })?;
                }
                Ok(atom)
            })
            .collect()
    }

    fn check_owner(&self, decl: &DeclRef, owner: SpecId) -> Result<(), SpecError> {
        if owner == self.declarations.id {
            Ok(())
        } else {
            Err(SpecError::ForeignHandle { decl: decl.clone() })
        }
    }

    fn checked_expr<D: Domain>(
        &self,
        decl: &DeclRef,
        expr: impl Operand<D>,
    ) -> Result<Arc<Node>, SpecError> {
        let root = expr.into_node();
        let mut seen: HashSet<*const Node> = HashSet::new();
        let mut pending = vec![&root];
        while let Some(node) = pending.pop() {
            if seen.insert(Arc::as_ptr(node)) {
                self.check_node(decl, node)?;
                node.op.for_each_child(|child| pending.push(child));
            }
        }
        Ok(root)
    }

    fn check_node(&self, decl: &DeclRef, node: &Node) -> Result<(), SpecError> {
        if let DomainType::Keys(key) = node.domain {
            self.declared_key_space(decl, key)?;
        }
        if let Some(key) = node.value.key_type() {
            self.declared_key_space(decl, key)?;
        }
        match &node.op {
            Op::Literal(atom) => self.check_atom(
                decl,
                node.value.key_type(),
                *atom,
                KeyPlace::Literal,
                |value| SpecError::NonFiniteLiteral {
                    decl: decl.clone(),
                    value,
                },
            ),
            Op::Constant(constant)
            | Op::MatrixLookup {
                matrix: constant, ..
            }
            | Op::PairwiseSum {
                costs: constant, ..
            } => self.check_owner(decl, constant.owner()),
            Op::Decision(decision) | Op::ReverseMap(decision) => {
                self.check_owner(decl, decision.owner())
            }
            Op::Quantity(quantity) => self.check_owner(decl, quantity.owner()),
            Op::Aggregate(_, selection) => match &selection.values {
                SelectedValues::MatrixRow { matrix, .. } => self.check_owner(decl, matrix.owner()),
                SelectedValues::Column(_) => Ok(()),
            },
            Op::FirstMatch(conditions) => conditions
                .iter()
                .try_for_each(|condition| self.check_owner(decl, condition.column.owner())),
            Op::Unary(..)
            | Op::Binary(..)
            | Op::If { .. }
            | Op::Lookup { .. }
            | Op::SumBy { .. }
            | Op::SumKeys(_) => Ok(()),
        }
    }
}

impl Default for SpecBuilder {
    fn default() -> Self {
        Self::new()
    }
}
