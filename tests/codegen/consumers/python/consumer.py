"""External Python client. Inputs come from stdin. Expectations stay in the driver."""

import contextlib
import importlib.util
import inspect
import io
import json
import runpy
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent / "site"))
import physure
from physure import Q_, Quantity, _core
from physure.domain.exceptions import IncompatibleUnitsError


def operation(fn, args):
    try:
        value = fn(*args)
    except IncompatibleUnitsError:
        return {"error": "unit_mismatch"}
    except AssertionError as exc:
        if str(exc) != "runtime-sentinel":
            raise
        return {"error": "assertion_failed"}
    if fn is runpy.run_path:
        return {}
    return {
        "value": str(value.magnitude),
        "unit": str(value.unit),
        "uncertainty": str(value.uncertainty),
    }


def main():
    source, profile, name = sys.argv[1:]
    if profile != "callable":
        with contextlib.redirect_stdout(io.StringIO()) as stream:
            status = operation(runpy.run_path, [source])
        return {"lines": stream.getvalue().splitlines(), "observations": [status]}
    spec = importlib.util.spec_from_file_location("submitted", source)
    module = importlib.util.module_from_spec(spec)
    with contextlib.redirect_stdout(io.StringIO()) as output:
        spec.loader.exec_module(module)
    if output.getvalue():
        raise RuntimeError("generated callable printed during import")
    function = getattr(module, name)
    signature = inspect.signature(function)
    if (
        not inspect.getdoc(function)
        or signature.return_annotation is not Quantity
        or any(p.annotation is not Quantity for p in signature.parameters.values())
    ):
        raise TypeError("expected a documented public Quantity signature")
    observations = []
    for variant in json.load(sys.stdin):
        args = []
        for item in variant:
            if isinstance(item, int):
                args.append(args[item])
            else:
                magnitude, unit, uncertainty = item
                args.append(Q_(float(magnitude), unit, uncertainty=float(uncertainty)))
        observations.append(operation(function, args))
    return {"observations": observations}


result = main()
result["loaded"] = [physure.__file__, _core.__file__]
print(json.dumps(result, allow_nan=False))
