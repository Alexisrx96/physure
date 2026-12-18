"""Regression tests for the generated-file capture boundary."""

import json
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import codegen_quality as quality


def build_identity():
    return dict(
        policy_sha256=quality.policy_hash(),
        revision="a" * 40,
        compiler_version="phs 0.5.0 (aaaaaaa)",
        package_hashes={"phs": "b" * 64, "Cargo.lock": "c" * 64},
        tools=quality.tomllib.loads(quality.TOOLS.read_text(encoding="utf-8")),
    )


class AggregateTests(unittest.TestCase):
    def setUp(self):
        self.scratch = tempfile.TemporaryDirectory()
        self.addCleanup(self.scratch.cleanup)
        self.manifest = Path(self.scratch.name) / "manifest.toml"
        self.manifest.write_text(
            'targets = ["js","ts"]\nprofiles = ["callable"]\n'
            '[runtime_versions]\njs = ["24"]\nts = ["24"]\n'
            '[[case]]\nid = "distance"\nstage = "runtime"\nvariants = [[1],[2]]\n'
            '[[case]]\nid = "syntax"\nstage = "parse"\nvariants = []\n',
            encoding="utf8",
        )
        self.rows = [
            dict(
                job="parse-and-lower",
                status="passed",
                tools={"cargo": "1.97.1"},
                compiler="a" * 64,
            )
        ]
        for job in ["source-js", "source-ts", "runtime-js-24", "runtime-ts-24"]:
            self.rows.append(
                dict(
                    job=job,
                    profile="callable",
                    status="passed",
                    compiler="a" * 64,
                    package="b" * 64,
                    tools={"node": "v24.16.0"},
                    files={"distance": "c" * 64},
                    cases={
                        "distance": 2 if job.startswith("runtime-") else 1,
                        "syntax": 0,
                    },
                )
            )

    def test_aggregate_rejects_incomplete_run(self):

        self.assertEqual(quality.aggregate(self.manifest, self.rows), 0)
        for name, rows in {
            "missing TS": self.rows[:-1],
            "duplicate": self.rows + [self.rows[-1]],
            "wrong package": self.rows[:-1] + [dict(self.rows[-1], package="d" * 64)],
            "changed after lint": self.rows[:-1]
            + [dict(self.rows[-1], files={"distance": "e" * 64})],
            "missing tool": self.rows[:-1] + [dict(self.rows[-1], tools={})],
            "skipped": self.rows[:-1] + [dict(self.rows[-1], status="skipped")],
            "unsupported": self.rows[:-1] + [dict(self.rows[-1], status="unsupported")],
            "variant": self.rows[:-1]
            + [dict(self.rows[-1], cases={"distance": 1, "syntax": 0})],
            "missing syntax": self.rows[:-1]
            + [dict(self.rows[-1], cases={"distance": 2})],
            "foreign compiler": self.rows[:-1]
            + [dict(self.rows[-1], compiler="d" * 64)],
            "missing parser": self.rows[1:],
            "unexpected version": self.rows
            + [dict(self.rows[-1], job="runtime-ts-18")],
        }.items():
            with self.subTest(name):
                self.assertNotEqual(quality.aggregate(self.manifest, rows), 0)

    def test_wrong_negative_control_does_not_count(self):

        checks = {
            key: dict(passed=True, diagnostic="", exit=0)
            for key in ("lint", "format", "compile", "snapshots")
        }
        checks["unused_import"] = dict(
            exit=1, passed=True, diagnostic="Unused.py:1:8: F401 unused import"
        )
        quality.verify_checks("python", checks, [])
        for invalid in (
            dict(exit=1, passed=True, diagnostic="E501 line too long"),
            dict(exit=0, passed=True, diagnostic="F401"),
        ):
            with self.assertRaises(ValueError):
                quality.verify_checks("python", dict(checks, unused_import=invalid), [])

    def test_legacy_compatibility_never_counts_as_independence(self):
        import codegen_ci as ci

        report = {
            "profile": "legacy-script",
            "status": "blocked",
            "results": {
                "distance": dict(
                    behavior="passed", independence="blocked", status="blocked"
                ),
                "syntax": dict(status="expected-rejection", stage="parse"),
            },
        }
        self.assertTrue(ci.legacy_compatible(report))
        self.assertFalse(ci.legacy_compatible(dict(report, profile="static-script")))
        self.assertFalse(ci.legacy_compatible(dict(report, profile="callable")))
        report["results"]["distance"]["behavior"] = "failed"
        self.assertFalse(ci.legacy_compatible(report))

    def test_missing_parser_leaves_an_incomplete_contract(self):
        import codegen_ci as ci

        root = Path(self.scratch.name)
        (root / "contract.json").write_text('{"status":"passed"}')
        self.assertNotEqual(ci.collect(root), 0)
        self.assertEqual(ci.read(root / "contract.json")["status"], "incomplete")

    def test_runtime_rechecks_inputs_and_measurements(self):
        import codegen_ci as ci

        case = next(c for c in quality.cases() if c.id == "distance")
        answers = [
            dict(value="600", uncertainty="0", unit="m"),
            dict(value="300", uncertainty="0", unit="m"),
        ]
        row = dict(
            status="passed",
            stage="runtime",
            emitted_sha256="a" * 64,
            artifact_sha256="a" * 64,
            history=[dict(stage="runtime", guard=False, stderr="")],
            inputs=case.variants,
            observations=answers,
        )

        def check(data):
            return ci.check_observation(
                case, "callable", "ts", data, "a" * 64, dict(answers=answers), False
            )

        self.assertEqual(check(row), 2)
        for change in (
            dict(inputs=case.variants[::-1]),
            dict(observations=answers[:1]),
            dict(observations=answers[::-1]),
            dict(artifact_sha256="b" * 64),
        ):
            with self.assertRaises(ValueError):
                check(dict(row, **change))


class WebSourceTests(unittest.TestCase):
    def test_pow_control_requires_the_only_error_at_the_string_argument(self):
        correct = "negative.mts(3,7): error TS2345: Argument of type 'string' is not assignable to parameter of type 'number'."
        self.assertTrue(quality.pow_diagnostic(correct))
        for other in (
            "",
            correct.replace("3,7", "3,1"),
            correct.replace("TS2345", "TS2307"),
            correct + "\nother.mts(1,1): error TS2307: Cannot find module 'physure'.",
        ):
            self.assertFalse(quality.pow_diagnostic(other))

    @unittest.skipUnless(os.getenv("PHYSURE_NPM_PACKAGE"), "requires packed physure")
    def test_web_controls_against_public_exports(self):
        package = Path(os.environ["PHYSURE_NPM_PACKAGE"])
        for target, rule in (
            ("js", "no-var"),
            ("ts", "@typescript-eslint/no-explicit-any"),
        ):
            sources = sorted(
                (quality.POLICY / "golden" / target / "callable").glob("*")
            )
            self.assertEqual(len(sources), 8)
            report = quality.web_source(sources, "callable", target, package)
            self.assertEqual(report["status"], "passed", report)
            self.assertIn(rule, report["checks"]["lint-control"]["diagnostic"])
            if target == "ts":
                self.assertTrue(report["checks"]["typecheck"]["passed"])
                self.assertIn("TS2345", report["checks"]["pow-control"]["diagnostic"])


class CaptureTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.compiler = self.root / "compiler.py"
        self.case = quality.cases()[0]

    def capture(self, body, profile="legacy-script"):
        self.compiler.write_text(
            "import sys\nfrom pathlib import Path\nout = Path(sys.argv[-1])\n"
            "if '--help' in sys.argv: print('--static --legacy'); sys.exit(0)\n"
            "profile = 'legacy-script' if '--legacy' in sys.argv else 'default-script'\n"
            "print('Generated profile: ' + profile)\n" + body,
            encoding="utf-8",
        )
        return quality.capture(
            (sys.executable, str(self.compiler)),
            self.case,
            "python",
            profile,
            self.root / "bundle",
        )

    def test_default_does_not_send_flags_or_accept_eager_failure(self):
        self.case = next(case for case in quality.cases() if case.id == "assertion")
        self.assertEqual(
            self.capture(
                "print('Transpilation error: Codegen error: assert failed: runtime-sentinel', file=sys.stderr); sys.exit(1)",
                "default-script",
            )["status"],
            "compiler-error",
        )

    def test_default_cannot_be_relabelled_legacy(self):
        record = self.capture("out.write_bytes(b'value = 2\\n')", "default-script")
        self.assertEqual(record["status"], "captured")
        quality.verify(self.root / "bundle", record)
        command = record["stages"][0]["command"]
        self.assertNotIn("--static", command)
        self.assertNotIn("--legacy", command)
        command.insert(-4, "--legacy")
        with self.assertRaisesRegex(ValueError, "command"):
            quality.verify(self.root / "bundle", record)

    def test_legacy_refusal_requires_exact_diagnostic_both_times(self):
        self.case = next(case for case in quality.cases() if case.id == "mismatch")
        error = (
            "Transpilation error: Codegen error: Unit mismatch: expected 'P', got 'St'"
        )
        record = self.capture(f"print({error!r}, file=sys.stderr); sys.exit(1)")
        self.assertEqual(record["status"], "expected-rejection")
        self.assertEqual(record["expected_stage"], "generate")
        quality.verify(self.root / "bundle", record)
        (self.root / "bundle/2/stderr.log").write_text("other error", encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "rejection"):
            quality.verify(self.root / "bundle", record)

    def test_exit_zero_requires_output(self):
        self.assertEqual(self.capture("pass")["status"], "missing-output")

    def test_failed_compiler_cannot_reuse_stale_output(self):
        first = self.capture("out.write_bytes(b'old\\n')")
        self.assertEqual(first["status"], "captured")
        with self.assertRaises(FileExistsError):
            self.capture("sys.exit(1)")
        other = self.root / "failure"
        other.mkdir()
        self.root = other
        result = self.capture("out.write_bytes(b'stale\\n'); sys.exit(1)")
        self.assertEqual(result["status"], "compiler-error")
        self.assertIsNone(result["emitted_sha256"])

    def test_distinct_workdirs_and_identical_file_names(self):
        result = self.capture("out.write_bytes((str(Path.cwd()) + '\\n').encode())")
        self.assertEqual(result["status"], "nondeterministic")

    def test_mutation_is_detected(self):
        result = self.capture("out.write_bytes(b'x = 2\\n')")
        bundle = self.root / "bundle"
        quality.verify(bundle, result)
        (bundle / result["output"]).write_bytes(b"x = 3\n")
        with self.assertRaisesRegex(ValueError, "digest"):
            quality.verify(bundle, result)

    def test_output_path_is_part_of_the_evidence(self):
        result = self.capture("out.write_bytes(b'x = 2\\n')")
        result["output"] = "../../" + Path(result["output"]).name
        with self.assertRaisesRegex(ValueError, "path"):
            quality.verify(self.root / "bundle", result)

    def test_rejection_cannot_include_an_output(self):
        self.case = next(case for case in quality.cases() if case.id == "syntax")
        result = self.capture(
            "print(\"Error parsing script 'input.phs': Parse error:  --> 1:13\", file=sys.stderr); sys.exit(1)"
        )
        (self.root / "bundle/1/Syntax.py").write_bytes(b"leftover\n")
        with self.assertRaisesRegex(ValueError, "rejection"):
            quality.verify(self.root / "bundle", result)

    def test_mixed_bundle_cannot_pass(self):
        self.compiler.write_text(
            "import sys\nfrom pathlib import Path\n"
            "if '--help' in sys.argv: print('--static --legacy'); sys.exit(0)\n"
            "print('Generated profile: default-script')\n"
            "if Path('input.phs').read_text().strip() == 'result = 1 +':\n"
            "    print(\"Error parsing script 'input.phs': Parse error:  --> 1:13\", file=sys.stderr)\n"
            "    sys.exit(1)\n"
            "Path(sys.argv[-1]).write_bytes(b'output\\n')\n",
            encoding="utf-8",
        )
        bundle = self.root / "bundle"
        for case in quality.cases():
            root = bundle / case.id
            record = quality.capture(
                (sys.executable, str(self.compiler)),
                case,
                "python",
                "default-script",
                root,
            )
            record.update(build_identity())
            path = root / "evidence.json"
            path.write_text(json.dumps(record), encoding="utf-8")
        self.assertEqual(len(quality.verified_bundle(bundle)), len(quality.cases()))
        with patch.object(quality, "version", return_value="ruff 0.0.0"):
            with self.assertRaisesRegex(ValueError, "expected ruff"):
                quality.check(bundle, "source")
        record["revision"] = "d" * 40
        path.write_text(json.dumps(record), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "mixed"):
            quality.check(bundle, "runtime")
        report = bundle / "runtime.json"
        report.write_text(json.dumps({"status": "passed"}), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "mixed"):
            quality.check_runtime(bundle, self.root / "artifacts.json")
        self.assertEqual(json.loads(report.read_text())["status"], "blocked")

    def test_empty_bundle_fails(self):
        with self.assertRaisesRegex(ValueError, "empty"):
            quality.check(self.root, "source")

    def test_invalid_bytes_do_not_pass(self):
        for index, content in enumerate([b"", b"a\r\n", b"a", b"\xff\n"]):
            with self.subTest(content=content):
                self.root = self.compiler.parent / str(index)
                result = self.capture(f"out.write_bytes({content!r})")
                self.assertEqual(result["status"], "invalid-output")

    def test_matching_words_at_wrong_stage_are_not_expected(self):
        self.case = next(case for case in quality.cases() if case.id == "syntax")
        result = self.capture(
            "print('Transpilation error: Error parsing script', file=sys.stderr); sys.exit(1)"
        )
        self.assertEqual(result["status"], "compiler-error")

    def test_expected_syntax_error_has_no_output(self):
        self.case = next(case for case in quality.cases() if case.id == "syntax")
        result = self.capture(
            "print(\"Error parsing script 'input.phs': Parse error:  --> 1:13\", file=sys.stderr); sys.exit(1)"
        )
        self.assertEqual(result["status"], "expected-rejection")
        self.assertIsNone(result["emitted_sha256"])

    def test_wrong_parser_diagnostic_is_not_expected(self):
        self.case = next(case for case in quality.cases() if case.id == "syntax")
        result = self.capture(
            "print(\"Error parsing script 'input.phs': unrelated\", file=sys.stderr); sys.exit(1)"
        )
        self.assertEqual(result["status"], "compiler-error")

    def test_compiler_revision_must_match(self):
        quality.verify_version("phs 0.5.0 (1234567)", "1234567" + "a" * 33)
        for version in ("phs 0.5.0 (abc1234)", "phs 0.5.0", "phs 0.5.0 (unknown)"):
            with self.assertRaisesRegex(ValueError, "revision"):
                quality.verify_version(version, "1234567" + "a" * 33)

    def test_missing_compiler_is_blocked(self):
        result = quality.capture(
            self.root / "absent",
            self.case,
            "python",
            "legacy-script",
            self.root / "bundle",
        )
        self.assertEqual(result["status"], "blocked")

    def test_static_profile_cannot_pass_via_ignored_flags(self):
        result = quality.capture(
            Path(sys.executable),
            self.case,
            "python",
            "static-script",
            self.root / "bundle",
        )
        self.assertEqual(result["status"], "unsupported")


class JavaSourceTests(unittest.TestCase):
    def test_modified_tool_is_rejected_before_invocation(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "google-java-format-1.25.2-all-deps.jar"
            path.write_bytes(b"not the pinned formatter")
            with self.assertRaisesRegex(ValueError, "digest"):
                quality.java_tools(Path(tmp))

    @unittest.skipUnless(
        os.getenv("PHYSURE_JAVA_JAR"), "requires packaged Java artifacts"
    )
    def test_detects_redundant_import_and_compiles_valid_source(self):
        jar = Path(os.environ["PHYSURE_JAVA_JAR"])
        tools = Path(os.environ["PHYSURE_JAVA_TOOLS"])
        with tempfile.TemporaryDirectory() as tmp:
            source = Path(tmp) / "Velocity.java"
            code = (
                "import com.physure.Quantity;\n\n"
                "public class Velocity {\n"
                "    public static Quantity speed() {\n"
                '        return Quantity.of(72, "km/h");\n'
                "    }\n}\n"
            )
            source.write_text(code, encoding="utf-8", newline="\n")
            report = quality.java_source([source], jar, tools)
            self.assertEqual(report["status"], "passed", report)
            self.assertEqual(
                set(report["checks"]), {"format", "lint", "compile", "unused_import"}
            )
            self.assertFalse(source.with_suffix(".class").exists())
            altered = "import com.physure.PhyEquation;\n" + code
            source.write_text(altered, encoding="utf-8", newline="\n")
            report = quality.java_source([source], jar, tools)
            self.assertEqual(report["status"], "failed")
            self.assertIn("UnusedImports", report["checks"]["lint"]["diagnostic"])
            self.assertEqual(source.read_bytes(), altered.encode())

    @unittest.skipUnless(
        os.getenv("PHYSURE_JAVA_JAR"), "requires packaged Java artifacts"
    )
    def test_source_pass_cannot_hide_generation_failures(self):
        jar = Path(os.environ["PHYSURE_JAVA_JAR"])
        tools = Path(os.environ["PHYSURE_JAVA_TOOLS"])
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            producer = root / "producer.py"
            # Match the compiler's LF output even on a CRLF checkout.
            golden = quality.POLICY / "golden/java/script/Velocity.java"
            velocity = golden.read_text(encoding="utf-8").encode("utf-8")
            producer.write_text(
                "import sys\nfrom pathlib import Path\n"
                "out = Path(sys.argv[-1])\n"
                "if '--help' in sys.argv: print('--static --legacy'); sys.exit(0)\n"
                "print('Generated profile: legacy-script')\n"
                "if out.stem != 'Velocity': sys.exit(1)\n"
                f"out.write_bytes({velocity!r})\n",
                encoding="utf-8",
            )
            for case in quality.cases():
                record = quality.capture(
                    (sys.executable, str(producer)),
                    case,
                    "java",
                    "legacy-script",
                    root / case.id,
                )
                record.update(build_identity())
                (root / case.id / "evidence.json").write_text(
                    json.dumps(record), encoding="utf-8"
                )
            with self.assertRaisesRegex(ValueError, "compiler-error"):
                quality.check(root, "source", jar, tools)
            report = json.loads((root / "java-source.json").read_text(encoding="utf-8"))
            self.assertEqual(report["status"], "failed")
            self.assertEqual(report["source_status"], "passed")
            self.assertEqual(len(report["files"]), 1)
            self.assertEqual(
                len(report["generation_failures"]), len(quality.cases()) - 1
            )


class RuntimeTests(unittest.TestCase):
    def test_runtime_evidence(self):
        expected = [
            {"value": "600", "uncertainty": "0", "unit": "m"},
            {"value": "300", "uncertainty": "0", "unit": "m"},
        ]

        def evaluate(rows, answers=expected):
            return quality.judge("runtime", rows, answers)["status"]

        self.assertEqual(evaluate(expected), "passed")
        for replacement in [
            {"value": "600", "unit": "m"},
            dict(expected[0], uncertainty="1e-40"),
            dict(expected[0], uncertainty="-0.1"),
            dict(expected[0], value="Infinity"),
            dict(expected[0], value="NaN"),
            dict(expected[0], unit="km"),
            dict(expected[0], value=600),
        ]:
            with self.subTest(replacement=replacement):
                self.assertEqual(evaluate([replacement, expected[1]]), "failed")
        self.assertEqual(evaluate(expected[:1]), "failed")
        self.assertEqual(evaluate(expected + expected[:1]), "failed")
        self.assertEqual(evaluate([expected[0]] * 2), "failed")
        errors = [{"error": "unit_mismatch"}]
        self.assertEqual(quality.judge("compile", errors, errors)["status"], "failed")
        self.assertEqual(evaluate(errors, errors), "passed")
        self.assertEqual(evaluate([{"gap": "ValueError"}], errors), "blocked")
        self.assertEqual(evaluate([{"error": "assertion_failed"}], errors), "failed")
        energy = [{"value": "9", "uncertainty": "1.2816005617976298", "unit": "J"}]
        self.assertEqual(
            evaluate([dict(energy[0], uncertainty="1.28")], energy), "failed"
        )
        self.assertEqual(evaluate([dict(energy[0], unit="kg·m²/s²")], energy), "failed")

    def test_runtime_package_identity(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            package = root / "package.whl"
            package.write_bytes(b"wrong wheel")
            manifest = root / "artifacts.json"
            build = {
                "revision": "a" * 40,
                "target": "python",
                "lock_sha256": "c" * 64,
                "toolchain": "rustc 1.97.1",
                "configuration_sha256": "c" * 64,
                "profile": "release",
                "platform": "test",
            }
            row = {
                "build": build,
                "file": package.name,
                "sha256": "d" * 64,
                "recipe": ["build"],
            }
            manifest.write_text(json.dumps({"distribution": row}), encoding="utf-8")
            identity = dict(build_identity(), target="python")
            with self.assertRaisesRegex(ValueError, "package digest"):
                quality.runtime_packages(manifest, identity)
            row["sha256"] = quality.digest(package.read_bytes())
            row["build"]["revision"] = "e" * 40
            manifest.write_text(json.dumps({"distribution": row}), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "identity"):
                quality.runtime_packages(manifest, identity)

    def test_only_reviewed_instrumentation_is_eligible(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            manifest = root / "artifacts.json"
            package = root / "public.whl"
            package.write_bytes(b"public")
            other = root / "instrumented.whl"
            other.write_bytes(b"other")
            patch = root / "guard.diff"
            patch.write_bytes(b"unreviewed changes")
            identity = dict(build_identity(), target="python")
            build = {
                "revision": identity["revision"],
                "target": "python",
                "lock_sha256": identity["package_hashes"]["Cargo.lock"],
                "configuration_sha256": quality.digest(
                    (quality.ROOT / "physure-python/pyproject.toml").read_bytes()
                ),
                "toolchain": "rustc",
                "profile": "release",
                "platform": "test",
            }
            public = dict(
                build=build,
                file=package.name,
                sha256=quality.digest(package.read_bytes()),
                recipe=["maturin", "build", "--features", "pyo3/extension-module"],
            )
            guarded = dict(
                public,
                file=other.name,
                sha256=quality.digest(other.read_bytes()),
                recipe=public["recipe"][:-1]
                + ["pyo3/extension-module,physure-script/codegen-guard"],
                instrumentation=dict(
                    file=patch.name, sha256=quality.digest(patch.read_bytes())
                ),
            )
            manifest.write_text(
                json.dumps(dict(distribution=public, instrumented=guarded))
            )
            packages = quality.runtime_packages(manifest, identity)
            self.assertEqual(packages["distribution"], public)
            self.assertNotIn("instrumented", packages)
            self.assertIn("instrumentation", packages["guard_error"])
            guarded["build"] = dict(build, profile="debug")
            manifest.write_text(
                json.dumps(dict(distribution=public, instrumented=guarded))
            )
            self.assertIn(
                "identity", quality.runtime_packages(manifest, identity)["guard_error"]
            )

    def test_independence_requires_a_matched_control(self):
        passed = {"status": "passed", "observations": [{"value": "1"}]}
        failed = {"status": "failed"}
        self.assertEqual(
            quality.disposition(passed, None, None), ("blocked", "blocked")
        )
        self.assertEqual(quality.disposition(failed, None, None), ("blocked", "failed"))
        self.assertEqual(
            quality.disposition(passed, passed, False), ("failed", "failed")
        )
        self.assertEqual(
            quality.disposition(passed, passed, True), ("passed", "passed")
        )
        different = dict(passed, observations=[{"value": "2"}])
        self.assertEqual(
            quality.disposition(passed, different, True), ("failed", "failed")
        )


class InterpreterControls(unittest.TestCase):
    def test_guard_needs_exact_signal_for_this_runtime(self):
        for target, code in [
            ("java", 86),
            ("rust", 86),
            ("js", 1),
            ("ts", 1),
            ("python", 1),
        ]:
            control = dict(
                stage="control",
                guard=True,
                exit=code,
                stdout="",
                stderr="interpreter entry forbidden: statements",
                stderr_truncated=False,
                stdout_truncated=False,
            )
            self.assertTrue(quality.valid_control(target, control, True))
            for change in [
                dict(exit=0),
                dict(exit=2),
                dict(guard=False),
                dict(stderr="panic"),
                dict(stderr_truncated=True),
                dict(stdout="delegation completed"),
            ]:
                self.assertFalse(
                    quality.valid_control(target, dict(control, **change), True)
                )
            public = dict(
                control, guard=False, exit=0, stdout="delegation completed\n", stderr=""
            )
            self.assertTrue(quality.valid_control(target, public, False))
            self.assertFalse(
                quality.valid_control(target, dict(public, stderr="other error"), False)
            )

    def test_recipe_is_specific_to_the_binding(self):
        for target in ("rust", "java", "js", "ts", "python"):
            public = (
                ["build", "--features", "pyo3/extension-module"]
                if target == "python"
                else ["build"]
            )
            guarded = quality.guard_recipe(target, public)
            self.assertNotEqual(guarded, public)
            self.assertIn("physure-script/codegen-guard", " ".join(guarded))

    def test_rust_measurement_needs_the_same_guard_feature_as_its_control(self):
        from codegen_ci import rust_build

        command = ["cargo", "build", "--offline", "--locked", "--bin", "Distance"]
        record = {"exit": 0, "stage": "compile", "command": command}
        assert rust_build(record, "Distance", False)
        assert not rust_build(record, "Distance", True)
        command.extend(["--features", "physure-script/codegen-guard"])
        assert rust_build(record, "Distance", True)
        assert not rust_build(record, "Distance", False)
        assert not rust_build(record, "control", True)
        assert not rust_build(dict(record, exit=1), "Distance", True)

    def test_swallowed_interpreter_entry_fails_despite_correct_output(self):
        case = next(c for c in quality.cases() if c.id == "distance")
        values = [
            dict(value=value, unit="m", uncertainty="0") for value in ("600", "300")
        ]
        runtime = dict(
            exit=0,
            stdout=json.dumps(dict(observations=values)),
            stderr="interpreter entry forbidden: statements",
            stdout_truncated=False,
            stderr_truncated=False,
        )
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp) / "runtime"
            work.mkdir()
            source = Path(tmp) / "Distance.mjs"
            source.write_text(
                'import {UnitRegistry} from "physure";\n'
                "export function distance(speed,time) {\n"
                '  try { new UnitRegistry().evaluate("1 + 1"); } catch {}\n'
                '  return speed.multiply(time).convertTo("m");\n}\n',
                encoding="utf8",
            )
            # Model Node after the caller caught the trap and exited successfully.
            with patch.object(quality, "launch", side_effect=[{}, runtime]):
                guarded = quality.run_case(
                    case, source, "js", "callable", work, dict(answers=values), True
                )
        self.assertTrue(guarded["guard_hit"])
        public = dict(status="passed", observations=values)
        self.assertEqual(
            quality.disposition(public, guarded, True), ("failed", "failed")
        )
