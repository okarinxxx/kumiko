use std::collections::HashMap;
use std::sync::Arc;

use super::name::Name;
use super::vocabulary::{Atom, DecisionId, KeyType, Node, PlainType, QuantityId, SpecId};

/// キーは `[0, size)` の位置である。
#[derive(Debug, Clone)]
pub struct KeySpaceDecl {
    pub name: Name,
    pub key: KeyType,
    pub size: usize,
}

#[derive(Debug, Clone)]
pub struct ConstantDecl {
    pub name: Name,
    pub rows: KeyType,
    pub data: ConstantData,
}

/// 定数の表の形とセル。値無しのセルは `None`。
#[derive(Debug, Clone)]
pub enum ConstantData {
    /// 1 次元の表。セルは行のキーの順。
    Table {
        cell: PlainType,
        cells: Vec<Option<Atom>>,
    },
    /// 集合のセルを持つ 1 次元の表。セルの要素は昇順で重複が無い。
    SetTable {
        element: KeyType,
        optional: bool,
        cells: Vec<Option<Vec<usize>>>,
    },
    /// 2 次元の表。セルは行を先に並べる (`cells[行 * 列の数 + 列]`)。
    Matrix {
        columns: KeyType,
        cell: PlainType,
        cells: Vec<Option<Atom>>,
    },
}

/// 決定変数の宣言。要素のブロックへの分割で、全ての要素がちょうど 1 つのブロックに属する。
#[derive(Debug, Clone)]
pub struct DecisionDecl {
    pub name: Name,
    pub blocks: KeyType,
    pub elements: KeyType,
}

/// 量の宣言。式は、他の量・定数・決定変数の参照までの木として残る。
#[derive(Debug, Clone)]
pub struct QuantityDecl {
    pub name: Name,
    pub expr: Arc<Node>,
}

/// 制約の宣言。式が定義域の全キーで真であることを求める。
#[derive(Debug, Clone)]
pub struct ConstraintDecl {
    pub name: Name,
    pub holds: Arc<Node>,
}

/// 目的の項の宣言。目的関数値は、項の `weight × value` を宣言の順に 0.0 から足したもの。
#[derive(Debug, Clone)]
pub struct ObjectiveTermDecl {
    pub name: Name,
    pub weight: f64,
    pub value: Arc<Node>,
}

#[derive(Debug, Clone)]
pub struct MoveDecl {
    pub name: Name,
    /// 手が書く決定変数。1 つ以上で、同じ決定変数は 2 度現れない。
    pub writes: Vec<WriteDecl>,
}

#[derive(Debug, Clone, Copy)]
pub struct WriteDecl {
    pub decision: DecisionId,
    /// 動かせる要素を絞る真偽の量。`None` は全要素を動かせる。
    pub movable: Option<QuantityId>,
}

#[derive(Debug)]
pub(crate) struct Declarations {
    pub(crate) id: SpecId,
    pub(crate) key_spaces: Vec<KeySpaceDecl>,
    pub(crate) key_space_positions: HashMap<KeyType, usize>,
    pub(crate) constants: Vec<ConstantDecl>,
    pub(crate) decisions: Vec<DecisionDecl>,
    pub(crate) quantities: Vec<QuantityDecl>,
    pub(crate) constraints: Vec<ConstraintDecl>,
    pub(crate) objective_terms: Vec<ObjectiveTermDecl>,
    pub(crate) moves: Vec<MoveDecl>,
}

impl Declarations {
    pub(crate) fn key_space(&self, key: KeyType) -> Option<&KeySpaceDecl> {
        self.key_space_positions
            .get(&key)
            .map(|&position| &self.key_spaces[position])
    }
}

/// 検査済みで不変の仕様。[`SpecBuilder::finish`](super::SpecBuilder::finish) だけが作る。
///
/// 次のことが成り立つ。
///
/// - 全ての宣言に、仕様の全体で 1 つに定まる名前が付いている。
/// - 宣言は宣言の順に並び、式が指す宣言は、必ずその式より前にある。
/// - 式に現れるキー空間は全て宣言されていて、キーは範囲内にあり、実数は有限である。
///
/// 複製は安く、中身を共有する。
#[derive(Debug, Clone)]
pub struct Spec {
    declarations: Arc<Declarations>,
}

impl Spec {
    pub(crate) fn new(declarations: Declarations) -> Self {
        Self {
            declarations: Arc::new(declarations),
        }
    }

    pub(crate) fn id(&self) -> SpecId {
        self.declarations.id
    }

    #[must_use]
    pub fn key_spaces(&self) -> &[KeySpaceDecl] {
        &self.declarations.key_spaces
    }

    /// 印の型からキー空間の宣言を引く。この仕様に無いキー空間なら `None`。
    #[must_use]
    pub fn key_space(&self, key: KeyType) -> Option<&KeySpaceDecl> {
        self.declarations.key_space(key)
    }

    #[must_use]
    pub fn constants(&self) -> &[ConstantDecl] {
        &self.declarations.constants
    }

    #[must_use]
    pub fn decisions(&self) -> &[DecisionDecl] {
        &self.declarations.decisions
    }

    #[must_use]
    pub fn quantities(&self) -> &[QuantityDecl] {
        &self.declarations.quantities
    }

    #[must_use]
    pub fn constraints(&self) -> &[ConstraintDecl] {
        &self.declarations.constraints
    }

    #[must_use]
    pub fn objective_terms(&self) -> &[ObjectiveTermDecl] {
        &self.declarations.objective_terms
    }

    #[must_use]
    pub fn moves(&self) -> &[MoveDecl] {
        &self.declarations.moves
    }
}
