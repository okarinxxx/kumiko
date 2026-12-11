//! 評価器のソースから、変異の一覧を取り出す。式の位置だけを見て、元の文字列の範囲と書き換えを返す。

use std::collections::BTreeMap;
use std::ops::Range;

use proc_macro2::{LineColumn, TokenStream};
use quote::ToTokens;
use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};
use syn::{
    Arm, Attribute, BinOp, Block, Expr, ExprBinary, ExprIf, ExprLit, ExprMethodCall, ExprRepeat,
    ExprUnary, GenericArgument, ImplItemFn, ItemFn, ItemImpl, ItemMod, ItemTrait, Lit, Macro, Meta,
    Pat, Stmt, Token, TraitItemFn, Type, UnOp,
};

const MAX_ORIGINAL_CHARS: usize = 80;
const MAX_CONTEXT_CHARS: usize = 100;
/// 表示で、書き換えた所の前後に残す字数。
const WINDOW_CHARS: usize = 40;
/// 表示で、書き換えた所そのものを切る字数。
const MAX_PIECE_CHARS: usize = 60;
/// 文脈の中で、ブロックの中身の代わりに置く字。
const ELIDED_BLOCK: &str = "{…}";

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
    /// 書き換えた所 (`Edit::Replace` の範囲の先頭。文の削除なら文の先頭) の、1 始まりの行と桁。
    pub line: usize,
    pub column: usize,
    /// 空白を 1 つにまとめた元の式。長ければ切る。
    pub original: String,
    /// 空白を 1 つにまとめた変異した式。
    pub mutated: String,
    /// 囲む文 (か `match` の腕) の、ソース上のバイトの範囲。
    pub context_range: Range<usize>,
    /// 囲む文の、空白を 1 つにまとめ、中括弧の中身を `{…}` に替えた形。長ければ切る。
    /// 分類の鍵の「元の式」になる。`1` や `i < n` のような短い式でも、鍵が別の変異へ移らないようにする。
    pub context: String,
    /// 表示用。囲む文のうち、書き換えた所の前後だけを切り出した、元の形と変異した形。
    /// 長い式でも、変えた所が切られて見えないことが無い。
    pub shown_from: String,
    pub shown_to: String,
    /// 同じ (関数, 演算子, 文脈つきの元の式) の中で何個目か。1 始まり。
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

/// 変異を向けなかった範囲の数。検出率は、向けた範囲の内の変異だけの割合なので、人が読めるように数える。
/// 数えるのは、向けなかった範囲のうち一番外側のものだけ (その中の範囲は数えない)。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Skipped {
    /// `const fn` の本体。
    pub const_fns: usize,
    /// マクロの呼び出しの引数。構文木に入っていないので触らない。
    pub macros: usize,
    /// `const`・`static` の式 (関連定数と `const { }` のブロックを含む)。
    pub consts: usize,
    /// `#[test]` と `#[cfg(test)]` の付いた項目。
    pub test_only: usize,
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
pub fn collect(source: &str) -> Result<(Vec<Mutation>, Skipped), String> {
    let file = syn::parse_file(source).map_err(|e| {
        let at = e.span().start();
        format!("{}:{}: {e}", at.line, at.column + 1)
    })?;
    let mut collector = Collector {
        source,
        index: LineIndex::new(source),
        scope: Vec::new(),
        contexts: Vec::new(),
        blocks: Vec::new(),
        skipped: Skipped::default(),
        found: Vec::new(),
    };
    collector.visit_file(&file);
    let skipped = collector.skipped;
    let mut found = collector.found;
    let mut blocks = collector.blocks;
    blocks.sort_by_key(|b| (b.start, std::cmp::Reverse(b.end)));
    // 同じ位置では、演算子が並べた順を残す。
    found.sort_by_key(|m| (m.target.start, std::cmp::Reverse(m.target.end)));
    let mut counts: BTreeMap<(String, String, String), usize> = BTreeMap::new();
    for mutation in &mut found {
        let elided = Elided::new(source, mutation, &blocks);
        mutation.context = truncate(collapse(&elided.text), MAX_CONTEXT_CHARS);
        (mutation.shown_from, mutation.shown_to) = elided.window(mutation);
        let count = counts
            .entry((
                mutation.function.clone(),
                mutation.label.clone(),
                mutation.context.clone(),
            ))
            .or_default();
        *count += 1;
        mutation.nth = *count;
    }
    Ok((found, skipped))
}

/// 囲む文のうち、中括弧のブロックを `{…}` に替えたもの。ブロックの中は、中の文が別の文脈を持つので入れない。
/// 変異の対象を含むブロックだけは、替えずに残す。
struct Elided {
    text: String,
    /// 囲む文の先頭。
    start: usize,
    /// `{…}` に替えた、元のソース上の範囲。
    elisions: Vec<Range<usize>>,
}

impl Elided {
    fn new(source: &str, mutation: &Mutation, blocks: &[Range<usize>]) -> Self {
        let context = &mutation.context_range;
        let target = &mutation.target;
        let mut text = String::new();
        let mut elisions: Vec<Range<usize>> = Vec::new();
        let mut at = context.start;
        for block in blocks {
            let inside =
                context.start <= block.start && block.end <= context.end && block != context;
            let holds_target = block.start <= target.start && target.end <= block.end;
            if !inside || holds_target || block.start < at {
                continue;
            }
            text.push_str(&source[at..block.start]);
            text.push_str(ELIDED_BLOCK);
            elisions.push(block.clone());
            at = block.end;
        }
        text.push_str(&source[at..context.end]);
        Self {
            text,
            start: context.start,
            elisions,
        }
    }

    /// 元のソース上のバイトの位置を、`text` の中の位置にする。ブロックの外の位置だけを渡す。
    fn offset(&self, at: usize) -> usize {
        let before = self.elisions.iter().filter(|block| block.end <= at);
        let (removed, added) = before.fold((0, 0), |(removed, added), block| {
            (removed + block.len(), added + ELIDED_BLOCK.len())
        });
        (at - self.start + added - removed).min(self.text.len())
    }

    /// 書き換えた所の前後 `WINDOW_CHARS` 字を切り出した、元の形と変異した形。
    fn window(&self, mutation: &Mutation) -> (String, String) {
        let Edit::Replace { range, text } = &mutation.edit else {
            return (mutation.original.clone(), "(削除)".to_string());
        };
        let (from, to) = (self.offset(range.start), self.offset(range.end));
        let (from, to) = (from, to.max(from));
        let before = &self.text[..from];
        let after = &self.text[to..];
        let head = before
            .char_indices()
            .rev()
            .nth(WINDOW_CHARS - 1)
            .map_or(0, |(i, _)| i);
        let tail = after
            .char_indices()
            .nth(WINDOW_CHARS)
            .map_or(after.len(), |(i, _)| i);
        let left = if head > 0 { "…" } else { "" };
        let right = if tail < after.len() { "…" } else { "" };
        let shown = |piece: &str| {
            collapse(&format!(
                "{left}{}{piece}{}{right}",
                &before[head..],
                &after[..tail]
            ))
        };
        let original = truncate(self.text[from..to].to_string(), MAX_PIECE_CHARS);
        (shown(&original), shown(text))
    }
}

struct Collector<'a> {
    source: &'a str,
    index: LineIndex<'a>,
    scope: Vec<String>,
    /// いま見ている文 (か `match` の腕) の範囲の積み。いちばん内側が末尾。
    contexts: Vec<Range<usize>>,
    /// 見つけたブロックの範囲。
    blocks: Vec<Range<usize>>,
    skipped: Skipped,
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
        let at = match &edit {
            Edit::Replace { range, .. } => range.start,
            Edit::Delete => target.start,
        };
        let (line, column) = self.index.position(at);
        let context_range = self.contexts.last().cloned().unwrap_or(target.clone());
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
            context_range,
            context: String::new(),
            shown_from: String::new(),
            shown_to: String::new(),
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

    /// 変異を向けない関数か。向けないなら、何として数えたかを `skipped` に足す。
    fn skip_fn(&mut self, attrs: &[Attribute], sig: &syn::Signature) -> bool {
        if self.skip_test_only(attrs) {
            return true;
        }
        let is_const = sig.constness.is_some();
        self.skipped.const_fns += usize::from(is_const);
        is_const
    }

    fn skip_test_only(&mut self, attrs: &[Attribute]) -> bool {
        let test_only = is_test_only(attrs);
        self.skipped.test_only += usize::from(test_only);
        test_only
    }

    fn push_context(&mut self, node: &impl ToTokens) -> bool {
        let range = self.range(node);
        let pushed = range.is_some();
        self.contexts.extend(range);
        pushed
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
        let pushed = self.push_context(stmt);
        if let Stmt::Expr(expr, Some(semi)) = stmt {
            self.delete_statement(expr, semi);
        }
        visit::visit_stmt(self, stmt);
        if pushed {
            self.contexts.pop();
        }
    }

    fn visit_arm(&mut self, arm: &'ast Arm) {
        let pushed = self.push_context(arm);
        visit::visit_arm(self, arm);
        if pushed {
            self.contexts.pop();
        }
    }

    fn visit_block(&mut self, block: &'ast Block) {
        if let Some(range) = self.range(block) {
            self.blocks.push(range);
        }
        visit::visit_block(self, block);
    }

    fn visit_item_fn(&mut self, item: &'ast ItemFn) {
        if self.skip_fn(&item.attrs, &item.sig) {
            return;
        }
        self.scoped(item.sig.ident.to_string(), &item.attrs, |this| {
            this.visit_block(&item.block);
        });
    }

    fn visit_impl_item_fn(&mut self, item: &'ast ImplItemFn) {
        if self.skip_fn(&item.attrs, &item.sig) {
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
        if self.skip_fn(&item.attrs, &item.sig) {
            return;
        }
        self.scoped(item.sig.ident.to_string(), &item.attrs, |this| {
            this.visit_block(block);
        });
    }

    fn visit_item_impl(&mut self, item: &'ast ItemImpl) {
        if self.skip_test_only(&item.attrs) {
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
        if self.skip_test_only(&item.attrs) {
            return;
        }
        self.scoped(item.ident.to_string(), &item.attrs, |this| {
            for trait_item in &item.items {
                this.visit_trait_item(trait_item);
            }
        });
    }

    fn visit_item_mod(&mut self, item: &'ast ItemMod) {
        if self.skip_test_only(&item.attrs) {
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
    // const・static・マクロ・const fn・テスト用の項目は、触らなかった数を `skipped` に数える。
    fn visit_item_const(&mut self, _: &'ast syn::ItemConst) {
        self.skipped.consts += 1;
    }
    fn visit_item_static(&mut self, _: &'ast syn::ItemStatic) {
        self.skipped.consts += 1;
    }
    fn visit_impl_item_const(&mut self, _: &'ast syn::ImplItemConst) {
        self.skipped.consts += 1;
    }
    fn visit_trait_item_const(&mut self, _: &'ast syn::TraitItemConst) {
        self.skipped.consts += 1;
    }
    fn visit_expr_const(&mut self, _: &'ast syn::ExprConst) {
        self.skipped.consts += 1;
    }
    fn visit_macro(&mut self, mac: &'ast Macro) {
        if !mac.tokens.is_empty() {
            self.skipped.macros += 1;
        }
    }
    fn visit_item_enum(&mut self, _: &'ast syn::ItemEnum) {}
    fn visit_type(&mut self, _: &'ast Type) {}
    fn visit_pat(&mut self, _: &'ast Pat) {}
    fn visit_attribute(&mut self, _: &'ast Attribute) {}
    fn visit_generic_argument(&mut self, _: &'ast GenericArgument) {}
}
