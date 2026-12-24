# PHS primer

A first lesson in PhysureScript (PHS): a small language for writing a physics calculation the
way you'd write it on paper, with units, uncertainty, and conversions checked as you go. This
guide walks through [`phs_primer.phs`](phs_primer.phs), a runnable companion script — every
output quoted below is copied from actually running it, not typed from memory.

If you have `phs` installed, run the script alongside this guide:

```bash
phs docs/tutorials/phs_primer.phs
```

## What PHS is and isn't

Engineering and lab teams already have the physics right. What breaks is the handoff: a
formula written on a whiteboard or in a spreadsheet gets re-typed into application code by a
developer who doesn't know the domain, units get dropped or silently mismatched, and nobody
notices until a number is off by a factor of 1000. PHS closes that gap: the person who knows
the physics writes and runs the calculation themselves, with real units enforced by the
interpreter, and the resulting `.phs` script *is* the spec — handed to a dev team as-is, as a
rendered HTML report, or as transpiled starting code. PHS isn't a general-purpose programming
language, and it isn't trying to replace one; it's a calculator that refuses to let a unit
mistake pass silently.

## 1. A quantity is a number with a unit

```phs
pressure = 100.0 kPa
```

Write the magnitude and the unit exactly like you would on paper — no `Quantity(...)`
constructor, no import. Running it prints:

```
L7  pressure = 100.0 kPa
```

## 2. Conversion with `=>`

```phs
pressure_bar = pressure => bar
```

`=>` converts a quantity to a different unit *of the same dimension* on the spot — no manual
conversion factor to look up or get wrong:

```
L10  pressure_bar = 1.0 bar
```

Converting to a dimensionally incompatible unit (say, `pressure => kg`) is a hard error, not a
silently wrong number — see [Break it on purpose](#break-it-on-purpose) below.

## 3. Uncertainty with `+/-`

```phs
velocity = 25.0 +/- 0.5 m / s
mass = 2.0 +/- 0.1 kg
kinetic_energy = 0.5 * mass * velocity^2
```

A measurement's uncertainty isn't a comment or a separate column — it's part of the value, and
it propagates automatically through every operation that uses it. Squaring `velocity` and
multiplying by `mass` widens the error bar exactly the way the underlying statistics say it
should, with no separate calculation to keep in sync:

```
L13  velocity = 25.0 ± 0.5 m / s
L14  mass = 2.00 ± 0.10 kg
L15  kinetic_energy = 630 ± 40 J
```

The displayed digits are also correlated to the uncertainty itself — showing an uncertainty to
fifteen decimal places would be its own false-precision claim, so PHS rounds it to 1-2
significant figures and rounds the value to match (`mass`'s `0.1` keeps 2 figures here, since
a leading `1` would otherwise round to a coarse `±0.2`). The full, unrounded value is never
lost — it stays available for every further calculation, and an explicit format spec like
`kinetic_energy:.6f` still shows exactly the precision you ask for.

### Degrees of freedom and expanded uncertainty

A standard uncertainty that comes from `n` observations is itself uncertain, by `n - 1` degrees of freedom. Declare them
after the uncertainty with `dof` (or `ν`), and PHS combines them through every calculation by the Welch–Satterthwaite
formula, so that a result can say how wide its interval is at a given confidence:

```phs
l_s = 50000623 +/- 25 dof 18 nm
d0 = 215 +/- 5.8 dof 24 nm
d_theta = 0 +/- 16.599 dof 2 nm
length = l_s + d0 + d_theta

nu_eff = dof(length)                 # effective degrees of freedom
k95 = coverage_factor(length, 0.95)  # Student-t factor, at nu_eff truncated to an integer
U95 = expanded(length, 0.95)         # U = k * u_c, in nm
```

`dof(x)` is `inf` for a measurement that declares none, and `from_samples([9.8, 10.1, 10.0] V)` makes a measurement from
observations (the mean, `s/√n`, `n − 1` degrees of freedom). The complete worked example of the Guide to the Expression
of Uncertainty in Measurement, Annex H.1, is the file `dof_example.phs` next to this page: its six contributions give
`nu_eff = 16.75`, `k95 = 2.12` and `U95 = 67.1 nm`, the 0.07 µm the Guide prints.

## 4. `where` for showing intermediate steps

```phs
force = mass * acceleration where acceleration = 9.81 m / s^2
```

`where` binds a name for use in the expression to its left without a separate assignment line
above it — useful for a constant that only this one calculation needs, kept visible right next
to where it's used instead of buried earlier in the script:

```
L18  force = 19.62 ± 0.98 N
```

`pi` (or `π`) and the constants of the catalog are names you can use anywhere, each with its unit:

```phs
circumference = 2 * pi * 0.5 m
thermal_energy = boltzmann_constant * 300 K => meV
```

They are the catalog's own long names (`speed_of_light_in_vacuum`, `molar_gas_constant`; not `c` or
`R`), read from the catalog in force, and no binding can reuse them: `pi = 3`, or `where pi = 3`,
is an error. Section 1.5 of `PHYSURE_LANGUAGE_GUIDE.md` lists the rule in full.

Every value computed so far can be interpolated straight into a string, for a one-line summary
of the whole calculation:

```phs
"The pressure is {pressure_bar}, the kinetic energy is {kinetic_energy}, and the force is {force}"
```

```
The pressure is 1.0 bar, the kinetic energy is 630 ± 40 J, and the force is 19.62 ± 0.98 N
```

## 5. The closing deliverable: `phs script.phs --html`

```bash
phs docs/tutorials/phs_primer.phs --html
```

This saves `phs_primer.html` beside the script and opens it in your browser. Each
calculation shows its source alongside the result. Select a line number to jump to the
full script, or choose **Print** to print the report or save a PDF. Equations and their
fonts are embedded so you can read the report offline.

To choose a filename and skip opening the browser, run

```bash
phs docs/tutorials/phs_primer.phs --html -o primer.html --no-open
```

### Compare several measurements on one graph

Run `phs docs/tutorials/plot_gallery.phs --html` to open the
[flight example](plot_gallery.phs). Select **#3** on the first graph to follow
the 45° launch from left to right. Its range is about 40.77 m. Select **#3**
again to show all five launches. To compare two, select **#3**, choose **Compare**,
then select **#5**. Each Δ is the second sample minus the first. The range
decreases by about 20.39 m. On narrow screens, scroll the graph
horizontally to see the remaining axes.

**Data** opens the plotted values for curves and parallel coordinates. **CSV**
exports all their rows, including samples that are dimmed. **SVG** saves the
complete chart. Use **HTML** on a 3D surface to keep its interactive viewer.
The **PHS** link in the appendix saves the original script.

See [Scientific reports](report_lab.md) for themes, offline experiments,
uncertainty analysis and multidimensional figures.

`plot_nd(rows, title, labels)` draws one line per row. Supply at least two
columns and the same number of values in every row. Labels are optional.
Each axis spans its own minimum and maximum. A constant column stays centered.
To combine different physical dimensions in one row, divide each measurement
by its reference unit and put that unit in the label, as the example does.

## 6. Booleans, `not`/`and`/`or`, and assertions

Comparisons (`==`, `!=`, `<`, `<=`, `>`, `>=`, `≈`) return a real boolean, `True` or `False`.
They compare what the quantities stand for, in any units: `1 km == 1000 m` is true, and `==`
means "equal up to a relative 1e-12 of the larger", so `1 pm == 2 pm` is false. A relative
bound never accepts a difference against an exact zero (`cos(90 deg) == 0` is false): compare
`abs(x)` with an explicit tolerance in the unit of `x` instead. `≈` uses the relative tolerance
`approx_rel_tol` of `physure.conf` (default `1e-3`), and `approx(a, b, rel)` names its own.
Comparing different dimensions, or values that have no comparison (a vector, a string and a
quantity), is an error, never `False`, and a zero needs a unit: `x > 0` with `x` in metres is
an error, write `x > 0 m` (0 degC and 0 K are different zeros); a level compares with a level,
`20 dB > 10 dB`, never with a plain number (`20 dB == 100` is an error). A condition (`if`,
`while`, `? :`, `@requires`) is a Bool: a number or a quantity is not one (write `x != 0 m`), and
neither is text (`"true"` is not `True`; lowercase `true` is a name with no value). Arithmetic
binds tighter than comparison, as in mathematics: `a + b == c` is `(a + b) == c`, and
`x => km < 5 km` converts, then compares. One comparison per expression: write `a < b < c` as
`a < b and b < c`. A `+` or `-` cannot follow `=> unit`: write `(x => km) - 5 m`.

```phs
pressure > 0 Pa
count != 0
not (sensor_disconnected)
denominator != 0 and numerator / denominator > limit
```

`and` and `or` short-circuit: `False and rhs` and `True or rhs` never evaluate `rhs` at all,
so a guard like the denominator check above is safe even when `rhs` would otherwise raise.
`not` binds tighter than `and`, which binds tighter than `or` — parenthesize a mixed condition
so a later reader doesn't have to work it out:

```phs
(not (pressure > limit) and enabled) or override
```

`assert` takes either a boolean condition (with an optional message) or two quantities to
compare directly:

```phs
assert(power > 0 kW)
assert(pressure >= minimum_pressure, "V-PUMP-004: pressure is below the operating range")
assert(actual, expected)          # existing form: the same test as actual == expected
exact_assert(actual, expected)    # existing form: exact unit and magnitude match
```

`assert(actual, expected)` and `exact_assert(actual, expected)` still expect two `Quantity`
values — `assert(actual == expected)` is the boolean form, and gives a less specific failure
message (it doesn't know *how much* the two differ, only that they weren't equal), so prefer
naming the comparison you actually mean.

Prefer several small assertions with descriptive messages over one large compound condition —
a boolean built from named domain predicates (`is_within_tolerance and is_powered`) reads
better and fails with a clearer message than one long inline expression.

A sigma-bound condition like `assert(result == 9.80 m/s^2 +/- 2 sigma)` runs in the
interpreter (the bound follows a written target value; after a variable or a parenthesised
expression it is an error, not a dropped bound), but `phs transpile` refuses a sigma bound in
every target (the generated code has no operator for it) — use `assert(actual, expected)`
when the check has to be transpiled.

## Break it on purpose

PHS's whole job is refusing to guess when a calculation doesn't make physical sense. Two
examples worth deliberately breaking, so you recognize the error the first time you meet it for
real instead of during a deadline.

**A dimension mismatch:**

```phs
5 m + 2 kg
```

```
Unit mismatch: expected 'm', got 'kg'
```

You can't add a length to a mass — that's not a PHS limitation, it's the calculation itself
being wrong. This error means the formula's dimensions don't work out, which is worth stopping
to fix before trusting anything downstream of it.

**A missing operator:**

```phs
mass = 2.0 kg
velocity = 3.0 m/s
total = mass velocity
```

```
--> 3:14
Missing operator between 'mass' and 'velocity': PhysureScript does not read two
bare names side by side as a product. Write `mass * velocity` if you meant to multiply them,
or add whatever operator belongs between them.
```

It is reported as a syntax error ("Syntax error"), so nothing runs.

`mass velocity` with the `*` left out by accident isn't read as a product — PHS has caught
exactly the typo that, in a language willing to guess, would have silently multiplied two
values with no warning at all.

Next, use the [PHS style guide](phs_style.md) to choose units, name measurements
and check results in your own scripts.
