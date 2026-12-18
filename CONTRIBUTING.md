# Contributing to Physure

Thanks for being here. Physure is a physical-quantity engine: units, dimensions and
uncertainty, with a Rust core and Python, Java, WebAssembly and PHS front ends. This file is what you
need to build it, test it, and get a change merged.

Questions, proposals and "is this in scope?" are welcome as issues before any code. A
design discussion costs one thread; a rejected PR costs an afternoon.

---

## Layout

One repository, seven workspace crates (`physure-python/` is both the PyO3 crate and the
Python package). The names do not all match their directories, which trips people up:

| Directory | What it is | Published as |
| --- | --- | --- |
| `physure-core/` | The engine: units, dimensions, uncertainty, propagation | crate **`physure`** on crates.io — never `physure-core` |
| `physure-script/` | PhysureScript: pest grammar, interpreter, transpilers | not published (built from the workspace) |
| `physure-cli/` | The `phs` binary | the `phs` binary, on the `core-v*` GitHub release |
| `physure-python/` | The Python package and the PyO3 bindings | `physure` on PyPI |
| `physure-java/` | The Java classes and the JNI bridge | **`io.github.alexisrx96:physure`** on Maven Central |
| `physure-lsp/` | The language server for PHS | the `physure-lsp` binary, on the same release |
| `physure-wasm/` | The `wasm-bindgen` bindings for JS/TS | npm package **`physure`** |

The Rust library target inside `physure-core/` is called `physure_core`, so Rust code says
`use physure_core::...` while `Cargo.toml` says `physure`. That split is deliberate; please
do not "fix" it.

Inside `physure-python/physure/`:

```
application/    factories (Q_), context (ContextVar), startup (.conf -> UnitSystem), IO, jit
domain/         measurement/ (Quantity, Dimension, CompoundUnit, UnitSystem, uncertainty
                models, conversion plans) and symbolic/ (SymPy-backed)
core/           BackendManager dispatcher, protocols, the unit registry, formatting
backends/       per-backend ops (numpy, torch, jax, pure Python, core)
_jit/           tracing and kernel baking
infrastructure/ small per-system .conf files (international, imperial, currency); the base
                catalog is physure-core/src/units/physure.conf, embedded in the extension
ext/, nn/       optional integrations, unit-aware torch layers
```

Which package may import which is a rule, and a test enforces it: `tests/core/test_import_layers.py` reads the layer map in `tests/core/import_layers.toml` and fails on an import that goes up the layers (see "Python import layers" in `structure.md`). When it fails it prints the importing module, the imported module, the layer of each and the line. Import from a lower layer instead of the package facade (`from physure import X` inside the package is always wrong), put a new module in a layer in the TOML file, and record an exception only if the import is temporary and someone owns removing it.

---

## Build

You need Rust (stable), [uv](https://docs.astral.sh/uv/), and a JDK only if you touch Java.

**The Python virtualenv lives in `physure-python/`, not at the repository root.** Every `uv`
command below is run from there.

```bash
# Rust only
cargo build
cargo build --release --bin phs          # the phs CLI -> target/release/phs

# Python, including the native extension
cd physure-python
uv sync --all-extras --dev
uv run maturin develop --release         # rebuild after ANY change under physure-core/src,
                                         # physure-script/src or physure-python/src
```

`maturin develop` is not optional after touching Rust: the Python package imports a compiled
`physure._core`, and a stale one will have you chasing a bug you already fixed. The same goes
for `target/release/phs` — rebuild it before trusting what the CLI prints.

Preview the documentation site with `cd physure-python && uv run mkdocs serve`. CI builds it
with `uv run mkdocs build --strict` from the same directory.

Working in a git worktree? Run `uv run maturin develop --release` from that worktree's own
`physure-python/`. If you ever run `maturin` without `uv run`, check `echo $VIRTUAL_ENV`
first: a venv inherited from another checkout would receive your build silently.

Every worktree that builds keeps its own `target/` (5 to 50 GB) and `.venv`. After a branch
merges, run `python scripts/clean_worktrees.py` to see which worktrees are fully in `origin/main`,
and `--apply` to remove them with their branches. It keeps any worktree with uncommitted changes
or with a patch `origin/main` lacks.

---

## Test

```bash
cargo test -p physure -p physure-script -p physure-cli -p physure-lsp   # what CI runs
cargo test --workspace                                                  # adds the binding crates

cd physure-python
uv run pytest                            # the whole suite, a few minutes
uv run pytest tests/test_uncertainty.py::test_name -xvs   # one test
```

The default `pytest` run does **not** include doctests (`addopts` is `-ra --benchmark-disable`),
and CI does not run them. Run them yourself after touching a docstring example:
`uv run pytest --doctest-modules physure`. Today one fails,
`physure/ext/symbolic_regression.py::SymbolicRegressor`; turning them on by default is on the
[roadmap](docs/ROADMAP.md). Keep examples runnable or leave them out.

`tests/conftest.py` has an autouse `clean_state` fixture that clears `CompoundUnit._cache`,
`Dimension._cache` and the global `CovarianceStore` between tests. Any new global cache has
to be added there, or you will spend a day on a test that only fails when run after another.

One known flake: `tests/test_performance_and_interop.py::test_arrow_speed` asserts against a
wall clock and sits close to its threshold. A lone failure there is a busy machine.

---

## Quality gates

CI (`.github/workflows/tests.yml`) enforces ruff, the tests and the Python matrix. Coverage
and the Sonar gate are checked with `make sonar` and a `.env` holding `SONAR_TOKEN` (copy
`.env.example`). A PR that touches only `docs/**` or markdown files in the repository root
(`*.md`) runs no CI; a crate's own `README.md` does not count as one of those.

1. **Ruff clean** — `uv run ruff check .` and `uv run ruff format --check .`
2. **Tests green, coverage ≥ 80%** — CI runs the Rust tests of `physure`, `physure-script`,
   `physure-cli` and `physure-lsp` and the Python suite, without coverage; the 80% floor
   (`fail_under`) is measured by `make sonar`. New code should arrive tested; if a module drops
   below the bar, add tests in the same PR rather than lowering it
3. **Python 3.11 through 3.14** all pass
4. **SonarQube gate green on new code** — `physure-core` and `physure-script` are held to the
   "Physure Core Strict" gate (new coverage ≥ 90%, duplication ≤ 2%); every other project to
   "Sonar way" (new coverage ≥ 80%, duplication ≤ 3%); both require no new violations and every
   security hotspot reviewed
5. **`ty` is advisory** — there is a backlog of pre-existing errors. Don't add new ones to
   files you touch; burn the old ones down when you happen to be there.

---

## The invariants

These are not style preferences. Breaking one is a bug even when every test passes.

- **Unit correctness is the product.** Never silently drop a dimension, a conversion factor
  or an uncertainty. If an operation cannot preserve them, raise. A wrong answer with
  confident units is worse than an exception.
- **The Rust core comes first.** If the core has an implementation, the other languages
  delegate to it. Two implementations of the same rule become two answers.
- **Zero runtime dependencies.** `dependencies = []` in `physure-python/pyproject.toml` stays
  empty. Anything new goes in an optional extra with a lazy import.
- **First use stays fast (~0.5s).** `import physure` and the first `Q_()` must not pull in
  torch or scipy or build more than one `UnitSystem`. Check with
  `time python -m physure "500 N / 2 m^2 => kPa"` after touching import paths.
- **Unit aliases collide silently.** The *later* definition of a name replaces the earlier
  one, with no warning. Before adding any unit or alias, grep the symbol across every `.conf`
  file — this is how `gal` became galileo instead of gallon.
- **Global state must be resettable.** See the `clean_state` fixture above.
- **Never commit machine-specific config.** `.env`, a `physure-core/.cargo/config.toml` with
  local rustflags, and `.claude/settings.local.json` are gitignored. They have broken CI
  before.
- **A temperature is a point, an interval or of unknown kind.** The kind lives on the unit
  (`TemperatureKind` in `physure-core/src/units/rational.rs`): a point minus a point is an
  interval, a point and an interval never compare, and a hand-written `K` is unknown and
  compares with both. Read the
  [temperature-kind spec](docs/superpowers/specs/2026-11-20-temperature-kind-design.md) and the
  [interval-flag spec](docs/superpowers/specs/2026-11-20-interval-flag-design.md) (the catalog's
  `interval` flag, not the unit's name, makes an interval) before touching temperatures.
- **Reserved names cannot be bound by any program** (`physure-script/src/reserved.rs`):
  keywords, literals, the core functions and, while imported, a module's functions. The lists
  are the constants `KEYWORDS`, `STATEMENT_WORDS`, `LITERALS` and `CORE_FUNCTIONS` in that file;
  the [reserved-names spec](docs/superpowers/specs/2026-11-16-reserved-names-design.md) records
  the decisions behind them. The interpreter, `phs check`, the symbolic parser, the language server and the hosts
  all read it.

---

## Lessons learned

Each of these cost a release, a red CI run or a day. Agents have a few more in
[CLAUDE.md](CLAUDE.md).

**Pushing.** `python scripts/install_pre_push_hook.py` installs a pre-push hook that runs
`scripts/pre_push_clean_test.py` (every Python version in `TEST_PYTHON_VERSIONS` of `.env`;
pass `--quick` or set `PREPUSH_QUICK=1` to test only the current one): ruff, `cargo test -p physure -p physure-script -p
physure-cli -p physure-lsp`, a `maturin build --release` wheel, and pytest in a fresh virtual
environment. It took 15 to 25 minutes per push in the 0.5.0 cycle. Let it run; never
`--no-verify`. A push of only tags that point at commits already on a remote branch skips it
(`scripts/push_refs.py`). A branch created from `origin/main` tracks `origin/main`, so push it
with an explicit refspec: `git push origin <branch>:<branch>`.

**Portability.** CI runs Linux, Python 3.11 to 3.14, and the bindings on Linux, macOS and
Windows; these differences have bitten:

- `f64::powi` is not correctly rounded beyond 10^22, and the error differs by platform:
  `round(5e300, -301)` was `1e301` on Windows and `0.0` on Linux. Use `pow10` in
  `physure-core/src/quantity.rs`.
- A `slice` is not hashable before Python 3.12. Hash a tuple (`_slice_key` in
  `physure-python/physure/domain/measurement/uncertainty.py`).
- On Windows `std::process::exit` skips the C runtime's `atexit` handlers, where the LLVM
  coverage runtime writes its profile, so every `phs` run ending in an exit code recorded no
  coverage. End `phs` through `crate::exit` (`physure-cli/src/main.rs`).
- The repository stores LF; a Windows checkout with `core.autocrlf=true` has CRLF in the working
  tree. Keep each file's line endings when you edit it (no `sed -i` there).

**Testing a numeric change in Python.** Cover the **exact** and the **uncertain** path, the
**scalar** and the **array** path, **independent** and **correlated** errors, and compare with
an analytic value, never with the implementation's own output. Several silently wrong
uncertainties (`np.mean` of an uncertain array with an uncertainty of 0.0, an exact array plus
an uncertain scalar summed as independent errors) and a `RecursionError` (an uncertain or array
sum of a marked temperature, `1b4034f0`) passed tests that covered only exact scalars.

**SonarQube.** `make sonar` runs `scripts/run_sonar.py` against a local SonarQube server
(`http://localhost:9000`): Python coverage, one `cargo llvm-cov` for the four Rust crates, Java
coverage, then one analysis per project. SonarQube in WSL held about 3.7 GB of RAM and the
machine froze once during a full run: set `CARGO_BUILD_JOBS=2` and run benchmarks under
`timeout`.

**CI.**

- `bindings.yml` keeps its native libraries for one day (`retention-days: 1`). After a day,
  re-run the whole run, not only the failed job: the job would find no artifact.
- The hosted macOS arm64 runner is often unavailable: a job is cancelled before any step with
  "The job was not acquired by Runner of type hosted even after multiple attempts". It is not
  your change; re-run the failed jobs (`gh run rerun <run-id> --failed`).

---

## Commits and pull requests

- One logical change per commit. A refactor and a fix are two commits, even in one file.
- [Conventional commits](https://www.conventionalcommits.org/): `fix(phs): ...`,
  `feat(python): ...`, `docs: ...`. The scope is the component you touched.
- Write the subject as what the code now does, and the body as what was wrong before and why
  the new behaviour is right. The history is where the reasoning lives.
- Check `git diff --cached --name-only` before every commit. Sweeping an unrelated file in is
  the most common review comment here.
- PRs go to `main`. Keep them to one topic; a three-part feature is three PRs in sequence
  rather than one large one.

### CHANGELOG

`CHANGELOG.md` follows [Keep a Changelog](https://keepachangelog.com/en/1.0.0/). Add your
entry to `[Unreleased]` in the same PR, under Added / Changed / Fixed / Removed.

Entries are written from the real git history, never from memory:

```bash
git tag -l --sort=-v:refname | head -5
git log --oneline --reverse <last-tag>..HEAD
```

An entry says what changed and, when something was wrong, what it did instead — the reader
is deciding whether the release affects a result they have already published.

Releases and version bumps are the maintainer's call; please don't include them in a PR.

---

## Working on uncertainty

The area moves fastest and has the most invariants, so a few pointers.

On the Python side `Uncertainty` (`physure-python/physure/domain/measurement/uncertainty.py`)
is abstract, and `Uncertainty.from_standard` picks one of three models:

- `LineageModel` — an uncertain scalar. A thin wrapper over the core's `Lineage`
  (`physure._core.Lineage`): every merge is the core's, so Python, PHS and Rust agree on whether
  a quantity is independent of itself.
- `CovarianceModel` — correlated arrays: each array holds a slot in the global
  `CovarianceStore` (`vectorized_uncertainty.py`, over the core's store), and an array converted
  to another unit is the same slot read through a scale (`scaled_slot`). It also carries a
  Python lineage dictionary for the scalars that cannot reach the core (a JAX tracer or a torch
  tensor, only inside `physure.python_lineage()`).
- `VarianceModel` — a variance only, element by element: `propagation_mode("uncorrelated")`,
  and an uncertain one-element array made outside a store context.

In the Rust core the models are the `UncertaintyValue` variants (`Gaussian`, `Moments`,
`MonteCarlo`, `Unscented`, `Custom`), and scalar provenance lives in `uncertainty::lineage`:
each value records which measurements it came from and with what coefficient, so `x - x` and
`2 * x - x - x` have no uncertainty instead of `σ√2`, and `x + y - y` has exactly `x`'s.

That cancellation is not complete in Python today. A unary function (`-x`, `abs(x)`, `x ** n`,
`np.sqrt`, `np.exp`, ...), a reduction (`np.sum`, `np.mean`) and indexing or slicing an
uncertain array all start a **new** source: `-x + x` is `0 ± 0.0141` for `x = 0.2 ± 0.01 m`
where it is exactly 0, and `a[0] - a[0]` is not zero either. Binary arithmetic between
quantities, a plain factor and unit conversions keep the correlation. The measured cases and
the design to close it are in [docs/ROADMAP.md](docs/ROADMAP.md), section 3.

Two knobs, deliberately separate:

- `physure.propagation_mode("correlated" | "uncorrelated" | "monte_carlo" | "unscented")`, a
  context manager — how correlations are handled. A project sets the default with
  `[Settings] propagation_mode` in `physure.conf`.
- `physure.uncertainty_model("gaussian" | "moments")` — what shape the distribution has.

`physure_core::uncertainty::moments` carries asymmetric measurements as the first three
moments and converts to and from a quoted `(σ⁻, σ⁺)` pair. The core propagates them now (a
linear combination adds the moments through the lineage coefficients); it still refuses a
function outside its derivative table and a foreign model on the left of a moments operand
(`Gaussian + Moments`), which would drop the third moment. Neither surface builds one yet:
PHS refuses the literal `12.3 +/- (0.5, 0.4)` and `physure.uncertainty_model("moments")`
raises `NotImplementedError` when a quantity is built. If you are adding propagation there,
keep the refusals: falling back to a symmetric rule produces a plausible number with the
asymmetry averaged away, which is the failure the model exists to prevent.

## Generated code quality pilot

Run **Generated code quality pilot** on demand from Actions for the branch under review. The workflow has read-only repository access. It builds public packages from the checkout, runs the parser and lowering tests with the interpreter trap enabled, and captures each output twice. Source and runtime jobs independently download that capture and the corresponding package. JS and TS share a single npm tarball. Each job uploads the original diagnostics even when another target fails.

The [manifest](tests/codegen/manifest.toml) lists the fixtures, ordered callable inputs, profiles and runtime versions. The workflow expands it to five source jobs and twelve runtime jobs. Python consumers run on 3.11 through 3.14. Java clients compile with JDK 21 against the Java 8 API and run on Java 8, 11, 17, 21 and 25. See the [consumer guide](tests/codegen/consumers/README.md) for tool versions, package layouts and individual checks.

### Reproduce the workflow locally

Use a clean checkout with the history of the reviewed interpreter instrumentation, the [pinned capture tools](tests/codegen/tools.toml), and a fresh directory. The following commands use a Linux x64 shell. Windows x64 builds also work with the corresponding executable paths. Install the Rust wasm32-unknown-unknown target, rustfmt, Clippy, wasm-pack 0.15.0, maturin 1.14.1, Maven, JDK 21, Ruff 0.15.21 and Node 24.16.0. Cargo consumers run offline, so populate the dependency cache first.

```sh
root=target/quality
cargo fetch --locked
cargo build --locked -p physure-cli --bin phs
python scripts/codegen_ci.py capture --root "$root"
python scripts/codegen_ci.py matrix
for package in rust python java web
do
  python scripts/codegen_packages.py "$package" --root "$root"
done
python scripts/codegen_ci.py java-tools
npm ci --ignore-scripts --prefix tests/codegen/web
python scripts/codegen_ci.py check --root "$root" --job source-ts
python scripts/codegen_ci.py check --root "$root" --job runtime-ts-24.16.0
python scripts/codegen_ci.py aggregate --root "$root"
```

The example runs only the TS legs, so the aggregate must flag missing jobs. To reproduce the full run, repeat the check command once for each remaining job printed by `matrix`, using the indicated Python interpreter and passing the matching `--java-runtime /path/to/java` for Java. Keep JDK 21 on PATH for compilation. Use `--offline` for package builds with cached dependencies. The build and capture commands refuse to reuse output directories. Keep the original reports for diagnosis and use fresh directories for retries.

### Reading and promoting the contract

Inspect `contract.json` alongside the per-profile `report.json`, `check.log`, capture logs and package manifests. The contract compares the revision, compiler, policies, package and emitted bytes across jobs. It checks ordered callable observations, transcripts and the actual negative diagnostics. Syntax rejection counts only at parse time. An unsupported target, missing version, skipped job, duplicate result, failed control or changed digest prevents a pass. A failed generation leaves dependent checks unrun for that fixture. Never update accepted snapshots from CI. Review each proposed snapshot change alongside its PHS input and expected behavior.

Each job checks all four profiles. Default scripts, explicit static scripts and callables require matched interpreter controls on every target. The two negative scripts must fail in the target runtime. Only explicit legacy translation can accept their exact generation diagnostics. Count those as zero executions and report legacy compatibility separately from interpreter independence. After a clean full run and review of all five targets, enable change-triggered runs for the parser, emitters, CLI, bindings, package declarations, fixtures and policies, then require `codegen/contract` through repository settings. Keep the scientific release gate separate.
