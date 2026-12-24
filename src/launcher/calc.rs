// SPDX-License-Identifier: LicenseRef-Unknown
//! Safe calculator expression parser and formatter.

#[allow(unused_imports)]
use super::*;

// ---------------------------------------------------------------------------
// Calculator (safe recursive-descent parser, mirrors Lucid DockCalc.qml)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum CalcToken {
    Num(f64),
    Name(String),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    LParen,
    RParen,
}

pub fn tokenize_calc(source: &str) -> Option<Vec<CalcToken>> {
    let mut tokens = Vec::new();
    let bytes = source.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let ch = bytes[index] as char;
        if ch == ' ' || ch == '\t' || ch == ',' {
            index += 1;
            continue;
        }
        if ch.is_ascii_digit() || ch == '.' {
            let start = index;
            let mut dots = 0;
            while index < bytes.len() {
                let next = bytes[index] as char;
                if next.is_ascii_digit() {
                    index += 1;
                } else if next == '.' {
                    dots += 1;
                    if dots > 1 {
                        return None;
                    }
                    index += 1;
                } else {
                    break;
                }
            }
            let token = &source[start..index];
            if token == "." {
                return None;
            }
            let value = token.parse::<f64>().ok()?;
            if !value.is_finite() {
                return None;
            }
            tokens.push(CalcToken::Num(value));
            continue;
        }
        if ch.is_ascii_alphabetic() {
            let start = index;
            while index < bytes.len() && (bytes[index] as char).is_ascii_alphabetic() {
                index += 1;
            }
            tokens.push(CalcToken::Name(source[start..index].to_ascii_lowercase()));
            continue;
        }
        let token = match ch {
            '+' => CalcToken::Plus,
            '-' => CalcToken::Minus,
            '*' => CalcToken::Star,
            '/' => CalcToken::Slash,
            '%' => CalcToken::Percent,
            '^' => CalcToken::Caret,
            '(' => CalcToken::LParen,
            ')' => CalcToken::RParen,
            _ => return None,
        };
        tokens.push(token);
        index += 1;
    }
    Some(tokens)
}

pub struct CalcParser {
    tokens: Vec<CalcToken>,
    depth: u32,
}

impl CalcParser {
    fn parse_expr(&mut self, mut pos: usize) -> Option<(f64, usize)> {
        let (mut left, mut next) = self.parse_term(pos)?;
        while let Some(token) = self.tokens.get(next) {
            match token {
                CalcToken::Plus | CalcToken::Minus => {
                    let plus = matches!(token, CalcToken::Plus);
                    let (right, after) = self.parse_term(next + 1)?;
                    left = if plus { left + right } else { left - right };
                    if !left.is_finite() {
                        return None;
                    }
                    next = after;
                }
                _ => break,
            }
        }
        pos = next;
        let _ = pos;
        Some((left, next))
    }

    fn parse_term(&mut self, mut pos: usize) -> Option<(f64, usize)> {
        let (mut left, mut next) = self.parse_power(pos)?;
        while let Some(token) = self.tokens.get(next) {
            match token {
                CalcToken::Star | CalcToken::Slash | CalcToken::Percent => {
                    let op = token.clone();
                    let (right, after) = self.parse_power(next + 1)?;
                    left = match op {
                        CalcToken::Star => left * right,
                        CalcToken::Slash => left / right,
                        CalcToken::Percent => left % right,
                        _ => unreachable!(),
                    };
                    if !left.is_finite() {
                        return None;
                    }
                    next = after;
                }
                _ => break,
            }
        }
        pos = next;
        let _ = pos;
        Some((left, next))
    }

    fn parse_power(&mut self, pos: usize) -> Option<(f64, usize)> {
        let (base, next) = self.parse_unary(pos)?;
        if matches!(self.tokens.get(next), Some(CalcToken::Caret)) {
            let (exp, after) = self.parse_power(next + 1)?;
            let value = base.powf(exp);
            if !value.is_finite() {
                return None;
            }
            return Some((value, after));
        }
        Some((base, next))
    }

    fn parse_unary(&mut self, pos: usize) -> Option<(f64, usize)> {
        match self.tokens.get(pos) {
            Some(CalcToken::Minus) => {
                let (value, next) = self.parse_unary(pos + 1)?;
                Some((-value, next))
            }
            Some(CalcToken::Plus) => self.parse_unary(pos + 1),
            _ => self.parse_primary(pos),
        }
    }

    fn parse_primary(&mut self, pos: usize) -> Option<(f64, usize)> {
        match self.tokens.get(pos)?.clone() {
            CalcToken::Num(value) => Some((value, pos + 1)),
            CalcToken::LParen => {
                if self.depth >= 128 {
                    return None;
                }
                self.depth += 1;
                let result = self.parse_expr(pos + 1);
                self.depth -= 1;
                let (value, next) = result?;
                if !matches!(self.tokens.get(next), Some(CalcToken::RParen)) {
                    return None;
                }
                Some((value, next + 1))
            }
            CalcToken::Name(name) => {
                let constant = match name.as_str() {
                    "pi" => Some(std::f64::consts::PI),
                    "e" => Some(std::f64::consts::E),
                    _ => None,
                };
                if let Some(value) = constant {
                    return Some((value, pos + 1));
                }
                if !matches!(self.tokens.get(pos + 1), Some(CalcToken::LParen)) {
                    return None;
                }
                if self.depth >= 128 {
                    return None;
                }
                self.depth += 1;
                let inner = self.parse_expr(pos + 2);
                self.depth -= 1;
                let (arg, next) = inner?;
                if !matches!(self.tokens.get(next), Some(CalcToken::RParen)) {
                    return None;
                }
                let value = match name.as_str() {
                    "sqrt" => arg.sqrt(),
                    "cbrt" => arg.cbrt(),
                    "abs" => arg.abs(),
                    "round" => js_round_f64(arg),
                    "floor" => arg.floor(),
                    "ceil" => arg.ceil(),
                    "sin" => arg.sin(),
                    "cos" => arg.cos(),
                    "tan" => arg.tan(),
                    "ln" => arg.ln(),
                    "log" => arg.log10(),
                    "exp" => arg.exp(),
                    _ => return None,
                };
                if !value.is_finite() {
                    return None;
                }
                Some((value, next + 1))
            }
            _ => None,
        }
    }
}

pub fn js_round_f64(value: f64) -> f64 {
    (value + 0.5).floor()
}

pub fn format_calc_number(value: f64) -> Option<String> {
    if !value.is_finite() {
        return None;
    }
    let abs = value.abs();
    if abs >= 1e15 || (value != 0.0 && abs < 1e-6) {
        let formatted = format!("{value:.6e}");
        let (mantissa, exponent) = formatted.split_once('e')?;
        let exp: i32 = exponent.parse().ok()?;
        let sign = if exp < 0 { '-' } else { '+' };
        return Some(format!("{mantissa}e{sign}{:02}", exp.abs()));
    }
    let rounded = js_round_f64(value * 1e10) / 1e10;
    if rounded == 0.0 {
        return Some("0".to_owned());
    }
    let mut text = format!("{rounded}");
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    if text == "-0" {
        return Some("0".to_owned());
    }
    Some(text)
}

/// Evaluate a calculator expression safely (no `eval`). Returns `None` when the
/// input is not a complete, finite arithmetic expression. A leading `=` forces
/// bare numbers/constants through, matching Lucid's `DockCalc.evaluate`.
#[must_use]
pub fn evaluate_calculator(source: &str) -> Option<String> {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return None;
    }
    let forced = trimmed.starts_with('=');
    let body = if forced {
        trimmed.strip_prefix('=').unwrap_or("").trim()
    } else {
        trimmed
    };
    if body.is_empty() {
        return None;
    }
    let tokens = tokenize_calc(body)?;
    if tokens.is_empty() {
        return None;
    }
    if !forced {
        let has_operator = tokens.iter().any(|token| {
            matches!(
                token,
                CalcToken::Plus
                    | CalcToken::Minus
                    | CalcToken::Star
                    | CalcToken::Slash
                    | CalcToken::Percent
                    | CalcToken::Caret
                    | CalcToken::Name(_)
            )
        });
        let has_number = tokens
            .iter()
            .any(|token| matches!(token, CalcToken::Num(_)));
        if !has_operator || !has_number {
            return None;
        }
    }
    let mut parser = CalcParser { tokens, depth: 0 };
    let (value, next) = parser.parse_expr(0)?;
    if next != parser.tokens.len() {
        return None;
    }
    format_calc_number(value)
}
