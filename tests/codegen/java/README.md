# Checking generated Java

Use JDK 21, the packaged Physure JAR and the tool versions in [tools.toml](tools.toml).
Download the two tool JARs from the listed URLs into `target/codegen-java-tools/`
with their original filenames. The driver checks SHA-256 before running either tool.
For the package build, use the JNI staging and Maven package steps in
[bindings.yml](../../../.github/workflows/bindings.yml).

Run from the Physure root with a fresh output directory. Set `PHYSURE_JAVA_JAR`
to the path of the packaged JAR and `PHYSURE_JAVA_TOOLS` to the tool directory.

```sh
cargo build --locked -p physure-cli --bin phs
python scripts/codegen_quality.py capture --phs target/debug/phs --target java --profile legacy-script --out target/java-baseline
python scripts/codegen_quality.py check --bundle target/java-baseline --stage source --java-jar "$PHYSURE_JAVA_JAR" --java-tools "$PHYSURE_JAVA_TOOLS"
python -m unittest discover -s scripts -p test_codegen_quality.py
```

On Windows, use `target/debug/phs.exe` and PowerShell's `$env:PHYSURE_JAVA_JAR`
and `$env:PHYSURE_JAVA_TOOLS` syntax. The environment variables enable the
packaged-library tests, including the deliberately redundant import.

Run the check even if capture exits nonzero. The legacy compiler currently rejects
the runtime assertion and mismatch cases during generation. The check still
inspects the emitted files without editing them. In `java-source.json`,
`source_status` describes those files and `status` also accounts for generation
failures. A generation or source failure gives a nonzero exit. Class files are
compiled in a temporary directory. Runtime behavior requires a separate run.
