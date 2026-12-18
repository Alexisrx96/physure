//! `sigma`, `uncertainty` and `expanded` of a temperature point are intervals (crucible: `statistics.celsius-*`,
//! `fahrenheit-*`, `exact-celsius-*`), and `phs check` agrees with the run.

use physure_script::check::{check_source, Severity};
use physure_script::interpreter::eval_phs;
use physure_script::value::PhsValue;

/// The magnitude of the last value of a program, which must be a quantity.
fn last_mean(source: &str) -> f64 {
    match eval_phs(source).unwrap_or_else(|e| panic!("{source:?} failed: {e}")).pop().unwrap() {
        PhsValue::Quantity(q) => q.value.mean(),
        other => panic!("{source:?} gave {other:?}, not a quantity"),
    }
}

/// What the program refuses with, for a program that must be refused.
fn refused(source: &str) -> String {
    match eval_phs(source) {
        Ok(values) => panic!("{source:?} should be refused, it gave {:?}", values.last().map(|v| v.to_string())),
        Err(e) => e.to_string(),
    }
}

#[test]
fn sigma_of_a_celsius_measurement_is_an_interval() {
    assert!((last_mean("a = 20 +/- 0.5 dof 2 degC\nsigma(a) => K") - 0.5).abs() < 1e-9);
    assert!((last_mean("a = 20 +/- 0.5 dof 2 degC\nuncertainty(a) => K") - 0.5).abs() < 1e-9);
}

#[test]
fn expanded_of_a_celsius_measurement_is_an_interval() {
    let u = last_mean("a = 20 +/- 0.5 dof 2 degC\nexpanded(a, 0.95) => K");
    assert!((u - 2.15132636).abs() < 1e-8, "{u}");
}

#[test]
fn a_type_a_standard_error_of_celsius_readings_is_an_interval() {
    let u = last_mean("a = from_samples([20 degC, 21 degC, 22 degC])\nsigma(a) => K");
    assert!((u - 0.5773502691896258).abs() < 1e-9, "{u}");
}

#[test]
fn a_fahrenheit_spread_is_a_difference_in_kelvin() {
    assert!((last_mean("a = 68 +/- 0.9 dof 2 degF\nsigma(a) => K") - 0.5).abs() < 1e-9);
}

#[test]
fn an_exact_temperature_has_no_spread() {
    assert_eq!(last_mean("a = 20 degC\nsigma(a) => K"), 0.0);
    assert_eq!(last_mean("a = 20 degC\nexpanded(a, 0.95) => K"), 0.0);
}

#[test]
fn the_confidence_bounds_of_a_celsius_measurement_are_points() {
    let setup = "center = 20 +/- 0.5 dof 2 degC\nhalf_width = expanded(center, 0.95)\n";
    let lower = last_mean(&format!("{setup}(center - half_width) => degC"));
    let upper = last_mean(&format!("{setup}(center + half_width) => degC"));
    assert!((lower - 17.8486736352).abs() < 1e-8, "{lower}");
    assert!((upper - 22.1513263648).abs() < 1e-8, "{upper}");
}

#[test]
fn a_spread_is_not_a_point_so_it_cannot_be_compared_with_one() {
    // the spread of a temperature is a difference: against a place on the scale it has no order
    let why = refused("a = 20 +/- 0.5 degC\nsigma(a) < 20 degC");
    assert!(why.contains("temperature"), "{why}");
}

#[test]
fn the_spread_of_a_plain_quantity_keeps_its_unit() {
    assert!((last_mean("a = 10 +/- 0.5 m\nsigma(a) => m") - 0.5).abs() < 1e-12);
    assert!((last_mean("a = 10 +/- 0.5 mm\nsigma(a) => m") - 0.0005).abs() < 1e-15);
}

#[test]
fn the_checker_does_not_refuse_a_point_moved_by_its_spread() {
    let diagnostics = check_source("a = 20 +/- 0.5 dof 2 degC\nupper = a + sigma(a)\n").unwrap();
    let errors: Vec<String> =
        diagnostics.iter().filter(|d| matches!(d.severity, Severity::Error)).map(|d| d.message.clone()).collect();
    assert!(errors.is_empty(), "{errors:?}");
}
