//! 語彙の語の一覧と、式の木から語を集める道具。語彙を足したときに、描き方・評価のテストが語を覆っているかを確かめる 2 つ以上のテストが使う。

use std::collections::BTreeSet;

use kumiko::spec::vocabulary::{
    AggregateOp, Atom, BinaryOp, Comparison, MatchTest, Node, Op, SelectedValues, Selection,
    UnaryOp,
};

fn comparison_word(comparison: Comparison) -> &'static str {
    match comparison {
        Comparison::Equal => "Equal",
        Comparison::NotEqual => "NotEqual",
        Comparison::Less => "Less",
        Comparison::LessEqual => "LessEqual",
        Comparison::Greater => "Greater",
        Comparison::GreaterEqual => "GreaterEqual",
    }
}

/// 節とその下の語彙を、全て `words` に入れて、節そのものの語を返す。
pub fn collect_words(node: &Node, words: &mut BTreeSet<&'static str>) -> &'static str {
    let word = match &node.op {
        Op::Literal(atom) => match atom {
            Atom::Int(_) => "Literal(Int)",
            Atom::Real(_) => "Literal(Real)",
            Atom::Bool(_) => "Literal(Bool)",
            Atom::Key(_) => "Literal(Key)",
        },
        Op::Constant(_) => "Constant",
        Op::Decision(_) => "Decision",
        Op::Quantity(_) => "Quantity",
        Op::Unary(op, operand) => {
            collect_words(operand, words);
            match op {
                UnaryOp::Negate => "Negate",
                UnaryOp::Not => "Not",
                UnaryOp::ToReal => "ToReal",
                UnaryOp::ToInt => "ToInt",
                UnaryOp::Ceil => "Ceil",
                UnaryOp::Floor => "Floor",
                UnaryOp::HasValue => "HasValue",
                UnaryOp::Size => "Size",
                UnaryOp::First => "First",
                UnaryOp::Sqrt => "Sqrt",
            }
        }
        Op::Binary(op, lhs, rhs) => {
            collect_words(lhs, words);
            collect_words(rhs, words);
            match op {
                BinaryOp::Add => "Add",
                BinaryOp::Subtract => "Subtract",
                BinaryOp::Multiply => "Multiply",
                BinaryOp::Divide => "Divide",
                BinaryOp::Compare(comparison) => comparison_word(*comparison),
                BinaryOp::And => "And",
                BinaryOp::Or => "Or",
                BinaryOp::Max => "Max",
                BinaryOp::Min => "Min",
                BinaryOp::ValueOr => "ValueOr",
            }
        }
        Op::If {
            condition,
            when_true,
            when_false,
        } => {
            collect_words(condition, words);
            collect_words(when_true, words);
            collect_words(when_false, words);
            "If"
        }
        Op::Lookup { table, index } => {
            collect_words(table, words);
            collect_words(index, words);
            "Lookup"
        }
        Op::MatrixLookup {
            matrix: _,
            row,
            column,
        } => {
            collect_words(row, words);
            collect_words(column, words);
            "MatrixLookup"
        }
        Op::Aggregate(op, selection) => {
            collect_selection(selection, words);
            match op {
                AggregateOp::Sum => "Aggregate(Sum)",
                AggregateOp::Max => "Aggregate(Max)",
                AggregateOp::Min => "Aggregate(Min)",
                AggregateOp::ArgMax => "Aggregate(ArgMax)",
                AggregateOp::ArgMin => "Aggregate(ArgMin)",
                AggregateOp::CountIf => "Aggregate(CountIf)",
                AggregateOp::AnyOf => "Aggregate(AnyOf)",
                AggregateOp::CountDistinct => "Aggregate(CountDistinct)",
                AggregateOp::AllEqual => "Aggregate(AllEqual)",
                AggregateOp::Distinct => "Aggregate(Distinct)",
                AggregateOp::Union => "Aggregate(Union)",
            }
        }
        Op::PairwiseSum { keys, costs: _ } => {
            collect_words(keys, words);
            "PairwiseSum"
        }
        Op::ReverseMap(_) => "ReverseMap",
        Op::SumBy { values, groups } => {
            collect_words(values, words);
            collect_words(groups, words);
            "SumBy"
        }
        Op::SumKeys(values) => {
            collect_words(values, words);
            "SumKeys"
        }
        Op::FirstMatch(conditions) => {
            for condition in conditions {
                collect_words(&condition.input, words);
                words.insert(match condition.test {
                    MatchTest::Compare(Comparison::Equal) => "Where(Equal)",
                    MatchTest::Compare(Comparison::NotEqual) => "Where(NotEqual)",
                    MatchTest::Compare(Comparison::Less) => "Where(Less)",
                    MatchTest::Compare(Comparison::LessEqual) => "Where(LessEqual)",
                    MatchTest::Compare(Comparison::Greater) => "Where(Greater)",
                    MatchTest::Compare(Comparison::GreaterEqual) => "Where(GreaterEqual)",
                    MatchTest::Member => "Where(Member)",
                });
            }
            "FirstMatch"
        }
        Op::OwnKey => "OwnKey",
        Op::MultisetClass(selection) => {
            collect_selection(selection, words);
            "MultisetClass"
        }
    };
    words.insert(word);
    word
}

fn collect_selection(selection: &Selection, words: &mut BTreeSet<&'static str>) {
    let selected = match &selection.values {
        SelectedValues::Column(values) => {
            collect_words(values, words);
            "Select(Column)"
        }
        SelectedValues::MatrixRow { matrix: _, row } => {
            collect_words(row, words);
            "Select(MatrixRow)"
        }
    };
    words.insert(selected);
    collect_words(&selection.keys, words);
}

pub const EVERY_WORD: [&str; 62] = [
    "Literal(Int)",
    "Literal(Real)",
    "Literal(Bool)",
    "Literal(Key)",
    "Constant",
    "Decision",
    "Quantity",
    "Negate",
    "Not",
    "ToReal",
    "ToInt",
    "Ceil",
    "Floor",
    "HasValue",
    "Size",
    "First",
    "Sqrt",
    "Add",
    "Subtract",
    "Multiply",
    "Divide",
    "Equal",
    "NotEqual",
    "Less",
    "LessEqual",
    "Greater",
    "GreaterEqual",
    "And",
    "Or",
    "Max",
    "Min",
    "ValueOr",
    "If",
    "Lookup",
    "MatrixLookup",
    "Select(Column)",
    "Select(MatrixRow)",
    "Aggregate(Sum)",
    "Aggregate(Max)",
    "Aggregate(Min)",
    "Aggregate(ArgMax)",
    "Aggregate(ArgMin)",
    "Aggregate(CountIf)",
    "Aggregate(AnyOf)",
    "Aggregate(CountDistinct)",
    "Aggregate(AllEqual)",
    "Aggregate(Distinct)",
    "Aggregate(Union)",
    "PairwiseSum",
    "ReverseMap",
    "SumBy",
    "SumKeys",
    "FirstMatch",
    "Where(Equal)",
    "Where(NotEqual)",
    "Where(Less)",
    "Where(LessEqual)",
    "Where(Greater)",
    "Where(GreaterEqual)",
    "Where(Member)",
    "OwnKey",
    "MultisetClass",
];
