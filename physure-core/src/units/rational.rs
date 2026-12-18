use std::collections::HashMap;
use num_rational::Rational64;
use num_traits::{CheckedAdd, CheckedMul};
use std::hash::{Hash, Hasher};
use smallvec::SmallVec;
use crate::error::{PhysureError, PhysureResult};
use crate::units::angle_mode::{angle_mode, marker_converts_to_plain, AngleMode};
use crate::units::exact::ExactScale;

pub type DimVec = SmallVec<[(String, (i64, i64)); 4]>;

/// The base units that the SI gives the expression 1 (Brochure, Table 4): in an expression they say what a quantity
/// involves, and a conversion may read them as 1.
const MARKERS: [&str; 2] = ["rad", "sr"];

/// What is left of a unit when its physical dimension is set aside: the markers it carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MarkerKind {
    Plain,
    Radian,
    Steradian,
    Mixed,
}

impl MarkerKind {
    /// Whether a conversion may read this kind as the plain unit, as `[Compatibility]` says.
    ///
    /// Plain against Plain never gets here: `same_dimensions` already accepted it.
    fn reads_as_plain(self) -> bool {
        match self {
            Self::Radian => marker_converts_to_plain("rad"),
            Self::Steradian => marker_converts_to_plain("sr"),
            Self::Plain | Self::Mixed => false,
        }
    }
}

/// The dimensions of a product, or of a quotient with `subtract`: both sorted lists merged, the exponents of a
/// symbol they share added (subtracted), and a symbol whose exponent comes out as zero dropped. `None` when an
/// exponent of the result does not fit in a 64-bit fraction: it would panic in a debug build and wrap in a release one.
fn combine_dimensions(a: &DimVec, b: &DimVec, subtract: bool) -> Option<DimVec> {
    let signed = |v: &(i64, i64)| -> Option<(i64, i64)> { Some(if subtract { (v.0.checked_neg()?, v.1) } else { *v }) };
    let mut new_dims = DimVec::new();
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        let (k1, v1) = &a[i];
        let (k2, v2) = &b[j];
        match k1.cmp(k2) {
            std::cmp::Ordering::Less => {
                new_dims.push((k1.clone(), *v1));
                i += 1;
            }
            std::cmp::Ordering::Greater => {
                new_dims.push((k2.clone(), signed(v2)?));
                j += 1;
            }
            std::cmp::Ordering::Equal => {
                let r1 = Rational64::new(v1.0, v1.1);
                let (n2, d2) = signed(v2)?;
                let res = r1.checked_add(&Rational64::new(n2, d2))?;
                if *res.numer() != 0 {
                    new_dims.push((k1.clone(), (*res.numer(), *res.denom())));
                }
                i += 1;
                j += 1;
            }
        }
    }
    new_dims.extend(a[i..].iter().cloned());
    for (k, v) in &b[j..] {
        new_dims.push((k.clone(), signed(v)?));
    }
    Some(new_dims)
}

/// The refusal of an exponent that does not fit in a 64-bit fraction.
fn exponent_overflow() -> PhysureError {
    PhysureError::DomainError("a dimension exponent does not fit in 64 bits: the exponents of this unit are out of range".into())
}

/// A whole number as superscript digits: `2` is `²` and `-1` is `⁻¹`.
fn superscript(number: i128) -> String {
    const DIGITS: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];
    number
        .to_string()
        .chars()
        .map(|c| match c {
            '-' => '⁻',
            digit => DIGITS[digit as usize - '0' as usize],
        })
        .collect()
}

/// The power of a symbol as text, the one rule for it wherever a unit or a dimension is printed: a whole
/// power is superscript digits (`m²`, `s⁻¹`), a fractional power is the exact fraction in parentheses
/// (`s^(1/2)`, `s^(-1/3)`). Never the decimal of a fraction: a third as `⁰⋅³³³³…` is a number that is not
/// the exponent, and no unit parser reads it back, while `^(1/3)` is exact and is read.
pub fn power_text(numerator: i64, denominator: i64) -> String {
    power_of(i128::from(numerator), denominator)
}

/// [`power_text`] for a numerator held wider than an `i64`, so that the magnitude of `i64::MIN` fits.
fn power_of(numerator: i128, denominator: i64) -> String {
    if denominator == 1 {
        superscript(numerator)
    } else {
        format!("^({numerator}/{denominator})")
    }
}

/// Unit symbols with exponents as a product, the way a `CompoundUnit` prints: the symbols in the order
/// given, positive exponents above the bar and negative ones below it, `kg·m/s²`, `kg/(m·s²)`, `1/s`,
/// `m^(1/2)`. What it writes is a unit the parser reads back.
pub fn unit_text(dimensions: &[(String, (i64, i64))]) -> String {
    let (mut numerator, mut denominator) = (Vec::new(), Vec::new());
    for (symbol, (n, d)) in dimensions {
        let magnitude = i128::from(*n).abs(); // `n.abs()` overflows for i64::MIN
        let term = if (magnitude, *d) == (1, 1) { symbol.clone() } else { format!("{symbol}{}", power_of(magnitude, *d)) };
        if *n > 0 { numerator.push(term) } else { denominator.push(term) }
    }
    let (n, d) = (numerator.join("·"), denominator.join("·"));
    let d = if d.contains('·') { format!("({d})") } else { d };
    match (n.is_empty(), d.is_empty()) {
        (false, false) => format!("{n}/{d}"),
        (true, false) => format!("1/{d}"),
        (false, true) => n,
        (true, true) => "1".to_string(),
    }
}

/// Dimension symbols with exponents as a formula, the way a `Dimension` prints: no bar, every exponent on its
/// symbol, `L·M·T⁻²`, `L^(1/2)`, `T^(-1/2)`. It is `unit_text`'s power rule over another layout.
pub fn formula_text(dimensions: &[(String, (i64, i64))]) -> String {
    dimensions
        .iter()
        .map(|(symbol, (n, d))| if (*n, *d) == (1, 1) { symbol.clone() } else { format!("{symbol}{}", power_text(*n, *d)) })
        .collect::<Vec<_>>()
        .join("·")
}

/// What makes a unit a *level*: `level = factor * log10(ratio / reference)`, so `dB` is
/// `Log, 10, 1.0` and `pH` is `Log, -1, 1.0`. A level is dimensionless, a scale over plain
/// ratios: `20 dB` is the ratio 100.
#[derive(Clone, Copy, Debug)]
pub struct LogScale {
    pub factor: f64,
    pub reference: f64,
}

impl PartialEq for LogScale {
    fn eq(&self, other: &Self) -> bool {
        self.factor.to_bits() == other.factor.to_bits() && self.reference.to_bits() == other.reference.to_bits()
    }
}

impl Eq for LogScale {}

impl Hash for LogScale {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.factor.to_bits().hash(state);
        self.reference.to_bits().hash(state);
    }
}

impl LogScale {
    /// The ratio a level stands for. The two operations are `reference * 10^(level / factor)`.
    pub fn ratio_of(&self, level: f64) -> f64 {
        self.reference * 10f64.powf(level / self.factor)
    }

    /// The level of a positive ratio: `factor * log10(ratio / reference)`.
    pub fn level_of(&self, ratio: f64) -> f64 {
        self.factor * (ratio / self.reference).log10()
    }
}

/// What a unit measures: an absolute temperature scale (degC, degF) is a point on an interval
/// scale, anything else is a quantity or an interval.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnitKind {
    Delta,
    Point,
}

/// What kind of temperature a number in a unit without a zero point stands for (spec
/// `2026-11-20-temperature-kind-design.md`). The SI writes a place on the scale and a difference of two places in the
/// same kelvin, so a `K` written by hand is of [`TemperatureKind::Unknown`] kind, and so is every unit that is not a
/// temperature. A unit with a zero point (`degC`, `degF`) is a point by its offset whatever this says
/// ([`RationalUnit::is_point`]): the field matters for the units without one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TemperatureKind {
    /// A point or an interval alike: `300 K` written by hand, a constant, a scaled absolute temperature.
    #[default]
    Unknown,
    /// A known place on the scale: a point converted to a unit without a zero point (`20 degC => K`), or such a point
    /// moved by an interval.
    Point,
    /// A known difference of two places: a unit the catalog flags `interval` (`delta_degC`), a point minus a point.
    Interval,
}

// A conversion ([`RationalUnit::converted_from`]) keeps the kind: a quantity expressed in another unit is the same
// quantity. A point's number is an absolute temperature in every unit without a zero point (`(20 degC => K) => mK` is
// still where), and an interval's is a difference in every unit (`5 delta_degC => K` is a kelvin difference, not 5 K
// above absolute zero; `(T2 - T1) => mK` is still how far): `(5 delta_degC => K) < 20 degC` is refused as
// `5 delta_degC < 20 degC` is. A K of unknown kind stays unknown (`10 K => mK`), and becomes an interval only in a unit
// the catalog flags (`10 K => delta_degC`).

/// A unit representation using rational exponents to avoid floating-point errors.
#[derive(Clone, Debug)]
pub struct RationalUnit {
    /// Vector of base unit names to their exponents as (numerator, denominator), maintained sorted by unit name.
    pub dimensions: DimVec,
    /// Multiplicative factor converting one of this unit to the canonical base-SI magnitude
    /// for the same `dimensions` (e.g. "m" => 1.0, "km" => 1000.0, "cm" => 0.01).
    pub scale: f64,
    /// The same factor as an exact rational, when it is known. Invariant: if this is `Some(e)`,
    /// `scale` is `e` rounded once to the nearest double. A conversion divides the exact
    /// scales and rounds the quotient once; only a unit whose scale came from a bare `f64`
    /// (or from a fractional power) has `None` and falls back to dividing the doubles.
    pub exact: Option<ExactScale>,
    /// Additive term applied *after* `scale` when converting to the canonical base-SI
    /// magnitude, i.e. `base = value * scale + offset`. Non-zero only for absolute affine
    /// units — in practice the temperature scales ("degC" => 273.15, "degF" => 255.372…).
    /// A zero offset means the unit is purely multiplicative, which is every other unit.
    pub offset: f64,
    /// The zero point as an exact rational, when it is known and not zero. Invariant: if this is
    /// `Some(e)`, `offset` is `e` rounded once. `None` with a non-zero `offset` is an offset that
    /// arrived as a bare `f64`; a zero `offset` is exactly zero whatever this holds.
    pub exact_offset: Option<ExactScale>,
    /// Set for a level (`dB`, `pH`), which converts through the logarithm of a ratio instead
    /// of through a scale. Its `scale` is 1 and it has no dimensions.
    pub log: Option<LogScale>,
    pub id: u64,
    pub display_name: Option<String>,
    /// Set on the hertz, with its prefixes and aliases, by `[Compatibility] periodic`: the SI reserves it for
    /// periodic phenomena (Brochure, Table 4, footnote d), so a conversion never reads a marker as 1 against it.
    /// It survives what leaves the unit itself (a product with a plain number of scale 1, a quotient by one, a power of
    /// one) and nothing else: `Hz*rad`, `Hz^2` and `1/Hz` are not the hertz. It is not part of equality or of the hash:
    /// `Hz` and `s^-1` are the same unit.
    pub periodic: bool,
    /// The kind of temperature a number in this unit is ([`TemperatureKind`]). `Interval` is set on a unit of an
    /// entry the catalog flags `interval` (`delta_celsius`, `delta_fahrenheit`, a unit of a user's conf), with its
    /// prefixes and aliases, and on what the core's arithmetic makes an interval (see [`RationalUnit::is_interval`]).
    /// An interval survives a product or quotient with a dimensionless operand that is not a level (`2`, `%`) and a
    /// power of one, and nothing else: `delta_degC / m` and `delta_degC^2` are not intervals, and neither is what a
    /// further step makes of them. `Point` is set on a unit without a zero point that a point was converted to (`20
    /// degC => K`, [`RationalUnit::converted_from`]) and on that point moved by an interval
    /// ([`RationalUnit::sum_unit`]); a ratio or another dimension drops it (`T * 2`, `T / m`: no longer a place on the
    /// scale), a power of one keeps it. Like `periodic` it is not part of equality or of the hash: `delta_degC` is a kelvin
    /// (one scale, no zero point), the two convert with the factor 1 and compare equal in value; the kind says what a
    /// number is, which only the comparison and the conversion between a point and an interval read.
    pub temperature: TemperatureKind,
}

impl Eq for RationalUnit {}

impl PartialEq for RationalUnit {
    // The offset takes part in equality: "degC" and "K" share dimensions *and* scale, so
    // without it the two would compare equal and a degC->K conversion would look like a no-op.
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.scale.to_bits() == other.scale.to_bits()
            && self.offset.to_bits() == other.offset.to_bits()
            && self.log == other.log
    }
}

impl Hash for RationalUnit {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
        self.scale.to_bits().hash(state);
        self.offset.to_bits().hash(state);
        self.log.hash(state);
    }
}

impl RationalUnit {
    /// Parse a rational exponent from a plain Rust (i64, i64) tuple or i64.
    pub fn parse_exponent_tuple(n: i64, den: i64) -> Option<(i64, i64)> {
        if n != 0 { Some((n, den)) } else { None }
    }

    pub fn calculate_id(dimensions: &[(String, (i64, i64))]) -> u64 {
        let mut h: u64 = 0;
        for (k, v) in dimensions {
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            k.hash(&mut hasher);
            v.hash(&mut hasher);
            h ^= hasher.finish();
        }
        h
    }

    pub fn new_from_dimensions<I>(dims: I) -> Self
    where
        I: IntoIterator<Item = (String, (i64, i64))>,
    {
        let mut dimensions: DimVec = dims.into_iter().filter(|(_, (n, _))| *n != 0).collect();
        dimensions.sort_by(|a, b| a.0.cmp(&b.0));
        let id = Self::calculate_id(&dimensions);
        RationalUnit { dimensions, scale: 1.0, exact: Some(ExactScale::one()), offset: 0.0, exact_offset: None, log: None, id, display_name: None, periodic: false, temperature: TemperatureKind::Unknown }
    }

    /// Returns a copy of this unit with a different scale factor (same dimensions/id). The
    /// factor is a bare `f64`, so the exact scale is no longer known.
    pub fn with_scale(mut self, scale: f64) -> Self {
        self.scale = scale;
        self.exact = None;
        self
    }

    /// The same dimensions measured in the coherent base units: scale 1, exactly.
    pub fn with_unit_scale(mut self) -> Self {
        self.scale = 1.0;
        self.exact = Some(ExactScale::one());
        self
    }

    /// Returns a copy of this unit with an exact scale factor; `scale` is its single rounding.
    pub fn with_exact_scale(mut self, exact: ExactScale) -> Self {
        self.scale = exact.to_f64();
        self.exact = Some(exact);
        self
    }

    /// The factor that turns a magnitude in this unit into one in `target`, which must have the
    /// same dimensions. Both exact scales are divided and the quotient rounded once; if either
    /// is unknown the doubles are divided instead.
    pub fn ratio_to(&self, target: &Self) -> f64 {
        match (&self.exact, &target.exact) {
            (Some(from), Some(to)) => from.div(to).to_f64(),
            _ => self.scale / target.scale,
        }
    }

    /// Returns a copy of this unit with an additive offset, making it an absolute affine
    /// unit (`base = value * scale + offset`), e.g. `K.with_offset(273.15)` is degC.
    pub fn with_offset(mut self, offset: f64) -> Self {
        self.offset = offset;
        self.exact_offset = None;
        self
    }

    /// Returns a copy of this unit with an exact additive zero point; `offset` is its single rounding.
    pub fn with_exact_offset(mut self, exact: ExactScale) -> Self {
        self.offset = exact.to_f64();
        self.exact_offset = Some(exact);
        self
    }

    /// The coefficients of the conversion to `target`, which must have the same dimensions:
    /// `new = old * scale + shift`. Each is the exact value rounded once when the scales and the
    /// zero points are known exactly, so 212 degF is exactly 100 degC; otherwise it is computed
    /// from the doubles. A conversion without zero points has a zero shift.
    pub fn affine_to(&self, target: &Self) -> (f64, f64) {
        let scale = self.ratio_to(target);
        let shift = match (self.exact_zero_point(), target.exact_zero_point(), &target.exact) {
            (Some(from), Some(to), Some(divisor)) => ExactScale::shifted_quotient(from, to, divisor),
            _ => (self.offset - target.offset) / target.scale,
        };
        (scale, shift)
    }

    /// The coefficients of [`RationalUnit::affine_to`] before their rounding, written as
    /// [`ExactScale::ratio_text`] writes a value: `("5/9", "45967/180")` from degF to K. `None` when a
    /// scale or a zero point is known only as a double.
    pub fn exact_affine_to(&self, target: &Self) -> Option<(String, String)> {
        let (from, to) = (self.exact.as_ref()?, target.exact.as_ref()?);
        let (from_zero, to_zero) = (self.exact_zero_point()?, target.exact_zero_point()?);
        Some((from.div(to).ratio_text(), ExactScale::shifted_quotient_text(from_zero, to_zero, to)))
    }

    /// The zero point as an exact value: `Some(None)` when it is zero, `Some(Some(e))` when it is
    /// known, `None` when it is not.
    fn exact_zero_point(&self) -> Option<Option<&ExactScale>> {
        if self.offset == 0.0 {
            Some(None)
        } else {
            self.exact_offset.as_ref().map(Some)
        }
    }

    /// Returns a copy of this unit as a level: dimensionless, scale 1, and the given logarithm.
    pub fn with_log(mut self, log: LogScale) -> Self {
        self.log = Some(log);
        self
    }

    /// True for a level (`dB`, `pH`).
    pub fn is_logarithmic(&self) -> bool {
        self.log.is_some()
    }

    /// A bare number: no dimensions, scale 1, not a level. Multiplying by it changes nothing.
    pub fn is_plain_number(&self) -> bool {
        self.log.is_none() && self.dimensions.is_empty() && (self.scale - 1.0).abs() < 1e-9
    }

    /// A ratio: no dimensions and not a level, in any scale (a plain number, `%`, `ppm`). What scales a quantity
    /// without changing what kind of quantity it is.
    fn is_ratio(&self) -> bool {
        self.log.is_none() && self.dimensions.is_empty()
    }

    /// A level stands alone: `dB/km` or `dB^2` would keep the number and lose the logarithm
    /// it is the level of. `result` is what `operands` combined into; if a level went in and
    /// no level came out, say so instead of returning a plain ratio.
    pub fn refuse_logarithmic_compound(operands: &[&Self], result: &Self) -> PhysureResult<()> {
        match operands.iter().find(|unit| unit.is_logarithmic()) {
            Some(level) if !result.is_logarithmic() => Err(PhysureError::Generic(format!(
                "the logarithmic unit '{}' cannot be part of a product, quotient or power of units; convert it to a ratio first",
                level.__repr__()
            ))),
            _ => Ok(()),
        }
    }

    /// True for absolute affine units — the temperature scales. Their arithmetic is not
    /// closed (5 degC * 2 is not 10 degC), so operations normalise them via `to_delta` first.
    pub fn is_affine(&self) -> bool {
        self.offset != 0.0
    }

    /// A temperature interval: a unit the catalog flags `interval` (`delta_celsius`, `delta_fahrenheit` and their
    /// aliases and prefixed forms, a user's own `dT = 1.0, O, interval`), or what the core's arithmetic makes one (see
    /// [`RationalUnit::temperature`]). The catalog makes `delta_celsius` a kelvin, so the flag is all that tells them
    /// apart, whatever name the unit is written by. A `K` or `degR` written by hand sits on an absolute scale and stands
    /// for a point or an interval alike, so it is not one; a `K` the arithmetic made an interval (`T2 - T1` of two
    /// points, printed `K`) is.
    pub fn is_interval(&self) -> bool {
        self.temperature == TemperatureKind::Interval && !self.is_affine() && self.log.is_none()
    }

    /// The kind field says interval, whatever the unit is (what the unit algebra carries; [`RationalUnit::is_interval`]
    /// is what a consumer reads).
    fn has_interval_kind(&self) -> bool {
        self.temperature == TemperatureKind::Interval
    }

    /// `Interval` when `kept`, `Unknown` otherwise.
    fn kept_interval(kept: bool) -> TemperatureKind {
        if kept { TemperatureKind::Interval } else { TemperatureKind::Unknown }
    }

    /// A temperature point: a unit with a zero point (`degC`, `degF`, [`RationalUnit::is_affine`]), or a unit without
    /// one that holds a known absolute temperature ([`TemperatureKind::Point`]: `20 degC => K`, and that point moved by
    /// an interval). A `K` written by hand is not one: it stands for a point or an interval alike.
    pub fn is_point(&self) -> bool {
        self.is_affine() || (self.temperature == TemperatureKind::Point && self.log.is_none())
    }

    /// The kind of temperature a number in this unit is, as a consumer reads it: a unit with a zero point is a point.
    pub fn temperature_kind(&self) -> TemperatureKind {
        if self.is_point() {
            TemperatureKind::Point
        } else if self.is_interval() {
            TemperatureKind::Interval
        } else {
            TemperatureKind::Unknown
        }
    }

    /// The unit of a sum (`subtract` false) or a difference of a quantity in this unit and one in `other`, of the same
    /// dimensions and neither with a zero point nor a level: this unit, as it was written, of the kind the two kinds
    /// make. A point moved by an interval is a point (point + interval, interval + point, point - interval), two
    /// points make an interval (point - point) and two intervals an interval. A plain `K` is of unknown kind (an
    /// absolute temperature or a difference), and so is anything it is added to or subtracted from: `300 K + 5
    /// delta_degC` compares with a point and is 31.85 degC. A sum of two points is of unknown kind, not refused: `(T1
    /// + T2) / 2` is an average. Interval - point has no meaning and is of unknown kind (with a zero point the core
    /// refuses it).
    pub fn sum_unit(&self, other: &Self, subtract: bool) -> Self {
        use TemperatureKind::{Interval, Point, Unknown};
        let mut unit = self.clone();
        unit.temperature = match (self.temperature_kind(), other.temperature_kind(), subtract) {
            (Point, Interval, _) | (Interval, Point, false) => Point,
            (Point, Point, true) | (Interval, Interval, _) => Interval,
            _ => Unknown,
        };
        unit
    }

    /// The unit a quantity in `from` takes when it is converted to this unit: this unit, of the kind `from` holds
    /// (see the note after [`TemperatureKind`]). A point stays a point in a unit without a zero point that is not an
    /// interval (`20 degC => K`, `68 degF => degR`, `T => mK` of a point `T`); an interval stays an interval in a unit
    /// without a zero point (`5 delta_degC => K`, `(T2 - T1) => mK`). The other pairs are refused before
    /// (`Quantity::convert_to`, [`RationalUnit::point_against_interval`]).
    pub fn converted_from(&self, from: &Self) -> Self {
        let mut unit = self.clone();
        if !self.is_affine() && self.log.is_none() {
            if from.is_point() && !self.is_interval() {
                unit.temperature = TemperatureKind::Point;
            } else if from.is_interval() {
                unit.temperature = TemperatureKind::Interval;
            }
        }
        unit
    }

    /// A temperature point (`degC`, `degF`, a `K` that holds a point: [`RationalUnit::is_point`]) against a temperature
    /// interval ([`RationalUnit::is_interval`]), in either order: two kinds that no comparison relates, as no sum of
    /// two points has a meaning. Point with point, interval with interval, and a `K` of unknown kind with either are
    /// not.
    pub fn point_against_interval(&self, other: &Self) -> bool {
        (self.is_point() && other.is_interval()) || (other.is_point() && self.is_interval())
    }

    /// The purely multiplicative unit measuring *intervals* on this scale: degC => K,
    /// degF => 5/9 K. Dropping the offset is what makes a temperature *difference*
    /// meaningful, so this is the form every arithmetic operation works in.
    pub fn to_delta(&self) -> Self {
        let mut u = self.clone();
        u.offset = 0.0;
        u.exact_offset = None;
        u
    }

    pub fn dimensions_map(&self) -> HashMap<String, (i64, i64)> {
        self.dimensions.iter().cloned().collect()
    }

    pub fn dimensionless() -> Self {
        RationalUnit {
            dimensions: DimVec::new(),
            scale: 1.0,
            exact: Some(ExactScale::one()),
            offset: 0.0,
            exact_offset: None,
            log: None,
            id: 0,
            display_name: None,
            periodic: false,
            temperature: TemperatureKind::Unknown,
        }
    }

    pub fn base(name: &str) -> Self {
        let mut u = Self::new_from_dimensions([(name.to_string(), (1, 1))]);
        u.display_name = Some(name.to_string());
        u
    }

    /// True if `other` has the same physical dimensions (ignoring scale) as `self`.
    pub fn same_dimensions(&self, other: &Self) -> bool {
        self.dimensions == other.dimensions
    }

    /// The base units of this unit that are not markers, with their exponents: its physical part.
    fn physical_part(&self) -> impl Iterator<Item = &(String, (i64, i64))> {
        self.dimensions.iter().filter(|(symbol, _)| !MARKERS.contains(&symbol.as_str()))
    }

    fn marker_kind(&self) -> MarkerKind {
        match (self.get_exponent("rad").is_some(), self.get_exponent("sr").is_some()) {
            (false, false) => MarkerKind::Plain,
            (true, false) => MarkerKind::Radian,
            (false, true) => MarkerKind::Steradian,
            (true, true) => MarkerKind::Mixed,
        }
    }

    /// Whether a *conversion* from this unit to `target` is allowed.
    ///
    /// Identical base exponents always convert, as they always did. Otherwise, in `Dimensionless` mode, a marker
    /// (`rad`, `sr`) may be read as 1 when the rest of the unit agrees and `[Compatibility]` grants it: `m·rad/s`
    /// converts to `m/s`, `deg` to `unity`, `cd/m²` to `lx`. It never does for a level, for the `periodic` hertz
    /// (a frequency and an angular frequency differ by 2π), for one marker against another, or for two exponents
    /// of the same marker. A sum or a comparison does not call this: it keeps `same_dimensions`.
    ///
    /// The `periodic` flag follows how a unit is written, not what it is: `Hz`, `kHz`, `Hz^1` and `Hz*unity` carry
    /// it, while `Hz^2/Hz` and `Hz*s*Hz` are the hertz and carry none, so a conversion to them is not refused.
    pub fn convertible_to(&self, target: &Self) -> bool {
        if self.same_dimensions(target) {
            return true;
        }
        if angle_mode() == AngleMode::Dimension
            || self.is_logarithmic()
            || target.is_logarithmic()
            || self.periodic
            || target.periodic
            || !self.physical_part().eq(target.physical_part())
        {
            return false;
        }
        match (self.marker_kind(), target.marker_kind()) {
            (MarkerKind::Plain, kind) | (kind, MarkerKind::Plain) => kind.reads_as_plain(),
            _ => false,
        }
    }

    pub fn get_exponent(&self, base: &str) -> Option<(i64, i64)> {
        self.dimensions
            .binary_search_by(|(k, _)| k.as_str().cmp(base))
            .ok()
            .map(|idx| self.dimensions[idx].1)
    }

    /// The product of two units, or an error when an exponent of it does not fit in a 64-bit fraction.
    pub fn try_mul(&self, other: &Self) -> PhysureResult<Self> {
        let new_dims = combine_dimensions(&self.dimensions, &other.dimensions, false).ok_or_else(exponent_overflow)?;
        Ok(self.mul_with_dims(other, new_dims))
    }

    /// [`RationalUnit::try_mul`] for operands known to fit. It panics, saying why, where they do not: a wrapped
    /// exponent would be a wrong unit. Code that can return an error uses `try_mul`.
    pub fn mul(&self, other: &Self) -> Self {
        self.try_mul(other).unwrap_or_else(|error| panic!("{error}"))
    }

    fn mul_with_dims(&self, other: &Self, new_dims: DimVec) -> Self {
        let id = Self::calculate_id(&new_dims);
        // A level times a plain number keeps the level's name with its `log` below. The level
        // itself has a dimensionless scale of 1, so the plain-operand rule that follows took the
        // plain number's name (none) for `-1 * dB`: `-5 dB` printed `-5.0` while still a level.
        let (display_name, periodic) = if self.log.is_some() && other.is_plain_number() {
            (self.display_name.clone(), self.periodic)
        } else if other.log.is_some() && self.is_plain_number() {
            (other.display_name.clone(), other.periodic)
        } else if other.dimensions.is_empty() && (other.scale - 1.0).abs() < 1e-9 {
            (self.display_name.clone(), self.periodic)
        } else if self.dimensions.is_empty() && (self.scale - 1.0).abs() < 1e-9 {
            (other.display_name.clone(), other.periodic)
        } else {
            (None, false)
        };
        // an interval scaled by a ratio (`2`, `50 %`), in either order, is an interval; with a dimension it is not
        let temperature = Self::kept_interval((self.has_interval_kind() && other.is_ratio()) || (other.has_interval_kind() && self.is_ratio()));
        let exact = match (&self.exact, &other.exact) {
            (Some(a), Some(b)) => Some(a.mul(b)),
            _ => None,
        };
        let scale = exact.as_ref().map_or(self.scale * other.scale, ExactScale::to_f64);
        // No offset on a product: `degC * m` has no zero point to speak of. Callers that hold
        // an affine operand must `to_delta` it (and shift its magnitude) before multiplying.
        // A level times a plain number is still that level (`10 dB * 2`); with anything else it
        // is no level at all, which `refuse_logarithmic_compound` reports to whoever can fail.
        let log = if other.is_plain_number() {
            self.log
        } else if self.is_plain_number() {
            other.log
        } else {
            None
        };
        RationalUnit { dimensions: new_dims, scale, exact, offset: 0.0, exact_offset: None, log, id, display_name, periodic, temperature }
    }

    /// The quotient of two units, or an error when an exponent of it does not fit in a 64-bit fraction.
    pub fn try_div(&self, other: &Self) -> PhysureResult<Self> {
        let new_dims = combine_dimensions(&self.dimensions, &other.dimensions, true).ok_or_else(exponent_overflow)?;
        Ok(self.div_with_dims(other, new_dims))
    }

    /// [`RationalUnit::try_div`] for operands known to fit; it panics, saying why, where they do not.
    pub fn div(&self, other: &Self) -> Self {
        self.try_div(other).unwrap_or_else(|error| panic!("{error}"))
    }

    fn div_with_dims(&self, other: &Self, new_dims: DimVec) -> Self {
        let id = Self::calculate_id(&new_dims);
        let (display_name, periodic) = if other.dimensions.is_empty() && (other.scale - 1.0).abs() < 1e-9 {
            (self.display_name.clone(), self.periodic)
        } else {
            (None, false)
        };
        // an interval over a ratio is an interval; a ratio over an interval, or anything over a dimension, is not
        let temperature = Self::kept_interval(self.has_interval_kind() && other.is_ratio());
        let exact = match (&self.exact, &other.exact) {
            (Some(a), Some(b)) => Some(a.div(b)),
            _ => None,
        };
        let scale = exact.as_ref().map_or(self.scale / other.scale, ExactScale::to_f64);
        let log = if other.is_plain_number() { self.log } else { None };
        RationalUnit { dimensions: new_dims, scale, exact, offset: 0.0, exact_offset: None, log, id, display_name, periodic, temperature }
    }

    /// This unit raised to `exp_r`, or an error when an exponent of the result does not fit in a 64-bit fraction
    /// (`(m^4611686018427387904)^3`).
    pub fn try_pow(&self, exp_r: Rational64) -> PhysureResult<Self> {
        let mut new_dims = DimVec::new();
        for (base, (num, den)) in &self.dimensions {
            let res = Rational64::new(*num, *den).checked_mul(&exp_r).ok_or_else(exponent_overflow)?;
            if *res.numer() != 0 {
                new_dims.push((base.clone(), (*res.numer(), *res.denom())));
            }
        }
        Ok(self.pow_with_dims(exp_r, new_dims))
    }

    /// [`RationalUnit::try_pow`] for an exponent known to fit; it panics, saying why, where it does not.
    pub fn pow(&self, exp_r: Rational64) -> Self {
        self.try_pow(exp_r).unwrap_or_else(|error| panic!("{error}"))
    }

    fn pow_with_dims(&self, exp_r: Rational64, new_dims: DimVec) -> Self {
        let id = Self::calculate_id(&new_dims);
        let exp_f = *exp_r.numer() as f64 / *exp_r.denom() as f64;
        // A whole power of an exact scale stays exact. A fractional one does not (Python falls
        // back to a float there too), except that 1 to any power is 1.
        let exact = match &self.exact {
            Some(e) if e.is_one() => Some(ExactScale::one()),
            Some(e) if *exp_r.denom() == 1 => e.powi(*exp_r.numer()),
            _ => None,
        };
        let scale = exact.as_ref().map_or(self.scale.powf(exp_f), ExactScale::to_f64);
        let log = if exp_r == Rational64::from_integer(1) { self.log } else { None };
        let periodic = exp_r == Rational64::from_integer(1) && self.periodic;
        // the first power is the unit itself, of its kind; any other power is not a temperature
        let temperature = if exp_r == Rational64::from_integer(1) { self.temperature } else { TemperatureKind::Unknown };
        // the first power is the unit itself: `(5 dB)^1` is still `5 dB`, by name too
        let display_name = if exp_r == Rational64::from_integer(1) { self.display_name.clone() } else { None };
        RationalUnit { dimensions: new_dims, scale, exact, offset: 0.0, exact_offset: None, log, id, display_name, periodic, temperature }
    }

    /// Maps a dimension signature to its named SI derived unit, where one exists.
    ///
    /// Only units whose dimensions uniquely identify them are listed: SI defines
    /// several derived units that are dimensionally identical to another (e.g.
    /// becquerel and hertz are both `s^-1`; gray and sievert are both `m^2*s^-2`),
    /// and pure dimensional analysis can't disambiguate those — they're
    /// intentionally omitted rather than guessed.
    pub fn known_derived_symbol(&self) -> Option<&'static str> {
        let dims: Vec<(&str, i64, i64)> = self.dimensions.iter().map(|(k, (n, d))| (k.as_str(), *n, *d)).collect();
        match dims.as_slice() {
            [("kg", 1, 1), ("m", 1, 1), ("s", -2, 1)] => Some("N"),
            [("kg", 1, 1), ("m", 2, 1), ("s", -2, 1)] => Some("J"),
            [("kg", 1, 1), ("m", 2, 1), ("s", -3, 1)] => Some("W"),
            [("kg", 1, 1), ("m", -1, 1), ("s", -2, 1)] => Some("Pa"),
            [("A", 1, 1), ("s", 1, 1)] => Some("C"),
            [("s", -1, 1)] => Some("Hz"),
            [("A", -1, 1), ("kg", 1, 1), ("m", 1, 1), ("s", -3, 1)] => Some("N/C"),
            [("A", -1, 1), ("kg", 1, 1), ("m", 2, 1), ("s", -3, 1)] => Some("V"),
            [("A", -2, 1), ("kg", 1, 1), ("m", 2, 1), ("s", -3, 1)] => Some("Ω"),
            [("A", 2, 1), ("kg", -1, 1), ("m", -2, 1), ("s", 4, 1)] => Some("F"),
            [("A", 2, 1), ("kg", -1, 1), ("m", -2, 1), ("s", 3, 1)] => Some("S"),
            [("A", -1, 1), ("kg", 1, 1), ("m", 2, 1), ("s", -2, 1)] => Some("Wb"),
            [("A", -1, 1), ("kg", 1, 1), ("s", -2, 1)] => Some("T"),
            [("A", -2, 1), ("kg", 1, 1), ("m", 2, 1), ("s", -2, 1)] => Some("H"),
            [("cd", 1, 1), ("m", -2, 1)] => Some("lx"),
            [("mol", 1, 1), ("s", -1, 1)] => Some("kat"),
            _ => None,
        }
    }

    pub fn base_repr(&self) -> String {
        if self.dimensions.is_empty() {
            return String::new();
        }
        let mut parts = Vec::new();
        for (base, (num, den)) in &self.dimensions {
            if *num == 1 && *den == 1 {
                parts.push(base.clone());
            } else if *den == 1 {
                parts.push(format!("{}^{}", base, num));
            } else {
                // parenthesised so that the unit parser reads it back: `m^1/2` is `m^1` divided by 2
                parts.push(format!("{}^({}/{})", base, num, den));
            }
        }
        parts.join(" * ")
    }

    fn si_prefix_for_scale(scale: f64) -> Option<&'static str> {
        if (scale - 1.0).abs() < 1e-9 {
            Some("")
        } else if (scale - 1e3).abs() < 1e-6 {
            Some("k")
        } else if (scale - 1e6).abs() < 1e-3 {
            Some("M")
        } else if (scale - 1e9).abs() < 1.0 {
            Some("G")
        } else if (scale - 1e12).abs() < 1e3 {
            Some("T")
        } else if (scale - 1e-3).abs() < 1e-9 {
            Some("m")
        } else if (scale - 1e-6).abs() < 1e-12 {
            Some("µ")
        } else if (scale - 1e-9).abs() < 1e-15 {
            Some("n")
        } else {
            None
        }
    }

    /// The unit as a product of its symbols, the way a `CompoundUnit` prints: the symbols in
    /// alphabetical order, positive exponents above the bar and negative ones below it, `kg·m/s²`,
    /// `kg/(m·s²)`, `1/s`. It reads the dimensions as symbols, so it is meant for a unit parsed
    /// with `Parser::parse_expression_atomic`.
    pub fn symbolic_repr(&self) -> String {
        unit_text(&self.dimensions)
    }

    pub fn __repr__(&self) -> String {
        if let Some(ref name) = self.display_name {
            return name.clone();
        }
        if let Some(known) = self.known_derived_symbol() {
            if let Some(prefix) = Self::si_prefix_for_scale(self.scale) {
                return format!("{}{}", prefix, known);
            }
        }
        self.base_repr()
    }

    pub fn __eq__(&self, other: &RationalUnit) -> bool {
        self.id == other.id
    }

    pub fn __hash__(&self) -> u64 {
        self.id
    }

    pub fn to_string(&self, _system: Option<()>, _use_alias: bool, _alias_preference: Option<()>) -> String {
        self.__repr__()
    }
}
