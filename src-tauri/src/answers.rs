//! Quick answers: sums (`12 * (3 + 4)`) and unit conversions (`10 km to mi`) are answered as a
//! result row while you type. `Enter` copies the answer. A comma works as the decimal point
//! (`2,5 * 4`), and then the answer is written with a comma too.

use crate::catalog::{Kind, SearchHit};
use crate::query::strip_command_prefix;

pub const ID_PREFIX: &str = "answer:";

/// The answer row for the query, if it is a sum or a conversion.
pub fn answer(query: &str) -> Option<SearchHit> {
    let text = strip_command_prefix(query);
    let comma = text.contains(',');
    let local = |value: f64| {
        let text = format_number(value);
        if comma { text.replace('.', ",") } else { text }
    };
    let (value, shown) = if let Some(value) = calculate(text) {
        let value = local(value);
        (value.clone(), format!("{text} = {value}"))
    } else {
        let (value, from, to) = convert(text)?;
        let value = local(value);
        (value.clone(), format!("{} {from} = {value} {to}", local(number_prefix(text)?.0)))
    };
    Some(SearchHit {
        id: format!("{ID_PREFIX}{value}"),
        kind: Kind::Answer,
        title: value,
        description: format!("{shown} \u{00b7} Enter to copy"),
        label: "answer".to_string(),
        params: Vec::new(),
        given: 0,
    })
}

/// Up to 10 significant digits, without trailing zeros: `0.1 + 0.2` is `0.3`.
pub fn format_number(value: f64) -> String {
    if value == 0.0 {
        return "0".to_string();
    }
    let magnitude = value.abs().log10().floor() as i32;
    if !(-6..15).contains(&magnitude) {
        let text = format!("{value:.9e}");
        let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
        return format!("{}e{exponent}", trim_zeros(mantissa));
    }
    let decimals = (9 - magnitude).clamp(0, 15) as usize;
    let text = trim_zeros(&format!("{value:.decimals$}"));
    if text == "-0" { "0".to_string() } else { text }
}

/// `2.5` or `2,5`, but not both kinds of separator in one number.
fn parse_number(text: &str) -> Option<f64> {
    if text.contains('.') && text.contains(',') {
        return None;
    }
    text.replace(',', ".").parse().ok()
}

fn trim_zeros(text: &str) -> String {
    if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').to_string() } else { text.to_string() }
}

// ---------------------------------------------------------------------------------------------
// Sums
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
enum Token {
    Number(f64),
    Op(char),
    Open,
    Close,
}

fn tokens(text: &str) -> Option<Vec<Token>> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(&c) = chars.peek() {
        match c {
            c if c.is_whitespace() => {
                chars.next();
            }
            '0'..='9' | '.' | ',' => {
                let mut number = String::new();
                while let Some(&d) = chars.peek().filter(|d| d.is_ascii_digit() || **d == '.' || **d == ',') {
                    number.push(d);
                    chars.next();
                }
                out.push(Token::Number(parse_number(&number)?));
            }
            '+' | '-' | '*' | '/' | '^' => {
                out.push(Token::Op(c));
                chars.next();
            }
            'x' | 'X' | '\u{00d7}' => {
                out.push(Token::Op('*'));
                chars.next();
            }
            '\u{00f7}' => {
                out.push(Token::Op('/'));
                chars.next();
            }
            '(' => {
                out.push(Token::Open);
                chars.next();
            }
            ')' => {
                out.push(Token::Close);
                chars.next();
            }
            _ => return None,
        }
    }
    Some(out)
}

/// Recursive descent over the tokens. `operators` counts binary operators, because a lone number
/// such as `42` or `-5` is not a sum worth answering.
struct Parser {
    tokens: Vec<Token>,
    at: usize,
    operators: usize,
}

impl Parser {
    fn peek(&self) -> Option<Token> {
        self.tokens.get(self.at).copied()
    }

    fn next(&mut self) -> Option<Token> {
        let token = self.peek();
        self.at += 1;
        token
    }

    fn sum(&mut self) -> Option<f64> {
        let mut value = self.product()?;
        while let Some(Token::Op(op @ ('+' | '-'))) = self.peek() {
            self.next();
            self.operators += 1;
            let right = self.product()?;
            value = if op == '+' { value + right } else { value - right };
        }
        Some(value)
    }

    fn product(&mut self) -> Option<f64> {
        let mut value = self.unary()?;
        while let Some(Token::Op(op @ ('*' | '/'))) = self.peek() {
            self.next();
            self.operators += 1;
            let right = self.unary()?;
            value = if op == '*' { value * right } else { value / right };
        }
        Some(value)
    }

    /// `-2^2` is `-4`, as on paper.
    fn unary(&mut self) -> Option<f64> {
        match self.peek() {
            Some(Token::Op('-')) => {
                self.next();
                Some(-self.unary()?)
            }
            Some(Token::Op('+')) => {
                self.next();
                self.unary()
            }
            _ => self.power(),
        }
    }

    fn power(&mut self) -> Option<f64> {
        let base = self.primary()?;
        if let Some(Token::Op('^')) = self.peek() {
            self.next();
            self.operators += 1;
            return Some(base.powf(self.unary()?));
        }
        Some(base)
    }

    fn primary(&mut self) -> Option<f64> {
        match self.next()? {
            Token::Number(value) => Some(value),
            Token::Open => {
                let value = self.sum()?;
                (self.next()? == Token::Close).then_some(value)
            }
            _ => None,
        }
    }
}

fn calculate(text: &str) -> Option<f64> {
    let tokens = tokens(text)?;
    if !tokens.iter().any(|t| matches!(t, Token::Number(_))) {
        return None;
    }
    let mut parser = Parser { tokens, at: 0, operators: 0 };
    let value = parser.sum()?;
    let complete = parser.at == parser.tokens.len();
    (complete && parser.operators > 0 && value.is_finite()).then_some(value)
}

// ---------------------------------------------------------------------------------------------
// Unit conversions
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dimension {
    Length,
    Mass,
    Volume,
    Data,
    Speed,
    Time,
    Temperature,
}

/// (names, dimension, size in the base unit of its dimension). Temperatures are handled apart.
const UNITS: &[(&[&str], Dimension, f64)] = &[
    (&["mm", "millimeter", "millimetre"], Dimension::Length, 0.001),
    (&["cm", "centimeter", "centimetre"], Dimension::Length, 0.01),
    (&["m", "meter", "metre"], Dimension::Length, 1.0),
    (&["km", "kilometer", "kilometre"], Dimension::Length, 1000.0),
    (&["in", "inch", "inches"], Dimension::Length, 0.0254),
    (&["ft", "foot", "feet"], Dimension::Length, 0.3048),
    (&["yd", "yard"], Dimension::Length, 0.9144),
    (&["mi", "mile"], Dimension::Length, 1609.344),
    (&["mg", "milligram"], Dimension::Mass, 0.000_001),
    (&["g", "gram"], Dimension::Mass, 0.001),
    (&["kg", "kilogram", "kilo"], Dimension::Mass, 1.0),
    (&["t", "tonne", "ton"], Dimension::Mass, 1000.0),
    (&["oz", "ounce"], Dimension::Mass, 0.028_349_523_125),
    (&["lb", "lbs", "pound"], Dimension::Mass, 0.453_592_37),
    (&["st", "stone"], Dimension::Mass, 6.350_293_18),
    (&["ml", "milliliter", "millilitre"], Dimension::Volume, 0.001),
    (&["cl", "centiliter", "centilitre"], Dimension::Volume, 0.01),
    (&["dl", "deciliter", "decilitre"], Dimension::Volume, 0.1),
    (&["l", "liter", "litre"], Dimension::Volume, 1.0),
    (&["floz", "fl.oz"], Dimension::Volume, 0.029_573_529_562_5),
    (&["cup"], Dimension::Volume, 0.236_588_236_5),
    (&["pt", "pint"], Dimension::Volume, 0.473_176_473),
    (&["qt", "quart"], Dimension::Volume, 0.946_352_946),
    (&["gal", "gallon"], Dimension::Volume, 3.785_411_784),
    (&["b", "byte"], Dimension::Data, 1.0),
    (&["kb", "kilobyte"], Dimension::Data, 1e3),
    (&["mb", "megabyte"], Dimension::Data, 1e6),
    (&["gb", "gigabyte"], Dimension::Data, 1e9),
    (&["tb", "terabyte"], Dimension::Data, 1e12),
    (&["kib"], Dimension::Data, 1024.0),
    (&["mib"], Dimension::Data, 1_048_576.0),
    (&["gib"], Dimension::Data, 1_073_741_824.0),
    (&["tib"], Dimension::Data, 1_099_511_627_776.0),
    (&["m/s", "mps"], Dimension::Speed, 1.0),
    (&["km/h", "kmh", "kph"], Dimension::Speed, 1.0 / 3.6),
    (&["mph"], Dimension::Speed, 0.447_04),
    (&["kn", "knot", "kt"], Dimension::Speed, 0.514_444_444_4),
    (&["ms", "millisecond"], Dimension::Time, 0.001),
    (&["s", "sec", "second"], Dimension::Time, 1.0),
    (&["min", "minute"], Dimension::Time, 60.0),
    (&["h", "hr", "hour"], Dimension::Time, 3600.0),
    (&["d", "day"], Dimension::Time, 86_400.0),
    (&["wk", "week"], Dimension::Time, 604_800.0),
];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Unit {
    Scaled(Dimension, f64),
    Celsius,
    Fahrenheit,
    Kelvin,
}

fn unit(name: &str) -> Option<Unit> {
    let name = name.trim_start_matches('\u{00b0}').to_lowercase();
    match name.as_str() {
        "c" | "celsius" => return Some(Unit::Celsius),
        "f" | "fahrenheit" => return Some(Unit::Fahrenheit),
        "k" | "kelvin" => return Some(Unit::Kelvin),
        _ => {}
    }
    let find = |name: &str| {
        UNITS.iter().find(|(names, _, _)| names.contains(&name)).map(|&(_, dim, size)| Unit::Scaled(dim, size))
    };
    // Plurals: `miles`, `hours`, `kgs`.
    find(name.as_str()).or_else(|| name.strip_suffix('s').filter(|n| n.len() > 1).and_then(find))
}

fn dimension(unit: Unit) -> Dimension {
    match unit {
        Unit::Scaled(dimension, _) => dimension,
        _ => Dimension::Temperature,
    }
}

fn to_kelvin(unit: Unit, value: f64) -> f64 {
    match unit {
        Unit::Celsius => value + 273.15,
        Unit::Fahrenheit => (value - 32.0) * 5.0 / 9.0 + 273.15,
        _ => value,
    }
}

fn from_kelvin(unit: Unit, kelvin: f64) -> f64 {
    match unit {
        Unit::Celsius => kelvin - 273.15,
        Unit::Fahrenheit => (kelvin - 273.15) * 9.0 / 5.0 + 32.0,
        _ => kelvin,
    }
}

/// The number at the start of the text and the rest after it: `10km to mi` gives `(10, "km to mi")`.
fn number_prefix(text: &str) -> Option<(f64, &str)> {
    let text = text.trim_start();
    let digits = text.strip_prefix('-').unwrap_or(text);
    let len = digits.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ',')).unwrap_or(digits.len());
    let end = text.len() - digits.len() + len;
    let value = parse_number(&text[..end])?;
    Some((value, text[end..].trim_start()))
}

/// `<number> <unit> to|in|as|= <unit>` as (converted value, from unit, to unit) as typed.
fn convert(text: &str) -> Option<(f64, &str, &str)> {
    let (value, rest) = number_prefix(text)?;
    let words: Vec<&str> = rest.split_whitespace().collect();
    let [from_name, joiner, to_name] = words.as_slice() else { return None };
    if !["to", "in", "as", "=", "->"].contains(&joiner.to_lowercase().as_str()) {
        return None;
    }
    let (from, to) = (unit(from_name)?, unit(to_name)?);
    if dimension(from) != dimension(to) {
        return None;
    }
    let result = match (from, to) {
        (Unit::Scaled(_, a), Unit::Scaled(_, b)) => value * a / b,
        _ => from_kelvin(to, to_kelvin(from, value)),
    };
    result.is_finite().then_some((result, *from_name, *to_name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(query: &str) -> Option<String> {
        answer(query).map(|hit| hit.title)
    }

    #[test]
    fn sums_follow_the_usual_order() {
        assert_eq!(value("2 + 3 * 4").as_deref(), Some("14"));
        assert_eq!(value("(2 + 3) * 4").as_deref(), Some("20"));
        assert_eq!(value("2^10").as_deref(), Some("1024"));
        assert_eq!(value("2^3^2").as_deref(), Some("512"));
        assert_eq!(value("-2^2").as_deref(), Some("-4"));
        assert_eq!(value("10 / 4").as_deref(), Some("2.5"));
        assert_eq!(value("3x4").as_deref(), Some("12"));
        assert_eq!(value("> 6 \u{00f7} 4").as_deref(), Some("1.5"));
        assert_eq!(value("0.1 + 0.2").as_deref(), Some("0.3"));
        assert_eq!(value("1 / 3").as_deref(), Some("0.3333333333"));
        assert_eq!(value("1 - 1").as_deref(), Some("0"));
    }

    #[test]
    fn things_that_are_not_sums_are_left_alone() {
        for query in ["", "42", "-5", "(7)", "echo 1 + 1", "7-zip", "1 +", "(1 + 2", "1 / 0", "x", "notepad", "2 ** 3"] {
            assert_eq!(value(query), None, "{query}");
        }
    }

    #[test]
    fn units_convert_within_their_kind() {
        assert_eq!(value("10 km to mi").as_deref(), Some("6.213711922"));
        assert_eq!(value("10km in miles").as_deref(), Some("6.213711922"));
        assert_eq!(value("1 mile to km").as_deref(), Some("1.609344"));
        assert_eq!(value("100 c to f").as_deref(), Some("212"));
        assert_eq!(value("-40 \u{00b0}F to \u{00b0}C").as_deref(), Some("-40"));
        assert_eq!(value("0 k to c").as_deref(), Some("-273.15"));
        assert_eq!(value("5 lbs to kg").as_deref(), Some("2.26796185"));
        assert_eq!(value("1 gib to mb").as_deref(), Some("1073.741824"));
        assert_eq!(value("90 min to h").as_deref(), Some("1.5"));
        assert_eq!(value("100 km/h to mph").as_deref(), Some("62.13711922"));
        assert_eq!(value("12 in in cm").as_deref(), Some("30.48"));
    }

    #[test]
    fn mismatched_or_unknown_units_give_no_answer() {
        for query in ["10 km to kg", "10 km to parsecs", "km to mi", "10 km", "10 km mi", "10 c to km"] {
            assert_eq!(value(query), None, "{query}");
        }
    }

    #[test]
    fn the_row_copies_the_bare_number_and_shows_the_working() {
        let hit = answer("10 km to mi").unwrap();
        assert_eq!(hit.id, "answer:6.213711922");
        assert!(hit.description.starts_with("10 km = 6.213711922 mi"), "{}", hit.description);
        let sum = answer("2+2").unwrap();
        assert!(sum.description.starts_with("2+2 = 4"), "{}", sum.description);
        assert_eq!(sum.kind, Kind::Answer);
    }

    #[test]
    fn a_comma_is_a_decimal_point_and_the_answer_keeps_it() {
        assert_eq!(value("2,5 * 4").as_deref(), Some("10"));
        assert_eq!(value("0,1 + 0,2").as_deref(), Some("0,3"));
        assert_eq!(value("10 / 4,0").as_deref(), Some("2,5"));
        assert_eq!(value("1,5 km to m").as_deref(), Some("1500"));
        assert_eq!(value("2,5 kg to lb").as_deref(), Some("5,511556555"));
        assert_eq!(answer("1,5 km to m").unwrap().description, "1,5 km = 1500 m \u{00b7} Enter to copy");
        assert_eq!(answer("0,1 + 0,2").unwrap().id, "answer:0,3");
        for query in ["1,5.2 + 1", "1,2,3 + 1", ", + 1"] {
            assert_eq!(value(query), None, "{query}");
        }
    }

    #[test]
    fn numbers_are_short_and_readable() {
        assert_eq!(format_number(1_099_511_627_776.0), "1099511627776");
        assert_eq!(format_number(-0.0), "0");
        assert_eq!(format_number(1e20), "1e20");
        assert_eq!(format_number(1.5e-9), "1.5e-9");
        assert_eq!(format_number(1234567.891), "1234567.891");
    }
}
