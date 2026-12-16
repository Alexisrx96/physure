import com.physure.PhysureException;
import com.physure.Quantity;
import com.physure.UnitMismatchException;
import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;

/** Run the delivered class unchanged. Only exceptions from invocation count. */
public final class Consumer {
    private static String category(InvocationTargetException error)
            throws InvocationTargetException {
        Throwable cause = error.getCause();
        if (cause instanceof AssertionError && "runtime-sentinel".equals(cause.getMessage())) {
            return "assertion_failed";
        }
        if (cause instanceof UnitMismatchException) {
            return "unit_mismatch";
        }
        if (cause instanceof PhysureException) {
            return "gap:PhysureException";
        }
        throw error;
    }

    public static void main(String[] args) throws Exception {
        Class<?> program = Class.forName(args[0]);
        if (args.length == 1) {
            Method main = program.getMethod("main", String[].class);
            try {
                main.invoke(null, (Object) new String[0]);
            } catch (InvocationTargetException error) {
                System.err.println(category(error));
            }
            return;
        }
        int arity = Integer.parseInt(args[2]);
        Class<?>[] types = new Class<?>[arity];
        Arrays.fill(types, Quantity.class);
        Method operation = program.getMethod(args[1], types);
        if (!Modifier.isStatic(operation.getModifiers()) || operation.getReturnType() != Quantity.class) {
            throw new IllegalArgumentException("expected public static Quantity");
        }
        BufferedReader input = new BufferedReader(
                new InputStreamReader(System.in, StandardCharsets.UTF_8));
        String line;
        while ((line = input.readLine()) != null) {
            String[] items = line.split("\t", -1);
            if (items.length != arity) {
                throw new IllegalArgumentException("wrong argument count");
            }
            Quantity[] values = new Quantity[arity];
            for (int i = 0; i < arity; i++) {
                String[] fields = items[i].split(" ", 3);
                if (fields.length == 1) {
                    int index = Integer.parseInt(fields[0]);
                    if (index < 0 || index >= i) {
                        throw new IllegalArgumentException("invalid alias");
                    }
                    values[i] = values[index];
                } else {
                    values[i] = Quantity.withUncertainty(
                            Double.parseDouble(fields[0]), Double.parseDouble(fields[1]), fields[2]);
                }
            }
            try {
                Quantity result = (Quantity) operation.invoke(null, (Object[]) values);
                System.out.println(result.getValue() + "\t" + result.getUncertainty() + "\t" + result.getUnit());
            } catch (InvocationTargetException error) {
                System.out.println(category(error));
            }
        }
    }
}
