//! A quantity in the coherent unit of its dimensions, for a host that keeps its units as plain symbols and must not lose
//! the scale on the way back: `2 km` is `2000 m`, never `2 m`.

use physure_core::quantity::Quantity;
use physure_core::units::Parser;

fn q(mean: f64, unit: &str) -> Quantity {
    Quantity::new(mean, unit).unwrap()
}

fn unit(text: &str) -> physure_core::RationalUnit {
    Parser::parse_expression(text).unwrap()
}

#[test]
fn a_scaled_unit_becomes_its_coherent_one_with_the_scale_in_the_magnitude() {
    let km = q(2.0, "km").to_coherent().unwrap();
    assert_eq!(km.value.mean(), 2000.0);
    assert_eq!(km.unit, unit("m"));

    let speed = q(36.0, "km/h").to_coherent().unwrap();
    assert!((speed.value.mean() - 10.0).abs() < 1e-12);
    assert_eq!(speed.unit, unit("m/s"));

    let area = q(3.0, "mm").pow(2.0).unwrap().to_coherent().unwrap();
    assert!((area.value.mean() - 9e-6).abs() < 1e-18);
    assert_eq!(area.unit, unit("m^2"));
}

#[test]
fn the_standard_deviation_scales_with_the_magnitude() {
    let measured = Quantity::new_scalar(2.0, 0.1, unit("km"), None, None);
    let coherent = measured.to_coherent().unwrap();
    assert_eq!(coherent.value.mean(), 2000.0);
    assert!((coherent.value.std_dev() - 100.0).abs() < 1e-9);
}

#[test]
fn a_ratio_of_two_scales_is_a_plain_number() {
    // 2 km / 500 m is 4, though the quotient is stored as 0.004 in a unit that is worth 1000
    let ratio = q(2.0, "km").div(&q(500.0, "m")).unwrap();
    let coherent = ratio.to_coherent().unwrap();
    assert!((coherent.value.mean() - 4.0).abs() < 1e-12);
    assert!(coherent.unit.dimensions.is_empty());
    assert_eq!(coherent.unit.scale, 1.0);
}

#[test]
fn a_zero_point_goes_with_the_scale() {
    let kelvin = q(20.0, "degC").to_coherent().unwrap();
    assert!((kelvin.value.mean() - 293.15).abs() < 1e-9);
    assert_eq!(kelvin.unit, unit("K"));
}

#[test]
fn a_unit_that_is_coherent_already_is_left_as_it_is() {
    let force = q(5.0, "kg*m/s^2").to_coherent().unwrap();
    assert_eq!(force.value.mean(), 5.0);
    assert_eq!(force.unit.scale, 1.0);
    let newton = q(5.0, "N").to_coherent().unwrap();
    assert_eq!(newton.value.mean(), 5.0);
}
