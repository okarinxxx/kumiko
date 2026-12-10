use pruning::search::{count, fib};

#[test]
fn g2_count() {
    assert_eq!(count(&[1; 40], 3), 9880);
}

#[test]
fn g3_fib() {
    assert_eq!(fib(0), 0);
    assert_eq!(fib(1), 1);
    assert_eq!(fib(50), 12_586_269_025);
}
