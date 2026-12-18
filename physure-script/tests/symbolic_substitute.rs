//! `substitute` replaces the symbols of the parsed expression, never text: the target `x` is not the `x` of `x1`,
//! `xx` or `exp`. It used to run a text replace on the expression string and parse the result, so
//! `substitute("time+t", "t", "1")` was `1 + ime`, `substitute("x+xx", "x", "2")` was `6` and
//! `substitute("exp(x)", "x", "0")` was "Unknown symbolic function 'e'" (crucible: `deep-math-oracle`).

use physure_script::interpreter::eval_phs;
use physure_script::value::PhsValue;

/// What a symbolic call answers, after `use * from calc`: its text, or `error: ...`.
fn answer(call: &str) -> String {
    match eval_phs(&format!("use * from calc\n{call}\n")).map(|values| values.last().cloned()) {
        Ok(Some(PhsValue::String(text))) => text,
        Ok(other) => format!("not text: {other:?}"),
        Err(e) => format!("error: {e}"),
    }
}

/// The six crucible programs, verbatim: each ends with an `assert` on its oracle.
const PROGRAMS: [&str; 6] = [
    r#"use * from calc
symbolic_value = substitute(substitute("x+x1","x","2"),"x1","3")
result = solve(substitute("q=z","z",symbolic_value),"q")
assert(result >= 4.99999999949999996e+00 unity and result <= 5.00000000050000004e+00 unity, "deep-math-oracle")
"#,
    r#"use * from calc
symbolic_value = substitute(substitute("time+t","t","1"),"time","4")
result = solve(substitute("q=z","z",symbolic_value),"q")
assert(result >= 4.99999999949999996e+00 unity and result <= 5.00000000050000004e+00 unity, "deep-math-oracle")
"#,
    r#"use * from calc
symbolic_value = substitute(substitute("x+xx","x","2"),"xx","3")
result = solve(substitute("q=z","z",symbolic_value),"q")
assert(result >= 4.99999999949999996e+00 unity and result <= 5.00000000050000004e+00 unity, "deep-math-oracle")
"#,
    r#"use * from calc
symbolic_value = substitute("exp(x)","x","0")
result = solve(substitute("q=z","z",symbolic_value),"q")
assert(result >= 9.99999999899999992e-01 unity and result <= 1.00000000010000001e+00 unity, "deep-math-oracle")
"#,
    r#"use * from calc
symbolic_value = substitute("sin(n)","n","0")
result = solve(substitute("q=z","z",symbolic_value),"q")
assert(result >= -1.00000000000000004e-10 unity and result <= 1.00000000000000004e-10 unity, "deep-math-oracle")
"#,
    r#"use * from calc
symbolic_value = substitute("tan(t)","t","0")
result = solve(substitute("q=z","z",symbolic_value),"q")
assert(result >= -1.00000000000000004e-10 unity and result <= 1.00000000000000004e-10 unity, "deep-math-oracle")
"#,
];

#[test]
fn the_crucible_programs_that_substitute_a_symbol_pass() {
    let failed: Vec<String> = PROGRAMS
        .iter()
        .filter_map(|program| eval_phs(program).err().map(|e| format!("{}\n  => {e}", program.lines().nth(1).unwrap_or(""))))
        .collect();
    assert!(failed.is_empty(), "{} of 6 failed:\n{}", failed.len(), failed.join("\n"));
}

#[test]
fn a_substituted_symbol_is_a_whole_name() {
    // (call, the closed form: the number the substitution adds up to)
    let cases = [
        (r#"substitute(substitute("x+x1","x","2"),"x1","3")"#, "5"),
        (r#"substitute(substitute("time+t","t","1"),"time","4")"#, "5"),
        (r#"substitute(substitute("x+xx","x","2"),"xx","3")"#, "5"),
        (r#"substitute("exp(x)","x","0")"#, "1"),
        (r#"substitute("sin(n)","n","0")"#, "0"),
        (r#"substitute("tan(t)","t","0")"#, "0"),
        // no symbol `x` in the text: nothing to replace
        (r#"substitute("x1","x","2")"#, "x1"),
        (r#"substitute("exp(y)","x","2")"#, "exp(y)"),
    ];
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|(call, want)| {
            let got = answer(call);
            (got != *want).then(|| format!("{call} => {got} (want {want})"))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn substitute_still_folds_what_it_replaces() {
    for (call, folded) in [
        (r#"substitute("x+1","x","2")"#, "3"),
        (r#"substitute("x^2+y","x","3")"#, "9 + y"),
        (r#"substitute("x*y","x","y")"#, "y^2"),
    ] {
        assert_eq!(answer(call), folded, "{call}");
    }
}
