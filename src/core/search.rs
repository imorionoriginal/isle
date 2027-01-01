//! Fuzzy search, expression calculator, and number formatting.

use std::f64::consts::{E, PI};

/// Fold a single string into lowercase Turkish-aware characters along with
/// whether each emitted character starts a word.
fn fold_with_word_starts(s: &str) -> Vec<(char, bool)> {
    let mut out = Vec::with_capacity(s.len());
    let mut prev_alnum = false;
    let mut prev_lower = false;

    for (idx, c) in s.chars().enumerate() {
        if c == '\u{0307}' {
            // Combining dot above (e.g. NFD 'i' + U+0307 or lowercase expansion of 'İ').
            continue;
        }
        let is_word_start = idx == 0 || !prev_alnum || (prev_lower && c.is_uppercase());
        match c {
            'ı' | 'I' | 'İ' | 'i' => out.push(('i', is_word_start)),
            'ş' | 'Ş' => out.push(('s', is_word_start)),
            'ğ' | 'Ğ' => out.push(('g', is_word_start)),
            'ü' | 'Ü' => out.push(('u', is_word_start)),
            'ö' | 'Ö' => out.push(('o', is_word_start)),
            'ç' | 'Ç' => out.push(('c', is_word_start)),
            _ => {
                let mut first = true;
                for lc in c.to_lowercase() {
                    if lc == '\u{0307}' {
                        continue;
                    }
                    out.push((lc, first && is_word_start));
                    first = false;
                }
            }
        }
        prev_alnum = c.is_alphanumeric();
        prev_lower = c.is_lowercase();
    }

    out
}

fn fold_query(s: &str) -> Vec<char> {
    let mut out = Vec::with_capacity(s.len());
    for c in s.chars() {
        if c == '\u{0307}' {
            continue;
        }
        match c {
            'ı' | 'I' | 'İ' | 'i' => out.push('i'),
            'ş' | 'Ş' => out.push('s'),
            'ğ' | 'Ğ' => out.push('g'),
            'ü' | 'Ü' => out.push('u'),
            'ö' | 'Ö' => out.push('o'),
            'ç' | 'Ç' => out.push('c'),
            _ => {
                for lc in c.to_lowercase() {
                    if lc != '\u{0307}' {
                        out.push(lc);
                    }
                }
            }
        }
    }
    out
}

const BASE_MATCH: i32 = 10;
const BONUS_PREFIX: i32 = 35;
const BONUS_WORD_START: i32 = 25;
const BONUS_CONSECUTIVE: i32 = 15;
const MAX_LENGTH_PENALTY: i32 = 20;

/// Subsequence fuzzy match with case-insensitive, Turkish-aware folding.
///
/// Higher scores are better. Bonuses prioritize prefix > word start > consecutive.
/// Returns `Some(0)` for an empty query, and `None` when `query` is not a subsequence of `text`.
pub fn fuzzy(query: &str, text: &str) -> Option<i32> {
    if query.is_empty() {
        return Some(0);
    }
    let q = fold_query(query);
    if q.is_empty() {
        return Some(0);
    }
    let t = fold_with_word_starts(text);
    if q.len() > t.len() {
        return None;
    }

    // Fast subsequence existence check.
    let mut qi = 0usize;
    for &(tc, _) in &t {
        if tc == q[qi] {
            qi += 1;
            if qi == q.len() {
                break;
            }
        }
    }
    if qi < q.len() {
        return None;
    }

    let prefix_len = q
        .iter()
        .zip(t.iter())
        .take_while(|(&qc, &(tc, _))| qc == tc)
        .count();

    let extra_penalty = (t.len().saturating_sub(q.len())).min(MAX_LENGTH_PENALTY as usize) as i32;

    // Exact DP for normal sizes; greedy fallback for huge inputs to avoid O(N*M) blowup.
    if q.len().saturating_mul(t.len()) > 100_000 {
        let mut score: i32 = 0;
        let mut ti = 0usize;
        let mut prev_match: Option<usize> = None;
        for (qi, &qc) in q.iter().enumerate() {
            while t[ti].0 != qc {
                ti += 1;
            }
            let bonus = if ti == qi && ti < prefix_len {
                BONUS_PREFIX
            } else if t[ti].1 {
                BONUS_WORD_START
            } else if prev_match == Some(ti.saturating_sub(1)) && ti > 0 {
                BONUS_CONSECUTIVE
            } else {
                0
            };
            score = score.saturating_add(BASE_MATCH).saturating_add(bonus);
            prev_match = Some(ti);
            ti += 1;
        }
        return Some(score.saturating_sub(extra_penalty));
    }

    let n = t.len();
    let mut prev_match: Vec<Option<i32>> = vec![None; n];
    let mut best_up_to: Vec<Option<i32>> = vec![None; n];

    // Row 0: match q[0]
    let mut running_best: Option<i32> = None;
    for ti in 0..n {
        if t[ti].0 == q[0] {
            let bonus = if ti == 0 {
                BONUS_PREFIX
            } else if t[ti].1 {
                BONUS_WORD_START
            } else {
                0
            };
            let s = BASE_MATCH.saturating_add(bonus);
            prev_match[ti] = Some(s);
            running_best = Some(running_best.map_or(s, |b| b.max(s)));
        }
        best_up_to[ti] = running_best;
    }

    // Subsequent rows
    let mut curr_match: Vec<Option<i32>> = vec![None; n];
    let mut next_best_up_to: Vec<Option<i32>> = vec![None; n];

    for (qi, &qc) in q.iter().enumerate().skip(1) {
        curr_match.fill(None);
        let mut row_best: Option<i32> = None;

        for ti in qi..n {
            if t[ti].0 == qc {
                let non_consec = best_up_to[ti - 1].map(|prev| {
                    let bonus = if t[ti].1 { BONUS_WORD_START } else { 0 };
                    prev.saturating_add(BASE_MATCH).saturating_add(bonus)
                });
                let consec = prev_match[ti - 1].map(|prev| {
                    let bonus = if ti == qi && ti < prefix_len {
                        BONUS_PREFIX
                    } else if t[ti].1 {
                        BONUS_WORD_START
                    } else {
                        BONUS_CONSECUTIVE
                    };
                    prev.saturating_add(BASE_MATCH).saturating_add(bonus)
                });
                let best_here = match (non_consec, consec) {
                    (Some(a), Some(b)) => Some(a.max(b)),
                    (Some(a), None) => Some(a),
                    (None, Some(b)) => Some(b),
                    (None, None) => None,
                };
                curr_match[ti] = best_here;
                if let Some(s) = best_here {
                    row_best = Some(row_best.map_or(s, |b| b.max(s)));
                }
            }
            next_best_up_to[ti] = row_best;
        }
        for slot in next_best_up_to.iter_mut().take(qi) {
            *slot = None;
        }

        std::mem::swap(&mut prev_match, &mut curr_match);
        std::mem::swap(&mut best_up_to, &mut next_best_up_to);
    }

    best_up_to[n - 1].map(|s| s.saturating_sub(extra_penalty))
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f64),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    LParen,
    RParen,
}

fn tokenize(input: &str) -> Option<Vec<Token>> {
    let bytes = input.as_bytes();
    let mut i = 0usize;
    let mut tokens = Vec::new();

    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        match b {
            b'+' => {
                tokens.push(Token::Plus);
                i += 1;
            }
            b'-' => {
                tokens.push(Token::Minus);
                i += 1;
            }
            b'*' => {
                tokens.push(Token::Star);
                i += 1;
            }
            b'/' => {
                tokens.push(Token::Slash);
                i += 1;
            }
            b'%' => {
                tokens.push(Token::Percent);
                i += 1;
            }
            b'^' => {
                tokens.push(Token::Caret);
                i += 1;
            }
            b'(' => {
                tokens.push(Token::LParen);
                i += 1;
            }
            b')' => {
                tokens.push(Token::RParen);
                i += 1;
            }
            b'0'..=b'9' | b'.' | b',' => {
                let mut buf = String::new();
                let mut seen_dot = false;
                let mut seen_digit = false;
                while i < bytes.len() {
                    match bytes[i] {
                        d @ b'0'..=b'9' => {
                            buf.push(d as char);
                            seen_digit = true;
                            i += 1;
                        }
                        b'.' | b',' => {
                            if seen_dot {
                                return None;
                            }
                            seen_dot = true;
                            buf.push('.');
                            i += 1;
                        }
                        _ => break,
                    }
                }
                if !seen_digit {
                    return None;
                }
                let val: f64 = buf.parse().ok()?;
                if !val.is_finite() {
                    return None;
                }
                tokens.push(Token::Number(val));
            }
            b'a'..=b'z' | b'A'..=b'Z' => {
                let start = i;
                while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                    i += 1;
                }
                let ident = input.get(start..i)?.to_ascii_lowercase();
                tokens.push(Token::Ident(ident));
            }
            _ => return None,
        }
    }

    Some(tokens)
}

const MAX_PARSE_DEPTH: usize = 128;

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
    depth: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&'a Token> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<&'a Token> {
        let tok = self.tokens.get(self.pos)?;
        self.pos += 1;
        Some(tok)
    }

    fn enter(&mut self) -> Option<()> {
        self.depth += 1;
        if self.depth > MAX_PARSE_DEPTH {
            None
        } else {
            Some(())
        }
    }

    fn leave(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    fn parse_expr(&mut self) -> Option<f64> {
        self.enter()?;
        let mut lhs = self.parse_term()?;
        while let Some(op) = self.peek() {
            match op {
                Token::Plus => {
                    self.next();
                    let rhs = self.parse_term()?;
                    lhs += rhs;
                }
                Token::Minus => {
                    self.next();
                    let rhs = self.parse_term()?;
                    lhs -= rhs;
                }
                _ => break,
            }
        }
        self.leave();
        Some(lhs)
    }

    fn parse_term(&mut self) -> Option<f64> {
        self.enter()?;
        let mut lhs = self.parse_unary()?;
        while let Some(op) = self.peek() {
            match op {
                Token::Star => {
                    self.next();
                    let rhs = self.parse_unary()?;
                    lhs *= rhs;
                }
                Token::Slash => {
                    self.next();
                    let rhs = self.parse_unary()?;
                    lhs /= rhs;
                }
                Token::Percent => {
                    self.next();
                    let rhs = self.parse_unary()?;
                    lhs %= rhs;
                }
                _ => break,
            }
        }
        self.leave();
        Some(lhs)
    }

    fn parse_unary(&mut self) -> Option<f64> {
        self.enter()?;
        let val = match self.peek() {
            Some(Token::Minus) => {
                self.next();
                let v = self.parse_unary()?;
                -v
            }
            Some(Token::Plus) => {
                self.next();
                self.parse_unary()?
            }
            _ => self.parse_power()?,
        };
        self.leave();
        Some(val)
    }

    fn parse_power(&mut self) -> Option<f64> {
        self.enter()?;
        let base = self.parse_primary()?;
        let val = if matches!(self.peek(), Some(Token::Caret)) {
            self.next();
            let exp = self.parse_unary()?;
            base.powf(exp)
        } else {
            base
        };
        self.leave();
        Some(val)
    }

    fn parse_primary(&mut self) -> Option<f64> {
        self.enter()?;
        let val = match self.next()? {
            Token::Number(n) => *n,
            Token::LParen => {
                let inner = self.parse_expr()?;
                if !matches!(self.next(), Some(Token::RParen)) {
                    self.leave();
                    return None;
                }
                inner
            }
            Token::Ident(name) => {
                if matches!(self.peek(), Some(Token::LParen)) {
                    self.next();
                    let arg = self.parse_expr()?;
                    if !matches!(self.next(), Some(Token::RParen)) {
                        self.leave();
                        return None;
                    }
                    match name.as_str() {
                        "sqrt" => arg.sqrt(),
                        "sin" => arg.sin(),
                        "cos" => arg.cos(),
                        "tan" => arg.tan(),
                        "ln" => arg.ln(),
                        "log" => arg.log10(),
                        "abs" => arg.abs(),
                        "round" => arg.round(),
                        _ => {
                            self.leave();
                            return None;
                        }
                    }
                } else {
                    match name.as_str() {
                        "pi" => PI,
                        "e" => E,
                        _ => {
                            self.leave();
                            return None;
                        }
                    }
                }
            }
            _ => {
                self.leave();
                return None;
            }
        };
        self.leave();
        Some(val)
    }
}

/// Evaluate a mathematical expression.
///
/// Supports `+ - * / % ^` (right-associative), parentheses, unary minus, decimals with `.` or `,`,
/// functions `sqrt sin cos tan ln log abs round`, and constants `pi e`.
/// Returns `None` if invalid, non-finite, or if the input is only a plain number.
pub fn calc(expr: &str) -> Option<f64> {
    let tokens = tokenize(expr)?;
    if tokens.is_empty() {
        return None;
    }

    // Reject plain numbers (e.g. "42", "-3.14", "+5", "1,5").
    let is_plain_number = matches!(
        tokens.as_slice(),
        [Token::Number(_)] | [Token::Minus | Token::Plus, Token::Number(_)]
    );
    if is_plain_number {
        return None;
    }

    let mut parser = Parser {
        tokens: &tokens,
        pos: 0,
        depth: 0,
    };
    let result = parser.parse_expr()?;
    if parser.pos != tokens.len() || !result.is_finite() {
        return None;
    }
    Some(result)
}

/// Format a floating-point number with up to 10 decimal places, trimming trailing zeros
/// and normalizing `-0` to `"0"`.
pub fn format_number(v: f64) -> String {
    if !v.is_finite() {
        return v.to_string();
    }
    let formatted = format!("{v:.10}");
    let trimmed = if formatted.contains('.') {
        formatted.trim_end_matches('0').trim_end_matches('.')
    } else {
        formatted.as_str()
    };
    if trimmed == "-0" || trimmed.is_empty() {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_empty_and_no_match() {
        assert_eq!(fuzzy("", "anything"), Some(0));
        assert_eq!(fuzzy("", ""), Some(0));
        assert_eq!(fuzzy("abc", ""), None);
        assert_eq!(fuzzy("xyz", "abcdef"), None);
        assert_eq!(fuzzy("abcd", "abc"), None);
    }

    #[test]
    fn fuzzy_turkish_folding() {
        assert!(fuzzy("istanbul", "İstanbul").is_some());
        assert!(fuzzy("İstanbul", "istanbul").is_some());
        assert!(fuzzy("ısparta", "ISPARTA").is_some());
        assert!(fuzzy("ISPARTA", "ısparta").is_some());
        assert!(fuzzy("şğüöç", "SGUOC").is_some());
        assert!(fuzzy("sguoc", "ŞĞÜÖÇ").is_some());
        assert!(fuzzy("cicek", "Çiçek").is_some());
        assert_eq!(fuzzy("istanbul", "İstanbul"), fuzzy("istanbul", "istanbul"));
    }

    #[test]
    fn fuzzy_bonus_ordering() {
        // Prefix > word start > consecutive > scattered
        let prefix = fuzzy("app", "apple").unwrap();
        let word_start = fuzzy("app", "my app").unwrap();
        let consecutive = fuzzy("app", "happy").unwrap();
        let scattered = fuzzy("app", "xaxpxp").unwrap();

        assert!(prefix > word_start, "prefix ({prefix}) > word_start ({word_start})");
        assert!(
            word_start > consecutive,
            "word_start ({word_start}) > consecutive ({consecutive})"
        );
        assert!(
            consecutive > scattered,
            "consecutive ({consecutive}) > scattered ({scattered})"
        );

        // Prefix beats multi-word-start
        let prefix2 = fuzzy("app", "apple").unwrap();
        let word_starts = fuzzy("app", "a p p").unwrap();
        assert!(prefix2 > word_starts);

        // Word starts beat mid-word consecutive
        let camel = fuzzy("vs", "Visual Studio").unwrap();
        let mid_consec = fuzzy("vs", "xvsx").unwrap();
        assert!(camel > mid_consec);
    }

    #[test]
    fn calc_arithmetic_and_precedence() {
        assert_eq!(calc("2 + 3 * 4"), Some(14.0));
        assert_eq!(calc("(2 + 3) * 4"), Some(20.0));
        assert_eq!(calc("10 - 3 - 2"), Some(5.0));
        assert_eq!(calc("20 / 4 / 2"), Some(2.5));
        assert_eq!(calc("10 % 3"), Some(1.0));
        // Right-associative exponentiation
        assert_eq!(calc("2^3^2"), Some(512.0));
        // Unary minus precedence with power
        assert_eq!(calc("-2^2"), Some(-4.0));
        assert_eq!(calc("(-2)^2"), Some(4.0));
        assert_eq!(calc("2^-3"), Some(0.125));
        // Comma decimals
        assert_eq!(calc("1,5 + 2,25"), Some(3.75));
        assert_eq!(calc(".5 + ,5"), Some(1.0));
    }

    #[test]
    fn calc_functions_and_constants() {
        assert_eq!(calc("sqrt(81)"), Some(9.0));
        assert!((calc("sin(pi / 2)").unwrap() - 1.0).abs() < 1e-12);
        assert!((calc("cos(0)").unwrap() - 1.0).abs() < 1e-12);
        assert!((calc("tan(pi / 4)").unwrap() - 1.0).abs() < 1e-12);
        assert!((calc("ln(e)").unwrap() - 1.0).abs() < 1e-12);
        assert!((calc("log(1000)").unwrap() - 3.0).abs() < 1e-12);
        assert_eq!(calc("abs(-7.5)"), Some(7.5));
        assert_eq!(calc("round(2.6)"), Some(3.0));
        assert!((calc("pi").unwrap() - PI).abs() < 1e-15);
        assert!((calc("e").unwrap() - E).abs() < 1e-15);
    }

    #[test]
    fn calc_rejects_plain_numbers_and_invalid() {
        assert_eq!(calc(""), None);
        assert_eq!(calc("   "), None);
        assert_eq!(calc("42"), None);
        assert_eq!(calc(" 3.14 "), None);
        assert_eq!(calc("-5"), None);
        assert_eq!(calc("1,5"), None);
        assert_eq!(calc("1 / 0"), None);
        assert_eq!(calc("1 % 0"), None);
        assert_eq!(calc("sqrt(-1)"), None);
        assert_eq!(calc("ln(0)"), None);
        assert_eq!(calc("10^1000"), None);
        assert_eq!(calc("2 + * 3"), None);
        assert_eq!(calc("(2 + 3"), None);
        assert_eq!(calc("2 + 3)"), None);
        assert_eq!(calc("1.2.3 + 1"), None);
        assert_eq!(calc("foo(1)"), None);
        assert_eq!(calc("sqrt"), None);
        // Deep nesting must not stack overflow
        let deep = format!("{}1{}", "(".repeat(300), ")".repeat(300));
        assert_eq!(calc(&deep), None);
    }

    #[test]
    fn format_number_cases() {
        assert_eq!(format_number(0.0), "0");
        assert_eq!(format_number(-0.0), "0");
        assert_eq!(format_number(-1e-12), "0");
        assert_eq!(format_number(42.0), "42");
        assert_eq!(format_number(-42.5), "-42.5");
        assert_eq!(format_number(0.1 + 0.2), "0.3");
        assert_eq!(format_number(1.0 / 3.0), "0.3333333333");
        assert_eq!(format_number(PI), "3.1415926536");
        assert_eq!(format_number(calc("sin(pi)").unwrap()), "0");
    }
}
