/// 大きい方。等しいときは a を返すが、値は b と同じ。
pub fn larger(a: i64, b: i64) -> i64 {
    let mut best = a;
    if b > best {
        best = b;
    }
    best
}

/// 1 から n までの積。
pub fn product_to(n: u32) -> u32 {
    let mut product = 1;
    let mut i = 1;
    while i <= n {
        product *= i;
        i += 1;
    }
    product
}

/// 上限を越えたときの罰金。
pub fn fine(total: i64, limit: i64) -> i64 {
    if total > limit {
        total - limit + 100
    } else {
        0
    }
}
