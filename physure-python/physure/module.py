"""Ergonomic Python interface for `.phs` modules.

Wraps the raw PyO3 binding `physure._core.PhsModuleCore` so a `.phs` file's functions can
be called like ordinary Python functions/methods -- `mod.some_fn(x=..., y=...)` -- using and
returning real physure `Quantity` objects, not the bare `physure._core.Quantity` the Rust
FFI boundary itself speaks.

Not imported eagerly: `physure/__init__.py` only loads this module (and the heavier
`physure.domain`/`physure._jit` imports pulled in below) on first access to `load_phs`/
`load_dir`, to keep the ~0.5s first-use import budget in the root CLAUDE.md's Philosophy
section intact.
"""

from __future__ import annotations

import inspect
from pathlib import Path
from typing import Any

from physure._core import PhsModuleCore
from physure._core import Quantity as _RustCoreQuantity


def _to_core_quantity(value: Any) -> Any:
    """Bridges a domain-level ``Quantity`` into a real ``physure._core.Quantity``.

    ``PhsModuleCore.invoke()``'s argument converter (``py_to_phs_value`` in
    ``physure-python/src/lib.rs``) only recognizes an object as a PHS quantity if it IS a
    ``physure._core.Quantity`` instance. ``physure.domain.measurement.quantity.Quantity`` --
    what ``Q_()`` and unit multiplication (``10 * kg``) actually return -- is a separate,
    composition-based class whose magnitude stays a plain Python ``float`` in the default
    ("python") propagation mode, and which defines ``__float__``. Passed straight through, it
    falls into ``py_to_phs_value``'s ``f64`` branch: the unit (and any dimension check) is
    silently dropped instead of raising. Confirmed by hand: invoking a ``kg``-declared
    parameter with a ``Quantity`` built in meters returns a bogus dimensionless result rather
    than failing.

    Reconstructing a real core ``Quantity`` here -- using the same magnitude/unit/std_dev
    fields and ``RationalUnit`` construction that
    ``Quantity._maybe_wrap_in_rust_core``/``_ensure_rational`` already use for the library's
    own Rust-backed (Monte Carlo/unscented/Gaussian mode) construction -- keeps the dimension
    check intact at the FFI boundary instead of reimplementing it.

    The unit is read by the registry (``UnitRegistry.expand``), the way the interpreter reads
    the units of its own source. A domain ``CompoundUnit`` is atomic -- symbols with no scale
    of its own, so ``g`` is ``{g: 1}`` -- while the interpreter holds ``g`` as ``{kg: 1}``
    worth ``1e-3``, and ``bind_param_value`` refuses a unit whose symbols differ from the
    declared one's. Expanded, ``5 g`` is what a ``g`` parameter declares and ``5 km`` is
    converted by an ``m`` one.
    """
    from physure._jit.tracer import _ensure_rational
    from physure.domain.measurement.quantity import Quantity as DomainQuantity

    if isinstance(value, DomainQuantity):
        r_unit = value.system.core_registry.expand(
            _ensure_rational(value.unit)
        )
        std_dev = float(value.std_dev or 0.0)
        return _RustCoreQuantity(float(value.magnitude), r_unit, std_dev)
    return value


def _domain_unit(registry: Any, unit: Any) -> Any:
    """The domain unit that the registry expands back to the core ``unit``, or ``None``.

    A domain ``CompoundUnit`` has no scale of its own and the interpreter's units do, so a
    core unit crosses as a name only when expanding the name gives back that very unit: its
    own dimensions (a result in base units, how every result crossed before) or the symbols
    of its name (``g``, ``km/h``, ``degC``). A computed ``6 km*s`` is ``m*s`` worth ``1e3``
    and has no name at all.
    """
    from physure.domain.measurement.units import CompoundUnit

    try:
        named = registry.parse_atomic(repr(unit)).dimensions
    except ValueError:
        named = unit.dimensions
    for dimensions in (unit.dimensions, named):
        candidate = CompoundUnit(dimensions)
        if registry.expand(candidate) == unit:
            return candidate
    return None


def _to_domain_value(value: Any) -> Any:
    """Promotes a raw ``physure._core.Quantity`` PHS result into the domain ``Quantity``.

    ``phs_value_to_py`` (``physure-python/src/lib.rs``) returns the bare
    ``physure._core.Quantity`` for a PHS ``Quantity`` result -- it has ``.magnitude``/
    ``.unit`` but no ``.to()``/conversion method at all. The rest of physure-python's public
    API (``Q_()`` and everything built on it) hands out
    ``physure.domain.measurement.quantity.Quantity``, which does. Promote here, so
    `load_phs(...).fn(...)` results behave like every other physure Quantity (chainable into
    further `load_phs` calls, convertible with `.to()`, printable) instead of a second,
    thinner quantity type.

    The domain unit must stand for the core unit with its scale, and
    ``CompoundUnit.from_rational_unit`` keeps the dimensions alone: ``2 km`` came back as
    ``2 m``. A unit that a name expands back to (``_domain_unit``) crosses as that name; any
    other crosses in its coherent unit
    (``Quantity.to_coherent``: ``6 km*s`` is ``6000 m*s``), the scale in the magnitude. The
    result is built from plain numbers, like every ``Q_()``, so it adds to any other quantity.
    """
    if isinstance(value, _RustCoreQuantity):
        from physure.application.context import get_active_system
        from physure.domain.measurement.quantity import (
            Quantity as DomainQuantity,
        )
        from physure.domain.measurement.units import CompoundUnit

        system = get_active_system()
        unit = _domain_unit(system.core_registry, value.unit)
        if unit is None:
            value = value.to_coherent()
            unit = CompoundUnit.from_rational_unit(value.unit)
        return DomainQuantity(
            magnitude=value.magnitude,
            unit=unit,
            uncertainty=value.std_dev,
            system=system,
        )
    return value


def _coerce_scalar(arg: Any) -> Any:
    """Coerces a unit-string argument into a real Quantity.

    Turns a ``"5 bar"``-style string into a real ``Quantity``; a bare numeric string into a
    ``float``; leaves everything else (``Quantity``, ``float``, ``bool``, text ``str``,
    list, ...) alone.
    """
    if isinstance(arg, str):
        if " " in arg:
            mag_str, unit_str = arg.split(" ", 1)
            try:
                from physure.application.factories import QuantityFactory

                return QuantityFactory()(float(mag_str), unit_str)
            except Exception:
                return arg
        try:
            return float(arg)
        except ValueError:
            return arg
    return arg


class PhsFunctionWrapper:
    """Callable proxy for a single function exported by a `.phs` module."""

    def __init__(
        self,
        module_core: PhsModuleCore,
        name: str,
        params: list[str],
        docstring: str | None = None,
    ) -> None:
        self._core = module_core
        self._name = name
        self._params = params
        self.__name__ = name
        self.__doc__ = docstring or f"PHS function {name}({', '.join(params)})"
        self.__signature__ = inspect.Signature(
            [
                inspect.Parameter(p, inspect.Parameter.POSITIONAL_OR_KEYWORD)
                for p in params
            ]
        )

    def __call__(self, *args: Any, **kwargs: Any) -> Any:
        """Invokes the wrapped `.phs` function with positional or keyword arguments."""
        if len(args) > len(self._params):
            raise TypeError(
                f"{self._name}() takes {len(self._params)} positional arguments "
                f"but {len(args)} were given"
            )

        # Check for unexpected or duplicated keyword arguments
        for k in kwargs:
            if k not in self._params:
                raise TypeError(
                    f"{self._name}() got an unexpected keyword argument {k!r}"
                )
            idx = self._params.index(k)
            if idx < len(args):
                raise TypeError(
                    f"{self._name}() got multiple values for argument {k!r}"
                )

        ordered_args: list[Any] = list(args)
        for i in range(len(args), len(self._params)):
            p = self._params[i]
            if p in kwargs:
                ordered_args.append(kwargs[p])
            else:
                raise ValueError(
                    f"Missing required parameter '{p}' for {self._name}()"
                )

        coerced = [_to_core_quantity(_coerce_scalar(a)) for a in ordered_args]
        result = self._core.invoke(self._name, coerced)
        return _to_domain_value(result)


class PhsModuleWrapper:
    """Ergonomic wrapper around a loaded `.phs` module: ``mod.some_fn(x=..., y=...)``."""

    def __init__(self, core: PhsModuleCore) -> None:
        self._core = core
        self._fn_cache: dict[str, PhsFunctionWrapper] = {}
        for fn in self._core.list_functions():
            params = self._core.get_params(fn)
            self._fn_cache[fn] = PhsFunctionWrapper(self._core, fn, params)

    def __getattr__(self, item: str) -> PhsFunctionWrapper:
        # `__getattr__` only runs when normal lookup already failed, so a bare
        # `self._fn_cache` read here would -- on an instance built via `cls.__new__(cls)`
        # with `__init__` never run (e.g. `copy.copy`'s default reconstruction path before
        # `__dict__` is restored) -- itself miss and recurse into `__getattr__` forever.
        # `self.__dict__.get(...)` is a plain dict lookup that never triggers `__getattr__`.
        fn_cache = self.__dict__.get("_fn_cache")
        if fn_cache is not None and item in fn_cache:
            return fn_cache[item]
        raise AttributeError(f"Module has no function {item!r}")

    def __getitem__(self, item: str) -> PhsFunctionWrapper:
        if item in self._fn_cache:
            return self._fn_cache[item]
        raise KeyError(f"Module has no function {item!r}")

    def __contains__(self, item: str) -> bool:
        return item in self._fn_cache

    def __dir__(self) -> list[str]:
        return [*super().__dir__(), *self._fn_cache.keys()]


def load_phs(path: str | Path) -> PhsModuleWrapper:
    """Loads a single `.phs` file, returning its functions as callables.

    Examples:
        >>> from pathlib import Path
        >>> import tempfile
        >>> with tempfile.TemporaryDirectory() as d:
        ...     p = Path(d) / "geom.phs"
        ...     _ = p.write_text("fn area(w, h) = w * h")
        ...     mod = load_phs(p)
        ...     mod.area(3.0, 4.0)
        12.0
    """
    core = PhsModuleCore.from_file(str(path))
    return PhsModuleWrapper(core)


def load_dir(path: str | Path) -> dict[str, PhsModuleWrapper]:
    """Loads every top-level `.phs` file in ``path``, keyed by filename stem.

    A thin convenience over calling `load_phs` once per file. Each file is loaded on
    its own: this API does not compose the modules with one another.

    Note: the ``"*.phs"`` glob is case-insensitive on Windows/macOS filesystems but
    case-sensitive on typical Linux ones, so a file like ``UPPER.PHS`` may or may not be
    picked up depending on the platform this runs on.
    """
    directory = Path(path)
    return {p.stem: load_phs(p) for p in sorted(directory.glob("*.phs"))}
