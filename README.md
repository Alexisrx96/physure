<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/logo-horizontal-dark.svg">
  <img src="assets/logo-horizontal-light.svg" alt="physure" width="440">
</picture>

<h3><b>Unit-aware, dimension-correct physics computing — from a shared Rust core</b></h3>
<p><i>The same dimensional analysis and uncertainty engine, exposed as a standalone DSL (<code>phs</code>), a Python library, a Rust crate, and a JVM package — with zero overhead under <code>torch.compile</code> / <code>jax.jit</code> where it matters.</i></p>

[![PyPI](https://img.shields.io/pypi/v/physure?color=F59E0B&labelColor=18181A)](https://pypi.org/project/physure/)
[![crates.io](https://img.shields.io/crates/v/physure?color=F59E0B&labelColor=18181A)](https://crates.io/crates/physure)
[![Maven Central](https://img.shields.io/maven-metadata/v?metadataUrl=https%3A%2F%2Frepo1.maven.org%2Fmaven2%2Fio%2Fgithub%2Falexisrx96%2Fphysure%2Fmaven-metadata.xml&label=maven-central&color=F59E0B&labelColor=18181A&cacheSeconds=1800)](https://central.sonatype.com/artifact/io.github.alexisrx96/physure)
[![npm](https://img.shields.io/npm/v/physure?color=F59E0B&labelColor=18181A&cacheSeconds=1800)](https://www.npmjs.com/package/physure)
[![CI](https://github.com/Alexisrx96/physure/actions/workflows/tests.yml/badge.svg?branch=main)](https://github.com/Alexisrx96/physure/actions/workflows/tests.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-F59E0B?labelColor=18181A)](LICENSE)

</div>

---

## What's in this repo

physure is a Rust physics/measurement engine (`physure-core/`) with five ways to use it. Pick
the one that matches how you work — none of them require the others:

| | What it is | Needs Python? |
|---|---|:---:|
| **[PHS](physure-cli/README.md)** | A standalone DSL + CLI (`phs`) for writing engineering/lab calculations as physics, not code — validates a formula before it's handed to a dev team, and doubles as documentation of the calculation process. | No |
| **[physure (Python)](physure-python/)** | The library this README focuses on below: `Quantity`, NumPy/PyTorch/JAX backends, `@physure.jit`. | Yes (it *is* the Python package) |
| **[physure (Rust)](physure-core/README.md)** | The core crate directly, for Rust projects that want dimensional analysis and uncertainty propagation without any FFI. | No |
| **[physure (Java)](physure-java/README.md)** | JNI bindings for JVM projects, published to Maven Central. | No |
| **[physure (WASM / JS)](physure-wasm/README.md)** | WebAssembly bindings for Node.js and JS/TS bundlers, published to npm. | No |

Full install instructions for all five: **[INSTALL.md](INSTALL.md)**.

The rest of this page covers the **Python library**.

## Why physure?

Most unit libraries make you choose between correctness and speed. **physure** *(physics + measure)* refuses the trade-off:

- **Correlated uncertainty propagation.** Full sparse-covariance tracking between quantities (GUM-style), not just independent error bars. If `x` and `y` share history, `x - y` knows it.
- **Native-speed dimensional analysis.** Unit arithmetic runs in Rust (about 170 ns per multiply or divide, measured on 0.3.0) with rational exponents — no floating-point drift in dimensions, zero-copy buffer FFI to NumPy.
- **ML-ready.** `Quantity` wraps NumPy, PyTorch, and JAX arrays. Under `@physure.jit`, units are validated at trace time and *evaporate* at runtime: the baked kernel works on raw numbers.
- **Zero runtime dependencies.** `pip install physure` pulls in nothing else. NumPy/PyTorch/JAX/pandas support activates automatically when those packages are present.

## Quick start

```python
from physure import Q_

d = Q_(10, "km")
t = Q_(2, "hr")
print((d / t).to("m/s"))    # 1.3888888888888888 m/s

# Uncertainty propagates automatically — correlations included
g = Q_(9.8, "m/s^2", uncertainty=0.02)
m = Q_(2.5, "kg", uncertainty=0.001)
E = m * g * Q_(12, "m")
print(E.to("J"))            # (294.0 ± 0.6114...) J
```

The Python package also ships a small unit-aware calculator:

```bash
$ python -m physure "500 N / 2 m^2 => kPa"
0.25 kPa
```

Prefer to skip Python entirely and run calculations as standalone scripts? See **[PHS](physure-cli/README.md)** — a single native binary (`phs`), no interpreter or virtualenv required.

## Highlights

### Units that vanish at compile time

`@physure.jit` traces your function once, validates every dimension in Rust, then runs on raw tensors — dimensional safety with no per-call cost:

```python
from physure import Q_, jit

@jit
def kinetic_energy(mass, velocity):
    return 0.5 * mass * velocity**2

kinetic_energy(Q_(10.0, "kg"), Q_(5.0, "m/s"))   # 125.0 J

@jit
def energy(m, v, g, h):
    return 0.5 * m * v**2 + m * g * h

energy(Q_(10.0, "kg"), Q_(5.0, "m/s"), Q_(9.81, "m/s^2"), Q_(2.0, "s"))
# raises DimensionalError at trace time: Incompatible units
```

Works with plain floats, NumPy arrays, PyTorch tensors (via `__torch_dispatch__` + `torch.compile`), and JAX (`jax.jit`).

### Uncertainty done properly

Choose the propagation mode per block (a project sets its default with `[Settings] propagation_mode` in `physure.conf`):

```python
import physure

with physure.propagation_mode("uncorrelated"):
    ...   # independent errors inside this block (default: correlated)
```

Backends include Gaussian (first-order), Monte Carlo, and Unscented Transform. Covariance lives in a sparse Rust store, so large lineages stay fast and memory stays flat.

The default is correlated because the alternative is quietly wrong: with independent errors `x - x` reports `σ·√2` instead of zero, which looks plausible enough to publish. `[Settings] propagation_mode` in `physure.conf` sets it for a project, and both the core and PHS read it, so they cannot disagree.

One limit to know: correlation is tracked through arithmetic between quantities, but a unary function (`-x`, `sqrt(x)`), a reduction (`np.mean`) or the indexing of an uncertain array starts a new source today, so `-x + x` is not exactly zero. It is tracked in the [Roadmap](docs/ROADMAP.md).

### Batteries included, loaded lazily

Pandas ExtensionArray, pydantic validation, SymPy symbolic quantities, unit-aware `torch.nn` layers, and Arrow IPC serialization each activate only when you use them. Cold import takes a few milliseconds.

## New in 0.5.0

Where 0.4.x quietly answered a question that had no answer, 0.5.0 raises an error that names the fix, or keeps what it used to lose:

- **NumPy no longer strips a unit or an uncertainty in silence.** `np.sum`, `np.dot` and `np.cross` of quantities keep both; asking for plain numbers (`float(q)`, `dtype=float`) warns with `UnitStrippedWarning`.
- **`==` and `hash` agree**, on the value in the coherent unit: `Q_(1, "km") == Q_(1000, "m")` has one hash.
- **A temperature knows what it is.** A point (`20 degC`), an interval (`5 delta_degC`) and a plain `K` are kept apart; ordering a point against an interval, or converting one to the other, is an error (`==` is simply `False`).
- **PHS says what it means.** A name with no value is an error, reserved words cannot be rebound, and `max`, `min` and `vector` refuse values of different dimensions.

What to change when upgrading: **[CHANGELOG](CHANGELOG.md#050---2026-12-07)**.

## How it compares

| | physure | pint | astropy.units | unyt |
|---|:---:|:---:|:---:|:---:|
| Correlated uncertainty (covariance) | ✅ | — | — | — |
| Built-in uncertainty propagation | ✅ | via `uncertainties` | limited | — |
| Rust-accelerated core | ✅ | — | — | — |
| `torch.compile` / `jax.jit` compatible | ✅ | — | — | — |
| Standalone CLI/DSL, no Python required | ✅ ([PHS](physure-cli/README.md)) | — | — | — |
| Runtime dependencies | none | 4 small pure-Python packages | astropy stack | numpy, sympy, packaging |
| Ecosystem maturity | new | ✅ mature | ✅ mature | mature |

If you need a battle-tested converter with a decade of integrations, pint and astropy are excellent. physure is for when you also need **uncertainty you can defend**, **units inside compiled ML code**, or a way to hand a validated calculation to a dev team without a Python file changing hands.

## Performance

| Benchmark | Result |
|---|---|
| Cold `import physure` (on top of the interpreter start) | ~15 to 25 ms |
| First `Q_(...)` (builds the default unit system) | ~0.1 s |
| Unit multiply/divide (Rust core) | ~170 ns |
| Scalar add with dimension check (Rust core) | ~175 ns |
| Covariance propagation (sparse blocks) | ~9.5 µs |

Measured on a Windows laptop in use (Intel i5-13420H, Python 3.14; the import and first `Q_(...)` rows re-measured on 0.5.0 on 2026-12-09 with Python 3.12 on a busy machine, the Rust rows on 0.3.0): treat the values as orders of magnitude, and see the page below for the spread and the environment. The `@torch.compile` overhead is not reported here because it could not be measured on that machine.

Full methodology and reproduction steps: [docs/benchmarks.md](docs/benchmarks.md).

## Installation

```bash
pip install physure            # Rust-compiled wheel, no other dependencies
pip install "physure[numpy]"   # + NumPy/SciPy/Numba acceleration
pip install "physure[torch]"   # + PyTorch backend
pip install "physure[jax]"     # + JAX backend
pip install "physure[all]"     # everything
```

Installing the `phs` CLI, the Rust crate, the Java bindings, or the VS Code extension instead? See **[INSTALL.md](INSTALL.md)**.

### From source (Python package)

```bash
git clone https://github.com/Alexisrx96/physure
cd physure
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh   # Rust, if needed
cd physure-python
uv sync --all-extras --dev
uv run maturin develop --release
```

## Transpiling scripts

`phs transpile input.phs -t python -o output.py` translates supported scripts without executing them. The shorthand `phs input.phs -t python` and the public Rust API `physure_script::transpile` use the same path. Run the generated program to observe assertion failures and incompatible units. Parsing and unsupported constructs still fail during generation.

Use `--static` for explicit static translation or to export a callable with `--function`, `--inputs` and `--result`. For trusted scripts that rely on evaluation during generation, request `--legacy` or call `physure_script::transpile_legacy`. Translation never retries in legacy mode automatically.

## Architecture

```
physure/                     # Cargo workspace root
├── physure-core/            # 🦀 Pure Rust physics engine — no FFI deps
│   └── src/                 #    units, quantity, covariance, uncertainty,
│                            #    symbolic, Arrow serialization
├── physure-python/          # 🐍 PyO3 bindings + Python application layer
│   └── physure/
│       ├── domain/          # Quantity, units, dimensions, uncertainty
│       ├── application/     # Q_ factory, unit-system context, startup
│       ├── backends/        # NumPy / PyTorch / JAX adapters
│       ├── _jit/            # tracing + compile-time dimension checks
│       ├── ext/             # IO, pandas, numba, chemistry, symbolic regression,
│       │                    #   AOT compiler, PHS plugin loader
│       └── nn/              # unit-aware neural network layers
├── physure-script/          # PHS language engine — lexer, parser, interpreter, transpiler
├── physure-cli/             # the `phs` binary: REPL, TUI, web visualizer, HTML reports
├── physure-lsp/             # language server for PHS (consumed by the VS Code extension)
├── physure-java/            # JNI bindings, published to Maven Central
└── physure-wasm/            # WebAssembly bindings, published to npm
```

The rule: **physure-core is the single source of truth**. All dimensional-analysis and
uncertainty math lives in Rust; every other package — Python, PHS, Java, WebAssembly — is a thin translation
layer on top of it.

## Documentation

- [Roadmap](docs/ROADMAP.md) — goals, priorities, what is in progress and what is next
- [PHS README](physure-cli/README.md) — the standalone DSL and CLI
- [Unit reference](docs/UNITS.md) — every unit, prefix, and constant
- [Tutorials](docs/tutorials/) and [examples](physure-python/examples/) — including a unit-checked [PINN notebook](physure-python/examples/pinn_harmonic_oscillator.ipynb)
- [torch.compile integration](docs/torch_compile_integration.md)
- [Symbolic Math & CAS Roadmap](docs/symbolic_math_roadmap.md)
- [Scientific Gaps & Metrological Rigor](docs/scientific_gaps_and_rigor.md)
- [Paper Compliance & Validation](docs/paper_compliance_and_validation.md)

## Contributing

Issues and PRs are welcome. CI requires ruff clean and tests green on Python 3.11–3.14; coverage ≥ 80 % and a green SonarQube gate (no new violations) are checked locally with `make sonar`. See [CONTRIBUTING.md](CONTRIBUTING.md) for how to build and test the workspace, the invariants a change has to hold, and the commit conventions.

## License

[MIT](LICENSE) — Irvin Torres
