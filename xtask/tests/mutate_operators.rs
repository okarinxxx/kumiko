#![forbid(unsafe_code)]

//! 入力のソースから出る変異の一覧 (`cargo xtask mutate --list-source`) を、演算子ごとに確かめる。

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Row {
    function: String,
    category: String,
    original: String,
    mutated: String,
    nth: String,
}

impl Row {
    fn pair(&self) -> String {
        format!("{} => {}", self.original, self.mutated)
    }
}

fn list(source: &str) -> Vec<Row> {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("mutate-operators");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!(
        "case{}.rs",
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    fs::write(&path, source).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .arg("mutate")
        .arg("--list-source")
        .arg(&path)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(output.status.success(), "{stdout}");
    stdout
        .lines()
        .skip(1)
        .filter_map(|line| {
            let cells: Vec<&str> = line.split('\t').collect();
            let [_, _, function, category, _, original, mutated, nth, _] = cells[..] else {
                return None;
            };
            Some(Row {
                function: function.to_string(),
                category: category.to_string(),
                original: original.to_string(),
                mutated: mutated.to_string(),
                nth: nth.to_string(),
            })
        })
        .collect()
}

fn pairs(source: &str, category: &str) -> Vec<String> {
    list(source)
        .iter()
        .filter(|row| row.category == category)
        .map(Row::pair)
        .collect()
}

#[test]
fn comparison_operators_get_their_neighbours() {
    let source = "fn f(a: i32, b: i32) {
        let _ = (a < b, a <= b, a > b, a >= b, a == b, a != b);
    }";
    assert_eq!(
        pairs(source, "比較"),
        [
            "a < b => a <= b",
            "a < b => a >= b",
            "a <= b => a < b",
            "a <= b => a > b",
            "a > b => a >= b",
            "a > b => a <= b",
            "a >= b => a > b",
            "a >= b => a < b",
            "a == b => a != b",
            "a != b => a == b",
        ]
    );
}

#[test]
fn arithmetic_and_compound_assignment_swap_with_their_inverse() {
    let source = "fn f(mut a: i64, b: i64) -> i64 {
        a += b; a -= b; a *= b; a /= b;
        a % b + (a + b) - (a * b) / (a / b)
    }";
    let arithmetic = pairs(source, "算術");
    for expected in [
        "a % b + (a + b) - (a * b) / (a / b) => a % b + (a + b) + (a * b) / (a / b)",
        "a % b + (a + b) => a % b - (a + b)",
        "a + b => a - b",
        "a * b => a / b",
        "(a * b) / (a / b) => (a * b) * (a / b)",
        "a / b => a * b",
    ] {
        assert!(
            arithmetic.iter().any(|p| p == expected),
            "{expected}\n{arithmetic:#?}"
        );
    }
    assert_eq!(arithmetic.len(), 6, "% は変異しない: {arithmetic:#?}");
    assert_eq!(
        pairs(source, "複合の代入"),
        [
            "a += b => a -= b",
            "a -= b => a += b",
            "a *= b => a /= b",
            "a /= b => a *= b"
        ]
    );
}

#[test]
fn logical_operators_swap() {
    let source = "fn f(a: bool, b: bool) -> bool { a && b || a }";
    assert_eq!(
        pairs(source, "論理"),
        ["a && b || a => a && b && a", "a && b => a || b"]
    );
}

#[test]
fn negation_is_removed() {
    let source = "fn f(a: bool, b: i32) -> (bool, i32) { (!a, -b) }";
    assert_eq!(pairs(source, "否定の除去"), ["!a => a", "-b => b"]);
}

#[test]
fn literals_step_toward_zero_and_keep_their_suffix() {
    let source = "fn f() {
        let _ = (0, 1, 5u8, 0x10, 2.5, 0.0, 3.0f32, true, false, 'c', \"s\");
    }";
    assert_eq!(
        pairs(source, "リテラル"),
        [
            "0 => 1",
            "1 => 0",
            "5u8 => 4u8",
            "0x10 => 15",
            "2.5 => 0.0",
            "0.0 => 1.0",
            "3.0f32 => 0.0f32",
            "true => false",
            "false => true",
        ]
    );
}

#[test]
fn if_conditions_become_true_and_false_except_if_let() {
    let source = "fn f(a: i32, o: Option<i32>) {
        if a > 0 {}
        if let Some(x) = o {}
        if a > 0 && let Some(x) = o {}
        if true {}
        while a > 0 {}
    }";
    assert_eq!(pairs(source, "条件"), ["a > 0 => true", "a > 0 => false"]);
    assert!(
        pairs(source, "論理").is_empty(),
        "let を含む && の連なりは、括弧で包めないので変異しない"
    );
}

#[test]
fn min_and_max_swap_only_with_one_argument() {
    let source = "fn f(a: i32, b: i32, v: Vec<i32>) {
        let _ = (a.min(b), a.max(b), v.iter().min(), v.iter().max());
    }";
    assert_eq!(
        pairs(source, "min・max"),
        ["a.min(b) => a.max(b)", "a.max(b) => a.min(b)"]
    );
}

#[test]
fn only_statements_that_do_not_use_a_value_are_deleted() {
    let source = "fn f(mut a: i32, v: &mut Vec<i32>) {
        v.push(1);
        g(a);
        a += 1;
        a = 2;
        let _ = g(a);
        println!(\"x\");
        g(a)
    }";
    let deleted: Vec<String> = list(source)
        .iter()
        .filter(|row| row.category == "文の削除")
        .map(|row| row.original.clone())
        .collect();
    assert_eq!(deleted, ["v.push(1);", "g(a);", "a += 1;"]);
}

#[test]
fn places_that_must_stay_constant_or_are_not_expressions_are_left_alone() {
    let source = "
const K: u32 = 1 + 2;
static S: [u8; 2] = [0, 1 + 1];
enum E { A = 1 + 1 }
const fn c() -> u32 { 1 + 1 }
macro_rules! m { () => { 1 + 2 } }
fn f(x: u32) -> u32 {
    let a = [0u8; 3 + 1];
    let b: [u8; 2 + 2] = [0; 4];
    match x { 1 => x, 2..=4 => x, _ => x };
    println!(\"{}\", 1 + 2);
    g::<3>(x);
    const INNER: u32 = 4 + 4;
    x
}
fn g<const N: usize>(x: u32) -> u32 { x }
#[cfg(test)]
mod tests { fn t() { let _ = 1 + 2; } }
#[test]
fn unit_test() { assert!(1 + 1 == 2); }
#[cfg(all(test, unix))]
fn only_for_tests() { let _ = 3 + 3; }
";
    let rows = list(source);
    let got: Vec<String> = rows
        .iter()
        .map(|r| format!("{}: {} {}", r.function, r.category, r.pair()))
        .collect();
    assert_eq!(
        got,
        [
            "f: リテラル 0u8 => 1u8",
            "f: リテラル 0 => 1",
            "f: 文の削除 g::<3>(x); => (削除)",
        ],
        "配列の長さ・const・型・パターン・マクロ・テストからは出ない"
    );
}

#[test]
fn stacked_mutations_on_one_place_each_get_a_row() {
    let source = "fn f(a: i32, b: i32, c: i32) -> bool { a + b < c }";
    assert_eq!(
        list(source).iter().map(Row::pair).collect::<Vec<_>>(),
        [
            "a + b < c => a + b <= c",
            "a + b < c => a + b >= c",
            "a + b => a - b",
        ]
    );
}

#[test]
fn enclosing_function_and_nth_identify_a_mutation_without_line_numbers() {
    let source = "
fn top(a: i32, b: i32) -> bool { a < b || a < b }
mod inner { pub fn deep(a: i32) -> bool { a == 0 } }
struct S;
impl S { fn method(&self, a: i32) -> bool { a != 0 } }
trait T { fn tm(&self, a: i32) -> bool; }
impl T for S { fn tm(&self, a: i32) -> bool { a >= 0 } }
#[cfg(feature = \"x\")]
fn gated(a: i32) -> bool { a == 1 }
";
    let rows = list(source);
    let find = |function: &str, original: &str| {
        rows.iter()
            .find(|r| r.function == function && r.original == original)
            .unwrap_or_else(|| panic!("{function} {original}"))
    };
    assert_eq!(find("inner::deep", "a == 0").mutated, "a != 0");
    assert_eq!(find("S::method", "a != 0").mutated, "a == 0");
    assert_eq!(find("<S as T>::tm", "a >= 0").mutated, "a > 0");
    // 条件付きの項目は、ビルドに入らないと必ず生き残るので、名前に条件を添える。
    assert_eq!(
        find("gated[cfg(feature=\"x\")]", "a == 1").mutated,
        "a != 1"
    );
    let nths: Vec<&str> = rows
        .iter()
        .filter(|r| r.function == "top" && r.category == "比較" && r.mutated == "a <= b")
        .map(|r| r.nth.as_str())
        .collect();
    assert_eq!(nths, ["1", "2"]);
}
