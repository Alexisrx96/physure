"""Refresh the self-contained browser engine after changing PHS or the WASM adapter."""
from pathlib import Path
import base64
import gzip
import json
import subprocess
import sys

root = Path(__file__).resolve().parents[1]
out = root / "target" / "report-runtime"
if "--pack-only" not in sys.argv:
    subprocess.run([
        "wasm-pack", "build", "physure-wasm", "--target", "no-modules", "--no-opt",
        "--out-dir", str(out), "--", "--locked", "--features", "report-runtime",
    ], cwd=root, check=True)

def bundle(path):
    return base64.b64encode(gzip.compress(path.read_bytes(), mtime=0)).decode("ascii")

payload = dict(version=json.loads((out / "package.json").read_text())["version"],
               glue=bundle(out / "physure_wasm.js"), wasm=bundle(out / "physure_wasm_bg.wasm"))
(root / "physure-cli/assets/runtime.json").write_bytes(json.dumps(payload, separators=(",", ":")).encode())
