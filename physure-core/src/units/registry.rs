use std::collections::{BTreeMap, HashMap, HashSet};
use num_rational::Rational64;
use crate::error::{PhysureError, PhysureResult};
use crate::units::exact::ExactScale;
use crate::units::rational::{LogScale, RationalUnit, UnitKind};

/// A registry to hold unit definitions, ensuring state isolation.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct UnitMetadata {
    pub category: Option<String>,
    pub latex_symbol: Option<String>,
    pub description: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct ConstantMetadata {
    pub value: String,
    pub description: Option<String>,
    pub latex_symbol: Option<String>,
}

/// A unit's base symbols with their exponents, sorted: the key of a recipe unit.
pub type DimKey = Vec<(String, (i64, i64))>;

/// How a number in one unit becomes a number in another (see `UnitRegistry::conversion`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Conversion {
    /// `new = old * scale + shift`: a plain factor (the shift is zero), or two temperature
    /// scales, whose zero points differ.
    Affine { scale: f64, shift: f64 },
    /// A level is involved: `from` turns the number into the plain ratio both stand for and `to`
    /// turns that ratio into the number.
    Level { from: Stage, to: Stage },
}

/// One side of a conversion through a ratio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage {
    /// A plain unit: `ratio = number * scale`.
    Scale(f64),
    /// A level: `ratio = reference * 10^(number / factor)`, and back `number = factor *
    /// log10(ratio / reference)`.
    Level(LogScale),
}

impl Stage {
    fn of(unit: &RationalUnit) -> Self {
        match unit.log {
            Some(log) => Stage::Level(log),
            None => Stage::Scale(unit.scale),
        }
    }
}

/// What the registry says about a unit expression.
#[derive(Clone, Debug, PartialEq)]
pub struct UnitFacts {
    /// The physical dimension, by dimension symbol: `kg·m/s²` is `L: 1, M: 1, T: -2`.
    pub dimension: Vec<(String, (i64, i64))>,
    /// `Point` for an absolute temperature scale (degC, degF), `Delta` for everything else.
    pub kind: UnitKind,
    /// False for an offset or a logarithmic unit.
    pub is_linear: bool,
    /// The shortest name the registry knows for the unit: `J/s` is `W`, `kilometer` is `km`.
    pub alias: String,
    /// The unit with every recipe unit (`N`, `J`, `Hz`...) replaced by its base symbols.
    pub simplified: String,
    /// A temperature interval: a unit the catalog flags `interval` (`delta_degC`, `kdelta_degC`), see
    /// [`RationalUnit::is_interval`]. `K` stands for a point or an interval and is not one.
    pub interval: bool,
}

/// A registry to hold unit definitions and rich metadata, ensuring state isolation.
#[derive(Clone, Debug, PartialEq)]
pub struct UnitRegistry {
    pub base_units: HashMap<String, RationalUnit>,
    pub derived_units: HashMap<String, RationalUnit>,
    pub aliases: HashMap<String, String>,
    pub prefixes: HashMap<String, f64>,
    /// The exact value of each prefix factor, for the prefixes whose factor is known exactly.
    pub prefix_exact: HashMap<String, ExactScale>,
    /// The spelled-out name of each prefix (`kilo`) and the symbol it stands for (`k`), so
    /// that `kilometer` reads as `km`.
    pub prefix_names: HashMap<String, String>,
    /// Every name of a unit, in the order the catalog lists them, under its symbol.
    pub symbol_aliases: HashMap<String, Vec<String>>,
    /// The dimension symbol of each base unit (`m` is `L`, `kg` is `M`).
    pub base_dimension: HashMap<String, String>,
    /// The base unit of each dimension symbol (`L` is `m`, `$` is `USD`): the first one declared,
    /// kept so that a text parsed later can declare units of a dimension without declaring its base
    /// unit again, and cannot make a second base unit of it by accident.
    pub dimension_base: HashMap<String, String>,
    /// The units the catalog defines by a recipe at scale 1 (`N = kg*m/s^2`): the ones that
    /// `simplify` replaces by their base symbols. A unit at another scale stays what it is.
    pub recipes: HashSet<String>,
    /// The names of the recipe units, under the base symbols they expand to.
    pub recipe_aliases: HashMap<DimKey, Vec<String>>,
    /// The names of the units that take no prefix (`noprefix` in the catalog): `mUSD`, `kh` and
    /// `kmi` are not units, however many of the names of the unit they scale.
    pub no_prefix: HashSet<String>,
    pub unit_meta: HashMap<String, UnitMetadata>,
    pub categories: HashMap<String, Vec<String>>,
    pub constants_meta: HashMap<String, ConstantMetadata>,
    /// Your definitions from `[AtomicWeights]` (no suffix): symbol to `(weight in g/mol, standard uncertainty)`.
    /// Empty in the shipped catalog. They are read first, whichever table is selected, so a definition of yours
    /// never depends on a selection made elsewhere (see [`UnitRegistry::atomic_weight`]).
    pub atomic_weights: HashMap<String, (f64, f64)>,
    /// The tables of atomic weights by edition, from the sections `[AtomicWeights:<edition>]`, same units. The
    /// shipped file defines `standard-2024` and `abridged-2024`; any text can define a complete table of its own.
    pub atomic_weight_tables: BTreeMap<String, HashMap<String, (f64, f64)>>,
    /// What `[Chemistry] atomic_weights` selected, as written: an edition or an alias (`standard`, `abridged`).
    /// It is resolved, and checked against the tables, when it is used, so the choice and the table may come from
    /// different texts in any order.
    pub atomic_weight_selection: String,
    /// Your definitions from `[Thermochemistry]` (no suffix): species **as written** (`H2O` or `H2O(l)`) to
    /// `(standard enthalpy of formation in kJ/mol, standard molar entropy in J/(mol*K))` at 298.15 K and 1 bar.
    /// Empty in the shipped catalog. A species written without its phase is placed when the data are read, against
    /// the selected edition (see [`UnitRegistry::thermochemistry_table`]).
    pub thermochemistry: BTreeMap<String, (f64, f64)>,
    /// The tables of standard thermochemical data by edition, from the sections `[Thermochemistry:<edition>]`, same
    /// units, every species with its phase (`H2O(l)`). The shipped file defines `legacy-python-1`.
    pub thermochemistry_tables: BTreeMap<String, BTreeMap<String, (f64, f64)>>,
    /// What `[Chemistry] thermochemistry` selected: an edition name, or empty when no text selected one (a catalog
    /// frozen before the data were catalog data). There are no aliases. Checked when the data are read.
    pub thermochemistry_selection: String,
}

/// The phases a species of the thermochemical data is written with, as the trailing `(phase)` of its key: liquid,
/// gas, solid, crystalline, aqueous.
pub const THERMOCHEMISTRY_PHASES: [&str; 5] = ["l", "g", "s", "cr", "aq"];

/// Whether `formula` is written as a formula: ASCII element symbols (an upper-case letter and at most one lower-case
/// one), counts that do not start with `0`, and balanced, non-empty parentheses. The syntax only: the elements are
/// not looked up (a catalog read in pieces may not have its atomic weights yet).
fn is_formula_text(formula: &str) -> bool {
    let bytes = formula.as_bytes();
    if !bytes.first().is_some_and(|b| b.is_ascii_uppercase() || *b == b'(') {
        return false;
    }
    let mut depth = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'(' if bytes.get(i + 1) != Some(&b')') => {
                depth += 1;
                i += 1;
                continue;
            }
            b'A'..=b'Z' => i += 1 + usize::from(bytes.get(i + 1).is_some_and(u8::is_ascii_lowercase)),
            b')' if depth > 0 => {
                depth -= 1;
                i += 1;
            }
            _ => return false,
        }
        // a count after an element or a group
        if bytes.get(i) == Some(&b'0') {
            return false;
        }
        i += bytes[i..].iter().take_while(|b| b.is_ascii_digit()).count();
    }
    depth == 0
}

/// A species key of the thermochemical data as `(formula, phase)`: the trailing `(phase)` is read first, so that
/// `Ca(OH)2(s)` is `Ca(OH)2` in the phase `s` (a formula parser would read `(s)` as a group). A trailing group of
/// lower-case letters is a phase and must be one of [`THERMOCHEMISTRY_PHASES`]; the rest must be a formula.
pub fn split_species(key: &str) -> Result<(&str, Option<&str>), String> {
    let trailing = key.strip_suffix(')').and_then(|rest| rest.rfind('(').map(|at| (&rest[..at], &rest[at + 1..])));
    let (formula, phase) = match trailing {
        Some((formula, phase)) if phase.bytes().all(|b| b.is_ascii_lowercase()) => {
            if !THERMOCHEMISTRY_PHASES.contains(&phase) {
                return Err(format!(
                    "'{key}': the phase is one of ({}), not '({phase})'",
                    THERMOCHEMISTRY_PHASES.join("|")
                ));
            }
            (formula, Some(phase))
        }
        _ => (key, None),
    };
    if !is_formula_text(formula) {
        return Err(format!("'{key}' is not a species: a formula (`H2O`, `Ca(OH)2`) and an optional phase (`(l)`)"));
    }
    Ok((formula, phase))
}

/// `formula(phase)`, the key of a species in a table.
fn species_key(formula: &str, phase: &str) -> String {
    format!("{formula}({phase})")
}

/// The keys of `table` whose formula is `formula`, in key order.
fn phases_of<'t>(table: &'t BTreeMap<String, (f64, f64)>, formula: &str) -> Vec<&'t str> {
    table
        .keys()
        .filter(|key| split_species(key).is_ok_and(|(f, _)| f == formula))
        .map(String::as_str)
        .collect()
}

/// An alias of `[Chemistry] atomic_weights` and the edition it stands for in this release. **An alias moves when a
/// release ships a newer edition of its kind; an edition name never changes meaning.** Whoever must reproduce a
/// result pins the name. Every release that moves an alias says so in the CHANGELOG.
const ATOMIC_WEIGHT_ALIASES: [(&str, &str); 2] = [("standard", "standard-2024"), ("abridged", "abridged-2024")];

/// FNV-1a, 64 bits (offset basis `0xcbf29ce484222325`, prime `0x100000001b3`).
fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3))
}

/// The edition that `name` stands for: the edition an alias resolves to in this release, or `name` itself.
pub fn resolve_atomic_weight_edition(name: &str) -> &str {
    ATOMIC_WEIGHT_ALIASES.iter().find(|(alias, _)| *alias == name).map_or(name, |(_, edition)| edition)
}

/// Whether `name` can name an edition: lower-case ASCII letters, digits and `-`, `_`, `.`, starting with a
/// letter, at most 64 characters.
pub fn is_atomic_weight_edition_name(name: &str) -> bool {
    name.len() <= 64
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_' | '.'))
}

impl UnitRegistry {
    pub fn new() -> Self {
        UnitRegistry {
            base_units: HashMap::new(),
            derived_units: HashMap::new(),
            aliases: HashMap::new(),
            prefixes: HashMap::new(),
            prefix_exact: HashMap::new(),
            prefix_names: HashMap::new(),
            symbol_aliases: HashMap::new(),
            base_dimension: HashMap::new(),
            dimension_base: HashMap::new(),
            recipes: HashSet::new(),
            no_prefix: HashSet::new(),
            recipe_aliases: HashMap::new(),
            unit_meta: HashMap::new(),
            categories: HashMap::new(),
            constants_meta: HashMap::new(),
            atomic_weights: HashMap::new(),
            atomic_weight_tables: BTreeMap::new(),
            atomic_weight_selection: "standard".to_string(),
            thermochemistry: BTreeMap::new(),
            thermochemistry_tables: BTreeMap::new(),
            thermochemistry_selection: String::new(),
        }
    }

    /// The standard thermochemical data in force: the table of the edition `[Chemistry] thermochemistry` selects,
    /// with your definitions of `[Thermochemistry]` placed on it and winning over it. A definition written with its
    /// phase is that species; one written without a phase is the **unique** phase of that formula in the edition
    /// (the same rule as a lookup, [`UnitRegistry::thermochemistry_of`]). An error, naming what is wrong, when no
    /// edition is selected, when no text defines the selected one, when a definition without a phase names a
    /// formula the edition has in no phase or in several, or when two definitions are one species.
    pub fn thermochemistry_table(&self) -> Result<BTreeMap<String, (f64, f64)>, String> {
        let edition = self.thermochemistry_selection.as_str();
        if edition.is_empty() {
            return Err("no edition of standard thermochemical data is selected: `[Chemistry] thermochemistry = <edition>` selects one".to_string());
        }
        let table = self.thermochemistry_tables.get(edition).ok_or_else(|| {
            format!("the thermochemistry edition '{edition}' is selected by [Chemistry] thermochemistry but no [Thermochemistry:{edition}] section defines it")
        })?;
        let mut effective = table.clone();
        let mut placed: BTreeMap<String, &str> = BTreeMap::new();
        for (written, data) in &self.thermochemistry {
            let (formula, phase) = split_species(written).map_err(|why| format!("[Thermochemistry] {why}"))?;
            let key = match phase {
                Some(phase) => species_key(formula, phase),
                None => match phases_of(table, formula).as_slice() {
                    [one] => one.to_string(),
                    [] => {
                        return Err(format!(
                            "[Thermochemistry] {written}: edition '{edition}' has no {formula} in any phase; a species it does not have is written with its phase ({formula}(g), {formula}(l), ...)"
                        ))
                    }
                    several => {
                        return Err(format!(
                            "[Thermochemistry] {written}: edition '{edition}' has {formula} in several phases ({}); write the one you mean",
                            several.join(", ")
                        ))
                    }
                },
            };
            if let Some(other) = placed.insert(key.clone(), written) {
                return Err(format!("[Thermochemistry] {other} and {written} are both {key}; keep one"));
            }
            effective.insert(key, *data);
        }
        Ok(effective)
    }

    /// The species `species` names in the data in force ([`UnitRegistry::thermochemistry_table`]) and its
    /// `(standard enthalpy of formation in kJ/mol, standard molar entropy in J/(mol*K))`. With a phase (`H2O(l)`)
    /// it is that species; without one (`H2O`) it is the unique phase of that formula, and a formula present in
    /// several phases is an error naming them. There is no alias table: the phase comes from the data.
    pub fn thermochemistry_of(&self, species: &str) -> Result<(String, (f64, f64)), String> {
        let table = self.thermochemistry_table()?;
        let edition = &self.thermochemistry_selection;
        let (formula, phase) = split_species(species)?;
        let found = phases_of(&table, formula);
        let key = match (phase, found.as_slice()) {
            (Some(phase), _) => species_key(formula, phase),
            (None, [one]) => one.to_string(),
            (None, []) => return Err(format!("no standard thermochemical data for '{species}' in edition '{edition}'")),
            (None, several) => {
                return Err(format!(
                    "'{species}' is in edition '{edition}' in several phases ({}); write the one you mean",
                    several.join(", ")
                ))
            }
        };
        match table.get(&key) {
            Some(data) => Ok((key, *data)),
            None if found.is_empty() => Err(format!("no standard thermochemical data for '{species}' in edition '{edition}'")),
            None => Err(format!(
                "no standard thermochemical data for '{species}' in edition '{edition}', which has {}",
                found.join(", ")
            )),
        }
    }

    /// Why the thermochemical data in force cannot be read, for a replay to refuse a catalog with: `None` when they
    /// can, and when the catalog has neither a selection nor definitions (a catalog frozen before the data were
    /// catalog data reads as it did).
    pub fn thermochemistry_problem(&self) -> Option<String> {
        if self.thermochemistry_selection.is_empty() && self.thermochemistry.is_empty() {
            return None;
        }
        self.thermochemistry_table().err()
    }

    /// The edition that `[Chemistry] atomic_weights` selects, with an alias resolved (`standard` is
    /// `standard-2024`). It may name a table that no text has defined: see
    /// [`UnitRegistry::selected_atomic_weight_table_missing`].
    pub fn selected_atomic_weight_edition(&self) -> &str {
        resolve_atomic_weight_edition(&self.atomic_weight_selection)
    }

    /// `(weight in g/mol, standard uncertainty)` of an element: your definitions first, then the selected
    /// edition, and nothing else. There is no fallback to any other table.
    pub fn atomic_weight(&self, symbol: &str) -> Option<(f64, f64)> {
        self.atomic_weights
            .get(symbol)
            .or_else(|| self.atomic_weight_tables.get(self.selected_atomic_weight_edition())?.get(symbol))
            .copied()
    }

    /// The selected edition when no text has defined its table: every use of the weights is then an error that
    /// names it. `None` when the table exists.
    pub fn selected_atomic_weight_table_missing(&self) -> Option<&str> {
        let edition = self.selected_atomic_weight_edition();
        (!self.atomic_weight_tables.contains_key(edition)).then_some(edition)
    }

    /// Which table produced the atomic weights, for a report to quote:
    ///
    /// - the resolved edition (`standard-2024`; an alias is reported as the edition it stood for), followed by
    ///   ` (undefined)` when no text defines that table (every use of the weights is then an error);
    /// - followed by ` + N definitions (fnv1a:<hash>)` when you defined any, e.g.
    ///   `standard-2024 + 2 definitions (fnv1a:3fccc6fb20553b8a)` ("1 definitions" is written as is, there is no
    ///   pluralisation). The hash is the FNV-1a 64-bit hash of the canonical text of the definitions, one
    ///   `Sym=<weight bits>,<standard uncertainty bits>;` entry per symbol in symbol order, the bits being the
    ///   IEEE-754 binary64 pattern as 16 lower-case hex digits (the format that fingerprints the shipped editions in
    ///   `tests/atomic_weights_ciaaw.rs`). Two different sets of definitions give different reports; the same set
    ///   gives the same one however it was written.
    ///
    /// A table of your own is identified by its name, which is yours to keep unique.
    pub fn atomic_weight_edition(&self) -> String {
        let mut report = self.selected_atomic_weight_edition().to_string();
        if self.selected_atomic_weight_table_missing().is_some() {
            report.push_str(" (undefined)");
        }
        if !self.atomic_weights.is_empty() {
            let mut definitions: Vec<_> = self.atomic_weights.iter().collect();
            definitions.sort_by_key(|(symbol, _)| *symbol);
            let canonical: String = definitions
                .iter()
                .map(|(symbol, (weight, std))| format!("{symbol}={:016x},{:016x};", weight.to_bits(), std.to_bits()))
                .collect();
            report.push_str(&format!(" + {} definitions (fnv1a:{:016x})", definitions.len(), fnv1a64(canonical.as_bytes())));
        }
        report
    }

    pub fn get_unit_latex(&self, name: &str) -> Option<&str> {
        let resolved = self.resolve_symbol(name);
        self.unit_meta.get(&resolved).and_then(|m| m.latex_symbol.as_deref())
    }

    pub fn get_category_units(&self, category: &str) -> Option<&Vec<String>> {
        self.categories.get(category)
    }

    pub fn add_prefix(&mut self, symbol: String, factor: f64) {
        self.add_prefix_exact(symbol, factor, ExactScale::from_f64(factor));
    }

    /// Registers a prefix with its factor as the double and, when known, as the exact value
    /// that the catalog states.
    pub fn add_prefix_exact(&mut self, symbol: String, factor: f64, exact: Option<ExactScale>) {
        match exact {
            Some(e) => self.prefix_exact.insert(symbol.clone(), e),
            None => self.prefix_exact.remove(&symbol),
        };
        self.prefixes.insert(symbol, factor);
    }

    /// Registers the spelled-out name of a prefix that is already registered by its symbol.
    pub fn add_prefix_name(&mut self, name: String, symbol: String) {
        self.prefix_names.insert(name, symbol);
    }

    /// Registers a level of a plain ratio: `add_log_unit("dB", 10.0, 1.0)` is `10 * log10(ratio / 1)`.
    pub fn add_log_unit(&mut self, name: String, factor: f64, reference: f64) {
        self.add_level(name, RationalUnit::dimensionless(), factor, reference);
    }

    /// Registers a level of a quantity: `dBW` is `10 * log10(P / 1 W)`, a level with the dimensions
    /// of `quantity` (its scale and zero point are ignored) whose reference is in base units.
    pub fn add_level(&mut self, name: String, quantity: RationalUnit, factor: f64, reference: f64) {
        let mut u = quantity.with_unit_scale().with_offset(0.0).with_log(LogScale { factor, reference });
        u.display_name = Some(name.clone());
        self.derived_units.insert(name, u);
    }

    /// Records the names of a unit, in the order the catalog lists them.
    pub fn note_aliases(&mut self, symbol: &str, names: &[String]) {
        let known = self.symbol_aliases.entry(symbol.to_string()).or_default();
        for name in names {
            if !known.contains(name) {
                known.push(name.clone());
            }
        }
    }

    /// Records that `symbol` is a recipe unit, and what it expands to.
    pub fn note_recipe(&mut self, symbol: &str, expansion: &[(String, (i64, i64))], names: &[String]) {
        self.recipes.insert(symbol.to_string());
        let known = self.recipe_aliases.entry(expansion.to_vec()).or_default();
        for name in names {
            if !known.contains(name) {
                known.push(name.clone());
            }
        }
    }

    pub fn add_base_unit(&mut self, name: String) {
        let unit = RationalUnit::new_from_dimensions([(name.clone(), (1, 1))]);
        self.base_units.insert(name, unit);
    }

    pub fn add_derived_unit(&mut self, name: String, mut definition: RationalUnit) {
        definition.display_name = Some(name.clone());
        self.derived_units.insert(name, definition);
    }

    /// Registers a unit that shares dimensions with `base` (which must already be registered)
    /// but has its own scale factor relative to it, e.g. `add_scaled_unit("km", "m", 1000.0)`.
    pub fn add_scaled_unit(&mut self, name: String, base: &str, scale: f64) {
        self.add_scaled_unit_exact(name, base, scale, ExactScale::from_f64(scale));
    }

    /// Like `add_scaled_unit`, with the factor also given as the exact value the catalog states.
    pub fn add_scaled_unit_exact(&mut self, name: String, base: &str, scale: f64, exact: Option<ExactScale>) {
        let base_unit = self.get_unit(base).expect("base unit must be registered first");
        let mut u = Self::scaled(base_unit, scale, exact);
        u.display_name = Some(name.clone());
        self.derived_units.insert(name, u);
    }

    /// `base` rescaled by `factor`: exact when both the base and the factor are, otherwise the
    /// product of the doubles.
    fn scaled(base: RationalUnit, factor: f64, exact: Option<ExactScale>) -> RationalUnit {
        match (&base.exact, exact) {
            (Some(b), Some(e)) => {
                let combined = b.mul(&e);
                base.with_exact_scale(combined)
            }
            _ => {
                let product = base.scale * factor;
                base.with_scale(product)
            }
        }
    }

    /// Registers an absolute affine unit against an already-registered `base`, e.g.
    /// `add_affine_unit("degC", "K", 1.0, 273.15)`: one degC is `scale` base units wide and
    /// its zero sits `offset` base units above the base unit's zero.
    pub fn add_affine_unit(&mut self, name: String, base: &str, scale: f64, offset: f64) {
        self.add_affine_unit_exact(name, base, scale, ExactScale::from_f64(scale), offset, ExactScale::from_f64(offset));
    }

    /// Like `add_affine_unit`, with the scale also given as the exact value the catalog states.
    pub fn add_affine_unit_exact(
        &mut self,
        name: String,
        base: &str,
        scale: f64,
        exact: Option<ExactScale>,
        offset: f64,
        exact_offset: Option<ExactScale>,
    ) {
        let base_unit = self.get_unit(base).expect("base unit must be registered first");
        let mut u = Self::scaled(base_unit, scale, exact).with_offset(offset);
        if let Some(e) = exact_offset {
            u = u.with_exact_offset(e);
        }
        u.display_name = Some(name.clone());
        self.derived_units.insert(name, u);
    }

    pub fn register_alias(&mut self, alias: String, symbol: String) {
        self.aliases.insert(alias, symbol);
    }

    pub fn resolve_symbol(&self, name: &str) -> String {
        let mut current = name.to_string();
        for _ in 0..10 {
            if let Some(target) = self.aliases.get(&current) {
                current = target.clone();
            } else {
                break;
            }
        }
        current
    }

    /// The registered symbol closest to `name`, for a "did you mean" hint when a unit
    /// lookup fails. Suggestions are capped at roughly one edit per four characters so an
    /// unrelated word (`foobar`) gets no hint at all, while a plausible typo
    /// (`metre` → `meter`, `Km` → `km`) does. The same name always gets the same hint.
    pub fn closest_symbol(&self, name: &str) -> Option<String> {
        let budget = 1 + name.chars().count() / 4;
        let lowercase = name.to_lowercase();

        // Prefixed symbols ("km", "kPa") are synthesised by `get_unit` from a prefix and a
        // base, never stored as keys, so the edit-distance search below cannot see them.
        // Case-only slips are the common way to miss one, so retry those first.
        let first_char_lowered: String =
            name.chars().enumerate().map(|(i, c)| if i == 0 { c.to_ascii_lowercase() } else { c }).collect();
        for variant in [&lowercase, &first_char_lowered] {
            if variant.as_str() != name && self.get_unit(variant).is_some() {
                return Some(variant.clone());
            }
        }

        // Each candidate with its rank: a base unit before a derived unit before an alias.
        let base = self.base_units.keys().map(|candidate| (0, candidate));
        let derived = self.derived_units.keys().map(|candidate| (1, candidate));
        let aliases = self.aliases.keys().map(|candidate| (2, candidate));
        base.chain(derived)
            .chain(aliases)
            .map(|(rank, candidate)| (edit_distance(name, candidate), rank, candidate))
            .filter(|(distance, ..)| *distance <= budget)
            // Ties go to the candidate that shares the most of the typed prefix, so "wat"
            // suggests "watt" and not "kat" — both are one edit away from it; then to the
            // shorter one, then by rank, and last to the first in byte order, so the answer
            // never depends on the order the maps iterate in (`x` is `A`, never `K`, `m` or
            // `s` by chance).
            .min_by_key(|(distance, rank, candidate)| {
                let shared = lowercase
                    .chars()
                    .zip(candidate.to_lowercase().chars())
                    .take_while(|(a, b)| a == b)
                    .count();
                (*distance, std::cmp::Reverse(shared), candidate.len(), *rank, candidate.as_str())
            })
            .map(|(.., candidate)| candidate.clone())
    }

    pub fn get_unit(&self, name: &str) -> Option<RationalUnit> {
        let resolved = self.resolve_symbol(name);
        let mut u = if let Some(unit) = self.base_units.get(&resolved) {
            Some(unit.clone())
        } else if let Some(unit) = self.derived_units.get(&resolved) {
            Some(unit.clone())
        } else if let Some(unit) = self.base_units.get(name) {
            Some(unit.clone())
        } else if let Some(unit) = self.derived_units.get(name) {
            Some(unit.clone())
        } else {
            self.split_prefix(name).map(|(p_sym, p_factor, base_u)| {
                let mut prefixed = Self::scaled(base_u, p_factor, self.prefix_exact.get(&p_sym).cloned());
                prefixed.display_name = Some(name.to_string());
                prefixed
            })
        };
        if let Some(ref mut unit) = u {
            if unit.display_name.is_none() {
                unit.display_name = Some(name.to_string());
            }
        }
        u
    }

    /// Splits `name` into a registered prefix symbol and its factor, if `name` is a known
    /// prefix immediately followed by a base or derived unit symbol (e.g. `"km"` -> `Some(("k",
    /// 1000.0, <the "m" RationalUnit>))`; `"km/h"` or any other compound expression -> `None`,
    /// since this only recognizes a single prefixed symbol, not an arbitrary unit expression).
    /// Factored out of `get_unit`'s own prefix-matching so `Inspection`'s reverse lookup (Track
    /// C) reuses this exact rule instead of re-deriving it.
    ///
    /// Returns `(prefix symbol, prefix factor, the unprefixed remainder's own RationalUnit)`.
    ///
    /// A prefix is written by its symbol (`km`) or by its name (`kilometer`; the symbol that
    /// comes back is still `k`). When several prefixes fit, the longest one that leaves a unit
    /// wins, so the answer does not depend on the order a `HashMap` iterates in: `dam` is
    /// deca + `m`, never deci + `am`.
    /// Carrying the resolved unit forward means `get_unit`'s caller doesn't have to redo the
    /// same `resolve_symbol` + four-way lookup a second time just to fetch what this method
    /// already found while checking whether `name` was a known prefix+unit combination.
    pub fn split_prefix(&self, name: &str) -> Option<(String, f64, RationalUnit)> {
        self.split_prefix_of(name).map(|(symbol, factor, _, unit)| (symbol, factor, unit))
    }

    /// `split_prefix` that also says which spelling of the unit followed the prefix.
    fn split_prefix_of(&self, name: &str) -> Option<(String, f64, String, RationalUnit)> {
        // The micro sign is the prefix `u`, written µ (U+00B5, what a keyboard types and what a table of
        // prefixes prints) or μ (U+03BC, the Greek letter): `µm` and `μm` are `um`.
        let micro_as_u;
        let name = match name.strip_prefix(|c| c == '\u{b5}' || c == '\u{3bc}') {
            Some(rest) => {
                micro_as_u = format!("u{rest}");
                micro_as_u.as_str()
            }
            None => name,
        };
        let symbols = self.prefixes.iter().map(|(symbol, factor)| (symbol.as_str(), symbol.as_str(), *factor));
        let names = self.prefix_names.iter().filter_map(|(long, symbol)| {
            self.prefixes.get(symbol).map(|factor| (long.as_str(), symbol.as_str(), *factor))
        });
        let mut best: Option<(usize, &str, f64, &str, &RationalUnit)> = None;
        for (spelled, symbol, factor) in symbols.chain(names) {
            if name.len() <= spelled.len() || !name.starts_with(spelled) {
                continue;
            }
            if best.is_some_and(|(length, ..)| length >= spelled.len()) {
                continue;
            }
            // A prefix scales a unit; it has nothing to scale on a level (`mdB`, `kpH`), and a unit
            // that the catalog marks `noprefix` takes none.
            let rest = &name[spelled.len()..];
            if self.no_prefix.contains(rest) {
                continue;
            }
            if let Some(unit) = self.unit_by_symbol(rest).filter(|unit| !unit.is_logarithmic()) {
                best = Some((spelled.len(), symbol, factor, &name[spelled.len()..], unit));
            }
        }
        best.map(|(_, symbol, factor, rest, unit)| (symbol.to_string(), factor, rest.to_string(), unit.clone()))
    }

    /// The unit with every recipe unit replaced by its base symbols (what Python's `get_unit`
    /// hands back for `J/s`: `kg·m²/s³`). `atomic` is a unit parsed with
    /// `Parser::parse_expression_atomic`, whose dimensions are the symbols the user wrote.
    pub fn simplify(&self, atomic: &RationalUnit) -> RationalUnit {
        let zero = Rational64::from_integer(0);
        let mut sums: HashMap<String, Rational64> = HashMap::new();
        for (symbol, (n, d)) in &atomic.dimensions {
            let exponent = Rational64::new(*n, *d);
            let resolved = self.resolve_symbol(symbol);
            if self.derived_units.get(&resolved).is_some_and(|unit| unit.is_plain_number()) {
                // the unit one (`unity`) is nothing to write
                continue;
            }
            let recipe = if self.recipes.contains(&resolved) { self.get_unit(&resolved) } else { None };
            match recipe {
                Some(recipe) => {
                    for (base, (bn, bd)) in &recipe.dimensions {
                        *sums.entry(base.clone()).or_insert(zero) += Rational64::new(*bn, *bd) * exponent;
                    }
                }
                None => *sums.entry(symbol.clone()).or_insert(zero) += exponent,
            }
        }
        RationalUnit::new_from_dimensions(
            sums.into_iter().filter(|(_, e)| *e != zero).map(|(symbol, e)| (symbol, (*e.numer(), *e.denom()))),
        )
    }

    /// The physical dimension of a unit written as symbols, by dimension symbol.
    pub fn dimension_of(&self, atomic: &RationalUnit) -> PhysureResult<Vec<(String, (i64, i64))>> {
        let zero = Rational64::from_integer(0);
        let mut sums: HashMap<String, Rational64> = HashMap::new();
        for (symbol, (n, d)) in &atomic.dimensions {
            let unit = self.get_unit(symbol).ok_or_else(|| PhysureError::UnknownUnit {
                suggestion: self.closest_symbol(symbol),
                symbol: symbol.clone(),
            })?;
            for (base, (bn, bd)) in &unit.dimensions {
                let dimension = self.base_dimension.get(base).unwrap_or(base).clone();
                *sums.entry(dimension).or_insert(zero) += Rational64::new(*bn, *bd) * Rational64::new(*n, *d);
            }
        }
        let mut dimension: Vec<_> =
            sums.into_iter().filter(|(_, e)| *e != zero).map(|(symbol, e)| (symbol, (*e.numer(), *e.denom()))).collect();
        dimension.sort();
        Ok(dimension)
    }

    /// `Point` for a single absolute temperature scale, `Delta` for anything else.
    pub fn kind_of(&self, atomic: &RationalUnit) -> UnitKind {
        match atomic.dimensions.as_slice() {
            [(symbol, (1, 1))] if self.get_unit(symbol).is_some_and(|unit| unit.is_affine()) => UnitKind::Point,
            _ => UnitKind::Delta,
        }
    }

    /// False when any symbol of the unit is an offset or a logarithmic unit.
    pub fn is_linear_of(&self, atomic: &RationalUnit) -> bool {
        atomic
            .dimensions
            .iter()
            .all(|(symbol, _)| self.get_unit(symbol).map_or(true, |unit| !unit.is_affine() && !unit.is_logarithmic()))
    }

    /// The name a unit is shown by (`to_string(use_alias=True)` in Python): a registered symbol by its
    /// shortest name, any other name as written, a prefixed one by the prefix symbol and the symbol of
    /// what it prefixes (`kilometer` is `km`), a recipe unit written out in base symbols by the shortest name of the
    /// recipe (`kg·m²/s³` is `W`), and anything else written out.
    pub fn alias_of(&self, atomic: &RationalUnit) -> String {
        let unit = self.simplify(atomic);
        let found = match unit.dimensions.as_slice() {
            [(symbol, (1, 1))] => self.alias_of_symbol(symbol),
            dimensions => self.recipe_aliases.get(dimensions).and_then(|names| shortest(names)).cloned(),
        };
        found.unwrap_or_else(|| unit.symbolic_repr())
    }

    /// How a unit symbol is shown: the shortest name when it is the unit's symbol (the first name the
    /// catalog lists), as written when it is any other name, and a prefixed one by the prefix symbol
    /// and the symbol of what it prefixes.
    fn alias_of_symbol(&self, name: &str) -> Option<String> {
        let canonical = self.resolve_symbol(name);
        if self.base_units.contains_key(&canonical) || self.derived_units.contains_key(&canonical) {
            // The unit written by its symbol is shown by the shortest of its names (`deg` is `°`); one
            // written by any other name as it was written: `gallon` stays `gallon`.
            let names = self.symbol_aliases.get(&canonical)?;
            return if names.first().is_some_and(|symbol| symbol == name) {
                shortest(names).cloned()
            } else {
                Some(name.to_string())
            };
        }
        let (prefix, _, rest, _) = self.split_prefix_of(name)?;
        let base = self.symbol_aliases.get(&self.resolve_symbol(&rest))?.first()?;
        Some(format!("{prefix}{base}"))
    }

    /// Dimension, kind, linearity, alias and simplified form of a unit expression.
    pub fn facts(&self, expression: &str) -> PhysureResult<UnitFacts> {
        let atomic = crate::units::parser::Parser::parse_expression_atomic(expression)?;
        let unit = self.simplify(&atomic);
        Ok(UnitFacts {
            dimension: self.dimension_of(&unit)?,
            kind: self.kind_of(&unit),
            is_linear: self.is_linear_of(&unit),
            alias: self.alias_of(&unit),
            simplified: unit.symbolic_repr(),
            // a level inside a compound has no expansion, and no interval in it either
            interval: self.expand(&atomic).is_ok_and(|unit| unit.is_interval()),
        })
    }

    /// The unit that a unit written as symbols stands for: each symbol replaced by what the
    /// registry says it is, with its exact scale (`km/h` is 5/18 m/s). `atomic` is a unit parsed
    /// with `Parser::parse_expression_atomic`. A symbol the registry does not know is an error, and
    /// so is a level inside a compound (`RationalUnit::refuse_logarithmic_compound`).
    ///
    /// A unit written as symbols that was made an interval or a point (`atomic.temperature`: `K` as a point minus a
    /// point, or as `20 degC => K`, in a binding that keeps its units as symbols) stands for one: the kind is carried
    /// over.
    pub fn expand(&self, atomic: &RationalUnit) -> PhysureResult<RationalUnit> {
        let mut expanded = self.expand_symbols(atomic)?;
        if atomic.temperature != crate::units::TemperatureKind::Unknown {
            expanded.temperature = atomic.temperature;
        }
        Ok(expanded)
    }

    fn expand_symbols(&self, atomic: &RationalUnit) -> PhysureResult<RationalUnit> {
        // A single unit is what the registry says it is, zero point and level included: a product
        // would keep only its scale.
        if let [(symbol, (1, 1))] = atomic.dimensions.iter().collect::<Vec<_>>().as_slice() {
            return self.get_unit(symbol).ok_or_else(|| PhysureError::UnknownUnit {
                suggestion: self.closest_symbol(symbol),
                symbol: symbol.to_string(),
            });
        }
        let mut expanded = RationalUnit::dimensionless();
        for (symbol, (n, d)) in &atomic.dimensions {
            let unit = self.get_unit(symbol).ok_or_else(|| PhysureError::UnknownUnit {
                suggestion: self.closest_symbol(symbol),
                symbol: symbol.clone(),
            })?;
            let power = unit.try_pow(Rational64::new(*n, *d))?;
            let product = expanded.try_mul(&power)?;
            RationalUnit::refuse_logarithmic_compound(&[&expanded, &power], &product)?;
            expanded = product;
        }
        Ok(expanded)
    }

    /// The factor that turns a magnitude in `from` into one in `to`, two units written as symbols
    /// of the same dimension: the ratio of their exact scales, rounded once. The zero point of a
    /// temperature scale is not part of a factor.
    pub fn factor_between(&self, from: &RationalUnit, to: &RationalUnit) -> PhysureResult<f64> {
        let (from, to) = (self.expand(from)?, self.expand(to)?);
        if from.is_logarithmic() || to.is_logarithmic() {
            return Err(PhysureError::Generic(format!(
                "a level ('{}' to '{}') has no factor: it converts through the logarithm of a ratio",
                from.__repr__(),
                to.__repr__()
            )));
        }
        if !from.convertible_to(&to) {
            return Err(PhysureError::UnitMismatch { expected: from.__repr__(), actual: to.__repr__() });
        }
        Ok(from.ratio_to(&to))
    }

    /// The unit that measures a dimension in the base units of this registry: each dimension symbol
    /// is replaced by the base unit declared for it (`L` is `m`, `M` is `kg`), to its power. It is
    /// written as symbols, like a unit parsed with `Parser::parse_expression_atomic`.
    pub fn unit_of_dimension(&self, dimension: &[(String, (i64, i64))]) -> PhysureResult<RationalUnit> {
        let mut symbols = Vec::with_capacity(dimension.len());
        for (symbol, exponent) in dimension {
            let base = self.dimension_base.get(symbol).ok_or_else(|| {
                PhysureError::Generic(format!("no base unit is declared for the dimension '{symbol}'"))
            })?;
            symbols.push((base.clone(), *exponent));
        }
        Ok(RationalUnit::new_from_dimensions(symbols))
    }

    /// How a number in `from` becomes a number in `to`, two units written as symbols of the same
    /// dimension: the plan the core itself follows in `Quantity::convert_to`. A caller that holds
    /// its numbers elsewhere (NumPy, torch) applies the plan with its own operations and gets the
    /// answer of the core, rounded the same way. A temperature point and a temperature interval do not
    /// convert to each other, as there.
    pub fn conversion(&self, from: &RationalUnit, to: &RationalUnit) -> PhysureResult<Conversion> {
        let (from, to) = self.convertible_pair(from, to)?;
        if from.is_logarithmic() || to.is_logarithmic() {
            if from.log == to.log && from.scale == to.scale {
                // the same level under another name (decibel, dB): nothing to convert
                return Ok(Conversion::Affine { scale: 1.0, shift: 0.0 });
            }
            return Ok(Conversion::Level { from: Stage::of(&from), to: Stage::of(&to) });
        }
        if from.is_affine() || to.is_affine() {
            let (scale, shift) = from.affine_to(&to);
            return Ok(Conversion::Affine { scale, shift });
        }
        Ok(Conversion::Affine { scale: from.ratio_to(&to), shift: 0.0 })
    }

    /// [`UnitRegistry::conversion`] before its rounding: the scale and the shift of an affine plan as exact
    /// rationals, written as Python's `Fraction` reads them (`("5/9", "45967/180")` from degF to K). A binding
    /// compares quantities by their exact values in the coherent unit with it (Python's `==` and `hash`): the
    /// rounded plan gives `293.15000000000003` for `68 degF` and `293.15` for `20 degC`. `None` for a level, which
    /// converts through a logarithm, and for a unit whose scale or zero point is known only as a double. The same
    /// refusals as [`UnitRegistry::conversion`].
    pub fn exact_conversion(&self, from: &RationalUnit, to: &RationalUnit) -> PhysureResult<Option<(String, String)>> {
        let (from, to) = self.convertible_pair(from, to)?;
        if from.is_logarithmic() || to.is_logarithmic() {
            let same_level = from.log == to.log && from.scale == to.scale;
            return Ok(same_level.then(|| ("1".to_string(), "0".to_string())));
        }
        Ok(from.exact_affine_to(&to))
    }

    /// The two units expanded, refused as a conversion refuses them: another dimension, or a temperature point
    /// against an interval.
    fn convertible_pair(&self, from: &RationalUnit, to: &RationalUnit) -> PhysureResult<(RationalUnit, RationalUnit)> {
        let (from, to) = (self.expand(from)?, self.expand(to)?);
        if !from.convertible_to(&to) {
            return Err(PhysureError::UnitMismatch { expected: from.__repr__(), actual: to.__repr__() });
        }
        if from.point_against_interval(&to) {
            return Err(PhysureError::Generic(crate::quantity::point_interval_conversion_message(
                &from.__repr__(),
                &to.__repr__(),
                from.is_point(),
            )));
        }
        Ok((from, to))
    }

    /// The base or derived unit that `symbol` names, directly or through an alias.
    fn unit_by_symbol(&self, symbol: &str) -> Option<&RationalUnit> {
        let resolved = self.resolve_symbol(symbol);
        self.base_units
            .get(&resolved)
            .or_else(|| self.derived_units.get(&resolved))
            .or_else(|| self.base_units.get(symbol))
            .or_else(|| self.derived_units.get(symbol))
    }

    /// Every name the registry holds for a unit, sorted: base units, derived units and aliases.
    /// A prefixed name (`km`) is not held, it is read from `k` and `m`.
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .base_units
            .keys()
            .chain(self.derived_units.keys())
            .chain(self.aliases.keys())
            .cloned()
            .collect();
        names.sort();
        names.dedup();
        names
    }

    /// The names that mean something else in this registry than they do in `base`: a unit both define with
    /// another dimension, scale, zero point or level (`km = 7.0` where `base` has the kilometre), and the
    /// word `prefixes` if the prefixes differ. A name that `base` does not know is a new unit, not a
    /// redefinition. Whoever resolves units through `base` (the PHS interpreter has one catalog per process)
    /// would answer for these names with the old meaning, so it needs to know which they are.
    pub fn redefinitions_of(&self, base: &UnitRegistry) -> Vec<String> {
        let mut changed: Vec<String> = self
            .names()
            .into_iter()
            .filter(|name| matches!((base.get_unit(name), self.get_unit(name)), (Some(was), Some(now)) if was != now))
            .collect();
        if self.prefixes != base.prefixes || self.prefix_names != base.prefix_names {
            changed.push("prefixes".to_string());
        }
        changed
    }

    /// Whether `name` is a unit: one of `names()`, or a prefix and a unit written together
    /// (`km`, `kilometer`). A level takes no prefix (`attodB` is not a unit) and neither does a
    /// unit the catalog marks `noprefix`.
    pub fn knows(&self, name: &str) -> bool {
        self.get_unit(name).is_some()
    }

    /// Every name that `knows` answers yes to, sorted: `names()` and each prefixed form of them.
    pub fn resolvable_names(&self) -> Vec<String> {
        let units = self.names();
        let prefixes: Vec<&String> = self.prefixes.keys().chain(self.prefix_names.keys()).collect();
        let mut names = units.clone();
        for prefix in prefixes {
            names.extend(units.iter().map(|unit| format!("{prefix}{unit}")).filter(|name| self.knows(name)));
        }
        names.sort();
        names.dedup();
        names
    }

    pub fn contains(&self, name: &str) -> bool {
        let resolved = self.resolve_symbol(name);
        self.base_units.contains_key(&resolved) || self.derived_units.contains_key(&resolved)
    }

    /// Pre-bakes the standard SI base units, prefixes, and derived units for instant startup.
    pub fn build_default_si() -> Self {
        let mut reg = Self::new();
        // SI Base Units
        for &base in &["m", "s", "kg", "A", "K", "mol", "cd"] {
            reg.add_base_unit(base.to_string());
        }

        // SI Derived Units
        let m = reg.get_unit("m").unwrap();
        let s = reg.get_unit("s").unwrap();
        let kg = reg.get_unit("kg").unwrap();
        let a = reg.get_unit("A").unwrap();
        let _k = reg.get_unit("K").unwrap();

        let hz = s.pow(num_rational::Rational64::new(-1, 1));
        let n = kg.mul(&m).div(&s.pow(num_rational::Rational64::new(2, 1)));
        let pa = n.div(&m.pow(num_rational::Rational64::new(2, 1)));
        let j = n.mul(&m);
        let w = j.div(&s);
        let c = a.mul(&s);
        let v = w.div(&a);
        let f = c.div(&v);
        let ohm = v.div(&a);

        reg.add_derived_unit("Hz".into(), hz);
        reg.add_derived_unit("N".into(), n);
        reg.add_derived_unit("Pa".into(), pa);
        reg.add_derived_unit("J".into(), j);
        reg.add_derived_unit("W".into(), w);
        reg.add_derived_unit("C".into(), c);
        reg.add_derived_unit("V".into(), v);
        reg.add_derived_unit("F".into(), f);
        reg.add_derived_unit("ohm".into(), ohm.clone());
        reg.register_alias("Ω".into(), "ohm".into());

        // Pure synonyms (same magnitude, different spelling)
        reg.register_alias("meter".into(), "m".into());
        reg.register_alias("meters".into(), "m".into());
        reg.register_alias("second".into(), "s".into());
        reg.register_alias("seconds".into(), "s".into());
        reg.register_alias("gram".into(), "g".into());
        reg.register_alias("µC".into(), "uC".into());

        // Scaled (prefixed) units — real conversion factors relative to their base
        reg.add_scaled_unit("g".into(), "kg", 0.001);
        reg.add_scaled_unit("cm".into(), "m", 0.01);
        reg.add_scaled_unit("km".into(), "m", 1000.0);
        reg.add_scaled_unit("mm".into(), "m", 0.001);
        reg.add_scaled_unit("nm".into(), "m", 1e-9);
        reg.add_scaled_unit("h".into(), "s", 3600.0);
        reg.add_scaled_unit("min".into(), "s", 60.0);
        reg.add_scaled_unit("ms".into(), "s", 0.001);
        reg.add_scaled_unit("ns".into(), "s", 1e-9);
        reg.add_scaled_unit("nN".into(), "N", 1e-9);
        reg.add_scaled_unit("kN".into(), "N", 1000.0);
        reg.add_scaled_unit("kPa".into(), "Pa", 1000.0);
        reg.add_scaled_unit("nC".into(), "C", 1e-9);
        reg.add_scaled_unit("uC".into(), "C", 1e-6);
        reg.add_scaled_unit("pC".into(), "C", 1e-12);

        reg
    }

    /// Pre-bakes Imperial unit definitions for instant lookup.
    pub fn build_default_imperial() -> Self {
        let mut reg = Self::build_default_si();

        reg.add_scaled_unit("in".into(), "m", 0.0254);
        reg.add_scaled_unit("ft".into(), "m", 0.3048);
        reg.add_scaled_unit("yd".into(), "m", 0.9144);
        reg.add_scaled_unit("mi".into(), "m", 1609.344);
        reg.add_scaled_unit("lb".into(), "kg", 0.45359237);
        reg.add_scaled_unit("oz".into(), "kg", 0.028349523125);

        reg.register_alias("inch".into(), "in".into());
        reg.register_alias("inches".into(), "in".into());
        reg.register_alias("foot".into(), "ft".into());
        reg.register_alias("feet".into(), "ft".into());
        reg.register_alias("yard".into(), "yd".into());
        reg.register_alias("yards".into(), "yd".into());
        reg.register_alias("mile".into(), "mi".into());
        reg.register_alias("miles".into(), "mi".into());
        reg.register_alias("pound".into(), "lb".into());
        reg.register_alias("pounds".into(), "lb".into());
        reg.register_alias("lbs".into(), "lb".into());
        reg.register_alias("ounce".into(), "oz".into());
        reg.register_alias("ounces".into(), "oz".into());

        reg
    }
}

impl Default for UnitRegistry {
    fn default() -> Self {
        Self::new()
    }
}

/// Levenshtein distance over `char`s — unit symbols are full of non-ASCII (Å, Ω, °, µ),
/// so a byte-wise distance would score them wrong.
/// The shortest of the names, the first listed among equals.
fn shortest(names: &[String]) -> Option<&String> {
    names.iter().min_by_key(|name| name.chars().count())
}

fn edit_distance(a: &str, b: &str) -> usize {
    let b_chars: Vec<char> = b.chars().collect();
    let mut previous: Vec<usize> = (0..=b_chars.len()).collect();
    let mut current = vec![0; b_chars.len() + 1];

    for (i, a_char) in a.chars().enumerate() {
        current[0] = i + 1;
        for (j, &b_char) in b_chars.iter().enumerate() {
            let substitution = previous[j] + usize::from(a_char != b_char);
            current[j + 1] = substitution.min(previous[j + 1] + 1).min(current[j] + 1);
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[b_chars.len()]
}

#[cfg(test)]
mod tests {
    #[test]
    fn split_prefix_recognizes_a_registered_prefix_over_a_known_unit() {
        let (reg, _) = crate::units::conf::build_registry_from_conf();
        let (symbol, factor, _unit) = reg.split_prefix("km").expect("km should split as k + m");
        assert_eq!(symbol, "k");
        assert_eq!(factor, 1000.0);
    }

    /// The plan before its rounding: `68 degF` and `20 degC` are both exactly `5863/20 K`, which the rounded plan
    /// does not say (`68 * 0.5555555555555556 + 255.37222222222223` is `293.15000000000003`).
    #[test]
    fn an_exact_conversion_is_the_plan_before_its_rounding() {
        let (reg, _) = crate::units::conf::build_registry_from_conf();
        let atomic = |text: &str| crate::units::parser::Parser::parse_expression_atomic(text).unwrap();
        let exact = |from: &str, to: &str| reg.exact_conversion(&atomic(from), &atomic(to)).unwrap();
        let pair = |scale: &str, shift: &str| Some((scale.to_string(), shift.to_string()));
        assert_eq!(exact("degF", "K"), pair("5/9", "45967/180"));
        assert_eq!(exact("degC", "K"), pair("1", "5463/20"));
        assert_eq!(exact("K", "degC"), pair("1", "-5463/20"));
        assert_eq!(exact("inch", "m"), pair("127/5000", "0"));
        assert_eq!(exact("km", "m"), pair("1000", "0"));
        assert_eq!(exact("percent", "1"), pair("1/100", "0"));
        assert_eq!(exact("dB", "dB"), pair("1", "0"));
        // a level converts through a logarithm: no scale and no shift
        assert_eq!(exact("dB", "1"), None);
        // the refusals of `conversion`
        assert!(reg.exact_conversion(&atomic("m"), &atomic("s")).is_err());
        assert!(reg.exact_conversion(&atomic("degC"), &atomic("delta_degC")).is_err());
        // what the plan rounds once
        match reg.conversion(&atomic("degF"), &atomic("K")).unwrap() {
            super::Conversion::Affine { scale, shift } => assert_eq!((scale, shift), (5.0 / 9.0, 45967.0 / 180.0)),
            other => panic!("{other:?}"),
        }
    }

    /// A scale that reached the registry as a bare double has no exact form to give.
    #[test]
    fn an_exact_conversion_needs_exact_scales() {
        use super::UnitRegistry;
        let mut reg = UnitRegistry::new();
        reg.add_base_unit("m".to_string());
        let mut odd = reg.get_unit("m").unwrap().clone();
        odd.scale = 0.3;
        odd.exact = None;
        reg.derived_units.insert("odd".to_string(), odd);
        let atomic = |text: &str| crate::units::parser::Parser::parse_expression_atomic(text).unwrap();
        assert_eq!(reg.exact_conversion(&atomic("odd"), &atomic("m")).unwrap(), None);
        assert_eq!(reg.exact_conversion(&atomic("m"), &atomic("m")).unwrap(), Some(("1".to_string(), "0".to_string())));
    }

    #[test]
    fn a_prefix_can_be_spelled_out() {
        let (reg, _) = crate::units::conf::build_registry_from_conf();
        let (symbol, factor, unit) = reg.split_prefix("kilometer").expect("kilometer is kilo + meter");
        assert_eq!((symbol.as_str(), factor), ("k", 1000.0));
        assert_eq!(unit.scale, 1.0);
        assert_eq!(reg.get_unit("kilometer").unwrap().scale, 1000.0);
        assert_eq!(reg.get_unit("attoampere").unwrap().scale, 1e-18);
        assert_eq!(reg.get_unit("kilometer").unwrap().ratio_to(&reg.get_unit("km").unwrap()), 1.0);
    }

    #[test]
    fn the_longest_prefix_that_leaves_a_unit_wins() {
        use super::UnitRegistry;
        let mut reg = UnitRegistry::new();
        reg.add_base_unit("m".to_string());
        reg.add_base_unit("am".to_string());
        reg.add_prefix("d".to_string(), 0.1);
        reg.add_prefix("da".to_string(), 10.0);
        // deci + "am" and deca + "m" both leave a unit; a HashMap would pick either
        for _ in 0..20 {
            let (symbol, factor, unit) = reg.split_prefix("dam").unwrap();
            assert_eq!((symbol.as_str(), factor), ("da", 10.0));
            assert_eq!(unit.dimensions, reg.get_unit("m").unwrap().dimensions);
        }
    }

    /// The registry with its maps rebuilt, so each one iterates in a new random order, as in another process.
    fn reshuffled(mut reg: super::UnitRegistry) -> super::UnitRegistry {
        reg.base_units = reg.base_units.into_iter().collect();
        reg.derived_units = reg.derived_units.into_iter().collect();
        reg.aliases = reg.aliases.into_iter().collect();
        reg.prefixes = reg.prefixes.into_iter().collect();
        reg.prefix_names = reg.prefix_names.into_iter().collect();
        reg
    }

    #[test]
    fn the_suggestion_for_an_unknown_unit_does_not_depend_on_the_order_a_map_iterates_in() {
        // `x` is one edit from `A`, `K`, `m` and `s`, and `y` from `yd` and `yr`: equally close, equally long,
        // sharing as much of what was typed. The suggestion was whichever the map met first.
        let (reg, _) = crate::units::conf::build_registry_from_conf();
        for (typo, expected) in [("x", "A"), ("y", "yd")] {
            for _ in 0..50 {
                let suggestion = reshuffled(reg.clone()).closest_symbol(typo);
                assert_eq!(suggestion.as_deref(), Some(expected), "the suggestion for {typo:?}");
            }
        }
    }

    #[test]
    fn split_prefix_returns_none_for_a_plain_unregistered_remainder() {
        let (reg, _) = crate::units::conf::build_registry_from_conf();
        assert!(reg.split_prefix("qzzz").is_none());
    }

    #[test]
    fn split_prefix_result_carries_the_resolved_unit_so_get_unit_does_not_look_it_up_twice() {
        let (reg, _) = crate::units::conf::build_registry_from_conf();
        let (symbol, factor, unit) = reg.split_prefix("km").expect("km should split as k + m");
        assert_eq!(symbol, "k");
        assert_eq!(factor, 1000.0);
        // The returned unit is the *unprefixed* remainder ("m"), scale 1.0 -- get_unit is what
        // applies `factor` on top of it, not split_prefix's job.
        assert_eq!(unit.scale, 1.0);
    }
}
