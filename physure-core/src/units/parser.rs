use crate::error::{PhysureError, PhysureResult};
use crate::units::rational::RationalUnit;
use crate::units::registry::UnitRegistry;
use num_rational::Rational64;
use num_traits::CheckedDiv;
use std::collections::HashMap;

/// Normalizes unicode superscripts and subscripts in a string to standard ASCII digits.
fn normalize_unicode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '⁰' => out.push('0'),
            '¹' => out.push('1'),
            '²' => out.push('2'),
            '³' => out.push('3'),
            '⁴' => out.push('4'),
            '⁵' => out.push('5'),
            '⁶' => out.push('6'),
            '⁷' => out.push('7'),
            '⁸' => out.push('8'),
            '⁹' => out.push('9'),
            '⁻' | '₋' => out.push('-'),
            '₀' => out.push('0'),
            '₁' => out.push('1'),
            '₂' => out.push('2'),
            '₃' => out.push('3'),
            '₄' => out.push('4'),
            '₅' => out.push('5'),
            '₆' => out.push('6'),
            '₇' => out.push('7'),
            '₈' => out.push('8'),
            '₉' => out.push('9'),
            '⋅' | '·' => out.push('*'),
            other => out.push(other),
        }
    }
    out
}

#[derive(Debug, PartialEq, Clone)]
enum Token {
    Symbol(String),
    Number(i64, i64),
    Mul,
    Div,
    Pow,
    LParen,
    RParen,
    Eof,
}

struct Lexer<'a> {
    chars: std::iter::Peekable<std::str::Chars<'a>>,
}

impl<'a> Lexer<'a> {
    fn new(input: &'a str) -> Self {
        Lexer {
            chars: input.chars().peekable(),
        }
    }

    fn next_token(&mut self) -> PhysureResult<Token> {
        while self.chars.next_if(|c| c.is_whitespace()).is_some() {}

        let c = match self.chars.next() {
            Some(c) => c,
            None => return Ok(Token::Eof),
        };

        match c {
            '(' => Ok(Token::LParen),
            ')' => Ok(Token::RParen),
            // `**` is the power, as in Python: `m**2` is `m^2`
            '*' if self.chars.next_if_eq(&'*').is_some() => Ok(Token::Pow),
            '*' => Ok(Token::Mul),
            '/' => Ok(Token::Div),
            '^' => Ok(Token::Pow),
            '0'..='9' => self.number(c, false),
            '-' => match self.chars.next_if(|d| d.is_ascii_digit()) {
                Some(d) => self.number(d, true),
                None => Err(PhysureError::ParseError("Unexpected character '-'".into())),
            },
            _ if is_unit_char(c) => {
                let mut sym = String::new();
                sym.push(c);
                while let Some(next_c) = self.chars.next_if(|&n| is_unit_char(n) || n.is_ascii_digit()) {
                    sym.push(next_c);
                }
                Ok(Token::Symbol(sym))
            }
            other => Err(PhysureError::ParseError(format!("Unexpected character '{}'", other))),
        }
    }
}

impl<'a> Lexer<'a> {
    /// A number that starts with `first`: an integer, or a decimal read as the exact fraction it
    /// stands for (`0.5` is 1/2, `2.25` is 9/4), so that `s**0.5` is a half power.
    fn number(&mut self, first: char, negative: bool) -> PhysureResult<Token> {
        let invalid = || PhysureError::ParseError("Invalid number".into());
        let mut digits = String::new();
        digits.push(first);
        while let Some(&d) = self.chars.peek() {
            if !d.is_ascii_digit() {
                break;
            }
            digits.push(d);
            self.chars.next();
        }
        let mut denominator: i64 = 1;
        let mut lookahead = self.chars.clone();
        if lookahead.next() == Some('.') && lookahead.next().is_some_and(|d| d.is_ascii_digit()) {
            self.chars.next();
            while let Some(&d) = self.chars.peek() {
                if !d.is_ascii_digit() {
                    break;
                }
                digits.push(d);
                denominator = denominator.checked_mul(10).ok_or_else(invalid)?;
                self.chars.next();
            }
        }
        let numerator: i64 = digits.parse().map_err(|_| invalid())?;
        let value = Rational64::new(if negative { -numerator } else { numerator }, denominator);
        Ok(Token::Number(*value.numer(), *value.denom()))
    }
}

fn is_unit_char(c: char) -> bool {
    c.is_alphabetic() || c == '_' || c == '°' || c == 'Ω' || c == 'µ' || c == '$' || c == '%'
}

pub struct Parser<'a> {
    lexer: Lexer<'a>,
    current_token: Token,
    registry: Option<&'a UnitRegistry>,
}

impl<'a> Parser<'a> {
    pub fn new(input: &'a str) -> PhysureResult<Self> {
        let mut lexer = Lexer::new(input);
        let current_token = lexer.next_token()?;
        Ok(Parser {
            lexer,
            current_token,
            registry: None,
        })
    }

    fn advance(&mut self) -> PhysureResult<()> {
        self.current_token = self.lexer.next_token()?;
        Ok(())
    }

    fn product(left: &RationalUnit, right: &RationalUnit) -> PhysureResult<RationalUnit> {
        let result = left.try_mul(right)?;
        RationalUnit::refuse_logarithmic_compound(&[left, right], &result)?;
        Ok(result)
    }

    fn quotient(left: &RationalUnit, right: &RationalUnit) -> PhysureResult<RationalUnit> {
        let result = left.try_div(right)?;
        RationalUnit::refuse_logarithmic_compound(&[left, right], &result)?;
        Ok(result)
    }

    fn power(base: &RationalUnit, exponent: Rational64) -> PhysureResult<RationalUnit> {
        let result = base.try_pow(exponent)?;
        RationalUnit::refuse_logarithmic_compound(&[base], &result)?;
        Ok(result)
    }

    /// Parses a unit expression against the catalog of the innermost `units::with_catalog` scope on this
    /// thread if there is one, and against the embedded catalog (plus a `physure.conf` in the working
    /// directory) if there is not. Neither case copies the embedded catalog; see
    /// `units::conf::with_conf_registry`. When a frozen configuration is in force its catalog is the one read, and
    /// when it cannot be used the error says why (`PhysureError::Generic`), never a fall back to another catalog.
    pub fn parse_expression(input: &str) -> PhysureResult<RationalUnit> {
        crate::units::with_current_catalog(|scoped| match scoped {
            Some(registry) => Self::parse_expression_impl(input, Some(registry)),
            None => crate::units::conf::try_with_conf_registry(|registry| Self::parse_expression_impl(input, Some(registry)))
                .map_err(|e| PhysureError::Generic(e.to_string()))?,
        })
    }

    /// Like `parse_expression`, but resolves each symbol against `registry` first so
    /// aliases and prefixed units (e.g. "km", "kN") carry their real scale factor.
    /// Symbols not found in the registry are an `UnknownUnit` error — use
    /// `parse_expression_atomic` when unregistered symbols are legitimate.
    pub fn parse_expression_with_registry(input: &str, registry: &UnitRegistry) -> PhysureResult<RationalUnit> {
        Self::parse_expression_impl(input, Some(registry))
    }

    /// Parses a unit expression symbolically, treating every unit token as an atomic
    /// dimension rather than resolving it against the registry (e.g. "N*m" stays
    /// `{"N": 1, "m": 1}` instead of being expanded to its base-SI decomposition
    /// `{"kg": 1, "m": 2, "s": -2}`).
    ///
    /// Use this (rather than `parse_expression`/`parse_expression_with_registry`) when the
    /// caller needs a representation that preserves the literal unit symbols the user wrote
    /// — e.g. building a Python-facing `CompoundUnit`. `parse_expression` and
    /// `parse_expression_with_registry` remain the correct choice for internal dimensional
    /// analysis and magnitude conversion, where derived/prefixed units must be expanded to
    /// their base-SI dimensions and real scale factors.
    pub fn parse_expression_atomic(input: &str) -> PhysureResult<RationalUnit> {
        Self::parse_expression_impl(input, None)
    }

    fn parse_expression_impl(input: &str, registry: Option<&UnitRegistry>) -> PhysureResult<RationalUnit> {
        let normalized = normalize_unicode(input);
        let mut lexer = Lexer::new(&normalized);
        let first_tok = lexer.next_token()?;
        let mut p = Parser {
            lexer,
            current_token: first_tok,
            registry,
        };
        let mut res = p.parse_expr()?;
        if p.current_token != Token::Eof {
            return Err(PhysureError::ParseError(format!("Trailing tokens after expression: {:?}", p.current_token)));
        }
        res.display_name = Some(input.trim().to_string());
        Ok(res)
    }

    fn parse_expr(&mut self) -> PhysureResult<RationalUnit> {
        if self.current_token == Token::Eof {
            return Ok(RationalUnit::dimensionless());
        }

        let mut left = self.parse_factor()?;

        while self.current_token == Token::Mul
            || self.current_token == Token::Div
            || matches!(self.current_token, Token::Symbol(_))
            || self.current_token == Token::LParen
        {
            if self.current_token == Token::Mul {
                self.advance()?;
                let right = self.parse_factor()?;
                left = Self::product(&left, &right)?;
            } else if self.current_token == Token::Div {
                self.advance()?;
                let right = self.parse_factor()?;
                left = Self::quotient(&left, &right)?;
            } else {
                // Implicit multiplication (space or adjacent units e.g., "kg m")
                let right = self.parse_factor()?;
                left = Self::product(&left, &right)?;
            }
        }
        Ok(left)
    }

    fn parse_factor(&mut self) -> PhysureResult<RationalUnit> {
        let base = match &self.current_token {
            Token::Symbol(sym) => {
                let symbol_name = sym.clone();
                self.advance()?;
                self.resolve_symbol(&symbol_name)?
            }
            Token::LParen => {
                self.advance()?;
                let inner = self.parse_expr()?;
                if self.current_token != Token::RParen {
                    return Err(PhysureError::ParseError("Expected ')'".into()));
                }
                self.advance()?;
                inner
            }
            Token::Number(1, 1) => {
                self.advance()?;
                RationalUnit::dimensionless()
            }
            tok => return Err(PhysureError::ParseError(format!("Unexpected token in factor: {:?}", tok))),
        };

        // Parse optional exponent operator ^ or ** or raw Token::Number (e.g. s-1 or m2)
        if self.current_token == Token::Pow {
            self.advance()?;
            let exp_rat = self.parse_exponent()?;
            Self::power(&base, exp_rat)
        } else if let Token::Number(n, d) = self.current_token {
            self.advance()?;
            Self::power(&base, Rational64::new(n, d))
        } else {
            Ok(base)
        }
    }

    /// The unit a symbol names, with the exponent embedded in it (`m2`, `s-1`) applied.
    fn resolve_symbol(&self, symbol_name: &str) -> PhysureResult<RationalUnit> {
        // Check if symbol has embedded exponent like "m2" or "s-1"
        let (name, exp_opt) = split_embedded_exponent(symbol_name);
        let u = match (self.registry, self.registry.and_then(|r| r.get_unit(&name))) {
            (_, Some(registered)) => registered,
            // A registry was supplied and the symbol isn't in it: this is a typo
            // or an invented unit. Fabricating a dimension for it would let
            // `5 metre + 5 meter` fail as a dimension mismatch instead of the
            // spelling mistake it is, so refuse and suggest the nearest symbol.
            (Some(registry), None) => {
                return Err(PhysureError::UnknownUnit {
                    suggestion: registry.closest_symbol(&name),
                    symbol: name,
                })
            }
            // Atomic mode (`parse_expression_atomic`): every symbol is its own
            // dimension by design, so there is nothing to check against.
            (None, None) => {
                let mut dims = HashMap::new();
                dims.insert(name, (1, 1));
                RationalUnit::new_from_dimensions(dims)
            }
        };
        if let Some((n, d)) = exp_opt {
            Self::power(&u, Rational64::new(n, d))
        } else {
            Ok(u)
        }
    }

    /// The exponent after `^`: a number, or `(n)` and `(n/d)` in parentheses, where `n` and `d` are numbers as the
    /// lexer reads them: `(0.5)` is 1/2, `(1.5/2)` is 3/4 and `(1/0.5)` is 2. A zero denominator and a quotient that
    /// does not fit in 64 bits are errors, never a panic.
    fn parse_exponent(&mut self) -> PhysureResult<Rational64> {
        match self.current_token {
            Token::Number(n, d) => {
                self.advance()?;
                Ok(Rational64::new(n, d))
            }
            Token::LParen => {
                self.advance()?;
                let numerator = self.take_number("Expected exponent number inside '('")?;
                let exponent = if self.current_token == Token::Div {
                    self.advance()?;
                    let denominator = self.take_number("Expected denominator inside '('")?;
                    if *denominator.numer() == 0 {
                        return Err(PhysureError::ParseError("The denominator of an exponent cannot be zero".into()));
                    }
                    numerator
                        .checked_div(&denominator)
                        .ok_or_else(|| PhysureError::ParseError("The exponent is out of range".into()))?
                } else {
                    numerator
                };
                if self.current_token != Token::RParen {
                    return Err(PhysureError::ParseError("Expected ')'".into()));
                }
                self.advance()?;
                Ok(exponent)
            }
            ref tok => Err(PhysureError::ParseError(format!("Expected exponent number after '^', got {:?}", tok))),
        }
    }

    /// The number at the current token (consumed) as the exact fraction it stands for, or the parse error `expected`.
    fn take_number(&mut self, expected: &str) -> PhysureResult<Rational64> {
        match self.current_token {
            Token::Number(n, d) => {
                self.advance()?;
                Ok(Rational64::new(n, d))
            }
            ref tok => Err(PhysureError::ParseError(format!("{}, got {:?}", expected, tok))),
        }
    }
}

fn split_embedded_exponent(sym: &str) -> (String, Option<(i64, i64)>) {
    let bytes = sym.as_bytes();
    for i in 1..bytes.len() {
        if bytes[i].is_ascii_digit() || (bytes[i] == b'-' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit()) {
            let name = sym[..i].to_string();
            if let Ok(num) = sym[i..].parse::<i64>() {
                // An embedded exponent of 0 is never a legitimate unit annotation (no real
                // unit means "raised to the zero power"); treat the whole symbol as atomic
                // instead, so registry aliases like "a0" (Bohr radius) aren't mis-split.
                if num != 0 {
                    return (name, Some((num, 1)));
                }
                break;
            }
        }
    }
    (sym.to_string(), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_simple_units() {
        let u = Parser::parse_expression("m").unwrap();
        assert_eq!(u.dimensions_map().get("m"), Some(&(1, 1)));

        let u2 = Parser::parse_expression("kg * m / s^2").unwrap();
        let dims = u2.dimensions_map();
        assert_eq!(dims.get("kg"), Some(&(1, 1)));
        assert_eq!(dims.get("m"), Some(&(1, 1)));
        assert_eq!(dims.get("s"), Some(&(-2, 1)));
    }

    #[test]
    fn test_parse_embedded_and_superscripts() {
        let u = Parser::parse_expression("m² s⁻¹").unwrap();
        let dims = u.dimensions_map();
        assert_eq!(dims.get("m"), Some(&(2, 1)));
        assert_eq!(dims.get("s"), Some(&(-1, 1)));

        let u2 = Parser::parse_expression("m2 / s2").unwrap();
        let dims2 = u2.dimensions_map();
        assert_eq!(dims2.get("m"), Some(&(2, 1)));
        assert_eq!(dims2.get("s"), Some(&(-2, 1)));
    }

    #[test]
    fn test_parse_parens() {
        let u = Parser::parse_expression("(m / s)^2").unwrap();
        let dims = u.dimensions_map();
        assert_eq!(dims.get("m"), Some(&(2, 1)));
        assert_eq!(dims.get("s"), Some(&(-2, 1)));
    }

    #[test]
    fn test_no_split_on_zero_exponent() {
        // Unregistered symbols only exist in atomic mode, so that is where the
        // "trailing 0 is part of the name" rule has to be checked.
        let u = Parser::parse_expression_atomic("sym0").unwrap();
        let dims = u.dimensions_map();
        assert_eq!(dims.get("sym0"), Some(&(1, 1)));
        assert_eq!(dims.len(), 1);

        let u2 = Parser::parse_expression_atomic("dummy0").unwrap();
        let dims2 = u2.dimensions_map();
        assert_eq!(dims2.get("dummy0"), Some(&(1, 1)));
        assert_eq!(dims2.len(), 1);

        // Compound expressions must not silently drop the atomic symbol.
        let u3 = Parser::parse_expression_atomic("sym0/s").unwrap();
        let dims3 = u3.dimensions_map();
        assert_eq!(dims3.get("sym0"), Some(&(1, 1)));
        assert_eq!(dims3.get("s"), Some(&(-1, 1)));

        let u4 = Parser::parse_expression_atomic("kg*sym0").unwrap();
        let dims4 = u4.dimensions_map();
        assert_eq!(dims4.get("kg"), Some(&(1, 1)));
        assert_eq!(dims4.get("sym0"), Some(&(1, 1)));

        // The registry-backed path keeps the same rule for a real symbol: "a0" is the
        // Bohr radius, a length, not "a" raised to the zeroth power.
        let bohr = Parser::parse_expression("a0").unwrap();
        assert_eq!(bohr.dimensions_map().get("m"), Some(&(1, 1)));
    }

    /// An unregistered symbol is a typo, not a new dimension. Fabricating one for it turns
    /// `5 metre + 5 meter` into a dimension mismatch instead of a spelling mistake.
    #[test]
    fn test_unknown_symbol_is_an_error_with_a_suggestion() {
        match Parser::parse_expression("metre") {
            Err(PhysureError::UnknownUnit { symbol, suggestion }) => {
                assert_eq!(symbol, "metre");
                assert!(suggestion.is_some(), "a one-edit typo should get a suggestion");
            }
            other => panic!("expected UnknownUnit for 'metre', got {:?}", other),
        }

        // A word that resembles nothing registered gets no misleading hint.
        match Parser::parse_expression("foobar") {
            Err(PhysureError::UnknownUnit { suggestion: None, .. }) => {}
            other => panic!("expected an unsuggested UnknownUnit for 'foobar', got {:?}", other),
        }

        // Atomic mode is the documented escape hatch and must stay permissive.
        assert!(Parser::parse_expression_atomic("foobar").is_ok());
    }
}
