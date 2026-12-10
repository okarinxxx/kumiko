//! モデル定義のログ。確定した仕様の宣言を、節の順に 1 行ずつ出す。

use std::collections::BTreeSet;

use super::describe::{Descriptions, UnknownDescriptions};
use super::notation::Notation;
use super::render::{Prec, Renderer};
use super::show::{
    bool_text, domain_name, name_text, plain_text, real_text, space_name, type_text,
};
use crate::spec::vocabulary::{Atom, BaseType, DomainType, PlainType, ValueType};
use crate::spec::{ConstantData, ConstantDecl, Name, Spec};

const DESCRIPTION_LABEL: &str = "    説明 (書き手の文。機械は確かめていない): ";
const NO_NAME: &str = "「宣言なし」";

/// モデル定義のログを出す。同じ仕様と説明からは、同じバイト列が出る。
///
/// 節の順は、数の要約・キー空間・定数・決定変数・量・制約・目的・手・記法。
/// 式は宣言から機械が導いて描く。説明の行は、説明のある宣言の行の直後に 1 行だけ足す。
/// 説明の行を全て除くと、説明なしで出したログと一致する。
///
/// # Errors
///
/// 説明の名前が仕様のどの宣言にも無ければ [`UnknownDescriptions`] (名前を全て挙げる)。
pub fn model_log(spec: &Spec, descriptions: &Descriptions) -> Result<String, UnknownDescriptions> {
    let declared = declared_names(spec);
    let unknown: Vec<Name> = descriptions
        .names()
        .filter(|name| !declared.contains(name))
        .cloned()
        .collect();
    if !unknown.is_empty() {
        return Err(UnknownDescriptions { names: unknown });
    }
    let mut writer = Writer {
        spec,
        descriptions,
        renderer: Renderer::new(spec),
        out: String::new(),
    };
    writer.write_all();
    Ok(writer.finish())
}

fn declared_names(spec: &Spec) -> BTreeSet<&Name> {
    let mut names = BTreeSet::new();
    names.extend(spec.key_spaces().iter().map(|decl| &decl.name));
    names.extend(spec.constants().iter().map(|decl| &decl.name));
    names.extend(spec.decisions().iter().map(|decl| &decl.name));
    names.extend(spec.quantities().iter().map(|decl| &decl.name));
    names.extend(spec.constraints().iter().map(|decl| &decl.name));
    names.extend(spec.objective_terms().iter().map(|decl| &decl.name));
    names.extend(spec.moves().iter().map(|decl| &decl.name));
    names
}

struct Writer<'a> {
    spec: &'a Spec,
    descriptions: &'a Descriptions,
    renderer: Renderer<'a>,
    out: String,
}

impl Writer<'_> {
    fn text(&mut self, line: &str) {
        self.out.push_str(line);
        self.out.push('\n');
    }

    /// 宣言の行を出して、説明があれば、その直後に説明の行を出す。
    fn declaration(&mut self, name: &Name, line: &str) {
        self.text(line);
        if let Some(description) = self.descriptions.get(name) {
            self.out.push_str(DESCRIPTION_LABEL);
            self.out.push_str(description);
            self.out.push('\n');
        }
    }

    fn section(&mut self, title: &str) {
        self.out.push('\n');
        self.text(&format!("== {title} =="));
    }

    fn write_all(&mut self) {
        self.summary();
        self.key_spaces();
        self.constants();
        self.decisions();
        self.quantities();
        self.constraints();
        self.objective();
        self.moves();
        self.notations();
    }

    fn finish(self) -> String {
        self.out
    }

    fn summary(&mut self) {
        let spec = self.spec;
        self.text("モデル定義のログ");
        self.text(&format!(
            "キー空間 {} 個、定数 {} 個、決定変数 {} 個、量 {} 個、制約 {} 本、目的の項 {} 個、手 {} 種類",
            spec.key_spaces().len(),
            spec.constants().len(),
            spec.decisions().len(),
            spec.quantities().len(),
            spec.constraints().len(),
            spec.objective_terms().len(),
            spec.moves().len(),
        ));
    }

    fn key_spaces(&mut self) {
        self.section("キー空間");
        for decl in self.spec.key_spaces() {
            let line = format!("{}: {} 個", name_text(decl.name.as_str()), decl.size);
            self.declaration(&decl.name, &line);
        }
    }

    fn constants(&mut self) {
        self.section("定数");
        for decl in self.spec.constants() {
            let line = constant_line(self.spec, decl);
            self.declaration(&decl.name, &line);
        }
    }

    fn decisions(&mut self) {
        self.section("決定変数");
        for decl in self.spec.decisions() {
            let blocks = space_name(self.spec, decl.blocks);
            let elements = space_name(self.spec, decl.elements);
            let line = format!(
                "{}[{blocks}]: {elements} の集合 ({elements} を {blocks} へ分割する)",
                name_text(decl.name.as_str())
            );
            self.declaration(&decl.name, &line);
        }
    }

    /// `名前[束縛]` か、スカラーなら `名前`。
    fn head(&self, name: &Name, domain: DomainType) -> String {
        let name = name_text(name.as_str());
        match domain_name(self.spec, domain) {
            Some(space) => format!("{name}[{space}]"),
            None => name,
        }
    }

    fn quantities(&mut self) {
        self.section("量");
        for decl in self.spec.quantities() {
            let body = self.renderer.render_declared(&decl.expr);
            let line = format!(
                "{}: {} = {}",
                self.head(&decl.name, decl.expr.domain),
                type_text(self.spec, decl.expr.value),
                body.text
            );
            self.declaration(&decl.name, &line);
        }
    }

    fn constraints(&mut self) {
        self.section("制約 (全てのキーで真であることを求める)");
        for decl in self.spec.constraints() {
            let body = self.renderer.render_declared(&decl.holds);
            let line = format!(
                "{}: {}",
                self.head(&decl.name, decl.holds.domain),
                body.text
            );
            self.declaration(&decl.name, &line);
        }
    }

    fn objective(&mut self) {
        self.section("目的");
        self.text("目的関数値 = 項の「重み × 値」を、下の順に 0.0 から足したもの (最小化)");
        for decl in self.spec.objective_terms() {
            let body = self.renderer.render_declared(&decl.value);
            let weight = real_text(decl.weight);
            let weight = if weight.starts_with('-') {
                format!("({weight})")
            } else {
                weight
            };
            let value = if body.prec <= Prec::Multiplicative {
                format!("({})", body.text)
            } else {
                body.text
            };
            let line = format!("{} = {weight} × {value}", name_text(decl.name.as_str()));
            self.declaration(&decl.name, &line);
        }
    }

    fn moves(&mut self) {
        self.section("手");
        for decl in self.spec.moves() {
            let writes: Vec<String> = decl
                .writes
                .iter()
                .map(|write| {
                    let found = self.spec.decisions().get(write.decision.index());
                    let name = found.map_or_else(
                        || NO_NAME.to_owned(),
                        |decision| name_text(decision.name.as_str()),
                    );
                    let elements = found.map_or_else(
                        || NO_NAME.to_owned(),
                        |decision| space_name(self.spec, decision.elements),
                    );
                    let movable = match write.movable {
                        None => format!("全ての {elements}"),
                        Some(quantity) => {
                            let quantity =
                                self.spec.quantities().get(quantity.index()).map_or_else(
                                    || NO_NAME.to_owned(),
                                    |decl| name_text(decl.name.as_str()),
                                );
                            format!("{quantity}[{elements}] が真の {elements}")
                        }
                    };
                    format!("{name} (動かせる要素: {movable})")
                })
                .collect();
            let line = format!(
                "{}: 書く決定変数 {}",
                name_text(decl.name.as_str()),
                writes.join("、")
            );
            self.declaration(&decl.name, &line);
        }
    }

    fn notations(&mut self) {
        let renderer = std::mem::replace(&mut self.renderer, Renderer::new(self.spec));
        let used: BTreeSet<Notation> = renderer.into_notations();
        self.section("記法");
        for notation in used {
            self.text(notation.legend());
        }
    }
}

fn constant_line(spec: &Spec, decl: &ConstantDecl) -> String {
    let name = name_text(decl.name.as_str());
    let rows = space_name(spec, decl.rows);
    match &decl.data {
        ConstantData::Table { cell, cells } => format!(
            "{name}[{rows}]: {}、{} 個、{}",
            plain_text(spec, *cell),
            cells.len(),
            table_summary(*cell, cells)
        ),
        ConstantData::SetTable {
            element,
            optional,
            cells,
        } => {
            let mark = if *optional { "?" } else { "" };
            format!(
                "{name}[{rows}]: {}{mark}、{} 個、{}",
                type_text(spec, ValueType::Set(*element)),
                cells.len(),
                set_summary(cells)
            )
        }
        ConstantData::Matrix {
            columns,
            cell,
            cells,
        } => format!(
            "{name}[{rows}][{}]: {}、{} 個、{}",
            space_name(spec, *columns),
            plain_text(spec, *cell),
            cells.len(),
            table_summary(*cell, cells)
        ),
    }
}

fn as_int(atom: Atom) -> Option<i64> {
    match atom {
        Atom::Int(value) => Some(value),
        Atom::Real(_) | Atom::Bool(_) | Atom::Key(_) => None,
    }
}

fn as_real(atom: Atom) -> Option<f64> {
    match atom {
        Atom::Real(value) => Some(value),
        Atom::Int(_) | Atom::Bool(_) | Atom::Key(_) => None,
    }
}

fn as_bool(atom: Atom) -> Option<bool> {
    match atom {
        Atom::Bool(value) => Some(value),
        Atom::Int(_) | Atom::Real(_) | Atom::Key(_) => None,
    }
}

fn as_key(atom: Atom) -> Option<usize> {
    match atom {
        Atom::Key(value) => Some(value),
        Atom::Int(_) | Atom::Real(_) | Atom::Bool(_) => None,
    }
}

/// 最小と最大。全て同じなら `全て a`。値が無ければ `None`。
fn range_text<T: Copy + PartialOrd>(values: &[T], show: impl Fn(T) -> String) -> Option<String> {
    let first = *values.first()?;
    let (mut min, mut max) = (first, first);
    for &value in values {
        if value < min {
            min = value;
        }
        if value > max {
            max = value;
        }
    }
    Some(if min == max {
        format!("全て {}", show(min))
    } else {
        format!("最小 {}、最大 {}", show(min), show(max))
    })
}

fn summary_text(body: Option<String>, absent: usize) -> String {
    let mut parts: Vec<String> = body.into_iter().collect();
    if absent > 0 {
        parts.push(format!("値無し {absent} 個"));
    }
    if parts.is_empty() {
        "セル無し".to_owned()
    } else {
        parts.join("、")
    }
}

fn table_summary(cell: PlainType, cells: &[Option<Atom>]) -> String {
    let absent = cells.iter().filter(|cell| cell.is_none()).count();
    let present: Vec<Atom> = cells.iter().flatten().copied().collect();
    let body = match cell.base {
        BaseType::Int => {
            let values: Vec<i64> = present.iter().filter_map(|&atom| as_int(atom)).collect();
            range_text(&values, |value| value.to_string())
        }
        BaseType::Real => {
            let values: Vec<f64> = present.iter().filter_map(|&atom| as_real(atom)).collect();
            range_text(&values, real_text)
        }
        BaseType::Bool => {
            let flags: Vec<bool> = present.iter().filter_map(|&atom| as_bool(atom)).collect();
            let yes = flags.iter().filter(|&&flag| flag).count();
            (!flags.is_empty()).then(|| {
                format!(
                    "{} {yes} 個、{} {} 個",
                    bool_text(true),
                    bool_text(false),
                    flags.len() - yes
                )
            })
        }
        BaseType::Key(_) => {
            let kinds: BTreeSet<usize> = present.iter().filter_map(|&atom| as_key(atom)).collect();
            (!kinds.is_empty()).then(|| format!("{} 種類", kinds.len()))
        }
    };
    summary_text(body, absent)
}

fn set_summary(cells: &[Option<Vec<usize>>]) -> String {
    let absent = cells.iter().filter(|cell| cell.is_none()).count();
    let sizes: Vec<usize> = cells.iter().flatten().map(Vec::len).collect();
    let body = range_text(&sizes, |size| size.to_string()).map(|text| format!("要素数 {text}"));
    summary_text(body, absent)
}
