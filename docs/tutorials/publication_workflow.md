# Publication Workflow

This guide walks through a complete Physure publication pipeline from annotated source scripts to static PDFs, interactive HTML studios, JSON analysis outputs, reproducible bundles, and numerical cross-checks. Every CLI invocation follows the same syntax with the command first, the script path second, and flags last.

## Example Scripts

The tutorial directory provides seven focused scripts that cover each stage of the workflow.

- [editorial.phs](editorial.phs) configures document metadata with `# @profile: journal`, `# @brand`, `# @accent`, `# @bib` entries (`gum2008` and `iso80000`), inline citations, `# @conclusion` targets (`distance` and `slope`), and `# @reference` checks.
- [illustrations.phs](illustrations.phs) demonstrates 9 explicit `# @diagram` directives for structured technical figures.
- [diagnostic.phs](diagnostic.phs) exercises `# @limit`, `# @conserve`, `# @converge`, `# @condition`, `# @residuals`, and near-equal subtraction cancellation checks.
- [multivariate.phs](multivariate.phs) covers multi-variable relationships and coupled outputs.
- [volume.phs](volume.phs) demonstrates geometric and volumetric calculations.
- [studio.phs](studio.phs) prepares an interactive visualization layout for browser inspection.
- [precision.phs](precision.phs) defines `distance`, `slope`, and `energy` with uncertainties for numerical verification.

## Publishing Static PDF and Interactive HTML

Use `phs publish` to render formatted reports with the `journal`, `technical`, or `textbook` profiles. Add `--pdf` when you need a static document for print, review, or archival distribution.

```bash
phs publish docs/tutorials/editorial.phs --profile journal --pdf -o target/paper.pdf
```

Static PDF output freezes layout, typography, citations, and figures into a fixed page format, whereas HTML output preserves interactive navigation and dynamic inspection. When you want an interactive workspace without launching a browser automatically, build a studio HTML page with `phs visualize`.

```bash
phs visualize docs/tutorials/studio.phs --studio --no-open -o target/studio.html
```

Language selection supports `en`, `es`, `de`, and `fr`. Localization covers primary navigation chrome and structural labels, not all generated analysis prose or user-authored comments, which fall back to their source text. If PDF generation is unavailable in your environment, fall back to HTML output for review and print from a browser when needed.

## Machine-Readable Analysis

For CI pipelines and automated checks, run `derive`, `diagnose`, and `validate` with `--json` to emit structured output.

```bash
phs derive docs/tutorials/editorial.phs --json
phs diagnose docs/tutorials/diagnostic.phs --json
phs validate docs/tutorials/editorial.phs --json
```

These commands separate symbolic derivation, diagnostic auditing (limits, conservation, convergence, conditioning, residuals, and cancellation), and reference validation into discrete JSON payloads.

## Reproducible Bundles and Diffing

Package a report and its run metadata into a fresh output directory with `--bundle`, then replay and compare results across runs.

```bash
phs report docs/tutorials/editorial.phs --bundle -o target/editorial_bundle
phs reproduce target/editorial_bundle
phs diff target/editorial_bundle target/editorial_bundle_next
```

Always target a new directory when creating a bundle so prior artifacts are not mixed into the snapshot. Bundles have two explicit boundaries. External imports are not replayed during reproduction, and the embedded certificate is self-reported rather than cryptographically signed. Treat bundles as local provenance records rather than tamper-proof attestations.

## Precision Cross-Checking

Physure evaluates runtime arithmetic in standard `binary64` floating point. To check rounding sensitivity on the three examples in [precision.phs](precision.phs) (`distance`, `slope`, and `energy`), run the verification helper at 60 digits of decimal precision.

```bash
python scripts/verify_precision.py --precision 60
```

This script cross-checks those three examples via Python `Decimal` against `binary64` results. It is a targeted verification utility and not a general arbitrary-precision engine for Physure scripts.
