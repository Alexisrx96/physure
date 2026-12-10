# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Commands

```bash
# Every Python command below runs from physure-python/ — the virtualenv and
# pyproject.toml live there, not at the repository root.
cd physure-python

# Install deps (including dev)
uv sync --all-extras --dev

# Build the Rust extension (required after any change under physure-core/src/,
# physure-script/src/ or physure-python/src/)
uv run maturin develop --release

# Run all tests
uv run pytest

# Run a single test
uv run pytest tests/path/to/test_file.py::test_name -xvs

# Lint / format
uv run ruff check .
uv run ruff format .

# Type check
uv run ty check

# Enable runtime beartype contracts (slow, for debugging)
PHYSURE_DEBUG=1 uv run pytest

# SonarQube scan (requires the repo-root .env with SONAR_TOKEN, see .env.example)
make sonar  # runs pytest coverage, Rust lcov, and pysonar analysis
```

`.env` holds `SONAR_TOKEN` and is gitignored. Copy `.env.example` to `.env` (both at the repository root) to configure.

`uv run pytest` does **not** run doctests: `addopts` in `physure-python/pyproject.toml` is
`-ra --benchmark-disable`, and CI does not run them either. Run them with
`uv run pytest --doctest-modules physure`; today 28 pass and one fails
(`physure/ext/symbolic_regression.py::SymbolicRegressor`, a `mappingproxy` in the expected repr).
Enabling them in the default run is an open item of `docs/ROADMAP.md`.

## Architecture

The repo is a 7-crate Cargo workspace. **`structure.md`** (repo root) is
the source of truth for the crate layout, module map, and how the crates
depend on each other — read it before navigating the codebase. Keep it
current: the `update-structure` skill audits/regenerates it, and a
`PostToolUse` hook on the workspace `Cargo.toml` warns when a crate is
missing from it.

Two invariants `structure.md` documents that are worth restating here
because they drive the code-quality policy below:

- **`physure-core` has zero FFI dependencies** — every language binding
  (`physure-python`, `physure-wasm`, `physure-java`, `physure-cli`,
  `physure-lsp`) wraps it, never re-implements physics/unit logic.
- **The PHS language (`physure-script`) has no fallback** — it's the one
  piece every other binding transitively depends on with no Python (or
  other) reimplementation to fall back to.

## Philosophy & Correctness

These are the project's non-negotiable invariants, learned the hard way. Violating one is a bug even if all tests pass.

- **Unit correctness is the product.** Never silently drop a dimension, a conversion factor, or an uncertainty. If an operation can't preserve them, raise — a wrong answer with confident units is worse than an exception.
- **The Rust core comes first.** If Rust provides an implementation, Python MUST delegate to it directly; if no 3rd-party dependencies are involved, Rust delegation is mandatory.
- **Zero runtime dependencies is policy.** `dependencies = []` in pyproject.toml stays empty. Anything new goes in an optional extra (`[numpy]`, `[torch]`, `[io]`, ...) with a lazy import. The Rust core is not an extra — it ships compiled inside every wheel.
- **First use must stay fast (~0.5s budget).** `import physure` and the first `Q_()` evaluation must not pull in torch, scipy, or build more than one `UnitSystem`. Check with `time python -m physure "500 N / 2 m^2 => kPa"` after touching import paths (see PR #18 for the history).
- **Unit aliases collide silently.** A later definition of a name replaces the earlier one in the core's registry with no warning at all (`UnitSystem.extend_core("[Units]\nfoo = 2.0, L, [gal]\n")` makes `gal` two metres, silently; only a redefined *dimension* logs a warning). This is how `gal` became galileo instead of gallon (PR #17). Before adding any unit or alias, grep the existing symbol across all `.conf` files — use the `add-unit` skill.
- **Global state must be resettable.** `CompoundUnit._cache`, `Dimension._cache`, and the global `CovarianceStore` are cleared by the `clean_state` autouse fixture. New global caches must be added to that fixture.
- **Doctests are meant to be tests.** They are not in the default `pytest` run yet (see Commands above), so a broken example is not caught for you: run `uv run pytest --doctest-modules physure` after touching a docstring example. Keep examples runnable or don't write them.
- **Never commit machine-specific config.** `.env`, `physure-core/.cargo/config.toml` with local rustflags, and `.claude/settings.local.json` broke or nearly broke CI before — they are gitignored; keep it that way.

### Code quality policy (enforced)

Nothing merges to main unless all of these hold. CI (`.github/workflows/tests.yml`) enforces 1 and 3 and the green tests of 2; coverage and the Sonar gate are checked locally with `make sonar`. `tests.yml` ignores pushes and PRs that touch only `docs/**` or markdown files in the repository root (`*.md` does not cross `/`; a crate's `README.md` still runs CI), so a PR that touches only those runs no CI at all (not even the docs build below).

1. **Ruff clean**: `uv run ruff check .` and `uv run ruff format --check .` pass (the "Python Quality Checks" step of the `build-and-test-rust` job).
2. **Tests green with coverage ≥ 80%** total. CI runs `cargo test -p physure -p physure-script -p physure-cli -p physure-lsp` and `uv run pytest` **without** `--cov`: `fail_under = 80` in pyproject.toml applies only to a run with `--cov`, which `make sonar` (`scripts/run_sonar.py`) does. New code should be born tested — if a module drops below the bar, add tests in the same PR, don't lower the bar.
3. **All four Python versions** (3.11–3.14) pass (the `test-python` matrix).
4. **SonarQube quality gate green** on new code, tiered by blast radius:
   - **`physure-core` and `physure-script`** (custom gate "Physure Core Strict"): new coverage ≥ 90%, new duplication ≤ 2%, zero new violations, security hotspots 100% reviewed. These are the no-fallback backbone — per the Philosophy section, "the Rust core comes first" and PHS ("only Rust implements it") has no Python fallback, so every other language binding (Python, WASM, CLI, LSP, Java) transitively depends on their correctness. A defect here has the widest blast radius in the repo, so it's held to a stricter bar.
   - **All other subprojects** (physure-python, physure-wasm, physure-cli, physure-lsp, physure-java) — baseline "Sonar way" gate: new coverage ≥ 80%, new duplication ≤ 3%, zero new violations, security hotspots 100% reviewed. These are thinner binding/delegation layers with lower intrinsic logic risk; physure-python also has the 80% total floor of #2 (`fail_under`, measured by `make sonar`, not by CI).
5. **ty is advisory, not gated** (598 pre-existing diagnostics as of 0.5.0). Don't add new errors to files you touch; burn down the backlog opportunistically.

### Lessons learned (agents)

The rules every contributor needs (pre-push hook, portability, how to test numeric changes, the
temperature and reserved-name invariants, CI quirks) are in
[CONTRIBUTING.md, "Lessons learned"](CONTRIBUTING.md#lessons-learned). On top of them, for an agent:

- **`git push` goes in the background, with a long timeout, never `--no-verify`.** The pre-push
  hook builds and tests for many minutes. Push a branch with an explicit refspec,
  `git push origin <branch>:<branch>`: a branch created from `origin/main` tracks `origin/main`.
- **Never put `&& git commit` after a pipe to `tail` (or `head`).** A pipeline's exit status is
  its last command's, so `pytest ... | tail -5 && git commit` commits even when a test fails.
- **Most repo files are CRLF.** Edit them with the Edit tool, or Python with `newline=""`; never
  `sed -i`. Check afterwards that the file has no LF-only line.
- **SonarQube is a local server** (`http://localhost:9000`, SonarQube in WSL docker). `.mcp.json`
  starts `sonarqube-api-mcp`, which reads `SONAR_HOST_URL` and `SONAR_TOKEN` from the environment
  (its project key is `physure`, the Python project). `scripts/run_sonar.py` (`make sonar`) only
  fills a variable from `.env` when it is unset, so a different `SONAR_TOKEN` already in the shell
  wins and the analysis is refused: override it from `.env` first. The server held about 3.7 GB of
  RAM and the machine froze once during a full run: use `CARGO_BUILD_JOBS=2`, wrap benchmarks and
  long commands in `timeout`.

### Docs link policy (before committing anything under `docs/`)

CI runs `cd physure-python && uv run mkdocs build --strict` (Python 3.12 job of `tests.yml`, so only when the change touches more than `docs/**` and `*.md`), which fails the build on any broken
link or missing nav target — this has broken CI twice already (Track B's `value.rs` link, fixed in
`db030e8`; Track D's `parser.rs` link and an uncommitted-but-referenced plan file, fixed in
`487c7ef`). Before committing a change under `docs/`:

1. **Never link to a source file with a relative path.** `mkdocs` resolves relative links against
   the docs tree, and a `../../../physure-script/src/foo.rs`-style path pointing outside it fails
   the strict build. Every source-file link in `docs/` uses the full
   `https://github.com/Alexisrx96/physure/blob/main/<path>#L<line>` form instead — match that
   convention for any new one.
2. **If a new `docs/*.md` file links to another `docs/*.md` file, `git add` both in the same
   commit.** A link to a file that exists locally but was never committed 404s in CI the moment
   someone else (or a fresh clone) builds the docs — it won't fail locally if the referenced file
   happens to already be sitting in your working tree.
3. **Run the build locally before pushing** if you touched more than a one-line edit to an
   existing, already-linked page: `cd physure-python && uv run mkdocs build --strict`. It takes
   well under a minute and catches both of the above before CI does.

### Changelog update policy (before every release)

Before tagging any release, `CHANGELOG.md` **must** be updated from the real git history. Never guess or assume which features belong to which release.

```bash
# 1. Find the last published tag
git tag -l --sort=-v:refname | head -5

# 2. List the real commits that will enter this release
git log --oneline --reverse <last-tag>..HEAD

# 3. Move the [Unreleased] section to the new version with the UTC date of the `v*` tag (the rule applies from 0.3.0; older headings carry the date of the cut)
#    (the day the release is tagged, not the day the section is written) and its tags
#    Example:  ## [0.5.0] - 2026-12-07
#              **Tags:** `v0.5.0`, `core-v0.5.0`

# 4. Create a fresh empty [Unreleased] section at the top
```

**Rules:**
- Every entry must correspond to a real commit between the previous tag and the current one.
- Do NOT attribute features to a release unless the commits prove they were included.
- Use commit messages as the source of truth for Added / Changed / Fixed / Removed.
- Follow [Keep a Changelog](https://keepachangelog.com/en/1.0.0/) format.
- The file lives at repository root: `CHANGELOG.md`.

