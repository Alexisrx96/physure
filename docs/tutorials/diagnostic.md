# Report Diagnostics

`diagnostics(code, results, references)` produces structured JSON diagnostics (`{name, status, message, action, line?}`) with statuses `"verified"`, `"failed"`, `"inconclusive"`, or `"untested"`.

## Automatic Checks
- **Finiteness**: Flags non-finite (`NaN`/`Inf`) values or negative/non-finite uncertainties.
- **Absolute temperature**: Flags temperatures below `0 K`, `0 degR`, `-273.15 degC`, or `-459.67 degF`.
- **Relative uncertainty**: Flags results with `u / |value| >= 25%` as `"inconclusive"`.
- **Dominant variance**: Flags results where a single uncertainty share contributes `>= 80%` (when `>= 2` shares exist).
- **Numerical cancellation (heuristic)**: Only checks simple two-parent exact subtractions (`a - b`) with matching display units where `|a - b| / max(|a|, |b|) < 1e-3`.
- **Reference checks**: Summarizes passed/failed counts, or emits `"untested"` when none are supplied.

## Directives
- `# @limit: variable lower upper unit` — Checks `lower <= value <= upper` (and flags uncertainty overlap as `"inconclusive"`).
- `# @conserve: a b absoluteTolerance` — Checks `|a - b| <= absoluteTolerance`.
- `# @converge: coarse medium fine` — Checks whether `|fine - medium| < |medium - coarse|`.
- `# @condition: a b c d` — Computes the 2×2 ∞-norm condition number $\kappa_\infty = \|A\|_\infty \|A^{-1}\|_\infty$.
- `# @residuals: r1 r2 r3 ...` — Computes lag-1 autocorrelation $r_1$ of at least 3 residuals.

## Limitations
- **Exact unit string matching**: Directives require identical display unit strings; they do not perform unit conversion, returning `"inconclusive"` on mismatch to avoid misleading comparisons.
- **Cancellation is heuristic**: Only simple `a - b` expressions are inspected; complex expressions or correlated uncertainties are not analyzed.
- **Convergence trend only**: Decreasing differences indicate a converging trend, not a formal proof of asymptotic order or grid independence.
- **Small-sample residuals**: Lag-1 autocorrelation has high variance on short series; thresholds (`0.3`, `0.5`) are screening heuristics, not formal hypothesis tests.
- **2×2 conditioning scope**: `@condition` evaluates only 2×2 matrices in the ∞-norm.
