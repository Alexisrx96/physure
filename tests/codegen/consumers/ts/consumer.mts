import { readFileSync } from "node:fs";
import { Quantity } from "physure";

const [, , file, profile, name] = process.argv;

function category(error: unknown) {
  if (error instanceof Error) {
    if (error.name === "UnitMismatchError") return "unit_mismatch";
    if (error.message === "runtime-sentinel") return "assertion_failed";
  }
  throw error;
}

if (profile === "callable" && name) {
  const module: Record<string, (...args: Quantity[]) => Quantity> = await import("./" + file);
  const invoke = module[name];
  if (typeof invoke !== "function") throw new Error("Missing export " + name);
  const variants: (number | [string, string, string])[][] = JSON.parse(readFileSync(0, "utf8"));
  const observations = variants.map((variant) => {
    const args: Quantity[] = [];
    for (const item of variant) {
      if (typeof item === "number") {
        const prior = args[item];
        if (!prior) throw new Error("Invalid measurement alias");
        args.push(prior);
      } else {
        const [value, unit, uncertainty] = item;
        args.push(
          Number(uncertainty) === 0
            ? new Quantity(Number(value), unit)
            : Quantity.withUncertainty(Number(value), Number(uncertainty), unit),
        );
      }
    }
    try {
      const result = invoke(...args);
      return { value: String(result.value), uncertainty: String(result.uncertainty), unit: result.unit };
    } catch (error) {
      return { error: category(error) };
    }
  });
  console.log(JSON.stringify({ observations }));
} else {
  try {
    await import("./" + file);
  } catch (error) {
    console.error(category(error));
  }
}
