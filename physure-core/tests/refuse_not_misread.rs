//! A unit or a power the core cannot represent is refused, never misread, wrapped or answered with a panic
//! (crucible: `mechanics.unit-parser-*`, `dimension-exponent-*`, `zero-negative-*`), and an exponent written as a
//! decimal in parentheses means what it says.

use physure_core::error::PhysureResult;
use physure_core::quantity::Quantity;
use physure_core::units::Parser;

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
