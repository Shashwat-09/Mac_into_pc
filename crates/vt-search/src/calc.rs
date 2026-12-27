//! Calculator: a small recursive-descent parser.
//!
//! ```text
//! sum     = product (("+" | "-") product)*      "200+10%" adds 10% of 200, also "200 + 10% gst"; 20% + 30% is 50%
//! product = sign (("*" | "/" | "of") sign)*     "of" only after a percentage, also "18% gst on 4500"; 2pi is 2 times pi
//! sign    = ("-" | "+") sign | power            so -2^2 = -4
//! power   = percent ("^" sign)?                 right to left
//! percent = atom "%"?
//! atom    = money? (number times? | "(" sum ")" | "sqrt(" sum ")" | "pi") money?
//! times   = "k" | "lakh" | "crore" ...          money = "$" | "rs" | "rupees" ...
//! ```
//! Money is kept apart from plain numbers: two currencies in one sum, or money times money, have no answer.
//! Every value is an f64 plus, while each step is exact, the exact decimal: so 0.1+0.2 is 0.3,
//! 123456789*987654321 has all its digits, and 1-0.99999999999 is 0.00000000001.
use crate::{Hit, Kind, ANSWER};

/// Longer text is not a calculation; this also bounds the recursion.
const MAX_CHARS: usize = 200;
/// Whole numbers up to 2^53 are exact in f64.
pub(crate) const EXACT_LIMIT: f64 = 9_007_199_254_740_992.0;
/// Significant digits shown when the exact value is not known.
const DIGITS: usize = 15;
/// An exact fraction with more digits than this is shown rounded.
const MAX_EXACT_DIGITS: usize = 20;
const MAX_SCALE: u32 = 36;

/// The exact value m / 10^s.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Dec {
    m: i128,
    s: u32,
}

impl Dec {
    fn new(mut m: i128, mut s: u32) -> Option<Dec> {
        while s > 0 && m % 10 == 0 {
            m /= 10;
            s -= 1;
        }
        (s <= MAX_SCALE).then_some(Dec { m, s })
    }
    fn whole(m: i128) -> Dec {
        Dec { m, s: 0 }
    }
    fn widen(self, s: u32) -> Option<i128> {
        self.m.checked_mul(10i128.checked_pow(s - self.s)?)
    }
    fn add(self, other: Dec) -> Option<Dec> {
        let s = self.s.max(other.s);
        Dec::new(self.widen(s)?.checked_add(other.widen(s)?)?, s)
    }
    fn neg(self) -> Option<Dec> {
        Some(Dec { m: self.m.checked_neg()?, s: self.s })
    }
    fn mul(self, other: Dec) -> Option<Dec> {
        Dec::new(self.m.checked_mul(other.m)?, self.s + other.s)
    }
    /// Only when the quotient ends: 1/8 yes, 1/3 no.
    fn div(self, other: Dec) -> Option<Dec> {
        if other.m == 0 {
            return None;
        }
        for extra in 0..=MAX_SCALE {
            let n = self.m.checked_mul(10i128.checked_pow(extra)?)?;
            if n.checked_rem(other.m)? == 0 {
                return Dec::new(n.checked_div(other.m)?.checked_mul(10i128.checked_pow(other.s)?)?, self.s + extra);
            }
        }
        None
    }
    fn pow(self, exponent: Dec) -> Option<Dec> {
        if exponent.s != 0 {
            return None;
        }
        let n = u32::try_from(exponent.m.unsigned_abs()).ok().filter(|n| *n <= 512)?;
        let power = Dec::new(self.m.checked_pow(n)?, self.s.checked_mul(n)?)?;
        if exponent.m < 0 { Dec::whole(1).div(power) } else { Some(power) }
    }
    /// Rounded to `n` significant digits, half away from zero.
    fn rounded(self, n: usize) -> String {
        let all = self.m.unsigned_abs().to_string();
        let mut exponent = all.len() as i32 - 1 - self.s as i32;
        let mut lead: u128 = all[..n.min(all.len())].parse().unwrap_or(0);
        if all.as_bytes().get(n).is_some_and(|d| *d >= b'5') {
            lead += 1;
            if lead.to_string().len() > n {
                lead /= 10;
                exponent += 1;
            }
        }
        let digits = lead.to_string();
        layout(self.m < 0, digits.trim_end_matches('0'), exponent, 40)
    }

    fn to_f64(self) -> Option<f64> {
        self.text().0.parse().ok()
    }

    /// Plain text and the number of significant digits.
    fn text(self) -> (String, usize) {
        let digits = self.m.unsigned_abs().to_string();
        let exponent = digits.len() as i32 - 1 - self.s as i32;
        let digits = digits.trim_end_matches('0');
        (layout(self.m < 0, digits, exponent, 40), digits.len())
    }
}

#[derive(Clone, Copy, Debug)]
struct Val {
    f: f64,
    exact: Option<Dec>,
    money: bool,
}

impl Val {
    /// While the exact value is known the f64 is taken from it, so it carries no rounding noise.
    fn new(f: f64, exact: Option<Dec>) -> Option<Val> {
        let f = exact.and_then(Dec::to_f64).unwrap_or(f);
        f.is_finite().then_some(Val { f, exact, money: false })
    }
    fn neg(self) -> Val {
        Val { f: -self.f, exact: self.exact.and_then(Dec::neg), money: self.money }
    }
    fn mul(self, other: Val) -> Option<Val> {
        let f = self.f * other.f;
        // Too small for a f64: no answer is better than a wrong 0.
        if (self.money && other.money) || (f == 0.0 && self.f != 0.0 && other.f != 0.0) {
            return None;
        }
        Some(Val { money: self.money || other.money, ..Val::new(f, both(self, other, Dec::mul))? })
    }
    fn div(self, other: Val) -> Option<Val> {
        let f = self.f / other.f;
        if other.f == 0.0 || (other.money && !self.money) || (f == 0.0 && self.f != 0.0) {
            return None;
        }
        Some(Val { money: self.money && !other.money, ..Val::new(f, both(self, other, Dec::div))? })
    }
    /// Money for reading: whole, or two decimals. None when that would show nothing or too much.
    fn money_text(self) -> Option<String> {
        let hundredths = match self.exact {
            Some(Dec { m, s }) if s > 2 => {
                let unit = 10i128.checked_pow(s - 2)?;
                m / unit + if (m % unit).abs() >= unit / 2 { m.signum() } else { 0 }
            }
            Some(d) => d.widen(2)?,
            None if self.f.abs() < 1e13 => (self.f * 100.0).round() as i128,
            None => return None,
        };
        if hundredths == 0 && self.f != 0.0 {
            return None;
        }
        let (sign, size) = (if hundredths < 0 { "-" } else { "" }, hundredths.unsigned_abs());
        let decimals = if size % 100 == 0 { String::new() } else { format!(".{:02}", size % 100) };
        Some(format!("{sign}{}{decimals}", size / 100))
    }
}

fn both(a: Val, b: Val, op: fn(Dec, Dec) -> Option<Dec>) -> Option<Dec> {
    op(a.exact?, b.exact?)
}

struct Answer {
    value: Val,
    /// To be shown as a percentage: 0.5 is 50%.
    percents: bool,
    currency: Option<&'static str>,
    indian: bool,
}

/// The value of `text`, or None when it is not a calculation or has no finite result.
pub fn eval(text: &str) -> Option<f64> {
    let v = evaluate(text)?.value;
    Some(v.exact.and_then(|d| d.text().0.parse().ok()).unwrap_or(v.f))
}

fn evaluate(text: &str) -> Option<Answer> {
    let text = text.trim();
    let text = text.strip_suffix('=').unwrap_or(text).trim_end();
    let chars: Vec<char> = text.chars().take(MAX_CHARS + 1).collect();
    if chars.len() > MAX_CHARS || is_date_or_phone(text) {
        return None;
    }
    let mut p = Parser { chars: &chars, at: 0, worked: false, currency: None, indian: false };
    let (value, percents) = p.sum()?;
    // Leftover text, or only a number (also "-7", "(7)", "pi", "5 lakh"): not a calculation.
    (p.peek().is_none() && p.worked).then_some(Answer { value, percents, currency: p.currency, indian: p.indian })
}

pub fn hit(text: &str) -> Option<Hit> {
    let Answer { mut value, percents, currency, indian } = evaluate(text)?;
    if percents {
        value = value.mul(Val::new(100.0, Some(Dec::whole(100)))?)?;
    }
    let (shown, rounded) = match (value.money.then(|| value.money_text()).flatten(), value.exact) {
        (Some(text), _) => (text, false),
        (None, Some(d)) => match d.text() {
            (text, digits) if d.s == 0 || digits <= MAX_EXACT_DIGITS => (text, false),
            _ => (d.rounded(DIGITS), true),
        },
        (None, None) => (float_text(value.f), value.f.abs() >= 1e15),
    };
    let subtitle = if rounded {
        format!("Rounded to {DIGITS} digits")
    } else {
        format!("{} =", text.trim().trim_end_matches('=').trim_end())
    };
    let grouped = if indian { group_indian(&shown) } else { group(&shown) };
    let title = match (currency.filter(|_| value.money), grouped.strip_prefix('-')) {
        (Some(sign), Some(size)) => format!("-{sign}{size}"),
        (Some(sign), None) => format!("{sign}{grouped}"),
        (None, _) if percents => format!("{grouped}%"),
        (None, _) => grouped,
    };
    Some(Hit { kind: Kind::Calc, title, subtitle, target: shown, score: ANSWER, modified: None, size: None })
}

/// Whole numbers up to 2^53 in full, everything else with 15 significant digits.
pub(crate) fn float_text(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() <= EXACT_LIMIT {
        format!("{:.0}", value + 0.0)
    } else {
        plain(value, DIGITS)
    }
}

/// Typed without spaces, commas, decimals or brackets, these are not sums:
/// dates (21/12/26, 5-6-24, 2026-12-21), year ranges up to ten years (1999-2003, 2025-26), month and year (12/2026, 06-2024, 2024-06),
/// phone numbers (+91-..., 91-98250-12345, 022-23456789, 415-555-2671, 1-800-555-1234, 1800-209-4567, 98765-43210, 9825-012345)
/// and card numbers (1234-5678-9012, 4111-1111-1111-1111).
/// Everything else is calculated: 555-1234, 24/7, 50000-12000, 1000/10/2, and all of these with spaces around the minus.
fn is_date_or_phone(text: &str) -> bool {
    if let Some(rest) = text.strip_prefix('+') {
        return rest.starts_with(|c: char| c.is_ascii_digit()) && rest.chars().all(|c| c.is_ascii_digit() || c == '-');
    }
    let Some(sep) = text.chars().find(|c| matches!(c, '-' | '/')) else { return false };
    let groups: Vec<&str> = text.split(sep).collect();
    if groups.iter().any(|g| g.is_empty() || !g.bytes().all(|b| b.is_ascii_digit())) {
        return false;
    }
    let value = |g: &str| if g.len() > 9 { u64::MAX } else { g.parse().unwrap_or(u64::MAX) };
    let year = |g: &str| g.len() == 4 && (1900..=2099).contains(&value(g));
    let month = |g: &str| g.len() <= 2 && (1..=12).contains(&value(g));
    let day = |g: &str| g.len() <= 2 && (1..=31).contains(&value(g));
    let sizes: Vec<usize> = groups.iter().map(|g| g.len()).collect();
    match (sep, groups.as_slice()) {
        (_, [a, b, c]) if ((month(a) && day(b)) || (day(a) && month(b))) && (c.len() == 2 || year(c)) => true,
        // Year first is written with two-digit month and day: 2026-12-21, but 2000-10-5 is a sum.
        (_, [a, b, c]) if year(a) && b.len() == 2 && c.len() == 2 && month(b) && day(c) => true,
        // A range spans a few years: 1999-2003; 1998-2026 is a sum.
        ('-', [a, b]) if year(a) && year(b) && value(b) > value(a) && value(b) - value(a) <= 10 => true,
        ('-', [a, b]) if year(a) && b.len() == 2 && value(b) == (value(a) + 1) % 100 => true,
        ('-', [a, b]) if year(a) && b.len() == 2 && month(b) => true,
        (_, [a, b]) if month(a) && year(b) => true,
        ('-', _) => {
            let digits = sizes.iter().sum::<usize>();
            (groups[0].starts_with('0') && digits >= 9)
                || (groups[0] == "91" && digits == 12)
                || (matches!(groups[0], "1800" | "1860") && (sizes == [4, 3, 4] || sizes == [4, 2, 4]))
                || sizes == [4, 4, 4]
                || sizes == [4, 4, 4, 4]
                || (sizes == [4, 6] && groups[0].starts_with(['6', '7', '8', '9']))
                || sizes == [3, 3, 4]
                || sizes == [1, 3, 3, 4]
                || (sizes == [5, 5] && groups[0].starts_with(['6', '7', '8', '9']) && !groups.iter().any(|g| g.ends_with("000")))
        }
        _ => false,
    }
}

/// Words after a number that make it larger. The bool: digits are then grouped the Indian way.
const TIMES: &[(&str, i128, bool)] = &[
    ("k", 1_000, false), ("thousand", 1_000, false), ("million", 1_000_000, false), ("billion", 1_000_000_000, false),
    ("lakh", 100_000, true), ("lakhs", 100_000, true), ("lac", 100_000, true), ("lacs", 100_000, true),
    ("crore", 10_000_000, true), ("crores", 10_000_000, true), ("cr", 10_000_000, true),
];

/// What one of the words above stands for.
pub(crate) fn times(word: &str) -> Option<f64> {
    TIMES.iter().find(|t| t.0 == word).map(|t| t.1 as f64)
}

/// "pounds" is left out: that is a weight as well.
const MONEY: &[(&str, &str)] = &[
    ("$", "$"), ("usd", "$"), ("dollars", "$"), ("dollar", "$"),
    ("\u{20b9}", "\u{20b9}"), ("rs", "\u{20b9}"), ("inr", "\u{20b9}"), ("rupees", "\u{20b9}"), ("rupee", "\u{20b9}"),
    ("\u{20ac}", "\u{20ac}"), ("eur", "\u{20ac}"), ("euros", "\u{20ac}"), ("euro", "\u{20ac}"),
    ("\u{a3}", "\u{a3}"), ("gbp", "\u{a3}"), ("\u{a5}", "\u{a5}"), ("jpy", "\u{a5}"), ("yen", "\u{a5}"),
];

struct Parser<'a> {
    chars: &'a [char],
    at: usize,
    /// True once an operator, percent sign or function was used.
    worked: bool,
    currency: Option<&'static str>,
    /// Lakh, crore, rupees or 1,00,000 was typed.
    indian: bool,
}

impl Parser<'_> {
    fn peek(&mut self) -> Option<char> {
        while self.chars.get(self.at).is_some_and(|c| c.is_whitespace()) {
            self.at += 1;
        }
        self.chars.get(self.at).copied()
    }

    /// Take the next character if it is one of `any`.
    fn take(&mut self, any: &str) -> bool {
        let found = self.peek().is_some_and(|c| any.contains(c));
        self.at += usize::from(found);
        found
    }

    fn take_word(&mut self, word: &str) -> bool {
        self.peek();
        let end = self.at + word.chars().count();
        let same = |s: &[char]| s.iter().zip(word.chars()).all(|(a, b)| a.eq_ignore_ascii_case(&b));
        let found = self.chars.get(self.at..end).is_some_and(same);
        if found {
            self.at = end;
        }
        found
    }

    /// The word may touch a digit but not another letter: "5k" yes, "5kg" no.
    fn take_whole(&mut self, word: &str) -> bool {
        let start = self.at;
        let found = self.take_word(word) && !self.chars.get(self.at).is_some_and(|c| c.is_alphabetic());
        if !found {
            self.at = start;
        }
        found
    }

    /// The bool is true for percentages put together: 20% + 30%.
    fn sum(&mut self) -> Option<(Val, bool)> {
        let (mut left, mut percents) = self.product()?;
        let mut summed = false;
        loop {
            let minus = if self.take("+") {
                false
            } else if self.take("-\u{2212}") {
                true
            } else {
                return Some((left, percents && summed));
            };
            (self.worked, summed) = (true, true);
            let (mut right, is_percent) = self.product()?;
            if is_percent {
                let _named = ["gst", "vat", "tax"].iter().any(|w| self.take_whole(w));
                if !percents {
                    right = right.mul(left)?;
                }
            }
            percents &= is_percent;
            if minus {
                right = right.neg();
            }
            let mut total = left.f + right.f;
            // In floating point 0.3 - 0.1*3 is not quite zero; whole numbers are exact, so leave them alone.
            let exact = both(left, right, Dec::add);
            if exact.is_none() && (left.f.fract() != 0.0 || right.f.fract() != 0.0) {
                let noise = 4.0 * f64::EPSILON * left.f.abs().max(right.f.abs());
                if total.abs() < noise {
                    total = 0.0;
                }
            }
            left = Val { money: left.money || right.money, ..Val::new(total, exact)? };
        }
    }

    /// The bool is true for a bare percentage such as "10%".
    fn product(&mut self) -> Option<(Val, bool)> {
        let (mut left, mut is_percent) = self.sign()?;
        loop {
            if self.take("*xX\u{d7}") || (is_percent && self.take_of()) || (!is_percent && self.at_factor_pi()) {
                left = left.mul(self.sign()?.0)?;
            } else if self.take("/\u{f7}") {
                left = left.div(self.sign()?.0)?;
            } else {
                return Some((left, is_percent));
            }
            is_percent = false;
            self.worked = true;
        }
    }

    /// "of", and with the name of the percentage: "gst on".
    fn take_of(&mut self) -> bool {
        let start = self.at;
        let _named = ["gst", "vat", "tax", "tip"].iter().any(|w| self.take_whole(w));
        let found = self.take_word("of") || self.take_whole("on");
        if !found {
            self.at = start;
        }
        found
    }

    /// 2pi, 2 pi, (1+1)pi. Looks only.
    fn at_factor_pi(&mut self) -> bool {
        let before = self.chars[..self.at].iter().rev().find(|c| !c.is_whitespace());
        let start = self.at;
        let found = before.is_some_and(|c| c.is_ascii_digit() || *c == ')') && (self.take("\u{3c0}") || self.take_whole("pi"));
        self.at = start;
        found
    }

    fn sign(&mut self) -> Option<(Val, bool)> {
        if self.take("-\u{2212}") {
            return self.sign().map(|(v, is_percent)| (v.neg(), is_percent));
        }
        if self.take("+") {
            return self.sign();
        }
        let (base, is_percent) = self.percent()?;
        if self.take("^") {
            self.worked = true;
            let exponent = self.sign()?.0;
            let f = base.f.powf(exponent.f);
            if base.money || exponent.money || (f == 0.0 && base.f != 0.0) {
                return None;
            }
            return Some((Val::new(f, both(base, exponent, Dec::pow))?, false));
        }
        Some((base, is_percent))
    }

    fn percent(&mut self) -> Option<(Val, bool)> {
        let value = self.atom()?;
        if self.take("%") {
            self.worked = true;
            if value.money {
                return None;
            }
            return Some((Val::new(value.f / 100.0, value.exact.and_then(|d| Dec::new(d.m, d.s + 2)))?, true));
        }
        Some((value, false))
    }

    fn atom(&mut self) -> Option<Val> {
        let before = self.money()?;
        let mut value = self.amount()?;
        let after = self.money()?;
        value.money |= before || after;
        Some(value)
    }

    /// Take a currency if there is one. None when it is not the currency of the rest of the sum.
    fn money(&mut self) -> Option<bool> {
        let Some((word, sign)) = MONEY.iter().find(|(word, _)| self.take_whole(word)) else { return Some(false) };
        if *word == "rs" && self.chars.get(self.at) == Some(&'.') {
            self.at += 1;
        }
        self.indian |= *sign == "\u{20b9}";
        (*self.currency.get_or_insert(sign) == *sign).then_some(true)
    }

    fn amount(&mut self) -> Option<Val> {
        if self.take("\u{3c0}") || self.take_word("pi") {
            return Val::new(std::f64::consts::PI, None);
        }
        let is_root = self.take_word("sqrt");
        if self.take("(") {
            let (inner, _) = self.sum()?;
            if !self.take(")") || (is_root && inner.money) {
                return None;
            }
            self.worked |= is_root;
            return if is_root { Val::new(inner.f.sqrt(), None) } else { Some(inner) };
        }
        if is_root {
            return None;
        }
        self.peek();
        let start = self.at;
        let value = lex(self.chars, &mut self.at)?;
        // 1,00,000: a group of two digits that is not the first one.
        self.indian |= self.chars[start..self.at].split(|c| *c == ',').skip(1).any(|g| g.len() == 2);
        let Some((_, times, indian)) = TIMES.iter().find(|(word, ..)| self.take_whole(word)) else { return Some(value) };
        self.indian |= *indian;
        value.mul(Val::new(*times as f64, Some(Dec::whole(*times)))?)
    }
}

/// Read "1200", "1,200.50", "1,00,000" or ".5" at `at`. Commas must sit where thousands commas can.
pub(crate) fn number(chars: &[char], at: &mut usize) -> Option<f64> {
    lex(chars, at).map(|v| v.f)
}

fn lex(chars: &[char], at: &mut usize) -> Option<Val> {
    let len = chars[*at..].iter().take_while(|c| c.is_ascii_digit() || matches!(c, ',' | '.')).count();
    let text: String = chars[*at..*at + len].iter().collect();
    let (whole, decimals) = text.split_once('.').unwrap_or((&text, ""));
    if decimals.contains([',', '.']) || whole.len() + decimals.len() == 0 {
        return None;
    }
    // 0x10 is a hex number, not zero times ten.
    if text == "0" && matches!(chars.get(*at + 1), Some('x' | 'X')) && chars.get(*at + 2).is_some_and(|c| c.is_alphanumeric()) {
        return None;
    }
    if whole.contains(',') {
        // The last group has three digits, those before it two (1,00,000) or three, the first one to three.
        let groups: Vec<usize> = whole.split(',').map(str::len).collect();
        let last = groups.len() - 1;
        let fits = |(i, size): (usize, &usize)| match i {
            0 => (1..=3).contains(size),
            _ if i == last => *size == 3,
            _ => *size == 2 || *size == 3,
        };
        if !groups.iter().enumerate().all(fits) {
            return None;
        }
    }
    *at += len;
    let digits = format!("0{}{decimals}", whole.replace(',', ""));
    let exact = digits.parse::<i128>().ok().and_then(|m| Dec::new(m, decimals.len() as u32));
    Val::new(format!("0{}.{decimals}0", whole.replace(',', "")).parse().ok()?, exact)
}

/// `value` with at most `digits` significant digits, no separators, no trailing zeros.
/// Very large and very small numbers come out as "1.5e30".
pub(crate) fn plain(value: f64, digits: usize) -> String {
    let text = format!("{:.*e}", digits - 1, value.abs());
    let Some((mantissa, exponent)) = text.split_once('e') else { return text };
    let all = mantissa.replace('.', "");
    layout(value < 0.0, all.trim_end_matches('0'), exponent.parse().unwrap_or(0), 20)
}

/// Significant `digits` (no trailing zeros) times 10^`exponent` as plain text; scientific outside 1e-9..1e`max_exponent`.
fn layout(negative: bool, digits: &str, exponent: i32, max_exponent: i32) -> String {
    if digits.is_empty() {
        return "0".into();
    }
    let (whole, decimals, power) = if (0..=max_exponent).contains(&exponent) {
        let size = exponent as usize + 1;
        (format!("{:0<size$}", &digits[..size.min(digits.len())]), digits.get(size..).unwrap_or("").to_string(), String::new())
    } else if (-9..0).contains(&exponent) {
        ("0".to_string(), format!("{}{digits}", "0".repeat(-exponent as usize - 1)), String::new())
    } else {
        (digits[..1].to_string(), digits[1..].to_string(), format!("e{exponent}"))
    };
    let sign = if negative { "-" } else { "" };
    let point = if decimals.is_empty() { "" } else { "." };
    format!("{sign}{whole}{point}{decimals}{power}")
}

/// Put thousands commas into a plain number.
pub(crate) fn group(plain: &str) -> String {
    commas(plain, |left| left % 3 == 0)
}

/// 12,34,567: the last three digits, then pairs.
fn group_indian(plain: &str) -> String {
    commas(plain, |left| left >= 3 && left % 2 == 1)
}

/// `at` says whether a comma stands before the last `left` whole digits.
fn commas(plain: &str, at: fn(usize) -> bool) -> String {
    let (sign, digits) = plain.strip_prefix('-').map_or(("", plain), |d| ("-", d));
    let end = digits.find(['.', 'e']).unwrap_or(digits.len());
    let mut out = String::from(sign);
    for (i, c) in digits[..end].chars().enumerate() {
        if i > 0 && at(end - i) {
            out.push(',');
        }
        out.push(c);
    }
    out + &digits[end..]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn big_unknown_values_say_rounded_and_tiny_ones_are_not_zero() {
        assert_eq!(hit("8000000000000000/3").map(|h| h.subtitle), Some("Rounded to 15 digits".into()));
        assert_eq!(hit("10/3").map(|h| h.subtitle), Some("10/3 =".into()));
        for text in ["10^-300/10^300", "0.1^400", "10^-200*10^-200"] {
            assert_eq!(hit(text), None, "{text}");
        }
        assert_eq!(eval("0/5"), Some(0.0));
        assert_eq!(eval("0^3*2"), Some(0.0));
    }

    /// (typed, title, copied text). Values computed with node and Python's Decimal.
    const GOOD: &[(&str, &str, &str)] = &[
        ("2+2*3", "8", "8"),
        ("(1+2)^3", "27", "27"),
        ("15% of 240", "36", "36"),
        ("15 % OF 240", "36", "36"),
        ("200+10%", "220", "220"),
        ("200 - 10%", "180", "180"),
        ("100+10%+10%", "121", "121"),
        ("200+10% of 50", "205", "205"),
        ("7% of 1,250.50", "87.535", "87.535"),
        ("999-15%", "849.15", "849.15"),
        ("1,200*3", "3,600", "3600"),
        ("1,00,000*2", "2,00,000", "200000"),
        ("12,34,56,789.55+0.30", "12,34,56,789.85", "123456789.85"),
        ("sqrt(2)", "1.4142135623731", "1.4142135623731"),
        ("sqrt(16) + 9", "13", "13"),
        ("sqrt(2)^2", "2", "2"),
        ("-2^2", "-4", "-4"),
        ("2^-1", "0.5", "0.5"),
        ("2^-3", "0.125", "0.125"),
        ("2^3^2", "512", "512"),
        ("10/4", "2.5", "2.5"),
        ("10 \u{f7} 4", "2.5", "2.5"),
        ("1/3", "0.333333333333333", "0.333333333333333"),
        ("2/3", "0.666666666666667", "0.666666666666667"),
        ("22/7", "3.14285714285714", "3.14285714285714"),
        ("2*pi", "6.28318530717959", "6.28318530717959"),
        ("0.1+0.2", "0.3", "0.3"),
        ("0.3-0.1*3", "0", "0"),
        ("1.005*1000", "1,005", "1005"),
        ("1-0.99999999999", "1e-11", "1e-11"),
        ("0.0000001*0.0000001", "1e-14", "1e-14"),
        ("1920x1080", "2,073,600", "2073600"),
        ("12 \u{d7} 12", "144", "144"),
        ("7-10", "-3", "-3"),
        ("8-3-2", "3", "3"),
        ("8/2/2", "2", "2"),
        ("25/12", "2.08333333333333", "2.08333333333333"),
        ("2025 - 26", "1,999", "1999"),
        ("2.5*4", "10", "10"),
        (".5*2", "1", "1"),
        ("1/8=", "0.125", "0.125"),
        ("1000000/7", "142,857.142857143", "142857.142857143"),
        ("1000000*1000000", "1,000,000,000,000", "1000000000000"),
        ("(80-3)*0.15", "11.55", "11.55"),
        ("10^20", "100,000,000,000,000,000,000", "100000000000000000000"),
        ("2^64", "18,446,744,073,709,551,616", "18446744073709551616"),
        ("123456789*987654321", "121,932,631,112,635,269", "121932631112635269"),
        ("1/3000000000", "3.33333333333333e-10", "3.33333333333333e-10"),
        ("111111*111111", "12,345,654,321", "12345654321"),
        ("12345678901+1", "12,345,678,902", "12345678902"),
        ("5000000000000003-5000000000000000", "3", "3"),
        ("9007199254740991-9007199254740989", "2", "2"),
        ("4503599627370497-4503599627370496", "1", "1"),
        ("9007199254740000+7-9007199254740000", "7", "7"),
        ("10^300*10", "1e301", "1e301"),
        ("0*-5", "0", "0"),
    ];

    /// Money and Indian words: (typed, title, copied text).
    const MONEY_SUMS: &[(&str, &str, &str)] = &[
        ("\u{20b9}500+\u{20b9}200", "\u{20b9}700", "700"),
        ("$20*3", "$60", "60"),
        ("\u{20b9}1,20,000/12", "\u{20b9}10,000", "10000"),
        ("10% of 5 lakh", "50,000", "50000"),
        ("2 lakh + 3 lakh", "5,00,000", "500000"),
        ("1.5 crore / 12", "12,50,000", "1250000"),
        ("5k * 3", "15,000", "15000"),
        ("500 + 18%", "590", "590"),
        ("500 - 10%", "450", "450"),
        ("18% gst on 4500", "810", "810"),
        ("18% GST of \u{20b9}4,500", "\u{20b9}810", "810"),
        ("4500 + 18% gst", "5,310", "5310"),
        ("\u{20b9}4,500 + 18% GST", "\u{20b9}5,310", "5310"),
        ("1000 - 5% tax", "950", "950"),
        ("200+10%vat + 1", "221", "221"),
        ("200 + 10% gst on 50", "205", "205"),
        ("20% + 30%", "50%", "50"),
        ("50% - 20%", "30%", "30"),
        ("20%+30%-5.5%", "44.5%", "44.5"),
        ("20% - 50%", "-30%", "-30"),
        ("20% - 20%", "0%", "0"),
        ("(20% + 30%) * 500", "250", "250"),
        ("20% + 5", "5.2", "5.2"),
        ("100 + 20% + 30%", "156", "156"),
        ("50%", "0.5", "0.5"),
        ("sqrt(2)", "1.4142135623731", "1.4142135623731"),
        ("5^2", "25", "25"),
        ("2pi", "6.28318530717959", "6.28318530717959"),
        ("2pi^2", "19.7392088021787", "19.7392088021787"),
        ("(1+1) \u{3c0}", "6.28318530717959", "6.28318530717959"),
        ("rs 500 + rs.200", "\u{20b9}700", "700"),
        ("500 rs + 200 rupees", "\u{20b9}700", "700"),
        ("500rs. + 5", "\u{20b9}505", "505"),
        ("20 usd * 3", "$60", "60"),
        ("\u{20b9}2 lakh - \u{20b9}3 lakh", "-\u{20b9}1,00,000", "-100000"),
        ("\u{20b9}500/\u{20b9}200", "2.5", "2.5"),
        ("$100/3", "$33.33", "33.33"),
        ("$200/3", "$66.67", "66.67"),
        ("$10.05*10", "$100.50", "100.50"),
        ("$1.005*1", "$1.01", "1.01"),
        ("$1,000,000 + 1", "$1,000,001", "1000001"),
        ("\u{20ac}0.001*2", "\u{20ac}0.002", "0.002"),
        ("3 * (\u{a3}5 + 1)", "\u{a3}18", "18"),
        ("\u{20b9}(500+200)*2", "\u{20b9}1,400", "1400"),
        ("12,34,567*10", "1,23,45,670", "12345670"),
        ("2 lakh * 1.005", "2,01,000", "201000"),
        ("2 million / 4", "500,000", "500000"),
        ("999 + \u{20b9}0", "\u{20b9}999", "999"),
    ];

    const NOT_MONEY: &[&str] = &[
        "\u{20b9}500+$20", "$5 + 5 eur", "$5 usd inr", "$5*$5", "$5^2", "sqrt($4)", "5/$2", "$5%", "$5", "5 lakh", "\u{20b9}5 lakh", "5k", "5kg*3",
        "5 lakhx*3", "$", "rs", "\u{20b9}+5", "10% gst", "10% gst + 5", "100 + 5 gst", "100 + 5% gstx", "100 + 5% tip", "10% on", "10% gst 50", "5 on 10", "$20*3 in inr", "5 pounds + 3 pounds", "pi pi", "2pie",
    ];

    #[test]
    fn money_and_indian_words() {
        for (text, title, target) in MONEY_SUMS {
            let hit = hit(text).unwrap_or_else(|| panic!("{text}: no hit"));
            assert_eq!((hit.title.as_str(), hit.target.as_str()), (*title, *target), "{text}");
        }
        for text in NOT_MONEY {
            assert_eq!(hit(text), None, "{text}");
        }
    }

    /// The checker's ordinary sums: (typed, value).
    const SUMS: &[(&str, f64)] = &[
        ("50000-12000", 38000.0),
        ("25000-5000", 20000.0),
        ("100000-1", 99999.0),
        ("10000-2500", 7500.0),
        ("15000-300", 14700.0),
        ("2000-50", 1950.0),
        ("1000-25", 975.0),
        ("5000-75", 4925.0),
        ("1500-99", 1401.0),
        ("1000-200-50", 750.0),
        ("5000-1200-800", 3000.0),
        ("2000-10-5", 1985.0),
        ("1200-300-45", 855.0),
        ("50,000-12,000", 38000.0),
        ("50000 - 12000", 38000.0),
        ("50000+12000", 62000.0),
        ("50000-12000+1", 38001.0),
        ("50000-12000=", 38000.0),
        ("50000-1500.50", 48499.5),
        ("100-20-3", 77.0),
        ("99-9", 90.0),
        ("7-3-1", 3.0),
        ("999-1", 998.0),
        ("2024-1990", 34.0),
        ("2026-1998", 28.0),
        ("1998-2026", -28.0),
        ("5000-100", 4900.0),
        ("1000/10/2", 50.0),
        ("100/10/2", 5.0),
        ("2000/10/5", 40.0),
        ("1200/12/2", 50.0),
        ("1000/20/5", 10.0),
        ("12/4", 3.0),
        ("25/12", 2.0833333333333335),
        ("365/7", 52.142857142857146),
        ("100000/12", 8333.333333333334),
        ("10-2", 8.0),
        ("300-45", 255.0),
        ("1000-1", 999.0),
        ("24*7", 168.0),
        ("8.5*22", 187.0),
        ("1920/1080", 1.7777777777777777),
        ("2^16", 65536.0),
        ("18%*2500", 450.0),
        ("18% of 45,000", 8100.0),
        ("4500+18%", 5310.0),
        ("8/2/2", 2.0), ("8-3-2", 3.0), ("1000/10/2", 50.0), ("1200/12/2", 50.0), ("555-1234", -679.0), ("24/7", 24.0 / 7.0),
        ("9/11", 9.0 / 11.0), ("50/50", 1.0), ("25/12", 25.0 / 12.0), ("2026-2025", 1.0), ("2025-27", 1998.0), ("13/2026", 13.0 / 2026.0),
        ("1800 - 209 - 4567", -2976.0), ("91 - 9825012345", -9825012254.0), ("9825 - 012345", -2520.0), ("1234 - 5678 - 9012", -13456.0),
        ("4111 - 1111 - 1111 - 1111", 778.0), ("12 - 2026", -2014.0), ("2024 - 06", 2018.0), ("2026 -12", 2014.0),
        // Close to a phone number or a month, but not one.
        ("2000-100-1500", 400.0), ("5000-10-1200", 3790.0), ("5000-123456", -118456.0), ("91-50", 41.0), ("2024-13", 2011.0), ("2024-6", 2018.0),
        ("2100-06", 2094.0), ("1899-12", 1887.0),
        ("12-34-5678", -5700.0), ("5000000000000003-5000000000000000", 3.0),
    ];

    /// Overflow of the exact value falls back to the f64: (typed, value).
    const HUGE: &[(&str, f64)] = &[
        ("(-2)^127/-1", 1.7014118346046923e38), ("(-2)^127/(0-1)", 1.7014118346046923e38), ("-((-2)^127)", 1.7014118346046923e38),
        ("(-2)^127*-1", 1.7014118346046923e38), ("(-2)^127-1", -1.7014118346046923e38), ("-1/(-2)^127", 5.877471754111438e-39),
        ("(-2)^126*2/-1", -1.7014118346046923e38), ("170141183460469231731687303715884105727+1", 1.7014118346046923e38),
        ("-170141183460469231731687303715884105727-2", -1.7014118346046923e38), ("99999999999999999999*99999999999999999999", 1e40),
        ("1/(0.1-0.09999999999999999)", 1e17), ("((-2)^127)%", -1.7014118346046923e36),
    ];

    const NOT_A_CALCULATION: &[&str] = &[
        "", "7", "-7", "(7)", "1,200", "3.14", "pi", "5/0", "5/(2-2)", "0^-1", "10^400", "sqrt(-1)", "sqrt 2", "2+", "*2", "(1+2",
        "1+2)", "1,2+3", "1.2.3+1", "1,2000*2", "2 3", "10%3", "5 of 10", "notepad", "x", "2+two", "c++", "-", "=",
        "2026-12-21", "21/12/2026", "21-12-2026", "12/21/2026", "2026/12/21", "1-2-2026", "98765-43210", "+91-9876543210",
        "1-800-555-1234", "2025-26", "0x10", "0X1f", "21.12.2026", "192.168.1.1", "10:30-11:30", "21/12/26", "21-12-26", "01/02/24",
        "5-6-24", "1/1/2026", "1999-2003", "12/2026",
        "1800-209-4567", "1800-103-1234", "1860-266-1234", "1800-11-4000", "91-98250-12345", "91-9825012345", "91-982-501-2345", "9825-012345",
        "1234-5678-9012", "4111-1111-1111-1111", "12-2026", "06-2024", "2024-06", "2026-12", "1900-01", "2099-12", "415-555-2671", "+91-98765-43210", "022-23456789", "1.2.3", "v1.2.3",
    ];

    #[test]
    fn ordinary_sums_and_huge_values() {
        for (text, value) in SUMS.iter().chain(HUGE) {
            let got = eval(text).unwrap_or_else(|| panic!("{text}: no answer"));
            assert!((got - value).abs() <= 1e-9 * value.abs().max(1.0), "{text}: {got} is not {value}");
            // The title and the copied text are the same number.
            let hit = hit(text).expect("answer");
            assert_eq!(hit.title.replace(',', ""), hit.target, "{text}");
        }
        // An exact fraction with more digits than shown is rounded from the exact value, and says so.
        let long = hit("1/1024^3").expect("answer");
        assert_eq!((long.title.as_str(), long.subtitle.as_str()), ("9.31322574615479e-10", "Rounded to 15 digits"));
        assert_eq!(hit("0.99999999999999999999*1").map(|h| h.title).as_deref(), Some("0.99999999999999999999"));
        assert_eq!(hit("0.999999999999999999999*1").map(|h| (h.title, h.subtitle)), Some(("1".into(), "Rounded to 15 digits".into())));
    }

    #[test]
    fn calculations() {
        for (text, title, target) in GOOD {
            let hit = hit(text).unwrap_or_else(|| panic!("{text}: no hit"));
            assert_eq!((hit.title.as_str(), hit.target.as_str()), (*title, *target), "{text}");
        }
        assert_eq!(hit("10^300*10").map(|h| h.subtitle).as_deref(), Some("Rounded to 15 digits"));
        assert_eq!(hit("2^64").map(|h| h.subtitle).as_deref(), Some("2^64 ="));
    }

    #[test]
    fn everything_else_is_left_alone() {
        for text in NOT_A_CALCULATION {
            assert_eq!(eval(text), None, "{text}");
        }
        for deep in ["(", "-", "2^", "sqrt("] {
            assert_eq!(eval(&deep.repeat(50_000)), None);
            assert_eq!(eval(&deep.repeat(MAX_CHARS / deep.len())), None);
        }
    }
}
