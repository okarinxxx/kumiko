//! 名前・型・値の文字の出し方。ログと報告が同じ出し方を使う。

use crate::spec::Spec;
use crate::spec::evaluate::value::Val;
use crate::spec::vocabulary::{
    BaseType, ConstantId, DecisionId, DomainType, KeyType, PlainType, QuantityId, ValueType,
};

/// 宣言の無いキー空間を指す文字。確定した仕様では出ない。
pub(super) const UNDECLARED: &str = "「宣言なし」";

/// 集合の値を出すときの、並べる要素の上限。超えた分は個数にする。
const SET_SHOWN: usize = 16;

/// 宣言の名前の出し方。英数字と `_` だけで、数字で始まらず、真偽の字でもなければ裸で出す。
///
/// そうでなければ `「…」` で囲む。数や真偽のリテラルと同じ字の名前を、リテラルと読み違えないためである。
/// 制御文字と行の区切りは `\u{…}` にして、名前が行を割らないようにする。
pub(super) fn name_text(name: &str) -> String {
    let bare = name.chars().all(|c| c.is_alphanumeric() || c == '_')
        && !name.starts_with(char::is_numeric)
        && !matches!(name, "真" | "偽");
    if bare {
        return name.to_owned();
    }
    let mut text = String::from("「");
    for c in name.chars() {
        if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') {
            text.extend(c.escape_unicode());
        } else {
            text.push(c);
        }
    }
    text.push('」');
    text
}

/// 宣言の名前。位置が仕様に無ければ [`UNDECLARED`]。
pub(super) fn constant_name(spec: &Spec, id: ConstantId) -> String {
    spec.constants().get(id.index()).map_or_else(
        || UNDECLARED.to_owned(),
        |decl| name_text(decl.name.as_str()),
    )
}

pub(super) fn decision_name(spec: &Spec, id: DecisionId) -> String {
    spec.decisions().get(id.index()).map_or_else(
        || UNDECLARED.to_owned(),
        |decl| name_text(decl.name.as_str()),
    )
}

pub(super) fn quantity_name(spec: &Spec, id: QuantityId) -> String {
    spec.quantities().get(id.index()).map_or_else(
        || UNDECLARED.to_owned(),
        |decl| name_text(decl.name.as_str()),
    )
}

pub(super) fn space_name(spec: &Spec, key: KeyType) -> String {
    spec.key_space(key).map_or_else(
        || UNDECLARED.to_owned(),
        |space| name_text(space.name.as_str()),
    )
}

/// 定義域の添字に使う、キー空間の名前。スカラーは添字が無い。
pub(super) fn domain_name(spec: &Spec, domain: DomainType) -> Option<String> {
    match domain {
        DomainType::Scalar => None,
        DomainType::Keys(key) => Some(space_name(spec, key)),
    }
}

/// キーを `キー空間の名前#位置` で出す。キー空間が分からなければ位置だけ。
pub(super) fn key_text(spec: &Spec, key: Option<KeyType>, index: usize) -> String {
    match key {
        Some(key) => format!("{}#{index}", space_name(spec, key)),
        None => format!("#{index}"),
    }
}

fn base_text(spec: &Spec, base: BaseType) -> String {
    match base {
        BaseType::Int => "整数".to_owned(),
        BaseType::Real => "実数".to_owned(),
        BaseType::Bool => "真偽".to_owned(),
        BaseType::Key(key) => space_name(spec, key),
    }
}

pub(super) fn plain_text(spec: &Spec, plain: PlainType) -> String {
    let mark = if plain.optional { "?" } else { "" };
    format!("{}{mark}", base_text(spec, plain.base))
}

pub(super) fn type_text(spec: &Spec, value: ValueType) -> String {
    match value {
        ValueType::Plain(plain) => plain_text(spec, plain),
        ValueType::Set(key) => format!("{} の集合", space_name(spec, key)),
    }
}

pub(super) fn real_text(value: f64) -> String {
    format!("{value:?}")
}

pub(super) fn bool_text(value: bool) -> &'static str {
    if value { "真" } else { "偽" }
}

/// 値を、型が決めるキー空間の名前つきで出す。
pub(super) fn value_text(spec: &Spec, value: &Val, ty: ValueType) -> String {
    match value {
        Val::Absent => "値無し".to_owned(),
        Val::Int(value) => value.to_string(),
        Val::Real(value) => real_text(*value),
        Val::Bool(value) => bool_text(*value).to_owned(),
        Val::Key(index) => key_text(spec, ty.key_type(), *index),
        Val::Set(members) => {
            let shown: Vec<String> = members
                .iter()
                .take(SET_SHOWN)
                .map(|&member| key_text(spec, ty.key_type(), member))
                .collect();
            let rest = members.len().saturating_sub(SET_SHOWN);
            if rest == 0 {
                format!("{{{}}}", shown.join(", "))
            } else {
                format!("{{{}, …ほか {rest} 個}}", shown.join(", "))
            }
        }
    }
}
