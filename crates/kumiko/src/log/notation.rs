//! 式の記法。ログの末尾の「記法」の節は、使った記法だけをここの順で出す。

/// 式の描き方の記法 1 つ。変種の順が、「記法」の節の順である。
///
/// 語彙を足したときは、描き方と一緒に記法を足す。説明の無い記法は `legend` の `match` が許さない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Notation {
    Index,
    KeyLiteral,
    Negate,
    Not,
    Arithmetic,
    Compare,
    And,
    Or,
    Max2,
    Min2,
    ValueOr,
    If,
    ToReal,
    ToInt,
    Ceil,
    Floor,
    Sqrt,
    HasValue,
    Size,
    First,
    Sum,
    MaxOver,
    MinOver,
    ArgMax,
    ArgMin,
    CountIf,
    AnyOf,
    CountDistinct,
    AllEqual,
    Distinct,
    Union,
    PairwiseSum,
    ReverseMap,
    SumBy,
    SumKeys,
    FirstMatch,
    Member,
    OwnKey,
    MultisetClass,
}

impl Notation {
    /// 記法の 1 行の説明。「記法: 意味」の形で書く。
    pub(crate) fn legend(self) -> &'static str {
        match self {
            Self::Index => {
                "名前[添字]: 名前の宣言の、添字のキーでの値。添字は式でもよい (表引き)。添字が値無しなら値無し。2 次元の表は 名前[行][列]"
            }
            Self::KeyLiteral => {
                "キー空間#n: そのキー空間の n 番目のキー (0 から数える)。集合は {キー, キー}"
            }
            Self::Negate => "−x: 符号を反転する。直後の項 1 つだけに掛かる。値無しなら値無し",
            Self::Not => "¬x: 真偽を反転する。直後の項 1 つだけに掛かる。値無しなら値無し",
            Self::Arithmetic => {
                "a + b、a − b、a × b、a ÷ b: 四則。どちらかが値無しなら値無し。整数の ÷ は 0 の方向へ切り捨てる。括弧が無ければ × ÷ を先に、同じ強さは左から計算する"
            }
            Self::Compare => {
                "a = b、a ≠ b、a < b、a ≤ b、a > b、a ≥ b: 比べて真偽を返す。両辺の四則を先に計算する。どちらかが値無しなら値無し"
            }
            Self::And => {
                "a ∧ b: かつ。比べより後に、∨ より先に計算する。a が偽なら b は評価しない。値無しは、結果が決まらないときだけ残る"
            }
            Self::Or => {
                "a ∨ b: または。∧ より後に計算する。a が真なら b は評価しない。値無しは、結果が決まらないときだけ残る"
            }
            Self::Max2 => "max(a, b): 大きい方。同じなら a。どちらかが値無しなら値無し",
            Self::Min2 => "min(a, b): 小さい方。同じなら a。どちらかが値無しなら値無し",
            Self::ValueOr => "無ければ(a, b): a が値無しなら b、そうでなければ a",
            Self::If => "(c ならば a、他は b): c が真なら a、偽なら b。採らない側は評価しない",
            Self::ToReal => "実数(x): 整数を実数にする。値無しなら値無し",
            Self::ToInt => "整数(x): 実数を 0 の方向へ切り捨てて整数にする。値無しなら値無し",
            Self::Ceil => "⌈x⌉: 切り上げ。値無しなら値無し",
            Self::Floor => "⌊x⌋: 切り捨て (負の無限大の方向)。値無しなら値無し",
            Self::Sqrt => {
                "√x: 平方根。直後の項 1 つだけに掛かる。値無しなら値無し。x が負なら評価の誤り"
            }
            Self::HasValue => "有値(x): x が値無しでなければ真",
            Self::Size => "|S|: 集合 S の要素数",
            Self::First => "先頭(S): 集合 S の最小の要素。空なら値無し",
            Self::Sum => "Σ{ 値 : j ∈ 集合 }: 集合の各要素 j での値の和。空なら 0。値無しは飛ばす",
            Self::MaxOver => {
                "max{ 値 : j ∈ 集合 }: 集合の各要素 j での値の最大。値無しは飛ばす。残りが無ければ値無し"
            }
            Self::MinOver => {
                "min{ 値 : j ∈ 集合 }: 集合の各要素 j での値の最小。値無しは飛ばす。残りが無ければ値無し"
            }
            Self::ArgMax => {
                "argmax{ 値 : j ∈ 集合 }: 値が最大の要素 j。同じなら小さいキー。値無しは飛ばす。残りが無ければ値無し"
            }
            Self::ArgMin => {
                "argmin{ 値 : j ∈ 集合 }: 値が最小の要素 j。同じなら小さいキー。値無しは飛ばす。残りが無ければ値無し"
            }
            Self::CountIf => {
                "個数{ j ∈ 集合 : 条件 }: 条件が真の要素 j の数。条件が値無しの要素は数えない"
            }
            Self::AnyOf => {
                "ある{ j ∈ 集合 : 条件 }: 条件が真の要素 j が 1 つでもあれば真、無ければ偽。条件が値無しの要素は真に数えない"
            }
            Self::CountDistinct => {
                "種類数{ 値 : j ∈ 集合 }: 各要素 j での値の、相異なるものの数。値無しは飛ばす"
            }
            Self::AllEqual => {
                "全て等しい{ 値 : j ∈ 集合 }: 各要素 j での値が全て等しければ真。空と、全てが値無しのときも真"
            }
            Self::Distinct => {
                "{ 値 : j ∈ 集合 }: 各要素 j での値 (キー) の、重複を除いた集合。値無しは飛ばす"
            }
            Self::Union => "⋃{ 値 : j ∈ 集合 }: 各要素 j での値 (集合) の和集合。値無しは飛ばす",
            Self::PairwiseSum => {
                "Σ{ 行列[i][j] : i < j、i, j ∈ 集合 }: 集合の 2 要素 i < j の組ごとの行列の値の和。値無しのセルは飛ばす"
            }
            Self::ReverseMap => "含むブロック(決定変数, 要素): 決定変数で、要素が属するブロック",
            Self::SumBy => {
                "Σ{ 値[r] : r ∈ 全 R、群[r] = g }: キー空間 R の全てのキー r のうち、群[r] が g のものでの値の和。値無しは飛ばす"
            }
            Self::SumKeys => {
                "Σ{ 値[r] : r ∈ 全 R }: キー空間 R の全てのキー r での値の和。値無しは飛ばす"
            }
            Self::FirstMatch => {
                "最初{ r ∈ 全 R : 条件、… }: キー空間 R のキー r のうち、全ての条件に合う最初のもの。無ければ値無し。表のセルが値無しならその条件に合い、入力が値無しでセルが有れば合わない"
            }
            Self::Member => "入力 ∈ 列[r]: 入力が、集合のセル 列[r] の要素のどれかと等しい",
            Self::OwnKey => {
                "添字の外にある、キー空間の名前だけの項 (′ が付くこともある): その名前の変数が、いま指しているキーそのもの"
            }
            Self::MultisetClass => {
                "最小{ g′ ∈ 全 G : 多重集合{ 値 : j ∈ 集合[g′] } = 多重集合{ 値 : j ∈ 集合[g] } }: 選んだ値の多重集合が g のものと等しいキー g′ のうち、最小のもの。g 自身が合うので、値無しにはならない。多重集合は、各要素 j での値を重複を除かずに集めたもので、値無しも 1 つの値に数える。同じ値が同じ個数ずつあるとき等しい"
            }
        }
    }
}
