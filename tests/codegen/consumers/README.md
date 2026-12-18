# Run a packaged target on demand

Use a trusted checkout, compiler and local build manifest. This runner executes generated programs and packages with the current user's permissions. The isolated install keeps checkout imports out of the test. It is not a security sandbox.

From the Physure root, use the versions in [tools.toml](../tools.toml) and a fresh bundle directory. Build the compiler and packages at the same Git revision. For example, to test Python callables, run

```sh
python scripts/codegen_quality.py capture --phs target/debug/phs --target python --profile callable --out target/quality/python-callable
python scripts/codegen_quality.py check --bundle target/quality/python-callable --stage runtime --artifacts target/packages/python.json
```

On Windows use `target/debug/phs.exe`. Use a separate bundle for each target and profile. For a printed program use `--profile default-script` to check the bare command or `--profile static-script` to check explicit `--static`. Both must emit the assertion and unit mismatch cases so the target reports the error. The `callable` profile also runs the ordered input variants. The driver generates each file twice to check determinism. The runtime check uses one unchanged output from that capture. Repeat capture after changes to fixtures, expectations, consumers or build identity.

| Target | Distribution | Configuration to hash | Runtime requirements |
| --- | --- | --- | --- |
| python | Wheel containing the native extension | physure-python/pyproject.toml | Python with pip, isolated local install |
| rust | Packaged physure .crate with Cargo.lock | physure-core/Cargo.toml | Cargo with dependencies cached for offline builds |
| java | JAR containing the platform JNI library | physure-java/pom.xml | JDK with javac --release 8 |
| js, ts | Packed npm .tgz with node, types and WASM files | physure-wasm/package.json | Node with native .mts support for TypeScript |

### Source checks for Rust and Java

Use the same profile and package manifest for both stages. For example, from the Physure root run

```sh
python scripts/codegen_quality.py capture --phs target/debug/phs --target rust --profile callable --out target/quality/rust-callable
python scripts/codegen_quality.py check --stage source --bundle target/quality/rust-callable --artifacts target/packages/rust.json
python scripts/codegen_quality.py check --stage runtime --bundle target/quality/rust-callable --artifacts target/packages/rust.json
```

For Java, substitute `java` for `rust` and add `--java-jar <packaged.jar> --java-tools <directory>` to the source check. Run the compiler and source checks on JDK 21. Select another JVM with `--java-runtime <path-to-java>` on the runtime check. Keep each matrix run in a separate bundle copy to retain its report. The client compiles against the Java 8 API and invokes the original public method.

The Rust client compiles generated modules by path using the unpacked .crate and an offline lock. The source check runs Cargo fmt, Clippy and a locked build. Separate failing controls require the unused_mut and unwrap_used diagnostics. Both targets compare submitted files with the reviewed script or callable snapshots. For the original velocity case the public Rust display_parts API and Java getters return unrounded magnitudes in metres. The expected values for those APIs are explicit in expected.toml.

### JavaScript and TypeScript on demand

Use Node 24.16.0. Install the locked quality tools with `npm ci --ignore-scripts --prefix tests/codegen/web`. Build the Node and bundler WASM packages at the compiler revision. Stage both as `pkg-node` and `pkg-bundler` beside the original `physure-wasm/package.json`, omitting the generated ignore files. Run `npm pack --ignore-scripts` in that staging directory. Verify the tarball contains the exported JS, declarations and WASM binaries. Use the same tarball in the two target-specific manifests.

```sh
python scripts/codegen_quality.py capture --phs target/debug/phs --target ts --profile callable --out target/quality/ts-callable
python scripts/codegen_quality.py check --stage source --bundle target/quality/ts-callable --artifacts target/packages/ts.json
python scripts/codegen_quality.py check --stage runtime --bundle target/quality/ts-callable --artifacts target/packages/ts.json
```

Substitute `js` for `ts` to test JavaScript separately. For each profile the source job checks syntax, formatting, lint and snapshots of the generated files. It requires the corresponding lint to reject a separate control using `var` or explicit `any`. TypeScript also checks the generated modules and consumer with strict NodeNext settings and requires exactly TS2345 at the string argument in `q.pow("2")`. Both stages unpack the verified package directly into an isolated `node_modules/physure`. Node executes the unchanged .mjs or .mts files. The consumers read public getters and recognize incompatible units through `Error.name === "UnitMismatchError"`. To include both package-backed source checks in the driver unit tests set `PHYSURE_NPM_PACKAGE` to the tarball path.

### Build manifest

Supply one JSON file per target, created by the trusted build. Paths may be absolute or relative to that file. Replace the placeholders with the actual build metadata and lowercase SHA-256 digests. The tool verifies bytes, configuration, revision and lock identity. Provenance of the declared recipe and toolchain depends on the build that supplies this file.

```json
{
  "distribution": {
    "file": "dist/physure-<version>-<tags>.whl",
    "sha256": "<wheel hash>",
    "build": {
      "target": "python",
      "revision": "<full Git commit>",
      "lock_sha256": "<workspace Cargo.lock hash>",
      "configuration_sha256": "<configuration hash from the table>",
      "toolchain": "<exact build tool and runtime versions>",
      "platform": "<OS and architecture>",
      "profile": "release"
    },
    "recipe": ["maturin", "build", "--offline", "--locked", "--release", "--manifest-path", "physure-python/Cargo.toml", "--interpreter", "python", "--features", "pyo3/extension-module"]
  }
}
```

### Proving interpreter independence

Use `python scripts/codegen_packages.py KIND --root target/quality` for each of `rust`, `java`, `web` and `python`. The builder records both recipes, the common build identity and the reviewed instrumentation diff. It needs Git history through `394a82d2` and `b8180909`. Keep these private test packages separate from release artifacts.

The driver runs the distribution first. For each build a separate process deliberately enters PHS. The public control must finish successfully. The guarded control must produce the statement-entry diagnostic and the expected exit code. The measurement process then runs the same generated artifact and inputs under that configuration. Any interpreter entry during measurement, missed control or changed observation fails independence.

| Binding | Guard and evidence |
| --- | --- |
| Python | The second wheel changes the native extension. The control calls the native evaluator and must exit 1. |
| Java | Only the JNI library changes inside the JAR. The guard exits 86 before a panic can unwind through JNI. |
| JavaScript and TypeScript | Both use the packed Node WASM module. The instrumented module is always armed because WASM has no process environment. The control must exit 1 and log the interpreter trap. |
| Rust | The published core crate has no interpreter dependency. Both test consumers use the same packaged crate and the same separately archived interpreter sources. The second build enables `physure-script/codegen-guard` on the test dependency. The collector checks the build commands for both binaries and requires distinct control hashes and a guarded exit of 86. |

Java and WASM may enter the interpreter during registry initialization. The control covers that path too. The driver checks both expression and statement entry in the feature-gated interpreter. Generation has its own contract test. The `legacy-script` profile explicitly requests `--legacy`, which executes PHS during generation. Only use it on trusted scripts. For the two fixtures with a `legacy_diagnostic` the driver requires exit 1, that exact diagnostic and no output on both attempts. These refusals count as zero executions. Legacy runtime reports remain blocked for independence even when the compatibility check passes.

### Reading runtime.json

* `distribution` and `instrumented` retain the build metadata, stage history, diagnostics and observations. A verified companion runs after the distribution. Missing or unverifiable companions block independence. A guard hit during measurement, a missed control or different behavior fails the check.
* Script cases compare exact display lines and operation outcomes. Rounded transcripts cannot establish raw numeric accuracy. Generic binding errors leave the category blocked. Rust scripts exit with 65 for a unit mismatch and 66 for a failed assertion. Panics fail the invocation. Rust callables return the actual error enum. The Java client inspects the original cause of InvocationTargetException and checks UnitMismatchException directly.
* Callable cases load the generated function once and use the variants in [manifest.toml](../manifest.toml). Each triple creates a fresh measurement. An integer reuses an earlier argument from the same call. The driver alone reads [expected.toml](../expected.toml). It compares unrounded values and standard uncertainties separately with `abs(actual - expected) <= max(1e-12, 1e-12 * abs(expected))`. Expected zero uncertainty must be exact. The Python energy case accepts the expanded SI spelling of joules and retains the original unit.
* A syntax rejection counts only at parse time. A failed compilation can never satisfy a runtime error expectation. Check the command exit code and the matching report for the current run. Exit 1 indicates failed or incomplete evidence.
