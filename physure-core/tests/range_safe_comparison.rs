//! Comparisons of quantities whose canonical magnitude does not fit a binary64 (crucible: compare-*, assert-distinct-*,
//! approx-*). `1e307 km` is `inf` in metres and `1e-310 fm` is `0`: distinct values used to compare equal.

use physure_core::quantity::Quantity;

fn q(mean: f64, unit: &str) -> Quantity {
    Quantity::new(mean, unit).unwrap()
}

#[test]
fn large_values_keep_their_order_and_stay_distinct() {
    let (a, b) = (q(1e307, "km"), q(2e307, "km"));
    assert!(a.phs_compare(&b, "<").unwrap());
    assert!(b.phs_compare(&a, ">=").unwrap());
    assert!(a.phs_compare(&b, "!=").unwrap());
    assert!(!a.phs_compare(&b, "==").unwrap());
    assert!(a.phs_assert(&b).is_err());
    assert!(!a.approx_eq(&b, 1e-12, 0.0));
}

#[test]
fn tiny_values_keep_their_order_and_stay_distinct() {
    let (a, b) = (q(1e-310, "fm"), q(2e-310, "fm"));
    assert!(a.phs_compare(&b, "<").unwrap());
    assert!(!a.phs_compare(&b, "==").unwrap());
    assert!(a.phs_assert(&b).is_err());
    assert!(!a.approx_eq(&b, 1e-12, 0.0));
}

#[test]
fn a_value_equals_itself_at_any_magnitude() {
    for x in [q(1e307, "km"), q(1e-310, "fm")] {
        assert!(x.phs_compare(&x, "==").unwrap());
        assert!(x.phs_assert(&x).is_ok());
        assert!(x.approx_eq(&x, 1e-12, 0.0));
    }
    // the same value in two units still agrees
    assert!(q(1e307, "km").phs_compare(&q(1e304, "Mm"), "==").unwrap());
}

#[test]
fn mixed_scales_order_by_what_they_stand_for() {
    assert!(q(1e307, "km").phs_compare(&q(1.0, "m"), ">").unwrap());
    assert!(q(1.0, "m").phs_compare(&q(1e307, "km"), "<").unwrap());
}

#[test]
fn levels_beyond_the_ratio_range_keep_their_order() {
    let (a, b) = (q(3200.0, "dB"), q(3300.0, "dB"));
    assert!(a.phs_compare(&b, "<").unwrap());
    assert!(!a.phs_compare(&b, "==").unwrap());
    assert!(a.phs_assert(&b).is_err());
    assert!(a.phs_compare(&a, "==").unwrap());
    let (a, b) = (q(-3300.0, "dB"), q(-3200.0, "dB"));
    assert!(a.phs_compare(&b, "<").unwrap());
    assert!(!a.phs_compare(&b, "==").unwrap());
}
