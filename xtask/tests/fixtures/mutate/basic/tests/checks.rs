use basic::calc::{fine, larger, product_to};
use basic::text::label;

#[test]
fn g2_larger() {
    assert_eq!(larger(1, 2), 2);
    assert_eq!(larger(2, 1), 2);
    assert_eq!(larger(3, 3), 3);
}

#[test]
fn g2_fine() {
    assert_eq!(fine(10, 4), 106);
    assert_eq!(fine(4, 10), 0);
    assert_eq!(fine(5, 5), 0);
}

#[test]
fn g3_product() {
    assert_eq!(product_to(0), 1);
    assert_eq!(product_to(3), 6);
    assert_eq!(product_to(5), 120);
}

#[test]
fn g3_label() {
    assert_eq!(label("a", "b"), "a-b");
}
