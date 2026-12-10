<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/Alexisrx96/physure/main/assets/logo-horizontal-dark.svg">
  <img src="https://raw.githubusercontent.com/Alexisrx96/physure/main/assets/logo-horizontal-light.svg" alt="physure" width="440">
</picture>

<h3><b>Unit-aware, dimension-correct physics computing — from a shared Rust core</b></h3>
<p><i>The same dimensional analysis and uncertainty engine, exposed as a standalone DSL (<code>phs</code>), this Python library, a Rust crate, and a JVM package — with zero overhead under <code>torch.compile</code> / <code>jax.jit</code> where it matters.</i></p>

[![PyPI](https://img.shields.io/pypi/v/physure?color=F59E0B&labelColor=18181A)](https://pypi.org/project/physure/)
[![crates.io](https://img.shields.io/crates/v/physure?color=F59E0B&labelColor=18181A)](https://crates.io/crates/physure)
[![Maven Central](https://img.shields.io/maven-central/v/io.github.alexisrx96/physure?color=F59E0B&labelColor=18181A)](https://central.sonatype.com/artifact/io.github.alexisrx96/physure)
[![CI](https://img.shields.io/github/actions/workflow/status/Alexisrx96/physure/tests.yml?branch=main&labelColor=18181A)](https://github.com/Alexisrx96/physure/actions/workflows/tests.yml)
[![Python 3.11–3.14](https://img.shields.io/badge/python-3.11%20%7C%203.12%20%7C%203.13%20%7C%203.14-F59E0B?labelColor=18181A)](https://pypi.org/project/physure/)
[![License: MIT](https://img.shields.io/badge/license-MIT-F59E0B?labelColor=18181A)](https://github.com/Alexisrx96/physure/blob/main/LICENSE)

</div>

---

This is the **Python package**. physure also ships as a standalone CLI/DSL that needs no Python
([PHS](https://github.com/Alexisrx96/physure/blob/main/physure-cli/README.md)), a pure Rust
crate, JVM bindings on Maven Central and WebAssembly bindings on npm — see the
[project README](https://github.com/Alexisrx96/physure#readme) for all five and
[INSTALL.md](https://github.com/Alexisrx96/physure/blob/main/INSTALL.md) for every install path.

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

Or straight from the command line — physure ships a unit-aware calculator and REPL:

```bash
$ python -m physure "500 N / 2 m^2 => kPa"
0.25 kPa
```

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

One limit to know: correlation is tracked through arithmetic between quantities, but a unary function (`-x`, `sqrt(x)`), a reduction (`np.mean`) or the indexing of an uncertain array starts a new source today, so `-x + x` is not exactly zero. It is tracked in the [Roadmap](https://github.com/Alexisrx96/physure/blob/main/docs/ROADMAP.md).

### NumPy and units

A quantity never becomes a bare number silently: `float(q)` and `np.asarray(q, dtype=float)` warn (`physure.UnitStrippedWarning`) and give the value in the coherent unit. Take the number on purpose with `q.to('cm').magnitude`. See Best Practices in the [documentation index](https://github.com/Alexisrx96/physure/blob/main/docs/index.md).

### Batteries included, loaded lazily

Pandas ExtensionArray, pydantic validation, SymPy symbolic quantities, unit-aware `torch.nn` layers, and Arrow IPC serialization each activate only when you use them. Cold import adds about 15 to 25 ms to the interpreter start.

## How it compares

| | physure | pint | astropy.units | unyt |
|---|:---:|:---:|:---:|:---:|
| Correlated uncertainty (covariance) | ✅ | — | — | — |
| Built-in uncertainty propagation | ✅ | via `uncertainties` | limited | — |
| Rust-accelerated core | ✅ | — | — | — |
| `torch.compile` / `jax.jit` compatible | ✅ | — | — | — |
| Standalone CLI/DSL, no Python required | ✅ | — | — | — |
| Runtime dependencies | none | 4 small pure-Python packages | astropy stack | numpy, sympy, packaging |
| Ecosystem maturity | new | ✅ mature | ✅ mature | mature |

If you need a battle-tested converter with a decade of integrations, pint and astropy are excellent. physure is for when you also need **uncertainty you can defend** and **units inside compiled ML code**.

## Performance

| Benchmark | Result |
|---|---|
| Cold `import physure` (on top of the interpreter start) | ~15 to 25 ms |
| First `Q_(...)` (builds the default unit system) | ~0.1 s |
| Unit multiply/divide (Rust core) | ~170 ns |
| Scalar add with dimension check (Rust core) | ~175 ns |
| Covariance propagation (sparse blocks) | ~9.5 µs |

Measured on a Windows laptop in use (Intel i5-13420H, Python 3.14; the import and first `Q_(...)` rows re-measured on 0.5.0 on 2026-12-09 with Python 3.12 on a busy machine, the Rust rows on 0.3.0): treat the values as orders of magnitude, and see the page below for the spread and the environment. The `@torch.compile` overhead is not reported here because it could not be measured on that machine.

Full methodology and reproduction steps: [docs/benchmarks.md](https://github.com/Alexisrx96/physure/blob/main/docs/benchmarks.md).

## Installation

```bash
pip install physure            # Rust-compiled wheel, no other dependencies
pip install "physure[numpy]"   # + NumPy/SciPy/Numba acceleration
pip install "physure[torch]"   # + PyTorch backend
pip install "physure[jax]"     # + JAX backend
pip install "physure[pandas]"  # also [pydantic], [symbolic], [io], [rich]
pip install "physure[all]"     # everything
```

### From source

```bash
git clone https://github.com/Alexisrx96/physure
cd physure
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh   # Rust, if needed
cd physure-python
uv sync --all-extras --dev
uv run maturin develop --release
```

## Architecture

```
physure/                     # Cargo workspace root (7 crates)
├── physure-core/            # 🦀 Pure Rust physics engine — no FFI deps
│   └── src/                 #    units/catalog, quantity, covariance, uncertainty,
│                            #    chemistry, frozen config, Arrow serialization
├── physure-script/          # PHS language engine (parser, interpreter, symbolic CAS)
├── physure-cli/             # the `phs` command
├── physure-lsp/             # language server
├── physure-java/            # JVM bindings (Maven Central)
├── physure-wasm/            # WebAssembly bindings (npm)
└── physure-python/          # 🐍 PyO3 bindings + Python application layer (this package)
    └── physure/
        ├── domain/          # Quantity, units, dimensions, uncertainty
        ├── application/     # Q_ factory, unit-system context, startup
        ├── backends/        # NumPy / PyTorch / JAX adapters
        ├── _jit/            # tracing + compile-time dimension checks
        ├── ext/             # IO, pandas, numba, chemistry, symbolic regression,
        │                    #   AOT compiler, PHS plugin loader
        └── nn/              # unit-aware neural network layers
```

The rule: **physure-core is the single source of truth**. Units, dimensions, conversion and scalar uncertainty provenance live in Rust; Python delegates to it. A few array paths still compute in Python (rounding of arrays, element-wise functions of uncertain arrays): they are listed in the [Roadmap](https://github.com/Alexisrx96/physure/blob/main/docs/ROADMAP.md).

## Documentation

- [Unit reference](https://github.com/Alexisrx96/physure/blob/main/docs/UNITS.md) — every unit, prefix, and constant
- [Tutorials](https://github.com/Alexisrx96/physure/tree/main/docs/tutorials/) and [examples](https://github.com/Alexisrx96/physure/tree/main/physure-python/examples/) — including a unit-checked [PINN notebook](https://github.com/Alexisrx96/physure/blob/main/physure-python/examples/pinn_harmonic_oscillator.ipynb)
- [torch.compile integration](https://github.com/Alexisrx96/physure/blob/main/docs/torch_compile_integration.md)

## Contributing

Issues and PRs are welcome. CI requires ruff clean and tests green on Python 3.11–3.14; coverage ≥ 80 % and a green SonarQube gate (no new violations) are checked locally with `make sonar`. See [CONTRIBUTING.md](https://github.com/Alexisrx96/physure/blob/main/CONTRIBUTING.md) for the full development guide.

## License

[MIT](https://github.com/Alexisrx96/physure/blob/main/LICENSE) — Irvin Torres
