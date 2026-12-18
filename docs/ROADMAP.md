# Physure Roadmap

*Last reviewed: 2026-12-09. Last release: 0.5.0 (PyPI, crates.io, npm and Maven Central). Anything
landed since is listed under "Unreleased" in the
[changelog](https://github.com/Alexisrx96/physure/blob/main/CHANGELOG.md).*

Physure is a calculation engine that keeps units and uncertainties correct. It is a Rust core
(`physure-core`), a small language for calculations (PHS, `physure-script`), and thin bindings
over the core: Python, WebAssembly, Java, the `phs` command line and a language server.

This page says what we are building toward, what we are working on, and in what order. It is the
only place that tracks status. The sub-roadmaps linked at the end hold the designs, not the
status.

---

## Goals

**Physure is for the calculation you have to defend.** A result should have the right units, a
stated uncertainty, and a way for someone else to reproduce it exactly, later, on another
machine.

Four goals follow from that, in order of importance:

1. **No silently wrong answer.** A dimension, a conversion factor or an uncertainty is never
   dropped. When an operation cannot keep them, it is an error. This covers the language too: a
   comparison, a condition or a default that could hide a mistake is refused, not guessed.
2. **Results that can be reproduced and audited.** The configuration is frozen and sealed, the
   engine is pinned, reference calculations are re-run to prove nothing moved, randomness is
   seeded, and every number that affects a result has a known origin.
3. **One implementation, every surface.** Physics and unit logic exist once, in the Rust core.
   PHS, Python, WebAssembly, Java, the CLI, the language server and the agent tools (`phs mcp`)
   delegate to it. A feature is not finished while one surface computes it differently, or
   cannot reach it.
4. **Domain breadth on that foundation.** Chemistry, thermodynamic properties and symbolic
   mathematics are added through the same pipeline, so a new domain is as trustworthy as a unit
   conversion. Breadth never comes before the first three goals.

## How we prioritise

Work is taken in this order. An item higher in the list interrupts one lower down.

1. **A defect that gives a wrong answer without saying so.**
2. **Work already in progress.** Finish before starting something else.
3. **Publishing what is done.** Finished work that is not released helps nobody.
4. **Parity.** Closing the gap between what the core can do and what each surface exposes.
5. **New domains**, bounded ones first.

Work without a finish line is not scheduled. It is listed under [Not planned](#not-planned) with
what would bring it back.

## What "done" means

A feature is done when all of these hold:

1. It lives in the Rust core, with exact arithmetic wherever the mathematics is exact.
2. Its numbers are catalog data, so `phs conf` can freeze them. None stay hidden in code.
3. Its reference values are witnesses, each checked against an independent published source.
4. PHS exposes it, and `phs check` knows its dimensions.
5. Python, WebAssembly and Java delegate to the core, held by the shared conformance tests.
6. The guide, the changelog and this page say so.

---

## Where things stand

| Area | State | Open work |
|---|---|---|
| **Units, dimensions, conversion** | Done in the core: the Rust core owns the unit algebra, and Python asks it for parsing, dimensions, conversion plans and kinds. Python still applies a plan with its backends and has its own paths in places: rounding of arrays, a temperature kind lost through some Python-only operations (section 3). | The catalog's constants carry no uncertainty; the Python paths of section 3. |
| **Uncertainty** | GUM propagation with covariance, Monte Carlo, unscented, asymmetric pairs in the core, effective degrees of freedom and coverage factors. Not complete in Python: a unary function, a reduction or the indexing of an uncertain quantity starts a new source, so `-x + x` is not exactly zero (section 3). | That correlation hole; the other open findings; the asymmetric-uncertainty proposal ([#46](https://github.com/Alexisrx96/physure/issues/46)). |
| **PHS language** | Lab-ready: loops, concurrency, debugger, compiled exports, decorators. Its semantics were tightened after the November audit. | A stability line; open audit findings. |
| **Tools and agent surface** | Done: static dimension checking (`phs check`), sandboxed evaluation (`phs eval`, `phs unit`), the MCP server (`phs mcp`), the language server. | A machine-readable language specification. |
| **Bindings** | Python, WebAssembly and Java wrap the core and pass the shared conformance tests. | Python and Java refuse to run under a frozen configuration until Phase 5; WebAssembly reads no frozen file. |
| **Reproducibility (`phs conf`)** | Phases 1 to 4 done: sealed file, engine pin, the eight commands, witnesses, and the numbers that lived in code moved into the catalog, with a [coverage table](conf_coverage.md). | Phase 5 not started. |
| **Chemistry** | The Python extension and the Rust core are done. | PHS builtins; Python still runs its own copy; reaction networks. |
| **Symbolic mathematics** | Phase 1 only: derivatives, heuristic integrals, series, simple ODEs and small matrices, on floating-point coefficients. | Engine defects, then exact coefficients, then polynomials. |
| **Physical models** | Welch–Satterthwaite done. | Buckingham π, real-gas equations of state, steam tables: not started. |
| **Diagrams** | Not started. | Parked. See [Not planned](#not-planned). |

---

## Now

In order. Nothing under [Next](#next) starts before these are finished.

### 1. Finish Phase 4b of the configuration freeze *(done)*

Every number a user would want to pin, audit or override moves out of the code and into the
catalog, so a frozen file governs it. What cannot move is listed in a public coverage table, so
nobody believes something is frozen when it is not.

- [x] Settings for the Monte Carlo sample count and seed, the `while` ceiling, the asymmetric
      shape and the default degrees of freedom. Monte Carlo becomes deterministic by default
      (seed 0), with random draws as an explicit choice.
- [x] The "did you mean" hint for an unknown unit is deterministic.
- [x] Display rules are catalog settings, and printed text is covered by witnesses.
- [x] Standard enthalpies and entropies of formation are catalog data in the core.
- [x] Exchange rates are shipped catalog text, not Python literals.
- [x] The coverage table (`docs/conf_coverage.md`), with a test that fails when it drifts.

Source: the
[audit of code-resident numbers](https://github.com/Alexisrx96/physure/blob/main/docs/superpowers/audits/2026-11-14-code-resident-numbers.md).

### 2. Publish the next release *(done: 0.5.0, 2026-12-07; Maven Central 2026-12-08)*

0.5.0 shipped the temperature kinds, the reserved names, the unit holes, the NumPy interop of Python
and the closed audit findings; the changelog opens with what to change when upgrading from 0.4.x.

- [x] PyPI, crates.io and npm publish 0.5.0 (2026-12-07). All four bumps started their releases by
      dispatch. Hosted macOS runners were not available on the first attempt of three of the
      release runs, and npm needed its Trusted Publisher configured; re-runs finished them.
- [x] npm 0.5.0 has its README and keywords (`curl -s https://registry.npmjs.org/physure`).
- [x] Maven Central publishes 0.5.0. The `java-release.yml` publish job finished at 22:34 UTC on
      2026-12-07 and the portal validated the deployment, but `maven-metadata.xml` listed 0.5.0 only
      from 00:22 UTC on 2026-12-08, about 1 h 48 min later.
- [x] The Maven coordinates in `INSTALL.md` and `physure-java/README.md` are `0.5.0`.

0.4.0 (2026-11-16) shipped everything since 0.3.0, including the breaking changes to PHS: operator
precedence, a zero needs a unit, a condition must be a Bool, `pi` and the catalog constants are
reserved names, Monte Carlo is seeded by default, and a module runs in its own scope. The
changelog opens with what to change when upgrading from 0.3.x.

- [x] The changelog covers the work since `v0.3.0`. It was checked by feature (chemistry, angle
      mode, the configuration freeze phases, witnesses, degrees of freedom, the PHS tools, the
      bindings), not commit by commit.
- [x] The Python, Rust, Java and WebAssembly packages are published (PyPI, crates.io, Maven
      Central, npm).
- [x] The release workflows run end to end. The bumps of Python, core and Java started their
      releases by dispatch. The npm one did not at first: `wasm-release.yml` had no dispatch
      trigger, and it took four attempts. That is fixed.
- [x] npm 0.4.0 has no README or keywords: they were committed after it was published. npm 0.5.0
      has them.

### 3. Close the open audit findings

The November audit and the work since found defects beyond the ones already fixed. Each line keeps the
numbers it was measured with. They are grouped by where the fix goes; within a group, the ones that can give
a wrong answer come first.

#### Python: uncertainty and correlation

- [ ] Every unary element-wise function of an uncertain array-backed quantity, and of a scalar with lineage, is a new measurement with its own source: `-a`, `abs(a)`, `a ** n`, `np.sqrt`, `np.square`, `np.exp`, `np.log`, `np.log10`, `np.sin`, `np.cos`, `np.tan`, `np.arcsin`, `np.arctan`, `np.sinh`, `np.tanh` (`np.negative`, `np.expm1`, `np.log1p`, `np.cbrt`, `np.reciprocal` raise). So `-x + x` is `0 ± 0.0141` for `x = 0.2 ± 0.01 m`, `x ** 2 - x * x` `0 ± 0.0057` and `abs(x) - x` `0 ± 0.0141` (all exactly zero), and the same element by element for arrays (`a ** 2 / a - a` is `± [0.028, 0.057, 0.085] m` for `a = [0.2, 0.4, 0.6] ± [0.01, 0.02, 0.03] m`); `+`, `-`, `*`, `/` between quantities, `a * 2` and conversions keep the correlation. Reductions are new scalar measurements too: `np.sum(a) - np.sum(a)` is `± 0.053` (0), so `a - np.mean(a)` is `± [0.0160, 0.0236, 0.0325]` where it is `± [0.0137, 0.0170, 0.0213]`, `a / np.sum(a)` `± [0.0098, 0.0196, 0.0295]` where it is `± [0.0086, 0.0142, 0.0156]`, and `np.sum(a / np.sum(a))` `1 ± 0.044` where it is exactly `1`. Indexing and slicing as well: `a[0] - a[0]` is `± 0.0141`, `a[1:] - a[1:]` `± [0.028, 0.042]`. `Quantity._convert_via_equivalencies` builds a new source too (its slope can be negative, so reusing the source needs a signed scale of the lineage: `rescaled_to` loses the sign), and `functional.ensure_registered` does not know a converted array's scaled slot. Design sketch: a per-element slope through the scaled slot of the covariance store, as levels convert (`CovarianceModel.mapped(std, slope)`), and for scalars a small `Lineage.scaled(c)` in the core (Rust first); `np.sum`/`np.mean` and indexing as a row or a selection of the slot. Estimate: 1.5 to 2 days for arrays, 0.5 to 1 day for scalars and reductions (measured in the review of the array-conversion spec of 2026-11-23).
- [ ] `q[i]`, a slice `q[0:2]` (and so each element of `np.asarray(q)`) are a new measurement with their own sources: `q[0] - q[0]` and `np.mean(q) - np.mean(q)` are not exactly zero, `np.sum(q[0:2])` of a correlated array sums its elements as independent, and the elements forget any correlation the array held (found implementing the NumPy spec of 2026-11-21).
- [ ] `dot` of uncertain arrays of more than two dimensions and `cross` of uncertain batches or of vectors of mixed lengths raise `TypeError` (not propagated yet; exact ones work). `dot` of uncertain matrices builds dense Jacobians (`(m n) x (m k)`), so large uncertain matrices run out of memory (found implementing the dot/cross spec of 2026-11-22).
- [ ] An uncertain 1-element NumPy array made outside a store context holds a variance only, not a slot in the covariance store: `np.sum`, `np.mean` and `np.dot` of `Q_(np.array([2.0]), 'm', 0.1)` raise `TypeError` ("their correlation was lost by the arithmetic that made them"), `np.cross` of it raises `ValueError` (a one-element vector has no cross product), and its arithmetic loses the correlation (`Q_(np.array([2.0]), 'm', 0.1) * Q_(3.0, 'N')` has a sparse matrix as its uncertainty). Inside `physure.PhysureContext()` it has a slot and works (`np.sum` is `(2.0 ± 0.1) m`, `np.dot` `(4.0 ± 0.4) m²`) (found implementing the dot/cross spec of 2026-11-22; re-run 2026-12-09, where the list form `Q_([2.0], 'm', 0.1)` is the next item's different defect).
- [ ] `Q_([1, 2, 3], 'm', uncertainty=0.1)` keeps a Python `list` as its magnitude (`type(q.magnitude)` is `list`, its uncertainty a `float`), so arithmetic between such quantities raises: `a * a`, `a ** 2`, `a * Q_(3.0, 'N')` and `Q_([2.0], 'm', 0.1) * Q_(3.0, 'N')` (also inside `physure.PhysureContext()`) raise `TypeError: float() argument must be a string or a real number, not 'list'`, `a.to('cm') / a` raises `TypeError: unsupported operand type(s) for /: 'float' and 'list'`, `a.dot(b)` raises `TypeError: dot cannot propagate an uncertainty held as LineageModel` and `a.cross(b)` raises `NotImplementedError: Cross product not supported for scalars`. With `np.array([1, 2, 3])` every one of them works. The 0.5.0 changelog examples for `to`, `dot` and `cross` use the list form. **Done when** a list magnitude becomes an array at construction (or is refused with a clear message) and those examples run (found by the documentation audit of 2026-12, report E1; reproduced 2026-12-09).
- [ ] `physure.save_state(path)` raises `TypeError: cannot pickle 'physure._core.CovarianceStore' object` while a covariance store holds an array (`Q_(np.array([1., 2.]), 'm', 0.1)` then `physure.save_state("s.pkl")`, also inside `physure.PhysureContext()`): the Rust store has no `__reduce__`. With no store active it saves `{"covariance_store": None, "version": 1}` and `load_state` round-trips. No test exercises the function. **Done when** the store pickles (with its correlations) or the API is removed, with a test (documentation audit, report F1; from the audit, not re-run).
- [ ] A scalar with lineage that meets an array is registered in the covariance store as its sources (one block per group first seen together) and, for more than one source, a combination slot: a loop that meets a new scalar of two sources at each step is 1.5 times slower than one independent slot would be (400 steps: 46 s against 30.5 s), and every loop of array results grows faster than linearly because the core's store visits all of its blocks at each propagation (found in the review of the array-conversion spec of 2026-11-23).
- [ ] The Python array path densifies each diagonal Jacobian to n x n before the call into the core: 128 MB per operand at n = 4000 (found measuring T8). Every element-wise operation between uncertain arrays has it: `a.to('cm') + a` (or `a - a`) takes about 2 s at 1e4 elements and raises a clean `MemoryError` (74.5 GiB) at 1e5. Conversions, `np.sum`, `np.mean` and `dot` do not (a scaled slot, a row of the Jacobian).
- [ ] `AutogradPropagator._compute_finite_diff` perturbs every element at once, so for a function that is not elementwise it returns a wrong diagonal Jacobian; the path is unused today (found measuring T8).
- [ ] `@physure.jit` of a function with a `Quantity` constant in its body is wrong or fails: `f(m, h) = m * Q_(9.81, 'm/s^2') * h` raises `SyntaxError: invalid character '²'` (the unit text is written into the baked kernel's source), and in `0.5 * m * v**2 + m * Q_(9.81, 'm/s^2') * h` the tracer drops the constant's unit and refuses a valid sum (`Incompatible units: kg·m²/s² + kg·m`). Passing the constant as an argument works (found checking the README examples, 2026-12-07).

#### Python: NumPy, rounding and comparison

- [ ] `np.polyfit` of quantities is not supported (it fails loudly); it needs its own design.
- [ ] `np.std`, `np.var` and `np.median` of an array-backed quantity raise `TypeError` (no implementation), and `np.sum`/`np.mean` of an uncertain one along an axis of a 2-D (or higher) array, with a `dtype`, an `out` array or an `initial` raise too (`axis=0` of a 1-D array is the whole array and works): they are not implemented with propagation yet. `np.std` and `np.var` of a list of quantities work (first order; at a spread of exactly zero the square root has no derivative and the result is `0 ± 0`) (found implementing the NumPy spec of 2026-11-21).
- [ ] `np.mean` of a list of temperature points (`np.mean([20 degC, 30 degC])`) raises (NumPy sums the points first, and a sum of points is refused) while `np.mean` of an array-backed one gives `25 degC`; the points converted to `K` work as a list. `np.mean` of a list of levels divides the level's number (`np.mean([10 dB, 20 dB])` is `10.2 dB`, the logarithmic sum halved), where the array-backed path refuses levels (found in the final review of the NumPy spec of 2026-11-21).
- [ ] `round`, `math.floor`, `math.ceil` and `math.trunc` of an array-backed Python `Quantity` (NumPy, PyTorch, JAX) are not the core's: the core is scalar, so they keep their backend's path, which is JAX's elementwise half-to-even `round` and a `TypeError` for every other case (`round` of a NumPy array or a PyTorch tensor, `math.floor` of an array of more than one element). The principled fix is a vector form of the core operation, not a second rounding rule in Python (found implementing the Python delegation of round).
- [ ] `q == q.to(u)` is `False` for about 1 round trip in 5 (1064 of 5477 between units of ten families, 529 of them `True` before the change): `.to()` applies the core's rounded plan and `==` reads the exact one, rounded once (`0.3 inch` and `0.3 inch => m`, `12 m` and `12 m => inch`, `0 degF` and `0 degF => degC`). Closing it would need the core's conversion to round once from the exact plan, a change of PHS values (found in the final review of the NumPy spec of 2026-11-21).
- [ ] `np.sin`, `np.cos` and `np.tan` of an angle raise although `math.sin` and PHS `sin` accept one: `np.sin(Q_(0.1, 'rad'))` and `np.sin(Q_(np.array([0.2, 0.4]), 'rad', uncertainty=0.01))` raise `IncompatibleUnitsError: Cannot operate with incompatible units: 'rad' and '1'.` (`math.sin(Q_(0.1, 'rad'))` is `0.0998`; the ufunc works for a dimensionless quantity). **Done when** the ufunc of an angle gives the dimensionless result with its uncertainty (found by the documentation audit of 2026-12, report B; reproduced 2026-12-09).
- [ ] More ufuncs of an array-backed quantity raise `TypeError: operand type(s) all returned NotImplemented from __array_ufunc__` than the ones listed in the first row of this group: with `a = Q_(np.array([0.2, 0.4]), 'm', uncertainty=0.01)` (with or without the uncertainty) `np.positive(a)`, `np.floor(a)`, `np.ceil(a)`, `np.rint(a)`, `np.fabs(a)`, `np.maximum(a, a)`, `np.minimum(a, a)`, `np.hypot(a, a)` and `np.arctan2(a, a)` raise, and so does `np.log2(d)` for a dimensionless `d`. Expected: the unit-correct result (`maximum` and `hypot` keep the unit, `arctan2` of equal units is an angle). What works today: `add`, `subtract`, `multiply`, `divide`, `power`, `sqrt`, `square`, `abs`, `exp`, `log`, `log10`, `sin`, `cos`, `tan`, `arcsin`, `sinh`, `tanh` (the last ones of a dimensionless quantity) (report B; reproduced 2026-12-09).
- [ ] The default tolerances of `approx_eq` differ by layer, so the same pair is equal or not by the path taken: `Q_(1.0, 'm').approx_eq(Q_(1.05, 'm'))` is `False` (`Quantity.approx_eq`, `physure-python/physure/domain/measurement/quantity.py:519`, `rel_tol=1e-9`, `abs_tol=1e-12`) while `physure.approx_eq(Q_(1.0, 'm'), Q_(1.05, 'm'))` is `True` (the helper, `physure-python/physure/ext/helpers.py:20`, `rel_tol=0.1`, `abs_tol=1e-5`); the compiled core class's own `approx_eq` (`physure-python/src/lib.rs:862`, overridden by the Python `Quantity`) has the helper's 0.1 and 1e-5. **Done when** one default holds on every path or the tolerances are required arguments (found by the documentation audit of 2026-12; reproduced 2026-12-09).
- [ ] `Quantity(5.0, 'm')` (the class, not `Q_`) silently drops a string unit: `str(Quantity(5.0, 'm'))` is `'5.0'` and the unit is empty, while `Q_(5.0, 'm')` is `5.0 m`. It should raise, as a dropped dimension is the failure the project exists to prevent (report C; reproduced 2026-12-09).
- [ ] `jax.vmap` over `Q_` quantities raises unless a propagation mode is set: `jax.vmap(lambda m, v: 0.5 * m * v**2)(Q_(jnp.ones(5), "kg"), Q_(jnp.arange(1.0, 6.0), "m/s"))` raises `TypeError: Cannot track provenance for a BatchTracer uncertainty ...`; it works inside `physure.propagation_mode("uncorrelated")` or `physure.python_lineage()`, and `jit` works without either (report C; from the audit, not re-run).

#### Python: API surface and packaging

- [ ] `PhysureDtype.construct_from_string` drops the unit: `pd.Series([1.0, 2.0], dtype="physure[m/s]").dtype` is `PhysureDtype(unit=1)` (dimensionless). The cause is `string[11:-1]` in `physure-python/physure/pandas_ext.py`, where `"physure["` is 8 characters long. It needs a test (report F1; the string index read in code, the first line re-run 2026-12-09 as `.unit` of `construct_from_string("physure[m/s]")` giving a dimensionless unit).
- [ ] `CompoundUnit.conversion_factor_to` returns a scale for a zero-point unit: `units.degC.conversion_factor_to(units.degF)` is `1.8` (the offset is ignored), while `units.dB.conversion_factor_to(units.percent)` raises `ValueError: a level ... has no factor`. It should raise for zero-point units too, so a "factor" cannot be misused (report F1; reproduced 2026-12-09).
- [ ] `Quantity.simplify` expands to base units and picks no derived name: `Q_(1, 'J/s').simplify().unit.to_string()` is `kg·m²/s³`, not `W`, the same as `to_base_units()` (report F1; reproduced 2026-12-09).
- [ ] `physure.uncertainty_mode` accepts anything and ignores keywords: `with physure.uncertainty_mode("bogus"): print(Q_(1, 'm', 0.1))` runs and prints `(1.0 ± 0.1) m`, and `uncertainty_mode("monte_carlo", samples=2000, backend="torch")` ignores `backend` (`docs/scientific_roadmap.md` shows it). It should raise `ValueError` on an unknown mode and on unused keywords, as `propagation_mode` does; `get_uncertainty_mode` is not importable from `physure` (`AttributeError`), unlike `get_uncertainty_model`. `uncertainty_model("moments")` is accepted by name and then raises `NotImplementedError: The 'moments' uncertainty model is not implemented yet`: the context manager should refuse it up front, or the model should work (report F1; reproduced 2026-12-09).
- [ ] `python -m physure --help` and `--version` are evaluated as PHS: `error: Parse error: --> 1:2 ... --help`. Only the `physure` console script has `--help` (report F1; reproduced 2026-12-09).
- [ ] `physure sync-types` says "Successfully generated _generated_types.py and registry.pyi" and also writes `units/__init__.pyi` (`physure-python/physure/cli.py:61`); `physure.__all__` lists `"Quantity"` twice (`collections.Counter(physure.__all__)["Quantity"]` is 2) and `CoreQuantity` is reachable but not in it; `Dimension.length`, `.mass`, `.time` and the other base-dimension accessors are annotated `-> int` but return a `Fraction` for a fractional power (`(Q_(1, 'm')**0.5).dimension.length` is `Fraction(1, 2)`), and there are no `angle` or `money` accessors (report F1; the sync-types text read in code, the other two re-run 2026-12-09).
- [ ] `physure.compile_physics_model`: `target` is accepted and ignored (`del target`), and the `DimensionalError` it raises (`physure._jit.tracer.DimensionalError`, a `TypeError`) is private; the function is not an attribute of `physure` itself (`physure.compile_physics_model` raises `AttributeError`; import it from its module) (report F1; from the audit, partly re-run).
- [ ] The typing stub `physure/_core.pyi` is out of step with the native module (no generator exists; `sync-types` writes `_generated_types.py`, `core/registry.pyi` and `units/__init__.pyi` only): missing are the classes `Interpreter`, `QuantityVector`, `QuantityMatrix`, `MomentsBackend`, `AsymmetricMoments`, the functions `evaluate_phs_native`, `export_mesh_3d_native`, `tokenize_phs_expression`, `transpile_phs_native`, `unit_text`, `formula_text`, `gum_round`, `max_skewness` and many `UnitRegistry` methods. The public Rust classes have no `__doc__` either (`help(physure.Interpreter)` is empty; `physure-python/src/lib.rs` needs `///` docs on the `#[pyclass]` and `#[pymethods]`) (report F1; from the audit, not re-run).
- [x] `load_phs` read and returned named and scaled units wrongly: a parameter declared `g`, `km`, `kPa` or `degC` refused a quantity in that unit (`Unit mismatch: expected 'g', got 'g'`, pinned by the strict `xfail` `test_named_unit_parameter_rejects_matching_foreign_quantity`), a result in a scaled unit came back without its scale (`2 km` was `2 m`, `(3 mm)^2` was `9 m^2`, `2 km / 500 m` was `0.004`), and a result could not be added to another quantity (`Unit mismatch` between equal units). The unit now crosses read by the registry, and a result crosses as a name that expands back to it or in its coherent unit (`Quantity::to_coherent`) (commits `25450b73`, `6735314e`; unreleased).
- [ ] A bare number given to a unit-declared parameter of a `load_phs` function is accepted, and the function runs with it as a plain number: after `fn ident_km(x: km) = x`, `mod.ident_km(x=2.0)` is `2.0`, where PHS refuses `ident_km(2)` (`Unit mismatch: expected '', got 'km'`) unless the function carries `@implicit_units`. `bind_param_value` binds a value that is not a `Quantity` as it is, and `invoke` hands a Python float over as a number, not as the dimensionless quantity a literal is. Done when `invoke` and a call written in PHS agree (found checking the row above).
- [ ] A list argument of a `load_phs` function is read element by element with `float()`, so the unit is dropped (with a `UnitStrippedWarning`: the number is the coherent value), and a list result is a list of bare `physure._core.Quantity` objects, which have no `.to()` (found checking the row above). Done when a list of quantities crosses with its units and a result list is promoted like a scalar.

#### Temperatures and intervals

- [ ] The sum of an interval and a `K` of unknown kind is written in the interval's unit in PHS and the core (`5 delta_degC + 1 K` is `6.0 delta_degC`, a number of unknown kind printed as an interval) and in `K` in Python. An interval plus a known point is written in the point's unit (`5 delta_degC + (20 degC => K)` is `298.15 K`; it was `298.15 delta_degC`) (found implementing the temperature kind).
- [ ] In Python a power of one of a `K` that holds a point (`T ** 1`) is of unknown kind (the core keeps the point); conservative, it refuses nothing (found implementing the temperature kind).
- [ ] In Python a `K` made an interval keeps the flag through a negation and a plain factor (`x * 2`), but a product with a dimensionless quantity (`x * Q_(2, '')`) builds a new unit from the symbols and loses it; and a quantity handed to a PHS module (`physure/module.py`, `_to_core_quantity`) is rebuilt from its exponents without it (found implementing the interval flag), as is a `K` made a point (found implementing the temperature kind).
- [ ] A user's conf that names its own interval unit without the `interval` flag (`myDelta = 1.0, O, [myDelta]`) gets a kelvin of unknown kind, and a misspelt flag in a project's `physure.conf` (`intervall`) is read as an ignored recipe without a word: the lenient reader reports unread fields only for a frozen source. A line that restates a shipped interval entry without the flag is refused (found reviewing the interval flag).
- [ ] A step through another dimension drops the interval flag, as the spec decides (each step of the core's unit algebra keeps it only with a ratio): `(5 delta_degC * 1 s / 1 s) < 20 degC`, `sqrt((5 delta_degC)^2) < 20 degC` and `(5 delta_degC / 1 m) * 1 m < 20 degC` are still `True` in PHS and the core (Python keeps its units as symbols, so `delta_degC` survives there and they are refused). Closing it needs the flag to follow the power of the interval's temperature (an exponent, not a bool) through `*`, `/` and `^` (found implementing the interval flag).
- [ ] A Java `Quantity` carries its unit as text, so an interval the core's arithmetic makes in `K` (`20 degC - 10 degC`) is a plain `K` once it is back in Java: it compares with a point, and `(20 degC - 10 degC) => degC` is still `-263.15 degC` there. Only a unit written as an interval (`delta_degC`, `delta_degF`, a flagged unit of a conf) is refused against a point and in a conversion to or from one (found implementing the interval flag). A point converted to `K` (`20 degC => K`) is a plain `K` in Java for the same reason: it compares with an interval (found implementing the temperature kind).
- [ ] `phs check` is silent on a program the interpreter refuses: a file with `20 degC => delta_degC` and `5 delta_degC < 20 degC` makes `phs check file.phs` print nothing (exit 0), while `phs file.phs` stops at line 1 with "cannot convert a temperature point (`20.0 degC`) to a temperature interval (`delta_degC`)". The README says the check reports where an absolute temperature is used as an interval (report B; reproduced 2026-12-09).

#### PHS: builtins and the symbolic engine

- [ ] The inverse trigonometric and hyperbolic functions the symbolic engine produces (`asin`, `acos`, `atan`, `sinh`, `cosh`, `tanh`, ...) have no runtime function either, so an antiderivative that uses them cannot be confirmed by the quadrature (found while fixing T4).
- [ ] `erf` is unknown to the symbolic engine (`deriv`, `integral`).
- [ ] `limit` of a step function at infinity answers a wrong value: `limit("floor(100/x)", "x", inf)` is `-1.0` (the true limit is 0) and `limit("floor(100/x) + 1", "x", inf)` is `0.0` (the true limit is 1). The extrapolation reports a value although the samples stopped on equal values; it should refuse (found by the Sonar refactor of `limit.rs`; both rows are pinned in `tests/limit_characterization.rs`, marked KNOWN WRONG: update them with the fix).
- [ ] `limit` loses digits to cancellation next to a large point: `limit("(x^2-(1e15 m)^2)/(x-1e15 m)", "x", 1e12 km)` is `2000011650924544 m` (relative error 5.8e-6, and no refusal); the plain `(x^2-1e30)/(x-1e15)` at 1e15 gives the same, so it is older than T11 (found reviewing T11).
- [ ] Python converts between `Hz` and `rad/s` as if they were the same unit: `Q_(10, 'Hz').to('rad/s')` is `10.0 rad/s` (the true value is 62.83) and `Q_(10, 'rad/s').to('Hz')` raises `IncompatibleUnitsError`. PHS refuses the first with `Unit mismatch: expected 'Hz', got 'rad/s'`. Python cannot tell `Hz` from `s^-1` on a `Quantity`, and the core's angle mode refuses `Hz` to `rad/s` without a factor, so the fix is to make Python delegate to it (found closing the angle-mode work).
- [ ] `linspace(0 +/- 1 m, 10 m, 3)` drops the uncertainty of its endpoints (found reviewing the unit holes).
- [ ] `round(560 Ohm * 428 mA, 1)` rounds the internal number in mV and shows `239.68 V` (`(20 degC => delta_degC)` gave `293.15 delta_degC`: an error now, the interval flag); a Monte Carlo `round(1.2345 +/- 0.01 m, 2)` has the mean 1.2299999999999998 (found reviewing round and the temperature kinds).
- [ ] `unit_vector` and the five `sym_*` names are listed as functions of `array` but are not defined there: `use unit_vector from array` then `a = unit_vector([3, 4] m)` gives `Undefined function 'unit_vector'` (`use sym_det from array` is the same; `use sym_det from calc` works). The names are reserved and importable but not callable. Either implement `unit_vector` (`v / norm(v)`) or remove them from the `array` list in `physure-script/src/builtins/mod.rs:22`, which the guide's table of the functions of `array` is generated from (report C; `unit_vector` reproduced 2026-12-09).
- [x] Symbolic division by a numeric zero was dropped: `collect_mul_powers` (`physure-script/src/symbolic/ast.rs`) skipped a numeric `0` raised to a negative exponent, so the denominator vanished. With `use * from calc`, `simplify("1/0")` was `1`, `simplify("x/0")` was `x` and `substitute("5/x", "x", 0)` was `5`, and a series about a pole was a finite wrong one: `series("1/x", "x", 0, 3)` was `x^2/2 + x^3/6 - 1 * x + 1` (report E2; reproduced 2026-12-09). An expression that divides by an exact zero, or has zero to a negative power, is now left as written by every rewrite: `simplify("x/0")` is `x/0`, `substitute("5/x", "x", 0)` is `5/0`, and a series about a pole carries its undefined coefficients, as the comment in `series.rs` promises (`series("1/x", "x", 0, 3)` is `1/0 - 1/0 * x + (0/0 * x^2)/2 + (0/0 * x^3)/6`). It is kept, not an error, because the crucible's contract for these cases is a returned value that is not the finite answer (commit `56170051`; unreleased).
- [ ] An undefined expression is kept, not refused, so a program that goes on with it numerically does not fail: a series about a pole is not refused until a Laurent path exists, `series("x+1", "x", 0, 1.5)` and `series("x+1", "x", 0, -1)` answer a series, `solve("x/0=1", "x")` answers `0.0` and `dsolve("y'=1/0", "y", "x")` answers `y = (1 * -1 * -1 * 1/0 * x + C1)/1`; the crucible expects a controlled error from each (`symbolic.series-pole-center-numeric-use`, `series-fractional-order`, `series-negative-order`, `solve-zero-denominator-equation`, `ode-undefined-rhs-numeric-use`). **Done when** each is refused with a message that names the cause, or the maintainer changes the contract.
- [ ] PHS `expand` is an alias of `simplify` and `solve` handles only a linear equation: `expand("(x+1)^2")` is `(1 + x)^2`; `solve("x^2 - 5*x + 6 = 0", "x")` is refused with `Cannot solve equation symbolically for target 'x'` (as are `solve("x^2 = 4", "x")` and `solve("a*x + b = 0", "x")`); `inv_laplace("1/(s+2)", "s", "t")` is refused (`Failed to invert Laplace fraction`) although `laplace("exp(-2*t)", "t", "s")` is accepted. These are the first deliverables of the symbolic roadmap's later phases; the guide should not suggest more (report E2; `expand` and `solve` reproduced 2026-12-09).

#### PHS: the checker and the report

- [ ] The by-line deduplication of the report does not cover function bodies: a problem in a function body is said at the `fn` line and again at every call line (17 duplicates in a corpus of 278 programs; found measuring T1).
- [ ] After a statement the checker flagged is dropped, a later line that uses its name reports `` `x` has no value `` as a second error: `x = 1 m + 1 s` then `y = x + 2 m` gives `dimension-mismatch` at line 1 and `runtime` at line 2. It once said `Unknown unit 'x' — did you mean 'A'?`; that wording is gone (found measuring T1; re-run 2026-12-09).
- [ ] The report's cascade errors are noisier since T5: `fn g(a) = a + zzz; g(1)` reports the checker at line 1 and the run at line 2 for one problem; and a failed `d = ...` makes a later `d` silently mean the unit day (found reviewing T5).
- [ ] `fn f(a) = max(a, 1 s); f(2 m)` reports the checker at line 1 and the run at line 2 for one problem, the same class as the cascade item above (found reviewing the unit holes).
#### PHS: command line, language server and guide

- [ ] `phs transpile --target <anything unknown>` silently transpiles to Rust: `phs transpile a.phs --target foo -o x.out` prints `Transpiled 'a.phs' -> 'x.out' (Rust target)` and exits 0 (`transpile_target` in `physure-cli/src/main.rs`, `(Some(_), _) => Target::Rust`; the help now says "any other value is read as rust"). Expected: exit 2 with "unknown target 'foo', expected rust, python, java, js, ts". `py`, `javascript` and `typescript` are accepted aliases the help does not list (reports C and F2; reproduced 2026-12-09). Re-run 2026-12-18 on the code generation line: `--static` refuses it (`unknown target 'foo'`, commit `aefe5c22`), while the default mode and `--legacy` still read it as rust.
- [ ] `phs <subcommand> --help` prints the global help, never the subcommand's usage (`phs eval --help`, and the same for `check`, `unit`, `export`, `debug`, `pack`, `serve`, `new-plugin`): `--help` is caught first by `run_flag_command`. Expected: the usage line the subcommand prints on misuse (`usage: phs eval <file.phs|-> [--seed N] [--timeout-ms N]`). The global help lists `check`, `eval`, `unit`, `mcp` and `new-plugin` now; `register-protocol`, `--daemon` and `serve -p` are named only in `physure-cli/README.md` (reports C and F2; `eval --help` reproduced 2026-12-09).
- [ ] The language server reports a stale version: `physure-lsp/src/main.rs:52` has `version: Some("0.2.1".to_string())` in `server_info` while the crate is 0.5.0 (`phs mcp` reports `CARGO_PKG_VERSION`). Fix: `env!("CARGO_PKG_VERSION")` (report F2; read in code 2026-12-09).
- [ ] The hover and completion text of the language server lists the domains and core functions from hand-typed strings that have drifted: the hover for `core` omits `sec`, `csc`, `cot`, `erf`, `dof`, `coverage_factor`, `expanded`, `from_samples`, `approx`, `assert`, `sigma`, `uncertainty` and `parallel_map` (all in `reserved::CORE_FUNCTIONS`, `physure-script/src/reserved.rs:41`); the ones for `calc` and `array` omit `series`, `taylor`, `dsolve`, `laplace`, `inv_laplace`, `inverse_laplace` and `sym_*`; and it points at `use dof from calc`, which is refused. Build the strings from `physure_script::builtins::domain_members(..)` and `CORE_FUNCTIONS`, as the completion for `use` already does (report F2; from the audit, not re-run).
- [ ] The `lang = ...` key of a project's `physure.conf` (the language of the `--html`/`--web` reports, `physure-cli/src/config.rs`) is outside the frozen configuration: `phs conf status` warns that the strict reading refuses it ("a line before the first section"), so such a project cannot freeze its conf as it stands. Decide: accept it in `[Settings]` as a CLI-only key, or document it as outside the freeze; it is undocumented in `physure-cli/README.md` and the `physure.conf` header (report F2; from the audit, not re-run).

#### Code generators and compiled exports

- [ ] The code generators write a unit literal only for the first unit of a compound written after an expression: `(x) kg m/s^2` becomes `x * Q_(1.0, "kg") * m / s ** 2.0` in Python, with `m` and `s` bare identifiers in every target, which do not run (older than T5; found reviewing T5). Re-run 2026-12-18 on the code generation line: the default translation refuses it (`Python static translation: line 2: unbound name 'm'`), and `--legacy` still writes the bare identifiers.
- [ ] The Python transpile prelude defines `def vector(*args): return list(args)` (`codegen/python.rs`), which accepts a mixed vector; the `max`, `min` and `vector` of the other generators were not compared with the interpreter's (found reviewing the unit holes).
- [ ] The Rust target emits `.powf(Quantity::new(..).unwrap())` for a non-integer exponent (`x ^ 0.5`), but `powf` takes an `f64`: the generated Rust does not compile (found fixing T15).
- [ ] A Bool prints `true`/`false` in the generated JavaScript, where the interpreter prints `True`/`False`.
- [ ] `phs export --native` copies the library from `<crate>/target/release`, so it fails when `CARGO_TARGET_DIR` is set (found fixing T15).
- [ ] The generated-code quality workflow (`.github/workflows/codegen-quality.yml`) runs on demand only (`workflow_dispatch`) and has never run on GitHub, so its matrix of five source jobs and twelve runtime jobs is unproven there. Done when one full run is clean and reviewed for all five targets, change-triggered runs are enabled for the parser, the emitters, the CLI, the bindings, the package declarations, the fixtures and the policies, and `codegen/contract` is a required check (README, "Reading and promoting the contract").

#### Bindings

- [ ] The WebAssembly `Quantity` has no math methods (`sqrt`, `abs`, trig, `max`, ...), so the JavaScript and TypeScript targets refuse every builtin call (found fixing T19).
- [ ] The Java binding's `mathFunction` (`physure-java/src/lib.rs`) and the Python `Quantity` have no `sec`, `csc`, `cot`, `erf` (nor `exp`, `ln` in Java).
- [ ] The frozen-configuration refusal of the Python and Java bindings carries an internal plan label in its message: with `PHYSURE_CONF` naming a frozen file, `Q_(1, 'm')` raises `RuntimeError: a frozen configuration is in force (...); the Python binding honours frozen configurations from Phase 5: ...` (`physure-python/src/lib.rs:2073-2076`, `physure-java/src/lib.rs:30`, `physure-core/src/frozen/active.rs:543-556`). A user cannot know what "Phase 5" is; the text should say that the binding does not support frozen configurations yet and point here (reports C and F2; from the audit, not re-run).
- [ ] Python cannot honour a frozen file made with the engine policy `binary`: after `phs conf freeze --reason t --engine-policy binary`, `PHYSURE_CONF=<that file>` and `from physure import Q_` raises `RuntimeError: ... this is not the engine the configuration was validated with (policy binary): binary_sha256: recorded ...` at the import of `physure.domain.measurement.units` (`import physure` alone succeeds), while the policy `release` raises at the first `Q_` with the Phase 5 message. A frozen file made by a build with no commit defaults to `binary`, so this is the common case. Expected: Phase 5 behaviour, or the same refusal as `release` (report D; from the audit, not re-run).

#### Uncertainty models of the core

- [ ] The Monte Carlo and unscented `propagate_function` tables fall through to the identity for an unknown function name, with no error (`erf` was added to all of them; the next function must be).
- [ ] A power of an uncertain quantity with a zero mean loses its uncertainty: `a = 0 +/- 0.1 m` then `a^1` is exactly `0.0 m` (uncertainty 0), not `0.00 ± 0.10 m`. The branch `if m == 0.0 && exponent > 0.0 { exact(0.0) }` (`physure-core/src/uncertainty/trait_def.rs:327-329`) is right for an exponent above 1, where the first-order sensitivity is 0, wrong for exponent 1 (sensitivity 1) and arguable for 0 < exponent < 1, where it is infinite (`docs/uncertainty-gum-compliance.md` section 8, item 1; report D; reproduced 2026-12-09).
- [ ] A zero or non-finite sensitivity becomes exact provenance: `b = 0 +/- 0.1` then `sqrt(b)` is `0.0` with uncertainty 0 and `b^(-1)` is `inf` with uncertainty 0, where `ln(b)` correctly refuses. `Lineage::scale` (`physure-core/src/uncertainty/lineage.rs:151-154`, `if jacobian == 0.0 || !jacobian.is_finite() { return Self::exact(); }`) returns exact provenance, so a result is confidently exact when its derivative is not finite. Expected: a domain error, or an infinite or undefined uncertainty (`docs/uncertainty-gum-compliance.md` section 8, item 2; report D; reproduced 2026-12-09).
- [ ] Asymmetric uncertainties are refused in PHS and Monte Carlo draws only the normal distribution: `x = 12.3 +/- (0.5, 0.4) m` parses and then `x * 2` fails with "An asymmetric uncertainty (+0.5, -0.4) parses but cannot be evaluated yet: nothing propagates the third moment it needs" (report E2; reproduced 2026-12-09; see also the open proposal [#46](https://github.com/Alexisrx96/physure/issues/46)).
- [ ] No curvature detection or warning for first-order propagation: the mode is the user's choice and nothing measures the second-order term (`HessianPropagation`, exposed as `physure.propagate_hessian_uncertainty`, is not wired into `Quantity`). Proposed: warn when `Tr(H Sigma)` exceeds 5 % of the first-order term and suggest `monte_carlo` (report E2; from the audit, not re-run).
- [ ] There are no Type B helpers (rectangular `a / sqrt(3)`, triangular `a / sqrt(6)`): users divide by hand (report E2; from the audit, not re-run).

#### Chemistry

- [ ] Python's `species.py` keeps a second atomic-weight table, and it disagrees with the core's: `physure-python/physure/ext/chemistry/species.py` has its own 118-entry table (the 2013 weights, although its label said 2021: `H` is `1.008 ± 0.0002`, `Zr (91.224, 0.002)`, `Gd (157.25, 0.03)`, `Lu (174.9668, 0.0001)`, `Tc (98.0, 0.0)`) while the core's default edition `standard-2024` has `H` as the interval `[1.00784, 1.00811]`, `Zr 91.222(3)`, `Gd 157.249(2)`, `Lu 174.96669(5)`. `Species("H2O").molar_mass` is `(18.015 ± 0.0011) g/mol` in Python (2026-12-09), and a species with `Zr`, `Gd`, `Lu` or `H` gets another molar mass than in Rust and PHS. The fix is Next item 5, "Python delegates to the core" (reports E2 and F1; the values read in code, from the audit, not re-run).
- [ ] `scripts/gen_chemistry_golden.py` aborts against the current `physure.conf`: `atomic_weights()` asserts `key == "atomic_weights"` for every line of `[Chemistry]` (`scripts/gen_chemistry_golden.py:114`) and the conf has a second key, `thermochemistry` (since commit `0c41617f`), so `molar_mass_rows()` raises `AssertionError: thermochemistry = legacy-python-1` before it writes anything. Fix: accept `thermochemistry` and compare with the committed `tests/golden/chemistry_*.tsv` after a re-run (report F2; reproduced 2026-12-09).

#### CI, release and tooling

- [ ] On Windows the coverage runtime wrote no profile for a process that ended through `std::process::exit` (the CLI's `phs conf` paths looked 25% covered while tested): the CLI now ends through `crate::exit`; `physure-lsp` and the other binaries may have the same blind spot (their gates pass). `scripts/run_sonar.py` `find_llvm_cov_env` joins `PATH` with `:`, which is wrong on Windows. `physure-cli/src/export.rs` was measured at 9 of 127 lines covered (the file has 211 lines now; not re-measured): its round-trip tests, `physure-cli/tests/export_native_roundtrip.rs`, are `#[ignore]` because they run a real `cargo build --release`.
- [ ] The hosted macOS arm64 runner is often unavailable: on the first attempt of three of the four 0.5.0 release runs (Python, core, WebAssembly) the macOS jobs were cancelled before any step ("The job was not acquired by Runner of type hosted even after multiple attempts") and had to be re-run. `bindings.yml` keeps its native libraries for one day (`retention-days: 1`), so a re-run after a day has to start the whole run. **Done when** a release does not depend on re-running a job by hand to get a macOS runner.
- [ ] Split `bindings.yml` so a release waits only for its own binding: `wasm-release.yml` and `java-release.yml` both call the whole workflow, so npm waits for the Java matrix (five JDKs and five platforms) and Java for the WebAssembly tests. **Done when** each release runs the tests of the binding it publishes.
- [ ] Doctests are not in the default `pytest` run (`addopts` is `-ra --benchmark-disable`) nor in CI. `uv run pytest --doctest-modules physure` passes 28 and fails one, `physure/ext/symbolic_regression.py::SymbolicRegressor` (it expects `CompoundUnit(exponents={'m': 1, 's': -2})` and gets `exponents=mappingproxy({...})`). **Done when** the default run includes the doctests and all pass.
- [ ] `physure-core/src/equation.rs` (a `PhyEquation` struct, 45 lines) is not compiled: no `mod equation` declares it (found updating `structure.md`, 2026-12-07). It calls `physure_script::eval_phs`, which the core cannot depend on, so it could not compile if it were wired in: delete it (re-checked 2026-12-09).
- [ ] The installers served by `physure.irvintorres.com` do not match `scripts/`: `https://physure.irvintorres.com/install.cmd` answers 404, `install.sh` runs `cargo install --path /home/irvint/Projects/physure/physure-core ...` and downloads `phs-${OS}-${ARCH}` (the release assets are `phs-linux-x86_64.tar.gz` and so on), and `install.ps1` downloads `phs-windows-amd64.exe` (the asset is `phs-windows-x86_64.zip`). `INSTALL.md` points at the raw GitHub URLs of `scripts/` and says the site is broken. The site is probably deployed from `Alexisrx96/physure-landing` (not verified). **Done when** the three files served equal `scripts/install.sh`, `install.ps1` and `install.cmd` (report A; `install.cmd` and the `cargo install` line re-run 2026-12-09).
- [ ] `scripts/install_pre_push_hook.py` writes a hook that runs `python scripts/pre_push_clean_test.py` without `--quick`, so a new contributor gets the full matrix (every version in `TEST_PYTHON_VERSIONS`); the maintainer's own hook has a `FULL_MATRIX=1` switch and `--quick` by default. `CONTRIBUTING.md` describes the real behaviour. Also `scripts/pre_push_clean_test.py` does not run `mkdocs build --strict`, which CI runs for Python 3.12, and `.env.example` holds only the pre-push settings, not the `SONAR_HOST_URL`, `SONAR_TOKEN` and `SONAR_TOKEN_CORE|JAVA|CLI|LSP|SCRIPT|WASM` that `scripts/run_sonar.py` and `CLAUDE.md` need (reports A and F2; read in code 2026-12-09).

#### Documentation

- [ ] The import and first-use rows of the READMEs (about 15 to 25 ms and about 0.1 s, re-measured on 0.5.0 on 2026-12-09) and the rest of the figures of `docs/benchmarks.md` (0.3.0) have to be re-measured with the method of that page, on a quiet machine. Quick checks on 2026-12-09, one Windows machine, gave 12 to 22 ms for `import physure` and 72 to 140 ms for the first `Q_(1, 'm')`; the 2026-12-07 claim of 6 ms and 40 ms did not reproduce. Single runs of the unit-operation and lineage benchmarks on a loaded machine were 1.5 to 2 times the page's values (`Q_(5.0, 'm')` 23 to 24 us against 15.4 us; 1,000 lineage additions 82 ms against 46 ms), which the load may explain. **Done when** no row of the benchmark page is more than 10 % slower than its 0.3.0 figure, or the page says by how much and why (documentation audit, report D).
- [ ] `physure-python/examples/pinn_harmonic_oscillator.ipynb` ran only after its calls were corrected (`in_units`/`out_units`, `physure.default_system`), but its homogeneity loss is vacuous: cell 7 wraps `m*d2x`, `c*dx` and `k*x` as `Q_(..., "N")` regardless of what they are, so `dimensional_homogeneity_loss` prints 0.000000 at every epoch and demonstrates nothing. It needs a rewrite so the terms carry their real units, and nothing runs the notebooks in CI (documentation audit, report C; from the audit, not re-run).
- [ ] The class reference `docs/reference/quantity.md` (mkdocstrings, `inherited_members: true`) renders the mixin members of `Quantity` (`sqrt`, `conjugate`, `with_dof`, `dof`, `coverage_factor`, `expanded`, ...) but not the attributes of the compiled `CoreQuantity` base (for example `Quantity.magnitude`): griffe cannot read a native class. Fix: a hand-written section, or `.pyi` stubs for `physure._core` (documentation audit, report B; from the audit, not re-run).
- [ ] The language guide (`PHYSURE_LANGUAGE_GUIDE.md`, generated by `phs doc`) cannot derive some of its content yet, and the gaps are written by hand or missing: prose for `for`/`while`/`return`, string interpolation, `export` and `import "lib" as L` (the grammar accepts it, the interpreter answers `Module aliases not yet supported by interpreter`), what `@ensures`, `@stable`, `@experimental` and `@implicit_units` do (`physure-script/src/decorators.rs` keeps the list as a private constant), the uncertainty literal forms (`%`, `dof n`, `+/- k sigma`), and a description of each function the table lists "by name only"; section 4 cannot show a unit's kind (level, temperature point or interval); section 5 is a copy of the completions of `physure-lsp/src/main.rs` and can drift from them; there is no "Checking a program" section for `phs check` and its diagnostic codes (documentation audit, report C; from the audit, not re-run).
- [ ] The READMEs that went out inside the 0.5.0 packages (the PyPI, crates.io and npm pages) are the ones of the release commit; the corrections made since (the badges, the examples, the missing mypy plugin) reach those pages only with the next release of each package. That is not a reason for a release on its own.

#### Closed in 0.5.0

The details, with the commits, are in the 0.5.0 section of the [changelog](https://github.com/Alexisrx96/physure/blob/main/CHANGELOG.md).

- [x] The symbolic engine dropped comparisons: `integral("x < 0.5", "x")` answered `x^2/2` (T2); its parser now refuses any text it did not read. It also read `and`, `or` and `not` as symbols (`simplify("x and y")` was `and * x * y`): fixed in phase 2 of the reserved names.
- [x] Reserved names that no program can bind (design: `docs/superpowers/specs/2026-11-16-reserved-names-design.md`), in three phases: the interpreter, `phs check`, the symbolic parser, the language server, the hosts, the plugins and the language guide (section 1.7). Known gaps are in the spec §11.
- [x] `use * from matrix` panicked; it is an alias of `array`.
- [x] Only the first call of a user function was inlined in a symbolic expression, without its arguments (T3).
- [x] An unbound name evaluated to a string of itself, and was a `ReferenceError` in the generated JavaScript (T5). It is the error `` `foo` has no value `` in both.
- [x] Covariance pruning read a missing variance as an absolute `1.0`, whatever the unit (T7; latent, pruning is off by default).
- [x] `e` meant Euler's number in a symbolic string and was refused elsewhere (T13); a name ending in `e` before `^` was cut (`deriv("time^2", "time")` answered 0).
- [x] A compiled export without contracts had no way to report a failure (T15; commit `cb63930`).
- [x] The JavaScript and TypeScript targets emitted calls the binding does not have (T19; commits `d9fda26`, `1258dc1`).
- [x] Python uncertainty that was silently 0.0 or independent: `np.mean` and `np.sum` of an uncertain array, `dot` and `cross` (specs `2026-11-21-python-numpy-units-hash-design.md`, `2026-11-22-python-dot-cross-uncertainty-design.md`); an exact array combined with an uncertain scalar (`8.5 ± 0.520` where it is `0.900`); an array read in a covariance store it does not belong to and `np.concatenate` of uncertain quantities (they raise now).
- [x] `q.to(unit)` of an uncertain array was a new measurement (`a.to('cm') - a` was `0 ± 14.1 cm`); the converted array reads its source's slot times the conversion's slope (spec `2026-11-23-python-array-conversion-correlation-design.md`).
- [x] Unit holes: `max`, `min`, `vector`, `linspace`, `round` and element-wise results mixed dimensions; `round` overflowed and lost the degrees of freedom; a range read its end in the unit of its start (`for t in 1 km .. 3000 m` ran to 2999 km) (spec `2026-11-20-round-and-temperature-kinds-design.md`).
- [x] The Python `round`, `math.floor`, `math.ceil` and `math.trunc` of a scalar delegate to the core, ties away from zero (spec `2026-11-20-python-rounding-delegates-design.md`).
- [x] Temperatures: the catalog's `interval` flag replaces the unit's name (spec `2026-11-20-interval-flag-design.md`), and a unit holds a temperature kind, point, interval or unknown (spec `2026-11-20-temperature-kind-design.md`), in the core, PHS, WebAssembly and Python.
- [x] Python NumPy interop: a list of quantities is an object array of them (`np.mean([T, T])` kept no unit), and `hash` agrees with `==` through the core's `exact_conversion` (spec `2026-11-21-python-numpy-units-hash-design.md`).
- [x] The ones that failed loudly or only read badly: T1, T4, T5, T8, T9, T11, T18, T20 and T21 are all fixed or done (for T11, `limit` decides the same whatever unit the point is written in, confirms an infinity by finer sampling and scales its first step to a small point; features narrower than about 1e-3 of the coherent unit are refused, and a bounded function narrower than 1e-12 of it can still read as an infinity; T8 was measured and closed with no code change, see `docs/superpowers/audits/2026-11-17-t8-noisy-jacobians.md`: when measured (2026-11-17) the Python suite passed with 1762 tests (it collects 2096 on 2026-12-09), the Java suite with 226 on JDK 21 and the WebAssembly suite with 93 under Node 24; CI covers the other JDKs and platforms). T16 stays an error by decision of 2026-11-17: a sigma bound is written after a literal target (a variable may carry its own uncertainty, which makes 'exact target' ambiguous). The full list, with reproductions, is in section 11.2 of the audit.

#### Crucible findings

The 2026-12-09 run of the external validator (`physure-crucible`) saved 60 failing consumers against 0.5.0: 44
conformance and 16 experimental, in about six root-cause families. One family per patch release, each closed by
the crucible's gate passing its cases on the published build.

- [x] Comparison, `assert` and `approx_eq` collapse values whose canonical magnitude is out of range: `1e307 km < 2e307 km` was `false`, `1e-310 fm == 2e-310 fm` was `true` (finding F-0002, 22 cases; 0.5.1).
- [ ] Uncertainty range loss: the standard uncertainty of `1e-200`-scale or `1e200`-scale quantities is `0` or `inf`, and independent ratios understate it by about 29% (cases `mechanics.uncertainty-*`, `squared-uncertainty-*`, `scaled-*`, `independent-ratio-*`, `shared-ratio-extreme`). Done when those cases pass.
- [x] A unit string with a zero rational denominator (`m^(1/0)`) and a dimension exponent that overflows (`num-rational`) panic where they should be errors (6 cases `mechanics.unit-parser-*`, `dimension-exponent-*`; unreleased).
- [x] `0 m^-1`-style powers (`0^-1`, `0^-0.5`) answered an infinite quantity where a domain error is expected (2 cases `mechanics.zero-negative-*`; unreleased).
- [ ] The sum of two levels goes through linear ratios: `3200 dB + 3200 dB` is `inf`, `-4000 dB + -4000 dB` is a domain error, and a subnormal case is off in the fifth digit (`waves.decibel-sum-*`). Done when they raise or answer to the level's own precision.
- [x] A decimal exponent in parentheses (`m^(0.5)`, `m^(1.5)`, `m^(1/0.5)`) lost its denominator, an exponent that is no finite fraction (`(2 m)^1e30`) dropped the unit, the static checker panicked on a dimension exponent that does not fit in 64 bits, and a unit whose exponent is `i64::MIN` panicked when printed (found while fixing the rows above, not crucible cases; unreleased).
- [x] An exponent computed from a decimal (`x^(1/3.7)`) became a fraction with a 15-digit denominator, and a correct round trip through it was refused (`(2 m)^(1/3.7)` raised to `3.7` was `m^(5667795449411929/5667795449411930)`, and `=> m` answered `Unit mismatch: expected 'm^(5667795449411929/5667795449411930)', got 'm'`). A unit exponent is now the simplest fraction within 16 ulps of the number (`10/37`), and one too small for a 64-bit fraction (`1e-300`) is refused like `1e30` (found while fixing the rows above; unreleased).
- [x] `phs eval` answered an interpreter panic with `the evaluation did not stop N ms after its deadline` (it is now a finding with the code `panic`), and `phs unit` and the MCP tool `describe_unit` answered `unknown unit` for a unit they could not parse (they now give the parser's reason) (found while fixing the rows above; unreleased).
- [ ] The Python binding keeps its own algebra for unit powers, and where it differs the core wins. `exact_power` reads a float exponent with `Fraction(...).limit_denominator(1000)`, so `0.3333333333333` is `1/3` and `0.123456789` is `10/81` where the core keeps what was written within 16 ulps. `RationalUnit` and `Quantity` in `physure-python/src/lib.rs` multiply, divide and raise through the infallible `mul`, `div` and `pow`, which panic on an exponent that does not fit in 64 bits, and the binding's `Quantity.__pow__` reads an exponent that is no fraction as zero (`from_f64(..).unwrap_or(0)`), so the unit goes. Done when the binding delegates both to the core, with tests run against a build of the extension.
- [ ] A parenthesised exponent after a quantity literal takes the power of the whole literal, number included: `9 m^(2)` is `81 m^2` and `9 m^(1/2)` is `3 m^(1/2)`, where `9 m^2` is `9 m^2` and `9 * m^(1/2)` is `9 m^(1/2)`. A reader of `9 m^(1/2)` expects nine times the square root of a metre. Done when the grammar is decided and the language guide says which it is, or the exponent binds to the unit (found checking `load_phs` results).
- [ ] Experimental, non-blocking: `Hz^2/Hz` becomes `rad/s`, trigonometry of whole turns loses accuracy (`waves.*-whole-turns-*`), and kinetic energy and a vector norm overflow in an order of operations that does not (16 cases). Each needs a decision first.

#### Crucible findings, PHS surface

The rows above count the Rust consumers only. The gate report of the 0.5.1 build (2026-12-10) fails 163 cases (92 conformance, 71 experimental): 38 on the Rust surface and 125 on the PHS surface (70 conformance, 55 experimental), and no case fails on both. The PHS conformance cases by family, each a row to close with its own pull request:

- [x] The spread of a temperature point was read as a point: `sigma(20 +/- 0.5 dof 2 degC) => K` was `273.65 K`, not the interval `0.5 K`; the same for `uncertainty`, `expanded`, a Type A standard error and Fahrenheit, and an exact temperature had a spread of `273.15 K`. `Quantity::spread` makes it an interval in kelvin, and `phs check` types `sigma` and `uncertainty` the same way (9 cases `statistics.celsius-*`, `fahrenheit-*`, `exact-celsius-*`; commits `3a8f3e3b`, `e51ca979`; unreleased).
- [x] The `expanded` helper of generated Python (`physure/ext/helpers.py`) built `Q_(U, unit)` with the measurement's own unit, so for a `degC` measurement the expanded uncertainty was a temperature point again: `expanded(Q_(20, "degC", uncertainty=0.5).with_dof(2), 0.95)` was `Quantity(2.15, degC)`, which is `275.3 K`, `T + U` raised `Cannot add two absolute quantities` and `T - U` was an interval in kelvin. It is now an interval in kelvin, built from the domain's own point and interval rules, which ask the core (found while fixing the row above; commit `b45107e7`; unreleased).
- [x] `phs check` had no point-versus-interval comparison check: `(20 degC - 10 degC) < 20 degC` passed with no diagnostic and the run refuses it ("cannot compare a temperature point ... with a temperature interval ..."). The checker follows an interval where the program proves one (a unit the catalog flags, a difference of two points, a sum or a scaling of intervals, `=> K`, the spread of a point) and reports `temperature-points` (found while fixing the row above; commit `9cddcf99`; unreleased).
- [ ] `phs check` does not flag `max` or `min` of a temperature point and a temperature interval, which the run refuses (`max of a temperature point and a temperature interval: ...`); the checker's `mixed-extremum` is for different dimensions only (found while fixing the row above).
- [x] The symbolic engine made an undefined expression finite (`simplify("1/0")` was `1`, `deriv("1/0", "x")` was `0`, `simplify("exp(ln(-1))")` was `-1`) and `substitute` replaced text inside names: 18 of the 33 cases `symbolic.*` (the 12 `symbolic-domain-preservation` cases and the 6 `substitute-atomic-*` and `substitute-preserve-*` cases; commits `56170051` and `393a98b0`; unreleased). The 15 that are left are the open row about refusal above and the two rows below.
- [ ] The symbolic printer drops parentheses, so a result is another expression: `simplify("x - (x - 1)")` is `x - x - 1` (its value is 1, the text reads as -1), `expand("x-(2-x)")` is `x - 2 - x`, `simplify("a - (b + c)")` is `a - b + c`, `simplify("x/(1/0)")` is `x/1/0`, `deriv("(x+1)/(x-1)", "x")` is `(x - 1 - 1 + x)/(x - 1)^2` and `simplify("(x^2)^3")` is `x^2^3`, which the parser refuses. `display.rs` parenthesises by precedence alone, with no rule for the right operand of `-` and `/` or the base of `^`, so a text that is read back (`substitute`, `solve`, a later `deriv`) can mean something else: a silent wrong answer, found while fixing the rows above. **Done when** printing a tree and reading it again gives the same tree, tested on generated trees (crucible `symbolic.simplify-subtraction-roundtrip`, `simplify-integer-power-roundtrip`, `simplify-fractional-power-roundtrip`, `expand-grouped-subtraction`, `expand-double-variable-subtraction`, `derivative-quotient-x2`, `derivative-quotient-x3`).
- [ ] Two other symbolic families, not fixed: a rewrite that assumes a domain, `deriv("(x^2)^0.5", "x")` is `1` for every `x` although `(x^2)^0.5` is `abs(x)` (crucible `symbolic.derivative-absolute-branch-minus1` and `-minus2`), and `sym_eigenvalues("[[100000000,1],[1,100000000]]")` is `[100000000, 100000000]`, which loses the gap of 2 (`symbolic.symbolic-eigenvalue-gap-loss`).
- [ ] The other 28 conformance cases (statistics 11, math 4, thermodynamics 4, arrays 3, fluids 2, metrology 2, mechanics 1, thermal systems 1) and the 55 experimental ones are not triaged yet: each family needs a reproduction and a cause before it becomes a row.

---

## Next

In order, after "Now".

### 4. Phase 5 of the configuration freeze: the bindings

Python, WebAssembly and Java honour a frozen configuration. Today Python and Java refuse to run
while one is in force, so the audit features do not reach most users. Includes the two items
deferred from Phase 4: the Python default coverage probability, and the unit display tables
derived from the catalog.

**Done when** the same frozen file gives the same witnesses through every binding.

### 5. Chemistry on every surface

- PHS builtins: `species()`, `molar_mass()`, `balance()`, `arrhenius()`, `gibbs()`
  ([Phase 6](chemistry_roadmap.md)).
- Python delegates to the core, and its 681 lines of independent chemistry are deleted.
- A sourced thermochemistry edition with uncertainties. The first edition keeps the legacy
  Python numbers unchanged and is named as such.

**Done when** a chemistry result is identical in PHS and Python and is covered by a witness.

### 6. Constants with uncertainties

None of the 411 constants in the catalog carries an uncertainty, and the catalog grammar has no
way to write one (audit T14). For a tool about uncertainty, the gravitational constant should not
be exact.

**Done when** the CODATA constants carry their published standard uncertainties and propagate
like any measurement.

### 7. A stability line for PHS

The language changed in breaking ways in November. Users need to know what will not change
again.

- A machine-readable form of the language reference (`phs spec --json`; the Tools row of "Where
  things stand" lists it as open work). Designed in `docs/LLM_SLM_SYNTAX_EXPOSURE_SPEC.md`: `phs spec
  --prompt`, `phs spec --json` and the generated system prompt are not built.

**Done when** there is a language reference, a conformance suite that every code-generation
target passes, a written deprecation policy, and the language reference is generated from the
implementation with a test that fails when it drifts.

### 8. Documentation for users

The [PHS style guide](tutorials/phs_style.md) covers common choices in scripts.
The test suite checks its examples, including expected errors.

The documentation site is mostly roadmaps and research notes. It needs task guides: an
uncertainty budget from start to finish, checking a script with `phs check`, freezing a
configuration for an audit, and using Physure from an agent through `phs mcp`.

---

## Later

Each item is bounded and has a published reference to test against. Each starts with a short
specification that states its done-criterion, and goes through the pipeline under
[What "done" means](#what-done-means).

| Item | Done when | Design |
|---|---|---|
| Buckingham π in the core | Dimensionless groups come from an exact rational nullspace, in PHS and Python. Today only a neural-network layer in Python does this. | [Scientific companion](scientific_roadmap.md) |
| Real-gas equations of state | Peng–Robinson and Redlich–Kwong reproduce published values. | [Scientific gaps](scientific_gaps_and_rigor.md) |
| Steam tables (IAPWS-IF97) | The standard's own verification tables pass as witnesses. | [Scientific companion](scientific_roadmap.md) |
| Exact coefficients in the symbolic engine | Numeric leaves are exact rationals, not `f64`. Everything below depends on this. | [Symbolic mathematics](symbolic_math_roadmap.md) |
| Multivariate polynomials and Gröbner bases | Canonical forms and Buchberger's algorithm on exact coefficients. | [Symbolic mathematics](symbolic_math_roadmap.md) |
| Partial fractions, series, fraction-free determinants | Exact results, replacing today's floating-point ones. | [Symbolic mathematics](symbolic_math_roadmap.md) |
| Reaction kinetics | Multi-reaction networks integrated as ODEs, with units. | [Chemistry, Phase 7](chemistry_roadmap.md) |
| Chemistry in WebAssembly and Java | The conformance tests cover chemistry. | [Chemistry, Phase 8](chemistry_roadmap.md) |
| Debug adapter and cross-file incremental analysis | The two follow-ons left open by the language-readiness work. | [Language readiness](language_readiness_roadmap.md) |
| Honest package names for the Python library (A2b) | The packages `core`, `domain` and `application` are named so that the names order themselves like the layering contract, none collides with the Rust crate or the extension, and `physure-python/tests/core/import_layers.toml` has no exceptions (it has 5 `[[exception]]` blocks). A2a shipped in 0.3.0; A2b was never built. | [Layering contract, "A2b"](https://github.com/Alexisrx96/physure/blob/main/docs/superpowers/specs/2026-10-27-a2-layering-contract-design.md) |
| Angle mode, stages B and C | `@angles(dimension) { ... }` blocks in PHS (stage B) and reusable sets of decorators (stage C), each with its own spec; `phs check` reads the mode per region. Only stage A (the `angle_mode` setting) shipped, in 0.4.0; `@angles` is not in the grammar. | [Angle mode](https://github.com/Alexisrx96/physure/blob/main/docs/superpowers/specs/2026-11-05-angle-mode-design.md) |
| Static dimension checking, tier T4 | Generated Rust and JavaScript no longer carry `Quantity` or pay for units at run time, which needs a typed intermediate representation. Tiers T1 to T3 shipped in 0.4.0 (`phs check`). | [Static dimension checking](https://github.com/Alexisrx96/physure/blob/main/docs/superpowers/specs/2026-10-30-static-dimension-checking-design.md) |

### Needs scoping first

These are worth doing but have no finish line as written. Each needs a bounded definition before
it can be scheduled.

| Item | What has to be decided |
|---|---|
| Risch integration | Which case. The logarithmic and exponential case is bounded; the full algorithm is not. |
| `dsolve` and `pdesolve` | A named list of equation classes. |
| Verified interval arithmetic (IEEE 1788) | Which conformance level, and whether it is an evaluation mode. This is the strongest form of goal 1: a result with a guaranteed enclosure. A naive `Interval` type exists in `physure-core/src/math/interval.rs`, with no outward rounding and no binding exposes it; there is no affine arithmetic either (documentation audit, report E2). |
| Chemical equilibrium (NASA CEA) | Where the thermodynamic data comes from, and under what licence. |
| DAE index reduction (Pantelides) | An equation-system model, which does not exist yet. |
| Anisotropic tensors | Which ranks and which operations. |
| Kalman filtering, Polars and xarray accessors | Whether they belong in the core or stay Python extras. |
| Free-body and trajectory diagrams | Whether a drawing feature belongs in a calculation engine at all. |
| Faster Gröbner bases (F4/F5) | A benchmark that shows Buchberger is too slow for a real use. |

## Not planned

Parked on purpose. They stay in the sub-roadmaps as designs.

| Item | Why | What would bring it back |
|---|---|---|
| SAT solver, number theory, combinatorics | General-purpose mathematics, far from units and uncertainty. | A physical-modelling feature that needs one. |
| Jordan, Smith and Frobenius canonical forms | Same. | Same. |
| Noether symmetry derivation | A research topic, with no bounded specification. | A specification with reference problems. |
| Circuit schematics, field lines, VSEPR geometries, TikZ export | Drawing, not calculation. | Demand from users, after the first diagrams exist. |
| A curated formula repository | Parked since the language-readiness work. | An explicit decision to start it. |
| Unit objects resolved at `torch.compile` trace time | Measured: the graph breaks are not the bottleneck. | A benchmark that shows otherwise. |
| Extracting the symbolic engine into its own crate | Measured: no binding could drop the interpreter. | A binding that can. |

---

## Done

**Core and units**

- The Rust core owns the unit algebra, conversion and dimensions; Python delegates (0.3.0).
- Exact scales, temperatures as points and intervals, logarithmic units, exact fractional powers.
- Angle mode: the radian and the steradian read as 1 in conversions, never in sums or comparisons.
- One rule for how a unit is written, and it reads back.
- A temperature is a point, an interval or of unknown kind: the catalog's `interval` flag, a `K`
  converted from a point is a point, a point and an interval never compare, in the core, PHS,
  WebAssembly and Python (0.5.0;
  [design](https://github.com/Alexisrx96/physure/blob/main/docs/superpowers/specs/2026-11-20-temperature-kind-design.md)).
- Unit holes closed: `max`, `min`, a vector, `linspace` and `round` refuse values of different
  dimensions, and a vector holds one dimension wherever it is built (0.5.0).
- Python `round`, `floor`, `ceil` and `trunc` of a scalar are the core's, ties away from zero (0.5.0).

**Uncertainty**

- GUM propagation with covariance, Monte Carlo, unscented and asymmetric uncertainties.
- Effective degrees of freedom, coverage factors and expanded uncertainty (Welch–Satterthwaite)
  in the core, PHS, Python, WebAssembly and Java
  ([design](https://github.com/Alexisrx96/physure/blob/main/docs/superpowers/specs/2026-11-01-welch-satterthwaite-design.md)).
- A quantity keeps the sources of its uncertainty, in Java too.
- Python NumPy interop (0.5.0): NumPy never strips a unit or an uncertainty in silence
  (`UnitStrippedWarning`), `np.sum`, `np.mean`, `np.dot`, `np.cross` and `@` propagate through the
  covariance store, a converted array keeps its source, `np.isclose` and `np.allclose` of quantities
  work, `Quantity.sqrt()` and `conjugate()` exist, and `==` and `hash` agree
  ([design](https://github.com/Alexisrx96/physure/blob/main/docs/superpowers/specs/2026-11-21-python-numpy-units-hash-design.md)).

**PHS language and tools**

- Lab-ready: loops, parallel loops, a debugger, incremental language server, compiled exports,
  decorators ([language readiness](language_readiness_roadmap.md)).
- Static dimension checking: `phs check` finds a dimension mismatch without running the program.
- Agent surface: a sandboxed interpreter, `phs eval`, `phs unit`, and the `phs mcp` server.
- Language semantics after the audit: arithmetic binds tighter than conversion and comparison, a
  zero needs a unit, a condition is a Bool, `pi` and the catalog constants are global, one-sided
  limits.
- Reserved names (0.5.0): no program, host or plugin can bind a statement word, a literal, a core
  function or an imported module's function; `phs check`, the language server and the guide know
  them ([design](https://github.com/Alexisrx96/physure/blob/main/docs/superpowers/specs/2026-11-16-reserved-names-design.md)).
- An unbound name is an error, not its own text, and the audit's findings T1 to T21 are closed
  except T14 (0.5.0).
- `sec`, `csc`, `cot` and `erf` exist at run time and are reserved names (0.5.0).
- Code generation in five targets (Rust, Python, Java, JavaScript, TypeScript): `phs transpile` translates a script
  without running it, `--static --function` exports a callable, and an on-demand workflow checks the generated code
  against the packaged runtimes (unreleased).

**Reproducibility**

- `phs conf`, Phases 1 to 4: a sealed frozen file with a hash-chained history, the engine pinned
  by version, commit, build and binary hash, the eight commands with JSON output and exit codes,
  and witnesses (63 built-in reference calculations plus the user's own scripts, compared bit for
  bit); the numbers that lived in code are catalog settings and sections, listed in the
  [coverage table](conf_coverage.md) ([user guide](conf_freeze.md),
  [design](https://github.com/Alexisrx96/physure/blob/main/docs/superpowers/specs/2026-11-07-conf-freeze-design.md)).
- Frozen atomic-weight editions (CIAAW 2024) ([guide](atomic_weights.md)).
- An independent external validator exists as the separate repository `physure-crucible` (local, with
  no remote). Its finding F-0001 (radians remain dimensionful) is resolved; F-0002 (comparison collapses out-of-range magnitudes) is fixed on `fix/compare-range-loss` and open until it ships
  ([design](https://github.com/Alexisrx96/physure/blob/main/docs/superpowers/specs/2026-10-30-external-scientific-validator-design.md)).
- The audit of numbers that live in code, and the fixes for the defects it found.

**Chemistry**

- The Python extension: species, molar equivalency, reaction balancing, thermochemistry and
  kinetics helpers.
- The Rust core module: formula parser, molar mass with uncertainty, exact rational balancing,
  Arrhenius, Gibbs and Clausius–Clapeyron.

**Bindings and project**

- Java and WebAssembly are held to the core by shared golden conformance tests, on every
  platform the Java library ships for.
- First use of the Python package is fast, and parsing a unit no longer copies the catalog.
- 0.4.0 is published on PyPI, crates.io, Maven Central and npm. The release pipeline starts from
  the version bump, and the four bump workflows have run in a real release.
- 0.5.0 is published on PyPI, crates.io, npm and Maven Central; all four releases started from
  their bumps by dispatch. npm publishes through OIDC Trusted Publishing.
- The SonarQube cleanup of the 0.5.0 cycle: the functions over the cognitive-complexity limit of
  `physure-script`, `physure-cli` and `physure-lsp` are split into steps (12 `refactor` commits and 7 `test` commits that mention `S3776`
  between `v0.4.0` and `v0.5.0`, with characterization tests first), the two Java findings are fixed (`bea5eabb`, `4a2723bb`), and
  the coverage of `phs` runs that end with an exit code is recorded on Windows (`8451f5c5`).
- Platform portability: `round` gives the same answer on Linux and Windows (a power of ten is the
  nearest double, `369bf234`), and the covariance model hashes on Python 3.11 (no raw `slice` in
  its hash, `25c70890`).

---

## Sub-roadmaps and designs

These hold designs, mathematics and references. Status lives on this page only.

| Document | Covers |
|---|---|
| [Chemistry](chemistry_roadmap.md) | Species, reactions, thermochemistry, the port to the core and PHS. |
| [PHS language readiness](language_readiness_roadmap.md) | Loops, concurrency, debugger, language server, exports, decorators. |
| [Symbolic mathematics](symbolic_math_roadmap.md) and its [research notes](symbolic_math_research.md) | The computer-algebra design, Phases 1 to 4. |
| [Scientific companion](scientific_roadmap.md) | Buckingham π, steam tables, data-frame accessors, ODEs, Kalman filtering. |
| [Scientific gaps and rigor](scientific_gaps_and_rigor.md) | Equations of state, tensors, interval arithmetic, DAEs, symmetries. |
| [Paper compliance and validation](paper_compliance_and_validation.md) | Where the code follows, or departs from, the cited literature. |
| [Diagramming engine](diagrams_roadmap.md) | Parametric physical diagrams (parked). |
| [Configuration freeze: design](https://github.com/Alexisrx96/physure/blob/main/docs/superpowers/specs/2026-11-07-conf-freeze-design.md) | The frozen file, the engine pin, witnesses, the phases. |
| [Audit of code-resident numbers](https://github.com/Alexisrx96/physure/blob/main/docs/superpowers/audits/2026-11-14-code-resident-numbers.md) | Every number that lives in code, and the open findings. |

## Keeping this page current

1. **Update it in the same branch as the work.** When a phase lands or a new subsystem is
   designed, edit this page before the branch merges. The sub-roadmap changes only if the design
   changed.
2. **One page.** `ROADMAP.md` at the repository root only points here. Do not copy status into
   it or into a sub-roadmap.
3. **No percentages.** An item is done, in progress, or not started. A new item needs a
   "done when".
4. **Links.** Other pages under `docs/` are linked relatively. Anything outside it, including
   `docs/superpowers/` and source files, uses the full
   `https://github.com/Alexisrx96/physure/blob/main/<path>` form, because the documentation
   build fails on a relative link that leaves the docs tree.
5. **Citations.** A new algorithm or physical model needs a published reference in its
   sub-roadmap before it moves out of "Needs scoping first".
