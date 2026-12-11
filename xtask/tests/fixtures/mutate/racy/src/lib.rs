#![forbid(unsafe_code)]

pub fn add(a: i64, b: i64) -> i64 {
    a + b
}

pub fn sub(a: i64, b: i64) -> i64 {
    a - b
}

pub fn mul(a: i64, b: i64) -> i64 {
    a * b
}

pub fn larger(a: i64, b: i64) -> i64 {
    if a > b { a } else { b }
}
