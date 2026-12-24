#!/usr/bin/env python3
"""Independent high-precision analytical reference checks for PHS outputs."""

from __future__ import annotations

import argparse
from decimal import Decimal, localcontext
import json
import math
from pathlib import Path
import subprocess
import sys
import tempfile

REL_TOL = 1e-12
ABS_TOL = 1e-12


def fail(msg: str) -> None:
    print(f"FAIL: {msg}", file=sys.stderr)
    raise SystemExit(1)


def check_close(label: str, actual: object, expected: Decimal) -> None:
    if not isinstance(actual, (int, float)) or isinstance(actual, bool):
        fail(f"{label}: non-numeric value {actual!r}")
    val = float(actual)
    if not math.isfinite(val):
        fail(f"{label}: non-finite value {val!r}")
    ref = float(expected)
    if not math.isfinite(ref):
        fail(f"{label}: non-finite reference {expected}")
    diff = abs(val - ref)
    limit = max(ABS_TOL, REL_TOL * max(abs(val), abs(ref)))
    if diff > limit:
        fail(f"{label}: got {val:.17g}, expected {ref:.17g} (diff={diff:.3e} > {limit:.3e})")


def find_phs_binary(explicit: str | None) -> Path:
    if explicit:
        path = Path(explicit)
        if not path.is_file():
            fail(f"PHS binary not found: {path}")
        return path
    name = "phs.exe" if sys.platform == "win32" else "phs"
    path = Path("target") / "debug" / name
    if not path.is_file():
        fail(f"PHS binary not found: {path}")
    return path


def run_report(phs_bin: Path, input_phs: Path) -> dict:
    with tempfile.TemporaryDirectory() as tmpdir:
        out_html = Path(tmpdir) / "report.html"
        cmd = [str(phs_bin), "report", str(input_phs), "--no-open", "-o", str(out_html)]
        proc = subprocess.run(cmd, capture_output=True, text=True)
        if proc.returncode != 0:
            fail(f"phs report exited {proc.returncode}: {proc.stderr.strip()}")
        if not out_html.is_file():
            fail(f"report HTML not created: {out_html}")
        for line in out_html.read_text(encoding="utf-8").splitlines():
            if line.startswith("const run = "):
                return json.loads(line[12:].strip().removesuffix(";"))
    fail("Could not find 'const run = ' JSON payload in report HTML")
    raise SystemExit(1)


def compute_references(precision: int) -> dict[str, dict[str, object]]:
    with localcontext() as ctx:
        ctx.prec = precision
        m, um = Decimal("2.0"), Decimal("0.1")
        v, uv = Decimal("20.0"), Decimal("0.4")
        t, ut = Decimal("4.5"), Decimal("0.08")
        r, ur = Decimal("3.6"), Decimal("0.05")
        x, ux = Decimal("12.0"), Decimal("0.1")

        # distance = speed * time
        dist = v * t
        dd_dv, dd_dt = t, v
        u_dist = ((dd_dv * uv) ** 2 + (dd_dt * ut) ** 2).sqrt()

        # slope = rise / run
        slope = r / x
        ds_dr = Decimal("1") / x
        ds_dx = -r / (x * x)
        u_slope = ((ds_dr * ur) ** 2 + (ds_dx * ux) ** 2).sqrt()

        # energy = 0.5 * mass * speed^2
        half = Decimal("0.5")
        energy = half * m * v * v
        de_dm = half * v * v
        de_dv = m * v
        u_energy = ((de_dm * um) ** 2 + (de_dv * uv) ** 2).sqrt()

        return {
            "distance": {"value": dist, "u": u_dist, "partials": {"speed": dd_dv, "time": dd_dt}},
            "slope": {"value": slope, "u": u_slope, "partials": {}},
            "energy": {"value": energy, "u": u_energy, "partials": {}},
        }


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Verify PHS precision against analytical Decimal math.")
    parser.add_argument("--precision", type=int, default=60, help="Decimal digits (30..200, default 60)")
    parser.add_argument("--input", default="docs/tutorials/precision.phs", help="Input .phs file")
    parser.add_argument("--phs", default=None, help="Path to phs binary (default: target/debug/phs[.exe])")
    args = parser.parse_args(argv)
    if not (30 <= args.precision <= 200):
        fail(f"--precision must be in 30..200, got {args.precision}")
    return args


def main(argv: list[str]) -> int:
    args = parse_args(argv)
    input_phs = Path(args.input)
    if not input_phs.is_file():
        fail(f"Input PHS file not found: {input_phs}")

    run_data = run_report(find_phs_binary(args.phs), input_phs)
    results = run_data.get("results")
    if not isinstance(results, list):
        fail("run.results missing or not a list")
    by_name = {item["name"]: item for item in results if isinstance(item, dict) and "name" in item}

    refs = compute_references(args.precision)
    for name, ref in refs.items():
        if name not in by_name:
            fail(f"Missing result {name!r} in run.results")
        res = by_name[name]
        check_close(f"{name}.value", res.get("value"), ref["value"])
        check_close(f"{name}.u", res.get("u"), ref["u"])
        expected_partials: dict[str, Decimal] = ref["partials"]
        if expected_partials:
            partials_list = res.get("partials")
            if not isinstance(partials_list, list):
                fail(f"{name}.partials missing or not a list")
            partials_map = {p["input"]: p.get("value") for p in partials_list if isinstance(p, dict) and "input" in p}
            for inp, expected_deriv in expected_partials.items():
                if inp not in partials_map:
                    fail(f"{name}.partials missing input {inp!r}")
                check_close(f"{name}.partials[{inp}]", partials_map[inp], expected_deriv)

    print(f"OK: verified distance, slope, energy and distance partials at {args.precision}-digit precision.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
