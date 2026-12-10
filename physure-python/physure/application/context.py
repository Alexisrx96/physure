"""Manages the active unit system context for the Physure library.

This module provides the mechanism for managing the "current" unit system
in a thread-safe and async-safe manner using Python's `contextvars`.
It eliminates global mutable state, ensuring that concurrent requests or tasks
can operate with different unit systems (e.g. SI vs Imperial) without
interference.
"""

from __future__ import annotations

from contextlib import contextmanager
from contextvars import ContextVar
from typing import TYPE_CHECKING, Any

if TYPE_CHECKING:
    from collections.abc import Generator

    from physure.domain.measurement.system import UnitSystem

# 1. Context Variable for Thread/Task Isolation
# Stores the active UnitSystem for the current context.
_current_unit_system: ContextVar[UnitSystem | None] = ContextVar(
    "current_unit_system", default=None
)

#: The propagation strategies `propagation_mode` accepts. "montecarlo" is also
#: taken, as a spelling of "monte_carlo".
PROPAGATION_MODES = ("correlated", "uncorrelated", "monte_carlo", "unscented")

#: The mode used when neither a scope nor a unit system asks for one.
DEFAULT_PROPAGATION_MODE = "correlated"

# Stores the active error propagation mode. `None` means "nobody asked", which is
# what lets the active system's `physure.conf` setting be heard; an explicit
# "correlated" from a `propagation_mode` block has to outrank the file.
_propagation_mode: ContextVar[str | None] = ContextVar(
    "propagation_mode", default=None
)

# 2. Global fallback for the default system (SI)
# Loaded lazily to avoid circular imports and startup costs.
_global_default_system: UnitSystem | None = None


def _get_current_system_impl() -> UnitSystem:
    """Internal implementation of system retrieval.

    Resolution order:
    1. Check `_current_unit_system` ContextVar (set via `use_system`).
    2. Check `_global_default_system` (cache).
    3. Lazily load the default "International" (SI) system.
    """
    # 1. Check ContextVar
    system = _current_unit_system.get()
    if system is not None:
        return system

    # 2. Check Global Cache
    global _global_default_system
    if _global_default_system is not None:
        return _global_default_system

    # 3. Lazy Load Default System (SI)
    # Import here to avoid circular dependency: context -> startup -> units
    from physure.application.startup import create_default_system

    _global_default_system = create_default_system()
    return _global_default_system


# Helper for Dynamo: Eager execution to freeze the context
def get_current_system() -> UnitSystem:
    """Returns the currently active UnitSystem.

    Resolution order:
    1. ContextVar.
    2. Global Cache.
    3. Lazy Load SI.

    Dynamo Note: If compiling, this function runs eagerly to 'freeze' the
    system into the graph as a constant.
    """
    try:
        # Check if we are inside a torch.compile session without a full top-level import
        import sys

        if "torch" in sys.modules:
            import torch

            if torch.compiler.is_compiling():
                # ponytail: torch.compiler.disable's stub overloads
                # resolve the bare-decorator usage to the decorator-factory
                # branch, so pyright thinks _eager still expects an `fn`
                # argument; at runtime it's already the wrapped callable.
                @torch.compiler.disable
                def _eager():
                    return _get_current_system_impl()

                return _eager()  # pyright: ignore[reportCallIssue]
    except (ImportError, AttributeError):
        pass

    return _get_current_system_impl()


@contextmanager
def use_system(system_name_or_obj: str | UnitSystem) -> Generator[None]:
    """Context manager to temporarily switch the active unit system.

    This change is isolated to the current thread or asyncio task.

    Args:
        system_name_or_obj: A `UnitSystem` instance or a string name
                            (e.g., "imperial") to load from config.
    """
    system: UnitSystem

    if isinstance(system_name_or_obj, str):
        # Lazy import to avoid top-level cycles
        from physure.application.startup import create_system

        # We assume the user passed a config name like "imperial"
        # If they passed "imperial", we look for "imperial.conf"
        config_name = system_name_or_obj
        if not config_name.endswith(".conf"):
            config_name += ".conf"
        system = create_system(config_name)
    else:
        system = system_name_or_obj

    token = _current_unit_system.set(system)
    try:
        yield
    finally:
        _current_unit_system.reset(token)


def normalize_propagation_mode(
    mode: str, source: str = "propagation_mode"
) -> str:
    """Canonicalizes a propagation mode, rejecting the ones nothing implements.

    Args:
        mode: The strategy as written, in any case.
        source: Where it came from, quoted back in the error so a typo in a
            `physure.conf` says so instead of blaming the caller.

    Returns:
        One of `PROPAGATION_MODES`.

    Raises:
        ValueError: If the mode is not one physure knows how to propagate.

    Examples:
        >>> normalize_propagation_mode("MonteCarlo")
        'monte_carlo'
    """
    normalized = mode.strip().lower()
    if normalized == "montecarlo":
        normalized = "monte_carlo"
    if normalized not in PROPAGATION_MODES:
        raise ValueError(
            f"Unknown propagation mode {mode!r} in {source}. "
            f"Expected one of: {', '.join(PROPAGATION_MODES)}."
        )
    return normalized


@contextmanager
def propagation_mode(mode: str) -> Generator[None]:
    """Context manager to temporarily switch the active propagation mode.

    Args:
        mode: The propagation strategy to use ("correlated", "uncorrelated",
              "montecarlo", "monte_carlo", "unscented").

    Raises:
        ValueError: If the mode is not one of `PROPAGATION_MODES`.
    """
    normalized_mode = normalize_propagation_mode(mode)
    token = _propagation_mode.set(normalized_mode)
    try:
        yield
    finally:
        _propagation_mode.reset(token)


_python_lineage: ContextVar[bool] = ContextVar("python_lineage", default=False)


@contextmanager
def python_lineage() -> Generator[None]:
    """Opts into the Python implementation of scalar lineage tracking.

    Scalar provenance normally lives in the Rust core, so PHS, the Rust API and
    Python cannot drift apart on what `x - x` is. The core keys sources by `u32`
    and holds coefficients as `f64`, which a JAX tracer or a PyTorch tensor cannot
    be converted to, so those need the Python implementation instead.

    That path is opt-in rather than automatic: a second implementation is a second
    set of answers waiting to happen, and falling back silently would hide which
    one produced a given number.

    Examples:
        >>> import physure
        >>> with physure.python_lineage():
        ...     pass
    """
    token = _python_lineage.set(True)
    try:
        yield
    finally:
        _python_lineage.reset(token)


def using_python_lineage() -> bool:
    """Whether the Python lineage implementation has been opted into."""
    return _python_lineage.get()


#: The uncertainty models a quantity can be built with. "gaussian" describes a
#: measurement by a single standard deviation; "moments" keeps the first three
#: moments, so a result quoted as `12.3 +0.5 -0.4` keeps its skew instead of
#: being averaged into a symmetric one. Only "gaussian" works today: building
#: a quantity with an uncertainty under "moments" raises NotImplementedError.
UNCERTAINTY_MODELS = ("gaussian", "moments")

_uncertainty_model: ContextVar[str] = ContextVar(
    "uncertainty_model", default="gaussian"
)


@contextmanager
def uncertainty_model(model: str) -> Generator[None]:
    """Context manager to choose the uncertainty model quantities are built with.

    This is the shape of the distribution, not how correlations are handled —
    that stays with `propagation_mode`. Keeping the two apart is what lets an
    asymmetric measurement be the exception rather than the default: carrying
    three moments through a large dataset costs more than carrying one standard
    deviation, so it is asked for per scope instead of paid for everywhere.

    Only `"gaussian"` works today. `"moments"` is reserved: the context
    manager accepts it, but building any quantity with an uncertainty inside
    it raises `NotImplementedError`, because nothing propagates the third
    moment yet.

    Args:
        model: One of `UNCERTAINTY_MODELS`.

    Raises:
        ValueError: If the model is not one of `UNCERTAINTY_MODELS`. A typo that
            quietly left the previous model in place would report symmetric
            answers for asymmetric measurements and look like it had worked.

    Examples:
        >>> import physure
        >>> with physure.uncertainty_model("gaussian"):
        ...     physure.get_uncertainty_model()
        'gaussian'
    """
    normalized = model.lower()
    if normalized not in UNCERTAINTY_MODELS:
        raise ValueError(
            f"Unknown uncertainty model {model!r}. "
            f"Expected one of: {', '.join(UNCERTAINTY_MODELS)}."
        )
    token = _uncertainty_model.set(normalized)
    try:
        yield
    finally:
        _uncertainty_model.reset(token)


def get_uncertainty_model() -> str:
    """Returns the uncertainty model quantities are currently built with."""
    return _uncertainty_model.get()


_UNCERTAINTY_MODE: ContextVar[tuple[str, dict[str, Any]]] = ContextVar(
    "uncertainty_mode", default=("python", {})
)


@contextmanager
def uncertainty_mode(mode: str, **kwargs) -> Generator[None]:
    """Context manager to choose how a scalar's uncertainty is evaluated.

    This is not `propagation_mode`, which decides how correlations are
    handled (and is validated). `uncertainty_mode` sets a separate setting
    that two places read:

    - The scalar quantity constructor: `"monte_carlo"`, `"unscented"` and
      `"gaussian"` build the scalar on the Rust core's sampling quantity
      (`physure._core.Quantity`), so a Monte-Carlo result can shift the
      central value slightly. The `samples` keyword sets the number of samples;
      without it the core's `[Settings] monte_carlo_samples` decides.
    - `physure.jit`: only the default `"python"` mode bakes a kernel; any
      other mode calls the function as written.

    Any other string, `"python"` included, leaves the quantities as they
    are. The mode is not validated: an unknown name runs and does nothing.
    Keywords other than `samples` (such as `backend`) are stored and ignored.

    Args:
        mode: `"python"` (the default), `"gaussian"`, `"monte_carlo"` or
            `"unscented"`; matched in lower case.
        **kwargs: Options of the mode; only `samples` is read.

    Examples:
        >>> import physure
        >>> with physure.uncertainty_mode("monte_carlo", samples=2000):
        ...     q = physure.Q_(1, "m", 0.1)
        >>> q.unit.to_string()
        'm'
    """
    token = _UNCERTAINTY_MODE.set((mode.lower(), kwargs))
    try:
        yield
    finally:
        _UNCERTAINTY_MODE.reset(token)


def get_uncertainty_mode() -> tuple[str, dict[str, Any]]:
    """Returns the currently active uncertainty mode and its arguments."""
    return _UNCERTAINTY_MODE.get()


def get_propagation_mode() -> str:
    """Returns the currently active propagation mode.

    A `propagation_mode` block wins; failing that the active unit system's
    `[Settings] propagation_mode` from `physure.conf` is used, so a project can
    set the default once in a file instead of wrapping every call site.

    Returns:
        One of `PROPAGATION_MODES`.

    Examples:
        >>> import physure
        >>> with physure.propagation_mode("uncorrelated"):
        ...     physure.get_propagation_mode()
        'uncorrelated'
    """
    mode = _propagation_mode.get()
    if mode is not None:
        return mode

    # Only a system that is already resolved gets a say. Building one here would
    # read the conf to answer a question asked *while* reading the conf, and it
    # would put a full unit-system build behind the first uncertainty.
    system = _current_unit_system.get() or _global_default_system
    if system is not None:
        # Already validated by `UnitSystemBuilder.add_settings`.
        configured = system.get_setting("propagation_mode")
        if configured:
            return configured

    return DEFAULT_PROPAGATION_MODE


def angle_mode(mode: str) -> Any:
    """Context manager that sets how a conversion reads the radian and the steradian.

    ``"dimensionless"`` (the default, and what the SI does: both are 1 in an
    expression) lets a conversion such as ``(w * r).to("m/s")`` or
    ``energy.to("J")`` identify them with 1 where the compatibility rows of
    ``physure.conf`` allow it. ``"dimension"`` makes the angle a dimension like
    any other. A sum or a comparison never reads them as 1, in either mode. The
    scope belongs to the thread that opens it.

    Args:
        mode: ``"dimensionless"`` or ``"dimension"``.

    Raises:
        ValueError: If the mode is neither.

    Examples:
        >>> import physure
        >>> with physure.angle_mode("dimension"):
        ...     physure.get_angle_mode()
        'dimension'
        >>> physure.get_angle_mode()
        'dimensionless'
    """
    from physure._core import AngleModeScope

    return AngleModeScope(mode)


def get_angle_mode() -> str:
    """Returns the mode a conversion reads angles by on this thread."""
    from physure._core import angle_mode as core_angle_mode

    return core_angle_mode()


# For backward compatibility if needed, though get_current_system is preferred.
get_active_system = get_current_system


def reset_context() -> None:
    """Resets the global context state.

    Clears the global default system cache and resets context variables
    to their default values.
    """
    global _global_default_system
    _global_default_system = None
    _current_unit_system.set(None)
    _propagation_mode.set(None)
    _uncertainty_model.set("gaussian")
