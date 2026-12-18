"""Capture unmodified transpiler output twice, then verify its provenance.

From the repository root, using a fresh output directory per invocation:
  python scripts/codegen_quality.py capture --phs target/debug/phs \
      --target python --profile default-script --out target/quality/python
  python scripts/codegen_quality.py check --bundle target/quality/python --stage source

Rust, JS and TS source checks require --artifacts PATH to the package manifest.
For JS and TS run npm ci --ignore-scripts in tests/codegen/web first.
Python source checks require Ruff 0.15.21 on PATH or --ruff PATH.
Java source checks also require --java-jar and --java-tools (see tests/codegen/java).
Runtime checks require --artifacts PATH to the reviewed package manifest.
See tests/codegen/consumers/README.md for the build and evidence contract.
"""

import argparse
import difflib
import hashlib
import json
import os
import platform
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import time
import zipfile
from dataclasses import dataclass
from decimal import Decimal, DecimalException, localcontext
from pathlib import Path

import tomllib

ROOT = Path(__file__).resolve().parents[1]
POLICY = ROOT / "tests" / "codegen"
WEB = POLICY / "web"
MANIFEST = POLICY / "manifest.toml"
TOOLS = POLICY / "tools.toml"
EXTENSIONS = {"python": "py", "rust": "rs", "java": "java", "js": "mjs", "ts": "mts"}
PROFILES = ("default-script", "static-script", "callable", "legacy-script")
SUCCESS = {"captured", "expected-rejection"}


@dataclass(frozen=True)
class Case:
    id: str
    source: str
    stem: str
    parameters: list[str]
    variants: list[list]
    stage: str
    outcome: str
    legacy_diagnostic: str | None = None

    def expected_stage(self, profile: str) -> str:
        if profile == "legacy-script" and self.legacy_diagnostic:
            return "generate"
        return self.stage

    def accepts_rejection(self, profile: str, error: str) -> bool:
        if self.expected_stage(profile) == "generate":
            return error == self.legacy_diagnostic
        return (
            self.stage == "parse"
            and self.outcome == "syntax"
            and syntax_diagnostic(error)
        )


def cases() -> list[Case]:
    data = tomllib.loads(MANIFEST.read_text(encoding="utf-8"))
    if set(data["targets"]) != set(EXTENSIONS) or set(data["profiles"]) != set(
        PROFILES
    ):
        raise ValueError("manifest target or profile set differs from driver")
    rows = [Case(**row) for row in data["case"]]
    if not rows or len({row.id for row in rows}) != len(rows):
        raise ValueError("empty or duplicate fixture list")
    for row in rows:
        if not row.id.isidentifier() or not row.stem.isidentifier():
            raise ValueError("invalid fixture name")
        if row.source != f"inputs/{row.id}.phs":
            raise ValueError("fixture source does not match id")
    return rows


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def policy_hash() -> str:
    files = [
        MANIFEST,
        TOOLS,
        EXPECTED,
        *sorted(CONSUMERS.glob("*/*")),
        POLICY / "java/tools.toml",
        POLICY / "java/checkstyle.xml",
        *sorted((POLICY / "golden").glob("*/*/*")),
    ]
    files.extend(
        WEB / name
        for name in (
            "package.json",
            "package-lock.json",
            "eslint.config.mjs",
            "tsconfig.json",
            ".prettierrc.json",
        )
    )
    return digest(
        b"\0".join(
            f.relative_to(POLICY).as_posix().encode() + b"\0" + f.read_bytes()
            for f in files
            if f.is_file()
        )
    )


def syntax_diagnostic(error: str) -> bool:
    return (
        error.startswith("Error parsing script 'input.phs':")
        and re.search(r"Parse error:\s*-->\s*1:13\b", error) is not None
        and "panicked at" not in error
    )


def profile_options(profile: str, case: Case) -> list[str]:
    if profile == "default-script":
        return []
    if profile == "legacy-script":
        return ["--legacy"]
    if profile == "static-script" or case.stage == "parse":
        return ["--static"]
    # The assertion fixture checks its argument and has no result assignment.
    return [
        "--static",
        "--function",
        case.id,
        "--inputs",
        ",".join(case.parameters),
        "--result",
        "distance" if case.id == "assertion" else "result",
    ]


def capture(phs, case: Case, target: str, profile: str, root: Path) -> dict:
    """Never let a previous invocation supply a file for a new result."""
    root.mkdir(parents=True, exist_ok=False)
    source = (POLICY / case.source).read_bytes()
    (root / "input.phs").write_bytes(source)
    filename = f"{case.stem}.{EXTENSIONS[target]}"
    record = {
        "fixture": case.id,
        "target": target,
        "profile": profile,
        "expected_stage": case.expected_stage(profile),
        "expected_outcome": case.outcome,
        "input_sha256": digest(source),
        "emitted_sha256": None,
        "stages": [],
        "diagnostics": [],
        "output": None,
    }

    def finish(status, message=None):
        record["status"] = status
        if message:
            record["diagnostics"].append(message)
        return record

    command = (str(phs.resolve()),) if isinstance(phs, Path) else phs
    if profile not in PROFILES:
        return finish("unsupported", f"unknown profile {profile}")
    # Older CLIs interpret bare scripts. Check capabilities before sending input.
    try:
        help_run = subprocess.run(
            [*command, "--help"], cwd=root, capture_output=True, timeout=10
        )
    except (OSError, subprocess.TimeoutExpired) as exc:
        return finish("blocked", str(exc))
    required = (
        b"--legacy" if profile in ("legacy-script", "default-script") else b"--static"
    )
    if help_run.returncode or required not in help_run.stdout:
        return finish("unsupported", f"{profile} translation is not available")
    options = profile_options(profile, case)
    outputs = []
    for index in (1, 2):
        work = root / str(index)
        work.mkdir()
        script = work / "input.phs"
        script.write_bytes(source)
        out = work / filename
        args = (
            *command,
            "transpile",
            script.name,
            *options,
            "-t",
            target,
            "-o",
            filename,
        )
        try:
            run = subprocess.run(args, cwd=work, capture_output=True, timeout=30)
        except OSError as exc:
            return finish("blocked", str(exc))
        except subprocess.TimeoutExpired:
            return finish("timeout", f"generation {index} exceeded 30 seconds")

        (work / "stdout.log").write_bytes(run.stdout)
        (work / "stderr.log").write_bytes(run.stderr)
        error = run.stderr.decode("utf-8", errors="replace").strip()
        output_path = out.relative_to(root).as_posix()
        stage = {
            "name": "generate",
            "input_sha256": record["input_sha256"],
            "checked_paths": [f"{index}/input.phs", output_path],
            "exit": run.returncode,
            "command": list(args),
        }
        record["stages"].append(stage)
        if script.read_bytes() != source:
            return finish("input-changed")
        if run.returncode:
            if (
                run.returncode == 1
                and case.accepts_rejection(profile, error)
                and not out.exists()
                and not out.is_symlink()
            ):
                stage["name"] = record["expected_stage"]
                record["diagnostics"].append(error)
                continue
            return finish("compiler-error", error or f"exit {run.returncode}")
        if record["expected_stage"] != "runtime":
            return finish("unexpected-success")
        if f"Generated profile: {profile}".encode() not in run.stdout.splitlines():
            return finish(
                "unsupported", "compiler did not confirm the requested profile"
            )
        if out.is_symlink() or not out.is_file():
            return finish("missing-output")
        data = out.read_bytes()
        stage["emitted_sha256"] = digest(data)
        try:
            data.decode("utf-8")
        except UnicodeDecodeError:
            return finish("invalid-output", "invalid UTF-8")
        if not data.strip() or b"\r" in data or not data.endswith(b"\n"):
            return finish(
                "invalid-output", "require nonempty source with LF and final newline"
            )
        outputs.append(data)

    if not outputs:
        return finish("expected-rejection")
    if outputs[0] != outputs[1]:
        return finish("nondeterministic")
    record["emitted_sha256"] = digest(outputs[0])
    record["output"] = f"1/{filename}"
    return finish("captured")


def verify(root: Path, record: dict) -> None:
    """Check both generations before passing a captured source to any tool."""
    if record["status"] not in SUCCESS or len(record["stages"]) != 2:
        raise ValueError(f"{record['fixture']}: {record['status']}")
    if digest((root / "input.phs").read_bytes()) != record["input_sha256"]:
        raise ValueError("archived input digest mismatch")
    case = next(row for row in cases() if row.id == record["fixture"])
    filename = f"{case.stem}.{EXTENSIONS[record['target']]}"
    profile = record["profile"]
    stage_name = case.expected_stage(profile)
    rejection = stage_name != "runtime"
    args = [
        "transpile",
        "input.phs",
        *profile_options(profile, case),
        "-t",
        record["target"],
        "-o",
        filename,
    ]
    if record["expected_stage"] != stage_name or (
        rejection and len(record["diagnostics"]) != 2
    ):
        raise ValueError("wrong rejection stage or diagnostics")
    if (record["status"] == "expected-rejection") != rejection:
        raise ValueError("unexpected rejection status")
    if record["output"] != (None if rejection else f"1/{filename}"):
        raise ValueError("unexpected output path")
    for i, stage in enumerate(record["stages"], 1):
        if digest((root / str(i) / "input.phs").read_bytes()) != record["input_sha256"]:
            raise ValueError("input digest mismatch")
        output = root / str(i) / filename
        if stage["checked_paths"] != [f"{i}/input.phs", f"{i}/{filename}"]:
            raise ValueError("unexpected checked paths")
        if stage["input_sha256"] != record["input_sha256"]:
            raise ValueError("stage input digest mismatch")
        command = stage["command"]
        if command[-len(args) :] != args or any(
            option in command[: -len(args)] for option in ("--legacy", "--static")
        ):
            raise ValueError("unexpected compiler command")
        if rejection:
            error = (root / str(i) / "stderr.log").read_text(encoding="utf-8").strip()
            if (
                output.exists()
                or output.is_symlink()
                or not case.accepts_rejection(profile, error)
                or stage["name"] != stage_name
                or error != record["diagnostics"][i - 1]
                or stage["exit"] != 1
            ):
                raise ValueError("wrong rejection stage")
            continue
        banner = f"Generated profile: {profile}".encode()
        log = (root / str(i) / "stdout.log").read_bytes()
        if banner not in log.splitlines():
            raise ValueError("missing compiler profile acknowledgement")
        if (
            stage["name"] != "generate"
            or stage["emitted_sha256"] != record["emitted_sha256"]
            or stage["exit"]
            or output.is_symlink()
            or not output.is_file()
            or digest(output.read_bytes()) != record["emitted_sha256"]
        ):
            raise ValueError("generated file digest mismatch")


def python_source(sources: list[Path], profile: str, ruff: str) -> dict:
    """Check the actual files. Use scratch space only for bytecode and a lint control."""
    config = ROOT / "physure-python" / "pyproject.toml"
    sources = [p.resolve() for p in sources]
    original = {str(p): digest(p.read_bytes()) for p in sources}
    report = {
        "status": "blocked",
        "files": original,
        "config_sha256": digest(config.read_bytes()),
        "python": platform.python_version(),
        "checks": {},
    }
    try:
        report["ruff"] = version(ruff, "--version")
        if report["ruff"] != "ruff 0.15.21":
            raise ValueError(f"expected ruff 0.15.21, got {report['ruff']}")
        if not (3, 11) <= sys.version_info[:2] <= (3, 14):
            raise ValueError("Python consumer checks require Python 3.11–3.14")
        lint = [ruff, "check", "--config", config, "--no-cache"]
        included = version(*lint, "--show-files", *sources)
        if {Path(line).resolve() for line in included.splitlines()} != set(sources):
            raise ValueError("Ruff did not select every submitted Python file")
        with tempfile.TemporaryDirectory(prefix="physure-python-") as directory:
            scratch = Path(directory)
            control = scratch / "Unused.py"
            control.write_text("import os\n", encoding="utf-8")
            commands = {
                "lint": [*lint, "--output-format", "concise", *sources],
                "format": [
                    ruff,
                    "format",
                    "--check",
                    "--config",
                    config,
                    "--no-cache",
                    *sources,
                ],
                "compile": [
                    sys.executable,
                    "-I",
                    "-X",
                    f"pycache_prefix={scratch}",
                    "-m",
                    "py_compile",
                    *sources,
                ],
                "unused_import": [*lint, "--output-format", "concise", control],
            }
            for name, command in commands.items():
                run = subprocess.run(command, capture_output=True, timeout=90)
                diagnostic = (
                    (run.stdout + run.stderr).decode("utf-8", errors="replace").strip()
                )
                passed = run.returncode == 0
                if name == "unused_import":
                    passed = run.returncode == 1 and "F401" in diagnostic
                report["checks"][name] = {
                    "exit": run.returncode,
                    "passed": passed,
                    "diagnostic": diagnostic,
                }
                if any(digest(p.read_bytes()) != original[str(p)] for p in sources):
                    raise ValueError(f"{name} changed a generated source file")
        report["checks"]["snapshots"] = snapshot_diff("python", profile, sources)
        report["status"] = (
            "passed"
            if all(c["passed"] for c in report["checks"].values())
            else "failed"
        )
    except (OSError, ValueError, subprocess.SubprocessError) as exc:
        report["reason"] = str(exc)
    return report


JAVA_POLICY = POLICY / "java"


def java_tools(directory: Path) -> dict[str, Path]:
    pins = tomllib.loads((JAVA_POLICY / "tools.toml").read_text(encoding="utf-8"))
    tools = {}
    for name, pin in pins.items():
        path = directory / pin["url"].rsplit("/", 1)[1]
        if digest(path.read_bytes()) != pin["sha256"]:
            raise ValueError(f"unexpected tool digest: {path}")
        tools[name] = path
    return tools


def java_source(sources: list[Path], jar: Path, directory: Path) -> dict:
    """Run read-only checks on the delivered sources. Class files stay in scratch."""
    if not sources:
        raise ValueError("no Java files to check")
    tools = java_tools(directory)
    config = JAVA_POLICY / "checkstyle.xml"
    javac = version("javac", "-version")
    if not re.match(r"javac 21(?:\.|$)", javac):
        raise ValueError(f"Java checks require JDK 21, got {javac}")

    def hashes():
        return {str(path): digest(path.read_bytes()) for path in sources}

    original = hashes()
    checks = {}
    with tempfile.TemporaryDirectory(prefix="physure-javac-") as classes:
        commands = {
            "format": [
                "java",
                "-jar",
                tools["format"],
                "--aosp",
                "--dry-run",
                "--set-exit-if-changed",
            ],
            "lint": ["java", "-jar", tools["lint"], "-c", config],
            "compile": [
                "javac",
                "--release",
                "8",
                "-encoding",
                "UTF-8",
                "-Xlint:all,-options",
                "-Werror",
                "-proc:none",
                "-cp",
                jar,
                "-d",
                classes,
            ],
        }
        for name, command in commands.items():
            run = subprocess.run([*command, *sources], capture_output=True, timeout=90)
            if hashes() != original:
                raise ValueError(f"{name} changed a generated source file")
            checks[name] = {
                "exit": run.returncode,
                "diagnostic": (run.stdout + run.stderr)
                .decode("utf-8", errors="replace")
                .strip(),
            }
        control = Path(classes) / "Unused.java"
        control.write_text(
            "import com.physure.Quantity;\n\npublic class Unused {}\n", encoding="utf8"
        )
        run = subprocess.run(
            [*commands["lint"], control], capture_output=True, timeout=90
        )
        diagnostic = (run.stdout + run.stderr).decode("utf8", errors="replace")
        checks["unused_import"] = {
            "exit": run.returncode,
            "diagnostic": diagnostic,
            "passed": run.returncode == 1 and "UnusedImports" in diagnostic,
        }
    return {
        "status": "failed"
        if any(not c.get("passed", c["exit"] == 0) for c in checks.values())
        else "passed",
        "javac": javac,
        "jar_sha256": digest(jar.read_bytes()),
        "config_sha256": digest(config.read_bytes()),
        "tools": tomllib.loads(
            (JAVA_POLICY / "tools.toml").read_text(encoding="utf-8")
        ),
        "files": original,
        "checks": checks,
    }


EXPECTED = POLICY / "expected.toml"
CONSUMERS = POLICY / "consumers"
GUARD = "PHS_CODEGEN_GUARD"
TRAP = "interpreter entry forbidden:"
FORMATS = {
    "python": ".whl",
    "rust": ".crate",
    "java": ".jar",
    "js": ".tgz",
    "ts": ".tgz",
}


def number(text):
    if not isinstance(text, str) or not re.fullmatch(
        r"-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?", text
    ):
        raise ValueError("expected a finite decimal string")
    value = Decimal(text)
    if not value.is_finite() or abs(value.adjusted()) > 1000:
        raise ValueError("invalid quantity")
    return value


def judge(stage, observations, answers, aliases=None):
    """Only consumer observations can satisfy an operation-level expectation."""
    result = {
        "status": "failed",
        "observations": observations,
        "expected": answers,
        "deltas": [],
    }
    if (
        stage != "runtime"
        or not isinstance(observations, list)
        or len(observations) != len(answers)
        or not answers
    ):
        result["reason"] = "wrong stage or observation count"
        return result
    gap = False
    for observed, expected in zip(observations, answers, strict=True):
        if not isinstance(observed, dict):
            return result
        if "error" in expected:
            if set(observed) == {"gap"} and observed["gap"]:
                gap = True
            elif observed != expected:
                return result
            continue
        if set(observed) != {"value", "unit", "uncertainty"}:
            return result
        unit = observed["unit"]
        if (
            not isinstance(unit, str)
            or (aliases or {}).get(unit, unit) != expected["unit"]
        ):
            return result
        delta = {}
        result["deltas"].append(delta)
        with localcontext() as ctx:
            ctx.prec = 64
            for field in ("value", "uncertainty"):
                try:
                    actual = number(observed[field])
                except (ValueError, DecimalException):
                    return result
                reference = number(expected[field])
                difference = abs(actual - reference)
                delta[field] = str(difference)
                if field == "uncertainty" and (
                    actual < 0 or (reference == 0 and actual != 0)
                ):
                    return result
                if difference > max(
                    Decimal("1e-12"), Decimal("1e-12") * abs(reference)
                ):
                    return result
    result["status"] = "blocked" if gap else "passed"
    return result


def disposition(public, guarded, control):
    if guarded is not None and guarded.get("guard_hit"):
        independence = "failed"
    elif guarded is None or control is None:
        independence = "blocked"
    elif not control or any(
        public.get(key) != guarded.get(key)
        for key in ("status", "observations", "transcript", "stage")
    ):
        independence = "failed"
    elif public["status"] != "passed":
        independence = "blocked"
    else:
        independence = "passed"
    statuses = (public["status"], independence)
    return independence, (
        "failed"
        if "failed" in statuses
        else "blocked"
        if "blocked" in statuses
        else "passed"
    )


def wheel_files(path):
    """Hash the importable files separately from wheel packaging metadata."""
    with zipfile.ZipFile(path) as wheel:
        return {
            name: digest(wheel.read(name))
            for name in wheel.namelist()
            if not name.endswith("/") and ".dist-info/" not in name
        }


FEATURE = "physure-script/codegen-guard"


def guard_recipe(target, recipe):
    if target == "python":
        if recipe[-2:] != ["--features", "pyo3/extension-module"]:
            raise ValueError("unexpected wheel features")
        return recipe[:-1] + [recipe[-1] + "," + FEATURE]
    if target == "rust":
        return recipe + ["cargo build --locked --offline --features " + FEATURE]
    count = 1 if target == "java" else 2
    return [cmd + " --features " + FEATURE for cmd in recipe[:count]] + recipe[count:]


def valid_control(target, record, guarded):
    if (
        record["stage"] != "control"
        or record["guard"] is not guarded
        or record["stderr_truncated"]
        or record["stdout_truncated"]
    ):
        return False
    if guarded:
        code = 86 if target in ("java", "rust") else 1
        return (
            record["exit"] == code
            and TRAP + " statements" in record["stderr"]
            and not record["stdout"].strip()
        )
    return (
        record["exit"] == 0
        and record["stdout"].strip() == "delegation completed"
        and not record["stderr"].strip()
    )


def verify_guard(manifest, public, guard, distribution, instrumented):
    if guard["build"] != public["build"] or (
        public["build"]["target"] != "rust" and guard["sha256"] == public["sha256"]
    ):
        raise ValueError("unmatched instrumented build identity")
    diff = guard["instrumentation"]
    patch = (manifest.parent / diff["file"]).read_bytes()
    policy = tomllib.loads(MANIFEST.read_text(encoding="utf-8"))
    if digest(patch) != diff["sha256"] or diff["sha256"] != policy["guard_sha256"]:
        raise ValueError("unreviewed instrumentation digest")
    recipe = public["recipe"]
    target = public["build"]["target"]
    if guard["recipe"] != guard_recipe(target, recipe):
        raise ValueError("unreviewed instrumentation recipe")
    if target == "rust":
        # A .crate contains source. Only the consumer's compiled interpreter changes.
        if guard["harness"] != public["harness"] or distribution != instrumented:
            raise ValueError("different Rust source or harness")
        harness = manifest.parent / "interpreter.tar"
        if public["harness"] != dict(
            file=harness.name, sha256=digest(harness.read_bytes())
        ):
            raise ValueError("unverified Rust interpreter sources")
        with tarfile.open(harness) as archive:
            expected = {"Cargo.toml", "Cargo.lock", "physure-script/Cargo.toml"}
            expected.update(
                p.relative_to(ROOT).as_posix()
                for p in (ROOT / "physure-script/src").rglob("*")
                if p.is_file()
            )
            for member in archive:
                if member.isdir():
                    continue
                name = member.name.removeprefix("guard/")
                if (
                    not member.isfile()
                    or name not in expected
                    or archive.extractfile(member).read().replace(b"\r\n", b"\n")
                    != (ROOT / name).read_bytes().replace(b"\r\n", b"\n")
                ):
                    raise ValueError("Rust interpreter source mismatch: " + name)
                expected.remove(name)
            if expected:
                raise ValueError("incomplete Rust interpreter")
        return
    if target == "java":
        original, paired = wheel_files(distribution), wheel_files(instrumented)
        changed = [name for name in original if original[name] != paired.get(name)]
        if (
            original.keys() != paired.keys()
            or len(changed) != 1
            or not re.fullmatch(
                r"natives/(linux/amd64/libphysure_java\.so|windows/amd64/physure_java\.dll)",
                changed[0],
            )
        ):
            raise ValueError("expected only the JNI library to change")
        return
    if target in ("js", "ts"):

        def web_files(path):
            with tarfile.open(path) as archive:
                return {
                    m.name: digest(archive.extractfile(m).read())
                    for m in archive
                    if m.isfile()
                }

        original, paired = web_files(distribution), web_files(instrumented)
        changed = {name for name in original if original[name] != paired.get(name)}
        wasm = {
            f"package/pkg-{mode}/physure_wasm_bg.wasm" for mode in ("node", "bundler")
        }
        if (
            original.keys() != paired.keys()
            or not wasm <= changed
            or any(
                not re.fullmatch(
                    r"package/pkg-(node|bundler)/physure_wasm(_bg)?\.(js|wasm)", name
                )
                for name in changed
            )
        ):
            raise ValueError("unexpected WASM package changes")
        return
    original, paired = wheel_files(distribution), wheel_files(instrumented)
    changed = [name for name in original if original[name] != paired.get(name)]
    if (
        original.keys() != paired.keys()
        or len(changed) != 1
        or not (
            changed[0].startswith("physure/_core.")
            and changed[0].endswith((".so", ".pyd"))
        )
    ):
        raise ValueError("expected only the instrumented native extension to change")


def runtime_packages(manifest, identity):
    """The reviewed manifest pins the distribution and optional companion build."""
    data = json.loads(manifest.read_text(encoding="utf-8"))
    public = data["distribution"]
    target = identity["target"]

    def checked(row):
        build = row["build"]
        if (
            build["revision"] != identity["revision"]
            or build["target"] != target
            or build["lock_sha256"] != identity["package_hashes"]["Cargo.lock"]
            or not all(
                build.get(k)
                for k in ("configuration_sha256", "toolchain", "profile", "platform")
            )
            or not re.fullmatch("[0-9a-f]{64}", build["configuration_sha256"])
            or not isinstance(row["recipe"], list)
            or not row["recipe"]
        ):
            raise ValueError("package build identity mismatch")
        path = (manifest.parent / row["file"]).resolve(strict=True)
        if path.suffix != FORMATS[target] or digest(path.read_bytes()) != row["sha256"]:
            raise ValueError("package digest or format mismatch")
        config = {
            "python": "physure-python/pyproject.toml",
            "rust": "physure-core/Cargo.toml",
            "java": "physure-java/pom.xml",
            "js": "physure-wasm/package.json",
            "ts": "physure-wasm/package.json",
        }[target]
        if digest((ROOT / config).read_bytes()) != build["configuration_sha256"]:
            raise ValueError("package configuration mismatch")
        return path

    distribution = checked(public)
    if (guard := data.get("instrumented")) is not None:
        try:
            verify_guard(manifest, public, guard, distribution, checked(guard))
        except (
            KeyError,
            OSError,
            TypeError,
            ValueError,
            tarfile.TarError,
            zipfile.BadZipFile,
        ) as exc:
            # Keep distribution evidence, but never execute an unverifiable companion.
            return {"distribution": public, "guard_error": str(exc)}
    return data


class StageFailure(Exception):
    def __init__(self, stage, reason):
        self.stage = stage
        super().__init__(reason)


def launch(history, stage, args, work, *, inputs=None, guarded=False, allow_exit=False):
    """Keep the consumer away from the checkout, inherited packages and phs."""
    env = {
        k: v
        for k, v in os.environ.items()
        if not k.upper().startswith(
            ("PYTHON", "PHYSURE", "PHS_", "NODE_", "JAVA_TOOL", "CLASSPATH")
        )
    }
    for key in (
        "CARGO_TARGET_DIR",
        "RUSTFLAGS",
        "CARGO_ENCODED_RUSTFLAGS",
        "RUSTC_WRAPPER",
    ):
        env.pop(key, None)
    if guarded:
        env[GUARD] = "1" if str(args[0]) == sys.executable else "runtime"
    if stage in ("runtime", "control"):
        env["PATH"] = os.pathsep.join(
            folder
            for folder in env.get("PATH", "").split(os.pathsep)
            if folder and not shutil.which("phs", path=folder)
        )
    command = list(map(str, args))
    record = {"stage": stage, "command": command, "guard": guarded}
    history.append(record)
    start = time.monotonic()
    try:
        result = subprocess.run(
            command,
            cwd=work,
            env=env,
            timeout=240 if stage == "compile" else 40,
            input=inputs or b"",
            capture_output=True,
        )
    except (OSError, subprocess.TimeoutExpired) as exc:
        raise StageFailure(stage, str(exc)) from exc
    finally:
        record["elapsed_ms"] = round((time.monotonic() - start) * 1000)
    record["exit"] = result.returncode
    for field in ("stdout", "stderr"):
        raw = getattr(result, field)
        record[field] = raw.decode("utf-8", errors="replace")[-8192:]
        record[field + "_truncated"] = len(raw) > 8192
    if result.returncode and not allow_exit:
        raise StageFailure(stage, f"{command[0]} exited {result.returncode}")
    return record


def unpack(archive, dest, prefix):
    with tarfile.open(archive) as tar:
        for member in tar:
            if member.isdir():
                continue
            if not member.isfile() or not member.name.startswith(prefix + "/"):
                raise ValueError("unexpected package member")
            member.name = member.name[len(prefix) + 1 :]
            tar.extract(member, dest, filter="data")


def prepare(target, package, work, history):
    for path in (CONSUMERS / target).iterdir():
        if path.is_file():
            shutil.copyfile(path, work / path.name)
    if target == "python":
        launch(
            history,
            "install",
            [
                sys.executable,
                "-I",
                "-m",
                "pip",
                "install",
                "--no-index",
                "--no-deps",
                "--no-compile",
                "--target",
                "site",
                package,
            ],
            work,
        )
        for name, expected in wheel_files(package).items():
            if digest((work / "site" / name).read_bytes()) != expected:
                raise StageFailure(
                    "install", f"installed file differs from wheel: {name}"
                )
        if not (work / "site/physure/__init__.py").is_file():
            raise StageFailure("install", "missing physure package")
    elif target == "java":
        shutil.copyfile(package, work / "physure.jar")
        launch(
            history,
            "compile",
            ["javac", "--release", "8", "-cp", "physure.jar", "Consumer.java"],
            work,
        )
    elif target in ("js", "ts"):
        node = launch(history, "install", ["node", "--version"], work)
        pin = json.loads((WEB / "package.json").read_text(encoding="utf-8"))["engines"][
            "node"
        ]
        if node["stdout"].strip() != "v" + pin:
            raise StageFailure("install", f"expected Node {pin}")
        folder = work / "node_modules/physure"
        unpack(package, folder, "package")
        meta = json.loads((folder / "package.json").read_text(encoding="utf-8"))
        exports = meta["exports"]["."]
        if meta["name"] != "physure" or not all(
            (folder / exports[key]).resolve().is_relative_to(folder.resolve())
            and (folder / exports[key]).is_file()
            for key in ("node", "types")
        ):
            raise StageFailure("install", "missing packed Node or declaration exports")
    elif target == "rust":
        unpack(package, work / "package", package.stem)
        (work / "src/bin").mkdir(parents=True)
        shutil.copyfile(work / "package/Cargo.lock", work / "Cargo.lock")


def rust_input(work, case, source, profile):
    """Use the emitted file as a binary root or a separately imported module."""
    path = work / "src/bin" / source.name
    if profile == "callable":
        path = work / "src" / source.name
        arguments = ", ".join(f"&args[{i}]" for i in range(len(case.parameters)))
        client = work / "src/bin" / source.name
        client.write_text(
            '#[path = "../../consumer.rs"]\nmod consumer;\n'
            f'#[path = "../{source.name}"]\nmod submitted;\n\n'
            "fn main() -> Result<(), Box<dyn std::error::Error>> {\n"
            f"    consumer::run({len(case.parameters)}, |args| submitted::{case.id}({arguments}))\n"
            "}\n",
            encoding="utf-8",
            newline="\n",
        )
    shutil.copyfile(source, path)
    return path


def rust_lock(history, work):
    launch(
        history,
        "compile",
        ["cargo", "metadata", "--offline", "--format-version", "1"],
        work,
    )
    lock = (work / "Cargo.lock").read_bytes()
    selected = [
        p for p in tomllib.loads(lock.decode())["package"] if p["name"] == "physure"
    ]
    if len(selected) != 1 or "source" in selected[0]:
        raise StageFailure("compile", "Cargo selected a different physure package")
    return digest(lock)


def rust_harness(work, archive):
    dest = work / "guard"
    unpack(archive, dest, "guard")
    # Only the packaged core is available. Point the test interpreter at it.
    workspace = (dest / "Cargo.toml").read_text(encoding="utf8")
    metadata = workspace[
        workspace.index("\n[workspace.package]") : workspace.index("[profile.release]")
    ]
    script = dest / "physure-script/Cargo.toml"
    script.write_text(
        script.read_text(encoding="utf8").replace("../physure-core", "../../package"),
        encoding="utf8",
    )
    manifest = work / "Cargo.toml"
    manifest.write_text(
        manifest.read_text(encoding="utf8").replace(
            "[dependencies]",
            '[dependencies]\nphysure-script = { path = "guard/physure-script" }',
        )
        + "\n"
        + metadata,
        encoding="utf8",
    )
    shutil.copyfile(dest / "Cargo.lock", work / "Cargo.lock")


def control_command(target, work, history, java_command, guarded):
    if target == "java":
        launch(
            history,
            "compile",
            ["javac", "--release", "8", "-cp", "physure.jar", "Control.java"],
            work,
        )
        return [
            *java_command,
            "-Djava.library.path=",
            "-cp",
            os.pathsep.join(["physure.jar", "."]),
            "Control",
        ]
    if target in ("js", "ts"):
        return ["node", "control." + EXTENSIONS[target]]
    if target == "python":
        return [sys.executable, "-I", "-S", "-B", "control.py"]
    shutil.copyfile(work / "control.rs", work / "src/bin/control.rs")
    rust_lock(history, work)
    launch(
        history,
        "compile",
        [
            "cargo",
            "build",
            "--locked",
            "--offline",
            "--bin",
            "control",
            *(["--features", FEATURE] if guarded else []),
        ],
        work,
    )
    return [work / "target/debug" / ("control.exe" if os.name == "nt" else "control")]


def rust_program(history, work, source, case, profile, guarded):
    path = rust_input(work, case, source, profile)
    lock = rust_lock(history, work)
    launch(
        history,
        "compile",
        [
            "cargo",
            "build",
            "--offline",
            "--locked",
            "--bin",
            source.stem,
            *(["--features", FEATURE] if guarded else []),
        ],
        work,
    )
    if (
        path.read_bytes() != source.read_bytes()
        or digest((work / "Cargo.lock").read_bytes()) != lock
    ):
        raise StageFailure("compile", "Rust input or lock changed")
    executable = (
        work / "target/debug" / (source.stem + (".exe" if os.name == "nt" else ""))
    )
    return [executable], executable


def snapshot_diff(target, profile, sources):
    folder = (
        POLICY / "golden" / target / ("callable" if profile == "callable" else "script")
    )
    differences = []
    for source in sources:
        snapshot = folder / source.name
        if not snapshot.is_file():
            differences.append(f"Missing reviewed snapshot {snapshot}\n")
            continue
        differences.extend(
            difflib.unified_diff(
                snapshot.read_text(encoding="utf-8").splitlines(keepends=True),
                source.read_text(encoding="utf-8").splitlines(keepends=True),
                fromfile=str(snapshot),
                tofile=str(source),
            )
        )
    return {"passed": not differences, "diagnostic": "".join(differences)}


def pow_diagnostic(text):
    """Only the argument diagnostic from q.pow("2") counts."""
    return text.strip() == (
        "negative.mts(3,7): error TS2345: Argument of type 'string' is not "
        "assignable to parameter of type 'number'."
    )


def web_source(sources, profile, target, package):
    """Run the pinned tools against byte-for-byte copies of one target."""
    history = []
    checks = {}
    report = {
        "status": "failed",
        "history": history,
        "checks": checks,
        "files": {str(p): digest(p.read_bytes()) for p in sources},
        "package_sha256": digest(package.read_bytes()),
    }
    modules = WEB / "node_modules"
    with tempfile.TemporaryDirectory(dir=WEB, prefix="check-") as tmp:
        work = Path(tmp)

        def check(name, command, control=None):
            result = launch(history, name, command, work, allow_exit=True)
            diagnostic = result["stdout"] + result["stderr"]
            passed = result["exit"] == 0
            if control:
                passed = (
                    result["exit"] in (1, 2)
                    and not result["stdout_truncated"]
                    and not result["stderr_truncated"]
                    and control(diagnostic)
                )
            checks[name] = {
                "exit": result["exit"],
                "passed": passed,
                "diagnostic": diagnostic,
            }

        try:
            prepare(target, package, work, history)
            pins = json.loads((WEB / "package.json").read_text(encoding="utf-8"))
            report["tools"] = {"node": history[-1]["stdout"].strip()}
            for name, pin in pins["devDependencies"].items():
                metadata = (modules / name / "package.json").read_text(encoding="utf-8")
                report["tools"][name] = json.loads(metadata)["version"]
                if report["tools"][name] != pin:
                    raise ValueError(f"{name} version mismatch")
            for config in ("tsconfig.json", "eslint.config.mjs", ".prettierrc.json"):
                shutil.copyfile(WEB / config, work / config)
            names = []
            for source in sources:
                shutil.copyfile(source, work / source.name)
                names.append(source.name)
                check("syntax:" + source.name, ["node", "--check", source.name])
            lint = ["node", modules / "eslint/bin/eslint.js", "--max-warnings", "0"]
            check(
                "format",
                ["node", modules / "prettier/bin/prettier.cjs", "--check", *names],
            )
            check("lint", [*lint, *names])
            checks["snapshots"] = snapshot_diff(target, profile, sources)
            if target == "ts":
                # Static imports check each exported signature in addition to
                # the dynamic dispatcher the runtime uses to read the variants.
                client = [
                    'import { Quantity } from "physure";',
                    'const q = new Quantity(1, "m");',
                    "q.pow(2);",
                ]
                if profile == "callable":
                    by_stem = {case.stem: case for case in cases()}
                    for source in sources:
                        case = by_stem[source.stem]
                        args = ", ".join("q" for _ in case.parameters)
                        client.extend(
                            [
                                f'import {{ {case.id} }} from "./{source.name}";',
                                f"const {case.id}Result: Quantity = {case.id}({args});",
                                f"{case.id}Result.pow(2);",
                            ]
                        )
                (work / "positive.mts").write_text("\n".join(client), encoding="utf-8")
                tsc = [
                    "node",
                    modules / "typescript/bin/tsc",
                    "-p",
                    "tsconfig.json",
                    "--noEmit",
                    "--pretty",
                    "false",
                ]
                check("typecheck", tsc)
                negative = work / "negative.mts"
                negative.write_text(
                    "\n".join(client[:2] + ['q.pow("2");']), encoding="utf-8"
                )
                check("pow-control", tsc, pow_diagnostic)
                negative.unlink()
                rule = "@typescript-eslint/no-explicit-any"
                injected = "const q: any = 1;\nconsole.log(q);\n"
            else:
                rule = "no-var"
                injected = "var q = 1;\nconsole.log(q);\n"
            control = work / ("control." + EXTENSIONS[target])
            control.write_bytes(injected.encode())
            check(
                "lint-control",
                [*lint, "--format", "json", control.name],
                lambda text: (
                    [
                        issue["ruleId"]
                        for file in json.loads(text)
                        for issue in file["messages"]
                    ]
                    == [rule]
                ),
            )
            if any(
                digest((work / p.name).read_bytes()) != report["files"][str(p)]
                for p in sources
            ):
                raise ValueError("submitted file changed")
            if all(c["passed"] for c in checks.values()):
                report["status"] = "passed"
        except (OSError, KeyError, ValueError, StageFailure, tarfile.TarError) as exc:
            report.update(status="blocked", reason=str(exc))
    return report


def rust_source(sources, profile, package):
    history = []
    report = {
        "status": "failed",
        "history": history,
        "checks": {},
        "package_sha256": digest(package.read_bytes()),
        "files": {str(p): digest(p.read_bytes()) for p in sources},
    }
    with tempfile.TemporaryDirectory(prefix="physure-rust-") as tmp:
        work = Path(tmp)
        try:
            prepare("rust", package, work, history)
            by_stem = {case.stem: case for case in cases()}
            paths = {p: rust_input(work, by_stem[p.stem], p, profile) for p in sources}
            report["lock_sha256"] = rust_lock(history, work)
            report["tools"] = {
                tool: version(*command)
                for tool, command in {
                    "rustfmt": ["rustfmt", "--version"],
                    "clippy": ["cargo", "clippy", "--version"],
                    "cargo": ["cargo", "--version"],
                    "rustc": ["rustc", "--version"],
                }.items()
            }
            pins = tomllib.loads(TOOLS.read_text(encoding="utf-8"))
            if any(
                report["tools"][key].split()[1] != pins[key]
                for key in ("cargo", "rustc")
            ):
                raise ValueError("Rust toolchain mismatch")
            flags = [
                "--",
                "-D",
                "warnings",
                "-D",
                "clippy::unwrap_used",
                "-D",
                "clippy::expect_used",
                "-D",
                "clippy::panic",
            ]
            clippy = ["cargo", "clippy", "--locked", "--offline", "--no-deps"]
            commands = {
                "format": ["cargo", "fmt", "--all", "--", "--check"],
                "lint": [*clippy, "--all-targets", *flags],
                "build": ["cargo", "build", "--locked", "--offline"],
            }
            for key, cmd in commands.items():
                run = launch(history, "compile", cmd, work, allow_exit=True)
                report["checks"][key] = {
                    "exit": run["exit"],
                    "passed": run["exit"] == 0,
                    "diagnostic": run["stdout"] + run["stderr"],
                }
            for key, body in [
                ("unused_mut", 'let mut x = 1; println!("{x}");'),
                (
                    "unwrap_used",
                    'let x = std::env::var("PHS"); println!("{}", x.unwrap());',
                ),
            ]:
                (work / "src/bin/control.rs").write_text(
                    "fn main() { " + body + " }\n", encoding="utf-8"
                )
                run = launch(
                    history,
                    "compile",
                    [*clippy, "--bin", "control", *flags],
                    work,
                    allow_exit=True,
                )
                report["checks"][key] = {
                    "exit": run["exit"],
                    "passed": run["exit"] != 0 and key in run["stderr"],
                    "diagnostic": run["stderr"],
                }
            if any(
                digest(path.read_bytes()) != report["files"][str(src)]
                or src.read_bytes() != path.read_bytes()
                for src, path in paths.items()
            ):
                raise ValueError("Rust source changed during checks")
            report["checks"]["snapshots"] = snapshot_diff("rust", profile, sources)
            if all(check["passed"] for check in report["checks"].values()):
                report["status"] = "passed"
        except (
            OSError,
            ValueError,
            StageFailure,
            tarfile.TarError,
            subprocess.SubprocessError,
        ) as exc:
            report["reason"] = str(exc)
            report["status"] = "blocked"
    return report


def client_inputs(case, target):
    if target != "java":
        return json.dumps(case.variants).encode()
    # Each line is a fresh invocation. A single index aliases an earlier argument.
    lines = []
    for variant in case.variants:
        args = []
        for item in variant:
            if isinstance(item, int):
                args.append(str(item))
            else:
                magnitude, unit, uncertainty = item
                if any(c in unit for c in "\t\n\r"):
                    raise ValueError("invalid Java input unit")
                args.append(f"{magnitude} {uncertainty} {unit}")
        lines.append("\t".join(args))
    return ("\n".join(lines) + "\n").encode()


def java_observation(line):
    if line in ("unit_mismatch", "assertion_failed"):
        return {"error": line}
    if line.startswith("gap:"):
        return {"gap": line[4:]}
    value, uncertainty, unit = line.split("\t")
    return {"value": value, "uncertainty": uncertainty, "unit": unit}


def run_case(case, source, target, profile, work, expected, guard, java_command=None):
    history = []
    details = {"history": history, "stage": "runtime", "status": "failed"}
    path = work / source.name
    shutil.copyfile(source, path)
    original = digest(source.read_bytes())
    details["emitted_sha256"] = original
    try:
        artifact = path
        if target == "python":
            cmd = [
                sys.executable,
                "-I",
                "-S",
                "-B",
                "-X",
                "utf8",
                "consumer.py",
                source.name,
                profile,
                case.id,
            ]
        elif target == "java":
            cp = os.pathsep.join(["physure.jar", "."])
            launch(
                history,
                "compile",
                ["javac", "--release", "8", "-encoding", "UTF-8", "-cp", cp, path.name],
                work,
            )
            cmd = [
                *java_command,
                "-Djava.library.path=",
                "-Dfile.encoding=UTF-8",
                "-Dstdout.encoding=UTF-8",
                "-cp",
                cp,
                "Consumer",
                case.stem,
            ]
            if profile == "callable":
                cmd.extend([case.id, str(len(case.parameters))])
            artifact = work / (case.stem + ".class")
        elif target in ("js", "ts"):
            launch(history, "compile", ["node", "--check", source.name], work)
            cmd = [
                "node",
                "consumer." + EXTENSIONS[target],
                source.name,
                profile,
                case.id,
            ]
        else:
            cmd, artifact = rust_program(history, work, path, case, profile, guard)
        before = digest(artifact.read_bytes())
        details["artifact_sha256"] = before
        if digest(path.read_bytes()) != original:
            raise StageFailure("compile", "submitted file changed")
        result = launch(
            history,
            "runtime",
            cmd,
            work,
            guarded=guard,
            allow_exit=True,
            inputs=client_inputs(case, target) if profile == "callable" else None,
        )
        if (
            before != digest(artifact.read_bytes())
            or digest(path.read_bytes()) != original
        ):
            raise StageFailure("runtime", "artifact changed during execution")
        if TRAP in result["stderr"]:
            return dict(details, guard_hit=True, reason="interpreter entered")
        rust_error = None
        if target == "rust" and profile != "callable" and result["stderr"]:
            rust_error = {65: "unit_mismatch", 66: "assertion_failed"}.get(
                result["exit"]
            )
        if (
            (result["exit"] and not rust_error)
            or result["stdout_truncated"]
            or result["stderr_truncated"]
        ):
            raise StageFailure("runtime", "unexpected exit or truncated output")
        if target == "java" and profile == "callable":
            if result["stderr"]:
                raise StageFailure("runtime", "unexpected Java client diagnostic")
            observations = [
                java_observation(line) for line in result["stdout"].splitlines()
            ]
        elif target in ("rust", "js", "ts") and profile == "callable":
            observations = json.loads(result["stdout"])["observations"]
            if result["stderr"]:
                raise StageFailure("runtime", f"unexpected {target} client diagnostic")
        elif target == "python":
            data = json.loads(result["stdout"])
            observations = data["observations"]
            details["loaded"] = data["loaded"]
            for filename in details["loaded"]:
                loaded = Path(filename).resolve()
                if not loaded.is_relative_to(work / "site/physure"):
                    raise StageFailure(
                        "runtime", "loaded Python package outside installation"
                    )
            lines = data.get("lines")
            if result["stderr"]:
                raise StageFailure("runtime", "unexpected consumer diagnostics")
        else:
            lines = result["stdout"].splitlines()
            diagnostic = result["stderr"].strip()
            if rust_error:
                observations = [{"error": rust_error}]
            elif diagnostic.startswith("gap:"):
                observations = [{"gap": diagnostic[4:]}]
            elif diagnostic == "assertion_failed" or (
                target in ("java", "js", "ts") and diagnostic == "unit_mismatch"
            ):
                observations = [{"error": diagnostic}]
            elif diagnostic:
                raise StageFailure("runtime", "unexpected diagnostics")
            else:
                observations = [{}]
        if profile == "callable":
            details["inputs"] = case.variants
            details.update(
                judge(
                    "runtime",
                    observations,
                    expected.get(target + "_answers", expected["answers"]),
                    expected.get(target + "_aliases"),
                )
            )
        else:
            # Printed quantities can be rounded. Transcript checks have no
            # authority to certify a raw numeric triple.
            details["transcript"] = lines
            details["observations"] = observations
            wanted = expected.get(target + "_lines", expected["lines"])
            details["expected_transcript"] = wanted
            if lines != wanted:
                return dict(details, reason="transcript mismatch")
            if case.outcome == "quantity":
                details["status"] = "passed" if observations == [{}] else "failed"
            else:
                details.update(
                    judge("runtime", observations, [{"error": case.outcome}])
                )
        return details
    except StageFailure as exc:
        return dict(details, stage=exc.stage, reason=str(exc))
    except (KeyError, TypeError, ValueError, OSError) as exc:
        return dict(details, reason=f"invalid consumer evidence: {exc}")


def run_package(
    bundle, manifest, row, records, expected, guarded, java_runtime, paired=True
):
    target = row["build"]["target"]
    package = (manifest.parent / row["file"]).resolve(strict=True)
    if digest(package.read_bytes()) != row["sha256"]:
        raise ValueError("package digest changed")
    history = []
    outcomes = {}
    report = {
        "history": history,
        "cases": outcomes,
        "package": row,
        "instrumented": guarded,
    }
    with tempfile.TemporaryDirectory(prefix="physure-runtime-") as tmp:
        work = Path(tmp)
        try:
            prepare(target, package, work, history)
            java_command = [java_runtime]
            if target == "java":
                runtime = launch(history, "install", [java_runtime, "-version"], work)
                banner = runtime["stderr"] or runtime["stdout"]
                report["java_runtime"] = banner.splitlines()[0]
                match = re.search(r'version "(?:1\.)?(\d+)', banner)
                if not match:
                    raise ValueError("cannot identify Java version")
                if int(match[1]) >= 24:
                    java_command.append("--enable-native-access=ALL-UNNAMED")
            if target == "rust":
                report["cargo"] = version("cargo", "--version")
                report["rustc"] = version("rustc", "--version")
                if paired:
                    rust_harness(work, manifest.parent / "interpreter.tar")
            if paired or target == "python":
                cmd = control_command(target, work, history, java_command, guarded)
                if target == "rust":
                    report["control_sha256"] = digest(cmd[0].read_bytes())
                control = launch(
                    history, "control", cmd, work, guarded=guarded, allow_exit=True
                )
                report["control"] = valid_control(target, control, guarded)
        except (
            StageFailure,
            KeyError,
            ValueError,
            OSError,
            tarfile.TarError,
            zipfile.BadZipFile,
        ) as exc:
            report["setup_error"] = str(exc)
        for case in cases():
            record = records[case.id]
            if record["status"] == "expected-rejection":
                outcomes[case.id] = {
                    "stage": record["expected_stage"],
                    "status": "expected-rejection",
                }
            elif record["status"] != "captured":
                outcomes[case.id] = {
                    "stage": "generate",
                    "status": "failed",
                    "reason": record["status"],
                    "diagnostics": record["diagnostics"],
                }
            elif "setup_error" in report:
                outcomes[case.id] = {
                    "stage": "setup",
                    "status": "failed",
                    "reason": report["setup_error"],
                }
            else:
                source = bundle / case.id / record["output"]
                if digest(source.read_bytes()) != record["emitted_sha256"]:
                    raise ValueError("changed emitted bytes")
                outcomes[case.id] = run_case(
                    case,
                    source,
                    target,
                    record["profile"],
                    work,
                    expected[case.id],
                    guarded,
                    java_command,
                )
    if digest(package.read_bytes()) != row["sha256"]:
        raise ValueError("changed package")
    return report


def check_runtime(bundle: Path, artifacts: Path, java_runtime: str = "java") -> dict:
    destination = bundle / "runtime.json"
    if destination.is_symlink():
        raise ValueError("runtime report cannot be a symlink")
    if destination.exists() and any(bundle.glob("*/evidence.json")):
        # A failed preflight or interrupted rerun must not leave an old pass.
        destination.write_text(
            json.dumps({"status": "blocked", "reason": "runtime check incomplete"})
            + "\n",
            encoding="utf-8",
        )
    records = verified_bundle(bundle)
    identity = next(iter(records.values()))
    manifest_hash = digest(artifacts.read_bytes())
    packages = runtime_packages(artifacts, identity)
    expected = tomllib.loads(EXPECTED.read_text(encoding="utf-8"))
    for case in cases():
        if case.stage == "runtime" and (
            not case.variants or len(case.variants) != len(expected[case.id]["answers"])
        ):
            raise ValueError(f"incomplete expectations for {case.id}")
    public = run_package(
        bundle,
        artifacts,
        packages["distribution"],
        records,
        expected,
        False,
        java_runtime,
        paired="instrumented" in packages,
    )
    guarded = None
    control = None
    if "instrumented" in packages:
        guarded = run_package(
            bundle,
            artifacts,
            packages["instrumented"],
            records,
            expected,
            True,
            java_runtime,
        )
        control = public.get("control") and guarded.get("control")
        if identity["target"] == "rust" and public.get("control_sha256") == guarded.get(
            "control_sha256"
        ):
            control = False
    results = {}
    for key, observed in public["cases"].items():
        if observed["status"] == "expected-rejection":
            results[key] = dict(observed)
            continue
        independent, overall = disposition(
            observed, guarded["cases"][key] if guarded else None, control
        )
        # Execution of a legacy artifact cannot establish independence of
        # the legacy generator, which can interpret PHS during translation.
        if identity["profile"] == "legacy-script" and independent == "passed":
            independent = overall = "blocked"
        results[key] = {
            "behavior": observed["status"],
            "independence": independent,
            "status": overall,
        }
    statuses = {r["status"] for r in results.values()}
    status = (
        "failed"
        if "failed" in statuses
        else "blocked"
        if "blocked" in statuses
        else "passed"
    )
    report = {
        key: identity[key]
        for key in (
            "target",
            "profile",
            "revision",
            "policy_sha256",
            "package_hashes",
            "tools",
        )
    }
    report.update(
        guard_error=packages.get("guard_error"),
        status=status,
        distribution=public,
        instrumented=guarded,
        results=results,
        manifest_sha256=manifest_hash,
    )
    if identity["target"] == "python":
        report["consumer_python"] = platform.python_version()
    if digest(artifacts.read_bytes()) != manifest_hash:
        raise ValueError("changed package manifest")
    destination.write_text(
        json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )
    return report


def verified_bundle(bundle):
    records = sorted(bundle.glob("*/evidence.json"))
    if not records:
        raise ValueError("empty bundle")
    fixtures = {case.id: case for case in cases()}
    if {path.parent.name for path in records} != fixtures.keys():
        raise ValueError("incomplete or unexpected fixture set")
    identity = None
    verified = {}
    for path in records:
        record = json.loads(path.read_text(encoding="utf-8"))
        current = tuple(
            record[key]
            for key in (
                "target",
                "profile",
                "revision",
                "tools",
                "package_hashes",
                "compiler_version",
            )
        )
        if identity is not None and identity != current:
            raise ValueError("mixed build or target in bundle")
        identity = current
        verify_version(record["compiler_version"], record["revision"])
        if record["tools"] != tomllib.loads(TOOLS.read_text(encoding="utf-8")):
            raise ValueError("toolchain mismatch")
        case = fixtures[path.parent.name]
        if (
            record["fixture"] != case.id
            or record["policy_sha256"] != policy_hash()
            or digest((POLICY / case.source).read_bytes()) != record["input_sha256"]
        ):
            raise ValueError("fixture or policy mismatch")
        if (
            record["target"] not in EXTENSIONS
            or record["profile"] not in PROFILES
            or record["expected_stage"] != case.expected_stage(record["profile"])
            or record["expected_outcome"] != case.outcome
        ):
            raise ValueError("unexpected capture contract")
        if record["status"] in SUCCESS:
            verify(path.parent, record)
        verified[case.id] = record
    return verified


def check(
    bundle: Path,
    stage: str,
    java_jar: Path | None = None,
    java_tools_dir: Path | None = None,
    ruff: str = "ruff",
    artifacts: Path | None = None,
) -> None:
    records = verified_bundle(bundle)
    if stage != "source":
        raise ValueError("runtime checks require --artifacts")
    failures = [
        f"{key}: {r['status']}"
        for key, r in records.items()
        if r["status"] not in SUCCESS
    ]
    sources = [
        bundle / key / r["output"]
        for key, r in records.items()
        if r["status"] == "captured"
    ]
    record = next(iter(records.values()))
    target = record["target"]
    if target in ("rust", "js", "ts") and sources:
        if artifacts is None:
            raise ValueError(f"{target} source checks require --artifacts")
        package = runtime_packages(artifacts, record)["distribution"]
        path = (artifacts.parent / package["file"]).resolve()
        report = (
            rust_source(sources, record["profile"], path)
            if target == "rust"
            else web_source(sources, record["profile"], target, path)
        )
        report["compiler_sha256"] = record["package_hashes"]["phs"]
        report.update(
            revision=record["revision"],
            profile=record["profile"],
            source_status=report["status"],
            generation_failures=failures.copy(),
            policy_sha256=record["policy_sha256"],
        )
        if failures:
            report["status"] = "failed"
        (bundle / f"{target}-source.json").write_text(
            json.dumps(report, indent=2) + "\n", encoding="utf-8"
        )
        print(f"{target} source checks", report["source_status"])
        if "reason" in report:
            failures.append(report["reason"])
        for name, result in report["checks"].items():
            if not result["passed"]:
                failures.append(f"{name}: {result['diagnostic']}")
    if record["target"] == "python":
        report = (
            python_source(sources, record["profile"], ruff)
            if sources
            else {
                "status": "blocked",
                "reason": "no generated Python files",
                "checks": {},
            }
        )
        if artifacts is not None:
            report["package_sha256"] = runtime_packages(artifacts, record)[
                "distribution"
            ]["sha256"]
        report.update(
            revision=record["revision"],
            profile=record["profile"],
            compiler_sha256=record["package_hashes"]["phs"],
            policy_sha256=record["policy_sha256"],
            source_status=report["status"],
            generation_failures=failures.copy(),
        )
        if failures:
            report["status"] = "failed"
        (bundle / "python-source.json").write_text(
            json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8"
        )
        print(f"Python source checks ({len(sources)}): {report['source_status']}")
        if "reason" in report:
            failures.append(report["reason"])
        for name, result in report["checks"].items():
            if not result["passed"]:
                failures.append(f"{name}: {result['diagnostic']}")
    if record["target"] == "java" and sources:
        if java_jar is None or java_tools_dir is None:
            raise ValueError("Java source checks require --java-jar and --java-tools")
        if artifacts is not None:
            package = runtime_packages(artifacts, record)["distribution"]
            if digest(java_jar.read_bytes()) != package["sha256"]:
                raise ValueError("Java source JAR differs from the distribution")
        report = java_source(sources, java_jar, java_tools_dir)
        snapshots = snapshot_diff("java", record["profile"], sources)
        report["checks"]["snapshots"] = {
            "exit": int(not snapshots["passed"]),
            "diagnostic": snapshots["diagnostic"],
        }
        if not snapshots["passed"]:
            report["status"] = "failed"
        report["profile"] = record["profile"]
        report["policy_sha256"] = record["policy_sha256"]
        report["compiler_sha256"] = record["package_hashes"]["phs"]
        report["revision"] = record["revision"]
        report["source_status"] = report["status"]
        report["generation_failures"] = failures.copy()
        if failures:
            report["status"] = "failed"
        (bundle / "java-source.json").write_text(
            json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8"
        )
        print(f"Java source checks ({len(sources)}): {report['source_status']}")
        for name, result in report["checks"].items():
            if not result.get("passed", result["exit"] == 0):
                failures.append(f"{name}: {result['diagnostic']}")
    if failures:
        raise ValueError("; ".join(failures))


def version(*cmd):
    return subprocess.check_output(cmd, cwd=ROOT, text=True, timeout=15).strip()


def verify_version(banner: str, revision: str) -> None:
    match = re.fullmatch(r"phs \S+ \(([0-9a-f]{7,40})\)", banner)
    if not match or not revision.startswith(match[1]):
        raise ValueError(f"compiler revision mismatch: {banner} vs {revision}")


def provenance(phs: Path) -> dict:
    pins = tomllib.loads(TOOLS.read_text(encoding="utf-8"))
    versions = {"python": platform.python_version()}
    revision = version("git", "rev-parse", "HEAD")
    banner = version(str(phs), "--version")
    verify_version(banner, revision)
    versions["phs"] = banner.split()[1]
    for name in ("cargo", "rustc"):
        versions[name] = version(name, "--version").split()[1]
    if versions != pins:
        raise ValueError(f"toolchain differs from tools.toml: {versions}")
    return {
        "revision": revision,
        "compiler_version": banner,
        "tools": versions,
        "package_hashes": {
            "phs": digest(phs.read_bytes()),
            "Cargo.lock": digest((ROOT / "Cargo.lock").read_bytes()),
        },
        "policy_sha256": policy_hash(),
    }


def expected_jobs(policy):
    versions = policy["runtime_versions"]
    if set(versions) != set(policy["targets"]):
        raise ValueError("runtime matrix differs from targets")
    for target in policy["targets"]:
        if not versions[target]:
            raise ValueError(f"empty runtime matrix for {target}")
        yield f"source-{target}", target, "source", None
        for runtime in versions[target]:
            yield f"runtime-{target}-{runtime}", target, "runtime", runtime


def aggregate(manifest: Path, records: list[dict]) -> int:
    """Compare validated job receipts against the complete reviewed matrix."""
    policy = tomllib.loads(manifest.read_text(encoding="utf8"))
    jobs = list(expected_jobs(policy))
    expected = {("parse-and-lower", None): None}
    for job, target, _, _ in jobs:
        for profile in policy["profiles"]:
            expected[job, profile] = target
    if (
        not jobs
        or not policy["case"]
        or not policy["profiles"]
        or len(expected) != 1 + len(jobs) * len(policy["profiles"])
    ):
        raise ValueError("empty or duplicate matrix")
    problems = []
    seen = set()
    identities = {}
    for row in records:
        key = (row["job"], row.get("profile"))
        if key in seen or key not in expected:
            problems.append(f"unexpected or duplicate {key}")
            continue
        seen.add(key)
        target = expected[key]
        if row.get("status") != "passed":
            problems.append(f"{key}: {row.get('status')} {row.get('reason', '')}")
            continue
        if not row.get("tools") or not all(row["tools"].values()):
            problems.append(f"missing tool identity {key}")
        hashes = {"compiler": row.get("compiler")}
        if target:
            rejected = {
                c["id"]
                for c in policy["case"]
                if c["stage"] == "parse"
                or (key[1] == "legacy-script" and c.get("legacy_diagnostic"))
            }
            counts = {
                c["id"]: (
                    0
                    if c["id"] in rejected
                    else len(c["variants"])
                    if key[1] == "callable" and key[0].startswith("runtime-")
                    else 1
                )
                for c in policy["case"]
            }
            if (
                len(counts) != len(policy["case"])
                or row.get("cases") != counts
                or any(
                    c["id"] not in rejected and not counts[c["id"]]
                    for c in policy["case"]
                )
                or set(row.get("files", {})) != {k for k, v in counts.items() if v}
            ):
                problems.append(f"incomplete fixtures or variants {key}")
            kind = "web" if target in ("js", "ts") else target
            hashes["package-" + kind] = row.get("package")
            for name, sha in row.get("files", {}).items():
                hashes[(target, key[1], name)] = sha
        for label, sha in hashes.items():
            if (
                not isinstance(sha, str)
                or not re.fullmatch("[0-9a-f]{64}", sha)
                or identities.setdefault(label, sha) != sha
            ):
                problems.append(f"missing or inconsistent {label} for {key}")
    problems.extend(f"missing {key}" for key in sorted(expected.keys() - seen))
    for message in problems:
        print(message, file=sys.stderr)
    return int(bool(problems))


def verify_checks(target, checks, names):
    """Require each check, including the actual diagnostic of each control."""
    controls = {
        "python": {"unused_import": "F401"},
        "java": {"unused_import": "UnusedImports"},
        "rust": {"unused_mut": "unused_mut", "unwrap_used": "unwrap_used"},
        "js": {"lint-control": "no-var"},
        "ts": {
            "lint-control": "@typescript-eslint/no-explicit-any",
            "pow-control": "TS2345",
        },
    }[target]
    required = {"snapshots", "format", "lint", *controls}
    if target in ("js", "ts"):
        required.update("syntax:" + name for name in names)
        if target == "ts":
            required.add("typecheck")
    else:
        required.add("build" if target == "rust" else "compile")
    if set(checks) != required:
        raise ValueError(f"check list differs: {required ^ set(checks)}")
    for name, result in checks.items():
        diagnostic = result["diagnostic"]
        if name in controls:
            expected_exit = (
                101 if target == "rust" else 2 if name == "pow-control" else 1
            )
            ok = result.get("exit") == expected_exit and controls[name] in diagnostic
            if name == "pow-control":
                ok = ok and pow_diagnostic(diagnostic)
            if name == "lint-control":
                ok = ok and [
                    issue["ruleId"]
                    for file in json.loads(diagnostic)
                    for issue in file["messages"]
                ] == [controls[name]]
        else:
            ok = result.get("exit") == 0 if name != "snapshots" else not diagnostic
        if not ok or result.get("passed", True) is not True:
            raise ValueError(f"invalid {target} check {name}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    generate = commands.add_parser("capture")
    generate.add_argument("--phs", required=True, type=Path)
    generate.add_argument("--target", required=True, choices=EXTENSIONS)
    generate.add_argument("--profile", required=True, choices=PROFILES)
    generate.add_argument("--out", required=True, type=Path)
    validate = commands.add_parser(
        "check", help="verify captured bytes and check source or runtime behavior"
    )
    validate.add_argument("--bundle", required=True, type=Path)
    validate.add_argument("--stage", required=True, choices=("source", "runtime"))
    validate.add_argument(
        "--artifacts", type=Path, help="reviewed runtime package manifest"
    )
    validate.add_argument("--ruff", default="ruff", help="path to Ruff 0.15.21")
    validate.add_argument(
        "--java-runtime",
        default="java",
        help="Java executable for packaged runtime checks",
    )
    validate.add_argument("--java-jar", type=Path, help="packaged Physure JAR")
    validate.add_argument(
        "--java-tools", type=Path, help="directory containing pinned tool JARs"
    )
    args = parser.parse_args()
    if args.action == "check":
        if args.stage == "runtime":
            if args.artifacts is None:
                parser.error("runtime checks require --artifacts")
            report = check_runtime(
                args.bundle, args.artifacts.resolve(), args.java_runtime
            )
            for key, result in report["results"].items():
                print(key, result)
            return int(report["status"] != "passed")
        check(
            args.bundle,
            args.stage,
            args.java_jar,
            args.java_tools,
            args.ruff,
            args.artifacts,
        )
        return 0

    phs = args.phs.resolve()
    context = provenance(phs)
    rows = cases()
    args.out.mkdir(parents=True, exist_ok=False)
    failed = False
    for case in rows:
        root = args.out / case.id
        record = capture(phs, case, args.target, args.profile, root)
        record.update(context)
        if record["status"] in SUCCESS:
            verify(root, record)
        failed |= record["status"] not in SUCCESS
        print(args.target, case.id, record["status"])
        (root / "evidence.json").write_text(
            json.dumps(record, indent=2, sort_keys=True) + "\n", encoding="utf-8"
        )
    return int(failed)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, KeyError, subprocess.SubprocessError) as exc:
        sys.exit(f"quality check blocked: {exc}")
