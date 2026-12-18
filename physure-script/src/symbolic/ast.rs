use physure_core::units::RationalUnit;
use physure_core::error::{PhysureError, PhysureResult};
use num_rational::Rational64;
use num_traits::FromPrimitive;

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Number(f64),
    Symbol(String),
    Quantity(String, RationalUnit),
    Add(Vec<Node>),
    Mul(Vec<Node>),
    Sub(Box<Node>, Box<Node>),
    Div(Box<Node>, Box<Node>),
    Pow(Box<Node>, Box<Node>),
    Sin(Box<Node>),
    Cos(Box<Node>),
    Tan(Box<Node>),
    Cot(Box<Node>),
    Sec(Box<Node>),
    Csc(Box<Node>),
    Arcsin(Box<Node>),
    Arccos(Box<Node>),
    Arctan(Box<Node>),
    Arccot(Box<Node>),
    Arcsec(Box<Node>),
    Arccsc(Box<Node>),
    Sinh(Box<Node>),
    Cosh(Box<Node>),
    Tanh(Box<Node>),
    Coth(Box<Node>),
    Sech(Box<Node>),
    Csch(Box<Node>),
    Ln(Box<Node>),
    Exp(Box<Node>),
    Abs(Box<Node>),
    Sqrt(Box<Node>),
    Equation(Box<Node>, Box<Node>),
    Integral(Box<Node>, String),
}

/// The unit of a sum: that of its terms, which must agree (a term whose unit is unknown agrees with any).
fn infer_sum_unit(terms: &[Node]) -> PhysureResult<Option<RationalUnit>> {
    let mut result: Option<RationalUnit> = None;
    for t in terms {
        let Some(u) = t.infer_unit()? else {
            continue;
        };
        match &result {
            None => result = Some(u),
            Some(existing) if *existing != u => {
                return Err(PhysureError::IncompatibleDimensions {
                    op: "Add",
                    dim1: existing.__repr__(),
                    dim2: u.__repr__(),
                });
            }
            _ => {}
        }
    }
    Ok(result)
}

fn infer_product_unit(factors: &[Node]) -> PhysureResult<Option<RationalUnit>> {
    let mut acc: Option<RationalUnit> = None;
    for f in factors {
        if let Some(u) = f.infer_unit()? {
            acc = Some(match acc {
                Some(a) => a.try_mul(&u)?,
                None => u,
            });
        }
    }
    Ok(acc)
}

fn infer_quotient_unit(a: &Node, b: &Node) -> PhysureResult<Option<RationalUnit>> {
    let ua = a.infer_unit()?;
    let ub = b.infer_unit()?;
    Ok(match (ua, ub) {
        (Some(a), Some(b)) => Some(a.try_div(&b)?),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(RationalUnit::dimensionless().try_div(&b)?),
        (None, None) => None,
    })
}

fn infer_power_unit(base: &Node, exp: &Node) -> PhysureResult<Option<RationalUnit>> {
    let Some(u) = base.infer_unit()? else {
        return Ok(None);
    };
    if let Node::Number(n) = *exp {
        let r = Rational64::from_f64(n).unwrap_or(Rational64::new(0, 1));
        Ok(Some(u.try_pow(r)?))
    } else {
        Err(PhysureError::NonConstantExponent("Cannot raise a dimensioned quantity to a non-constant power".to_string()))
    }
}

fn infer_equation_unit(a: &Node, b: &Node) -> PhysureResult<Option<RationalUnit>> {
    let ua = a.infer_unit()?;
    let ub = b.infer_unit()?;
    if let (Some(x), Some(y)) = (&ua, &ub) {
        if x != y {
            return Err(PhysureError::IncompatibleDimensions {
                op: "Equation",
                dim1: x.__repr__(),
                dim2: y.__repr__(),
            });
        }
    }
    Ok(ua.or(ub))
}

impl Node {
    pub fn infer_unit(&self) -> PhysureResult<Option<RationalUnit>> {
        match self {
            Node::Number(_) => Ok(Some(RationalUnit::dimensionless())),
            Node::Symbol(_) => Ok(None),
            Node::Quantity(_, u) => Ok(Some(u.clone())),
            Node::Add(terms) => infer_sum_unit(terms),
            Node::Sub(a, b) => Node::Add(vec![(**a).clone(), (**b).clone()]).infer_unit(),
            Node::Mul(factors) => infer_product_unit(factors),
            Node::Div(a, b) => infer_quotient_unit(a, b),
            Node::Pow(base, exp) => infer_power_unit(base, exp),
            Node::Sin(u) | Node::Cos(u) | Node::Tan(u) | Node::Cot(u) | Node::Sec(u) | Node::Csc(u) |
            Node::Arcsin(u) | Node::Arccos(u) | Node::Arctan(u) | Node::Arccot(u) | Node::Arcsec(u) | Node::Arccsc(u) |
            Node::Sinh(u) | Node::Cosh(u) | Node::Tanh(u) | Node::Coth(u) | Node::Sech(u) | Node::Csch(u) |
            Node::Ln(u) | Node::Exp(u) => {
                if let Some(unit) = u.infer_unit()? {
                    if !unit.dimensions.is_empty() {
                        return Err(PhysureError::Generic("Transcendental function argument must be dimensionless".to_string()));
                    }
                }
                Ok(None)
            }
            Node::Abs(u) => u.infer_unit(),
            Node::Sqrt(u) => u.infer_unit()?.map(|unit| unit.try_pow(Rational64::new(1, 2))).transpose(),
            Node::Equation(a, b) => infer_equation_unit(a, b),
            Node::Integral(u, _) => u.infer_unit(),
        }
    }

    pub fn simplify(&self) -> Node {
        let simplified = match self {
            Node::Number(_) | Node::Symbol(_) | Node::Quantity(..) => self.clone(),
            Node::Add(terms) => simplify_add(terms.iter().map(Node::simplify).collect()),
            Node::Sub(a, b) => simplify_sub(a.simplify(), b.simplify()),
            Node::Mul(factors) => simplify_mul(factors.iter().map(Node::simplify).collect()),
            Node::Div(a, b) => simplify_div(a.simplify(), b.simplify()),
            Node::Pow(base, exp) => simplify_pow(base.simplify(), exp.simplify()),
            Node::Sin(u) => Node::Sin(Box::new(u.simplify())),
            Node::Cos(u) => Node::Cos(Box::new(u.simplify())),
            Node::Tan(u) => Node::Tan(Box::new(u.simplify())),
            Node::Cot(u) => Node::Cot(Box::new(u.simplify())),
            Node::Sec(u) => Node::Sec(Box::new(u.simplify())),
            Node::Csc(u) => Node::Csc(Box::new(u.simplify())),
            Node::Arcsin(u) => Node::Arcsin(Box::new(u.simplify())),
            Node::Arccos(u) => Node::Arccos(Box::new(u.simplify())),
            Node::Arctan(u) => Node::Arctan(Box::new(u.simplify())),
            Node::Arccot(u) => Node::Arccot(Box::new(u.simplify())),
            Node::Arcsec(u) => Node::Arcsec(Box::new(u.simplify())),
            Node::Arccsc(u) => Node::Arccsc(Box::new(u.simplify())),
            Node::Sinh(u) => Node::Sinh(Box::new(u.simplify())),
            Node::Cosh(u) => Node::Cosh(Box::new(u.simplify())),
            Node::Tanh(u) => Node::Tanh(Box::new(u.simplify())),
            Node::Coth(u) => Node::Coth(Box::new(u.simplify())),
            Node::Sech(u) => Node::Sech(Box::new(u.simplify())),
            Node::Csch(u) => Node::Csch(Box::new(u.simplify())),
            Node::Abs(u) => Node::Abs(Box::new(u.simplify())),
            Node::Sqrt(u) => Node::Sqrt(Box::new(u.simplify())),
            Node::Equation(a, b) => Node::Equation(Box::new(a.simplify()), Box::new(b.simplify())),
            Node::Integral(u, v) => Node::Integral(Box::new(u.simplify()), v.clone()),
            Node::Ln(u) => {
                let su = u.simplify();
                match su {
                    Node::Number(n) if n == 1.0 => Node::Number(0.0),
                    Node::Exp(inner) => *inner,
                    _ => Node::Ln(Box::new(su)),
                }
            },
            Node::Exp(u) => {
                let su = u.simplify();
                match su {
                    Node::Number(n) if n == 0.0 => Node::Number(1.0),
                    // `exp(ln(a))` is `a` only where `ln(a)` exists: a number that is not positive has no logarithm
                    Node::Ln(inner) if !matches!(*inner, Node::Number(n) if n <= 0.0) => *inner,
                    _ => Node::Exp(Box::new(su)),
                }
            },
        };
        fold_numeric_unary(simplified)
    }

    /// Whether this expression divides by an exact zero somewhere (`1/0`, `0^-1`): it is undefined, so no rewrite
    /// that assumes a defined value applies to it. Ask it of a simplified tree, where `x - x` has become `0`.
    pub fn has_zero_denominator(&self) -> bool {
        match self {
            Node::Number(_) | Node::Symbol(_) | Node::Quantity(..) => false,
            Node::Div(a, b) => {
                matches!(**b, Node::Number(d) if d == 0.0) || a.has_zero_denominator() || b.has_zero_denominator()
            }
            Node::Pow(a, b) => zero_to_negative(a, b) || a.has_zero_denominator() || b.has_zero_denominator(),
            Node::Add(terms) | Node::Mul(terms) => terms.iter().any(Node::has_zero_denominator),
            Node::Sub(a, b) | Node::Equation(a, b) => a.has_zero_denominator() || b.has_zero_denominator(),
            Node::Sin(u) | Node::Cos(u) | Node::Tan(u) | Node::Cot(u) | Node::Sec(u) | Node::Csc(u) |
            Node::Arcsin(u) | Node::Arccos(u) | Node::Arctan(u) | Node::Arccot(u) | Node::Arcsec(u) | Node::Arccsc(u) |
            Node::Sinh(u) | Node::Cosh(u) | Node::Tanh(u) | Node::Coth(u) | Node::Sech(u) | Node::Csch(u) |
            Node::Ln(u) | Node::Exp(u) | Node::Abs(u) | Node::Sqrt(u) | Node::Integral(u, _) => u.has_zero_denominator(),
        }
    }
}

/// Zero to a negative power, a division by zero in disguise.
fn zero_to_negative(base: &Node, exp: &Node) -> bool {
    matches!((base, exp), (Node::Number(b), Node::Number(e)) if *b == 0.0 && *e < 0.0)
}

fn as_number(node: &Node) -> Option<f64> {
    match node {
        Node::Number(v) => Some(*v),
        _ => None,
    }
}

/// Evaluates a unary function applied to a numeric literal (`sin(0)` -> `0`).
///
/// Only whole-number results are folded, so the closed forms stay readable:
/// `ln(2)` and `exp(1)` survive as themselves (a Taylor series about a non-zero
/// point keeps `exp(1)` coefficients, the way sympy keeps `E`) while `cos(0)`
/// collapses to `1`. Non-finite results (`ln(0)`, `sqrt(-1)`) are also left
/// symbolic, so an undefined point stays visible instead of printing `inf`/`NaN`.
fn fold_numeric_unary(node: Node) -> Node {
    let folded = match &node {
        Node::Sin(u) => as_number(u).map(f64::sin),
        Node::Cos(u) => as_number(u).map(f64::cos),
        Node::Tan(u) => as_number(u).map(f64::tan),
        Node::Cot(u) => as_number(u).map(|v| 1.0 / v.tan()),
        Node::Sec(u) => as_number(u).map(|v| 1.0 / v.cos()),
        Node::Csc(u) => as_number(u).map(|v| 1.0 / v.sin()),
        Node::Arcsin(u) => as_number(u).map(f64::asin),
        Node::Arccos(u) => as_number(u).map(f64::acos),
        Node::Arctan(u) => as_number(u).map(f64::atan),
        Node::Arccot(u) => as_number(u).map(|v| (1.0 / v).atan()),
        Node::Arcsec(u) => as_number(u).map(|v| (1.0 / v).acos()),
        Node::Arccsc(u) => as_number(u).map(|v| (1.0 / v).asin()),
        Node::Sinh(u) => as_number(u).map(f64::sinh),
        Node::Cosh(u) => as_number(u).map(f64::cosh),
        Node::Tanh(u) => as_number(u).map(f64::tanh),
        Node::Coth(u) => as_number(u).map(|v| 1.0 / v.tanh()),
        Node::Sech(u) => as_number(u).map(|v| 1.0 / v.cosh()),
        Node::Csch(u) => as_number(u).map(|v| 1.0 / v.sinh()),
        Node::Ln(u) => as_number(u).map(f64::ln),
        Node::Exp(u) => as_number(u).map(f64::exp),
        Node::Abs(u) => as_number(u).map(f64::abs),
        Node::Sqrt(u) => as_number(u).map(f64::sqrt),
        _ => None,
    };
    match folded {
        Some(v) if v.is_finite() && v.fract() == 0.0 => Node::Number(v),
        _ => node,
    }
}

pub fn flatten_add(terms: Vec<Node>) -> Vec<Node> {
    let mut out = Vec::new();
    for t in terms {
        if let Node::Add(inner) = t {
            out.extend(flatten_add(inner));
        } else {
            out.push(t);
        }
    }
    out
}

pub fn flatten_mul(factors: Vec<Node>) -> Vec<Node> {
    let mut out = Vec::new();
    for f in factors {
        if let Node::Mul(inner) = f {
            out.extend(flatten_mul(inner));
        } else {
            out.push(f);
        }
    }
    out
}

fn sort_key(n: &Node) -> String {
    format!("{n:?}")
}

/// The terms with the same base added up into one coefficient each, in the order the bases first appear.
fn collect_like_terms(rest: Vec<Node>) -> Vec<(Node, f64)> {
    let mut collected: Vec<(Node, f64)> = Vec::new();
    for t in rest {
        let (coeff, base) = extract_coeff(t);
        if let Some(entry) = collected.iter_mut().find(|(n, _)| *n == base) {
            entry.1 += coeff;
        } else {
            collected.push((base, coeff));
        }
    }
    collected
}

/// `count * t`, written as `t` itself when the count is 1 and with the count as the first factor of a product.
fn scaled_term(t: Node, count: f64) -> Node {
    if count == 1.0 {
        return t;
    }
    match t {
        Node::Mul(mut factors) => {
            factors.insert(0, Node::Number(count));
            Node::Mul(factors)
        }
        _ => Node::Mul(vec![Node::Number(count), t]),
    }
}

fn simplify_add(terms: Vec<Node>) -> Node {
    let flat = flatten_add(terms);
    if flat.iter().any(Node::has_zero_denominator) {
        return Node::Add(flat);
    }
    let mut const_sum = 0.0;
    let mut rest: Vec<Node> = Vec::new();
    for t in flat {
        match t {
            Node::Number(n) => const_sum += n,
            other => rest.push(other),
        }
    }
    let mut out_terms: Vec<Node> = collect_like_terms(rest)
        .into_iter()
        .filter(|(_, count)| *count != 0.0)
        .map(|(t, count)| scaled_term(t, count))
        .collect();
    if const_sum != 0.0 || out_terms.is_empty() {
        out_terms.push(Node::Number(const_sum));
    }
    out_terms.sort_by_key(sort_key);
    if out_terms.len() == 1 {
        out_terms.into_iter().next().unwrap()
    } else {
        Node::Add(out_terms)
    }
}

fn extract_coeff(t: Node) -> (f64, Node) {
    match t {
        Node::Mul(factors) => {
            let mut coeff = 1.0;
            let mut rest = Vec::new();
            for f in factors {
                if let Node::Number(n) = f {
                    coeff *= n;
                } else {
                    rest.push(f);
                }
            }
            let base = if rest.len() == 1 {
                rest.into_iter().next().unwrap()
            } else if rest.is_empty() {
                Node::Number(1.0)
            } else {
                Node::Mul(rest)
            };
            (coeff, base)
        }
        _ => (1.0, t),
    }
}

fn simplify_sub(a: Node, b: Node) -> Node {
    if a.has_zero_denominator() || b.has_zero_denominator() {
        return Node::Sub(Box::new(a), Box::new(b));
    }
    if a == b {
        return Node::Number(0.0);
    }
    if let Node::Number(0.0) = b {
        return a;
    }
    if let (Node::Number(x), Node::Number(y)) = (&a, &b) {
        return Node::Number(x - y);
    }
    Node::Sub(Box::new(a), Box::new(b))
}

// Recursively decomposes a product into a constant coefficient plus a multiset of
// (base, signed exponent) pairs, so a `Div` denominator can cancel against a factor
// appearing elsewhere in the same product (e.g. `(V / I) * I` -> `V`).
fn collect_mul_powers(
    nodes: Vec<Node>,
    exponent: f64,
    const_prod: &mut f64,
    powers: &mut Vec<(Node, f64)>,
) {
    for node in nodes {
        match node {
            Node::Number(v) => {
                if v != 0.0 {
                    *const_prod *= v.powf(exponent);
                } else if exponent > 0.0 {
                    *const_prod = 0.0;
                }
            }
            Node::Mul(inner) => collect_mul_powers(flatten_mul(inner), exponent, const_prod, powers),
            Node::Div(num, denom) => {
                collect_mul_powers(vec![*num], exponent, const_prod, powers);
                collect_mul_powers(vec![*denom], -exponent, const_prod, powers);
            }
            Node::Pow(base, exp) => {
                if let Node::Number(e) = *exp {
                    collect_mul_powers(vec![*base], exponent * e, const_prod, powers);
                } else {
                    add_power(Node::Pow(base, exp), exponent, powers);
                }
            }
            other => add_power(other, exponent, powers),
        }
    }
}

fn add_power(node: Node, exp: f64, powers: &mut Vec<(Node, f64)>) {
    if let Some(entry) = powers.iter_mut().find(|(n, _)| *n == node) {
        entry.1 += exp;
    } else {
        powers.push((node, exp));
    }
}

/// The factors with a positive power as the numerator and those with a negative power as the denominator,
/// each raised to the absolute value of its power.
fn split_powers(powers: Vec<(Node, f64)>) -> (Vec<Node>, Vec<Node>) {
    let mut numerator: Vec<Node> = Vec::new();
    let mut denominator: Vec<Node> = Vec::new();
    for (f, exp) in powers {
        if exp == 0.0 {
            continue;
        }
        let dest = if exp > 0.0 {
            &mut numerator
        } else {
            &mut denominator
        };
        let abs_exp = exp.abs();
        dest.push(if abs_exp == 1.0 {
            f
        } else {
            Node::Pow(Box::new(f), Box::new(Node::Number(abs_exp)))
        });
    }
    (numerator, denominator)
}

/// A constant like 1/3 (or -1/3) as its sign and the whole number to divide by; `None` for any other constant.
fn unit_fraction(const_prod: f64) -> Option<f64> {
    if const_prod != 0.0 && const_prod.abs() < 1.0 {
        let recip = (1.0 / const_prod.abs()).round();
        if (1.0 / const_prod.abs() - recip).abs() < 1e-9 && recip > 1.0 {
            return Some(recip);
        }
    }
    None
}

/// The factor itself for one, their product otherwise.
fn single_or_product(mut nodes: Vec<Node>) -> Node {
    if nodes.len() == 1 {
        nodes.remove(0)
    } else {
        Node::Mul(nodes)
    }
}

fn reconstruct_from_powers(const_prod: f64, powers: Vec<(Node, f64)>) -> Node {
    if const_prod == 0.0 {
        return Node::Number(0.0);
    }
    let (mut numerator, mut denominator) = split_powers(powers);

    let extra_denom = unit_fraction(const_prod);
    let const_prod_num = match extra_denom {
        Some(_) if const_prod < 0.0 => -1.0,
        Some(_) => 1.0,
        None => const_prod,
    };

    if const_prod_num != 1.0 || numerator.is_empty() {
        numerator.push(Node::Number(const_prod_num));
    }
    if let Some(d) = extra_denom {
        denominator.push(Node::Number(d));
    }
    numerator.sort_by_key(sort_key);
    let num_node = single_or_product(numerator);

    if denominator.is_empty() {
        return num_node;
    }
    denominator.sort_by_key(sort_key);
    Node::Div(Box::new(num_node), Box::new(single_or_product(denominator)))
}

fn simplify_mul(factors: Vec<Node>) -> Node {
    let flat = flatten_mul(factors);
    if flat.iter().any(Node::has_zero_denominator) {
        return Node::Mul(flat);
    }
    let mut const_prod = 1.0;
    let mut powers: Vec<(Node, f64)> = Vec::new();
    collect_mul_powers(flat, 1.0, &mut const_prod, &mut powers);
    reconstruct_from_powers(const_prod, powers)
}

fn simplify_div(a: Node, b: Node) -> Node {
    // a quotient by an exact zero, or of an undefined part, stays as written: `a / a = 1` and the rest assume a defined value
    if matches!(b, Node::Number(d) if d == 0.0) || a.has_zero_denominator() || b.has_zero_denominator() {
        return Node::Div(Box::new(a), Box::new(b));
    }
    if a == b {
        return Node::Number(1.0);
    }
    if let (Node::Number(x), Node::Number(y)) = (&a, &b) {
        if *y != 0.0 {
            return Node::Number(x / y);
        }
    }
    let mut const_prod = 1.0;
    let mut powers: Vec<(Node, f64)> = Vec::new();
    collect_mul_powers(vec![a], 1.0, &mut const_prod, &mut powers);
    collect_mul_powers(vec![b], -1.0, &mut const_prod, &mut powers);
    reconstruct_from_powers(const_prod, powers)
}

fn simplify_pow(base: Node, exp: Node) -> Node {
    // `(1/0)^0` is not 1 and `0^-1` is not `inf`
    if zero_to_negative(&base, &exp) || base.has_zero_denominator() || exp.has_zero_denominator() {
        return Node::Pow(Box::new(base), Box::new(exp));
    }
    match (&base, &exp) {
        (Node::Number(b), Node::Number(e)) => Node::Number(b.powf(*e)),
        (_, Node::Number(e)) if *e == 1.0 => base,
        (_, Node::Number(e)) if *e == 0.0 => Node::Number(1.0),
        (Node::Number(b), _) if *b == 1.0 => Node::Number(1.0),
        _ => Node::Pow(Box::new(base), Box::new(exp)),
    }
}

pub fn check_add_compat(a: &Node, b: &Node) -> PhysureResult<()> {
    let ua = a.infer_unit()?;
    let ub = b.infer_unit()?;
    if let (Some(x), Some(y)) = (&ua, &ub) {
        if x != y {
            return Err(PhysureError::IncompatibleDimensions {
                op: "Add",
                dim1: x.__repr__(),
                dim2: y.__repr__(),
            });
        }
    }
    Ok(())
}
