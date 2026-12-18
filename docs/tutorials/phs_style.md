# PHS style guide

Start with the [PHS primer](phs_primer.md) to run your first script. Use this guide when
choosing how to express a calculation, and the [language reference](https://github.com/Alexisrx96/physure/blob/main/PHYSURE_LANGUAGE_GUIDE.md)
for the full syntax. The test suite checks each example independently, including the failures.

## Give both sides of a comparison compatible units

A bare zero has no dimension. For a length, write the threshold as `0 m`.

<!-- phs-example: good -->
```phs
x = 2 m
assert(x > 0 m, "Length must be positive")
```

The following comparison fails with “a zero needs a unit”. Specifying the scale matters
especially for temperatures, where `0 degC` and `0 K` are different points.

<!-- phs-example: run-error a zero needs a unit -->
```phs
x = 2 m
ok = x > 0
```

## Show conversions with `=>`

Keep the original reading visible and name the output unit. A reader can see at a glance
that the distance came from a measurement in kilometres.

<!-- phs-example: good -->
```phs
distance = 5 km => m
assert(distance == 5000 m, "Five kilometres in metres")
assert(format(distance, ".0f") == "5000 m", "Display the distance in metres")
```

This also runs, but the reader has to infer what the factor of 1000 represents.

<!-- phs-example: discouraged -->
```phs
distance = 5 * 1000 m
```

## Distinguish temperature points from intervals

Subtract two thermometer readings to find the rise. To apply a rise to a reading,
write the interval in `delta_degC` or `K`.

<!-- phs-example: good -->
```phs
rise = 30 degC - 20 degC
warmer = 20 degC + 5 delta_degC
assert(rise == 10 K, "Ten degrees apart")
assert(warmer == 25 degC, "Five degrees warmer")
```

Adding readings fails with “cannot add two absolute temperatures”. For a midpoint,
add half the difference to the lower reading.

<!-- phs-example: run-error cannot add two absolute temperatures -->
```phs
total = 20 degC + 30 degC
```

## Allow for rounding

The cosine of a right angle is mathematically zero. Converting degrees to radians
and evaluating the cosine can leave a small residual, so check its magnitude.

<!-- phs-example: good -->
```phs
assert(abs(cos(90 deg)) < 1e-12, "Cosine is within rounding tolerance")
```

Exact equality here produces “assert failed: Expected exact zero”.

<!-- phs-example: run-error assert failed: Expected exact zero -->
```phs
assert(cos(90 deg) == 0, "Expected exact zero")
```

## State the condition explicitly

Use a comparison to say which counts turn the switch on. Here any nonzero count qualifies.

<!-- phs-example: good -->
```phs
n = 2
label = if n != 0 then "on" else "off"
assert(label == "on", "A nonzero count turns it on")
```

A number alone fails because the condition “needs a Bool”. Use `n > 0` if only
positive counts qualify.

<!-- phs-example: run-error needs a Bool -->
```phs
n = 2
label = if n then "on" else "off"
```

## Leave built-in function names available

Name a value for its role. For example, a peak count can live alongside the
built-in function `max`.

<!-- phs-example: good -->
```phs
peak = 3
assert(peak == 3, "Peak count")
```

Binding `max` itself gives `reserved-name` in `phs check`.

<!-- phs-example: check-error reserved-name -->
```phs
max = 3
```

## Import only the functions you need

If a script needs `deriv`, importing just that function leaves `div` available
for a local variable.

<!-- phs-example: good -->
```phs
use deriv from calc
div = 5 m / 2 s
assert(div == 2.5 m/s, "Average speed")
```

A wildcard also imports the function `div`, so this binding gives `reserved-name`.
Narrow the import or rename the variable to `average_speed`.

<!-- phs-example: check-error reserved-name -->
```phs
use * from calc
div = 5 m / 2 s
```

## Group powers and split comparisons

Use parentheses to choose which power to evaluate first. To check a range,
join two complete comparisons with `and`.

<!-- phs-example: good -->
```phs
x = (2 ^ 3) ^ 2
assert(x == 64, "Square the cube")
assert(2 ^ (3 ^ 2) == 512, "Evaluate the inner power first")
assert(60 < x and x < 70, "Within the target range")
```

PHS reports a parse error at the second `^` here. Write `(2 ^ 3) ^ 2` for 64
or `2 ^ (3 ^ 2)` for 512.

<!-- phs-example: parse-error-at ^ 2 -->
```phs
x = 2 ^ 3 ^ 2
```

## Reuse the same measurement

In the default correlated propagation mode, two uses of one reading share its
uncertainty. A second `+/-` creates an independent reading even if the numbers
match. Subtracting the independent readings gives a standard uncertainty of
about 1.414 m.

<!-- phs-example: good -->
```phs
a = 10 +/- 1 m
b = 10 +/- 1 m
assert(uncertainty(a - a) == 0 m, "The same reading cancels")
assert(abs(uncertainty(a - b) - 1.41421356237 m) < 1e-9 m, "Independent readings")
```

## Treat temperature uncertainty as an interval

For a reading of 20 °C, a standard uncertainty of 0.5 °C spans 0.5 K.
Add `sigma(temperature)` to the reading to find the point one standard
deviation above it. The result is a temperature point on the original scale.

<!-- phs-example: good -->
```phs
temperature = 20 +/- 0.5 dof 2 degC
upper = temperature + sigma(temperature)
assert(sigma(temperature) == 0.5 K, "The spread is a half-kelvin interval")
assert(format(sigma(temperature), ".1f") == "0.5 K", "Report the interval in kelvin")
assert(upper == 20.5 degC, "One standard deviation above the reading")
assert(format(upper, ".1f") == "20.5 ± 0.5 degC", "Keep the reading on the Celsius scale")
```

## Declare parameter units and document the function

Start a definition with `fn` so it stands out from assignments. Parameter units let
PHS check the arguments, while `///` comments explain what the inputs and result mean.

<!-- phs-example: good -->
```phs
/// Compute kinetic energy.
/// @param mass Mass of the moving body
/// @param speed Speed of the body
/// @returns Kinetic energy in joules
fn kinetic_energy(mass: kg, speed: m/s) = 0.5 * mass * speed^2
assert(kinetic_energy(2 kg, 3 m/s) == 9 J, "Energy of the test mass")
```

## Layout and naming

**Proposal for review.** These conventions are suggestions for shared scripts.

- Use `snake_case` for variables and functions. Keep units on values and use catalog
  names such as `speed_of_light_in_vacuum` for constants.
- Open with a comment explaining the calculation and its audience. Put explicit
  imports first when needed. Separate inputs, calculations, checks and results
  with blank lines. Keep one statement per line and lines under 100 characters.
- Write `fn`, annotate every parameter with its unit and document it with `///`,
  `@param` and `@returns`. Add `@requires` when a message can explain a precondition.
- Check known results with a descriptive assertion. Give the tolerance the same
  unit as the result and choose it to match the precision of the reference value.
- Convert with `=>` at the end so the reader sees the requested unit.

For example, the pulse travels twice the distance to the reflector. The check uses
a reference time rounded to nine decimal places in microseconds.

<!-- phs-example: good -->
```phs
# Estimate the round-trip time of a light pulse for the optics lab.

/// Return the round-trip time in vacuum.
/// @param distance One-way distance to the reflector
/// @returns Elapsed time in seconds
@requires(distance > 0 m, "Reflector must be beyond the source")
fn round_trip(distance: m) = 2 * distance / speed_of_light_in_vacuum

path_length = 150 m

elapsed = round_trip(path_length)

assert(abs(elapsed - 1.000692286 us) < 1e-9 us, "Check the round-trip time")

elapsed => us
```
