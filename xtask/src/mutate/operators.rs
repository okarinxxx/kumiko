//! 評価器のソースから、変異の一覧を取り出す。式の位置だけを見て、元の文字列の範囲と書き換えを返す。

use std::collections::BTreeMap;
use std::ops::Range;

use proc_macro2::{LineColumn, TokenStream};
use quote::ToTokens;
use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};
use syn::{
    Attribute, BinOp, Expr, ExprBinary, ExprIf, ExprLit, ExprMethodCall, ExprRepeat, ExprUnary,
    GenericArgument, ImplItemFn, ItemFn, ItemImpl, ItemMod, ItemTrait, Lit, Meta, Pat, Stmt, Token,
    TraitItemFn, Type, UnOp,
};

const MAX_ORIGINAL_CHARS: usize = 80;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    /// 対象の範囲のうち `range` の文字列を `text` に替える。
    Replace { range: Range<usize>, text: String },
    /// 文を消す。
    Delete,
}

#[derive(Debug, Clone)]
pub struct Mutation {
    pub category: &'static str,
    /// 例: `<→<=`。分類の鍵の「演算子」になる。
    pub label: String,
    /// 囲む関数。例: `Solver::step`。
    pub function: String,
    /// 書き換える式 (または文) の、ソース上のバイトの範囲。
    pub target: Range<usize>,
    pub edit: Edit,
    /// 1 始まりの行と桁。
    pub line: usize,
    pub column: usize,
    /// 空白を 1 つにまとめた元の式。長ければ切る。分類の鍵になる。
    pub original: String,
    /// 空白を 1 つにまとめた変異した式。
    pub mutated: String,
    /// 同じ (関数, 演算子, 元の式) の中で何個目か。1 始まり。
    pub nth: usize,
}

impl Mutation {
    /// 変異した式の文字列。内側の変異は入れない。
    pub fn mutated_raw(&self, source: &str) -> String {
        match &self.edit {
            Edit::Delete => String::new(),
            Edit::Replace { range, text } => format!(
                "{}{}{}",
                &source[self.target.start..range.start],
                text,
                &source[range.end..self.target.end]
            ),
        }
    }
}

pub fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate(text: String, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text;
    }
    let mut cut: String = text.chars().take(max_chars).collect();
    cut.push('…');
    cut
}

struct LineIndex<'a> {
    source: &'a str,
    starts: Vec<usize>,
}

impl<'a> LineIndex<'a> {
    fn new(source: &'a str) -> Self {
        let mut starts = vec![0];
        starts.extend(source.match_indices('\n').map(|(i, _)| i + 1));
        Self { source, starts }
    }

    fn offset(&self, at: LineColumn) -> usize {
        let line_start = self.starts[at.line - 1];
        self.source[line_start..]
            .char_indices()
            .nth(at.column)
            .map_or(self.source.len(), |(i, _)| line_start + i)
    }

    /// 1 始まりの (行, 桁)。
    fn position(&self, offset: usize) -> (usize, usize) {
        let line = self.starts.partition_point(|&start| start <= offset);
        let column = 1 + self.source[self.starts[line - 1]..offset].chars().count();
        (line, column)
    }
}

/// 改行は `\n` に揃えたソースを渡す。
pub fn collect(source: &str) -> Result<Vec<Mutation>, String> {
    let file = syn::parse_file(source).map_err(|e| {
        let at = e.span().start();
        format!("{}:{}: {e}", at.line, at.column + 1)
    })?;
    let mut collector = Collector {
        source,
        index: LineIndex::new(source),
        scope: Vec::new(),
        found: Vec::new(),
    };
    collector.visit_file(&file);
    let mut found = collector.found;
    // 同じ位置では、演算子が並べた順を残す。
    found.sort_by_key(|m| (m.target.start, std::cmp::Reverse(m.target.end)));
    let mut counts: BTreeMap<(String, String, String), usize> = BTreeMap::new();
    for mutation in &mut found {
        let count = counts
            .entry((
                mutation.function.clone(),
                mutation.label.clone(),
                mutation.original.clone(),
            ))
            .or_default();
        *count += 1;
        mutation.nth = *count;
    }
    Ok(found)
}

struct Collector<'a> {
    source: &'a str,
    index: LineIndex<'a>,
    scope: Vec<String>,
    found: Vec<Mutation>,
}

impl Collector<'_> {
    fn range(&self, node: &impl ToTokens) -> Option<Range<usize>> {
        let (start, end) = stream_bounds(node.to_token_stream())?;
        Some(self.index.offset(start)..self.index.offset(end))
    }

    fn function(&self) -> String {
        if self.scope.is_empty() {
            "(関数の外)".to_string()
        } else {
            self.scope.join("::")
        }
    }

    fn add(&mut self, category: &'static str, label: String, target: Range<usize>, edit: Edit) {
        let (line, column) = self.index.position(target.start);
        let mut mutation = Mutation {
            category,
            label,
            function: self.function(),
            target: target.clone(),
            edit,
            line,
            column,
            original: truncate(collapse(&self.source[target]), MAX_ORIGINAL_CHARS),
            mutated: String::new(),
            nth: 0,
        };
        mutation.mutated = match mutation.edit {
            Edit::Delete => "(削除)".to_string(),
            Edit::Replace { .. } => collapse(&mutation.mutated_raw(self.source)),
        };
        self.found.push(mutation);
    }

    fn replace_operator(
        &mut self,
        category: &'static str,
        expr: &impl ToTokens,
        op: &impl ToTokens,
        from: &str,
        to: &str,
    ) {
        if let (Some(target), Some(range)) = (self.range(expr), self.range(op)) {
            let edit = Edit::Replace {
                range,
                text: to.to_string(),
            };
            self.add(category, format!("{from}→{to}"), target, edit);
        }
    }

    fn binary(&mut self, expr: &ExprBinary) {
        let (category, from, to): (&'static str, &str, &[&str]) = match expr.op {
            BinOp::Lt(_) => ("比較", "<", &["<=", ">="]),
            BinOp::Le(_) => ("比較", "<=", &["<", ">"]),
            BinOp::Gt(_) => ("比較", ">", &[">=", "<="]),
            BinOp::Ge(_) => ("比較", ">=", &[">", "<"]),
            BinOp::Eq(_) => ("比較", "==", &["!="]),
            BinOp::Ne(_) => ("比較", "!=", &["=="]),
            BinOp::Add(_) => ("算術", "+", &["-"]),
            BinOp::Sub(_) => ("算術", "-", &["+"]),
            BinOp::Mul(_) => ("算術", "*", &["/"]),
            BinOp::Div(_) => ("算術", "/", &["*"]),
            BinOp::AddAssign(_) => ("複合の代入", "+=", &["-="]),
            BinOp::SubAssign(_) => ("複合の代入", "-=", &["+="]),
            BinOp::MulAssign(_) => ("複合の代入", "*=", &["/="]),
            BinOp::DivAssign(_) => ("複合の代入", "/=", &["*="]),
            BinOp::And(_) => ("論理", "&&", &["||"]),
            BinOp::Or(_) => ("論理", "||", &["&&"]),
            _ => return,
        };
        // let を含む `&&` の連なりは、括弧で包めない。
        if category == "論理" && (has_let(&expr.left) || has_let(&expr.right)) {
            return;
        }
        for replacement in to {
            self.replace_operator(category, expr, &expr.op, from, replacement);
        }
    }

    fn unary(&mut self, expr: &ExprUnary) {
        let label = match expr.op {
            UnOp::Not(_) => "!x→x",
            UnOp::Neg(_) => "-x→x",
            _ => return,
        };
        if let (Some(target), Some(range)) = (self.range(expr), self.range(&expr.op)) {
            let edit = Edit::Replace {
                range,
                text: String::new(),
            };
            self.add("否定の除去", label.to_string(), target, edit);
        }
    }

    fn literal(&mut self, expr: &ExprLit) {
        let Some(target) = self.range(expr) else {
            return;
        };
        let new = match &expr.lit {
            Lit::Int(lit) => {
                let Ok(value) = lit.base10_parse::<u128>() else {
                    return;
                };
                let new = match value {
                    0 => 1,
                    1 => 0,
                    n => n - 1,
                };
                format!("{new}{}", lit.suffix())
            }
            Lit::Float(lit) => {
                let Ok(value) = lit.base10_parse::<f64>() else {
                    return;
                };
                let new = if value == 0.0 { "1.0" } else { "0.0" };
                format!("{new}{}", lit.suffix())
            }
            Lit::Bool(lit) => (!lit.value).to_string(),
            _ => return,
        };
        let label = format!("{}→{new}", &self.source[target.clone()]);
        let edit = Edit::Replace {
            range: target.clone(),
            text: new,
        };
        self.add("リテラル", label, target, edit);
    }

    fn condition(&mut self, expr: &ExprIf) {
        if has_let(&expr.cond) || matches!(*expr.cond, Expr::Lit(_)) {
            return;
        }
        let Some(target) = self.range(&expr.cond) else {
            return;
        };
        for value in ["true", "false"] {
            let edit = Edit::Replace {
                range: target.clone(),
                text: value.to_string(),
            };
            self.add("条件", format!("if c→if {value}"), target.clone(), edit);
        }
    }

    fn min_max(&mut self, expr: &ExprMethodCall) {
        let to = match expr.method.to_string().as_str() {
            "min" => "max",
            "max" => "min",
            _ => return,
        };
        if expr.args.len() != 1 {
            return;
        }
        if let (Some(target), Some(range)) = (self.range(expr), self.range(&expr.method)) {
            let edit = Edit::Replace {
                range,
                text: to.to_string(),
            };
            let label = format!("{}→{to}", expr.method);
            self.add("min・max", label, target, edit);
        }
    }

    fn delete_statement(&mut self, expr: &Expr, semi: &Token![;]) {
        let has_effect = match expr {
            Expr::MethodCall(_) | Expr::Call(_) => true,
            Expr::Binary(binary) => matches!(
                binary.op,
                BinOp::AddAssign(_)
                    | BinOp::SubAssign(_)
                    | BinOp::MulAssign(_)
                    | BinOp::DivAssign(_)
                    | BinOp::RemAssign(_)
                    | BinOp::BitXorAssign(_)
                    | BinOp::BitAndAssign(_)
                    | BinOp::BitOrAssign(_)
                    | BinOp::ShlAssign(_)
                    | BinOp::ShrAssign(_)
            ),
            _ => false,
        };
        if !has_effect {
            return;
        }
        if let (Some(first), Some(last)) = (self.range(expr), self.range(semi)) {
            self.add(
                "文の削除",
                "文の削除".to_string(),
                first.start..last.end,
                Edit::Delete,
            );
        }
    }

    /// `#[cfg(..)]` の付いた項目は、条件が合わないとビルドに入らず、変異が必ず生き残る。名前に条件を添える。
    fn scoped(&mut self, name: String, attrs: &[Attribute], walk: impl FnOnce(&mut Self)) {
        let conditions: String = attrs
            .iter()
            .filter(|attr| attr.path().is_ident("cfg"))
            .map(|attr| format!("[{}]", text_of(&attr.meta)))
            .collect();
        self.scope.push(format!("{name}{conditions}"));
        walk(self);
        self.scope.pop();
    }
}

fn stream_bounds(stream: TokenStream) -> Option<(LineColumn, LineColumn)> {
    let mut trees = stream.into_iter();
    let first = trees.next()?;
    let last = trees.last().unwrap_or_else(|| first.clone());
    Some((first.span().start(), last.span().end()))
}

/// `if a && let Some(x) = y` のような、let を含む `&&` の連なり。
fn has_let(expr: &Expr) -> bool {
    match expr {
        Expr::Let(_) => true,
        Expr::Binary(ExprBinary {
            left,
            op: BinOp::And(_),
            right,
            ..
        }) => has_let(left) || has_let(right),
        _ => false,
    }
}

fn is_test_cfg(meta: &Meta) -> bool {
    match meta {
        Meta::Path(path) => path.is_ident("test"),
        Meta::List(list) if list.path.is_ident("all") => list
            .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
            .is_ok_and(|args| args.iter().any(is_test_cfg)),
        _ => false,
    }
}

/// `#[test]` と `#[cfg(test)]` (`all(test, ..)` を含む)。変異を向けない。
fn is_test_only(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path().is_ident("test")
            || (attr.path().is_ident("cfg")
                && attr
                    .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                    .is_ok_and(|args| args.iter().any(is_test_cfg)))
    })
}

fn text_of(node: &impl ToTokens) -> String {
    node.to_token_stream().to_string().replace(' ', "")
}

impl<'ast> Visit<'ast> for Collector<'_> {
    fn visit_expr(&mut self, expr: &'ast Expr) {
        match expr {
            Expr::Binary(binary) => self.binary(binary),
            Expr::Unary(unary) => self.unary(unary),
            Expr::Lit(lit) => self.literal(lit),
            Expr::If(expr_if) => self.condition(expr_if),
            Expr::MethodCall(call) => self.min_max(call),
            _ => {}
        }
        visit::visit_expr(self, expr);
    }

    fn visit_stmt(&mut self, stmt: &'ast Stmt) {
        if let Stmt::Expr(expr, Some(semi)) = stmt {
            self.delete_statement(expr, semi);
        }
        visit::visit_stmt(self, stmt);
    }

    fn visit_item_fn(&mut self, item: &'ast ItemFn) {
        if is_test_only(&item.attrs) || item.sig.constness.is_some() {
            return;
        }
        self.scoped(item.sig.ident.to_string(), &item.attrs, |this| {
            this.visit_block(&item.block);
        });
    }

    fn visit_impl_item_fn(&mut self, item: &'ast ImplItemFn) {
        if is_test_only(&item.attrs) || item.sig.constness.is_some() {
            return;
        }
        self.scoped(item.sig.ident.to_string(), &item.attrs, |this| {
            this.visit_block(&item.block);
        });
    }

    fn visit_trait_item_fn(&mut self, item: &'ast TraitItemFn) {
        let Some(block) = &item.default else {
            return;
        };
        if is_test_only(&item.attrs) || item.sig.constness.is_some() {
            return;
        }
        self.scoped(item.sig.ident.to_string(), &item.attrs, |this| {
            this.visit_block(block);
        });
    }

    fn visit_item_impl(&mut self, item: &'ast ItemImpl) {
        if is_test_only(&item.attrs) {
            return;
        }
        let self_ty = text_of(&item.self_ty);
        let name = match &item.trait_ {
            Some((path, _)) => format!("<{self_ty} as {}>", text_of(path)),
            None => self_ty,
        };
        self.scoped(name, &item.attrs, |this| {
            for impl_item in &item.items {
                this.visit_impl_item(impl_item);
            }
        });
    }

    fn visit_item_trait(&mut self, item: &'ast ItemTrait) {
        if is_test_only(&item.attrs) {
            return;
        }
        self.scoped(item.ident.to_string(), &item.attrs, |this| {
            for trait_item in &item.items {
                this.visit_trait_item(trait_item);
            }
        });
    }

    fn visit_item_mod(&mut self, item: &'ast ItemMod) {
        if is_test_only(&item.attrs) {
            return;
        }
        let Some((_, items)) = &item.content else {
            return;
        };
        self.scoped(item.ident.to_string(), &item.attrs, |this| {
            for inner in items {
                this.visit_item(inner);
            }
        });
    }

    fn visit_expr_repeat(&mut self, expr: &'ast ExprRepeat) {
        self.visit_expr(&expr.expr);
    }

    // 型・パターン・属性・const と static・列挙型・const のブロックとジェネリクス引数は触らない。
    // マクロの中は、構文木に入っていないので触らない。
    fn visit_item_const(&mut self, _: &'ast syn::ItemConst) {}
    fn visit_item_static(&mut self, _: &'ast syn::ItemStatic) {}
    fn visit_impl_item_const(&mut self, _: &'ast syn::ImplItemConst) {}
    fn visit_trait_item_const(&mut self, _: &'ast syn::TraitItemConst) {}
    fn visit_item_enum(&mut self, _: &'ast syn::ItemEnum) {}
    fn visit_expr_const(&mut self, _: &'ast syn::ExprConst) {}
    fn visit_type(&mut self, _: &'ast Type) {}
    fn visit_pat(&mut self, _: &'ast Pat) {}
    fn visit_attribute(&mut self, _: &'ast Attribute) {}
    fn visit_generic_argument(&mut self, _: &'ast GenericArgument) {}
}
