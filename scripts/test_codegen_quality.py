"""Regression tests for the generated-file capture boundary."""

import json
import sys
import tempfile
import unittest
from pathlib import Path

import codegen_quality as quality


class CaptureTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.compiler = self.root / "compiler.py"
        self.case = quality.cases()[0]

    def capture(self, body):
        self.compiler.write_text(
            "import sys\nfrom pathlib import Path\nout = Path(sys.argv[-1])\n" + body,
            encoding="utf-8",
        )
        return quality.capture(
            (sys.executable, str(self.compiler)),
            self.case,
            "python",
            "legacy-script",
            self.root / "bundle",
        )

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
                "legacy-script",
                root,
            )
            record.update(
                policy_sha256=quality.policy_hash(),
                revision="a" * 40,
                compiler_version="phs 0.5.0 (aaaaaaa)",
                package_hashes={"phs": "b" * 64, "Cargo.lock": "c" * 64},
                tools=quality.tomllib.loads(quality.TOOLS.read_text(encoding="utf-8")),
            )
            path = root / "evidence.json"
            path.write_text(json.dumps(record), encoding="utf-8")
        quality.check(bundle, "source")
        record["revision"] = "d" * 40
        path.write_text(json.dumps(record), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "mixed"):
            quality.check(bundle, "runtime")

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
