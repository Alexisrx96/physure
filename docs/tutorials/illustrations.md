# Scientific Illustrations User Guide

Add `# @diagram: <kind> <var1> <var2> ...` comments to a PHS source file to render SVG diagrams directly below the `#calculations` heading. Diagrams remain visible in print output while export controls hide automatically.

## Supported Diagrams

| Kind | Arguments (optional in brackets) | Required Dimensions |
| :--- | :--- | :--- |
| `free-body` | `mass gravity applied friction` | mass, accel, force, force |
| `projectile` | `v0 angle gravity [y0]` | speed, angle, accel, [length] |
| `circuit` | `voltage r1 r2 [r3]` | voltage, resistance, resistance, [resistance] |
| `pv-curve` | `p1 v1 v2 [gamma]` | pressure, volume, volume, [dimensionless] |
| `thin-lens` | `focal object_dist object_height` | length, length, length |
| `fluid-flow` | `d1 d2 v1 rho` | length, length, speed, density |
| `phase-portrait` | `mass stiffness damping x0 [v0]` | mass, stiffness, damping, length, [speed] |
| `magnetic-wire` | `current radius` | current, length |
| `orbit` | `semi_major eccentricity` | length, dimensionless |

## Validation & Limits

- **Unique variables:** Each referenced variable must appear exactly once across `run.inputs` and `run.results`; missing or duplicate names render an inline error card.
- **Unit & domain checks:** Units are converted to SI and checked for dimensional compatibility. Invalid domains (e.g., `eccentricity >= 1`, `object_dist == focal`, non-positive mass/radius/resistance) are rejected cleanly.
- **Safety caps:** At most 24 diagrams, 5,000 source lines, and 200 KB of decoded source are processed. All text is inserted via `textContent` with no `innerHTML`, `eval`, or network access.
