"""Build relocatable codegen fixtures from this checkout. Never publish them."""

import argparse
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

from codegen_quality import ROOT, digest, version, FEATURE, guard_recipe


def run(*cmd, cwd=ROOT):
    subprocess.run(cmd, cwd=cwd, check=True)


def only(directory, pattern):
    (path,) = directory.glob(pattern)
    return path


def sha(path):
    return digest(path.read_bytes())


def build(kind, out, offline):
    out = out.resolve()
    out.mkdir(parents=True)
    flags = ["--offline"] if offline else []
    common = dict(
        revision=version("git", "rev-parse", "HEAD"),
        lock_sha256=sha(ROOT / "Cargo.lock"),
        toolchain=version("rustc", "--version") + "; " + version("cargo", "--version"),
        platform=platform.system() + "-" + platform.machine(),
        profile="release",
    )

    def row(target, file, config, recipe):
        return dict(
            file=file.relative_to(out).as_posix(),
            sha256=sha(file),
            recipe=recipe,
            build=dict(common, target=target, configuration_sha256=sha(ROOT / config)),
        )

    def save(target, distribution, instrumented):
        patch = out / "guard.diff"
        run(
            "git",
            "diff",
            "--abbrev=8",
            f"--output={patch}",
            "394a82d2b2e3ce9a396210bedc5a9cdfa10357a5",
            "b81809098d1ba8faf718a04c9c64a03ce842737c",
            "--",
            "physure-script/Cargo.toml",
            "physure-script/src/interpreter/mod.rs",
            "physure-script/src/interpreter/expressions.rs",
            "physure-script/src/interpreter/statements.rs",
        )
        instrumented["instrumentation"] = dict(file=patch.name, sha256=sha(patch))
        (out / f"{target}.json").write_text(
            json.dumps(
                dict(distribution=distribution, instrumented=instrumented), indent=2
            )
            + "\n",
            encoding="utf8",
        )

    if kind == "rust":
        cmd = ["cargo", "package", "--locked", *flags, "--no-verify", "-p", "physure"]
        run(*cmd)
        common["profile"] = "source"
        file = (
            ROOT
            / "target/package"
            / (
                "physure-"
                + version("cargo", "pkgid", "-p", "physure").split("@")[-1]
                + ".crate"
            )
        )
        shutil.copyfile(file, out / file.name)
        # The published core contains no interpreter. Attach the same interpreter
        # source to both test consumers, and arm it only for the second build.
        harness = out / "interpreter.tar"
        run(
            "git",
            "archive",
            "--format=tar",
            "--prefix=guard/",
            f"--output={harness}",
            common["revision"],
            "Cargo.toml",
            "Cargo.lock",
            "physure-script/Cargo.toml",
            "physure-script/src",
        )
        public = row(kind, out / file.name, "physure-core/Cargo.toml", cmd)
        public["harness"] = dict(file=harness.name, sha256=sha(harness))
        save(kind, public, dict(public, recipe=guard_recipe(kind, cmd)))
    elif kind == "python":
        common["toolchain"] += (
            "; " + version("maturin", "--version") + "; " + platform.python_version()
        )
        wheels = []
        for folder, features in [
            ("dist", "pyo3/extension-module"),
            ("instrumented", "pyo3/extension-module,physure-script/codegen-guard"),
        ]:
            cmd = [
                "maturin",
                "build",
                *flags,
                "--locked",
                "--release",
                "--manifest-path",
                "physure-python/Cargo.toml",
                "--interpreter",
                sys.executable,
                "--features",
                features,
            ]
            run(*cmd, "--out", out / folder)
            wheels.append(
                row(
                    kind,
                    only(out / folder, "*.whl"),
                    "physure-python/pyproject.toml",
                    cmd,
                )
            )
        save(kind, *wheels)
    elif kind == "java":
        common["toolchain"] += "; " + version("javac", "-version")
        cmd = ["cargo", "build", "--locked", *flags, "--release", "-p", "physure-java"]
        library, stage = {
            "Linux": ("libphysure_java.so", "linux/amd64"),
            "Windows": ("physure_java.dll", "windows/amd64"),
        }[platform.system()]
        jars = []
        for guarded in (False, True):
            dest_dir = out / "instrumented" if guarded else out
            dest_dir.mkdir(exist_ok=True)
            build_cmd = cmd + (["--features", FEATURE] if guarded else [])
            run(*build_cmd)
            with tempfile.TemporaryDirectory() as tmp:
                work = Path(tmp)
                shutil.copyfile(ROOT / "physure-java/pom.xml", work / "pom.xml")
                shutil.copytree(
                    ROOT / "physure-java/src/main",
                    work / "src/main",
                    ignore=shutil.ignore_patterns("natives"),
                )
                dest = work / "src/main/resources/natives" / stage
                dest.mkdir(parents=True)
                shutil.copyfile(ROOT / "target/release" / library, dest / library)
                mvn = [
                    shutil.which("mvn.cmd" if os.name == "nt" else "mvn"),
                    "-B",
                    *flags,
                    "-DskipTests",
                    "-Dmaven.javadoc.skip=true",
                    "package",
                ]
                run(*mvn, cwd=work)
                project = ET.parse(work / "pom.xml")
                artifact = project.findtext("{*}artifactId")
                release = project.findtext("{*}version")
                jar = work / "target" / f"{artifact}-{release}.jar"
                shutil.copyfile(jar, dest_dir / jar.name)
                jars.append(
                    row(
                        kind,
                        dest_dir / jar.name,
                        "physure-java/pom.xml",
                        [" ".join(build_cmd), stage, " ".join(mvn)],
                    )
                )
        save(kind, *jars)
    else:
        common["toolchain"] += (
            "; "
            + version("node", "--version")
            + "; "
            + version("wasm-pack", "--version")
        )
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp)
            shutil.copyfile(ROOT / "physure-wasm/package.json", work / "package.json")
            archives = {target: [] for target in ("js", "ts")}
            for guarded in (False, True):
                dest_dir = out / "instrumented" if guarded else out
                dest_dir.mkdir(exist_ok=True)
                recipe = []
                for mode, folder in [
                    ("nodejs", "pkg-node"),
                    ("bundler", "pkg-bundler"),
                ]:
                    cmd = [
                        "wasm-pack",
                        "build",
                        "physure-wasm",
                        "--target",
                        mode,
                        "--no-opt",
                        "--out-dir",
                        str(work / folder),
                        "--",
                        "--locked",
                        *flags,
                    ]
                    if guarded:
                        cmd.extend(["--features", FEATURE])
                    run(*cmd)
                    (work / folder / ".gitignore").unlink(missing_ok=True)
                    recipe.append(" ".join(cmd))
                npm = (
                    ["node", os.environ["NPM_CLI_JS"]]
                    if "NPM_CLI_JS" in os.environ
                    else [shutil.which("npm.cmd" if os.name == "nt" else "npm")]
                )
                run(
                    *npm,
                    "pack",
                    "--offline",
                    "--ignore-scripts",
                    "--pack-destination",
                    dest_dir,
                    cwd=work,
                )
                for target in archives:
                    archives[target].append(
                        row(
                            target,
                            only(dest_dir, "*.tgz"),
                            "physure-wasm/package.json",
                            recipe + ["npm pack --offline --ignore-scripts"],
                        )
                    )
            for target, pair in archives.items():
                save(target, *pair)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kind", choices=["rust", "python", "java", "web"])
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--offline", action="store_true")
    args = parser.parse_args()
    build(args.kind, args.root / ("pkg-" + args.kind), args.offline)
