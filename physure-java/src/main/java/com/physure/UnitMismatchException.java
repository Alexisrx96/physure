package com.physure;

/** A quantity operation rejected incompatible units. */
public final class UnitMismatchException extends PhysureException {
    private static final long serialVersionUID = 1L;

    public UnitMismatchException(String message) {
        super(message);
    }

    public UnitMismatchException(String message, Throwable cause) {
        super(message, cause);
    }
}
