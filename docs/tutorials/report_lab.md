# Scientific reports

Build the CLI with `cargo build --locked -p physure-cli`. Use the resulting
`target/debug/phs` binary (on Windows, `target\debug\phs.exe`) for these examples.

```sh
phs docs/tutorials/flight_lab.phs --html --theme interactive -o flight.html
phs docs/tutorials/phs_primer.phs --html --theme engineering -o review.html
phs docs/tutorials/plot_gallery.phs --html --theme academic -o figures.html
```

Use `--no-open` for a batch job. The same themes work with `--web`.
The default academic layout keeps the derivations collapsed. Engineering opens
them and the uncertainty summary. Interactive adds the offline WebAssembly
engine. Laboratory combines that engine with expanded reference checks.
Educational opens the nomenclature and derivations. Executive folds the
calculations. Presentation opens a slide deck. Press Escape to return to the
document. Use the arrow keys or Home and End to navigate slides.

Press `/` to search the contents by name, unit or source line. **Night** changes
the screen palette. Printed pages keep the light palette. Use `--language es`
for Spanish navigation, or choose `en`, `fr` or `de`. Scientific tools and
diagnostics still use English. The script's own prose stays in its original language.

## Run from a terminal

```sh
phs report docs/tutorials/flight_lab.phs --theme executive --no-open -o brief.html
phs explore docs/tutorials/flight_lab.phs --theme laboratory -o lab.html
phs verify docs/tutorials/energy_balance.phs --json
phs sweep docs/tutorials/flight_lab.phs --vary angle=5:85:1 --track distance
phs compare earth.phs mars.phs --json
phs report docs/tutorials/flight_lab.phs --pdf -o flight.pdf
phs report docs/tutorials/flight_lab.phs --tex -o flight.tex
phs report docs/tutorials/flight_lab.phs --theme laboratory --bundle -o flight.physure
```

Use two scripts with the same variable names for comparison. The delta is
the second value minus the first, only when display units match. Numeric
sweeps vary one literal in its own unit and accept up to 10,000 samples.
These analysis commands run with sandbox limits, including 30 seconds per
evaluation. They require unique scalar assignments.

PDF export uses headless Edge or Chromium. Set `PHS_BROWSER` to a browser
executable if discovery fails. Presentation prints the academic layout.
The TeX file is a Unicode transcript for LuaLaTeX or XeLaTeX with figure
references. Use HTML or PDF for rendered plots. Choose a fresh path for
each PDF, TeX or bundle export.

A `.physure` directory contains the input, HTML, TeX, scalar measurements,
figures, JSON run record, settings snapshot, check results and SHA-256
manifest. It does not contain the CLI, imported modules, native plugins,
custom catalogs or a PDF. The environment file describes the run and is
not an installable configuration. Keep the directory together and check
the source before sharing or executing it.

## State the scientific question

The following lines in a PHS script select the saved findings, describe
the model and compare a nominal value with an independently chosen target.

```phs
# @highlight: distance peak duration
# @assumption: Launch and landing heights are equal.
# @reference: distance 40.77471967380224 1e-10 m
# @cite: Range follows from horizontal speed multiplied by flight duration.
```

References use an absolute tolerance in the exact displayed unit. Omit the
unit for a dimensionless value. `phs verify` exits with code 1 on failure.
The optional `--reference analytical` reads the same targets. The engine
does not derive independent reference values. Malformed or ambiguous checks
are displayed as failures. A report can still be exported for inspection.
Checks describe the saved run and do not follow slider changes.

[Energy balance](energy_balance.phs) compares gravitational potential energy
lost with kinetic energy gained, then checks how a distance estimate changes
when the step size halves. These claims apply to this model and these inputs.

For an optional independent engine check, set `PHS_CRUCIBLE_REPORT` to a
trusted local Crucible JSON file before generating the report. Physure
matches the executable SHA-256 and records aggregate PHS case counts plus
report and executable fingerprints. A mismatch is shown explicitly. This
imports supplied evidence and does not authenticate it or run the validator.
Raw commands, case names and validator logs stay out of the publication.

## Run a flight experiment

Open [the example script](flight_lab.phs) and its interactive report. Change
**speed** from 20 to 30 m/s. At 45 degrees the ideal range changes from
40.77 to 91.74 m before uncertainty rounding. A new calculation updates the
live results and graph. The numbered calculations, figures, downloadable
source and printed report retain the original run.

- Choose **angle** under **Vary**, **distance** under **Track**, then **Sweep**.
  The engine runs 41 equally spaced evaluations. Use **Play**, scrub through
  them or save the values as CSV. With the example bounds, sample 21 is 45°.
- Choose **Sensitivity** to estimate local slopes using central differences.
  Each input changes by ±0.1% of its current magnitude or one slider step at
  zero. Rows are ordered by the absolute half-difference in the tracked unit.
  A zero slope can occur at a maximum. It does not imply independence.
- **Monte Carlo** propagates 2,000 draws in the embedded engine. The histogram
  and empirical percentiles describe that experiment. P2.5 to P97.5 is a
  sample interval. The saved Gaussian 95% expanded uncertainty uses the core's
  coverage factor and is displayed separately.
- Choose **Motion** to trace the launch in physical coordinates. At phase
  0.5 the projectile is at its peak. The playback clock is illustrative.
  Each point comes from the equations in the script.

Pin a scenario to see output differences as inputs change. Save input JSON
to resume later with the same script and settings. Choose **Apply frame**
to commit a preview to the live controls. Suggested extrema use only the
41 sampled values. Use a narrower sweep for a more precise search.

### Author controls

Use single-line scalar literal assignments. Annotate a slider with its name,
minimum, maximum and positive step, in the assignment's own unit. Choose a
step that places the starting value on a tick. The optional motion annotation
names the input to sweep and the two output coordinates in the same unit.

```phs
# @slider: phase 0 1 0.025
# @motion: phase xpos ypos
phase = 0.5
xpos = 10 m * phase
ypos = 8 m * phase * (1 - phase)
```

Repeat `# @motion: time xa ya` and `# @motion: time xb yb` for a two-body
experiment. Share one input and use the same coordinate unit. Arrows show
finite-difference velocity for metres versus seconds, otherwise change
per input unit. Each frame follows the tracked quantity.

Keep one statement per line. Give each motion variable a unique name.
Unannotated inputs use an automatic range. Positive inputs range from zero to
twice the initial magnitude. Set explicit bounds to exclude singularities.
An invalid scenario stops the study and shows the engine error.

### Replay limits

Use a browser with WebAssembly, Web Workers, blob URLs and DecompressionStream.
The report runs locally with an embedded catalog and a fixed seed. File I/O,
plugins and external modules are unavailable. Controls stay disabled for frozen
runs, catalog overrides, random seeds, ambiguous source lines, incompatible
runtime versions, over 100,000 Monte Carlo draws or a mismatch in scalar values,
units or uncertainties at the starting point. Worker requests have a 15-second
limit. The baseline check covers the original scalar results. It cannot guarantee
agreement across all possible inputs. Use native PHS for final verification.

## Inspect a calculation

Open a calculation to see the reported dimension and base representation.
Substitution uses previously displayed measurements and preserves expression
grouping. Display rounding can make a manual calculation differ from the
unrounded result. Unsupported constructs omit the substitution. Gaussian
contributions are shares of the propagated variance from the engine's lineage.

The run record identifies the source bytes, catalog, available build commit,
configuration and direct imports. Local module hashes are read at report
generation. Transitive dependencies and native plugin binaries are not bundled.
Catalog names are textual matches and can also appear in strings. The record
is descriptive and does not sign the HTML. The CLI rejects an unusable
frozen configuration before execution.

## Explore figures

Curves show ±1 standard uncertainty on measured coordinates. Inspect samples
with the crosshair or slider, zoom around a point or add temporary annotations.
The shaded band joins individual vertical uncertainties. It is not a joint
confidence region. Dense curves retain the band and omit individual markers.

For regular 3D surfaces, expand the heatmap, turn on contours and move the
row selector. The slice uses the original sampled values. Vector-field
streamlines interpolate the sampled field and illustrate direction.

Parallel coordinates support filtering a column, reordering axes and comparing
samples. The linked Pearson matrix uses all rows and up to 24 dimensions.
Select a cell to change the scatterplot. A constant column has undefined
correlation. Scatterplots subsample large tables to at most 1,200 points.
Temporary display settings and annotations are not written back to the file.

The curve analysis panel overlays compatible axes, estimates local slopes and
integrates by trapezoids. Log axes require positive coordinates. Ordinary
least squares uses original unweighted data. The residual screen uses median
absolute deviation for five or more samples when spread is sufficient. It
does not remove observations. PNG export rasterizes an SVG at higher resolution.

The scatterplot offers a fitted 95% normal covariance ellipse for nonsingular
pairs. This describes the fitted population model. It is not a confidence
interval for the mean. The principal component view standardizes the first 24
columns and omits constants. Clustering uses deterministic k-means in the first
two principal components. Groups are exploratory and projection dependent.
Drag to highlight samples or use the keyboard slider. The matrix shows up to
six axes.

Inside a 3D plot open **Surface settings** for orthographic projection, lighting,
mesh visibility and a Z cut with its intersection curve. The
[surface sequence](surface_sequence.phs) uses `# @sequence: 1 2 3` to play
three saved 3D figures on matching grids and axes with a shared scale. No
intermediate frames are invented. Vector fields also offer animated particles
and finite-difference divergence and curl. Interpret the derivatives cautiously
where the native sampler substituted zero for a failed evaluation.

## Maintaining the browser engine

After changes to PHS, core plotting, the WASM adapter or the package version,
run `python scripts/build_report_runtime.py` from the repository root, then
rebuild the CLI. The script uses wasm-pack and the wasm32-unknown-unknown Rust
target. It compresses the generated no-modules glue and engine into
`physure-cli/assets/runtime.json`. The CLI embeds that asset at compile time.
Use `cargo test --locked -p physure-wasm --features report-runtime --lib report_runtime`
to run adapter tests. See [the primer](phs_primer.md) for first steps.

For an offline browser smoke test, build the debug CLI and run
`node scripts/verify_report_lab.cjs` with Playwright installed. The test uses
Edge on Windows and Playwright Chromium on other platforms. It generates its
own reports and saves screenshots in `target/report-check/`.

Run `node scripts/verify_analysis.cjs`, `node scripts/verify_fields.cjs`,
`node scripts/verify_gallery.cjs` and `node scripts/verify_publication.cjs` for numerical analysis, field playback,
publication profiles and package integrity.

## Structuring Reports and Reading Derivations

Organize calculations into titled blocks using `# @section: Title` and arrange side-by-side layouts with `# @columns: 2`. Embed narrative prose as quoted strings and cross-reference equations or plots inline with `[eq:period]` and `[fig:1]`.

Each derived assignment records its **direct scalar dependencies**—the upstream identifiers referenced by that expression, resolved to their prior definitions (capped at 40 nodes for readability). Inspect these links to trace which inputs feed a result without re-running code.

**Formula traces** list intermediate subexpressions in postorder, showing each symbolic form alongside its value-substituted text. Traces are purely symbolic substitutions using recorded display values, not evaluated intermediate steps.

**Caveats:** Dependency extraction and traces only support quantities, identifiers, binary operations (including unit conversions), and positional function calls up to depth 32. Unsupported AST nodes—such as keyword arguments, unary expressions, or complex constructs—trigger an incomplete-dependency warning and omit the formula trace.
