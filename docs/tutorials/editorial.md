# Publication & Verification Add-on Guide

## Directives (in `.phs` comments)
- `# @profile: journal|technical|textbook` — Sets typography and print layout profile (default: `technical`).
- `# @brand: Institution` — Displays an institutional header bar in `#overview`.
- `# @accent: #hex` — Sets `--pub-accent` (strict `#RGB` or `#RRGGBB` only).
- `# @bib: key | citation` — Registers a bibliography entry rendered in `#bibliography`. Use `[cite:key]` in `.latex-prose` (KaTeX, `<code>`, `<pre>`, and links are skipped).
- `# @conclusion: variable` — Generates a deterministic summary sentence with links to `#result-<line>` and parent quantities.

## Integrated Evidence & Result Details
- **`#result-<line>`**: Appends `r.development`, `r.partials` (`.partials` table with nomenclature links), and `r.propagation` (explicitly noting independence is not assumed) inside `details.analysis`. Non-finite numbers (`NaN`, `±Infinity`) are replaced with `—`.
- **`#diagnostics`**: Summarizes `run.diagnostics` by status (`verified`, `failed`, `inconclusive`, `untested`) with line links.
- **`#certificate`**: Exports an **unsigned** JSON validation certificate (`validation-certificate.json`) containing engine metadata, `sha256`, source, references, warnings, diagnostics, and `run.crucible`.

## Security & Limits
- Offline-only, zero network calls, no `innerHTML` or `eval`; all output uses `textContent`.
- Work is capped (200 KB / 4,000 source lines, 200 bibliography entries, 50 conclusions, 500 diagnostics, 100 rows per result table, 1,500 prose text nodes).
- Interactive controls are hidden in print/PDF; lengthy calculations (`.pub-long-calc`) allow page breaks while short blocks and table rows stay intact.
- The validation certificate is **not cryptographically signed** and serves only as a local reproducibility record.
