"""Capture unmodified transpiler output twice, then verify its provenance.

From the repository root, using a fresh output directory per invocation:
  python scripts/codegen_quality.py capture --phs target/debug/phs \
      --target python --profile legacy-script --out target/quality/python
  python scripts/codegen_quality.py check --bundle target/quality/python --stage source

This is the capture and integrity gate only. No style or runtime pass is implied.
"""

import argparse
import hashlib
import json
import platform
import re
import subprocess
import sys
import tomllib
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
POLICY = ROOT / "tests" / "codegen"
MANIFEST = POLICY / "manifest.toml"
TOOLS = POLICY / "tools.toml"
EXTENSIONS = {"python": "py", "rust": "rs", "java": "java", "js": "mjs", "ts": "mts"}
PROFILES = ("legacy-script", "static-script", "callable")
SUCCESS = {"captured", "expected-rejection"}


@dataclass(frozen=True)
class Case:
    id: str
    source: str
    stem: str
    parameters: list[str]
    stage: str
    outcome: str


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
    return digest(MANIFEST.read_bytes() + b"\0" + TOOLS.read_bytes())


def syntax_diagnostic(error: str) -> bool:
    return (
        error.startswith("Error parsing script 'input.phs':")
        and re.search(r"Parse error:\s*-->\s*1:13\b", error) is not None
        and "panicked at" not in error
    )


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
        "expected_stage": case.stage,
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

    # Older CLIs may silently ignore unrecognized flags.
    if profile != "legacy-script":
        return finish("unsupported", "static translation is not available")

    command = (str(phs.resolve()),) if isinstance(phs, Path) else phs
    outputs = []
    for index in (1, 2):
        work = root / str(index)
        work.mkdir()
        script = work / "input.phs"
        script.write_bytes(source)
        out = work / filename
        args = (*command, "transpile", script.name, "-t", target, "-o", filename)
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
                case.stage == "parse"
                and case.outcome == "syntax"
                and run.returncode == 1
                and syntax_diagnostic(error)
                and not out.exists()
                and not out.is_symlink()
            ):
                stage["name"] = "parse"
                record["diagnostics"].append(error)
                continue
            return finish("compiler-error", error or f"exit {run.returncode}")
        if case.stage == "parse":
            return finish("unexpected-success")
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
    rejection = case.stage == "parse"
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
        if rejection:
            error = (root / str(i) / "stderr.log").read_text(encoding="utf-8").strip()
            if (
                output.exists()
                or output.is_symlink()
                or not syntax_diagnostic(error)
                or stage["name"] != "parse"
                or stage["exit"] != 1
            ):
                raise ValueError("wrong rejection stage")
            continue
        if (
            stage["name"] != "generate"
            or stage["emitted_sha256"] != record["emitted_sha256"]
            or stage["exit"]
            or output.is_symlink()
            or not output.is_file()
            or digest(output.read_bytes()) != record["emitted_sha256"]
        ):
            raise ValueError("generated file digest mismatch")


def check(bundle: Path, stage: str) -> None:
    records = sorted(bundle.glob("*/evidence.json"))
    if not records:
        raise ValueError("empty bundle")
    fixtures = {case.id: case for case in cases()}
    if {path.parent.name for path in records} != fixtures.keys():
        raise ValueError("incomplete or unexpected fixture set")
    identity = None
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
        verify(path.parent, record)
    print(f"{stage} preflight: {len(records)} records verified (integrity only)")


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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    generate = commands.add_parser("capture")
    generate.add_argument("--phs", required=True, type=Path)
    generate.add_argument("--target", required=True, choices=EXTENSIONS)
    generate.add_argument("--profile", required=True, choices=PROFILES)
    generate.add_argument("--out", required=True, type=Path)
    validate = commands.add_parser("check", help="verify captured bytes only")
    validate.add_argument("--bundle", required=True, type=Path)
    validate.add_argument("--stage", required=True, choices=("source", "runtime"))
    args = parser.parse_args()
    if args.action == "check":
        check(args.bundle, args.stage)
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
        sys.exit(f"capture blocked: {exc}")
