import com.physure.UnitRegistry;

public final class Control {
    public static void main(String[] args) {
        try (UnitRegistry registry = new UnitRegistry()) {
            registry.evaluate("1 + 1");
            System.out.println("delegation completed");
        }
    }
}
