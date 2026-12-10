//! 式の語彙。仕様の式は、ここにある節だけで組む。
//!
//! 語彙は [`Op`] の 1 つの列挙型に集めてある。評価と描画は `match` の網羅で全ての語彙を扱う。
//! この木は読むための形で、利用者は節から式を作れない (式は [`Expr`](super::Expr) の口からだけ組む)。
//!
//! 値無しの規則: 算術・比較・変換・二項の最大と最小は、どちらかの辺が値無しなら値無し。
//! `And`・`Or` は Kleene の 3 値。集約は値無しの値を飛ばす。

use std::any::{TypeId, type_name};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct SpecId(u64);

impl SpecId {
    pub(crate) fn fresh() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

macro_rules! declaration_id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub struct $name {
            owner: SpecId,
            index: usize,
        }

        impl $name {
            pub(crate) fn new(owner: SpecId, index: usize) -> Self {
                Self { owner, index }
            }

            pub(crate) fn owner(self) -> SpecId {
                self.owner
            }

            /// 宣言の順の位置。種類ごとに 0 から数える。
            #[must_use]
            pub fn index(self) -> usize {
                self.index
            }
        }
    };
}

declaration_id!(
    /// 定数の宣言を指す。[`Spec::constants`](super::Spec::constants) の位置を持つ。
    ConstantId
);
declaration_id!(
    /// 決定変数の宣言を指す。[`Spec::decisions`](super::Spec::decisions) の位置を持つ。
    DecisionId
);
declaration_id!(
    /// 量の宣言を指す。[`Spec::quantities`](super::Spec::quantities) の位置を持つ。
    QuantityId
);

/// キー空間を、利用者の印の型で指す。[`Spec::key_space`](super::Spec::key_space) で宣言を引く。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyType {
    id: TypeId,
    rust_name: &'static str,
}

impl KeyType {
    #[must_use]
    pub fn of<K: 'static>() -> Self {
        Self {
            id: TypeId::of::<K>(),
            rust_name: type_name::<K>(),
        }
    }

    /// 印の型の Rust の名前。宣言の名前ではない (未宣言のキー空間を誤りの文で指すのに使う)。
    #[must_use]
    pub fn rust_name(self) -> &'static str {
        self.rust_name
    }
}

/// 式の定義域。式は、定義域の全キーで 1 つずつ値を持つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DomainType {
    /// 値を 1 つだけ持つ。
    Scalar,
    Keys(KeyType),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BaseType {
    Int,
    Real,
    Bool,
    Key(KeyType),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PlainType {
    pub base: BaseType,
    pub optional: bool,
}

/// 集合は値無しにならない (空の集合がその役を担う)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ValueType {
    Plain(PlainType),
    /// キーの集合。昇順で重複が無い。
    Set(KeyType),
}

impl ValueType {
    #[must_use]
    pub fn key_type(self) -> Option<KeyType> {
        match self {
            Self::Plain(PlainType {
                base: BaseType::Key(key),
                ..
            })
            | Self::Set(key) => Some(key),
            Self::Plain(_) => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Atom {
    Int(i64),
    Real(f64),
    Bool(bool),
    /// キーの位置。キー空間は、持ち主 (節か表) の型が決める。
    Key(usize),
}

/// 式の節。`domain` と `value` は、式を組んだ型から写したものである。
#[derive(Debug, Clone)]
pub struct Node {
    pub op: Op,
    pub domain: DomainType,
    pub value: ValueType,
}

/// 語彙の全て。
#[derive(Debug, Clone)]
pub enum Op {
    Literal(Atom),
    /// 1 次元の定数の表。キー k の値はセル k。
    Constant(ConstantId),
    /// 決定変数 (分割)。ブロック b の値は、b に属する要素の集合。
    Decision(DecisionId),
    /// 名前の付いた量の参照。
    Quantity(QuantityId),
    /// キーごとの単項の演算。
    Unary(UnaryOp, Arc<Node>),
    /// キーごとの二項の演算。
    Binary(BinaryOp, Arc<Node>, Arc<Node>),
    /// 条件で値を選ぶ。採った側だけを評価する。
    If {
        condition: Arc<Node>,
        when_true: Arc<Node>,
        when_false: Arc<Node>,
    },
    /// 表引き `table[index]`。キー k の値は `table[index[k]]`。値無しの添字は値無しを引く。
    Lookup {
        table: Arc<Node>,
        index: Arc<Node>,
    },
    /// `行列[row][column]`。キー k の値は `行列[row[k]][column[k]]`。どちらかが値無しなら値無し。
    MatrixLookup {
        matrix: ConstantId,
        row: Arc<Node>,
        column: Arc<Node>,
    },
    /// 選んだ値の集約。
    Aggregate(AggregateOp, Selection),
    /// 集合の 2 要素の対のコストの和。`Σ_{i < j, i, j ∈ keys[k]} costs[i][j]`。値無しのセルは寄与しない。
    PairwiseSum {
        keys: Arc<Node>,
        costs: ConstantId,
    },
    /// 分割の逆写像。要素 e の値は、e を含むブロック。
    ReverseMap(DecisionId),
    /// 群ごとの和。群 g の値は `Σ_{k : groups[k] == g} values[k]`。値無しの行は寄与しない。
    SumBy {
        values: Arc<Node>,
        groups: Arc<Node>,
    },
    /// 全キーの和 (スカラー)。値無しは寄与しない。
    SumKeys(Arc<Node>),
    /// 全ての条件に合う最初の行 (行のキーが最小のもの) のキー。合う行が無ければ値無し。
    /// 行のキー空間は、節の値の型が持つ。
    FirstMatch(Vec<MatchCondition>),
    /// 定義域のキーそのもの。キー k の値は k。
    OwnKey,
    /// 選んだ値の多重集合が等しいキーのうち、最小のもの。
    ///
    /// キー k の値は、多重集合 `{値[j] : j ∈ 集合[g]}` が k のものと等しい最小の g。
    /// 値無しも 1 つの値に数える。k 自身が合うので、値無しは無い。
    MultisetClass(Selection),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnaryOp {
    Negate,
    Not,
    /// 整数から実数へ。
    ToReal,
    /// 実数から整数へ。0 の方向へ切り捨てる。
    ToInt,
    Ceil,
    Floor,
    /// 値が有るか。
    HasValue,
    /// 集合の要素数。
    Size,
    /// 集合の最小の要素。空なら値無し。
    First,
    /// 実数の平方根。負の値は評価の誤り。
    Sqrt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BinaryOp {
    Add,
    Subtract,
    Multiply,
    Divide,
    Compare(Comparison),
    And,
    Or,
    /// 大きい方。同値なら左辺。
    Max,
    /// 小さい方。同値なら左辺。
    Min,
    /// 左辺が有値ならその値、値無しなら右辺。
    ValueOr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Comparison {
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AggregateOp {
    /// 値の和。空なら 0。
    Sum,
    /// 値の最大。有値が無ければ値無し。
    Max,
    /// 値の最小。有値が無ければ値無し。
    Min,
    /// 値が最大の要素のキー。同値なら小さいキー。
    ArgMax,
    /// 値が最小の要素のキー。同値なら小さいキー。
    ArgMin,
    /// 値が真の要素の数。
    CountIf,
    /// 値が真の要素が 1 つでもあるか。
    AnyOf,
    /// 相異なる値の数。
    CountDistinct,
    /// 値が全て等しいか。空と、全てが値無しのときは真。
    AllEqual,
    /// 値 (キー) の重複を除いた集合。
    Distinct,
    /// 値 (集合) の和集合。
    Union,
}

/// 選んだ値の並び。キー k で `{(j, values[j]) : j ∈ keys[k]}` を j の昇順に並べたもの。
#[derive(Debug, Clone)]
pub struct Selection {
    pub values: SelectedValues,
    pub keys: Arc<Node>,
}

#[derive(Debug, Clone)]
pub enum SelectedValues {
    /// 定義域が要素のキー空間の式。要素 j の値は `式[j]`。
    Column(Arc<Node>),
    /// 行を選んだ行列。要素 j の値は `行列[row[k]][j]` で、行が値無しなら全て値無し。
    MatrixRow { matrix: ConstantId, row: Arc<Node> },
}

/// [`Op::FirstMatch`] の条件 1 つ。行 r は、「`input` `test` `column[r]`」が成り立つときに合う。
/// 値無しのセルは何にでも合う。入力が値無しで、セルが値無しでない条件は合わない。
#[derive(Debug, Clone)]
pub struct MatchCondition {
    pub input: Arc<Node>,
    pub test: MatchTest,
    /// 行のキー空間を行に持つ、1 次元の定数の表。
    pub column: ConstantId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MatchTest {
    Compare(Comparison),
    /// 入力が、集合のセルの要素のどれかと等しい。
    Member,
}

impl Op {
    pub(crate) fn for_each_child<'a>(&'a self, mut visit: impl FnMut(&'a Arc<Node>)) {
        match self {
            Self::Literal(_)
            | Self::Constant(_)
            | Self::Decision(_)
            | Self::Quantity(_)
            | Self::ReverseMap(_)
            | Self::OwnKey => {}
            Self::Unary(_, operand) | Self::SumKeys(operand) => visit(operand),
            Self::Binary(_, lhs, rhs) => {
                visit(lhs);
                visit(rhs);
            }
            Self::If {
                condition,
                when_true,
                when_false,
            } => {
                visit(condition);
                visit(when_true);
                visit(when_false);
            }
            Self::Lookup { table, index } => {
                visit(table);
                visit(index);
            }
            Self::MatrixLookup { row, column, .. } => {
                visit(row);
                visit(column);
            }
            Self::Aggregate(_, selection) | Self::MultisetClass(selection) => {
                match &selection.values {
                    SelectedValues::Column(values) => visit(values),
                    SelectedValues::MatrixRow { row, .. } => visit(row),
                }
                visit(&selection.keys);
            }
            Self::PairwiseSum { keys, .. } => visit(keys),
            Self::SumBy { values, groups } => {
                visit(values);
                visit(groups);
            }
            Self::FirstMatch(conditions) => {
                for condition in conditions {
                    visit(&condition.input);
                }
            }
        }
    }
}
