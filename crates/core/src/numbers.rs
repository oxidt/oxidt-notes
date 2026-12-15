//! Numbers as people type and read them.
//!
//! - [`edit_text`] is the text a number's edit field shows, and [`parse_text`] the number an
//!   edit field's text stores. A percent is typed as `20` and stored as the fraction `0.2`, so
//!   formulas and rollups read `0.2`; both directions move the decimal point in the text, so
//!   `12.5` → `0.125` → `"12.5"` round-trips without binary noise.
//! - [`format_number`] shows a number in its property's format: grouped, as a percent, with a
//!   currency symbol or code, or with a unit, and with fixed decimals when the property has them.
//!
//! What [`parse_text`] accepts, for every number property:
//!
//! - spaces around the number, and a sign in front;
//! - the property's own unit after the number (`12 kg`, any case), `%` after a percent, and a
//!   currency's symbol or code before or after an amount (`€12`, `12 EUR`);
//! - a comma or a dot as the decimal mark. One separator is always the decimal mark (`20,5` and
//!   `20.5` are both 20.5, and `1,234` is 1.234). With both, the last one is the decimal mark and
//!   the other groups thousands (`1.234,50` and `1,234.50` are both 1234.5). Repeated separators
//!   and spaces group thousands (`1.234.567`, `1 234 567`). Groups must be three digits after the
//!   first, so `12.34.5` is refused.
//!
//! Anything else is refused: letters, other units, exponents, `inf`.
//!
//! That is English reading, the one agents and imports use. A person reads and types numbers
//! in their own language's marks: [`NumberStyle`] holds them (read from a catalog with
//! [`NumberStyle::from_catalog`]), [`localize`] turns this module's English output into them
//! (`€1,234.50` → `1.234,50 €`), and [`parse_text_in`] reads what such a person types. The one
//! difference in reading: where a style groups thousands with a dot, a lone dot followed by
//! exactly three digits groups thousands (`1.234` is 1234 in German); English keeps reading
//! it as the decimal mark.

use serde_json::Value;

use crate::{NumberConfig, NumberFormat};

/// A unit has at most this many characters.
pub const MAX_UNIT_CHARS: usize = 12;
/// Fixed decimals go up to this many places.
pub const MAX_DECIMALS: u8 = 6;

/// The currencies a menu offers by name: ISO code and symbol. Others are typed as a code.
pub const CURRENCIES: [(&str, &str); 5] = [
    ("EUR", "€"),
    ("USD", "$"),
    ("GBP", "£"),
    ("CHF", "CHF"),
    ("JPY", "¥"),
];

/// Checks a number config: a currency code only with the currency format, a unit only with
/// the plain number formats, the unit short and plain, decimals within [`MAX_DECIMALS`]. The
/// error is the field path.
pub fn check(config: &NumberConfig) -> Result<(), String> {
    if let Some(code) = &config.currency
        && (code.len() != 3 || !code.bytes().all(|byte| byte.is_ascii_uppercase()))
    {
        return Err("config.currency".to_owned());
    }
    if let Some(unit) = &config.unit {
        let plain = matches!(
            config.format,
            NumberFormat::Number | NumberFormat::NumberWithCommas
        );
        if !plain || !valid_unit(unit) {
            return Err("config.unit".to_owned());
        }
    }
    if config.decimals.is_some_and(|places| places > MAX_DECIMALS) {
        return Err("config.decimals".to_owned());
    }
    Ok(())
}

/// A unit: trimmed, 1 to [`MAX_UNIT_CHARS`] characters, no digits first, nothing that reads
/// as markup or a number's own marks.
#[must_use]
pub fn valid_unit(unit: &str) -> bool {
    let count = unit.chars().count();
    unit == unit.trim()
        && (1..=MAX_UNIT_CHARS).contains(&count)
        && !unit.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | '+'))
        && !unit
            .chars()
            .any(|c| c.is_control() || matches!(c, '<' | '>' | '&' | '"' | '\'' | '`' | '%'))
}

/// The text a number's edit field shows: the stored number as written, a percent as its
/// percentage (`0.2` → `"20"`).
#[must_use]
pub fn edit_text(number: f64, config: &NumberConfig) -> String {
    let text = number.to_string();
    if config.format == NumberFormat::Percent {
        shift(&text, 2).unwrap_or(text)
    } else {
        text
    }
}

/// The edit text of a stored JSON number, or empty.
#[must_use]
pub fn edit_value(value: Option<&Value>, config: &NumberConfig) -> String {
    value
        .and_then(Value::as_f64)
        .map(|number| edit_text(number, config))
        .unwrap_or_default()
}

/// The marks a language writes numbers with: its decimal and thousands marks, whether a
/// currency symbol goes after the amount (`1.234,50 €`), and whether a percent sign is set
/// apart (`20 %`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NumberStyle {
    pub decimal: char,
    pub group: char,
    pub symbol_after: bool,
    pub percent_space: bool,
}

impl Default for NumberStyle {
    fn default() -> Self {
        Self::ENGLISH
    }
}

impl NumberStyle {
    /// How this crate writes and reads numbers: `€1,234.50`, `20%`.
    pub const ENGLISH: Self = Self {
        decimal: '.',
        group: ',',
        symbol_after: false,
        percent_space: false,
    };

    /// The catalog keys [`Self::from_catalog`] reads: a sample number, a currency amount and
    /// a percent. German translates them as `1.234,5`, `{amount} {symbol}` and `{number} %`.
    pub const KEYS: [&str; 3] = ["1,234.5", "{symbol}{amount}", "{number}%"];

    /// The style a translator gives: `tr` is the app's translator keyed by the English, and
    /// [`Self::KEYS`] are looked up through it. A key it does not translate keeps the English
    /// part; a sample that is not two marks around digits is ignored.
    #[must_use]
    pub fn from_catalog(tr: &dyn Fn(&str) -> String) -> Self {
        let mut style = Self::ENGLISH;
        let sample = tr(Self::KEYS[0]);
        let marks: Vec<char> = sample.chars().filter(|c| !c.is_ascii_digit()).collect();
        if let [group, decimal] = marks[..]
            && group != decimal
            && sample.chars().filter(char::is_ascii_digit).count() == 5
        {
            style.group = group;
            style.decimal = decimal;
        }
        style.symbol_after = tr(Self::KEYS[1]).trim_start().starts_with("{amount}");
        style.percent_space = tr(Self::KEYS[2])
            .strip_prefix("{number}")
            .is_some_and(|rest| rest.trim_end_matches('%').chars().any(char::is_whitespace));
        style
    }
}

/// A number this crate wrote in English ([`format_number`], [`edit_text`], a rollup's or
/// formula's result: `€1,234.50`, `-1,234`, `20%`, `16 h`, `CHF 12.00`, `0.5`) in `style`'s
/// marks: `1.234,50 €`, `-1.234`, `20 %`, `16 h`, `12,00 CHF`, `0,5`. A unit stays where it
/// is. Text that holds no number comes back as it is, and so does anything under
/// [`NumberStyle::ENGLISH`].
#[must_use]
pub fn localize(english: &str, style: &NumberStyle) -> String {
    if *style == NumberStyle::ENGLISH {
        return english.to_owned();
    }
    let (sign, rest) = match english.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", english),
    };
    let Some(start) = rest.find(|c: char| c.is_ascii_digit()) else {
        return english.to_owned();
    };
    let (symbol, rest) = rest.split_at(start);
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == ',' || c == '.'))
        .unwrap_or(rest.len());
    let (digits, after) = rest.split_at(end);
    if symbol.chars().any(|c| c.is_ascii_digit() || c == '-') {
        return english.to_owned();
    }
    let number: String = digits
        .chars()
        .map(|c| match c {
            ',' => style.group,
            '.' => style.decimal,
            other => other,
        })
        .collect();
    let symbol = symbol.trim();
    if after == "%" && style.percent_space {
        format!("{sign}{number}\u{a0}%")
    } else if !symbol.is_empty() && style.symbol_after {
        format!("{sign}{number}\u{a0}{symbol}{after}")
    } else if symbol.is_empty() {
        format!("{sign}{number}{after}")
    } else {
        // The English layout keeps its own spacing (`CHF 12.00`).
        let spaced = &english[sign.len()..sign.len() + start];
        format!("{sign}{spaced}{number}{after}")
    }
}

/// The number an edit field's `text` stores under `config` (see the module doc for what is
/// accepted); a percent is divided by 100. `None`: not a number. English reading: what an
/// agent or an import sends; [`parse_text_in`] reads what a person types in their language.
#[must_use]
pub fn parse_text(text: &str, config: &NumberConfig) -> Option<f64> {
    parse_text_in(text, config, &NumberStyle::ENGLISH)
}

/// [`parse_text`] for a person who writes numbers in `style`: where `style` groups thousands
/// with a dot (or a comma), that mark alone before exactly three digits groups thousands
/// (`1.234` is 1234 in German). Everything else reads as in [`parse_text`].
#[must_use]
pub fn parse_text_in(text: &str, config: &NumberConfig, style: &NumberStyle) -> Option<f64> {
    let mut rest = text.trim();
    if let Some(unit) = config.unit.as_deref() {
        rest = strip_suffix_ignore_case(rest, unit).map_or(rest, str::trim_end);
    }
    let percent = config.format == NumberFormat::Percent;
    if percent && let Some(number) = rest.strip_suffix('%') {
        rest = number.trim_end();
    }
    let marks = currency_marks(config);
    for mark in &marks {
        if let Some(number) = strip_suffix_ignore_case(rest, mark) {
            rest = number.trim_end();
            break;
        }
    }
    let (negative, unsigned) = match rest.chars().next() {
        Some('-' | '−') => (true, rest[rest.chars().next()?.len_utf8()..].trim_start()),
        Some('+') => (false, rest[1..].trim_start()),
        _ => (false, rest),
    };
    let mut digits = unsigned;
    for mark in &marks {
        if let Some(number) = strip_prefix_ignore_case(digits, mark) {
            digits = number.trim_start();
            break;
        }
    }
    let plain = canonical(digits, style)?;
    let plain = if negative { format!("-{plain}") } else { plain };
    let plain = if percent { shift(&plain, -2)? } else { plain };
    plain
        .parse::<f64>()
        .ok()
        .filter(|number| number.is_finite())
}

/// The symbol and code of the config's currency, longest first, for stripping.
fn currency_marks(config: &NumberConfig) -> Vec<&str> {
    if config.format != NumberFormat::Currency {
        return Vec::new();
    }
    let Some(code) = config.currency.as_deref() else {
        return Vec::new();
    };
    let mut marks = vec![code];
    if let Some((_, symbol)) = CURRENCIES.iter().find(|(known, _)| *known == code) {
        marks.push(symbol);
    }
    marks.sort_by_key(|mark| std::cmp::Reverse(mark.len()));
    marks
}

fn strip_suffix_ignore_case<'a>(text: &'a str, suffix: &str) -> Option<&'a str> {
    let at = text.len().checked_sub(suffix.len())?;
    (text.is_char_boundary(at) && text[at..].eq_ignore_ascii_case(suffix)).then(|| &text[..at])
}

fn strip_prefix_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    (text.len() >= prefix.len()
        && text.is_char_boundary(prefix.len())
        && text[..prefix.len()].eq_ignore_ascii_case(prefix))
    .then(|| &text[prefix.len()..])
}

/// `1.234,50`, `1 234.5` or `20,5` as `1234.50`, `1234.5`, `20.5`: digits with one `.` as the
/// decimal mark. `None` for anything else. A style other than English reads its own group
/// mark alone before exactly three digits as grouping (`1.234` in German).
fn canonical(text: &str, style: &NumberStyle) -> Option<String> {
    let space = |c: char| c.is_whitespace() || matches!(c, '\u{a0}' | '\u{2009}' | '\u{202f}');
    if text.is_empty()
        || !text
            .chars()
            .all(|c| c.is_ascii_digit() || c == ',' || c == '.' || space(c))
    {
        return None;
    }
    let commas = text.matches(',').count();
    let dots = text.matches('.').count();
    // The decimal mark: the last of both kinds, or a lone separator.
    let decimal = match (commas, dots) {
        (0, 0) => None,
        (1, 0) | (0, 1) if *style != NumberStyle::ENGLISH && lone_group(text, style.group) => None,
        (_, 0) if commas == 1 => Some(','),
        (0, _) if dots == 1 => Some('.'),
        (_, 0) | (0, _) => None,
        _ => {
            let last = text.rfind([',', '.'])?;
            Some(text[last..].chars().next()?)
        }
    };
    let (whole, fraction) = match decimal {
        Some(mark) => {
            let (whole, fraction) = text.rsplit_once(mark)?;
            if text.matches(mark).count() > 1 {
                return None;
            }
            (whole, fraction)
        }
        None => (text, ""),
    };
    if !fraction.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    // What is left in the whole part groups thousands: one kind of mark, or spaces.
    let groups: Vec<&str> = whole
        .split(|c: char| c == ',' || c == '.' || space(c))
        .collect();
    let grouped = groups.len() > 1;
    if grouped {
        let marks: Vec<char> = whole.chars().filter(|c| !c.is_ascii_digit()).collect();
        let first = marks[0];
        if marks
            .iter()
            .any(|mark| *mark != first && !(space(*mark) && space(first)))
            || Some(first) == decimal
        {
            return None;
        }
        let (head, tail) = groups.split_first()?;
        if !(1..=3).contains(&head.len()) || tail.iter().any(|group| group.len() != 3) {
            return None;
        }
    }
    let whole: String = groups.concat();
    if whole.is_empty() && fraction.is_empty() {
        return None;
    }
    let whole = if whole.is_empty() {
        "0".to_owned()
    } else {
        whole
    };
    Some(if fraction.is_empty() {
        whole
    } else {
        format!("{whole}.{fraction}")
    })
}

/// Whether `text`'s one separator is `group` with one to three digits before it and exactly
/// three after (`1.234`, `-` already gone).
fn lone_group(text: &str, group: char) -> bool {
    text.split_once(group).is_some_and(|(head, tail)| {
        (1..=3).contains(&head.len())
            && head.chars().all(|c| c.is_ascii_digit())
            && tail.len() == 3
            && tail.chars().all(|c| c.is_ascii_digit())
    })
}

/// Moves the decimal point of a plain decimal text (`-12.5`) by `places` (right when positive),
/// without leading or trailing zeros. `None` for text that is not plain decimal.
fn shift(text: &str, places: i32) -> Option<String> {
    let (sign, digits) = match text.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", text),
    };
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    if whole.is_empty() && fraction.is_empty()
        || !whole
            .chars()
            .chain(fraction.chars())
            .all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let all: String = format!("{whole}{fraction}");
    let point = i32::try_from(whole.len()).ok()? + places;
    let (whole, fraction) = if point <= 0 {
        (
            "0".to_owned(),
            format!("{}{all}", "0".repeat(usize::try_from(-point).ok()?)),
        )
    } else if usize::try_from(point).ok()? >= all.len() {
        let extra = usize::try_from(point).ok()? - all.len();
        (format!("{all}{}", "0".repeat(extra)), String::new())
    } else {
        let at = usize::try_from(point).ok()?;
        (all[..at].to_owned(), all[at..].to_owned())
    };
    let whole = whole.trim_start_matches('0');
    let whole = if whole.is_empty() { "0" } else { whole };
    let fraction = fraction.trim_end_matches('0');
    let sign = if whole == "0" && fraction.is_empty() {
        ""
    } else {
        sign
    };
    Some(if fraction.is_empty() {
        format!("{sign}{whole}")
    } else {
        format!("{sign}{whole}.{fraction}")
    })
}

/// An integer without `.0`, anything else as written.
pub(crate) fn plain(number: f64) -> String {
    if number.fract() == 0.0 && number.abs() < 1e15 {
        format!("{number:.0}")
    } else {
        number.to_string()
    }
}

/// `number` with `places` decimals, halves rounded away from zero (`2.25` → `2.3`).
fn rounded(number: f64, places: u8) -> String {
    let scale = 10f64.powi(i32::from(places));
    let number = (number * scale).round() / scale;
    let text = format!("{number:.*}", usize::from(places));
    // No `-0.0`.
    if text
        .trim_start_matches('-')
        .chars()
        .all(|c| c == '0' || c == '.')
    {
        text.trim_start_matches('-').to_owned()
    } else {
        text
    }
}

/// `1234567.5` as `1,234,567.5`.
fn grouped(shown: &str) -> String {
    let (sign, digits) = match shown.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", shown),
    };
    let (whole, fraction) = match digits.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (digits, None),
    };
    let mut out = String::from(sign);
    for (at, digit) in whole.chars().enumerate() {
        if at > 0 && (whole.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    if let Some(fraction) = fraction {
        out.push('.');
        out.push_str(fraction);
    }
    out
}

/// A number in its property's format: `1234.5`, `1,234.5`, `50%` for 0.5, `€1,234.50`,
/// `CHF 1,234.50`, `¥1,235`, `1,234.50 SEK`, `16 h` (with a thin space). Fixed decimals round;
/// without them a number shows as written, a currency with two places (none for yen).
#[must_use]
pub fn format_number(number: f64, config: &NumberConfig) -> String {
    let fixed = |places: u8| rounded(number, places);
    match config.format {
        NumberFormat::Number | NumberFormat::NumberWithCommas => {
            let text = config.decimals.map_or_else(|| plain(number), fixed);
            let text = if config.format == NumberFormat::NumberWithCommas {
                grouped(&text)
            } else {
                text
            };
            match &config.unit {
                Some(unit) => format!("{text}\u{2009}{unit}"),
                None => text,
            }
        }
        NumberFormat::Percent => {
            let text = match config.decimals {
                Some(places) => rounded(number * 100.0, places),
                // Rounded to hide binary noise such as 0.07 * 100 = 7.000000000000001.
                None => shift(&number.to_string(), 2)
                    .unwrap_or_else(|| plain((number * 1e12).round() / 1e10)),
            };
            format!("{}%", grouped(&text))
        }
        NumberFormat::Currency => {
            let code = config.currency.as_deref();
            let places = config
                .decimals
                .unwrap_or(if code == Some("JPY") { 0 } else { 2 });
            let amount = grouped(&rounded(number.abs(), places));
            let sign = if number < 0.0 && amount.chars().any(|c| matches!(c, '1'..='9')) {
                "-"
            } else {
                ""
            };
            match code {
                None => format!("{sign}{amount}"),
                Some("CHF") => format!("{sign}CHF {amount}"),
                Some(code) => match CURRENCIES.iter().find(|(known, _)| *known == code) {
                    Some((_, symbol)) => format!("{sign}{symbol}{amount}"),
                    None => format!("{sign}{amount} {code}"),
                },
            }
        }
    }
}

/// What a number field says it takes, as a short hint: `%`, `€`, `h`, or nothing.
#[must_use]
pub fn suffix_hint(config: &NumberConfig) -> Option<String> {
    match config.format {
        NumberFormat::Percent => Some("%".to_owned()),
        NumberFormat::Currency => config.currency.as_deref().map(|code| {
            CURRENCIES
                .iter()
                .find(|(known, _)| *known == code)
                .map_or(code, |(_, symbol)| symbol)
                .to_owned()
        }),
        _ => config.unit.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(format: NumberFormat) -> NumberConfig {
        NumberConfig {
            format,
            ..NumberConfig::default()
        }
    }

    fn with_unit(unit: &str) -> NumberConfig {
        NumberConfig {
            unit: Some(unit.to_owned()),
            ..NumberConfig::default()
        }
    }

    fn money(code: &str) -> NumberConfig {
        NumberConfig {
            format: NumberFormat::Currency,
            currency: Some(code.to_owned()),
            ..NumberConfig::default()
        }
    }

    #[test]
    fn a_percent_is_typed_as_its_percentage_and_stored_as_a_fraction() {
        let percent = config(NumberFormat::Percent);
        assert_eq!(parse_text("20", &percent), Some(0.2));
        assert_eq!(parse_text("20%", &percent), Some(0.2));
        assert_eq!(parse_text(" 20 % ", &percent), Some(0.2));
        assert_eq!(parse_text("20,5", &percent), Some(0.205));
        assert_eq!(parse_text("20.5", &percent), Some(0.205));
        assert_eq!(parse_text("12.5", &percent), Some(0.125));
        assert_eq!(edit_text(0.2, &percent), "20");
        assert_eq!(edit_text(0.125, &percent), "12.5");
        assert_eq!(edit_text(2.0, &percent), "200");
        assert_eq!(edit_text(-0.005, &percent), "-0.5");
        assert_eq!(edit_text(0.0, &percent), "0");
        assert_eq!(format_number(0.2, &percent), "20%");
    }

    #[test]
    fn percents_round_trip_without_binary_noise() {
        let percent = config(NumberFormat::Percent);
        for typed in [
            "12.5", "7", "29", "33.3", "0.07", "0.29", "100", "-4.25", "1234.5",
        ] {
            let stored = parse_text(typed, &percent).unwrap();
            assert_eq!(edit_text(stored, &percent), typed, "{typed} → {stored}");
            assert_eq!(
                parse_text(&edit_text(stored, &percent), &percent),
                Some(stored)
            );
        }
        // The stored fraction is the decimal the person meant, not 33.3 / 100.
        assert_eq!(parse_text("33.3", &percent), Some(0.333));
        assert_eq!(parse_text("29", &percent), Some(0.29));
        assert_eq!(parse_text("7", &percent), Some(0.07));
        // Fractions that are not exactly representable still show as typed.
        assert_eq!(edit_text(0.07, &percent), "7");
        assert_eq!(edit_text(0.29, &percent), "29");
        assert_eq!(edit_text(0.333, &percent), "33.3");
        assert_eq!(format_number(0.07, &percent), "7%");
        assert_eq!(format_number(0.29, &percent), "29%");
        assert_eq!(format_number(0.333, &percent), "33.3%");
    }

    #[test]
    fn other_numbers_edit_as_stored() {
        let plain = config(NumberFormat::Number);
        assert_eq!(edit_text(12.0, &plain), "12");
        assert_eq!(edit_text(0.07, &plain), "0.07");
        assert_eq!(parse_text("0.07", &plain), Some(0.07));
        assert_eq!(edit_text(1234.5, &money("EUR")), "1234.5");
    }

    #[test]
    fn commas_and_dots_follow_one_rule() {
        let plain = config(NumberFormat::Number);
        let parse = |text: &str| parse_text(text, &plain);
        assert_eq!(parse("20,5"), Some(20.5));
        assert_eq!(parse("20.5"), Some(20.5));
        assert_eq!(parse(" -3 "), Some(-3.0));
        assert_eq!(parse("+3"), Some(3.0));
        assert_eq!(parse(",5"), Some(0.5));
        // One separator is the decimal mark, whichever it is.
        assert_eq!(parse("1,234"), Some(1.234));
        assert_eq!(parse("1.234"), Some(1.234));
        // With both, the last one is.
        assert_eq!(parse("1.234,50"), Some(1234.5));
        assert_eq!(parse("1,234.50"), Some(1234.5));
        assert_eq!(parse("1,234,567.5"), Some(1_234_567.5));
        // Repeated marks and spaces group thousands.
        assert_eq!(parse("1.234.567"), Some(1_234_567.0));
        assert_eq!(parse("1,234,567"), Some(1_234_567.0));
        assert_eq!(parse("1 234 567"), Some(1_234_567.0));
        assert_eq!(parse("1 234,5"), Some(1234.5));
        for bad in [
            "",
            "-",
            "twelve",
            "1e5",
            "inf",
            "NaN",
            "12.34.5",
            "1,23,456",
            "1.234.56",
            "1,2.3,4",
            "12kg",
            "20%",
            "1.234,567.8",
            "€5",
            "1..2",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
        // A trailing mark with digits before it is fine on its own.
        assert_eq!(parse("20."), Some(20.0));
        assert_eq!(parse("5,"), Some(5.0));
    }

    #[test]
    fn a_unit_or_currency_may_be_typed_along() {
        assert_eq!(parse_text("12 kg", &with_unit("kg")), Some(12.0));
        assert_eq!(parse_text("12kg", &with_unit("kg")), Some(12.0));
        assert_eq!(parse_text("12 KG", &with_unit("kg")), Some(12.0));
        assert_eq!(parse_text("12 km", &with_unit("kg")), None);
        assert_eq!(parse_text("1,5 h", &with_unit("h")), Some(1.5));
        assert_eq!(parse_text("€1.234,50", &money("EUR")), Some(1234.5));
        assert_eq!(parse_text("-€5", &money("EUR")), Some(-5.0));
        assert_eq!(parse_text("12 EUR", &money("EUR")), Some(12.0));
        assert_eq!(parse_text("CHF 12.50", &money("CHF")), Some(12.5));
        assert_eq!(parse_text("12 SEK", &money("SEK")), Some(12.0));
        assert_eq!(parse_text("$12", &money("EUR")), None);
    }

    #[test]
    fn formats_show_units_symbols_and_decimals() {
        assert_eq!(
            format_number(1234567.0, &config(NumberFormat::Number)),
            "1234567"
        );
        let commas = config(NumberFormat::NumberWithCommas);
        assert_eq!(format_number(1234567.5, &commas), "1,234,567.5");
        assert_eq!(format_number(-1234.0, &commas), "-1,234");
        assert_eq!(format_number(1234.5, &money("EUR")), "€1,234.50");
        assert_eq!(format_number(1234.5, &money("USD")), "$1,234.50");
        assert_eq!(format_number(1234.5, &money("GBP")), "£1,234.50");
        assert_eq!(format_number(1234.5, &money("CHF")), "CHF 1,234.50");
        assert_eq!(format_number(1234.5, &money("JPY")), "¥1,235");
        assert_eq!(format_number(1234.5, &money("SEK")), "1,234.50 SEK");
        assert_eq!(format_number(-0.5, &money("EUR")), "-€0.50");
        assert_eq!(format_number(-0.001, &money("EUR")), "€0.00");
        let currency_only = config(NumberFormat::Currency);
        assert_eq!(format_number(3.0, &currency_only), "3.00");
        assert_eq!(format_number(16.0, &with_unit("h")), "16\u{2009}h");
        let one_place = NumberConfig {
            decimals: Some(1),
            ..with_unit("h")
        };
        assert_eq!(format_number(16.0, &one_place), "16.0\u{2009}h");
        assert_eq!(format_number(2.25, &one_place), "2.3\u{2009}h");
        let none = NumberConfig {
            decimals: Some(0),
            ..commas.clone()
        };
        assert_eq!(format_number(1234.6, &none), "1,235");
        let percent_one = NumberConfig {
            decimals: Some(1),
            ..config(NumberFormat::Percent)
        };
        assert_eq!(format_number(0.12345, &percent_one), "12.3%");
        let yen_two = NumberConfig {
            decimals: Some(2),
            ..money("JPY")
        };
        assert_eq!(format_number(5.0, &yen_two), "¥5.00");
    }

    const GERMAN: NumberStyle = NumberStyle {
        decimal: ',',
        group: '.',
        symbol_after: true,
        percent_space: true,
    };

    fn german_catalog(key: &str) -> String {
        match key {
            "1,234.5" => "1.234,5".to_owned(),
            "{symbol}{amount}" => "{amount} {symbol}".to_owned(),
            "{number}%" => "{number} %".to_owned(),
            other => other.to_owned(),
        }
    }

    #[test]
    fn a_style_is_read_from_the_catalog() {
        assert_eq!(NumberStyle::from_catalog(&german_catalog), GERMAN);
        assert_eq!(
            NumberStyle::from_catalog(&str::to_owned),
            NumberStyle::ENGLISH
        );
        // A sample that is not two marks around five digits is ignored.
        let odd = |key: &str| {
            if key == "1,234.5" {
                "1234".to_owned()
            } else {
                key.to_owned()
            }
        };
        assert_eq!(NumberStyle::from_catalog(&odd), NumberStyle::ENGLISH);
        let swiss = |key: &str| {
            if key == "1,234.5" {
                "1’234.5".to_owned()
            } else {
                key.to_owned()
            }
        };
        assert_eq!(NumberStyle::from_catalog(&swiss).group, '’');
    }

    #[test]
    fn numbers_show_in_a_languages_marks() {
        let de =
            |number: f64, config: &NumberConfig| localize(&format_number(number, config), &GERMAN);
        assert_eq!(de(1234.5, &money("EUR")), "1.234,50\u{a0}€");
        assert_eq!(de(-0.5, &money("EUR")), "-0,50\u{a0}€");
        assert_eq!(de(1234.5, &money("USD")), "1.234,50\u{a0}$");
        assert_eq!(de(12.0, &money("CHF")), "12,00\u{a0}CHF");
        assert_eq!(de(1234.5, &money("SEK")), "1.234,50 SEK");
        assert_eq!(de(0.2, &config(NumberFormat::Percent)), "20\u{a0}%");
        assert_eq!(de(-0.125, &config(NumberFormat::Percent)), "-12,5\u{a0}%");
        assert_eq!(de(0.5, &config(NumberFormat::Number)), "0,5");
        assert_eq!(de(16.0, &with_unit("h")), "16\u{2009}h");
        assert_eq!(
            de(
                16.5,
                &NumberConfig {
                    decimals: Some(1),
                    ..with_unit("h")
                }
            ),
            "16,5\u{2009}h"
        );
        assert_eq!(
            de(-1234567.5, &config(NumberFormat::NumberWithCommas)),
            "-1.234.567,5"
        );
        // Edit text has no groups: its dot is a decimal mark.
        assert_eq!(
            localize(&edit_text(1.234, &config(NumberFormat::Number)), &GERMAN),
            "1,234"
        );
        // English, and text without a number, stay as they are.
        assert_eq!(localize("€1,234.50", &NumberStyle::ENGLISH), "€1,234.50");
        assert_eq!(
            localize("CHF 1,234.50", &NumberStyle::ENGLISH),
            "CHF 1,234.50"
        );
        assert_eq!(localize("Done", &GERMAN), "Done");
        assert_eq!(localize("", &GERMAN), "");
    }

    #[test]
    fn a_person_types_in_their_languages_marks() {
        let plain = config(NumberFormat::Number);
        let de = |text: &str| parse_text_in(text, &plain, &GERMAN);
        // A lone dot before exactly three digits groups thousands in German...
        assert_eq!(de("1.234"), Some(1234.0));
        assert_eq!(de("-1.234"), Some(-1234.0));
        assert_eq!(de("12.345"), Some(12345.0));
        // ...any other lone separator is the decimal mark.
        assert_eq!(de("1,234"), Some(1.234));
        assert_eq!(de("0.5"), Some(0.5));
        assert_eq!(de("1.5"), Some(1.5));
        assert_eq!(de("1.2345"), Some(1.2345));
        assert_eq!(de("1234.5"), Some(1234.5));
        assert_eq!(de("20,5"), Some(20.5));
        // Both marks read the same in either language.
        assert_eq!(de("1.234,50"), Some(1234.5));
        assert_eq!(de("1,234.50"), Some(1234.5));
        assert_eq!(parse_text("1.234,50", &plain), Some(1234.5));
        // English reading is unchanged: agents and imports.
        assert_eq!(parse_text("1.234", &plain), Some(1.234));
        assert_eq!(
            parse_text_in("1.234", &plain, &NumberStyle::ENGLISH),
            Some(1.234)
        );
        // Percents, currencies and units as a German reader types them.
        let percent = config(NumberFormat::Percent);
        assert_eq!(parse_text_in("20", &percent, &GERMAN), Some(0.2));
        assert_eq!(parse_text_in("20 %", &percent, &GERMAN), Some(0.2));
        assert_eq!(parse_text_in("20\u{a0}%", &percent, &GERMAN), Some(0.2));
        assert_eq!(parse_text_in("12,5 %", &percent, &GERMAN), Some(0.125));
        assert_eq!(parse_text_in("-12,5", &percent, &GERMAN), Some(-0.125));
        let euro = money("EUR");
        assert_eq!(parse_text_in("1.234,50 €", &euro, &GERMAN), Some(1234.5));
        assert_eq!(parse_text_in("1.234 €", &euro, &GERMAN), Some(1234.0));
        assert_eq!(
            parse_text_in("-1.234,50\u{a0}€", &euro, &GERMAN),
            Some(-1234.5)
        );
        assert_eq!(parse_text_in("€1.234", &euro, &GERMAN), Some(1234.0));
        assert_eq!(parse_text_in("12 EUR", &euro, &GERMAN), Some(12.0));
        assert_eq!(
            parse_text_in("1.500 h", &with_unit("h"), &GERMAN),
            Some(1500.0)
        );
        assert_eq!(parse_text_in("1,5 h", &with_unit("h"), &GERMAN), Some(1.5));
        // What it shows, it reads back.
        for (number, config) in [
            (1234.5, money("EUR")),
            (-0.5, money("EUR")),
            (0.125, config(NumberFormat::Percent)),
            (1.234, config(NumberFormat::Number)),
            (1234567.5, config(NumberFormat::NumberWithCommas)),
            (16.5, with_unit("h")),
        ] {
            let shown = localize(&format_number(number, &config), &GERMAN);
            assert_eq!(
                parse_text_in(&shown, &config, &GERMAN),
                Some(number),
                "{shown}"
            );
            let edit = localize(&edit_text(number, &config), &GERMAN);
            assert_eq!(
                parse_text_in(&edit, &config, &GERMAN),
                Some(number),
                "{edit}"
            );
        }
        for bad in ["1.23.4", "1..2", "12.34.5", "€", "1.234.56"] {
            assert_eq!(de(bad), None, "{bad}");
        }
    }

    #[test]
    fn configs_are_checked() {
        assert!(check(&with_unit("h")).is_ok());
        assert!(check(&with_unit("km/h")).is_ok());
        assert_eq!(check(&with_unit("")), Err("config.unit".to_owned()));
        assert_eq!(check(&with_unit(" h")), Err("config.unit".to_owned()));
        assert_eq!(check(&with_unit("<b>")), Err("config.unit".to_owned()));
        assert_eq!(check(&with_unit("2x")), Err("config.unit".to_owned()));
        assert_eq!(
            check(&with_unit("a very long unit")),
            Err("config.unit".to_owned())
        );
        let percent_unit = NumberConfig {
            format: NumberFormat::Percent,
            ..with_unit("h")
        };
        assert_eq!(check(&percent_unit), Err("config.unit".to_owned()));
        let money_unit = NumberConfig {
            unit: Some("h".to_owned()),
            ..money("EUR")
        };
        assert_eq!(check(&money_unit), Err("config.unit".to_owned()));
        assert_eq!(check(&money("eur")), Err("config.currency".to_owned()));
        let many = NumberConfig {
            decimals: Some(7),
            ..NumberConfig::default()
        };
        assert_eq!(check(&many), Err("config.decimals".to_owned()));
    }
}
