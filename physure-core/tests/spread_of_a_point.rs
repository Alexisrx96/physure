//! The spread of a temperature point (a standard or expanded uncertainty) is a temperature interval: 0.5 on `degC` is
//! 0.5 K of difference, not the point `0.5 degC`, which is 273.65 K.

use physure_core::quantity::Quantity;
use physure_core::units::TemperatureKind;

fn q(mean: f64, unit: &str) -> Quantity {
    Quantity::new(mean, unit).unwrap()
}

fn mean_in(x: &Quantity, unit: &str) -> f64 {
    x.convert_to(&q(1.0, unit).unit).unwrap().value.mean()
}

#[test]
fn the_spread_of_a_celsius_point_is_an_interval_in_kelvin() {
    let spread = q(20.0, "degC").spread(0.5).unwrap();
    assert_eq!(spread.unit.temperature_kind(), TemperatureKind::Interval);
    assert!((mean_in(&spread, "K") - 0.5).abs() < 1e-12);
}

#[test]
fn the_spread_of_a_fahrenheit_point_is_measured_in_degrees_of_difference() {
    let spread = q(68.0, "degF").spread(0.9).unwrap();
    assert_eq!(spread.unit.temperature_kind(), TemperatureKind::Interval);
    assert!((mean_in(&spread, "K") - 0.5).abs() < 1e-12);
}

#[test]
fn the_spread_of_a_plain_quantity_keeps_its_unit() {
    let spread = q(5.0, "m").spread(0.1).unwrap();
    assert_eq!(spread.value.mean(), 0.1);
    assert_eq!(spread.unit.dimensions_map()["m"], (1, 1));
}

#[test]
fn the_spread_of_a_scaled_quantity_keeps_its_scale() {
    let spread = q(5.0, "mm").spread(0.1).unwrap();
    assert_eq!(spread.value.mean(), 0.1);
    assert!((mean_in(&spread, "m") - 1e-4).abs() < 1e-16);
}

#[test]
fn a_point_moved_by_its_spread_is_a_point_again() {
    let center = q(20.0, "degC");
    let half = center.spread(2.1513263648).unwrap();
    assert!((mean_in(&center.sub(&half).unwrap(), "degC") - 17.8486736352).abs() < 1e-9);
    assert!((mean_in(&center.add(&half).unwrap(), "degC") - 22.1513263648).abs() < 1e-9);
}

#[test]
fn a_kelvin_that_holds_a_point_has_an_interval_spread_too() {
    let t = q(20.0, "degC").convert_to(&q(1.0, "K").unit).unwrap(); // a known point, in K
    let spread = t.spread(0.5).unwrap();
    assert_eq!(spread.unit.temperature_kind(), TemperatureKind::Interval);
    assert!((mean_in(&t.add(&spread).unwrap(), "degC") - 20.5).abs() < 1e-9);
    assert!((mean_in(&t.sub(&spread).unwrap(), "degC") - 19.5).abs() < 1e-9);
}

#[test]
fn a_kelvin_written_by_hand_is_no_point_so_its_spread_stays_a_kelvin_of_unknown_kind() {
    let spread = q(300.0, "K").spread(0.5).unwrap();
    assert_eq!(spread.unit.temperature_kind(), TemperatureKind::Unknown);
    assert_eq!(spread.value.mean(), 0.5);
}

#[test]
fn an_exact_point_has_a_zero_spread_that_is_still_an_interval() {
    let spread = q(20.0, "degC").spread(0.0).unwrap();
    assert_eq!(spread.unit.temperature_kind(), TemperatureKind::Interval);
    assert_eq!(mean_in(&spread, "K"), 0.0);
}
