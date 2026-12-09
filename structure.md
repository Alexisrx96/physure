# physure — workspace architecture

Verified against the actual tree (last on 2026-12-07, release 0.5.0) — the real crates are `physure-core`,
`physure-script`, `physure-python`, `physure-cli`, `physure-lsp`,
`physure-java`, `physure-wasm`. `CLAUDE.md`'s architecture section points
here rather than duplicating this map — keep this file, not `CLAUDE.md`, as
the source of truth for crate layout. Two hard rules enforced by the Rust
manifests drive everything below:

- **`physure-core` has zero FFI dependencies** (`Cargo.toml`: *"MUST NOT
  depend on pyo3, wasm-bindgen, or jni ... single source of truth for all
  physics logic"*). Every language binding wraps it, never re-implements it.
- **`physure-python`'s Rust crate is PyO3-only** (*"This crate ONLY contains
  PyO3 bindings. No physics logic lives here. All math is delegated to
  physure-core."*). The compiled `.so` is literally named `physure._core`.

```mermaid
flowchart TD

subgraph group_workspace["Cargo workspace root — orchestrator"]
  node_workspace["Cargo.toml<br/>shared version/profile<br/>7 members"]
end

subgraph group_core["physure-core — pure Rust physics engine<br/>(crate physure_core, rlib, NO pyo3/wasm/jni deps)"]
  node_core{{"lib.rs · quantity.rs · error.rs · settings.rs<br/>Quantity core type, errors, process settings<br/>(loop ceilings, Monte Carlo samples, display rules);<br/>quantity.rs: pow10, a power of ten that is the same double on every platform;<br/>equation.rs is in the folder but not compiled (no mod declares it)<br/>[lib.rs]"}}
  node_units["units/<br/>RationalUnit with exact rational scales, UnitRegistry, .conf parsing<br/>(CORE_SETTING_KEYS: the [Settings] keys the core reads),<br/>thermochemistry editions in the registry,<br/>a catalog scoped to one run (scope.rs), unit text rules,<br/>rational.rs: TemperatureKind (point, interval, unknown) and the interval flag,<br/>exact.rs: exact scales, UnitRegistry::exact_conversion, angle_mode.rs<br/>[units/mod.rs]"]
  node_math["math/<br/>dual numbers, Hessian propagation,<br/>interval arithmetic, sparse kernels<br/>[math/mod.rs]"]
  node_covariance[("covariance/<br/>CovarianceStore, PruningConfig<br/>[covariance/store.rs]")]
  node_uncertainty["uncertainty/<br/>gaussian, unscented, monte-carlo (seed setting,<br/>units of evaluation, per-thread streams),<br/>moments, lineage, dof, expanded, sources, mode<br/>[uncertainty/mod.rs]"]
  node_serialization["serialization.rs + covariance/arrow.rs<br/>Arrow interchange<br/>[serialization.rs]"]
  node_linalgplot["linalg.rs · plotting.rs<br/>matrix helpers, plot data prep<br/>(plotting.rs embeds vendor/three.min.js, OrbitControls.min.js)"]
  node_chemistry["chemistry/<br/>elements (atomic weights read from the catalog: frozen CIAAW 2024 editions), formula parser, Species + molar mass,<br/>exact-rational reaction balancing, arrhenius / clausius_clapeyron / gibbs,<br/>thermo.rs: standard enthalpies and entropies read from the catalog<br/>[chemistry/mod.rs]"]
  node_frozen["frozen/<br/>data layer of a sealed frozen configuration: SHA-256 (no dependency), canonical form,<br/>strict file model, hash-chained history, seal and verifier, entry listing and semantic diff (pure: no clock, env or I/O),<br/>engine.rs: the engine identity (from build.rs + build_support/commit.rs) and its four pinning policies,<br/>active.rs: which frozen file is in force (resolution, per-process cache, activation, ensure_valid),<br/>load.rs: sealed loading (verify, engine check, strict replay), ops.rs + ops/draft.rs: freeze / update / seal as a draft,<br/>a probe and one reseal, and the atomic writer, witness.rs: the [Witness] values and their bit-for-bit comparison,<br/>battery/: the 63 built-in witness cases (units, uncertainty, chemistry, display: printed text),<br/>report.rs: what phs conf reports, as data (inspect, compare, history_rows, overrides_contribution), origin.rs: the source of each entry<br/>[frozen/mod.rs]"]
end

subgraph group_script["physure-script — PhysureScript (PHS) language engine<br/>depends on physure-core"]
  node_phs_engine{{"phs.pest · parser/ · ast.rs ·<br/>resolver.rs · interpreter/<br/>PhsParser/PhsInterpreter/eval_phs;<br/>a module runs once, in its own scope (value.rs ModuleScope);<br/>globals.rs: one resolution order for a bare name (pi, the catalog constants),<br/>reserved.rs: the names no program can bind<br/>[interpreter/mod.rs]"}}
  node_codegen["codegen/<br/>transpile to python.rs, java.rs, rust.rs, js.rs (JS and TS),<br/>md.rs and proto.rs (what phs export writes next to a function)<br/>[codegen/mod.rs]"]
  node_symbolic_cas["symbolic/<br/>CAS: diff, integrate, solve,<br/>series, ode, factor, sym_matrix<br/>[symbolic/mod.rs]"]
  node_plugin["plugin.rs · builtins/ · value.rs<br/>native plugin ABI, PhsValue,<br/>builtins/inline.rs: user functions inlined into calc texts,<br/>builtins/dimensions.rs: the one-dimension check of max, min, vector, linspace, round,<br/>builtins/limit.rs: limit, split by kind of point and by sampling step<br/>[plugin.rs]"]
  node_script_host["module.rs · pipeline.rs · inspect.rs ·<br/>debug.rs · decorators.rs · exporter.rs<br/>PhsModule (functions of a script, invoke), PhsPipeline,<br/>introspection, debugger hooks, decorators,<br/>JSON/CSV/Python-dict text of values (exporter.rs)<br/>[module.rs]"]
  node_phs_check["check.rs · limits.rs · report.rs<br/>static dimension check, sandbox limits and<br/>structured JSON report (sandboxed evaluation,<br/>canonical_witness: the phs-witness-1 result)<br/>[check.rs]"]
end

subgraph group_pyo3["physure-python Rust crate — PyO3 thin wrapper<br/>(cdylib -> compiled as physure._core)"]
  node_pyo3["src/lib.rs<br/>ONLY bindings, zero physics logic<br/>[lib.rs]"]
end

subgraph group_python["physure-python/physure/ — Python public API package<br/>(requires the native physure._core extension)"]
  node_python_entry["__init__.py · __main__.py · cli.py<br/>public surface, sync-types/repl subcommands<br/>[__init__.py]"]
  node_repl["repl.py<br/>PHS REPL (python -m physure) —<br/>evaluates PHS through the native engine<br/>[repl.py]"]
  node_app["application/<br/>Q_ factory, ContextVar, .conf merge into a UnitSystem,<br/>fit/solver services<br/>[application/factories.py]"]
  node_measurement["domain/measurement/<br/>Quantity, UnitSystem (owns a core registry),<br/>CompoundUnit/Dimension over RationalUnit,<br/>conversion plans, unit-string reading (unit_text.py),<br/>uncertainty models: LineageModel (the core's Lineage),<br/>CovarianceModel (a slot, or a scaled slot, of the covariance store), VarianceModel<br/>[domain/measurement/quantity.py]"]
  node_symbolic_py["domain/symbolic/<br/>sympy-backed SymbolicQuantity/graph<br/>[domain/symbolic/graph.py]"]
  node_core_infra["core/<br/>BackendManager dispatcher, BackendOps<br/>protocol, units registry (catalog + plugins), formatting<br/>[core/dispatcher.py]"]
  node_backends["backends/<br/>numpy/torch/jax/python/core backends<br/>[backends/core_backend.py]"]
  node_jit["_jit/tracer.py<br/>TracerQuantity DAG, validates dims<br/>via RationalUnit, zero runtime overhead<br/>[_jit/tracer.py]"]
  node_infra_conf["infrastructure/config/systems/<br/>international.conf, imperial.conf,<br/>currency.conf (read by enable_currency)<br/>(base catalog: physure-core's physure.conf,<br/>embedded in _core)<br/>[infrastructure/config/systems/international.conf]"]
  node_ext["ext/<br/>chemistry, pandas/numba support,<br/>phs_loader, currency (lazy-imported)<br/>[ext/phs_loader.py]"]
  node_nn["nn/<br/>unit-aware layers/loss wrapping torch.nn<br/>[nn/layers.py]"]
  node_units_pkg["units/<br/>the catalog's units as attributes, looked up in the core's registry<br/>[units/__init__.py]"]
end

subgraph group_cli["physure-cli — standalone `phs` binary<br/>depends directly on physure-script and physure-core (no Python)"]
  node_phs_cli{{"main.rs · step.rs · protocol.rs · config.rs · debug.rs ·<br/>export.rs · package.rs · server.rs · upgrade.rs · conf.rs · conf_witness.rs<br/>phs script.phs / phs --repl / debug / export / pack / serve / conf<br/>[main.rs]"}}
  node_cli_render["tui.rs · web.rs · html.rs · latex.rs ·<br/>katex_assets.rs · rich.rs · scaffold.rs<br/>notebook-style rendering + project scaffolding<br/>[tui.rs]"]
  node_cli_agents["check.rs · eval.rs · mcp.rs<br/>phs check / eval / unit / mcp: JSON for agents,<br/>evaluation in the sandbox, MCP server on stdio<br/>[eval.rs]"]
end

subgraph group_lsp["physure-lsp — PHS language server<br/>(tower-lsp), depends on physure-script and physure-core"]
  node_lsp["main.rs · dimensions.rs · incremental.rs · i18n.rs<br/>completion, syntax and dimension diagnostics, doc sync<br/>[main.rs]"]
end

subgraph group_java["physure-java — JNI bridge<br/>depends on physure-core and physure-script"]
  node_jni_rust["src/lib.rs<br/>JNI glue<br/>[lib.rs]"]
  node_java_api["java/com/physure/*.java<br/>NativeEngine, Quantity, PhyEquation,<br/>QuantityMatrix/Vector, UnitRegistry<br/>[NativeEngine.java]"]
end

subgraph group_wasm["physure-wasm — wasm-bindgen bridge<br/>(cdylib, depends on physure-core + physure-script,<br/>published to npm as `physure`)"]
  node_wasm["lib.rs · quantity.rs · registry.rs ·<br/>phy_function.rs · error.rs<br/>Quantity/UnitRegistry/PhyFunction JS/TS bindings<br/>[lib.rs]"]
end

node_workspace -->|"builds"| node_core
node_workspace -->|"builds"| node_phs_engine
node_workspace -->|"builds"| node_pyo3
node_workspace -->|"builds"| node_phs_cli
node_workspace -->|"builds"| node_lsp
node_workspace -->|"builds"| node_jni_rust
node_workspace -->|"builds"| node_wasm

node_core -->|"implements"| node_units
node_core -->|"uses"| node_math
node_core -->|"propagates through"| node_uncertainty
node_uncertainty -->|"tracks correlations in"| node_covariance
node_covariance -->|"(de)serializes via"| node_serialization
node_core -->|"exposes"| node_linalgplot
node_core -->|"implements"| node_chemistry
node_core -->|"seals configuration with"| node_frozen

node_phs_engine -->|"workspace dep: shares physics types"| node_core
node_phs_engine -->|"transpiles to targets"| node_codegen
node_phs_engine -->|"computes with"| node_symbolic_cas
node_phs_engine -->|"loads native plugins via"| node_plugin
node_script_host -->|"introspects and drives"| node_phs_engine
node_phs_check -->|"checks and runs programs of"| node_phs_engine
node_phs_check -->|"unit facts and exact dimensions from"| node_core

node_pyo3 -->|"delegates ALL physics math to"| node_core
node_pyo3 -->|"delegates PHS parsing/eval to"| node_phs_engine
node_pyo3 -.->|"compiled artifact imported as physure._core"| node_python_entry

node_python_entry -->|"initializes"| node_app
node_app -->|"parses .conf into UnitSystem"| node_infra_conf
node_app -->|"constructs"| node_measurement
node_measurement -->|"dispatches array/tensor ops"| node_core_infra
node_core_infra -->|"lazily loads"| node_backends
node_measurement -.->|"correlated mode backed by native"| node_pyo3
node_measurement -->|"asks the registry: parse, dimension, conversion plan, kind, alias"| node_pyo3
node_jit -.->|"validates dimensions via native"| node_pyo3
node_repl -->|"evaluates PHS via"| node_pyo3
node_ext -.->|"optional lazy import"| node_measurement
node_ext -.->|"optional lazy import"| node_backends
node_ext -->|"executes .phs scripts via native"| node_pyo3
node_nn -->|"wraps"| node_backends
node_symbolic_py -.->|"optional sympy dependency"| node_measurement
node_units_pkg -->|"forwards to"| node_core_infra
node_core_infra -.->|"which names are units: knows / resolvable_names"| node_pyo3

node_phs_cli -->|"depends on"| node_phs_engine
node_phs_cli -->|"uses registry, quantities and GUM rounding from"| node_core
node_cli_render -->|"renders output for"| node_phs_cli
node_cli_agents -->|"checks and evaluates (sandboxed) through"| node_phs_check
node_cli_agents -->|"unit lookups and conversions from"| node_core
node_lsp -->|"depends on"| node_phs_engine
node_lsp -->|"builds the unit registry via"| node_core
node_lsp -->|"dimension diagnostics from"| node_phs_check
node_jni_rust -->|"delegates to"| node_core
node_jni_rust -->|"embeds PHS interpreter from"| node_phs_engine
node_java_api -->|"calls via JNI"| node_jni_rust

node_wasm -->|"delegates physics math to"| node_core
node_wasm -->|"embeds PHS interpreter from"| node_phs_engine

click node_workspace "https://github.com/Alexisrx96/physure/blob/main/Cargo.toml"
click node_core "https://github.com/Alexisrx96/physure/blob/main/physure-core/src/lib.rs"
click node_units "https://github.com/Alexisrx96/physure/blob/main/physure-core/src/units/mod.rs"
click node_math "https://github.com/Alexisrx96/physure/blob/main/physure-core/src/math/mod.rs"
click node_covariance "https://github.com/Alexisrx96/physure/blob/main/physure-core/src/covariance/store.rs"
click node_uncertainty "https://github.com/Alexisrx96/physure/blob/main/physure-core/src/uncertainty/mod.rs"
click node_serialization "https://github.com/Alexisrx96/physure/blob/main/physure-core/src/serialization.rs"
click node_linalgplot "https://github.com/Alexisrx96/physure/blob/main/physure-core/src/linalg.rs"
click node_chemistry "https://github.com/Alexisrx96/physure/blob/main/physure-core/src/chemistry/mod.rs"
click node_frozen "https://github.com/Alexisrx96/physure/blob/main/physure-core/src/frozen/mod.rs"
click node_phs_engine "https://github.com/Alexisrx96/physure/blob/main/physure-script/src/interpreter/mod.rs"
click node_codegen "https://github.com/Alexisrx96/physure/blob/main/physure-script/src/codegen/mod.rs"
click node_symbolic_cas "https://github.com/Alexisrx96/physure/blob/main/physure-script/src/symbolic/mod.rs"
click node_plugin "https://github.com/Alexisrx96/physure/blob/main/physure-script/src/plugin.rs"
click node_phs_check "https://github.com/Alexisrx96/physure/blob/main/physure-script/src/check.rs"
click node_script_host "https://github.com/Alexisrx96/physure/blob/main/physure-script/src/module.rs"
click node_pyo3 "https://github.com/Alexisrx96/physure/blob/main/physure-python/src/lib.rs"
click node_python_entry "https://github.com/Alexisrx96/physure/blob/main/physure-python/physure/__init__.py"
click node_repl "https://github.com/Alexisrx96/physure/blob/main/physure-python/physure/repl.py"
click node_app "https://github.com/Alexisrx96/physure/blob/main/physure-python/physure/application/factories.py"
click node_measurement "https://github.com/Alexisrx96/physure/blob/main/physure-python/physure/domain/measurement/quantity.py"
click node_symbolic_py "https://github.com/Alexisrx96/physure/blob/main/physure-python/physure/domain/symbolic/graph.py"
click node_core_infra "https://github.com/Alexisrx96/physure/blob/main/physure-python/physure/core/dispatcher.py"
click node_backends "https://github.com/Alexisrx96/physure/blob/main/physure-python/physure/backends/core_backend.py"
click node_jit "https://github.com/Alexisrx96/physure/blob/main/physure-python/physure/_jit/tracer.py"
click node_infra_conf "https://github.com/Alexisrx96/physure/blob/main/physure-python/physure/infrastructure/config/systems/international.conf"
click node_ext "https://github.com/Alexisrx96/physure/blob/main/physure-python/physure/ext/phs_loader.py"
click node_nn "https://github.com/Alexisrx96/physure/blob/main/physure-python/physure/nn/layers.py"
click node_units_pkg "https://github.com/Alexisrx96/physure/blob/main/physure-python/physure/units/__init__.py"
click node_phs_cli "https://github.com/Alexisrx96/physure/blob/main/physure-cli/src/main.rs"
click node_cli_render "https://github.com/Alexisrx96/physure/blob/main/physure-cli/src/tui.rs"
click node_cli_agents "https://github.com/Alexisrx96/physure/blob/main/physure-cli/src/eval.rs"
click node_lsp "https://github.com/Alexisrx96/physure/blob/main/physure-lsp/src/main.rs"
click node_jni_rust "https://github.com/Alexisrx96/physure/blob/main/physure-java/src/lib.rs"
click node_java_api "https://github.com/Alexisrx96/physure/blob/main/physure-java/src/main/java/com/physure/NativeEngine.java"
click node_wasm "https://github.com/Alexisrx96/physure/blob/main/physure-wasm/src/lib.rs"

classDef toneNeutral fill:#f8fafc,stroke:#334155,stroke-width:1.5px,color:#0f172a
classDef toneBlue fill:#dbeafe,stroke:#2563eb,stroke-width:1.5px,color:#172554
classDef toneMint fill:#dcfce7,stroke:#16a34a,stroke-width:1.5px,color:#14532d
classDef toneIndigo fill:#e0e7ff,stroke:#4f46e5,stroke-width:1.5px,color:#312e81
classDef toneAmber fill:#fef3c7,stroke:#d97706,stroke-width:1.5px,color:#78350f
classDef toneTeal fill:#ccfbf1,stroke:#0f766e,stroke-width:1.5px,color:#134e4a
classDef toneRose fill:#ffe4e6,stroke:#e11d48,stroke-width:1.5px,color:#881337
classDef tonePurple fill:#f3e8ff,stroke:#9333ea,stroke-width:1.5px,color:#581c87
classDef toneCyan fill:#cffafe,stroke:#0891b2,stroke-width:1.5px,color:#164e63

class node_core,node_units,node_math,node_covariance,node_uncertainty,node_serialization,node_linalgplot toneBlue
class node_phs_engine,node_codegen,node_symbolic_cas,node_plugin,node_script_host,node_phs_check toneMint
class node_pyo3 toneIndigo
class node_python_entry,node_repl,node_app,node_measurement,node_symbolic_py,node_core_infra,node_backends,node_jit,node_infra_conf,node_ext,node_nn,node_units_pkg toneAmber
class node_phs_cli,node_cli_render,node_cli_agents toneTeal
class node_lsp toneRose
class node_jni_rust,node_java_api tonePurple
class node_wasm toneCyan
class node_workspace toneNeutral
```

## Layer responsibilities

| Group | Purpose | Key rule |
|---|---|---|
| **physure-core** | Single source of truth for all physics: dimensional analysis (`units/`), numeric primitives — dual numbers, interval arithmetic, sparse Jacobians (`math/`), sparse covariance tracking (`covariance/`), and the propagation models — Gaussian, unscented, Monte Carlo, drawn from the `[Settings] monte_carlo_seed` stream of a unit of evaluation (`uncertainty/monte_carlo.rs`: `MonteCarloSeed`, `EvaluationStream`, `with_evaluation_seed`) (`uncertainty/`), process settings that a frozen file sets — the loop ceilings, `monte_carlo_samples`, `asymmetric_shape` (`uncertainty/shapes.rs`), `default_dof` (`uncertainty/dof.rs`) and the display rules `DisplayRules` (`settings.rs`, read by `quantity.rs`'s printing) — each with a thread-local `scoped_*` guard, and chemistry — formulas, molar masses, exact reaction balancing, kinetics and thermodynamics on `Quantity`, and the standard enthalpies and entropies of formation read from the catalog's `[Thermochemistry:<edition>]` tables (`chemistry/thermo.rs` over `UnitRegistry::thermochemistry_of`) (`chemistry/`; no binding uses it yet), and the data layer of a frozen configuration — SHA-256 without a dependency, the canonical form of a conf source, a strict file model, a hash-chained history, a seal and a verifier (`frozen/`: `sha256`, `canonical`, `model`, `seal`, `time`, which read no clock, environment or file, and `engine`, the identity of the running engine — version, commit, profile, target, features, compiler, build flags — the four pinning policies `binary`/`build`/`release`/`record`, the strict `[Engine]` block, the `[Environment]` record and hashing a file; `active`, which frozen file is in force (an explicit path set by the host, `PHYSURE_CONF`, discovery upwards, `PHYSURE_REQUIRE_FROZEN`), its per-process cache, activation of its settings and `ensure_valid`; `load`, sealed loading that replays only the file's sources, strictly, into an empty `UnitRegistry`; and `ops`, the `freeze`, `update` and `seal` operations and `write_atomic`, each two steps since Phase 3 (`ops/draft.rs`: `prepare_*` reads the file once into a draft, whose probe a host evaluates witnesses under, and `finish` seals once); `witness`, the `[Witness]` value formats, `compare` and the ulp distance; `battery/` (`mod`, `units`, `uncertainty`, `chemistry`, `display`), the built-in witness battery (63 cases; `display` records printed text) and `run_cases`; `report`, what the `phs conf` commands report as plain data — `inspect`, `compare`, `history_rows`, `overrides_contribution`, `unfrozen_entries` — and `origin`, the source of each catalog entry and the `section.key` names they are shown under). `units/conf.rs` consults `frozen::active()` in `build_registry_from_conf`, `with_conf_registry` and `build_registry_with`, so a frozen configuration in force replaces the catalog for every consumer and a problem with it fails closed; it also caches the unfrozen catalog merged with the working directory's `physure.conf`. `units/conf.rs` lists the `[Settings]` keys the core reads in `CORE_SETTING_KEYS` and the accepted-and-ignored ones in `CORE_UNUSED_SETTINGS`; `docs/conf_coverage.md`, the table of what a frozen file covers, is held to the shipped catalog, those keys and the battery by `tests/conf_coverage.rs`. The crate has a `build.rs` that always emits those build facts under internal `PHYSURE_ENGINE_*` names, with the rule that decides the commit in `build_support/commit.rs` (also compiled into the library through `#[path]`, so both use one rule); the commit itself is the builder's claim, read from the `PHYSURE_BUILD_COMMIT` environment variable (nothing asks git). | No FFI deps of any kind — every binding wraps this, never duplicates it. A unit carries a temperature kind (`TemperatureKind` in `units/rational.rs`: point, interval or unknown; the catalog's `interval` flag marks an interval unit), and `UnitRegistry::exact_conversion` gives a conversion as exact rationals (Python's `==` and `hash` read it). |
| **physure-script** | The PhysureScript (PHS) DSL: pest grammar (`phs.pest`) → `parser/` → resolver → tree-walking interpreter, a small CAS (`symbolic/`, tokenised by `lexer.rs`, which the language parser does not use) for diff/integrate/solve, and transpilers to Python/Java/Rust/JavaScript/TypeScript (`codegen/`). A static dimension checker (`check.rs`), a sandboxed interpreter with limits on depth, stack, time and output (`limits.rs`), and the structured JSON report an agent reads (`report.rs`, with `canonical_witness`, the versioned `phs-witness-1` result a frozen file hashes for a user witness, and `evaluate_with_ceilings`) sit on top of it. A `use`d module runs once per interpreter, whole, in an environment of its own; an imported function carries it (`ModuleScope` in `value.rs`). `builtins/inline.rs` writes a user function's body, with its arguments, into the text a calc builtin reads; `builtins/dimensions.rs` is the one place the interpreter decides whether two values have one dimension (`max`, `min`, `vector`, `linspace`, `round`, and every vector it builds). `globals.rs` resolves a bare name (`pi`, the catalog constants) in one order for the interpreter, `integral`, `limit` and the checker, and `reserved.rs` is the table of names no program, host or plugin can bind (spec `docs/superpowers/specs/2026-11-16-reserved-names-design.md`). `module.rs` (`PhsModule`, which `phs pack` and `phs serve` use) and `pipeline.rs` (`PhsPipeline`) let a host call the functions a script defines; `inspect.rs` is introspection, `debug.rs` the hook the CLI debugger implements, `decorators.rs` the decorators the interpreter understands, and `exporter.rs` writes values as JSON, CSV or a Python dict. A `PhsInterpreter` is one unit of evaluation of the Monte Carlo seed, and a loop in `monte_carlo` mode stays on its thread. Shares physics types with `physure-core`. | This is the *only* implementation of PHS — nothing reimplements it in Python. |
| **physure-python (Rust)** | PyO3 binding crate only. Compiles to `physure._core`. | Zero physics logic — pure glue over `physure-core` + `physure-script`. |
| **physure-python (Python)** | The public library: `application/` (composition root: `Q_`, active-`UnitSystem` context, `.conf` merge and system construction), `domain/measurement` (`Quantity` over NumPy/Torch/JAX numbers; `UnitSystem`, which owns a core `UnitRegistry` built from the merged conf text; `CompoundUnit` and `Dimension`, flyweights over the extension's `RationalUnit` with exact powers; `Uncertainty` with its models `LineageModel`, over the core's `Lineage`, `CovarianceModel`, whose arrays hold a slot of the covariance store or, once converted, a scaled slot (`scaled_slot`: the source's slot times the conversion's slope), and `VarianceModel`), `core/` (backend dispatch, protocols, the registry behind `physure.units`: the catalog's names plus plugins), `backends/` (NumPy/Torch/JAX/pure-Python), `_jit/` (compile-time unit checking via native `RationalUnit`), `ext/` (optional chemistry/pandas/numba and currency, lazily imported; `enable_currency()` reads the shipped `infrastructure/config/systems/currency.conf` fail-closed), `nn/` (unit-aware `torch.nn` wrappers). | The native extension is mandatory (`physure/__init__.py` raises `ImportError` without it). Python keeps no unit algebra of its own: parsing, dimensions, conversion plans, kind, linearity, aliases, simplification and which names are units are asked of the core (`UnitSystem.core_registry`, `physure._core.UnitRegistry`), and the algebra of units and dimensions is `RationalUnit`'s. What stays in Python is what needs the numbers of a `Quantity` (applying a conversion plan with the operations of its backend, `conversion_plan.py`), presentation (names of dimensions, how a unit is shown) and writing a unit registered by hand as the conf line the core reads (`definitions_text.py`). The folder names `application/`, `domain/` and `core/` are historical: they import each other in both directions. |
| **physure-cli** | Standalone `phs` binary — a notebook-like runner with TUI, HTML/LaTeX/KaTeX rendering, and a local web server for PHS scripts. Also the agent surface: `phs check`, `phs eval` (sandboxed, one JSON document), `phs unit` and `phs mcp` (an MCP server on stdio whose `evaluate` and `check` run in a child process). `phs conf` (`conf.rs`) inspects, freezes, verifies, compares and re-seals the frozen configuration over `physure_core::frozen`, with `conf_witness.rs` for the witnesses (user scripts and their names, the sandboxed runner with fixed ceilings, a timeout and panic capture, evaluation under a probe or a given file); it is dispatched before any other argument handling and exempt from the pre-command check of the configuration in force. Talks to `physure-script` (and `physure-core` for the unit registry and GUM rounding) directly; no Python involved. | Independent distribution target — ships without the Python package. |
| **physure-lsp** | `tower-lsp` server giving editors completion and diagnostics for `.phs` files, syntax errors and, from the static checker, dimension errors. | Thin — delegates all language understanding to `physure-script`. |
| **physure-java** | JNI bridge exposing `physure-core` types (`Quantity`, `UnitRegistry`, ...) to the JVM, and evaluates PHS through `physure-script`. | Mirrors the PyO3 crate's role: bindings only, no physics logic. `src/test` holds it to `tests/golden/unit_dimension_scale.tsv` (the file `physure-core/tests/binding_contract_golden.rs` and the WASM tests read too), run by `bindings.yml`. |
| **physure-wasm** | `wasm-bindgen` crate exposing `Quantity`, `UnitRegistry`, and `PhyFunction` (PHS-defined functions) to JS/TS. Compiles to a `cdylib` and publishes to npm as the `physure` package. | Bindings only — delegates physics math to `physure-core` and embeds a `physure-script` `PhsInterpreter` for `PhyFunction` bodies. `tests/binding_contract.rs` holds it to the same golden file as the Java binding (`wasm-pack test --node`, run by `bindings.yml`). |

## Python import layers

Inside `physure-python/physure/`, imports follow a layer contract that a test enforces: `physure-python/tests/core/test_import_layers.py` reads the layer map in `physure-python/tests/core/import_layers.toml`. Layers are assigned per module, not per package: `application/context.py`, for example, is `kernel` (state every layer needs) although it lives in `application/`.

| # | Layer | What lives here |
|---|---|---|
| 1 | `kernel` | backend interfaces, the dispatcher, the registry, exceptions, the active-system context |
| 2 | `backends` | NumPy/Torch/JAX adapters and the tracer |
| 3 | `model` | `Quantity`, units, dimensions, uncertainty |
| 4 | `services` | factories, fit and solve services, I/O, symbolic helpers |
| 5 | `extensions` | `ext/`, `nn/`, `plotting`, pandas |
| 6 | `facade` | the public API (`physure/__init__.py`), the CLI and the REPL |

A module may import from its own layer or a lower one. A deferred import (inside a function) may also reach `extensions`, which is how `Quantity.plot()` uses matplotlib only when it is called. Imports under `if TYPE_CHECKING:` are not checked. Nothing inside the package imports the facade: import the module that defines the name. A few imports break the rule today and are recorded as exceptions in the TOML file, each with a `cause` that says who removes it (`default-system`, `quantity-factory`; `release` is kept on purpose, because `__version__` stays in `physure/__init__.py` for the release workflows). The test fails if a record no longer matches the code, so the list only shrinks. The design is in `docs/superpowers/specs/2026-10-27-a2-layering-contract-design.md`.

**Note:** if this file and `CLAUDE.md`'s architecture section ever disagree, this file wins — `CLAUDE.md` only summarizes and links here. A `PostToolUse` hook on root `Cargo.toml` edits (see `.claude/settings.json`) warns when a workspace member isn't mentioned here yet; run the `update-structure` skill to reconcile.
