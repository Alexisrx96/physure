use num_rational::Rational64;

use crate::error::{PhysureError, PhysureResult};
use crate::units::RationalUnit;
use crate::uncertainty::{
    UncertaintyBackend, UncertaintyValue, GaussianBackend, MonteCarloBackend, UnscentedBackend,
};

#[derive(Clone)]
pub struct Quantity {
    pub value: UncertaintyValue,
    pub unit: RationalUnit,
}

impl std::fmt::Debug for Quantity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Quantity")
            .field("mean", &self.value.mean())
            // A debug dump that hides the uncertainty turns every test failure and log line
            // about an uncertain quantity into a report about a different measurement.
            .field("std_dev", &self.value.std_dev())
            .field("unit", &self.unit)
            .finish()
    }
}

/// Exact equality: the same unit (an alias is the same unit) and the same bits of the mean. It does not convert
/// and has no tolerance, so it stays an equivalence relation and `assert_eq!` sees the unit an engine returned.
/// The uncertainty is not compared (it never was). The PHS meaning of `==` is [`Quantity::phs_eq`].
///
/// It used an absolute `1e-9` on the mean, in whatever unit the operands carried: `1 pm` equalled `2 pm` while
/// `1 nm` did not equal `2 nm` (audit B10).
impl PartialEq for Quantity {
    fn eq(&self, other: &Self) -> bool {
        self.unit == other.unit && self.value.mean().to_bits() == other.value.mean().to_bits()
    }
}

/// What to write instead of comparing a temperature point with a temperature interval, the advice every message about
/// the pair ends with (the core's comparison, `max`, `min`, a vector, a range, Python): the difference of two points
/// first; a conversion does not change the kind (`5 delta_degC => K` is a kelvin difference), and a point is a point
/// moved by the interval.
pub const POINT_AGAINST_INTERVAL_ADVICE: &str = "compare a difference of two points with the interval (`T2 - T1 > 5 \
     delta_degC`); `x => K` does not make an interval a point, an interval in K is still an interval; a point moved by \
     the interval is a point (`T1 + 5 delta_degC`)";

/// The words of a temperature point compared with a temperature interval, each written as its binding prints it:
/// what the core's comparison says, and what a binding with a comparison of its own (Python) says.
pub fn point_against_interval_message(point: &str, interval: &str) -> String {
    format!(
        "cannot compare a temperature point (`{point}`) with a temperature interval (`{interval}`): an interval is how \
         far apart two points are, not where one is; {POINT_AGAINST_INTERVAL_ADVICE}"
    )
}

/// The words of a conversion between a temperature point and a temperature interval, refused in either direction:
/// `20 degC => delta_degC` read the point's absolute value (293.15 delta_degC) and `5 delta_degC => degC` read the
/// interval as kelvin above absolute zero (-268.15 degC). `from` is the quantity (or the unit) as it prints, `to` the
/// target unit; `from_point` says which of the two is the point.
/// How every message of [`point_interval_conversion_message`] starts: a binding tells the refusal from other errors by it.
pub const POINT_INTERVAL_CONVERSION_PREFIX: &str = "cannot convert a temperature ";

pub fn point_interval_conversion_message(from: &str, to: &str, from_point: bool) -> String {
    if from_point {
        format!(
            "cannot convert a temperature point (`{from}`) to a temperature interval (`{to}`): a point says where, an \
             interval says how far; use a difference of two points (`T2 - T1`); {POINT_AGAINST_INTERVAL_ADVICE}"
        )
    } else {
        format!(
            "cannot convert a temperature interval (`{from}`) to a temperature point (`{to}`): an interval says how \
             far, a point says where; add the interval to a point (`T1 + {from}`); {POINT_AGAINST_INTERVAL_ADVICE}"
        )
    }
}

/// The relative bound of PHS `==` ([`Quantity::phs_eq`]): two canonical magnitudes are equal when they differ by at
/// most this fraction of the larger. It absorbs the rounding of a conversion and of ordinary arithmetic
/// (`1000 * 0.1` and `100` are 63 ulps apart) and still separates physically different values.
pub const EQ_REL: f64 = 1e-12;

/// `a` and `b` are within `rel` of the larger, by the rule PHS comparisons share: exactly equal values are equal
/// (`-0.0 == 0.0`), a non-finite operand compares by IEEE (`inf == inf`, NaN equals nothing; the relative formula
/// would make `inf` equal to every finite value), otherwise `|a - b| <= rel * max(|a|, |b|)`.
fn within_relative(a: f64, b: f64, rel: f64) -> bool {
    if a == b {
        return true;
    }
    if !a.is_finite() || !b.is_finite() {
        return false;
    }
    (a - b).abs() <= rel * a.abs().max(b.abs())
}

/// `n` written as a fraction, when one applies: `1.5` is `3/2`, or `1 1/2` with `mixed`.
///
/// `None` when no small fraction says the same thing — π and the irrationals have no
/// fraction to give, and the decimal is the honest rendering. The caller falls back to it.
pub fn format_fraction(n: f64, mixed: bool) -> Option<String> {
    // ponytail: the denominator ceiling. Raise it if ten-thousandths start reading as
    // decimals; every value above it is one nobody was going to read as a fraction anyway.
    const MAX_DENOM: i64 = 10_000;
    if !n.is_finite() {
        return None;
    }
    // Rounding debris is not a fraction. `0.1 + 0.2` is 0.30000000000000004, whose exact
    // ratio is 1125899906842624/3752999689475413, and `25 m/s => km/h` lands on
    // 89.99999999999999 rather than 90. An f64 carries 15 decimal digits and the debris
    // always falls past them, so cut there first — the same cut `format_float` makes.
    let clean: f64 = format!("{:.14e}", n).parse().unwrap_or(n);
    let ratio = Rational64::approximate_float(clean)?;
    let (numer, denom) = (*ratio.numer(), *ratio.denom());
    if denom > MAX_DENOM {
        return None;
    }
    // A magnitude too small to reach the ceiling approximates to 0/1, and 0 is a different
    // number: 1e-30 kg is not no mass at all.
    if numer == 0 && n != 0.0 {
        return None;
    }
    if denom == 1 {
        return Some(numer.to_string());
    }
    let whole = numer / denom;
    if !mixed || whole == 0 {
        return Some(format!("{}/{}", numer, denom));
    }
    Some(format!("{} {}/{}", whole, (numer % denom).abs(), denom))
}

/// The fraction a decimal exponent stands for: the simplest one within 16 ulps of `x`.
///
/// Computing an exponent leaves debris -- `1/3.7` is 0.27027027027027023, an ulp short of 10/37 -- and the exact ratio of
/// that double is `153183660794917/566779544941193`, which no round trip gets back to `m`. A fraction that close is the
/// same number at the precision the exponent had, so the short one is the honest reading. `None` when no fraction that
/// fits in 64 bits is that close (`inf`, NaN, `1e30`, `1e-300`): what that means is the caller's to say.
fn exponent_fraction(x: f64) -> Option<Rational64> {
    if !x.is_finite() {
        return None;
    }
    let target = x.abs();
    // ponytail: 16 ulps of slack -- `3.7 - 4.1` lands 10 from 2/5. A decimal meant as a short fraction that still comes
    // back long wants more; one that is another number (`0.3333333333333` is hundreds from 1/3) wants less.
    let tolerance = 16.0 * f64::EPSILON * target;
    // The convergents n/d of the continued fraction of `target`: the first within the tolerance is the simplest.
    let (mut n0, mut d0, mut n1, mut d1) = (0_i128, 1_i128, 1_i128, 0_i128);
    let mut rest = target;
    for _ in 0..64 {
        let a = rest.floor() as i128; // saturates, and the checked steps below refuse what it overflows
        let n = a.checked_mul(n1)?.checked_add(n0)?;
        let d = a.checked_mul(d1)?.checked_add(d0)?;
        let (num, den) = (i64::try_from(n).ok()?, i64::try_from(d).ok()?);
        if (num as f64 / den as f64 - target).abs() <= tolerance {
            return Some(Rational64::new(if x < 0.0 { -num } else { num }, den));
        }
        (n0, d0, n1, d1) = (n1, d1, n, d);
        rest = (rest - rest.floor()).recip();
    }
    None
}

/// A number as an error message quotes it: an integer without a decimal point (`0`, `100`), anything else as
/// [`format_float`] writes it.
fn short_number(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format_float(n)
    }
}

/// `n` as the display rules in force write it ([`crate::settings::DisplayRules`], `[Settings]
/// display_significant_digits`, `display_scientific_below` and `display_scientific_from`): scientific notation outside
/// the decimal range, the shortest round-trip decimal or its rounding to the significant digits otherwise.
pub fn format_float(n: f64) -> String {
    format_float_with(n, &crate::settings::display_rules())
}

/// [`format_float`] under the given rules, so that a caller formatting several numbers reads the rules once.
fn format_float_with(n: f64, rules: &crate::settings::DisplayRules) -> String {
    if n == 0.0 {
        return "0.0".to_string();
    }
    // `NaN` has no `.` and no `e`, so the `.0` below made it `NaN.0` (audit T20); the infinities are `{:e}` ones
    if n.is_nan() {
        return "NaN".to_string();
    }
    let abs_n = n.abs();
    if rules.is_scientific(n) {
        format!("{:e}", n)
    } else {
        // `{}` prints the shortest string that round-trips the f64, which is honest but
        // unreadable once a conversion has left rounding debris: 25 m/s => km/h comes out
        // as 89.99999999999999. An f64 carries 15 decimal digits exactly and the debris
        // always lands past them, so round to `display_significant_digits` (15 by default)
        // significant digits, at most 17 decimal places, and keep the result only when it
        // is genuinely shorter.
        let digits = rules.significant_digits as i32;
        let s = {
            let exact = format!("{}", n);
            let rounded = format!("{:.*}", (digits - (abs_n.log10().floor() as i32 + 1)).clamp(0, 17) as usize, n);
            let trimmed = if rounded.contains('.') {
                rounded.trim_end_matches('0').trim_end_matches('.').to_string()
            } else {
                rounded
            };
            if trimmed.len() < exact.len() && trimmed.parse::<f64>().is_ok() {
                trimmed
            } else {
                exact
            }
        };
        if !s.contains('.') && !s.contains('e') && !s.contains('E') {
            format!("{}.0", s)
        } else {
            s
        }
    }
}

/// The base-10 exponent of `x`'s leading (most significant) digit -- `1` for `40.02`, `-1`
/// for `0.981`, `0` for `1.0`.
fn magnitude_exponent(x: f64) -> i32 {
    x.abs().log10().floor() as i32
}

/// 10^n as the double nearest to it, the same on every platform. `f64::powi` is not correctly rounded: from 10^23 (the
/// first power of ten a double cannot hold exactly) it multiplies, and the answer is off by an ulp on some platforms
/// and not on others, so `round(5e300, -301)` was `1e301` on Windows and `0.0` on Linux. A power of ten up to 10^22 is
/// exact; any other is read from its decimal text, which the standard library rounds correctly (10^400 is infinity).
fn pow10(n: i32) -> f64 {
    const EXACT: [f64; 23] = [
        1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16, 1e17, 1e18, 1e19, 1e20,
        1e21, 1e22,
    ];
    if let Some(&power) = usize::try_from(n).ok().and_then(|i| EXACT.get(i)) {
        return power;
    }
    format!("1e{n}").parse().unwrap_or(f64::INFINITY)
}

/// Rounds `x` to `decimal_places` digits after the decimal point, ties away from zero. Negative rounds to a power
/// of ten instead (`-1` rounds to the nearest ten).
///
/// It never overflows: a finite `x` never gives `NaN` or infinity. A place `x` has no digit at is left as it is: one
/// finer than its last digit (`x * 10^d` not finite, or at least 2^53, where every double is a whole number), and,
/// for a negative place, one where `x / 10^-d` is at least 2^53 (`round(1.2345e23, -1)`: dividing and multiplying
/// back moved it by an ulp). A place above every digit (`10^-d` not finite) gives 0; a rounding the double cannot hold
/// (`1.7e308` to a multiple of `1e308`) leaves `x`. Otherwise a negative place divides by `10^-d` and multiplies back,
/// which is exact where multiplying by the inexact `10^d` was not (`round(123456.789, -2)` is exactly 123500). A
/// non-finite `x` is returned unchanged. It was `(x * 10^d).round() / 10^d`, which made `round(1.5, 400)` NaN.
pub fn round_to_decimal_place(x: f64, decimal_places: i32) -> f64 {
    const WHOLE: f64 = 9_007_199_254_740_992.0; // 2^53
    if !x.is_finite() {
        return x;
    }
    if decimal_places >= 0 {
        let factor = pow10(decimal_places);
        let scaled = x * factor;
        if !scaled.is_finite() || scaled.abs() >= WHOLE {
            return x;
        }
        return scaled.round() / factor;
    }
    let divisor = decimal_places.checked_neg().map_or(f64::INFINITY, pow10);
    if !divisor.is_finite() {
        return 0.0;
    }
    let scaled = x / divisor;
    if scaled.abs() >= WHOLE {
        return x;
    }
    let rounded = scaled.round() * divisor;
    if rounded.is_finite() { rounded } else { x }
}

/// Rounds `x` to `sig_figs` significant figures.
fn round_to_sig_figs(x: f64, sig_figs: u32) -> f64 {
    if x == 0.0 {
        return 0.0;
    }
    round_to_decimal_place(x, (sig_figs as i32 - 1) - magnitude_exponent(x))
}

/// The single leading digit of `x`, once `x` is already a "clean" value at a known order of
/// magnitude (as produced by `round_to_sig_figs`) -- `4` for `40.0`, `1` for `1.0`.
fn leading_digit(x: f64) -> i64 {
    (x.abs() / pow10(magnitude_exponent(x))).round() as i64
}

/// GUM-style correlated rounding: under `[Settings] uncertainty_digits = gum` (the default) the
/// uncertainty gets 1 significant figure, or 2 if that
/// leading digit would be `1` (whether the original value's leading digit already was `1`, or
/// rounding to 1 figure carried a digit over into one -- `0.981` rounds to `1.0` at 1 figure,
/// so this re-checks and uses 2 instead: `0.98`); under `uncertainty_digits = N`, N figures. The mean is then rounded to the same decimal
/// place the (rounded) uncertainty landed on, so it's never shown with more precision than the
/// uncertainty justifies. `sig_figs_override` (`@precision(N)`), when given, replaces the setting
/// with a fixed count.
///
/// An exact value (`std_dev <= 0.0`) and an extreme magnitude (one `format_float` writes in
/// scientific notation: the same [`crate::settings::DisplayRules`], read once) both pass through to `format_float` untouched -- this is a
/// normal-range display convenience, not a replacement for existing non-finite/extreme-value
/// handling.
pub fn gum_round(mean: f64, std_dev: f64, sig_figs_override: Option<u32>) -> (String, String) {
    let rules = crate::settings::display_rules();
    if std_dev <= 0.0 || !std_dev.is_finite() || !mean.is_finite() || rules.is_scientific(std_dev) || rules.is_scientific(mean) {
        return (format_float_with(mean, &rules), format_float_with(std_dev, &rules));
    }
    let sig_figs = match (sig_figs_override, rules.uncertainty_digits) {
        (Some(n), _) => n.max(1),
        (None, crate::settings::UncertaintyDigits::Figures(n)) => n,
        (None, crate::settings::UncertaintyDigits::Gum) => {
            let one_fig = round_to_sig_figs(std_dev, 1);
            if leading_digit(one_fig) == 1 { 2 } else { 1 }
        }
    };
    let rounded_std = round_to_sig_figs(std_dev, sig_figs);
    let decimal_places = (sig_figs as i32 - 1) - magnitude_exponent(rounded_std);
    let rounded_mean = round_to_decimal_place(mean, decimal_places);
    let show_decimals = decimal_places.max(0) as usize;
    (format!("{:.*}", show_decimals, rounded_mean), format!("{:.*}", show_decimals, rounded_std))
}

impl std::fmt::Display for Quantity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.to_string_with_precision(None))
    }
}

impl Quantity {
    /// The magnitude, its standard uncertainty and the unit symbol that a reader of this quantity is
    /// shown, as one consistent triple. Multiplying or dividing quantities can produce an anonymous
    /// (unnamed) compound unit whose scale isn't 1.0 (e.g. Ohm * milliamp). There's no literal symbol
    /// for such a unit, so the scale is folded into the value and the uncertainty and the unit is
    /// written in canonical (scale-1) terms: `2 m * 3 km` is `6000.0 m^2`, not the raw `6` that the
    /// stored value holds next to the scale-less symbol `m^2`. Anything that hands a quantity's
    /// number and unit to other code (the Java and WASM bindings) has to take them from here, or from
    /// `Display`, and not from `value` and `unit` separately.
    pub fn display_parts(&self) -> (f64, f64, String) {
        if let Some(scale) = self.folded_scale() {
            let canonical_unit = self.unit.clone().with_unit_scale();
            (self.canonical_magnitude(), self.value.std_dev() * scale, canonical_unit.__repr__())
        } else {
            (self.value.mean(), self.value.std_dev(), self.unit.__repr__())
        }
    }

    /// The scale that `display_parts` folds into the magnitude and the uncertainty: that of an anonymous
    /// compound unit, which has no symbol to carry it. `None` for a unit that has a name or a scale of one.
    pub(crate) fn folded_scale(&self) -> Option<f64> {
        (self.unit.display_name.is_none() && (self.unit.scale - 1.0).abs() > 1e-9).then_some(self.unit.scale)
    }

    /// The default `Display` string, or one with `@precision(N)`'s override applied: `N`
    /// significant figures for the uncertainty when this quantity has one (magnitude rounds
    /// to match, same as the default), or `N` plain decimal places on the magnitude when it's
    /// exact (there's no uncertainty to round against).
    pub fn to_string_with_precision(&self, precision_override: Option<u32>) -> String {
        let (val, std_dev, unit_str) = self.display_parts();
        // An uncertainty the user declared has to survive to the output: printing
        // "10.0 m" for `10.0 +/- 0.5 m` throws away the half of the measurement that
        // says how much to trust the other half.
        let val_str = if std_dev > 0.0 {
            let (val_s, std_s) = gum_round(val, std_dev, precision_override);
            format!("{} ± {}", val_s, std_s)
        } else {
            match precision_override {
                Some(n) => format!("{:.*}", n as usize, val),
                None => format_float(val),
            }
        };
        if unit_str.is_empty() || unit_str == "Dimensionless" {
            val_str
        } else {
            format!("{} {}", val_str, unit_str)
        }
    }
}

impl Quantity {
    /// Creates a simple Quantity from a magnitude and a unit expression string (e.g. Quantity::new(10.0, "m/s")).
    pub fn new(mean: f64, unit_expr: &str) -> PhysureResult<Self> {
        let clean_unit = unit_expr.trim().replace(" / ", "/").replace(" * ", "*");
        if clean_unit.is_empty() {
            return Ok(Self::new_scalar(mean, 0.0, crate::units::RationalUnit::dimensionless(), None, None));
        }
        let unit = crate::units::parser::Parser::parse_expression(&clean_unit)?;
        Ok(Self::new_scalar(mean, 0.0, unit, None, None))
    }

    /// A measured scalar.
    ///
    /// `mode` names the backend explicitly; `None` defers to `[Settings] propagation_mode`
    /// in `physure.conf`, which is how PHS gets to honour the file without every call site
    /// having to read it. An exact value stays Gaussian whatever the setting says: there is
    /// no distribution to sample or to place sigma points on, and drawing a thousand
    /// identical samples for every plain number in a script is a cost with nothing behind it.
    ///
    /// `samples: None` draws `[Settings] monte_carlo_samples` (default 1000, see
    /// [`crate::settings::monte_carlo_samples`]).
    ///
    /// **Panics** only when a Rust caller names a Monte Carlo sample count outside 2 to
    /// [`crate::settings::MAX_MONTE_CARLO_SAMPLES`] explicitly (`samples: Some(n)`, see
    /// [`MonteCarloBackend::from_stats`]); the setting can no longer hold such a count, so `samples: None` never
    /// panics. Code that can receive a user's count goes through [`Quantity::try_new_scalar`], which returns the
    /// error instead.
    pub fn new_scalar(mean: f64, std_dev: f64, unit: RationalUnit, mode: Option<&str>, samples: Option<usize>) -> Self {
        Self::try_new_scalar(mean, std_dev, unit, mode, samples).unwrap_or_else(|e| panic!("{e}"))
    }

    /// [`Quantity::new_scalar`], refusing a Monte Carlo sample count below 2 with an error.
    pub fn try_new_scalar(
        mean: f64,
        std_dev: f64,
        unit: RationalUnit,
        mode: Option<&str>,
        samples: Option<usize>,
    ) -> PhysureResult<Self> {
        let resolved = match mode {
            Some(named) => named,
            None if std_dev == 0.0 => "gaussian",
            None => crate::uncertainty::propagation_mode().name(),
        };
        let value = match resolved {
            "monte_carlo" => UncertaintyValue::MonteCarlo(MonteCarloBackend::from_stats(mean, std_dev, samples.unwrap_or_else(crate::settings::monte_carlo_samples))?),
            "unscented"   => UncertaintyValue::Unscented(UnscentedBackend::new_scalar(mean, std_dev)),
            _             => UncertaintyValue::Gaussian(GaussianBackend::new(mean, std_dev)),
        };
        Ok(Quantity { value, unit })
    }

    pub fn from_backend(backend: Box<dyn UncertaintyBackend>, unit: RationalUnit) -> Self {
        Quantity {
            value: UncertaintyValue::Custom(backend),
            unit,
        }
    }

    pub fn from_value(value: UncertaintyValue, unit: RationalUnit) -> Self {
        Quantity { value, unit }
    }

    /// Rescales an uncertainty value by a plain multiplicative constant (mean and std_dev alike),
    /// reusing the existing propagate_mul machinery with a zero-uncertainty scalar.
    fn scale_value(value: &UncertaintyValue, factor: f64) -> PhysureResult<UncertaintyValue> {
        // Multiplying by one is not free: the unscented backend rebuilds its sigma points
        // from (mean, std_dev) and the Monte Carlo backend allocates a second array, so an
        // identity rescale would quietly resample a value that nobody asked to change.
        if factor == 1.0 {
            return Ok(value.clone());
        }
        // `exact`, not `new`: a conversion factor is not a measurement, so it must not mint a
        // source id. Minting one would leave a term that never cancels, and `x - x.to("cm")`
        // would stop coming out at zero.
        value.propagate_mul(&UncertaintyValue::Gaussian(GaussianBackend::exact(factor)))
    }

    /// Divides an uncertainty value by an exact constant, the inverse of `scale_value`. It is
    /// not the same as multiplying by the reciprocal.
    fn unscale_value(value: &UncertaintyValue, divisor: f64) -> PhysureResult<UncertaintyValue> {
        if divisor == 1.0 {
            return Ok(value.clone());
        }
        value.propagate_div(&UncertaintyValue::Gaussian(GaussianBackend::exact(divisor)))
    }

    /// Shifts an uncertainty value by an exact additive constant. A zero point carries no
    /// uncertainty of its own, so `exact` is used for the same reason as in `scale_value`:
    /// minting a source id here would leave a term that never cancels.
    fn shift_value(value: &UncertaintyValue, offset: f64) -> PhysureResult<UncertaintyValue> {
        if offset == 0.0 {
            return Ok(value.clone());
        }
        value.propagate_add(&UncertaintyValue::Gaussian(GaussianBackend::exact(offset)))
    }

    pub fn add(&self, other: &Quantity) -> PhysureResult<Quantity> {
        if self.unit.is_logarithmic() || other.unit.is_logarithmic() {
            return self.combine_levels(other, false);
        }
        // An absolute temperature (degC, degF) is a point on an interval scale, not a
        // quantity to add to: `combine_with_point` says what can be done with one.
        if self.unit.is_affine() || other.unit.is_affine() {
            return self.combine_with_point(other, false);
        }
        if !self.unit.same_dimensions(&other.unit) {
            return Err(PhysureError::UnitMismatch {
                expected: self.unit.__repr__(),
                actual: other.unit.__repr__(),
            });
        }
        // an interval plus a point is a point, written in the point's unit as `5 delta_degC + 20 degC` is in degC
        if self.unit.is_interval() && other.unit.is_point() {
            return other.add(self);
        }
        let other_value = if self.unit.scale != other.unit.scale {
            Self::scale_value(&other.value, other.unit.ratio_to(&self.unit))?
        } else {
            other.value.clone()
        };
        let new_value = self.value.propagate_add(&other_value)?;
        Ok(Quantity { value: new_value, unit: self.unit.sum_unit(&other.unit, false) })
    }

    pub fn sub(&self, other: &Quantity) -> PhysureResult<Quantity> {
        if self.unit.is_logarithmic() || other.unit.is_logarithmic() {
            return self.combine_levels(other, true);
        }
        if self.unit.is_affine() || other.unit.is_affine() {
            return self.combine_with_point(other, true);
        }
        if !self.unit.same_dimensions(&other.unit) {
            return Err(PhysureError::UnitMismatch {
                expected: self.unit.__repr__(),
                actual: other.unit.__repr__(),
            });
        }
        let other_value = if self.unit.scale != other.unit.scale {
            Self::scale_value(&other.value, other.unit.ratio_to(&self.unit))?
        } else {
            other.value.clone()
        };
        let new_value = self.value.propagate_sub(&other_value)?;
        Ok(Quantity { value: new_value, unit: self.unit.sum_unit(&other.unit, true) })
    }

    pub fn mul(&self, other: &Quantity) -> PhysureResult<Quantity> {
        if self.unit.is_affine() || other.unit.is_affine() {
            return self.scale_or_absolute(other, false);
        }
        let new_value = self.value.propagate_mul(&other.value)?;
        let new_unit = self.unit.try_mul(&other.unit)?;
        RationalUnit::refuse_logarithmic_compound(&[&self.unit, &other.unit], &new_unit)?;
        Ok(Quantity { value: new_value, unit: new_unit })
    }

    pub fn div(&self, other: &Quantity) -> PhysureResult<Quantity> {
        if self.unit.is_affine() || other.unit.is_affine() {
            return self.scale_or_absolute(other, true);
        }
        let new_value = self.value.propagate_div(&other.value)?;
        let new_unit = self.unit.try_div(&other.unit)?;
        RationalUnit::refuse_logarithmic_compound(&[&self.unit, &other.unit], &new_unit)?;
        Ok(Quantity { value: new_value, unit: new_unit })
    }

    pub fn pow(&self, exponent: f64) -> PhysureResult<Quantity> {
        if self.unit.is_affine() {
            return self.to_delta()?.pow(exponent);
        }
        let m = self.value.mean();
        // `powf` computes a negative base via `exp(exponent * ln(base))`, which is only
        // defined for a positive base -- so a negative base with a fractional exponent
        // (`(-4)^0.5`) comes back NaN even where a real answer exists (e.g. the real cube
        // root of -8), and quietly handing that NaN back is the confident-wrong-answer this
        // library exists to prevent. An integer exponent stays exact (`(-2)^3 = -8`).
        if m < 0.0 && exponent.fract() != 0.0 {
            return Err(PhysureError::DomainError(format!(
                "{m}^{exponent} cannot be computed for a negative base with a non-integer exponent"
            )));
        }
        // Zero has no negative power (`0^-1` is `1/0`); it used to come back as an infinite quantity.
        if m == 0.0 && exponent < 0.0 {
            return Err(PhysureError::DomainError(format!("{m}^{exponent} is undefined: zero has no negative power")));
        }
        // An exponent that is no fraction (`inf`, NaN, `1e30`, `1e-300`) cannot be applied to a unit. Reading it as zero
        // dropped the unit (`(2 m)^1e30` was a bare `inf`); a base without dimensions has none to drop.
        let exp_r = match exponent_fraction(exponent) {
            Some(exp_r) => exp_r,
            None if self.unit.dimensions.is_empty() => Rational64::new(0, 1),
            None => {
                return Err(PhysureError::DomainError(format!(
                    "the exponent {exponent} cannot be applied to a unit: it is not a finite fraction that fits in 64 bits"
                )))
            }
        };
        let new_value = self.value.propagate_pow(exponent)?;
        let new_unit = self.unit.try_pow(exp_r)?;
        RationalUnit::refuse_logarithmic_compound(&[&self.unit], &new_unit)?;
        Ok(Quantity { value: new_value, unit: new_unit })
    }

    /// Relabels this quantity with a different unit, keeping the magnitude and the full
    /// uncertainty backend (lineage, Monte Carlo draws, ...) exactly as they are.
    ///
    /// This is not a conversion -- `5` relabeled to `m` is `5 m`, not `5` rescaled by some
    /// factor into `m`. It exists for the one place that legitimately needs to *assign* a
    /// unit to a bare number rather than convert an already-dimensioned one: a PHS function
    /// parameter declared `(x: m)` under `@implicit_units`, called with a plain `5`.
    pub fn with_unit(&self, unit: RationalUnit) -> Quantity {
        Quantity { value: self.value.clone(), unit }
    }

    pub fn sqrt(&self) -> PhysureResult<Quantity> {
        let m = self.value.mean();
        if m < 0.0 {
            return Err(PhysureError::DomainError(format!(
                "sqrt of a negative value ({m}) is undefined for real numbers"
            )));
        }
        self.pow(0.5)
    }

    /// Folding the magnitude to its absolute value moves where the measurement sits, not how
    /// well it is known, so the unit and the standard deviation both carry over untouched.
    pub fn abs(&self) -> PhysureResult<Quantity> {
        let new_value = self.value.propagate_function("abs")?;
        Ok(Quantity { value: new_value, unit: self.unit.clone() })
    }

    /// Moves the mean to the integer below it without touching anything else.
    ///
    /// Flooring is a statement about where the measurement sits, not about how well it is
    /// known, so the unit and the standard deviation both survive.
    pub fn floor(&self) -> PhysureResult<Quantity> {
        self.shift_mean_to(self.value.mean().floor())
    }

    /// The `floor` counterpart: the integer above the mean, same unit, same uncertainty.
    pub fn ceil(&self) -> PhysureResult<Quantity> {
        self.shift_mean_to(self.value.mean().ceil())
    }

    /// The integer part of the mean (towards zero: `floor` above zero, `ceil` below), same unit, same
    /// uncertainty and sources.
    pub fn trunc(&self) -> PhysureResult<Quantity> {
        self.shift_mean_to(self.value.mean().trunc())
    }

    /// The mean rounded to `decimal_places` ([`round_to_decimal_place`]: ties away from zero, never `NaN` or
    /// infinity), everything else kept as `floor` keeps it: the unit, the uncertainty and its sources, so the degrees
    /// of freedom and the correlation with the unrounded value survive. Rebuilding the quantity from its mean and
    /// standard deviation minted a new source and lost them (`dof(round(from_samples(..), 1))` was infinite).
    pub fn round(&self, decimal_places: i32) -> PhysureResult<Quantity> {
        self.shift_mean_to(round_to_decimal_place(self.value.mean(), decimal_places))
    }

    /// Slides the whole distribution so its mean lands on `target`.
    ///
    /// The shift is applied as an addition of an exact constant rather than by rebuilding
    /// the quantity, because that is the only form that keeps a Monte Carlo cloud or a set
    /// of sigma points intact. Rounding each sample instead would be worse than rebuilding:
    /// every sample of `9.81 ± 0.05` floors to 9, so the result would come back with a
    /// standard deviation of zero — an uncertain measurement printed as if it were exact.
    fn shift_mean_to(&self, target: f64) -> PhysureResult<Quantity> {
        let offset = UncertaintyValue::Gaussian(GaussianBackend::exact(target - self.value.mean()));
        let new_value = self.value.propagate_add(&offset)?;
        Ok(Quantity { value: new_value, unit: self.unit.clone() })
    }

    pub fn sin(&self) -> PhysureResult<Quantity> {
        self.trig("sin")
    }

    pub fn cos(&self) -> PhysureResult<Quantity> {
        self.trig("cos")
    }

    pub fn tan(&self) -> PhysureResult<Quantity> {
        self.trig("tan")
    }

    /// The secant, 1/cos x, of an angle or a dimensionless value read as radians.
    pub fn sec(&self) -> PhysureResult<Quantity> {
        self.reciprocal_trig("sec", "cos")
    }

    /// The cosecant, 1/sin x. `csc(0)` is an error, not infinity.
    pub fn csc(&self) -> PhysureResult<Quantity> {
        self.reciprocal_trig("csc", "sin")
    }

    /// The cotangent, 1/tan x. `cot(0)` is an error, not infinity.
    pub fn cot(&self) -> PhysureResult<Quantity> {
        self.reciprocal_trig("cot", "tan")
    }

    /// `func` as the reciprocal of `base`, composed from the existing kernels: the argument is
    /// read as an angle exactly as `sin` reads it, `base` is applied, and the power `-1` gives
    /// the reciprocal. Composition keeps the derivative (and the correlations) right in every
    /// propagation model without a new entry in the per-function tables, which fall through to
    /// the identity for a name they do not know.
    ///
    /// A zero denominator is the pole of `func`: it is reported as a domain error naming the
    /// function and the point rather than answered with infinity. A floating-point π/2 is not a
    /// pole (cos of it is 6e-17), so `sec(pi/2)` is a huge finite number, like `tan(pi/2)`.
    fn reciprocal_trig(&self, func: &str, base: &str) -> PhysureResult<Quantity> {
        let radians = self.as_radians(func)?;
        let denominator = radians.propagate_function(base)?;
        if denominator.mean() == 0.0 {
            return Err(PhysureError::DomainError(format!("{func} of {} is undefined", radians.mean())));
        }
        let new_value = denominator.propagate_pow(-1.0)?;
        Ok(Quantity { value: new_value, unit: RationalUnit::dimensionless() })
    }

    /// A trigonometric function takes an angle and returns a pure ratio.
    ///
    /// Two arguments are admissible: an angle, which is converted to radians by its own
    /// scale (that scale is defined against the radian, so it is exactly the degrees →
    /// radians factor for `deg`), and a dimensionless value, which is read as radians —
    /// the same reading a bare number gets. A length or a mass is a dimensional error:
    /// `sin(9.81 m/s^2)` has no meaning, and quietly answering -0.379 for it is the
    /// confident wrong answer this library exists to prevent.
    ///
    /// The result is dimensionless, and the uncertainty rides through the core's derivative
    /// propagation (σ_sin = |cos x|·σ_x), which is also what keeps a Monte Carlo or
    /// unscented value from being flattened into a Gaussian on the way out.
    fn trig(&self, func: &str) -> PhysureResult<Quantity> {
        let radians = self.as_radians(func)?;
        let new_value = radians.propagate_function(func)?;
        Ok(Quantity { value: new_value, unit: RationalUnit::dimensionless() })
    }

    /// This quantity's value in radians, or an error if it is not an angle at all.
    fn as_radians(&self, func: &str) -> PhysureResult<UncertaintyValue> {
        self.refuse_level(func)?;
        if !self.unit.dimensions.is_empty() && !self.unit.same_dimensions(&RationalUnit::base("rad")) {
            return Err(PhysureError::Generic(format!(
                "{func} expects an angle or a dimensionless value, got '{}'",
                self.unit.__repr__()
            )));
        }
        // Folding in the scale is what turns `90 deg` into π/2 and `50 %` into 0.5; for a
        // plain radian or a bare dimensionless value the factor is 1.0 and nothing moves.
        Self::scale_value(&self.value, self.unit.scale)
    }

    pub fn exp(&self) -> PhysureResult<Quantity> {
        self.transcendental("exp", "exp")
    }

    /// The error function. Like `exp`, it is a power series in its argument, so the argument
    /// must be dimensionless; an angle is refused.
    pub fn erf(&self) -> PhysureResult<Quantity> {
        self.transcendental("erf", "erf")
    }

    /// The natural logarithm. The core calls it `log`; PHS and the rest of the world call
    /// that one `ln`, so the name is translated here rather than at every call site.
    pub fn ln(&self) -> PhysureResult<Quantity> {
        self.transcendental("ln", "log")
    }

    /// The base-10 logarithm, obtained from the natural one: log10 x = ln x / ln 10.
    /// Dividing by an exact constant is a plain rescale, so the relative uncertainty — and
    /// the backend — come through unchanged, which no separate log10 kernel would give us.
    pub fn log10(&self) -> PhysureResult<Quantity> {
        let natural = self.transcendental("log", "log")?;
        let value = Self::scale_value(&natural.value, std::f64::consts::LN_10.recip())?;
        Ok(Quantity { value, unit: natural.unit })
    }

    /// Applies a transcendental function to a dimensionless magnitude.
    ///
    /// `exp`, `ln` and `log` are power series in their argument: `1 + x + x²/2 + …` can only
    /// be summed when every term carries the same unit, which is to say when `x` carries
    /// none. `ln(5 m)` is a physics error, so it is reported as one instead of being
    /// computed from the bare number 5.
    fn transcendental(&self, name: &str, core_func: &str) -> PhysureResult<Quantity> {
        self.refuse_level(name)?;
        if !self.unit.dimensions.is_empty() {
            return Err(PhysureError::Generic(format!(
                "{name} expects a dimensionless value, got '{}'",
                self.unit.__repr__()
            )));
        }
        // A dimensionless unit can still carry a scale (`%`, `ppm`), and the series is in
        // the pure ratio: ln(50 %) has to be ln(0.5), not ln(50).
        let magnitude = Self::scale_value(&self.value, self.unit.scale)?;
        // `exp` is defined everywhere; `ln`/`log10` (both routed here as `core_func == "log"`)
        // are not defined at or below zero -- `ln(0)` silently answering `-inf` and `ln(-5)`
        // answering `NaN` are exactly the confident-wrong-answer this library exists to
        // prevent, so both are reported as errors instead.
        if core_func == "log" && magnitude.mean() <= 0.0 {
            return Err(PhysureError::DomainError(format!(
                "{name} of a non-positive value ({}) is undefined for real numbers",
                magnitude.mean()
            )));
        }
        let new_value = magnitude.propagate_function(core_func)?;
        Ok(Quantity { value: new_value, unit: RationalUnit::dimensionless() })
    }

    pub fn approx_eq(&self, other: &Quantity, rel_tol: f64, abs_tol: f64) -> bool {
        if !self.unit.same_dimensions(&other.unit) {
            return false;
        }
        if let Some((a, b, scale)) = self.range_safe_pair(other) {
            // the absolute floor is in canonical units; here the operands are in `other`'s (a level has no absolute floor)
            return a == b || (a.is_finite() && b.is_finite() && (a - b).abs() <= (abs_tol / scale).max(rel_tol * a.abs().max(b.abs())));
        }
        let self_mag = self.canonical_magnitude();
        let other_mag = other.canonical_magnitude();
        let diff = (self_mag - other_mag).abs();
        let tol = abs_tol.max(rel_tol * self_mag.abs().max(other_mag.abs()));
        diff <= tol
    }

    /// The canonical magnitudes of two quantities that a comparison may set side by side: absolute kelvin for a
    /// temperature point, the plain ratio for a level, base SI otherwise. They are not converted to either operand's
    /// unit: converting K to degC cancels, so `0.01 degC == 273.16 K` and its mirror disagreed.
    ///
    /// The rule, the one every comparison of PHS and of the bindings goes through:
    /// * different dimensions are an error rather than `false`: `5 m > 2 s` has no answer;
    /// * **a zero needs a unit**: a plain `0` has no dimension, so `x > 0` with `x` in metres is the error above. Zeros
    ///   of different scales are different values (0 degC is 273.15 K, 0 dB is a ratio of 1), and only the unit says
    ///   which one is meant: `x > 0 m`. An angle is a dimension here in every angle mode (`1 rad > 0` is an error);
    /// * **a level** (`dB`, `pH`, ...) and a dimensionless value that is not a level have no comparison: whether `100`
    ///   is a ratio, a power ratio or 100 dB is a convention nothing written states. Two levels compare by the ratios
    ///   they stand for, and a level with a dimension compares with a linear quantity of that dimension;
    /// * a dimensionless quantity that is not a level, in any unit (a plain number, `unity`, `%`, `ppm`), compares with
    ///   plain numbers by its ratio: `50 % == 0.5`, `1 % > 0`;
    /// * **a temperature point and a temperature interval** have no comparison (`5 delta_degC < 20 degC` has no answer,
    ///   [`RationalUnit::point_against_interval`]); point with point (`20 degC > 10 K`) and interval with interval do.
    pub fn comparable_magnitudes(&self, other: &Quantity) -> PhysureResult<(f64, f64)> {
        if let Some(message) = self.incomparability(other) {
            return Err(message);
        }
        Ok(self.range_safe_pair(other).map(|(a, b, _)| (a, b)).unwrap_or_else(|| (self.canonical_magnitude(), other.canonical_magnitude())))
    }

    /// The two operands of a comparison with the same ratio as their canonical magnitudes, for when those cannot be
    /// formed: `1e307 km` is `inf` in metres and `1e-310 fm` is `0`, so distinct values would compare equal (the
    /// crucible's `compare-large-*`, `assert-distinct-*`). The first is scaled into the second's unit (a level into
    /// the ratio of the two levels, the second then being 1), where nothing overflows unless the two really are that
    /// far apart. Also the scale that unit stands for, to bring an absolute tolerance along (infinite for a level, which
    /// has none). `None` when the canonical magnitudes are intact, so every ordinary comparison is unchanged.
    fn range_safe_pair(&self, other: &Quantity) -> Option<(f64, f64, f64)> {
        let intact = |q: &Quantity| {
            let c = q.canonical_magnitude();
            c.is_normal() || (c == 0.0 && q.unit.log.is_none() && q.value.mean() == 0.0)
        };
        if intact(self) && intact(other) {
            return None;
        }
        let (a, b) = (self.value.mean(), other.value.mean());
        match (self.unit.log, other.unit.log) {
            (None, None) if self.unit.offset == 0.0 && other.unit.offset == 0.0 => {
                let r = self.unit.scale / other.unit.scale;
                r.is_normal().then_some((a * r, b, other.unit.scale))
            }
            (Some(la), Some(lb)) => Some(((la.reference / lb.reference) * 10f64.powf(a / la.factor - b / lb.factor), 1.0, f64::INFINITY)),
            _ => None,
        }
    }

    /// Why `self` and `other` have no comparison ([`Quantity::comparable_magnitudes`]), `None` when they have one.
    fn incomparability(&self, other: &Quantity) -> Option<PhysureError> {
        let ratio = |q: &Quantity| q.unit.dimensions.is_empty() && !q.unit.is_logarithmic();
        let level = |q: &Quantity| q.unit.is_logarithmic() && q.unit.dimensions.is_empty();
        // `with` is the operand that carries the unit, `plain` the one written without
        let (with, plain) = if ratio(other) && !ratio(self) { (self, other) } else { (other, self) };
        if ratio(plain) && !ratio(with) {
            let zero = plain.value.mean() == 0.0;
            // a level that has lost its name to an arithmetic step still says what it is
            let named = with.unit.__repr__();
            let unit = if named.is_empty() { "<its unit>".to_string() } else { named.clone() };
            let with_text = if named.is_empty() && with.unit.is_logarithmic() { format!("the level {with}") } else { format!("{with}") };
            let plain_text = if plain.unit.is_plain_number() {
                format!("the plain number {}", short_number(plain.value.mean()))
            } else {
                format!("{plain}")
            };
            if zero {
                return Some(PhysureError::Generic(format!(
                    "cannot compare {with_text} with {plain_text}: a zero needs a unit, write `x > 0 {unit}` (for a temperature \
                     point or a level, each scale's zero is a different value: 0 degC is 273.15 K, 0 dB is a ratio of 1)"
                )));
            }
            if level(with) {
                return Some(PhysureError::Generic(format!(
                    "cannot compare {with_text} with {plain_text}: write the level with its unit (`x > {} {unit}`) or \
                     compare the ratio explicitly (`(x => unity) > {}`)",
                    short_number(with.value.mean()),
                    short_number(plain.canonical_magnitude())
                )));
            }
            if !with.unit.same_dimensions(&plain.unit) {
                return Some(PhysureError::Generic(format!(
                    "cannot compare {with_text} with {plain_text}: a number compared with a quantity needs a unit, write `x > {} {unit}`",
                    short_number(plain.value.mean())
                )));
            }
        }
        if !self.unit.same_dimensions(&other.unit) {
            return Some(PhysureError::UnitMismatch { expected: self.unit.__repr__(), actual: other.unit.__repr__() });
        }
        if self.unit.point_against_interval(&other.unit) {
            return Some(self.point_against_interval(other));
        }
        None
    }

    /// The error of a temperature point compared with a temperature interval, point first. Out of line: the comparison
    /// is hot, and its message is not.
    #[cold]
    #[inline(never)]
    fn point_against_interval(&self, other: &Quantity) -> PhysureError {
        let (point, interval) = if self.unit.is_point() { (self, other) } else { (other, self) };
        PhysureError::Generic(point_against_interval_message(&point.to_string(), &interval.to_string()))
    }

    /// The error of this quantity converted between a temperature point and a temperature interval. Out of line, as
    /// the comparison's.
    #[cold]
    #[inline(never)]
    fn point_interval_conversion(&self, target: &RationalUnit) -> PhysureError {
        PhysureError::Generic(point_interval_conversion_message(&self.to_string(), &target.__repr__(), self.unit.is_point()))
    }

    /// PHS `<`, `>`, `<=`, `>=`, `==` and `!=` (`≤`, `≥`, `≠` too) of two quantities: `==` is [`Quantity::phs_eq`],
    /// `!=` its negation, the order is that of the canonical magnitudes; operands without a comparison are an error
    /// ([`Quantity::comparable_magnitudes`]). This is what transpiled code calls, so that it answers what the
    /// interpreter answers.
    pub fn phs_compare(&self, other: &Quantity, op: &str) -> PhysureResult<bool> {
        match op {
            "==" => self.phs_eq(other),
            "!=" | "≠" => self.phs_eq(other).map(|equal| !equal),
            "<" | ">" | "<=" | ">=" | "≤" | "≥" => {
                let (a, b) = self.comparable_magnitudes(other)?;
                Ok(match op {
                    "<" => a < b,
                    ">" => a > b,
                    "<=" | "≤" => a <= b,
                    _ => a >= b,
                })
            }
            other => Err(PhysureError::Generic(format!(
                "unknown comparison operator '{other}': expected one of <, >, <=, >=, ==, !="
            ))),
        }
    }

    /// PHS equality, the one definition the interpreter, `assert(a, b)` and the bindings share: the canonical
    /// magnitudes ([`Quantity::comparable_magnitudes`]) agree within [`EQ_REL`] of the larger. Symmetric and
    /// independent of the units the operands are written in; the uncertainty is not compared (a `±` comparison is
    /// written `x == t ± k sigma`).
    ///
    /// Consequences of any tolerance, documented rather than hidden: `==` is not transitive, and a relative bound
    /// never accepts a difference against an exact zero (`cos(90 deg) == 0` is false: compare `abs(x)` with an
    /// explicit tolerance instead).
    pub fn phs_eq(&self, other: &Quantity) -> PhysureResult<bool> {
        let (a, b) = self.comparable_magnitudes(other)?;
        Ok(within_relative(a, b, EQ_REL))
    }

    /// PHS `≈` with the relative tolerance `rel`: `|a - b| <= rel * max(|a|, |b|)` on the canonical magnitudes, the
    /// gate and the non-finite rule of [`Quantity::phs_eq`]. There is no absolute floor (it would depend on the
    /// unit). Both zero is true; exactly one zero is an error, since no relative tolerance can say how close to zero
    /// is close. `rel` must be finite and in `(0, 1)`.
    pub fn phs_approx(&self, other: &Quantity, rel: f64) -> PhysureResult<bool> {
        if !(rel.is_finite() && rel > 0.0 && rel < 1.0) {
            return Err(PhysureError::Generic(format!(
                "a relative tolerance is a finite number between 0 and 1 (exclusive), not {rel}"
            )));
        }
        let (a, b) = self.comparable_magnitudes(other)?;
        if (a == 0.0) != (b == 0.0) {
            return Err(PhysureError::Generic(
                "`≈` against zero has no relative meaning: compare abs(x) with an explicit tolerance".into(),
            ));
        }
        Ok(within_relative(a, b, rel))
    }

    /// Backing implementation for PHS's `assert(actual, expected)` builtin: passes when the two quantities are equal
    /// by [`Quantity::phs_eq`], so `assert(a, b)` and `assert(a == b)` cannot disagree. It used its own tolerances
    /// (relative 1e-9 or absolute 1e-12 in base SI), which passed `assert(1 fm, 1000 fm)` (audit B11).
    pub fn phs_assert(&self, other: &Quantity) -> PhysureResult<()> {
        match self.phs_eq(other) {
            Ok(true) => Ok(()),
            Ok(false) => Err(PhysureError::AssertionFailed {
                kind: "assert",
                message: format!("{} != {}", self, other),
            }),
            Err(PhysureError::UnitMismatch { .. }) => Err(PhysureError::AssertionFailed {
                kind: "assert",
                message: format!("{} and {} have incompatible dimensions", self, other),
            }),
            // a plain number against a quantity, or a level against a ratio: the comparison says why
            Err(reason) => Err(PhysureError::AssertionFailed { kind: "assert", message: reason.to_string() }),
        }
    }

    /// Backing implementation for PHS's `exact_assert(actual, expected)` builtin: passes
    /// only when both operands carry the literal same unit — aliases like `m`/`meter` still
    /// match, since `RationalUnit`'s `PartialEq` already ignores the display alias — and the
    /// magnitudes are bit-exact. No conversion, no tolerance.
    pub fn phs_exact_assert(&self, other: &Quantity) -> PhysureResult<()> {
        if self.unit == other.unit && self.value.mean().to_bits() == other.value.mean().to_bits() {
            return Ok(());
        }
        Err(PhysureError::AssertionFailed {
            kind: "exact_assert",
            message: format!("{} != {}", self, other),
        })
    }

    /// This quantity's magnitude expressed in canonical base-SI terms (mean * unit.scale +
    /// unit.offset): `20 degC` is 293.15, so that quantities compare by what they stand for.
    pub fn canonical_magnitude(&self) -> f64 {
        match self.unit.log {
            // the coherent value of a level is the ratio it stands for
            Some(log) => log.ratio_of(self.value.mean()),
            None => self.value.mean() * self.unit.scale + self.unit.offset,
        }
    }

    /// This quantity in the coherent unit of its dimensions -- scale 1, no zero point, no level: `2 km` is `2000 m` and
    /// `20 degC` is `293.15 K`, the standard deviation scaled with it. For a host that keeps its units as plain symbols
    /// and has no symbol for a scale of its own.
    pub fn to_coherent(&self) -> PhysureResult<Quantity> {
        self.convert_to(&RationalUnit::new_from_dimensions(self.unit.dimensions.iter().cloned()))
    }

    /// The measurement quoted in the base units it is built from: `2 kΩ` reads
    /// `2000 A^-2 * kg * m^2 * s^-3`. The scale rides into the magnitude, so the physical
    /// value is the same one `Display` prints — only the terms change. This is what `x: base`
    /// spells in PHS.
    pub fn base_display(&self) -> String {
        if self.unit.is_logarithmic() {
            let plain = RationalUnit::new_from_dimensions(self.unit.dimensions.iter().cloned());
            if let Ok(value) = self.convert_to(&plain) {
                return value.base_display();
            }
        }
        let mut base_unit = self.unit.clone().with_unit_scale();
        base_unit.display_name = None;
        let std_dev = self.value.std_dev() * self.unit.scale;
        // read once for both numbers; never rounded by `uncertainty_digits`
        let rules = crate::settings::display_rules();
        let val_str = if std_dev > 0.0 {
            format!("{} ± {}", format_float_with(self.canonical_magnitude(), &rules), format_float_with(std_dev, &rules))
        } else {
            format_float_with(self.canonical_magnitude(), &rules)
        };
        let unit_str = base_unit.base_repr();
        if unit_str.is_empty() {
            val_str
        } else {
            format!("{} {}", val_str, unit_str)
        }
    }

    /// Converts this quantity to an equivalent one expressed in `target`'s unit/scale.
    /// Errors if `target` has different physical dimensions. In `Dimensionless` angle mode it may read `rad` and
    /// `sr` as 1 (see `RationalUnit::convertible_to`); a sum or a comparison never does.
    ///
    /// A temperature point does not convert to a temperature interval, nor an interval to a point
    /// ([`RationalUnit::point_against_interval`]): `20 degC => delta_degC` is refused, `10 K => delta_degC` and
    /// `5 delta_degC => K` are not. The result keeps the kind of this quantity ([`RationalUnit::converted_from`]):
    /// `5 delta_degC => K` is a kelvin interval, `20 degC => K` a kelvin point, `10 K => mK` of unknown kind.
    pub fn convert_to(&self, target: &RationalUnit) -> PhysureResult<Quantity> {
        if !self.unit.convertible_to(target) {
            return Err(PhysureError::UnitMismatch {
                expected: self.unit.__repr__(),
                actual: target.__repr__(),
            });
        }
        if self.unit.point_against_interval(target) {
            return Err(self.point_interval_conversion(target));
        }
        if self.unit.is_logarithmic() || target.is_logarithmic() {
            return self.convert_logarithmic(target);
        }
        // Affine scales (degC, degF) cannot be converted with a single ratio: the zero points
        // are subtracted, not scaled. The conversion is `old * scale + shift`, with the scale
        // and the shift each rounded once from the exact values (`affine_to`).
        if self.unit.is_affine() || target.is_affine() {
            let (scale, shift) = self.unit.affine_to(target);
            let new_value = Self::shift_value(&Self::scale_value(&self.value, scale)?, shift)?;
            return Ok(Quantity { value: new_value, unit: target.converted_from(&self.unit) });
        }
        let ratio = self.unit.ratio_to(target);
        let new_value = Self::scale_value(&self.value, ratio)?;
        Ok(Quantity { value: new_value, unit: target.converted_from(&self.unit) })
    }

    /// What can be done with an absolute temperature (degC, degF) and something else. It is a
    /// point; an interval (delta_celsius..., or a K or degR of unknown kind) moves it, and two points give an interval.
    /// The operands are told apart by [`RationalUnit::is_point`], so a `K` that holds a point (`10 degC => K`) is a
    /// point here too:
    ///
    /// - point + interval and interval + point are a point in the point's scale;
    /// - point - interval is a point, and point - point is an interval, in kelvin (printed `K`, flagged an interval:
    ///   `(20 degC - 10 degC) < 20 degC` has no answer; `20 degC - (10 degC => K)` is 10 K);
    /// - point + point (the sum of two temperatures, `20 degC + (10 degC => K)`) and interval - point have no meaning.
    fn combine_with_point(&self, other: &Quantity, subtract: bool) -> PhysureResult<Quantity> {
        match (self.unit.is_point(), other.unit.is_point(), subtract) {
            (true, true, false) => Err(PhysureError::Generic(format!(
                "cannot add two absolute temperatures ('{}' and '{}'): add an interval to one of them \
                 (the midpoint of T1 and T2 is T1 + (T2 - T1) / 2)",
                self.unit.__repr__(),
                other.unit.__repr__()
            ))),
            (true, true, true) => {
                let mut difference = self.to_delta()?.sub(&other.to_delta()?)?;
                difference.unit.temperature = crate::units::TemperatureKind::Interval;
                Ok(difference)
            }
            (false, true, true) => Err(PhysureError::Generic(format!(
                "cannot subtract the absolute temperature '{}' from '{}', an interval or a kelvin of unknown kind: an \
                 interval minus a point has no meaning (a kelvin converted from a point, `T = 20 degC => K`, is a \
                 point, and a point minus a point is an interval)",
                other.unit.__repr__(),
                self.unit.__repr__()
            ))),
            (true, false, _) => self.shifted_by(other, subtract),
            (false, true, _) => other.shifted_by(self, false),
            (false, false, _) => unreachable!("combine_with_point needs a point"),
        }
    }

    /// This point moved by an interval, in this point's own scale.
    fn shifted_by(&self, interval: &Quantity, subtract: bool) -> PhysureResult<Quantity> {
        let moved = interval.convert_to(&self.unit.to_delta())?;
        let value = if subtract {
            self.value.propagate_sub(&moved.value)?
        } else {
            self.value.propagate_add(&moved.value)?
        };
        Ok(Quantity { value, unit: self.unit.clone() })
    }

    /// Product or quotient where `self` or `other` is an absolute temperature.
    ///
    /// A pure sign mirrors the number in its own scale (`-25 degC` is minus twenty-five, not
    /// minus 298 K). Any other plain number is refused: `2 * 20 degC` is 40 degC on one scale
    /// and 586 K on another, so the answer depends on a choice the caller has not made. A
    /// quantity with dimensions of its own takes the temperature as the absolute one it is
    /// (`R * T`, `T^4`), which is what a product with a temperature means.
    fn scale_or_absolute(&self, other: &Quantity, divide: bool) -> PhysureResult<Quantity> {
        if let Some(mirrored) = self.mirrored_by_sign(other, divide) {
            return mirrored;
        }
        let plain = |q: &Quantity| q.unit.dimensions.is_empty() && !q.unit.is_logarithmic();
        let point = if self.unit.is_affine() { self } else { other };
        if (self.unit.is_affine() && plain(other)) || (other.unit.is_affine() && plain(self)) {
            return Err(PhysureError::Generic(format!(
                "cannot multiply or divide the absolute temperature '{}' by a plain number: the \
                 result depends on the scale (2 * 20 degC is 40 degC on one and 586 K on another); \
                 convert it first (`T => K`) for an absolute temperature, or use an interval",
                point.unit.__repr__()
            )));
        }
        let (a, b) = (self.to_delta()?, other.to_delta()?);
        if divide { a.div(&b) } else { a.mul(&b) }
    }

    /// The temperature mirrored by the pure sign it is multiplied by (`-1 * 25 degC`), when the other is one.
    fn mirrored_by_sign(&self, other: &Quantity, divide: bool) -> Option<PhysureResult<Quantity>> {
        let sign = |q: &Quantity| {
            let exact = q.unit.is_plain_number() && q.value.std_dev() == 0.0;
            exact.then(|| q.value.mean()).filter(|mean| mean.abs() == 1.0)
        };
        if self.unit.is_affine() {
            sign(other).map(|sign| self.mirrored(sign))
        } else if !divide {
            sign(self).map(|sign| other.mirrored(sign))
        } else {
            None
        }
    }

    /// This quantity times a sign, in its own unit.
    fn mirrored(&self, sign: f64) -> PhysureResult<Quantity> {
        Ok(Quantity { value: Self::scale_value(&self.value, sign)?, unit: self.unit.clone() })
    }

    /// A level is the logarithm of a ratio, so a function or a product that reads its number
    /// as a plain magnitude does not apply: `ln(20 dB)` is not `ln(100)`.
    fn refuse_level(&self, operation: &str) -> PhysureResult<()> {
        if self.unit.is_logarithmic() {
            return Err(PhysureError::Generic(format!(
                "{operation} expects a plain ratio, got the level '{}'; convert it first (for example `x => unity`)",
                self.unit.__repr__()
            )));
        }
        Ok(())
    }

    /// The plain ratio this quantity stands for. A level goes through the inverse of its
    /// logarithm and any other unit through its scale (see `LogScale::ratio_of`).
    fn ratio_value(&self) -> PhysureResult<UncertaintyValue> {
        match self.unit.log {
            Some(log) => {
                let exponent = Self::unscale_value(&self.value, log.factor)?;
                let power = exponent.propagate_function("pow10")?;
                Self::scale_value(&power, log.reference)
            }
            None => Self::scale_value(&self.value, self.unit.scale),
        }
    }

    /// Conversion where `self` or `target` is a level: through the ratio both stand for.
    /// A ratio that is not positive has no level (the Python binding, which delegates here, raises `math domain error`).
    fn convert_logarithmic(&self, target: &RationalUnit) -> PhysureResult<Quantity> {
        if self.unit.log == target.log && self.unit.scale == target.scale {
            return Ok(Quantity { value: self.value.clone(), unit: target.clone() });
        }
        let ratio = self.ratio_value()?;
        let value = match target.log {
            Some(log) => {
                let relative = Self::unscale_value(&ratio, log.reference)?;
                if relative.mean() <= 0.0 {
                    return Err(PhysureError::DomainError(format!(
                        "a level needs a positive ratio, got {}",
                        ratio.mean()
                    )));
                }
                Self::scale_value(&relative.propagate_function("log10")?, log.factor)?
            }
            None => Self::unscale_value(&ratio, target.scale)?,
        };
        Ok(Quantity { value, unit: target.clone() })
    }

    /// `10 dB + 20 dB`: levels combine as the quantities they stand for, so the sum is taken
    /// on the ratios and written back as a level (20.41 dB). A level and a plain quantity do
    /// not combine: adding the numbers after converting one would have no meaning.
    fn combine_levels(&self, other: &Quantity, subtract: bool) -> PhysureResult<Quantity> {
        if !(self.unit.is_logarithmic() && other.unit.is_logarithmic()) {
            return Err(PhysureError::Generic(format!(
                "cannot {} a level and a plain quantity ('{}' and '{}'); convert one of them first",
                if subtract { "subtract" } else { "add" },
                self.unit.__repr__(),
                other.unit.__repr__()
            )));
        }
        if !self.unit.same_dimensions(&other.unit) {
            return Err(PhysureError::UnitMismatch {
                expected: self.unit.__repr__(),
                actual: other.unit.__repr__(),
            });
        }
        // the plain quantity both stand for: a ratio for a level of a ratio, a power for a level of one
        let plain = RationalUnit::new_from_dimensions(self.unit.dimensions.iter().cloned());
        let (a, b) = (self.convert_to(&plain)?, other.convert_to(&plain)?);
        let combined = if subtract { a.sub(&b)? } else { a.add(&b)? };
        combined.convert_to(&self.unit)
    }

    /// This quantity restated in its canonical base unit, so that arithmetic is meaningful:
    /// `20 degC` becomes `293.15 K`. A non-affine quantity is returned untouched, which is
    /// every quantity except a temperature written on the Celsius or Fahrenheit scale.
    fn to_delta(&self) -> PhysureResult<Quantity> {
        if !self.unit.is_affine() {
            return Ok(self.clone());
        }
        let mut base = self.unit.to_delta().with_unit_scale();
        // Drop the affine name so the result renders as "K" and not as the scale it came from.
        base.display_name = None;
        self.convert_to(&base)
    }

    /// A spread of `amount` (a standard or an expanded uncertainty) of a measurement like this one, as a quantity of
    /// its own, in this unit. A temperature point (`degC`, `degF`, or a kelvin that holds a point) has a spread that is
    /// a difference of two such points, so it is an interval in kelvin: `0.5` on `degC` is `0.5 K`, not the point
    /// `0.5 degC` (273.65 K), and a point moved by it is a point again (`T - U`, `T + U`).
    pub fn spread(&self, amount: f64) -> PhysureResult<Quantity> {
        if !self.unit.is_point() {
            return Ok(Quantity::new_scalar(amount, 0.0, self.unit.clone(), None, None));
        }
        let delta = Quantity::new_scalar(amount, 0.0, self.unit.to_delta(), None, None);
        let plain = RationalUnit::new_from_dimensions(self.unit.dimensions.iter().cloned());
        let mut spread = delta.convert_to(&plain)?;
        spread.unit.temperature = crate::units::TemperatureKind::Interval;
        Ok(spread)
    }

    pub fn with_uncertainty(mean: f64, std_dev: f64, unit_expr: &str) -> PhysureResult<Self> {
        // `NaN` and infinity used to be read as "no uncertainty" (the quantity came out exact), which is the
        // opposite of what an unknown or unbounded spread says.
        if !std_dev.is_finite() {
            return Err(PhysureError::DomainError(format!("the uncertainty must be a finite number, got {std_dev}")));
        }
        let clean_unit = unit_expr.trim().replace(" / ", "/").replace(" * ", "*");
        if clean_unit.is_empty() {
            return Ok(Self::new_scalar(mean, std_dev, crate::units::RationalUnit::dimensionless(), None, None));
        }
        let unit = crate::units::parser::Parser::parse_expression(&clean_unit)?;
        Ok(Self::new_scalar(mean, std_dev, unit, None, None))
    }

    pub fn powi(&self, exp: i32) -> PhysureResult<Quantity> {
        self.pow(exp as f64)
    }

    pub fn powf(&self, exp: f64) -> PhysureResult<Quantity> {
        self.pow(exp)
    }

    pub fn to(&self, target_unit: &str) -> PhysureResult<Quantity> {
        let dummy = Quantity::new(1.0, target_unit)?;
        self.convert_to(&dummy.unit)
    }
}

impl std::ops::Add for Quantity {
    type Output = Quantity;
    fn add(self, rhs: Quantity) -> Self::Output {
        Quantity::add(&self, &rhs).unwrap()
    }
}

impl<'a, 'b> std::ops::Add<&'b Quantity> for &'a Quantity {
    type Output = Quantity;
    fn add(self, rhs: &'b Quantity) -> Self::Output {
        Quantity::add(self, rhs).unwrap()
    }
}

impl<'a> std::ops::Add<&'a Quantity> for Quantity {
    type Output = Quantity;
    fn add(self, rhs: &'a Quantity) -> Self::Output {
        Quantity::add(&self, rhs).unwrap()
    }
}

impl<'a> std::ops::Add<Quantity> for &'a Quantity {
    type Output = Quantity;
    fn add(self, rhs: Quantity) -> Self::Output {
        Quantity::add(self, &rhs).unwrap()
    }
}

impl std::ops::Sub for Quantity {
    type Output = Quantity;
    fn sub(self, rhs: Quantity) -> Self::Output {
        Quantity::sub(&self, &rhs).unwrap()
    }
}

impl<'a, 'b> std::ops::Sub<&'b Quantity> for &'a Quantity {
    type Output = Quantity;
    fn sub(self, rhs: &'b Quantity) -> Self::Output {
        Quantity::sub(self, rhs).unwrap()
    }
}

impl<'a> std::ops::Sub<&'a Quantity> for Quantity {
    type Output = Quantity;
    fn sub(self, rhs: &'a Quantity) -> Self::Output {
        Quantity::sub(&self, rhs).unwrap()
    }
}

impl<'a> std::ops::Sub<Quantity> for &'a Quantity {
    type Output = Quantity;
    fn sub(self, rhs: Quantity) -> Self::Output {
        Quantity::sub(self, &rhs).unwrap()
    }
}

impl std::ops::Mul for Quantity {
    type Output = Quantity;
    fn mul(self, rhs: Quantity) -> Self::Output {
        Quantity::mul(&self, &rhs).unwrap()
    }
}

impl<'a, 'b> std::ops::Mul<&'b Quantity> for &'a Quantity {
    type Output = Quantity;
    fn mul(self, rhs: &'b Quantity) -> Self::Output {
        Quantity::mul(self, rhs).unwrap()
    }
}

impl<'a> std::ops::Mul<&'a Quantity> for Quantity {
    type Output = Quantity;
    fn mul(self, rhs: &'a Quantity) -> Self::Output {
        Quantity::mul(&self, rhs).unwrap()
    }
}

impl<'a> std::ops::Mul<Quantity> for &'a Quantity {
    type Output = Quantity;
    fn mul(self, rhs: Quantity) -> Self::Output {
        Quantity::mul(self, &rhs).unwrap()
    }
}

impl std::ops::Div for Quantity {
    type Output = Quantity;
    fn div(self, rhs: Quantity) -> Self::Output {
        Quantity::div(&self, &rhs).unwrap()
    }
}

impl<'a, 'b> std::ops::Div<&'b Quantity> for &'a Quantity {
    type Output = Quantity;
    fn div(self, rhs: &'b Quantity) -> Self::Output {
        Quantity::div(self, rhs).unwrap()
    }
}

impl<'a> std::ops::Div<&'a Quantity> for Quantity {
    type Output = Quantity;
    fn div(self, rhs: &'a Quantity) -> Self::Output {
        Quantity::div(&self, rhs).unwrap()
    }
}

impl<'a> std::ops::Div<Quantity> for &'a Quantity {
    type Output = Quantity;
    fn div(self, rhs: Quantity) -> Self::Output {
        Quantity::div(self, &rhs).unwrap()
    }
}




#[cfg(test)]
mod tests {
    use super::*;
    use crate::units::RationalUnit;

    fn ohm_unit() -> RationalUnit {
        RationalUnit::new_from_dimensions([
            ("A".to_string(), (-2, 1)),
            ("kg".to_string(), (1, 1)),
            ("m".to_string(), (2, 1)),
            ("s".to_string(), (-3, 1)),
        ])
    }

    fn milliamp_unit() -> RationalUnit {
        RationalUnit::new_from_dimensions([("A".to_string(), (1, 1))]).with_scale(0.001)
    }

    #[test]
    fn rounding_to_a_decimal_place_never_overflows() {
        assert_eq!(round_to_decimal_place(1.5, 400), 1.5);
        assert_eq!(round_to_decimal_place(1e300, 10), 1e300);
        assert_eq!(round_to_decimal_place(123456.789, -400), 0.0);
        assert_eq!(round_to_decimal_place(-123456.789, i32::MIN), 0.0);
        assert_eq!(round_to_decimal_place(1.7e308, -308), 1.7e308, "2e308 is not a double");
        assert_eq!(round_to_decimal_place(1.2345, 2), 1.23);
        assert_eq!(round_to_decimal_place(2.5, 0), 3.0);
        assert_eq!(round_to_decimal_place(-2.5, 0), -3.0);
        assert_eq!(round_to_decimal_place(123456.789, -2), 123500.0);
        assert!(round_to_decimal_place(f64::NAN, 2).is_nan());
        assert_eq!(round_to_decimal_place(f64::INFINITY, -2), f64::INFINITY);
    }

    /// A negative place above 2^53 units of that place has nothing to round: dividing and multiplying back moved the
    /// value by an ulp (`round(1.2345e23, -1)`).
    #[test]
    fn rounding_a_value_with_no_digit_at_a_negative_place_is_the_value_itself() {
        assert_eq!(round_to_decimal_place(1.2345e23, -1).to_bits(), 1.2345e23f64.to_bits());
        assert_eq!(round_to_decimal_place(1.7e308, -15).to_bits(), 1.7e308f64.to_bits());
        assert_eq!(round_to_decimal_place(123456.789, -2), 123500.0);
        assert_eq!(round_to_decimal_place(1234.5, -1), 1230.0);
        assert_eq!(round_to_decimal_place(1235.0, -1), 1240.0);
        assert_eq!(round_to_decimal_place(1e300, -301), 0.0);
        assert_eq!(round_to_decimal_place(5e300, -301), 1e301);
    }

    /// A power of ten is the double nearest to it on every platform (`powi` is not: `round(5e300, -301)` was `0.0` on
    /// Linux). The literals are the compiler's own, correctly rounded.
    #[test]
    fn a_power_of_ten_is_the_nearest_double() {
        assert_eq!(pow10(0), 1.0);
        assert_eq!(pow10(22), 1e22);
        assert_eq!(pow10(23), 1e23);
        assert_eq!(pow10(300), 1e300);
        assert_eq!(pow10(301), 1e301);
        assert_eq!(pow10(308), 1e308);
        assert_eq!(pow10(-1), 1e-1);
        assert_eq!(pow10(-5), 1e-5);
        assert_eq!(pow10(-300), 1e-300);
        assert!(pow10(309).is_infinite());
        assert_eq!(pow10(-400), 0.0);
        assert!(pow10(i32::MAX).is_infinite());
        for n in -320..=320 {
            assert_eq!(pow10(n).to_bits(), format!("1e{n}").parse::<f64>().unwrap().to_bits(), "10^{n}");
        }
    }

    /// Over a grid of magnitudes and places: a finite value gives a finite one, rounding twice is rounding once, and a
    /// value with no digit at the place (`|x| / 10^-d >= 2^53`, so every `|x| >= 1e20` for `d` from -1 to -4) is
    /// returned bit for bit.
    #[test]
    fn rounding_is_finite_idempotent_and_the_identity_where_there_is_no_digit() {
        let mantissas = [1.0, 1.2345, -2.5, 3.999_999_999, -7.123_456_789_012_345, 9.87654321];
        let exponents = [-300, -20, -5, -1, 0, 1, 3, 7, 14, 15, 16, 20, 23, 100, 300];
        let mut checked = 0;
        for m in mantissas {
            for e in exponents {
                let x = m * 10f64.powi(e);
                for d in -25..=25 {
                    let once = round_to_decimal_place(x, d);
                    assert!(once.is_finite(), "round({x:e}, {d}) = {once}");
                    assert_eq!(round_to_decimal_place(once, d).to_bits(), once.to_bits(), "round(round({x:e}, {d}), {d})");
                    if d < 0 && x.abs() / 10f64.powi(-d) >= 9_007_199_254_740_992.0 {
                        assert_eq!(once.to_bits(), x.to_bits(), "round({x:e}, {d}) moved a value with no digit there");
                    }
                    if d < 0 && d >= -4 && x.abs() >= 1e20 {
                        assert_eq!(once.to_bits(), x.to_bits(), "round({x:e}, {d})");
                    }
                    checked += 1;
                }
            }
        }
        assert!(checked > 300);
    }

    #[test]
    fn round_keeps_everything_but_the_mean() {
        let unit = RationalUnit::new_from_dimensions([("V".to_string(), (1, 1))]);
        let measured = Quantity::from_samples_in(&[1.0, 2.0, 4.0], unit).unwrap();
        let rounded = measured.round(1).unwrap();
        assert_eq!(rounded.value.mean(), 2.3);
        assert_eq!(rounded.value.std_dev(), measured.value.std_dev());
        assert_eq!(rounded.unit, measured.unit);
        assert_eq!(rounded.effective_dof().unwrap(), 2.0);
        assert_eq!(measured.sub(&rounded).unwrap().value.std_dev(), 0.0, "the same source, fully correlated");
        assert_eq!(measured.round(400).unwrap().value.mean(), measured.value.mean());
    }

    #[test]
    fn trunc_moves_the_mean_towards_zero_and_keeps_everything_else() {
        let unit = RationalUnit::new_from_dimensions([("V".to_string(), (1, 1))]);
        let measured = Quantity::from_samples_in(&[1.0, 2.0, 4.0], unit.clone()).unwrap();
        let truncated = measured.trunc().unwrap();
        assert_eq!(truncated.value.mean(), 2.0);
        assert_eq!(truncated.value.std_dev(), measured.value.std_dev());
        assert_eq!(truncated.unit, measured.unit);
        assert_eq!(truncated.effective_dof().unwrap(), 2.0);
        assert_eq!(measured.sub(&truncated).unwrap().value.std_dev(), 0.0, "the same source, fully correlated");
        let negative = Quantity::new_scalar(-2.7, 0.1, unit, None, None);
        assert_eq!(negative.trunc().unwrap().value.mean(), -2.0);
        assert_eq!(negative.floor().unwrap().value.mean(), -3.0);
    }

    #[test]
    fn display_folds_anonymous_compound_scale_and_aliases_to_known_symbol() {
        // 560 Ohm * 428 mA should display as "239.68 V", not "239680 A^-1 * kg * m^2 * s^-3".
        let r = Quantity::new_scalar(560.0, 0.0, ohm_unit(), None, None);
        let i = Quantity::new_scalar(428.0, 0.0, milliamp_unit(), None, None);
        let v = r.mul(&i).unwrap();
        assert!((v.canonical_magnitude() - 239.68).abs() < 1e-9);
        let s = v.to_string();
        assert!(s.ends_with(" V"), "expected canonical Volt display, got {s}");
        let printed_value: f64 = s.trim_end_matches(" V").parse().unwrap();
        assert!((printed_value - 239.68).abs() < 1e-6, "printed value {printed_value} != 239.68");
    }

    #[test]
    fn format_fraction_answers_only_when_a_fraction_applies() {
        assert_eq!(format_fraction(1.5, false).as_deref(), Some("3/2"));
        assert_eq!(format_fraction(1.5, true).as_deref(), Some("1 1/2"));
        assert_eq!(format_fraction(-1.5, true).as_deref(), Some("-1 1/2"));
        // Below 1 there is no whole part to quote, and `0 1/2` is nobody's notation.
        assert_eq!(format_fraction(0.5, true).as_deref(), Some("1/2"));
        // A whole number is a whole number, not `4/1`.
        assert_eq!(format_fraction(4.0, true).as_deref(), Some("4"));
        assert_eq!(format_fraction(0.0, false).as_deref(), Some("0"));
        // The debris cut: the exact ratio of 0.30000000000000004 is
        // 1125899906842624/3752999689475413, which is true and useless.
        assert_eq!(format_fraction(0.1 + 0.2, false).as_deref(), Some("3/10"));
        assert_eq!(format_fraction(25.0 * 3.6, false).as_deref(), Some("90"));
        // Past the ceiling, and past anything a reader would take for a fraction.
        assert_eq!(format_fraction(std::f64::consts::PI, false), None);
        // 1e-30 kg approximates to 0/1, and no mass at all is a different measurement.
        assert_eq!(format_fraction(1e-30, false), None);
        assert_eq!(format_fraction(f64::NAN, false), None);
        assert_eq!(format_fraction(f64::INFINITY, false), None);
    }

    #[test]
    fn sqrt_of_a_negative_quantity_is_a_domain_error_not_nan() {
        let q = Quantity::new(-4.0, "m^2").unwrap();
        let err = q.sqrt().unwrap_err();
        assert!(matches!(err, PhysureError::DomainError(_)), "expected DomainError, got {err:?}");
    }

    #[test]
    fn pow_of_a_negative_base_with_a_fractional_exponent_is_a_domain_error_not_nan() {
        let q = Quantity::new(-4.0, "").unwrap();
        let err = q.pow(0.5).unwrap_err();
        assert!(matches!(err, PhysureError::DomainError(_)), "expected DomainError, got {err:?}");
    }

    #[test]
    fn pow_of_a_negative_base_with_an_integer_exponent_still_works() {
        let q = Quantity::new(-2.0, "m").unwrap();
        let cubed = q.pow(3.0).unwrap();
        assert!((cubed.value.mean() - (-8.0)).abs() < 1e-9);
    }

    #[test]
    fn ln_of_a_non_positive_value_is_a_domain_error_not_nan_or_inf() {
        let zero = Quantity::new(0.0, "").unwrap();
        assert!(matches!(zero.ln().unwrap_err(), PhysureError::DomainError(_)));
        let negative = Quantity::new(-5.0, "").unwrap();
        assert!(matches!(negative.ln().unwrap_err(), PhysureError::DomainError(_)));
    }

    fn close(actual: f64, expected: f64, rel: f64) -> bool {
        (actual - expected).abs() <= rel * expected.abs().max(f64::MIN_POSITIVE)
    }

    #[test]
    fn sec_csc_and_cot_of_a_plain_number_are_the_reciprocal_ratios() {
        let one = Quantity::new(1.0, "").unwrap();
        for (q, expected) in [
            (one.sec().unwrap(), 1.8508157176809255),
            (one.csc().unwrap(), 1.1883951057781212),
            (one.cot().unwrap(), 0.6420926159343306),
        ] {
            assert!(close(q.value.mean(), expected, 1e-14), "{} != {expected}", q.value.mean());
            assert!(q.unit.dimensions.is_empty(), "the result is a pure ratio");
        }
    }

    #[test]
    fn sec_of_an_angle_reads_its_unit_and_a_length_is_refused() {
        let sixty = Quantity::new(60.0, "deg").unwrap();
        assert!(close(sixty.sec().unwrap().value.mean(), 2.0, 1e-12));
        let err = Quantity::new(1.0, "m").unwrap().sec().unwrap_err();
        assert!(err.to_string().contains("sec"), "{err}");
        assert!(Quantity::new(1.0, "m").unwrap().csc().is_err());
        assert!(Quantity::new(1.0, "m").unwrap().cot().is_err());
    }

    #[test]
    fn cot_and_csc_of_zero_are_domain_errors_not_infinity() {
        let zero = Quantity::new(0.0, "").unwrap();
        for (name, err) in [("cot", zero.cot().unwrap_err()), ("csc", zero.csc().unwrap_err())] {
            assert!(matches!(err, PhysureError::DomainError(_)), "{err:?}");
            assert!(err.to_string().contains(&format!("{name} of 0 is undefined")), "{err}");
        }
        // Like `tan(pi/2)`: the floating-point pi/2 is not the pole, and the answer is finite.
        let half_pi = Quantity::new(std::f64::consts::FRAC_PI_2, "").unwrap();
        assert!(half_pi.sec().unwrap().value.mean().is_finite());
    }

    #[test]
    fn sec_csc_and_cot_propagate_the_derivative() {
        let (m, s) = (0.5_f64, 0.01);
        let x = Quantity::new_scalar(m, s, RationalUnit::dimensionless(), Some("gaussian"), None);
        let (sec, csc, cot) = (1.0 / m.cos(), 1.0 / m.sin(), 1.0 / m.tan());
        for (q, expected) in [
            (x.sec().unwrap(), s * (sec * m.tan()).abs()),
            (x.csc().unwrap(), s * (csc * cot).abs()),
            (x.cot().unwrap(), s * csc * csc),
        ] {
            assert!(close(q.value.std_dev(), expected, 1e-12), "{} != {expected}", q.value.std_dev());
        }
    }

    #[test]
    fn erf_of_a_plain_number() {
        let erf = |x: f64| Quantity::new(x, "").unwrap().erf().unwrap().value.mean();
        assert!(close(erf(1.0), 0.8427007929497149, 1e-15));
        assert_eq!(erf(0.0), 0.0);
        assert!(close(erf(-1.0), -0.8427007929497149, 1e-15));
        assert!(close(erf(1e-8), 1.1283791670955126e-8, 1e-14));
        assert_eq!(erf(10.0), 1.0);
    }

    #[test]
    fn erf_needs_a_dimensionless_value_and_refuses_an_angle() {
        assert!(Quantity::new(1.0, "m").unwrap().erf().is_err());
        let err = Quantity::new(1.0, "rad").unwrap().erf().unwrap_err();
        assert!(err.to_string().contains("erf"), "{err}");
        assert!(close(Quantity::new(50.0, "%").unwrap().erf().unwrap().value.mean(), crate::math::erf(0.5), 1e-15));
    }

    #[test]
    fn erf_propagates_the_derivative() {
        let x = Quantity::new_scalar(0.5, 0.01, RationalUnit::dimensionless(), Some("gaussian"), None);
        let expected = 0.01 * 2.0 / std::f64::consts::PI.sqrt() * (-0.25_f64).exp();
        assert!(close(x.erf().unwrap().value.std_dev(), expected, 1e-12));
    }

    #[test]
    fn log10_of_a_non_positive_value_is_a_domain_error() {
        let negative = Quantity::new(-5.0, "").unwrap();
        assert!(matches!(negative.log10().unwrap_err(), PhysureError::DomainError(_)));
    }

    #[test]
    fn gum_round_matches_the_worked_examples() {
        assert_eq!(gum_round(625.0, 40.0195264839553, None), ("630".to_string(), "40".to_string()));
        assert_eq!(gum_round(2.0, 0.1, None), ("2.00".to_string(), "0.10".to_string()));
        assert_eq!(gum_round(9.81, 0.05, None), ("9.81".to_string(), "0.05".to_string()));
        // 0.981 rounds to 1 sig fig as 1.0 -- a leading digit of 1 even though the
        // pre-rounding value's leading digit was 9, so the carry-over check bumps this to
        // 2 sig figs (0.98), not 1 (which would have shown as the misleadingly coarse "1").
        assert_eq!(gum_round(19.62, 0.981, None), ("19.62".to_string(), "0.98".to_string()));
    }

    #[test]
    fn gum_round_leaves_an_exact_value_untouched() {
        assert_eq!(gum_round(5.0, 0.0, None), (format_float(5.0), format_float(0.0)));
    }

    #[test]
    fn gum_round_sig_figs_override_replaces_the_automatic_rule() {
        // Forcing 1 sig fig on 0.981 skips the automatic carry-over bump to 2 -- it still
        // carries to 1 (0.981 rounded to 1 figure), and the mean rounds to match that.
        assert_eq!(gum_round(19.62, 0.981, Some(1)), ("20".to_string(), "1".to_string()));
        // Forcing 3 sig figs on the tutorial's kinetic-energy example.
        assert_eq!(gum_round(625.0, 40.0195264839553, Some(3)), ("625.0".to_string(), "40.0".to_string()));
    }

    #[test]
    fn gum_round_falls_back_to_format_float_outside_the_normal_range() {
        // Matches format_float's own scientific-notation threshold -- GUM correlation is a
        // normal-range display convenience, not a replacement for existing extreme-magnitude
        // handling.
        let (mean_s, std_s) = gum_round(1.0, 1e-10, None);
        assert_eq!(mean_s, format_float(1.0));
        assert_eq!(std_s, format_float(1e-10));
    }

    #[test]
    fn to_string_with_precision_overrides_sig_figs_when_uncertain() {
        let q = Quantity::new_scalar(19.62, 0.981, RationalUnit::base("N"), None, None);
        assert_eq!(q.to_string_with_precision(None), q.to_string());
        assert_eq!(q.to_string_with_precision(Some(1)), "20 ± 1 N");
    }

    #[test]
    fn to_string_with_precision_sets_decimal_places_when_exact() {
        let q = Quantity::new_scalar(3.14159265, 0.0, RationalUnit::dimensionless(), None, None);
        assert_eq!(q.to_string_with_precision(Some(2)), "3.14");
    }

    #[test]
    fn to_string_with_precision_keeps_the_unit_from_an_exact_quantity() {
        let q = Quantity::new_scalar(3.14159265, 0.0, RationalUnit::base("m"), None, None);
        assert_eq!(q.to_string_with_precision(Some(2)), "3.14 m");
    }

    #[test]
    fn display_applies_gum_rounding_to_an_uncertain_quantity() {
        let q = Quantity::new_scalar(625.0, 40.0195264839553, RationalUnit::base("J"), None, None);
        assert_eq!(q.to_string(), "630 ± 40 J");
    }

    use crate::settings::{scoped_display_rules, DisplayRules, UncertaintyDigits};

    /// The compiled rules with one change, scoped to this thread (never the process-wide setters here: hundreds of
    /// tests of this crate assert printed text).
    fn rules(change: impl FnOnce(&mut DisplayRules)) -> DisplayRules {
        let mut rules = DisplayRules::DEFAULT;
        change(&mut rules);
        rules
    }

    #[test]
    fn display_significant_digits_rounds_the_decimal_form_and_not_the_scientific_one() {
        let _six = scoped_display_rules(rules(|r| r.significant_digits = 6));
        assert_eq!(format_float(1.0 / 3.0), "0.333333");
        assert_eq!(format_float(123.456789), "123.457");
        assert_eq!(format_float(0.1 + 0.2), "0.3");
        // digits before the point are never replaced by zeros
        assert_eq!(format_float(123456789.0), "123456789.0");
        // the scientific form is the shortest round-trip, whatever the setting
        assert_eq!(format_float(1.2345678901234567e-5), "1.2345678901234568e-5");
        assert_eq!(format_float(f64::MAX), "1.7976931348623157e308");
        let _seventeen = scoped_display_rules(rules(|r| r.significant_digits = 17));
        assert_eq!(format_float(0.1 + 0.2), "0.30000000000000004", "17 digits: the shortest round-trip text");
        assert_eq!(format_float(89.99999999999999), "89.99999999999999");
    }

    #[test]
    fn the_scientific_thresholds_are_settings() {
        let _guard = scoped_display_rules(rules(|r| {
            r.scientific_below = 1e-2;
            r.scientific_from = 1e6;
        }));
        assert_eq!(format_float(0.005), "5e-3");
        assert_eq!(format_float(0.01), "0.01");
        assert_eq!(format_float(999999.0), "999999.0");
        assert_eq!(format_float(1234567.0), "1.234567e6");
        assert_eq!(format_float(-0.0), "0.0");
        assert_eq!(format_float(f64::INFINITY), "inf");
    }

    /// Audit T20: a `.0` was appended to any text without a `.` or an `e`, and `NaN` has neither.
    #[test]
    fn a_number_that_is_not_a_number_prints_as_nan() {
        assert_eq!(format_float(f64::NAN), "NaN");
        assert_eq!(format_float(-f64::NAN), "NaN");
        assert_eq!(Quantity::new(f64::NAN, "m").unwrap().to_string(), "NaN m");
    }

    #[test]
    fn gum_round_reads_the_same_thresholds_as_format_float() {
        // one source of truth: a value the thresholds make scientific is not GUM-rounded either
        assert_eq!(gum_round(5000.0, 30.0, None), ("5000".to_string(), "30".to_string()));
        let _guard = scoped_display_rules(rules(|r| r.scientific_from = 1e3));
        assert_eq!(gum_round(5000.0, 30.0, None), ("5e3".to_string(), "30.0".to_string()));
        assert_eq!(gum_round(500.0, 30.0, None), ("500".to_string(), "30".to_string()));
    }

    #[test]
    fn uncertainty_digits_fixes_the_figures_of_the_uncertainty_and_precision_still_wins() {
        let q = Quantity::new_scalar(625.0, 40.0195264839553, RationalUnit::base("J"), None, None);
        let exact = Quantity::new_scalar(3.14159265, 0.0, RationalUnit::base("m"), None, None);
        let _two = scoped_display_rules(rules(|r| r.uncertainty_digits = UncertaintyDigits::Figures(2)));
        assert_eq!(q.to_string(), "625 ± 40 J");
        assert_eq!(gum_round(19.62, 0.981, None), ("19.62".to_string(), "0.98".to_string()));
        assert_eq!(gum_round(10.0, 2.0, None), ("10.0".to_string(), "2.0".to_string()));
        assert_eq!(q.to_string_with_precision(Some(3)), "625.0 ± 40.0 J", "@precision wins");
        assert_eq!(exact.to_string(), "3.14159265 m", "an exact value is not touched");
        assert_eq!(exact.to_string_with_precision(Some(2)), "3.14 m", "@precision on an exact value: decimal places");
        let _one = scoped_display_rules(rules(|r| r.uncertainty_digits = UncertaintyDigits::Figures(1)));
        assert_eq!(gum_round(10.0, 0.12, None), ("10.0".to_string(), "0.1".to_string()), "no GUM bump to two figures");
    }

    #[test]
    fn base_display_follows_the_digits_and_thresholds_and_never_rounds_by_the_uncertainty() {
        let q = Quantity::new_scalar(625.0, 40.0195264839553, RationalUnit::base("J"), None, None);
        let _guard = scoped_display_rules(rules(|r| {
            r.significant_digits = 4;
            r.uncertainty_digits = UncertaintyDigits::Figures(1);
        }));
        assert_eq!(q.base_display(), "625.0 ± 40.02 J");
    }

    #[test]
    fn a_scoped_display_rule_ends_with_its_guard() {
        let before = crate::settings::display_rules();
        {
            let _six = scoped_display_rules(rules(|r| r.significant_digits = 6));
            assert_eq!(format_float(1.0 / 3.0), "0.333333");
        }
        assert_eq!(crate::settings::display_rules(), before);
        assert_eq!(format_float(1.0 / 3.0), "0.333333333333333");
    }

    #[test]
    fn with_unit_relabels_without_rescaling_or_losing_uncertainty() {
        let q = Quantity::new_scalar(2.5, 0.1, RationalUnit::dimensionless(), None, None);
        let relabeled = q.with_unit(RationalUnit::base("m"));
        assert_eq!(relabeled.value.mean(), 2.5);
        assert_eq!(relabeled.value.std_dev(), 0.1);
        assert_eq!(relabeled.unit, RationalUnit::base("m"));
    }

    #[test]
    fn phs_assert_passes_for_equal_dimension_and_magnitude() {
        let a = Quantity::new(1.0, "km").unwrap();
        let b = Quantity::new(1000.0, "m").unwrap();
        assert!(a.phs_assert(&b).is_ok());
    }

    #[test]
    fn phs_assert_fails_on_dimension_mismatch() {
        let a = Quantity::new(1.0, "m").unwrap();
        let b = Quantity::new(1.0, "s").unwrap();
        let err = a.phs_assert(&b).unwrap_err();
        assert!(matches!(err, PhysureError::AssertionFailed { kind: "assert", .. }));
    }

    #[test]
    fn phs_assert_fails_when_magnitude_differs_beyond_tolerance() {
        let a = Quantity::new(1.0, "m").unwrap();
        let b = Quantity::new(1.1, "m").unwrap();
        assert!(a.phs_assert(&b).is_err());
    }

    #[test]
    fn phs_exact_assert_passes_for_alias_units_with_same_magnitude() {
        // "m" and "meter" share the same id/scale/offset in physure.conf; only the
        // display alias differs, which `exact_assert` deliberately ignores.
        let a = Quantity::new(5.0, "m").unwrap();
        let b = Quantity::new(5.0, "meter").unwrap();
        assert!(a.phs_exact_assert(&b).is_ok());
    }

    #[test]
    fn phs_exact_assert_fails_when_conversion_would_be_required() {
        let a = Quantity::new(1.0, "km").unwrap();
        let b = Quantity::new(1000.0, "m").unwrap();
        let err = a.phs_exact_assert(&b).unwrap_err();
        assert!(matches!(err, PhysureError::AssertionFailed { kind: "exact_assert", .. }));
    }

    #[test]
    fn phs_exact_assert_fails_on_bit_inexact_magnitude() {
        let a = Quantity::new(5.0, "m").unwrap();
        let b = Quantity::new(5.0 + 1e-12, "m").unwrap();
        assert!(a.phs_exact_assert(&b).is_err());
    }

    /// Affine conversion is not a single ratio: the zero point has to be added on the way to
    /// the base unit and taken off again on the way out. A degC and a Kelvin are the same
    /// size, so a scale-only conversion between them is the identity and silently wrong.
    #[test]
    fn affine_conversion_moves_the_zero_point() {
        let celsius = RationalUnit::base("K").with_offset(273.15);
        let kelvin = RationalUnit::base("K");
        let fahrenheit = RationalUnit::base("K").with_scale(5.0 / 9.0).with_offset(255.37222222222223);

        let boiling = Quantity::new_scalar(100.0, 0.0, celsius.clone(), None, None);
        assert!((boiling.convert_to(&kelvin).unwrap().value.mean() - 373.15).abs() < 1e-9);
        assert!((boiling.convert_to(&fahrenheit).unwrap().value.mean() - 212.0).abs() < 1e-9);
        // Converting a scale onto itself must not shift the value twice.
        assert!((boiling.convert_to(&celsius).unwrap().value.mean() - 100.0).abs() < 1e-9);

        // A difference is an interval: both sides normalise to K, so the zero points cancel
        // instead of being subtracted twice. 120 degF - 20 degC = 28.888... K, not -244 K.
        let hot = Quantity::new_scalar(120.0, 0.0, fahrenheit, None, None);
        let warm = Quantity::new_scalar(20.0, 0.0, celsius.clone(), None, None);
        let delta = hot.sub(&warm).unwrap();
        assert!((delta.value.mean() - 28.888888888888889).abs() < 1e-9, "got {}", delta.value.mean());
        assert!(!delta.unit.is_affine(), "a difference of temperatures is an interval");

        // A plain number does not scale an absolute temperature: 2 * 20 degC is 40 degC on one
        // scale and 586 K on another, so the caller has to say which. A quantity with dimensions
        // takes the temperature as the absolute one: the product has no zero point to inherit,
        // so it is plain Kelvin-dimensioned.
        assert!(warm.mul(&Quantity::new_scalar(2.0, 0.0, RationalUnit::dimensionless(), None, None)).is_err());
        let product = warm.mul(&Quantity::new_scalar(2.0, 0.0, RationalUnit::base("m"), None, None)).unwrap();
        assert!((product.value.mean() - 586.3).abs() < 1e-9, "got {}", product.value.mean());
        assert!(!product.unit.is_affine());
    }
}
