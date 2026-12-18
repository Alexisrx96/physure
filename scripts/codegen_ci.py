"""Run one CI leg locally or collect its original reports on a clean runner."""

import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tomllib
import urllib.request

import codegen_quality as q

POLICY = tomllib.loads(q.MANIFEST.read_text(encoding="utf8"))
JOBS = {
    job: (target, stage, runtime)
    for job, target, stage, runtime in q.expected_jobs(POLICY)
}
DRIVER = Path(q.__file__)


def read(path):
    return json.loads(path.read_text(encoding="utf8"))


def write(path, data):
    path.write_text(json.dumps(data, indent=2, sort_keys=True) + "\n", encoding="utf8")


def sha(path):
    return q.digest(path.read_bytes())


def capture(root, phs):
    folder = root / "capture"
    folder.mkdir(parents=True)
    context = q.provenance(phs)
    guard = folder / "guard.log"
    with guard.open("wb") as log:
        subprocess.run(
            [
                "cargo",
                "test",
                "--locked",
                "-p",
                "physure-script",
                "--features",
                "codegen-guard",
                "--test",
                "codegen_contract",
            ],
            stdout=log,
            stderr=subprocess.STDOUT,
            check=True,
        )
    if "test static_generation_never_evaluates ... ok" not in guard.read_text(
        encoding="utf8"
    ):
        raise ValueError("static translation trap did not run")
    write(folder / "parse.json", dict(context, guard_sha256=sha(guard)))
    for target in POLICY["targets"]:
        for profile in POLICY["profiles"]:
            for case in q.cases():
                dest = folder / target / profile / case.id
                record = q.capture(phs, case, target, profile, dest)
                record.update(context)
                write(dest / "evidence.json", record)
                print(target, profile, case.id, record["status"])


def package_path(root, target):
    group = "web" if target in ("js", "ts") else target
    return root / ("pkg-" + group) / (target + ".json")


def legacy_compatible(report):
    """Only the compatibility profile can pass on behavior alone."""
    refusals = {
        case.id: {
            "status": "expected-rejection",
            "stage": case.expected_stage("legacy-script"),
        }
        for case in q.cases()
        if case.expected_stage("legacy-script") != "runtime"
    }
    return (
        report["profile"] == "legacy-script"
        and report["status"] == "blocked"
        and bool(report["results"])
        and all(
            row
            == refusals.get(
                key,
                {"behavior": "passed", "independence": "blocked", "status": "blocked"},
            )
            for key, row in report["results"].items()
        )
    )


def run_job(root, job, args):
    target, stage, _ = JOBS[job]
    package = package_path(root, target)
    failed = False
    for profile in POLICY["profiles"]:
        bundle = root / "capture" / target / profile
        dest = root / job / profile
        dest.mkdir(parents=True)
        filename = target + "-source.json" if stage == "source" else "runtime.json"
        # Never allow a failed rerun to submit a previous job's report.
        if (bundle / filename).exists():
            raise ValueError(f"stale report in capture: {bundle / filename}")
        cmd = [
            sys.executable,
            DRIVER,
            "check",
            "--bundle",
            bundle,
            "--stage",
            stage,
            "--artifacts",
            package,
            "--ruff",
            args.ruff,
            "--java-runtime",
            args.java_runtime,
        ]
        if stage == "source" and target == "java":
            cmd.extend(
                [
                    "--java-jar",
                    package.parent / read(package)["distribution"]["file"],
                    "--java-tools",
                    args.java_tools,
                ]
            )
        log = dest / "check.log"
        with log.open("wb") as stream:
            result = subprocess.run(cmd, stdout=stream, stderr=subprocess.STDOUT)
        print(
            job,
            profile,
            result.returncode,
            log.read_text(encoding="utf8", errors="replace")[:1500],
        )
        receipt = dict(job=job, profile=profile, exit=result.returncode, log=sha(log))
        if (bundle / filename).is_file():
            report = dest / "report.json"
            shutil.move(bundle / filename, report)
            receipt["report"] = sha(report)
        write(dest / "result.json", receipt)
        compatible = (
            stage == "runtime"
            and profile == "legacy-script"
            and result.returncode == 1
            and "report" in receipt
            and legacy_compatible(read(report))
        )
        failed |= result.returncode != 0 and not compatible
    return int(failed)


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def source_tools(target, report):
    if target == "python":
        require(
            report["ruff"] == "ruff 0.15.21" and report["python"] == pins()["python"],
            "wrong Python or Ruff",
        )
        require(
            report["config_sha256"] == sha(q.ROOT / "physure-python/pyproject.toml"),
            "wrong Ruff config",
        )
        return {"ruff": report["ruff"], "python": report["python"]}
    tools = report["tools"]
    if target == "java":
        require(
            report["javac"].startswith("javac 21.")
            and tools
            == tomllib.loads((q.JAVA_POLICY / "tools.toml").read_text(encoding="utf8")),
            "wrong Java tools",
        )
        require(
            report["config_sha256"] == sha(q.JAVA_POLICY / "checkstyle.xml"),
            "wrong Checkstyle config",
        )
        return dict(tools, javac=report["javac"])
    if target == "rust":
        require(
            set(tools) == {"rustfmt", "clippy", "rustc", "cargo"}
            and all(tools[k].split()[1] == pins()[k] for k in ("rustc", "cargo")),
            "wrong Rust tools",
        )
        require(
            re.fullmatch("[a-f0-9]{64}", report["lock_sha256"]), "missing consumer lock"
        )
    else:
        web = read(q.WEB / "package.json")
        require(
            tools == dict(web["devDependencies"], node="v" + web["engines"]["node"]),
            "wrong web tools",
        )
    return tools


def runtime_tools(target, expected, report):
    public = report["distribution"]
    if target == "java":
        banner = public["java_runtime"]
        match = re.search(r'version "(?:1\.)?(\d+)', banner)
        require(match and match[1] == expected, "wrong Java runtime")
        return {"java": banner}
    if target == "python":
        version = report["consumer_python"]
        require(version.startswith(expected + "."), "wrong Python runtime")
        return {"python": version}
    if target == "rust":
        tools = {k: public[k] for k in ("rustc", "cargo")}
        require(
            all(v.split()[1] == expected for v in tools.values()),
            "wrong Rust runtime tools",
        )
        return tools
    node = public["history"][0]
    require(
        node["exit"] == 0 and node["stdout"].strip() == "v" + expected,
        "wrong Node runtime",
    )
    return {"node": node["stdout"].strip()}


def rust_build(record, name, guarded):
    flags = (
        ["--locked", "--offline"] if name == "control" else ["--offline", "--locked"]
    )
    expected = ["cargo", "build", *flags, "--bin", name]
    if guarded:
        expected.extend(["--features", q.FEATURE])
    return (
        record["stage"] == "compile"
        and record["exit"] == 0
        and record["command"] == expected
    )


def check_observation(case, profile, target, detail, emitted, expected, guarded):
    require(
        detail["status"] == "passed"
        and detail["stage"] == "runtime"
        and not detail.get("guard_hit"),
        f"{case.id}: {detail.get('reason', detail['status'])}",
    )
    require(
        detail["emitted_sha256"] == emitted
        and re.fullmatch("[a-f0-9]{64}", detail["artifact_sha256"]),
        f"{case.id}: changed output",
    )
    if target in ("python", "js", "ts"):
        require(detail["artifact_sha256"] == emitted, "wrong executed file")
    invocation = detail["history"][-1]
    if target == "rust":
        require(
            rust_build(detail["history"][-2], case.stem, guarded),
            "wrong Rust measurement build",
        )
    require(
        invocation["stage"] == "runtime"
        and invocation["guard"] is guarded
        and q.TRAP not in invocation["stderr"],
        "missing execution or interpreter entry",
    )
    observed = detail["observations"]
    if profile == "callable":
        require(detail["inputs"] == case.variants, "wrong callable inputs")
        verdict = q.judge(
            "runtime",
            observed,
            expected.get(target + "_answers", expected["answers"]),
            expected.get(target + "_aliases"),
        )
        require(
            verdict["status"] == "passed",
            f"{case.id}: unexpected measurements or errors",
        )
        return len(observed)
    require(
        detail["transcript"] == expected.get(target + "_lines", expected["lines"]),
        f"{case.id}: transcript mismatch",
    )
    require(
        observed == ([{}] if case.outcome == "quantity" else [{"error": case.outcome}]),
        f"{case.id}: wrong operation result",
    )
    return 1


def runtime_evidence(report, packages, target, profile, captured, expected, files):
    public = report["distribution"]
    guarded = report["instrumented"]
    require(
        public["package"] == packages["distribution"]
        and public["instrumented"] is False,
        "distribution mismatch",
    )
    require(
        set(report["results"]) == set(public["cases"]) == set(captured),
        "wrong runtime fixture list",
    )
    if guarded is not None:
        require(
            guarded["package"] == packages["instrumented"]
            and guarded["instrumented"] is True
            and set(guarded["cases"]) == set(captured),
            "wrong guard package",
        )
        for run, flag in ((public, False), (guarded, True)):
            control = run["history"][-1]
            if target == "rust":
                require(
                    rust_build(run["history"][-2], "control", flag),
                    "wrong Rust control build",
                )
            require(
                run["control"] is True
                and control["stage"] == "control"
                and control["guard"] is flag,
                "missing interpreter control",
            )
            require(
                q.valid_control(target, control, flag), "invalid interpreter control"
            )
        if target == "rust":
            require(
                public["control_sha256"] != guarded["control_sha256"],
                "identical Rust controls",
            )
    counts = {}
    for case in q.cases():
        key = case.id
        result = report["results"][key]
        row = public["cases"][key]
        stage = case.expected_stage(profile)
        if stage != "runtime":
            require(
                result == row == {"status": "expected-rejection", "stage": stage}
                and (not guarded or guarded["cases"][key] == row)
                and captured[key]["status"] == "expected-rejection",
                f"{key}: rejection counted at wrong stage",
            )
            counts[key] = 0
            continue
        if key not in files:
            require(
                row["stage"] == "generate" and row["status"] == "failed",
                f"{key}: missing generation failure",
            )
            continue
        counts[key] = check_observation(
            case, profile, target, row, files[key], expected[key], False
        )
        require(result["behavior"] == "passed", f"{key}: behavior failed")
        if guarded:
            pair = guarded["cases"][key]
            check_observation(
                case, profile, target, pair, files[key], expected[key], True
            )
            require(
                q.disposition(row, pair, True) == ("passed", "passed"),
                "inconsistent guard behavior",
            )
            if profile != "legacy-script":
                require(
                    result["independence"] == result["status"] == "passed",
                    "incomplete independence",
                )
    return counts


def pins():
    return tomllib.loads(q.TOOLS.read_text(encoding="utf8"))


def review(root, job, profile, context, expected):
    target, stage, runtime = JOBS[job]
    folder = root / job / profile
    receipt = read(folder / "result.json")
    require(
        (receipt["job"], receipt["profile"]) == (job, profile), "job identity mismatch"
    )
    require(
        sha(folder / "check.log") == receipt["log"]
        and sha(folder / "report.json") == receipt["report"],
        "changed report or diagnostics",
    )
    report = read(folder / "report.json")
    bundle = root / "capture" / target / profile
    captured = q.verified_bundle(bundle)
    for row in captured.values():
        require(
            row["target"] == target
            and row["profile"] == profile
            and all(row[k] == v for k, v in context.items()),
            "capture identity mismatch",
        )
    require(
        report["revision"] == context["revision"]
        and report["policy_sha256"] == context["policy_sha256"]
        and report["profile"] == profile,
        "stale report",
    )
    package = package_path(root, target)
    packages = q.runtime_packages(package, next(iter(captured.values())))
    package_sha = packages["distribution"]["sha256"]
    files = {
        k: v["emitted_sha256"] for k, v in captured.items() if v["status"] == "captured"
    }
    skips = {
        k: v["status"] for k, v in captured.items() if v["status"] not in q.SUCCESS
    }
    result = dict(
        job=job,
        profile=profile,
        compiler=context["package_hashes"]["phs"],
        package=package_sha,
        files=files,
        status="passed",
    )
    if stage == "source":
        require(
            report["compiler_sha256"] == result["compiler"]
            and report.get("jar_sha256", report.get("package_sha256")) == package_sha,
            "wrong source compiler or package",
        )
        names = {captured[k]["output"].split("/")[-1]: v for k, v in files.items()}
        paths = {tuple(Path(k).parts[-5:]): v for k, v in report["files"].items()}
        wanted = {
            (target, profile, key, "1", Path(captured[key]["output"]).name): v
            for key, v in files.items()
        }
        require(
            len(names) == len(report["files"]) and paths == wanted,
            "wrong checked files",
        )
        result["tools"] = source_tools(target, report)
        q.verify_checks(target, report["checks"], names)
        require(report["source_status"] == "passed", "failed source checks")
        result["cases"] = {
            case.id: (0 if case.expected_stage(profile) != "runtime" else 1)
            for case in q.cases()
            if case.id not in skips
        }
    else:
        require(
            report["target"] == target
            and report["manifest_sha256"] == sha(package)
            and report["package_hashes"] == context["package_hashes"]
            and report["tools"] == context["tools"],
            "wrong runtime identity",
        )
        result["tools"] = runtime_tools(target, runtime, report)
        result["cases"] = runtime_evidence(
            report, packages, target, profile, captured, expected, files
        )
        if report["instrumented"]:
            result["instrumented_sha256"] = packages["instrumented"]["sha256"]
            if target == "rust":
                result["harness_sha256"] = packages["instrumented"]["harness"]["sha256"]
        if profile != "legacy-script" and not report["instrumented"]:
            result.update(
                status="blocked",
                reason=report.get("guard_error")
                or "missing paired interpreter evidence",
            )
    if skips:
        result.update(status="failed", reason=f"generation prevented {stage}: {skips}")
    elif result["status"] == "passed":
        require(
            (receipt["exit"] == 0 and report["status"] == "passed")
            or (
                stage == "runtime"
                and receipt["exit"] == 1
                and legacy_compatible(report)
            ),
            "job did not pass",
        )
    return result


def collect(root):
    root.mkdir(parents=True, exist_ok=True)
    output = root / "contract.json"
    write(output, dict(status="incomplete", reason="collection did not finish"))
    try:
        return collect_reports(root)
    except (
        OSError,
        KeyError,
        TypeError,
        ValueError,
        subprocess.SubprocessError,
    ) as exc:
        write(output, dict(status="incomplete", reason=str(exc)))
        print(exc, file=sys.stderr)
        return 1


def collect_reports(root):
    capture_dir = root / "capture"
    context = read(capture_dir / "parse.json")
    require(
        context.pop("guard_sha256") == sha(capture_dir / "guard.log"),
        "changed guard log",
    )
    require(
        "test static_generation_never_evaluates ... ok"
        in (capture_dir / "guard.log").read_text(encoding="utf8"),
        "missing interpreter trap",
    )
    require(
        context["revision"] == q.version("git", "rev-parse", "HEAD")
        and context["tools"] == pins()
        and context["policy_sha256"] == q.policy_hash()
        and context["package_hashes"]["Cargo.lock"] == sha(q.ROOT / "Cargo.lock"),
        "stale capture",
    )
    rows = [
        dict(
            job="parse-and-lower",
            status="passed",
            compiler=context["package_hashes"]["phs"],
            tools=pins(),
        )
    ]
    expected = tomllib.loads(q.EXPECTED.read_text(encoding="utf8"))
    for path in sorted(root.glob("*/*/result.json")):
        job, profile = path.parent.parent.name, path.parent.name
        try:
            rows.append(review(root, job, profile, context, expected))
        except (KeyError, ValueError, TypeError, IndexError, OSError) as exc:
            rows.append(
                dict(job=job, profile=profile, status="failed", reason=str(exc))
            )
    recorded = {(row["job"], row.get("profile")) for row in rows}
    missing = [
        dict(job=job, profile=profile)
        for job in JOBS
        for profile in POLICY["profiles"]
        if (job, profile) not in recorded
    ]
    status = q.aggregate(q.MANIFEST, rows)
    needs = json.loads(os.environ.get("CODEGEN_NEEDS", "{}"))
    if (
        "CODEGEN_NEEDS" in os.environ and set(needs) != {"parse", "packages", "verify"}
    ) or any(value["result"] != "success" for value in needs.values()):
        status = 1
    write(
        root / "contract.json",
        dict(
            context,
            status="incomplete" if status else "passed",
            jobs=rows,
            needs=needs,
            missing=missing,
        ),
    )
    return status


def matrix():
    include = []
    for job, (target, _, runtime) in JOBS.items():
        include.append(
            dict(
                job=job,
                package="web" if target in ("js", "ts") else target,
                python=runtime if target == "python" and runtime else pins()["python"],
                java=runtime if target == "java" and runtime else "21",
            )
        )
    return {"include": include}


def java_tools(directory):
    directory.mkdir(parents=True, exist_ok=True)
    config = tomllib.loads((q.JAVA_POLICY / "tools.toml").read_text(encoding="utf8"))
    for item in config.values():
        url = item["url"]
        with urllib.request.urlopen(url, timeout=90) as response:
            content = response.read()
        require(q.digest(content) == item["sha256"], "Java tool digest mismatch")
        (directory / url.rsplit("/", 1)[1]).write_bytes(content)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "action", choices=("capture", "check", "aggregate", "matrix", "java-tools")
    )
    parser.add_argument("--root", type=Path)
    parser.add_argument("--phs", type=Path, default=Path("target/debug/phs"))
    parser.add_argument("--job", choices=JOBS)
    parser.add_argument("--java-tools", default="target/codegen-java-tools")
    parser.add_argument("--java-runtime", default="java")
    parser.add_argument("--ruff", default="ruff")
    args = parser.parse_args()
    if args.action == "matrix":
        print(json.dumps(matrix(), separators=(",", ":")))
        return 0
    if args.action == "java-tools":
        return java_tools(Path(args.java_tools))
    if not args.root:
        parser.error("--root is required")
    root = args.root.resolve()
    if args.action == "capture":
        return capture(root, args.phs.resolve())
    if args.action == "check":
        if not args.job:
            parser.error("check requires --job")
        return run_job(root, args.job, args)
    return collect(root)


if __name__ == "__main__":
    sys.exit(main())
