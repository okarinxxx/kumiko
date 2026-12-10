pub fn label(a: &str, b: &str) -> String {
    String::from(a) + "-" + b
}

/// どの検査も呼ばない。
pub fn unused_helper(a: i32) -> i32 {
    a + 1
}
