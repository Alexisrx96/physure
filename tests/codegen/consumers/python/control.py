"""Negative control, separate from the measured consumer process."""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent / "site"))
from physure._core import evaluate_phs_native

evaluate_phs_native("1 + 1")
print("delegation completed")
