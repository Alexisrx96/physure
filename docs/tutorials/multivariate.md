# Multivariate & Sensitivity Diagnostics

## Features
- **Agglomerative Hierarchical Clustering**: Standardizes each dimension (z-score) and performs average-linkage clustering with an interactive SVG dendrogram and cluster-count selector (`2–6`).
- **Pareto Front Exploration**: Select any X/Y axis pair and `min`/`max` goals. Marks all non-dominated samples—including tied duplicates—on both the SVG scatter plot and the summary table.
- **Covariance & Correlation Diagnostics**: Displays color-shaded correlation or sample covariance matrices across all extracted dimensions.
- **Multi-Output Sensitivity Matrix**: Reads `run.results[r].partials` (`{ input, formula, value, unit }`) and toggles between dimensionless normalized elasticity `(∂y/∂x) · (x/y)` and local partial derivatives with units.
- **CSV Export**: Exports multivariate sample tables (with cluster IDs and Pareto flags) and sensitivity matrices with formula-injection neutralization.

## Limits & Behavior
- **Caps**: Up to `24` dimensions, `500` samples per figure, and `80` samples for agglomerative clustering (larger sets are truncated for clustering with a notice).
- **Accessibility & Print**: Keyboard-focusable controls and scatter points (`tabindex="0"`, ARIA labels). Print styles hide interactive controls and preserve open panels cleanly.
- **Security**: Strictly offline, DOM-safe (`textContent` only, no `innerHTML`, `eval`, or network calls), and tolerant of missing fields in `run`.
