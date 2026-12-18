//! A unit or a power the core cannot represent is refused, never misread, wrapped or answered with a panic
//! (crucible: `mechanics.unit-parser-*`, `dimension-exponent-*`, `zero-negative-*`), and an exponent written as a
//! decimal in parentheses means what it says.

use physure_core::error::{PhysureError, PhysureResult};
use physure_core::quantity::Quantity;
use physure_core::units::{unit_text, Parser};
use physure_core::RationalUnit;

/// The text of the refusal; fails the test when there was none.
fn refusal<T>(result: PhysureResult<T>) -> String {
    match result {
        Ok(_) => panic!("expected a refusal, got a value"),
        Err(error) => error.to_string(),
    }
}

/// The exponent of `base` in the unit `text`.
fn exponent_of(text: &str, base: &str) -> (i64, i64) {
    Parser::parse_expression(text).unwrap().dimensions_map()[base]
}

#[test]
fn a_decimal_exponent_in_parentheses_is_the_fraction_it_writes() {
    assert_eq!(exponent_of("m^(0.5)", "m"), (1, 2));
    assert_eq!(exponent_of("m^(1.5)", "m"), (3, 2));
    assert_eq!(exponent_of("m^(1.5/2)", "m"), (3, 4));
    assert_eq!(exponent_of("m^(1/0.5)", "m"), (2, 1));
    assert_eq!(exponent_of("s^(-0.5)", "s"), (-1, 2));
}

#[test]
fn the_exponent_forms_that_always_worked_still_do() {
    assert_eq!(exponent_of("m^0.5", "m"), (1, 2));
    assert_eq!(exponent_of("m^(1/2)", "m"), (1, 2));
    assert_eq!(exponent_of("m^(2)", "m"), (2, 1));
    assert_eq!(exponent_of("m^(-2)", "m"), (-2, 1));
    assert_eq!(exponent_of("s^-1", "s"), (-1, 1));
    assert_eq!(exponent_of("m^(3/-6)", "m"), (-1, 2));
}

#[test]
fn a_zero_denominator_in_an_exponent_is_an_error_not_a_panic() {
    for text in ["m^(1/0)", "m^(0/0)", "m^(9223372036854775807/0)", "m^(1/0.0)"] {
        let message = refusal(Parser::parse_expression(text));
        assert!(message.contains("denominator"), "{text}: {message}");
        assert!(Quantity::new(1.0, text).is_err(), "{text}");
    }
}

#[test]
fn an_exponent_quotient_that_does_not_fit_is_an_error() {
    let message = refusal(Parser::parse_expression("m^(9223372036854775807/0.1)"));
    assert!(message.contains("out of range"), "{message}");
}

fn q(mean: f64, unit: &str) -> Quantity {
    Quantity::new(mean, unit).unwrap()
}

#[test]
fn a_power_whose_exponent_overflows_is_an_error() {
    // each of these units is fine as written; its cube does not fit in a 64-bit exponent
    for text in ["m^9223372036854775807", "m^-9223372036854775807", "m^4611686018427387904"] {
        let message = refusal(q(1.0, text).pow(3.0));
        assert!(message.contains("exponent"), "{text}: {message}");
    }
}

#[test]
fn a_product_or_quotient_whose_exponent_overflows_is_an_error() {
    let big = q(1.0, "m^9223372036854775807");
    let inverse = q(1.0, "m^-9223372036854775807");
    assert!(refusal(big.mul(&big)).contains("exponent"));
    assert!(refusal(big.div(&inverse)).contains("exponent"));
    // the same inside one unit text
    assert!(refusal(Quantity::new(1.0, "m^9223372036854775807 * m")).contains("exponent"));
    assert!(refusal(Quantity::new(1.0, "m^-9223372036854775807 / m^2")).contains("exponent"));
}

#[test]
fn ordinary_powers_products_and_quotients_are_unchanged() {
    let volume = q(2.0, "m").pow(3.0).unwrap();
    assert_eq!(volume.unit.dimensions_map()["m"], (3, 1));
    assert_eq!(volume.value.mean(), 8.0);
    let side = q(4.0, "m^2").pow(0.5).unwrap();
    assert_eq!(side.unit.dimensions_map()["m"], (1, 1));
    let speed = q(6.0, "m").div(&q(2.0, "s")).unwrap();
    assert_eq!(speed.unit.dimensions_map()["s"], (-1, 1));
    assert_eq!(speed.value.mean(), 3.0);
}

#[test]
fn nothing_at_the_edge_of_i64_panics() {
    let edge = [
        "m^9223372036854775807",
        "m^-9223372036854775807",
        "m^-9223372036854775807 / m", // an exponent of exactly i64::MIN, which fits
        "m^4611686018427387904",
        "m^(1/9223372036854775807)",
        "m^(9223372036854775807/9223372036854775806)",
    ];
    for text in edge {
        if let Ok(x) = Quantity::new(1.0, text) {
            let _ = x.unit.__repr__();
            let _ = x.pow(-1.0);
            let _ = x.pow(0.5);
            let _ = x.mul(&x);
            let _ = x.div(&x);
        }
    }
}

#[test]
fn an_exponent_that_is_no_finite_fraction_is_refused_for_a_unit() {
    for exponent in [1e30, f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
        let message = refusal(q(2.0, "m").pow(exponent));
        assert!(message.contains("exponent"), "{exponent}: {message}");
    }
}

#[test]
fn a_dimensionless_base_keeps_its_old_behaviour() {
    let one = Quantity::new_scalar(1.0, 0.0, RationalUnit::dimensionless(), None, None);
    assert!(one.pow(1e30).is_ok());
}

#[test]
fn zero_to_a_negative_power_is_a_domain_error() {
    for exponent in [-1.0, -0.5, -2.0] {
        match q(0.0, "m").pow(exponent) {
            Err(PhysureError::DomainError(_)) => {}
            Err(other) => panic!("{exponent}: expected a domain error, got {other}"),
            Ok(_) => panic!("{exponent}: 0 m to a negative power must be refused"),
        }
    }
}

#[test]
fn zero_to_a_positive_power_is_still_zero() {
    let zero = q(0.0, "m").pow(2.0).unwrap();
    assert_eq!(zero.value.mean(), 0.0);
    assert_eq!(zero.unit.dimensions_map()["m"], (2, 1));
}

#[test]
fn a_unit_with_an_exponent_of_i64_min_prints_without_panicking() {
    // `m^-9223372036854775807 / m` has the exponent i64::MIN, whose absolute value does not fit in an i64
    let unit = Parser::parse_expression("m^-9223372036854775807 / m").unwrap();
    assert_eq!(unit.dimensions_map()["m"], (i64::MIN, 1));
    assert!(unit.symbolic_repr().starts_with("1/m"));
    assert!(unit_text(&[("m".to_string(), (i64::MIN, 1))]).starts_with("1/m"));
}

/// The exponent of `m` after `1 m` is raised to the f64 `exponent` (the value stays 1, so nothing overflows).
fn exponent_after(exponent: f64) -> (i64, i64) {
    q(1.0, "m").pow(exponent).unwrap().unit.dimensions_map()["m"]
}

#[test]
fn an_exponent_computed_from_a_decimal_is_the_short_fraction_it_stands_for() {
    // `1/3.7` is 0.27027027027027023, an ulp short of 10/37; read as the exact ratio of that double it was a fraction
    // with a 15-digit denominator.
    assert_eq!(exponent_after(1.0 / 3.7), (10, 37));
    assert_eq!(exponent_after(0.1 + 0.2), (3, 10));
    assert_eq!(exponent_after(3.7 - 4.1), (-2, 5)); // 10 ulps of cancellation debris
    assert_eq!(exponent_after(1.0 / 3.0), (1, 3));
    assert_eq!(exponent_after(2.0 / 3.0), (2, 3));
    assert_eq!(exponent_after(100.00000000000001), (100, 1));
}

#[test]
fn an_exponent_that_was_a_fraction_already_is_unchanged() {
    let fractions = [
        (1.0, (1, 1)),
        (-1.0, (-1, 1)),
        (2.0, (2, 1)),
        (0.5, (1, 2)),
        (-1.5, (-3, 2)),
        (0.25, (1, 4)),
        (0.125, (1, 8)),
        (0.3, (3, 10)),
        (3.7, (37, 10)),
        (-0.6, (-3, 5)),
        (12.5, (25, 2)),
        (0.001, (1, 1000)),
        (1e15, (1_000_000_000_000_000, 1)),
    ];
    for (exponent, fraction) in fractions {
        assert_eq!(exponent_after(exponent), fraction, "{exponent}");
    }
}

#[test]
fn a_decimal_that_is_no_short_fraction_is_not_snapped() {
    // hundreds of ulps from 1/3, 1/2 and 1: other numbers, not rounding debris
    for (exponent, near) in [(0.3333333333333, (1, 3)), (0.5000000000001, (1, 2)), (1.0000000000001, (1, 1))] {
        let (n, d) = exponent_after(exponent);
        assert_ne!((n, d), near, "{exponent}");
        // ... and whatever it is, it stays within a few ulps of what was written
        assert!((n as f64 / d as f64 - exponent).abs() <= 16.0 * f64::EPSILON * exponent, "{exponent}");
    }
}

#[test]
fn raising_to_a_decimal_and_back_returns_the_unit() {
    let there = q(2.0, "m").pow(1.0 / 3.7).unwrap();
    assert_eq!(there.unit.dimensions_map()["m"], (10, 37));
    let back = there.pow(3.7).unwrap();
    assert_eq!(back.unit.dimensions_map()["m"], (1, 1));
    assert!((back.value.mean() - 2.0).abs() < 1e-12);
}

#[test]
fn an_exponent_too_small_to_be_a_fraction_is_refused_for_a_unit() {
    // read as zero it dropped the unit: `(2 m)^1e-300` was a bare 1
    let message = refusal(q(2.0, "m").pow(1e-300));
    assert!(message.contains("exponent"), "{message}");
    // zero itself is still zero, and a base without dimensions has no unit to drop
    assert_eq!(q(2.0, "m").pow(0.0).unwrap().value.mean(), 1.0);
    let one = Quantity::new_scalar(2.0, 0.0, RationalUnit::dimensionless(), None, None);
    assert!(one.pow(1e-300).is_ok());
}
