//! An expression that divides by zero is undefined and stays so: no rewrite rule replaces it by a finite answer
//! (crucible: `symbolic-domain-preservation`). The parser simplifies what it reads, so the erasure also happened
//! before any function ran: `simplify("1/0")` was `1`, `deriv("1/0", "x")` was `0` and `simplify("exp(ln(-1))")`
//! was `-1`, and the program went on with a finite number. "Undefined" is an exact zero in a denominator, or zero
//! to a negative power; a logarithm of a number that is not positive is not defined either.

use physure_script::interpreter::eval_phs;
use physure_script::value::PhsValue;

/// The text a symbolic call returns, after `use * from calc`.
fn symbolic(call: &str) -> String {
    let values = eval_phs(&format!("use * from calc\n{call}\n")).unwrap_or_else(|e| panic!("{call} failed: {e}"));
    match values.last() {
        Some(PhsValue::String(text)) => text.clone(),
        other => panic!("{call}: expected text, got {other:?}"),
    }
}

#[test]
fn an_expression_with_a_zero_denominator_is_not_made_finite() {
    // (call, the finite answer that erased the singularity)
    let cases = [
        (r#"deriv("1/0","x")"#, "0"),
        (r#"integral("1/0","x")"#, "x"),
        (r#"simplify("1/(x-x)")"#, "1"),
        (r#"simplify("1/0")"#, "1"),
        (r#"simplify("2/0")"#, "2"),
        (r#"simplify("x/0")"#, "x"),
        (r#"simplify("0/0")"#, "1"),
        (r#"simplify("(1/0)/(1/0)")"#, "1"),
        (r#"simplify("(1/0)-(1/0)")"#, "0"),
        (r#"simplify("1/0 + (-1)*(1/0)")"#, "0"),
        (r#"simplify("0*(1/0)")"#, "0"),
        (r#"simplify("(1/0)^0")"#, "1"),
        (r#"simplify("1^(1/0)")"#, "1"),
        (r#"substitute("1/x","x","0")"#, "1"),
    ];
    let erased: Vec<String> = cases
        .iter()
        .filter_map(|(call, finite)| {
            let result = symbolic(call);
            (result == *finite || !result.contains('/')).then(|| format!("{call} => {result}"))
        })
        .collect();
    assert!(erased.is_empty(), "the singularity was erased:\n{}", erased.join("\n"));
}

#[test]
fn an_undefined_expression_is_left_as_written() {
    for (call, written) in [
        (r#"simplify("1/0")"#, "1/0"),
        (r#"simplify("2/0")"#, "2/0"),
        (r#"simplify("0/0")"#, "0/0"),
        (r#"simplify("x/0")"#, "x/0"),
        (r#"simplify("1/(x-x)")"#, "1/0"),
        (r#"simplify("0^-1")"#, "0^-1"),
    ] {
        assert_eq!(symbolic(call), written, "{call}");
    }
}

#[test]
fn exp_of_ln_is_the_argument_only_where_ln_is_defined() {
    for call in [r#"simplify("exp(ln(-1))")"#, r#"simplify("exp(ln(0))")"#] {
        let result = symbolic(call);
        assert!(result.contains("ln"), "{call} => {result}");
    }
}

#[test]
fn the_defined_neighbours_still_simplify() {
    for (call, simplified) in [
        (r#"simplify("x/x")"#, "1"),
        (r#"simplify("x-x")"#, "0"),
        (r#"simplify("0*x")"#, "0"),
        (r#"simplify("0/x")"#, "0"),
        (r#"simplify("exp(ln(x))")"#, "x"),
        (r#"simplify("exp(ln(2))")"#, "2"),
        (r#"simplify("ln(exp(x))")"#, "x"),
        (r#"simplify("2/4")"#, "0.5"),
        (r#"simplify("2^-1")"#, "0.5"),
        (r#"simplify("x^0")"#, "1"),
    ] {
        assert_eq!(symbolic(call), simplified, "{call}");
    }
}
