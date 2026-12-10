# Atomic Weights from `physure.conf` Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

> **Status (2026-12-09):** Executed and shipped in 0.4.0 (evidence: commits b851308f, bebc5544 and 8be49aff; `docs/atomic_weights.md`). The file itself says its final decisions replace the first ones. The unchecked boxes below are the plan as written, not open work; the code and CHANGELOG are the source of truth.

**Goal:** The chemistry module takes its atomic weights from named, frozen editions in `physure.conf` (`[AtomicWeights:standard-2024]`, the CIAAW Standard Atomic Weights 2024 with the intervals kept as intervals, the default; `[AtomicWeights:abridged-2024]`, the CIAAW abridged table, an option) instead of a table in Rust, so a user's conf or a unit system can select a table, override or add an element in `[AtomicWeights]`, or carry a complete table of its own, and the default is the current IUPAC standard.

**Architecture:** `UnitRegistry` gets the user's `atomic_weights` map, the `atomic_weight_tables` by edition and the `[Chemistry]` selection, filled by the conf parser (strict and all-or-nothing as the definitions of a unit system, lenient with every problem reported on stderr for the working-directory conf; later definition wins; the shipped editions are defined by the embedded catalog alone). `chemistry::elements::atomic_weight` reads it from the catalog in scope (`with_current_catalog`, falling back to `with_conf_registry`), the same way `gas_constant` already does. The 118-row Rust table is deleted.

**Tech Stack:** Rust (`physure-core`), Python only for the golden generator.

**Follows:** `docs/superpowers/plans/2026-11-07-chemistry-core.md` (all tasks done on this branch). **Final decisions (supersede the first ones of 2026-11-07, which made the abridged table the default and read its "±" as a standard uncertainty):** the default is `standard-2024` (the full CIAAW Standard Atomic Weights 2024, intervals kept as intervals); `abridged-2024` is shipped as an option; the "±" CIAAW prints is a half-width of an interval, read as a uniform distribution (standard uncertainty half-width / sqrt(3); an interval `[a, b]` as its midpoint with (b - a) / sqrt(12)), as IUPAC recommends (Prohaska et al. 2022; van der Veen et al.); elements with no standard weight keep a mass number with uncertainty 0 (a convention of the conf, commented there). The editions are frozen (Tasks 12-14 below).

## What changes for callers

- `Species::molar_mass_parts()` returns `PhysureResult<(f64, f64)>` (an element can be missing from the catalog in scope, a panic is not acceptable).
- `parse_formula`, `Species::new`, `Reaction::from_string` validate element symbols against the catalog in scope, so `D2O` parses when a conf defines `D = 2.01410177812, 0.00000000012` and is refused when none does.
- Molar masses move in the 3rd–5th digit versus the Python package (e.g. Na 22.98976928 → 22.990, Be 9.0121831 → 9.0122) and some uncertainties grow (single-isotope elements). The molar-mass golden file is regenerated from the conf (Task 11); the reactions golden is unchanged.

All commands run from the worktree root `D:/Projects/physure/.claude/worktrees/chemistry-core`. Commit trailer on every commit: `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>`.

---

### Task 9: The conf section is parsed into the registry

**Files:**
- Modify: `physure-core/src/units/registry.rs` (field + `new()`)
- Modify: `physure-core/src/units/conf.rs` (section arm + `read_atomic_weight`)
- Create: `physure-core/tests/atomic_weights_conf.rs`

- [ ] **Step 1: Write the failing tests**

`physure-core/tests/atomic_weights_conf.rs`:

```rust
//! The `[AtomicWeights]` section of physure.conf: `symbol = weight, standard uncertainty` in g/mol.

use physure_core::units::conf::{build_registry_from_conf, extend_registry};

#[test]
fn the_embedded_catalog_has_all_118_elements() {
    let (registry, _) = build_registry_from_conf();
    assert_eq!(registry.atomic_weights.len(), 118);
    assert_eq!(registry.atomic_weights["H"], (1.008, 0.0002));
    assert_eq!(registry.atomic_weights["Fe"], (55.845, 0.002));
    assert_eq!(registry.atomic_weights["Pb"], (207.2, 1.1));
    // no standard weight: the mass number and an uncertainty of 0
    assert_eq!(registry.atomic_weights["Tc"], (98.0, 0.0));
    assert_eq!(registry.atomic_weights["Og"], (294.0, 0.0));
}

#[test]
fn a_later_definition_replaces_and_a_new_symbol_is_added() {
    let (mut registry, mut constants) = build_registry_from_conf();
    extend_registry(&mut registry, &mut constants, "[AtomicWeights]\nFe = 56.0, 0.5\nD = 2.01410177812, 0.00000000012\n")
        .unwrap();
    assert_eq!(registry.atomic_weights["Fe"], (56.0, 0.5));
    assert_eq!(registry.atomic_weights["D"], (2.01410177812, 0.00000000012));
    assert_eq!(registry.atomic_weights.len(), 119);
    assert_eq!(registry.atomic_weights["H"], (1.008, 0.0002), "what is not redefined stays");
}

#[test]
fn a_line_that_does_not_read_is_reported_and_nothing_is_applied() {
    for bad in [
        "Fe = abc, 0.1",   // weight is not a number
        "Fe = 55.8",       // no uncertainty
        "Fe = 55.8, x",    // uncertainty is not a number
        "fe = 55.8, 0.1",  // not an element symbol
        "Fe2 = 55.8, 0.1", // not an element symbol
        "Fe = -1, 0",      // a weight must be positive
        "Fe = 0, 0",
        "Fe = 55.8, -0.1", // an uncertainty cannot be negative
        "Fe = 55.8, nan",
        "Fe = inf, 0",
    ] {
        let (mut registry, mut constants) = build_registry_from_conf();
        let before = registry.atomic_weights.clone();
        let text = format!("[AtomicWeights]\nNa = 23.0, 0.1\n{bad}\n");
        let problems = extend_registry(&mut registry, &mut constants, &text).unwrap_err();
        assert_eq!(problems.len(), 1, "{bad:?}: {problems:?}");
        assert!(problems[0].contains(bad), "{bad:?} not named in {problems:?}");
        assert_eq!(registry.atomic_weights, before, "{bad:?} left a trace");
    }
}
```

Run: `cargo test -p physure --test atomic_weights_conf`
Expected: FAIL to compile (`atomic_weights` is not a field).

- [ ] **Step 2: The registry field**

In `physure-core/src/units/registry.rs`, add to `pub struct UnitRegistry` after `constants_meta`:

```rust
    /// Standard atomic weights from `[AtomicWeights]`: symbol to `(weight in g/mol, standard uncertainty)`.
    pub atomic_weights: HashMap<String, (f64, f64)>,
```

and in `UnitRegistry::new()` after `constants_meta: HashMap::new(),`:

```rust
            atomic_weights: HashMap::new(),
```

If any other place builds `UnitRegistry { .. }` as a struct literal the compiler names it; add the field there too.

- [ ] **Step 3: The parser**

In `physure-core/src/units/conf.rs`, in the `match current_section` of `parse_conf` add the arm after `"Constants"`:

```rust
            "AtomicWeights" => read_atomic_weight(line, registry, problems),
```

and add next to `read_constant`:

```rust
/// One line of `[AtomicWeights]`: `symbol = weight, standard uncertainty`, both in g/mol. A weight is
/// positive and finite and an uncertainty is finite and not negative; anything else is a problem, because
/// a molar mass built from it would be a confident wrong answer.
fn read_atomic_weight(line: &str, registry: &mut UnitRegistry, problems: &mut Vec<String>) {
    let parsed = (|| {
        let (symbol, rest) = line.split_once('=')?;
        let (weight, std) = rest.split_once(',')?;
        let symbol = symbol.trim();
        let mut chars = symbol.chars();
        let is_symbol = chars.next().is_some_and(|c| c.is_ascii_uppercase())
            && symbol.len() <= 3
            && chars.all(|c| c.is_ascii_lowercase());
        let weight: f64 = weight.trim().parse().ok()?;
        let std: f64 = std.trim().parse().ok()?;
        (is_symbol && weight.is_finite() && weight > 0.0 && std.is_finite() && std >= 0.0)
            .then(|| (symbol.to_string(), (weight, std)))
    })();
    match parsed {
        Some((symbol, value)) => {
            registry.atomic_weights.insert(symbol, value);
        }
        None => problems.push(format!(
            "{line}: expected `symbol = weight, standard uncertainty` with a positive weight and a non-negative uncertainty"
        )),
    }
}
```

- [ ] **Step 4: Run, then the whole crate's unit tests**

Run: `cargo test -p physure --test atomic_weights_conf` → 3 pass.
Run: `cargo test -p physure` → green (nothing else reads the section yet; `Python`'s configparser is checked in Task 11).

- [ ] **Step 5: Commit**

```bash
git add physure-core/src/units physure-core/tests/atomic_weights_conf.rs
git commit -m "feat(core): read [AtomicWeights] from the conf, strictly, into the registry

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 10: The chemistry module reads the weights from the catalog in scope

**Files:**
- Modify: `physure-core/src/chemistry/mod.rs` (shared scope helper)
- Modify: `physure-core/src/chemistry/elements.rs` (table deleted)
- Modify: `physure-core/src/chemistry/formula.rs`, `species.rs`, `thermo.rs`
- Test: the `tests` modules of those files

Design (follow it exactly):

1. `mod.rs` gets one helper that every reader uses, so the catalog is resolved **once per operation** (`with_conf_registry` builds a merged registry on every call when a local `physure.conf` exists, which must not happen once per element):

```rust
use crate::units::{conf::with_conf_registry, with_current_catalog, UnitRegistry};

/// Runs `f` against the catalog in scope, or against the embedded one plus the working directory's conf.
pub(crate) fn with_catalog_in_scope<R>(f: impl FnOnce(&UnitRegistry) -> R) -> R {
    with_current_catalog(|scoped| match scoped {
        Some(registry) => f(registry),
        None => with_conf_registry(f),
    })
}
```

   `thermo::gas_constant` becomes `with_catalog_in_scope(read_gas_constant)`; delete its own scope code and the now-unused imports.

2. `elements.rs` loses `ATOMIC_WEIGHTS` and the table tests; it keeps one function and its doc:

```rust
//! Standard atomic weights, read from the `[AtomicWeights]` section of `physure.conf` (CIAAW abridged
//! 2024 by default; a conf of your own or a unit system can replace or add an element).

/// `(weight in g/mol, standard uncertainty)` of an element by symbol, from the catalog in scope.
pub fn atomic_weight(symbol: &str) -> Option<(f64, f64)> {
    super::with_catalog_in_scope(|registry| registry.atomic_weights.get(symbol).copied())
}
```

   Tests for it: `H` is `(1.008, 0.0002)`; `Xx`, `h` and `""` are `None`; inside `crate::units::with_catalog(&registry, || ...)` (see `units/scope.rs` for the signature) with a registry from `build_registry_from_conf()` extended by `D = 2.01410177812, 0.00000000012`, `atomic_weight("D")` is that pair, and outside the scope it is `None`.

3. `formula.rs`: `parse_formula` resolves the catalog once and passes the map down. `parse_group(part, formula, weights: &HashMap<String, (f64, f64)>)` checks `weights.contains_key(symbol)` where it called `atomic_weight(symbol).is_none()`; `parse_formula` wraps the body in `super::with_catalog_in_scope(|registry| ...)` passing `&registry.atomic_weights`. Behaviour and messages are otherwise unchanged. Add a test: `D2O` is refused by default and parsed inside a scope whose registry defines `D`.

4. `species.rs`: replace `molar_mass_parts` and the source-building code with one internal function that resolves the catalog once and returns the per-element terms:

```rust
/// For each element: `(symbol, count * weight, count * standard uncertainty)`, from the catalog in scope.
fn terms(&self) -> PhysureResult<Vec<(String, f64, f64)>> {
    super::with_catalog_in_scope(|registry| {
        self.composition
            .iter()
            .map(|(element, &count)| {
                let (weight, std) = registry.atomic_weights.get(element).copied().ok_or_else(|| {
                    PhysureError::DomainError(format!("no atomic weight for {element:?} in the catalog"))
                })?;
                Ok((element.clone(), f64::from(count) * weight, f64::from(count) * std))
            })
            .collect()
    })
}
```

   `molar_mass_parts()` returns `PhysureResult<(f64, f64)>`: the sum of the second field and the square root of the sum of squares of the third. `molar_mass()` builds the quantity from the same terms with the stable per-element source ids it already uses (mean = sum of the second field, one `(id, third field)` source per element). Update every caller (`mass_to_moles`, tests, `tests/chemistry_golden.rs`) for the `Result`.

   Tests to add: inside a scope whose registry says `H = 2.0, 0`, `Species::new("H2")` has `molar_mass_parts() == Ok((4.0, 0.0))`; a `Species` made by default, then asked for its molar mass inside a scope whose registry has no `Zr`, returns an `Err` naming `Zr` (not a panic) — build that registry by cloning `build_registry_from_conf()` and removing the key.

5. Existing tests whose expected numbers came from the old Python table must be updated **from the new conf values, written down by hand as literals, never read back from the code under test**: C is now `12.011 ± 0.002` (was `0.001`), the rest of the weights used by the existing tests (H 1.008 ± 0.0002, N 14.007 ± 0.001, O 15.999 ± 0.001, Ca 40.078 ± 0.004, Cu 63.546 ± 0.003, S 32.06 ± 0.02, Fe 55.845 ± 0.002) are unchanged. `tests/chemistry_golden.rs` is handled in Task 11. Do not change a tolerance.

- [ ] **Step 1:** Make the changes above, tests first where a test can fail before the change (the `D2O` and scoped-`H = 2.0` tests do).
- [ ] **Step 2:** `cargo test -p physure --lib chemistry` → green. `cargo test -p physure --test chemistry_golden` is expected to FAIL on molar-mass rows only until Task 11; the reactions test must pass.
- [ ] **Step 3:** `cargo clippy -p physure --lib --tests -- -D warnings` → nothing from `chemistry/` (the ~26 older errors elsewhere are not ours).
- [ ] **Step 4: Commit**

```bash
git add physure-core/src/chemistry
git commit -m "feat(core): the chemistry module reads its atomic weights from the catalog in scope

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

### Task 11: Golden file, docs and changelog

**Files:**
- Modify: `scripts/gen_chemistry_golden.py`, `tests/golden/chemistry_molar_mass.tsv`, `physure-core/tests/chemistry_golden.rs`
- Modify: `CHANGELOG.md`, `docs/chemistry_roadmap.md`, and the doc that describes the sections of `physure.conf` (find it with `grep -rln "\[Constants\]" docs README.md physure-python/docs 2>/dev/null`; add a short `[AtomicWeights]` description there, no relative links to source files)

- [ ] **Step 1: The generator no longer reads Python's table.** In `gen_chemistry_golden.py` replace `molar_mass_rows` so the *weights* come from `physure.conf` and the *formula parsing* from the Python implementation (still independent of the Rust code):

```python
CONF = Path(__file__).resolve().parent.parent / "physure-core" / "src" / "units" / "physure.conf"


def atomic_weights() -> dict[str, tuple[float, float]]:
    """symbol -> (weight, standard uncertainty) from the [AtomicWeights] section of physure.conf."""
    weights: dict[str, tuple[float, float]] = {}
    section = None
    for raw in CONF.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if not line or line.startswith(("#", ";")):
            continue
        if line.startswith("[") and line.endswith("]"):
            section = line[1:-1]
        elif section == "AtomicWeights":
            symbol, rest = line.split("=", 1)
            weight, std = rest.split(",", 1)
            weights[symbol.strip()] = (float(weight), float(std))
    return weights


def molar_mass_rows() -> list[str]:
    weights = atomic_weights()
    rows = []
    for formula in [*weights, *COMPOUNDS]:
        mass = variance = 0.0
        for element, count in parse_formula(formula).items():
            weight, std = weights[element]
            mass += count * weight
            variance += (count * std) ** 2
        rows.append(f"{formula}\t{mass!r}\t{variance**0.5!r}")
    return rows
```

   with `from physure.ext.chemistry.species import parse_formula` instead of the `ATOMIC_WEIGHTS`/`Species` import (the reactions part still uses `Reaction`). Update the module docstring and the TSV header: the molar masses are the CIAAW weights of `physure.conf` combined by the formula parser, no longer "what Python answered"; the reactions file still is. Regenerate with `PYTHONUTF8=1 /d/Projects/physure/physure-python/.venv/Scripts/python.exe scripts/gen_chemistry_golden.py` (run from the worktree root; do not use `uv`). The row count stays 139 lines. In `chemistry_golden.rs` update the module comment and the `?` for `molar_mass_parts`.

- [ ] **Step 2:** `cargo test -p physure --test chemistry_golden` → 2 pass.

- [ ] **Step 3: Python's own reading of the conf.** Python (`physure-python/physure/application/startup.py`) parses this same file with `configparser`. Read how it builds its parser (around lines 150–260) and prove with a throwaway script run by the venv python (not committed) that the same options parse the new file without raising; report the result. Do not edit Python.

- [ ] **Step 4: CHANGELOG.** Edit the existing "Chemistry in the Rust core" entry (do not add a second one): replace the sentence that says the table is IUPAC 2013 with what is true now — the atomic weights are the `[AtomicWeights]` section of `physure.conf` (CIAAW abridged 2024, the table of the 2021 report with the 2024 revisions of Gd, Lu and Zr), overridable per element in a conf or a unit system, strict like the rest of the conf; elements without a standard weight carry a mass number with uncertainty 0 by convention of the file; the "±" is taken as a standard uncertainty (CIAAW's page does not say); molar masses therefore differ from the Python package in the 3rd–5th digit (Na 22.990 instead of 22.98976928) and single-isotope elements get larger uncertainties; `molar_mass_parts` returns a `Result`; and the molar-mass golden file is computed from the conf by the generator while the reactions golden is still what Python answered. Keep the list of deliberate differences.
  In `docs/chemistry_roadmap.md` fix the Phase 5 status note: the weights are in `physure.conf`, not in a Rust table, and 5.2 is "periodic table in the conf".

- [ ] **Step 5: Gates.** `cargo test -p physure` (everything), the strict mkdocs build (`D:/Projects/physure/physure-python/.venv/Scripts/python.exe -m mkdocs build --strict -f physure-python/mkdocs.yml -d <tmp>`; delete any `.cache/` it leaves in the worktree), and `cargo llvm-cov -p physure --summary-only` for the per-file coverage of `chemistry/*.rs` and `units/conf.rs` (chemistry files ≥ 90 %).

- [ ] **Step 6: Commit**

```bash
git add -A scripts tests physure-core CHANGELOG.md docs
git commit -m "docs+test(core): atomic weights come from the conf; the molar-mass golden is computed from it

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
```

---

## Self-review

- **Spec coverage:** "most accepted" → CIAAW abridged 2024 in the conf (done, `32e24da`); "configurable on conf" → Tasks 9–10 (section, strict parse, later wins, catalog in scope, unit-system override via `with_catalog`); user decisions on abridged vs full precision and on elements without a weight → in the data and the conf comment; open assumption on "±" → conf comment + CHANGELOG (Task 11).
- **Placeholders:** none. The conf block was generated from the CIAAW page (84 values) and, for the 34 elements the page prints no weight for, from the Python package's mass numbers.
- **Types:** `atomic_weights: HashMap<String, (f64, f64)>` in `UnitRegistry` (Task 9) is what `elements::atomic_weight`, `formula::parse_group` and `Species::terms` read (Task 10) and what the generator parses (Task 11); `molar_mass_parts` is `PhysureResult<(f64, f64)>` everywhere after Task 10.

---

### Task 12: The "±" of CIAAW is an interval half-width, read as a rectangular distribution (u = U/√3)

**Why (verified against the primary sources, 2026-11-07).** The number after "±" in the CIAAW tables is neither a standard uncertainty nor a GUM expanded uncertainty:

- Prohaska et al., *Standard atomic weights of the elements 2021*, Pure Appl. Chem. 94(5), 573–600 (2022), §6–7: the uncertainty U[Ar°(E)] is such that atomic weights of normal materials "are expected to lie between Ar°(E) − U and Ar°(E) + U with great certitude"; the old `192.217(2)` format was abandoned because it "suggests that the stated uncertainty is a standard uncertainty"; "the uniform distribution on these intervals … can be used as a simple and practically useful model".
- Possolo, van der Veen, Meija, Hibbert, Pure Appl. Chem. 90(2), 395–424 (2018), doi:10.1515/pac-2016-0402: it is a "decisional expanded uncertainty" that "differs essentially from the expanded uncertainty defined in the GUM".
- IUPAC *Guidelines for the use of atomic weights* (van der Veen et al.; read as the peer-review manuscript PAC-REC-16-04-01; published as *Interpretation and use of standard atomic weights*, doi:10.1515/pac-2017-1002): `u(Ar) = (b − a)/√12`, so "the half-width of the interval is 0.01 and hence the standard uncertainty is 0.01/√3 = 0.006"; for a molecular weight `u²(Mr) = Σ_E ν_E² u²(Ar(E))` (an element contributes its stoichiometric coefficient times its standard uncertainty; different elements are uncorrelated).

The code already combines per element in that way (one source per element). What is missing is the division by √3: until now the half-width was used as if it were a standard uncertainty, which overstates every molar-mass uncertainty by √3.

**Design.** The conf keeps the number CIAAW publishes (auditable against the page); the registry keeps what the rest of the library calls an uncertainty, a standard uncertainty.

- `symbol = weight, half_width` → the registry stores `(weight, half_width / √3)` (rectangular model).
- `symbol = weight, u, standard` → the number already is a standard uncertainty and is stored as given (for an isotope mass with its own `u`, e.g. `D = 2.01410177812, 0.00000000012, standard`).
- `symbol = weight, half_width, interval` is the same as the first form.
- Anything else in the third field is a problem (strict, as before). The weight is positive and finite, the number finite and not negative (as before).

Downstream (`atomic_weight`, `Species`, `molar_mass_parts`) is unchanged: it reads standard uncertainties.

**Files:**
- Modify: `physure-core/src/units/conf.rs` (`read_atomic_weight`), `physure-core/src/units/physure.conf` (the comment of the section only, no data line), `physure-core/tests/atomic_weights_conf.rs`
- Modify: the expected numbers in the `tests` modules of `physure-core/src/chemistry/{species,thermo,elements,formula}.rs` that use atomic-weight uncertainties
- Modify: `scripts/gen_chemistry_golden.py`, `tests/golden/chemistry_molar_mass.tsv` (regenerated), `physure-core/tests/chemistry_golden.rs` (comment only)
- Modify: `CHANGELOG.md` (the existing chemistry entry), `docs/chemistry_roadmap.md`, `.claude/skills/add-unit/SKILL.md`

- [ ] **Step 1: Tests first** in `tests/atomic_weights_conf.rs`: (a) the embedded catalog: `H` is `(1.008, 0.0002 / 3f64.sqrt())`, `Pb` is `(207.2, 1.1 / 3f64.sqrt())`, `Fe` is `(55.845, 0.002 / 3f64.sqrt())`, `Tc` is `(98.0, 0.0)` (write the expected values with that exact expression so the floats are bit-identical); (b) extending with `X = 2.0, 0.3` stores `0.3 / 3f64.sqrt()`, with `X = 2.0, 0.3, standard` stores `0.3`, with `X = 2.0, 0.3, interval` stores `0.3 / 3f64.sqrt()`; (c) refused lines (one problem each, registry untouched): `X = 2.0, 0.3, expanded`, `X = 2.0, 0.3, standard, extra`, `X = 2.0, 0.3,` (empty third field). Update the existing assertions in that file that compared the stored uncertainty to the raw number. Run → FAIL.
- [ ] **Step 2: Parser.** In `read_atomic_weight` split the part after `=` at the first comma into the weight and the rest; split the rest at an optional second comma into the number and a kind (`"interval"` when there is none, otherwise the trimmed text, which must be `"interval"` or `"standard"`); `std = number / 3f64.sqrt()` for `interval`, `number` for `standard`; keep the existing validity checks and the problem message, extended to mention the optional `, standard`.
- [ ] **Step 3: The conf comment.** Replace the paragraph of the `[AtomicWeights]` header that says the "+-" is taken as a standard uncertainty (k = 1) with what is true now: the second column is the half-width of the interval in which the atomic weight of normal materials lies (the "±" CIAAW prints; a decisional uncertainty, not a GUM expanded uncertainty, no coverage factor), read as a uniform distribution and stored as the standard uncertainty `half-width / sqrt(3)`; a third field `, standard` marks a number that already is a standard uncertainty; the uncertainty of a molar mass combines per element, `u² = Σ ν_E² u²(Ar(E))`, so repeated atoms of one element are one quantity; cite the three sources above. Update the first line of the header (`symbol = weight, half-width [, standard]`). Do not change any data line.
- [ ] **Step 4: Chemistry tests.** Run `cargo test -p physure`; every failing chemistry test is a hand-written expected uncertainty built from the old numbers. Recompute each expected value by hand from the CIAAW half-widths divided by √3 (H 0.0002/√3, O 0.001/√3, C 0.002/√3, and so on), written as literal expressions in the test, never read back from the code under test. Do not change a tolerance and do not touch the means. Add one test in `species.rs`: `Species::new("H2O")` has `molar_mass_parts().1 == sqrt((2 · 0.0002/√3)² + (0.001/√3)²)` within 1e-12 relative, with a comment naming the IUPAC formula.
- [ ] **Step 5: Golden.** In `gen_chemistry_golden.py`'s `atomic_weights()` apply the same rule when reading the conf (`/ math.sqrt(3)` unless the third field is `standard`) so the generator stays an independent implementation of the documented rule; update its docstring and the TSV header; regenerate (`PYTHONUTF8=1 /d/Projects/physure/physure-python/.venv/Scripts/python.exe scripts/gen_chemistry_golden.py`, no `uv`); the reactions TSV must come out byte-identical; the 1e-12 tolerances in the Rust test stay.
- [ ] **Step 6: Docs.** `CHANGELOG.md`: edit the existing "Chemistry in the Rust core" entry in place (keep its line endings): remove the "open assumption … standard uncertainty (k = 1)" sentence and say what is true: the second column is the half-width CIAAW publishes, read as a uniform distribution and converted to a standard uncertainty `U/√3` as IUPAC recommends (cite the three sources), `, standard` for a number that already is one, a molar mass combines per element; add to the list of deliberate differences that the Python package used the half-width as if it were a standard uncertainty (√3 too large). `docs/chemistry_roadmap.md` and `.claude/skills/add-unit/SKILL.md`: fix the `[AtomicWeights]` descriptions the same way (example `D = 2.01410177812, 0.00000000012, standard`).
- [ ] **Step 7: Gates and commit.** `cargo test -p physure --no-fail-fast` all green, clippy shows nothing new in the files touched, the mkdocs strict build passes (output outside the repo; delete any `.cache/` it leaves), `git status` shows only the intended files. One commit: `fix(core): the ± of the atomic weights is an interval half-width, read as uniform (u = U/√3)`.

---

### Task 13: The full CIAAW standard atomic weights, with the intervals as intervals

**Decision (user, 2026-11-07: "lo más riguroso, siempre debemos anteponer el rigor científico y documentarlo").** The `[AtomicWeights]` data stop being the *abridged* table and become the *standard atomic weights proper* (CIAAW 2024, the table of the 2021 report with the 2024 revisions of Gd, Lu, Zr). Reasons found in the primary source (Prohaska et al. 2022, §7, rules i–iii of the abridged table): the "±" of the abridged table is "a conservative value … a simplified measure of the reliability of the abridged values"; for the 70 elements whose weight has more than five significant digits it is just the place value of the last rounded digit (Na 22.990 ± 0.001 against the published 22.98976928(2)); for the 14 interval elements (Ar, B, Br, C, Cl, H, Pb, Li, Mg, N, O, Si, S, Tl) the abridged single value "does not correspond necessarily to the midpoints of the intervals". Using it as a half-width would put a rounding convention where the Commission's evaluation should be. The previous choice (abridged) was made before this was known.

**Source file (already committed by the controller as the first step of this task, do not edit its data):** `tests/golden/ciaaw_standard_atomic_weights_2024.tsv`, the table as printed at https://ciaaw.org/atomic-weights.htm. It was cross-checked before use: 118 rows, 14 intervals, 34 dashes; the 84 weights round to the CIAAW abridged table (5 significant figures) except Yb 173.045 → 173.05 (round-half-up) and O, Tl (the abridged value lies outside the interval by construction, its ± covers it); the 34 mass numbers equal the Python table's; the only values that moved by more than their half-width against the Python package's 2013 table are O and Tl (interval midpoint instead of the conventional value) and Lu (revised in 2024).

**Reading rules (IUPAC; same model as Task 12):**
- `x(n)` (concise): weight `x`, half-width `U` = `n` units of the last digit shown (`22.989 769 28(2)` → `22.98976928`, `U = 0.00000002`); standard uncertainty `U/√3`. (CIAAW calls it a "decisional" expanded uncertainty, with no coverage factor in the GUM sense; for monoisotopic elements its basis is k = 6 on the atomic-mass evaluation, Prohaska §6 — IUPAC's recommendation is still to assign the uniform distribution to every standard atomic weight, which is what is done here, so these are on the conservative side.)
- `[a, b]`: weight `(a + b)/2`, standard uncertainty `(b − a)/√12` (IUPAC Guidelines eqs. 1–2), i.e. the same rule with the half-width `(b − a)/2`.
- no standard weight: the mass number of the TSV's last column with uncertainty 0 (unchanged convention).

**Files:**
- Modify: `physure-core/src/units/conf.rs` (`read_atomic_weight`: the interval syntax), `physure-core/tests/atomic_weights_conf.rs`
- Create: `scripts/gen_atomic_weights_conf.py` (TSV → the whole `[AtomicWeights]` section, header included, replacing the section in `physure-core/src/units/physure.conf`)
- Modify: `physure-core/src/units/physure.conf` (the section, regenerated)
- Create: `physure-core/tests/atomic_weights_ciaaw.rs` (holds the embedded catalog to the TSV)
- Modify: expected numbers in the `tests` modules of `physure-core/src/chemistry/*.rs`, `scripts/gen_chemistry_golden.py`, `tests/golden/chemistry_molar_mass.tsv`
- Create: `docs/atomic_weights.md`; Modify: `CHANGELOG.md`, `docs/chemistry_roadmap.md`, `.claude/skills/add-unit/SKILL.md`, `mkdocs.yml` nav only if the project's pages are listed there (otherwise leave nav alone)

- [ ] **Step 1: Interval syntax in the conf parser, tests first.** In `tests/atomic_weights_conf.rs`: `X = [1.0, 3.0]` stores `(2.0, 2.0 / 12f64.sqrt())` (write the expectation with that expression); `X = [1.0, 3.0], standard` and `X = [1.0, 3.0], 0.1` are problems; refused (one problem each, registry untouched): `X = [3.0, 1.0]` (reversed), `X = [1.0, 1.0]` (empty), `X = [1.0]`, `X = [1.0, 3.0` (unclosed), `X = [0.0, 1.0]`, `X = [-1.0, 1.0]`, `X = [1.0, inf]`, `X = [a, b]`. Run → FAIL. Then in `read_atomic_weight`: when the text after `=` (trimmed) starts with `[`, it must be exactly `[a, b]` with `0 < a < b` both finite and nothing after the `]`; the weight is `(a + b)/2` and the standard uncertainty `(b − a)/12f64.sqrt()`. Keep every other form and the problem message (extend it to mention `[a, b]`). Run → PASS.
- [ ] **Step 2: The generator.** `scripts/gen_atomic_weights_conf.py` (stdlib only, `Decimal` for exact decimals): reads the TSV; for `x(n)` writes `Sym = value, U` as exact decimal strings (e.g. `Na = 22.98976928, 0.00000002`, `Yb = 173.045, 0.010`, no float formatting artifacts); for `[a, b]` writes `Sym = [a, b]` verbatim (digit groups joined: `[1.00784, 1.00811]`); for `-` writes `Sym = <mass number>, 0`. It prints the whole section (header comment + 118 rows + blank line) and replaces the `[AtomicWeights]` section of `physure-core/src/units/physure.conf` in place (from its header line to the line before the next `[`), preserving the file's line endings and everything else byte for byte. The header comment is a constant in the script and says, in this order: what the data are (CIAAW Standard Atomic Weights 2024, URL, the 2021 report + 2024 revisions of Gd/Lu/Zr, the TSV in `tests/golden/` as the transcription this section is generated from by this script); the three forms of a line and what each means (the reading rules above, with the sources: Prohaska et al. 2022 §6–7, Possolo et al. 2018 doi:10.1515/pac-2016-0402, van der Veen et al. doi:10.1515/pac-2017-1002); `, standard`; that the abridged table is deliberately not used and why (one sentence, Prohaska rules ii–iii); the convention for elements with no standard weight; per-element combination of a molar mass; a pointer to `docs/atomic_weights.md`. Run it; `git diff --stat` must show only the section changing; running it twice must change nothing.
- [ ] **Step 3: The conf is held to the published table.** `tests/atomic_weights_ciaaw.rs`: `include_str!` the TSV, and for each row derive the expected `(weight, standard uncertainty)` with a small independent parser written in the test (concise `x(n)`: `U = n × 10^-(digits after the point)`, `u = U/√3`; interval: midpoint and `(b − a)/√12`; dash: the mass number and 0.0), then compare with `build_registry_from_conf().0.atomic_weights` (relative tolerance 1e-12, exact for the mass numbers). Also assert 118 rows, exactly 14 intervals, exactly 34 dashes, and the footnote-free facts the controller checked (`H` is `[1.00784, 1.00811]`, `Na` is `22.98976928(2)`). Run → PASS.
- [ ] **Step 4: Chemistry tests.** `cargo test -p physure` now fails wherever a test used the abridged numbers. Recompute each expected value by hand from the TSV (examples: H mean 1.007975, u = 0.00027/√12; O mean 15.9994, u = 0.00074/√12; C mean 12.0106, u = 0.0020/√12; Cu 63.546, u = 0.003/√3; Ca 40.078, u = 0.004/√3; Fe 55.845, u = 0.002/√3), written as literal expressions in the test; never read back from the code under test; no tolerance or structure of a test changes. Update `known_weights`, the H₂O/CO₂ molar-mass tests, `fifty_grams_of_co2…`, `moles_to_mass_of_water`, the IUPAC-quadrature test and any other that fails. Where a test name or comment says "abridged" or "CIAAW 2024 abridged", fix the wording.
- [ ] **Step 5: Golden.** `gen_chemistry_golden.py`'s `atomic_weights()` must read the new conf syntax (concise two-number lines, `, standard`, and `[a, b]`) with its own parser (independent of the Rust code and of the generator in Step 2), then regenerate `tests/golden/chemistry_molar_mass.tsv` (`PYTHONUTF8=1 /d/Projects/physure/physure-python/.venv/Scripts/python.exe scripts/gen_chemistry_golden.py`; no `uv`); the reactions TSV must come out byte-identical; the 1e-12 tolerance in the Rust test stays. The file keeps 139 lines.
- [ ] **Step 6: Documentation (required, not optional).** Create `docs/atomic_weights.md` with these sections: (1) What the data are and the edition; (2) What the published uncertainty means (the Prohaska §6 sentence, the Possolo "decisional expanded uncertainty … differs essentially from the GUM expanded uncertainty" sentence); (3) The model: uniform distribution, `u = U/√3` and `u = (b − a)/√12`, with a worked example for H and for H₂O; (4) How a molar mass combines (`u² = Σ νₑ² u²(Arₑ)`, one source per element, so repeated atoms and shared elements are correlated; worked example 50 g CO₂); (5) Why the full table and not the abridged one (Prohaska rules ii–iii, the Na and Ar examples); (6) Elements with no standard atomic weight; (7) Overriding in your own conf (an element, an interval, an isotope with its own standard uncertainty `D = 2.01410177812, 0.00000000012, standard`); (8) Verification performed (the transcription cross-checks listed under "Source file" above, the Rust test that holds the conf to the TSV, the golden file, and the three explained discrepancies O, Tl, Yb/Lu); (9) Known limits (first-order GUM propagation, the monoisotopic k = 6 basis treated as uniform = conservative, CIAAW revises the table every two years so the TSV and the section must be regenerated together, the uniform model is a simplification IUPAC itself calls "a simple and practically useful model"); (10) References with DOIs/URLs. Use full GitHub blob URLs for any source file (never relative links to source files); a link from another docs page to this one is a docs-to-docs link and both must be in the same commit. Update the `CHANGELOG.md` "Chemistry in the Rust core" entry in place (keep its line endings): the data are the full CIAAW standard atomic weights (not the abridged table) with the intervals read as intervals, why, the second column/forms as they are now, and that molar masses and uncertainties move again versus the previous commit and versus Python (list Na, Ar, Pb, H as examples with the new numbers computed from the TSV); keep the list of deliberate differences. Fix `docs/chemistry_roadmap.md` and `.claude/skills/add-unit/SKILL.md` (interval syntax example `H = [1.00784, 1.00811]`) and link `docs/atomic_weights.md` from the roadmap's Phase 5 status note.
- [ ] **Step 7: Gates and commit.** `cargo test -p physure --no-fail-fast` all green; clippy shows nothing new in the files touched; `mkdocs build --strict` passes (output outside the repo; delete any `.cache/`); `git status` shows only the intended files. One commit: `fix(core): the atomic weights are the full CIAAW standard atomic weights, with the intervals as intervals`.

---

### Task 14: Named, frozen editions of the atomic weights; the abridged one is an option; your definitions always win; audited use

**Decisions (user, 2026-11-07).** (1) Include both the CIAAW standard atomic weights (with intervals; the default, the most rigorous) and the CIAAW abridged table as an option, chosen in the conf. (2) A redefinition of an element must not depend on which table is selected (the first design let it apply to one table only: rejected). (3) **Reproducibility in audited settings:** a plant that has validated its calculations against one version of the weights may need months of paperwork before changing it; a library upgrade must therefore never change the weights it uses without it choosing so, everything must be overridable (a complete table of its own, with nothing silently taken from ours), and it must be able to state which table produced a result.

**Source file (already committed, do not edit its data):** `tests/golden/ciaaw_abridged_atomic_weights_2024.tsv` (the abridged table as printed at https://ciaaw.org/abridged-atomic-weights.htm); it was cross-checked against the standard table in Task 13's verification.

**State of the working tree you start from.** An earlier, narrower design (two fixed published tables `[AtomicWeights:standard]` / `[AtomicWeights:abridged]`, an `AtomicWeightSet` enum, a definitions layer) was partly implemented and left **uncommitted** in the worktree (a backup patch is at `C:/Users/Irvin/AppData/Local/Temp/claude/94e2112c21e15c2d/5b76dbee-ec58-421d-bf30-ff88a0b413eb/scratchpad/task14-v2-design.patch`). Reuse what fits (the generator, the conf block, the chemistry code that goes through `registry.atomic_weight`, the tests), but **this plan is authoritative**: first read `git diff --stat` and the diff, run `cargo test -p physure --no-fail-fast` to see what state it is in, then bring it to the design below. Do not commit until the whole task is green.

**Design: editions.** A *table* is named by an *edition* string.
- Shipped editions, **frozen forever once released** (a published edition is never edited; a new CIAAW release is a new name, e.g. `standard-2026`, added next to the old ones): `standard-2024` (the CIAAW standard atomic weights 2024, with intervals) and `abridged-2024` (the CIAAW abridged table 2024). Conf sections `[AtomicWeights:standard-2024]` and `[AtomicWeights:abridged-2024]`, generated from the two TSVs.
- An edition name is lowercase ASCII letters, digits and `-`, `_`, `.` (start with a letter, at most 64 characters); any other name in a section header is a problem. **Any user or system conf can define a complete table of its own** under its own name (`[AtomicWeights:acme-2026-03]`) and select it. That is the answer to "override everything": a table of your own, validated by you, with no fallback to ours.
- Selector: `[Chemistry]` with `atomic_weights = <edition or alias>`. The aliases are `standard` (the latest standard edition shipped with this release: `standard-2024`) and `abridged` (`abridged-2024`), resolved by a small `const` table in Rust (`units::resolve_atomic_weight_edition(&str) -> &str`). The shipped conf selects `standard`. **An alias moves when a release ships a newer edition; a pinned name never changes meaning.** Audited users pin the name. Every release that moves an alias says so in the CHANGELOG.
- Your definitions: the section `[AtomicWeights]` (no suffix) holds definitions that override or add elements **on top of whichever table is selected**, in any order. Empty (comments only) in the shipped file.
- Lookup rule, with **no fallback to any other table**: `atomic_weights.get(symbol)` (the definitions), then the selected table's entry. Missing in both: the symbol is unknown, and the error names the element **and the edition** ("no atomic weight for 'Xx' in edition 'acme-2026-03'"). If the selected edition is not defined at all, every use fails with an error naming it (`UnitRegistry::selected_atomic_weight_table_missing() -> Option<&str>`; `parse_formula` and `Species::terms` check it first and return a `DomainError`). The selection is validated at use, not at read, so that the choice and the table may come from different texts in any order.
- Traceability: `UnitRegistry::atomic_weight_edition(&self) -> String` returns the resolved edition, followed by ` + N definitions` when the definitions layer is not empty (`standard-2024`; `standard-2024 + 2 definitions`; `acme-2026-03`). `chemistry::atomic_weight_edition() -> String` returns it for the catalog in scope. A report can quote it.
- Registry: `atomic_weight_tables: BTreeMap<String, HashMap<String, (f64, f64)>>` (edition → table), `atomic_weight_selection: String` (what was selected, default `"standard"`), and the existing `atomic_weights` holding only the definitions. Remove the `AtomicWeightSet` enum and the fields `atomic_weights_standard`/`atomic_weights_abridged` of the earlier attempt. Method `UnitRegistry::atomic_weight(&self, symbol) -> Option<(f64, f64)>` as above.
- `[Chemistry]` is read by `parse_conf` for every text, `extend_registry` included (it belongs to the registry like the definitions; it is not a process-wide `[Settings]`). Strict: an unknown key, or an empty or ill-formed value, is a problem; the last selection wins; all-or-nothing as everything in `extend_registry`.
- All `AtomicWeights` sections obey the same line grammar (`weight, U[, standard]`, `[a, b]`) and validity checks; a later definition of a symbol in the same table replaces the earlier.
- Immutability guard: in `tests/atomic_weights_ciaaw.rs`, a fingerprint test per shipped edition: FNV-1a 64-bit (implemented in the test, ten lines) over the canonical text `Sym=<weight bits in hex>,<standard uncertainty bits in hex>;` of the table in symbol order, compared with a constant written into the test (compute it once from the generated conf, double-check by recomputing it independently in Python from the TSV with the same canonical text and byte-order-independent `struct.pack('>d')` bits, and put the same value in both places). A change to a published edition, by accident or on purpose, fails this test; its message says to add a new edition instead.

**Files:** as the earlier attempt touched them (`units/{registry,mod,conf}.rs`, `units/physure.conf`, `chemistry/{elements,formula,species,mod}.rs`, `scripts/gen_atomic_weights_conf.py`, `tests/atomic_weights_conf.rs`, `tests/atomic_weights_ciaaw.rs`, the docs below), plus `physure-core/tests/atomic_weights_editions.rs` for the audited-use tests, if that keeps the files focused.

- [ ] **Step 1: Tests first** (they fail until the implementation exists), against `build_registry_from_conf()` and `extend_registry`:
  (a) defaults: `atomic_weight("H") == Some(((1.00784 + 1.00811)/2.0, (1.00811 - 1.00784)/12f64.sqrt()))`; `atomic_weight_edition() == "standard-2024"`; both shipped tables have 118 entries; the definitions layer is empty;
  (b) alias and pin agree: selecting `standard` and `standard-2024` give identical values for all 118 elements; `abridged` and `abridged-2024` likewise; with `abridged-2024` selected, `H` is `(1.0080, 0.0002 / 3f64.sqrt())`, `Na` `(22.990, 0.001 / 3f64.sqrt())`, `Tc` `(98.0, 0.0)`; the edition string is `abridged-2024`;
  (c) your definitions win over whichever table is selected and in any order: `[AtomicWeights]\nFe = 56.0, 0.3\n` gives `(56.0, 0.3 / 3f64.sqrt())` for `Fe` under `standard-2024`, under `abridged-2024`, and under a custom edition that defines `Fe`; the same in the opposite order and across two `extend_registry` calls; the published tables are untouched; `atomic_weight_edition()` is `standard-2024 + 1 definitions` (use "1 definitions" literally; no pluralisation logic);
  (d) an added isotope (`D = 2.01410177812, 0.00000000012, standard` under `[AtomicWeights]`) is found under both shipped editions;
  (e) **a complete table of your own, with no fallback**: `[AtomicWeights:acme-2026-03]\nH = 1.00794, 0.00007\nO = 15.9994, 0.0003\n[Chemistry]\natomic_weights = acme-2026-03\n` → `H` and `O` are those values, `Fe` is `None` (nothing is taken from the shipped tables), `atomic_weight_edition() == "acme-2026-03"`;
  (f) the selected edition is undefined (`atomic_weights = nope-1`): `selected_atomic_weight_table_missing() == Some("nope-1")`; defining it later in another text clears it; the order of the two texts does not matter;
  (g) refused with exactly one problem each and the registry untouched: `[Chemistry]\natomic_weights = `, `[Chemistry]\nunits = si`, `[Chemistry]\natomic_weights`, `[Chemistry]\natomic_weights = Bad Name`, a section `[AtomicWeights:Bad Name]`, `[AtomicWeights:]`, and a bad line (`Fe = abc, 0.1`) under each of `[AtomicWeights]`, `[AtomicWeights:standard-2024]`, `[AtomicWeights:abridged-2024]`;
  (h) the last selection wins; `resolve_atomic_weight_edition("standard") == "standard-2024"`, `("abridged") == "abridged-2024"`, `("acme-1") == "acme-1"`.
  Run → FAIL.
- [ ] **Step 2: Registry, parser, selector, aliases, edition report** as designed. Keep every existing test green (adapt reads of the earlier attempt's field names).
- [ ] **Step 3: Chemistry through the method; the errors name the edition.** Tests in `species.rs`/`formula.rs` using `crate::units::with_catalog`: inside a scope with `abridged-2024` selected, `Species::new("H2O").molar_mass_parts()` is `(2.0 * 1.0080 + 15.999, sqrt((2.0 * 0.0002 / 3f64.sqrt()).powi(2) + (0.001 / 3f64.sqrt()).powi(2)))` (within 1e-12 relative), outside it the standard-2024 value (`2·1.007975 + 15.9994`); a scope with the custom edition of (e): `Species::new("H2O")` works, `Species::new("NaCl")` fails with a `ParseError` whose text contains `'Na'` and `acme-2026-03`; a scope that selects an undefined edition: `Species::new("H2O")` fails with an error containing the edition name; `chemistry::atomic_weight_edition()` inside the scopes returns `abridged-2024`, `acme-2026-03`, and outside `standard-2024`. Implement.
- [ ] **Step 4: Generator and data.** `scripts/gen_atomic_weights_conf.py` generates the whole block (from the `[AtomicWeights:standard-2024]` header up to the line before `[Categories]`: standard-2024, abridged-2024, your definitions `[AtomicWeights]` with comments only, `[Chemistry]`), idempotent, byte-for-byte elsewhere. Headers (comment lines) say: for each shipped edition what it is, its source and that **it is frozen: never edit it, add a new edition**; for the abridged one that its "±" is, in the Commission's words, "a conservative … simplified measure of the reliability of the abridged values" (so the standard uncertainty `±/√3` is conservative too); for `[AtomicWeights]` that these are your definitions, applied over the selected table, with the grammar and examples; for `[Chemistry]` the selector, the aliases, why an audited setting should pin a name, and how to define a complete table of your own. Run it; `git diff --stat` confined to the block; run twice → no change; `configparser` (`interpolation=None`, `optionxform=str`) still reads the file (throwaway script outside the repo; report whether section names with a colon and a hyphen cause any problem).
- [ ] **Step 5: Both shipped sections are held to their transcriptions and frozen.** `tests/atomic_weights_ciaaw.rs`: the standard test reads edition `standard-2024`; the abridged test for `ciaaw_abridged_atomic_weights_2024.tsv` (independent parser, `u = ±/√3`, mass numbers exact, 118 rows, 34 dashes, `H` is `1.0080 ± 0.0002`, `Pb` is `207.2 ± 1.1`); the 34 mass numbers of the two TSVs agree; every single standard value rounds (half-up, five significant figures) to its abridged value; **the two fingerprint tests**.
- [ ] **Step 6: Documentation (required, rigorous, no unsupported claim).** `docs/atomic_weights.md`: update "What the data are" and "Overriding" to the new layout; add "Choosing the table" (the two shipped editions and what each "±" is, why standard is the default, the selector, the aliases, **the single rule for your definitions: they win over whichever table is selected and over nothing else, in any order**, with an example, and the worked H₂O comparison under both editions computed by a script and checked by hand: standard `18.01535 ± 0.00026`; abridged `2·1.0080 + 15.999 = 18.015 ± sqrt((2·0.0002/√3)² + (0.001/√3)²) = 0.00062`, with the sentence that the difference is the conservatism of the abridged "±", not a better measurement); and a new section **"Reproducibility and audited use"**: (i) why (a validated calculation must not change because a library was upgraded), (ii) the policy: a released edition is frozen and a fingerprint test enforces it, new CIAAW releases are new names, only the aliases move and the CHANGELOG says so, (iii) what to do: pin the edition name in your conf (`atomic_weights = standard-2024`), or carry a complete table of your own under your own name (an example with three elements, and the note that nothing is then taken from ours: a missing element is an error naming the edition), (iv) how to state the table in a report (`atomic_weight_edition()`), (v) how to assess the effect of moving to another edition before adopting it: evaluate the same calculation under two registries, each with its own selection, and compare (describe in prose, using the scope mechanism the tests use; do not invent an API), (vi) the limits: this guarantees the atomic weights only; the other data of `physure.conf` (constants, unit definitions) are versioned with the library release, so an audited setting that needs them frozen must also pin the library version or carry its own conf; say so plainly. Update the CHANGELOG entry in place (keep its line endings): both editions, the default alias, the selector, the rule for definitions, the frozen-edition policy and the edition report. Update `docs/chemistry_roadmap.md` and `.claude/skills/add-unit/SKILL.md`. Docs link policy applies (blob URLs for source files; docs-to-docs links committed together).
- [ ] **Step 7: Gates and commit.** `cargo test -p physure --no-fail-fast` all green (the molar-mass golden file does not change: the default values are the same; `cmp` the regenerated TSVs), clippy shows nothing new in the files touched, `mkdocs build --strict` passes (output outside the repo; delete `.cache/`), `git status` shows only the intended files. One commit: `feat(core): frozen, named editions of the atomic weights; the abridged table as an option; tables of your own`.
