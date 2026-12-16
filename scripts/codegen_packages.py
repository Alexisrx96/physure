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

from codegen_quality import ROOT, digest, version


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

    def save(target, distribution, **extra):
        (out / f"{target}.json").write_text(
            json.dumps(dict(distribution=distribution, **extra), indent=2) + "\n",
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
        save(kind, row(kind, out / file.name, "physure-core/Cargo.toml", cmd))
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
        patch = out / "guard.diff"
        run(
            "git",
            "diff",
            "--abbrev=8",
            f"--output={patch}",
            "394a82d2b2e3ce9a396210bedc5a9cdfa10357a5",
            "aefe5c22793081d8e06dde55db7345103ae51759",
            "--",
            "physure-script/Cargo.toml",
            "physure-script/src/interpreter/expressions.rs",
            "physure-script/src/interpreter/statements.rs",
        )
        wheels[1]["instrumentation"] = dict(file=patch.name, sha256=sha(patch))
        save(kind, wheels[0], instrumented=wheels[1])
    elif kind == "java":
        common["toolchain"] += "; " + version("javac", "-version")
        cmd = ["cargo", "build", "--locked", *flags, "--release", "-p", "physure-java"]
        run(*cmd)
        library, stage = {
            "Linux": ("libphysure_java.so", "linux/amd64"),
            "Windows": ("physure_java.dll", "windows/amd64"),
        }[platform.system()]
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
            shutil.copyfile(jar, out / jar.name)
            save(
                kind,
                row(
                    kind,
                    out / jar.name,
                    "physure-java/pom.xml",
                    [" ".join(cmd), stage, " ".join(mvn)],
                ),
            )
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
            recipe = []
            for mode, folder in [("nodejs", "pkg-node"), ("bundler", "pkg-bundler")]:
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
                out,
                cwd=work,
            )
            for target in ("js", "ts"):
                save(
                    target,
                    row(
                        target,
                        only(out, "*.tgz"),
                        "physure-wasm/package.json",
                        recipe + ["npm pack --offline --ignore-scripts"],
                    ),
                )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kind", choices=["rust", "python", "java", "web"])
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--offline", action="store_true")
    args = parser.parse_args()
    build(args.kind, args.root / ("pkg-" + args.kind), args.offline)
