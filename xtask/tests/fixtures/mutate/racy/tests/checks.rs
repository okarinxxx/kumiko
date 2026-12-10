use std::time::Duration;
use std::{fs, thread};

use racy::{add, larger, mul, sub};

/// 1 つずつ走らせれば通る。並列に走らせると、同じファイルを書き合って落ちる。
#[test]
fn g2_a_file_shared_between_runs() {
    let mine = std::process::id().to_string();
    fs::write("shared.txt", &mine).unwrap();
    thread::sleep(Duration::from_millis(300));
    assert_eq!(fs::read_to_string("shared.txt").unwrap(), mine);
}

#[test]
fn g2_arithmetic() {
    assert_eq!(add(2, 3), 5);
    assert_eq!(sub(2, 3), -1);
    assert_eq!(mul(2, 3), 6);
    assert_eq!(larger(2, 3), 3);
    assert_eq!(larger(3, 2), 3);
}
