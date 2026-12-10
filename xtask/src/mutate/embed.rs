//! 変異を 1 つのソースに埋める。式を `(if 有効(番号) { 変異した式 } else { 元の式 })` に書き換える。

use std::fmt::Write as _;
use std::ops::Range;

use super::operators::{Edit, Mutation};

/// 書き換えたクレートの根に足すモジュールの名前。
pub const MODULE: &str = "__kumiko_mutant";

/// 環境変数 `KUMIKO_MUTANT` を実行時に 1 回だけ読む。安全な Rust だけで書く。
pub const MODULE_SOURCE: &str = "
#[doc(hidden)]
#[allow(dead_code)]
pub mod __kumiko_mutant {
    use std::sync::OnceLock;

    static ACTIVE: OnceLock<u32> = OnceLock::new();

    #[inline(always)]
    pub fn on(id: u32) -> bool {
        *ACTIVE.get_or_init(|| {
            std::env::var(\"KUMIKO_MUTANT\")
                .ok()
                .and_then(|value| value.trim().parse().ok())
                .unwrap_or(0)
        }) == id
    }
}
";

/// 変異の番号ごとの、`if 有効(番号) { 変異した式 }` の部分の範囲。
pub type Regions = Vec<(u32, Range<usize>)>;

pub struct Embedded {
    pub text: String,
    pub regions: Regions,
}

struct Node<'a> {
    range: Range<usize>,
    items: Vec<(u32, &'a Mutation)>,
    children: Vec<Node<'a>>,
}

/// 範囲が同じ変異は 1 つの節にまとめ、範囲が入れ子の変異は子の節にする。
fn nest<'a>(mut items: Vec<(u32, &'a Mutation)>) -> Vec<Node<'a>> {
    items.sort_by_key(|(id, m)| (m.target.start, std::cmp::Reverse(m.target.end), *id));
    let mut roots: Vec<Node<'a>> = Vec::new();
    // 開いている節の道筋 (根からの添字)。
    let mut path: Vec<usize> = Vec::new();
    for (id, mutation) in items {
        let range = mutation.target.clone();
        loop {
            let open = node_at(&mut roots, &path).map(|node| node.range.clone());
            match open {
                Some(open) if range.start >= open.end => {
                    path.pop();
                }
                Some(open) if range.end > open.end => return roots, // 交わる。起きない。
                _ => break,
            }
        }
        let siblings = match path.as_slice() {
            [] => &mut roots,
            _ => &mut node_at(&mut roots, &path).expect("道筋は有効").children,
        };
        if let Some(last) = siblings.last_mut()
            && last.range == range
        {
            last.items.push((id, mutation));
            continue;
        }
        siblings.push(Node {
            range,
            items: vec![(id, mutation)],
            children: Vec::new(),
        });
        let index = siblings.len() - 1;
        path.push(index);
    }
    roots
}

fn node_at<'a, 'b>(roots: &'b mut [Node<'a>], path: &[usize]) -> Option<&'b mut Node<'a>> {
    let (first, rest) = path.split_first()?;
    let mut node = roots.get_mut(*first)?;
    for index in rest {
        node = node.children.get_mut(*index)?;
    }
    Some(node)
}

fn emit_range(
    source: &str,
    range: Range<usize>,
    nodes: &[Node<'_>],
    out: &mut String,
    regions: &mut Regions,
) {
    let mut position = range.start;
    for node in nodes {
        out.push_str(&source[position..node.range.start]);
        emit_node(source, node, out, regions);
        position = node.range.end;
    }
    out.push_str(&source[position..range.end]);
}

fn emit_node(source: &str, node: &Node<'_>, out: &mut String, regions: &mut Regions) {
    let is_statement = node
        .items
        .iter()
        .any(|(_, m)| matches!(m.edit, Edit::Delete));
    if !is_statement {
        out.push('(');
    }
    for (id, mutation) in &node.items {
        let start = out.len();
        let _ = write!(out, "if crate::{MODULE}::on({id}) {{ ");
        out.push_str(&mutation.mutated_raw(source));
        out.push_str(" }");
        regions.push((*id, start..out.len()));
        out.push_str(" else ");
    }
    out.push_str("{ ");
    emit_range(source, node.range.clone(), &node.children, out, regions);
    out.push_str(" }");
    if !is_statement {
        out.push(')');
    }
}

pub fn embed(source: &str, mutations: Vec<(u32, &Mutation)>) -> Embedded {
    let nodes = nest(mutations);
    let mut text = String::with_capacity(source.len() * 2);
    let mut regions = Vec::new();
    emit_range(source, 0..source.len(), &nodes, &mut text, &mut regions);
    Embedded { text, regions }
}

/// 差し込んだ範囲のうち、`span` を含む最も小さいものの番号。
pub fn mutant_at(regions: &[(u32, Range<usize>)], span: &Range<usize>) -> Option<u32> {
    regions
        .iter()
        .filter(|(_, region)| region.start <= span.start && span.end <= region.end)
        .min_by_key(|(_, region)| region.len())
        .map(|(id, _)| *id)
}
