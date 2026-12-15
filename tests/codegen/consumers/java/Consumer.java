import java.lang.reflect.InvocationTargetException;

/** Invoke the delivered class while keeping import and operation failures separate. */
public final class Consumer {
    public static void main(String[] args) throws ReflectiveOperationException {
        Class<?> program = Class.forName(args[0]);
        try {
            program.getMethod("main", String[].class).invoke(null, (Object) new String[0]);
        } catch (InvocationTargetException error) {
            Throwable cause = error.getCause();
            if (cause instanceof AssertionError && "runtime-sentinel".equals(cause.getMessage())) {
                System.err.println("assertion_failed");
            } else if (cause instanceof com.physure.PhysureException) {
                System.err.println("gap:PhysureException");
            } else {
                throw error;
            }
        }
    }
}
