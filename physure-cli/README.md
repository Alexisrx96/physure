<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/Alexisrx96/physure/main/assets/logo-horizontal-dark.svg">
  <img src="https://raw.githubusercontent.com/Alexisrx96/physure/main/assets/logo-horizontal-light.svg" alt="physure" width="380">
</picture>

# PHS — PhysureScript

[![Latest release](https://img.shields.io/github/v/release/Alexisrx96/physure?filter=core-v*&color=F59E0B&labelColor=18181A&label=phs)](https://github.com/Alexisrx96/physure/releases)
[![CI](https://img.shields.io/github/actions/workflow/status/Alexisrx96/physure/tests.yml?branch=main&labelColor=18181A)](https://github.com/Alexisrx96/physure/actions/workflows/tests.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-F59E0B?labelColor=18181A)](https://github.com/Alexisrx96/physure/blob/main/LICENSE)

**A DSL for the person who does the physics, not the person who codes it.**

PHS is a small language for writing engineering and lab calculations exactly the way they
already exist on paper — quantities with real units, formulas, conversions, and tolerances —
and getting a verified, reproducible answer without opening a Python file or an IDE. No
runtime, no Python, no dependency install: `phs` is a single native binary.

## Why PHS exists

Engineering and lab teams already have the physics right. What breaks is the handoff: a
formula written on a whiteboard or in a spreadsheet gets re-typed into application code by a
developer who doesn't know the domain, units get dropped or silently mismatched, and nobody
notices until a number is off by a factor of 1000. PHS closes that gap in both directions:

- **The engineer validates the formula, not the developer.** Someone who knows the physics
  writes and runs the `.phs` script themselves, with real units enforced by the interpreter —
  `5 m + 2 kg` is a hard error, not a silent bug three sprints later.
- **The script *is* the spec.** Once a calculation runs clean, it's handed to the dev team as
  a `.phs` file, a rendered HTML report, or transpiled starting code (`phs transpile calc.phs
  --target python`) — not a description of what the code should do.
- **PHS documents the process, not just the result.** Every run keeps the formula, the
  intermediate steps, the units carried through each operation, and the final conversions
  together in one artifact — the calculation is its own audit trail.

## Quick look

```phs
# @title: Coulomb repulsion between two alpha particles
k  = 8.98755e9 N * m^2 / C^2   # Coulomb's constant
e  = 1.602e-19 C               # elementary charge
r  = 0.1 m

q1 = 2 * e
q2 = 2 * e

F_e = k * q1 * q2 / r^2
F_e => nN                      # convert on the spot
F_e: .3e                       # ...or format in scientific notation

# Measurements carry uncertainty through the whole calculation
speed = 25.0 +/- 0.5 m / s
mass  = 2.0 +/- 0.1 kg
kinetic_energy = 0.5 * mass * speed^2

# Is a measured value within N of its own standard uncertainties of an expected one?
g_exp = 9.81 +/- 0.05 m / s^2
g_exp == 9.80 m / s^2 +/- 2 sigma

"The radius is {r} and the force is {F_e => nN}"
```

```bash
phs coulomb.phs
```

That's the whole workflow: write the physics as physics, run it, get units-checked numbers
back. No project scaffolding, no interpreter setup (a `use` is needed for the `calc`, `array` and `plot`
modules and for plugins).

## Install

```bash
curl -fsSL https://raw.githubusercontent.com/Alexisrx96/physure/main/scripts/install.sh | bash   # macOS / Linux
irm https://raw.githubusercontent.com/Alexisrx96/physure/main/scripts/install.ps1 | iex            # Windows (PowerShell)
```

Both scripts detect your OS/architecture and drop a prebuilt `phs` (plus `physure-lsp` for
editor support) into `~/.local/bin`. See [`INSTALL.md`](../INSTALL.md) for every install path —
Homebrew-style manual download, `cargo install`, building from source, and the VS Code
extension.

## From formula to documentation

`phs` doesn't just evaluate a script — it can turn it into a shareable record of how a number
was produced, with no extra markup required. The `# @title:`, `# @author:`, and `# @abstract:`
header comments already present in a script become the paper's front matter automatically.

```bash
phs calc.phs --html          # standalone HTML report, opened in your browser
phs calc.phs --web           # live local visualizer (formulas, plots, step trace)
phs calc.phs --tui           # terminal dashboard for a running script
```

The HTML report renders each formula as typeset math (KaTeX), lists every intermediate step in
order, and keeps any `plot(...)` calls as inline SVG figures — a lab notebook entry a reviewer
can read without running anything. This is what makes a `.phs` file good enough to hand to a
developer *as* the specification: it shows its work.

## Language tour

- **Units are load-bearing, not decorative.** `5 m + 2 kg` is an error, and `phs check` finds it
  without running the script; `5 lb + 2 kg => kg` is `4.26796185 kg`. Every arithmetic operation
  checks and carries dimensions.
- **Conversions and formatting are part of the expression.** `F => nN` converts on the spot;
  `F: .3e` sets the digits, `F: base` quotes the measurement in the units it is built from
  (`2 kΩ: base` is `2000.0 A^-2 * kg * m^2 * s^-3`), and `F: frac` / `F: ifrac` write it as a
  common or mixed fraction (`1.5 m` is `3/2 m` and `1 1/2 m`) — none of them touch the value.
- **Uncertainty propagates automatically.** `25.0 +/- 0.5 m/s` carries its error bar through
  every subsequent operation; `a == b +/- N sigma` asserts agreement within tolerance.
- **Vectors and array math.** `linspace`, `gradient`, `trapz`, and elementwise arithmetic on
  unit-bearing arrays (`[10, 20, 30] m/s + [1, 1, 1] m/s^2 * 2 s`).
- **User functions with typed, unit-checked parameters:**

  ```phs
  E_campo(r: m) =
      k_e = 8.98755e9 N * m^2 / C^2
      q = 1.602e-19 C
      k_e * q / r^2

  E_campo(5 cm)
  ```

- **Function algebra.** Functions add, subtract, multiply, divide, and compose like the math
  they represent: `h = f + g`, `c = f(g)` builds `c(x) = f(g(x))` — useful for superposing
  fields, combining transfer functions, or composing calibration curves.
- **Symbolic calculus, when you need it.** After `use solve, deriv, integral from calc`,
  `solve("P * V = n * R * T", "T")`, `deriv(...)` and `integral(...)` give algebraic
  derivations alongside the numeric ones.
- **String interpolation** for readable output: `"F = {F_e => nN}"`.
- **Extensible.** `use myplugin_double, myplugin_sum from myplugin` loads a native Rust plugin
  (ABI v2) from the `ext/` folder next to the script (the module is the file's name). The same
  `ext/` folder also takes `.py` extensions, but only when the script runs under Python's
  `physure.Interpreter` (`phs new-plugin NAME --lang python`), never under the `phs` binary.
  Scaffold a native one with `phs new-plugin myplugin --lang rust`.

## Check: dimensions, without running

```bash
phs check orbit_sim.phs            # file:line: error[dimension-mismatch]: ...
phs check a.phs b.phs --json       # an array of findings, for tools
```

`phs check` reads a script and says where a sum, a comparison, a conversion or a call mixes
incompatible dimensions, where a unit is not in the catalog, and where an absolute temperature
is used as an interval. It is silent unless the interpreter would refuse the operation: a value it
cannot type (an imported name, a vector) silences what depends on it. A parameter with a unit
(`fn f(m: kg, v: m/s)`) is checked at every call; one without takes the dimensions of each call and
its body is checked for them. The exit code is 1 when there is an error (warnings do not fail it),
2 when a file cannot be read or does not parse. The language server reports the same findings as
diagnostics while you type.

## Agents: evaluate with units, as JSON

```bash
echo 'x = 9.81 +/- 0.02 m/s^2
x * 2 s' | phs eval -                  # one JSON document on stdout
phs eval orbit_sim.phs --seed 1 --timeout-ms 2000
phs unit kWh                            # dimension, kind and alias of a unit
```

`phs eval` is for text you did not write: a model's equation, a pasted script. It runs in a sandbox: `import`
finds no file, no native plugin is loaded, the mesh export that writes a file is refused, recursion and the
native stack are bounded, evaluation stops at `--timeout-ms` (default 5000), the output is capped at 1 MiB, and
Monte Carlo draws are seeded (`--seed`, default 0) so the same input gives the same answer. There is no flag
that turns the sandbox off; `phs <script.phs>` is the unrestricted way to run a script.

```json
{ "ok": true,
  "results": [
    { "line": 2, "kind": "quantity", "text": "19.62 ± 0.04 m * s^-1",
      "value": 19.62, "uncertainty": 0.04, "unit": "m * s^-1", "dimension": "L·T⁻¹" } ],
  "diagnostics": [ { "line": 5, "severity": "error", "code": "dimension-mismatch", "message": "..." } ],
  "seed": { "source": "setting", "value": 0 } }
```

- `results` has one item per statement that has a value (`name` for an assignment). `kind` is `quantity`,
  `number`, `bool`, `string`, `vector` (with every element in `items`), `matrix`, `function`, `equation`,
  `range`, `plot` or `sigma`. A quantity carries `value`, `uncertainty` and `unit` (an expression the unit
  parser reads back; the empty string for no unit) as one consistent triple, and its `dimension` as the core
  writes it (`1` for dimensionless).
- `diagnostics` merges the static checker (`dimension-mismatch`, `unknown-unit`, `unknown-name`, ...), `syntax`,
  `runtime`, `limit` (depth, stack, time or output), `forbidden` and `panic` (the interpreter itself panicked: the message has the panic's text and `results` is empty). A runtime error on a line the checker
  already reported is not repeated. After a `limit` the run stops; after any other error it goes on.
- The exit code is 0 when `ok`, 1 when there is an error, 2 for a usage error or an unreadable file. A watchdog
  ends the process with a `limit` report if the deadline is not honoured.
- `phs unit <symbol>` prints `{unit, dimension, kind, linear, alias, simplified}`, or `{"error": ...}` and exit 1.
- `phs check -` reads the program from stdin, like `phs eval -`.
- `seed` says which seed the Monte Carlo draws used and where it came from (`--seed`, or the
  `[Settings] monte_carlo_seed` of the catalog in force).

### As an MCP server

```json
{ "mcpServers": { "physure": { "command": "phs", "args": ["mcp"] } } }
```

`phs mcp` speaks the Model Context Protocol over stdio (protocol versions 2024-11-05, 2025-03-26 and 2025-06-18) and
offers four read-only tools: `evaluate` (the report above, with `source`, optional `seed` and `timeout_ms`), `check`
(dimension findings without running), `convert` (`value`, `from`, `to`; absolute temperatures included) and
`describe_unit` (`symbol`), plus the resource `phs://language`, the language reference that `phs doc` writes.
`evaluate` and `check` run the program in a child `phs` process that is killed if it does not finish, so a crash or a
hang cannot take the server down; a wrong program is a normal answer (`ok: false`), and `isError` is reserved for the
tool failing to run.

## Freeze: a reproducible configuration

`phs conf` pins the catalog, the settings and the engine that produced a result in one sealed file,
`physure.frozen.conf`, and makes every later change deliberate and traced.

```bash
phs conf freeze --reason "validated for the 2026 audit"   # write physure.frozen.conf
phs conf verify --run                                     # seal, hashes, engine, and the witnesses again
phs conf diff                                             # what this build would change
```

See the [configuration freeze guide](https://github.com/Alexisrx96/physure/blob/main/docs/conf_freeze.md)
for what it pins and what it does not.

## Transpile: verified physics, real starting code

Once a `.phs` script is validated, hand the dev team something they can build on instead of a
description:

```bash
phs transpile calc.phs --target python -o calc.py
phs transpile calc.phs --target rust
phs transpile calc.phs --target java  -o Calc.java
```

Without an explicit output path, Java now uses the public class name as the
filename. For example, `calc.phs` produces `Calc.java` (previously `calc.java`)
and `inspect-velocity.phs` produces `InspectVelocity.java`. Use `-o Name.java`
to choose a different valid class name. Invalid explicit names are rejected
before writing the file.

The generated code mirrors the script's variables and formulas directly — the developer starts
from logic the domain expert already confirmed is correct, instead of re-deriving it from a PDF
or a Slack message.

## CLI reference

`phs --help` prints the full list; this is it as of 0.5.0, plus the subcommands it shows only
as examples:

```
USAGE:
    phs <script.phs> [OPTIONS]
    phs --repl
    phs transpile <script.phs> [--target <rust|python|java|js|ts>] [--output <file>]
    phs export <script.phs> --fn <name> [--native] [-o <dir>]
    phs debug <script.phs> [--break-fn name] [--break N[:cond]]
    phs pack [dir|manifest]  [-o <bundle.phspkg>] [--allow-execution]
    phs serve [dir|file]     [--port 8080] [--host 127.0.0.1] [--token <secret>]
    phs doc [--save]         Markdown language guide (PHYSURE_LANGUAGE_GUIDE.md)
    phs upgrade [--nightly]
    phs conf [status] | show [SELECTOR] [--origin] | diff [A] [B] | freeze | verify [FILE] | update | seal | history
    phs check <script.phs|->... [--json]
    phs eval <script.phs|-> [--seed N] [--timeout-ms N]
    phs unit <symbol>
    phs mcp
    phs register-protocol
    phs new-plugin <name> [--lang <rust|python|both>] [--dir <path>]

FLAGS & OPTIONS:
    -h, --help               Print help information
    -V, --version            Print version and build commit
    -r, --repl               Start interactive PHS REPL environment
    -t, --target <lang>      Transpile target: rust, python, java, js, ts (default: rust)
    -o, --output <file>      Specify output file path (e.g. out.py, Main.java)
    --tui                    Launch terminal UI dashboard mode
    --web                    Launch local web visualizer server
    --html, --view           Generate and open HTML report
```

`phs register-protocol` registers a `phs://` OS-level protocol handler, so `.phs` files (or
links to them) can be opened directly by the CLI from a browser or file manager.

## Editor support

The [`vsc-physure`](https://marketplace.visualstudio.com/items?itemName=irvintorres.vsc-physure)
VS Code extension (also works in Cursor/VSCodium forks) ships syntax highlighting, live
CodeLens evaluation, hover docs, unit autocomplete, and diagnostics, backed by the same
`physure-lsp` binary distributed alongside `phs`.

## Architecture

```
physure-script/   the PHS engine: lexer, pest grammar, AST, interpreter, transpiler, symbolic module
physure-cli/      this crate — the `phs` binary: REPL, TUI, web visualizer, HTML reports, plugin scaffolding
physure-lsp/      the language server consumed by vsc-physure and any other LSP client
```

Neither `physure-cli` nor `physure-script` links against Python, NumPy, or the `physure`
Python package — a `.phs` script runs identically whether or not Python is installed on the
machine.

## License

[MIT](https://github.com/Alexisrx96/physure/blob/main/LICENSE) — Irvin Torres
