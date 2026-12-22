//! Arithmetic. Only answers when something is actually being calculated.

use super::number::{decimals, grouped, parse, scientific, two};
use super::{Answer, Kind, Reply};

struct Parser {
    s: Vec<char>,
    i: usize,
    /// How many operations were performed; zero means it was just a number.
    ops: u32,
}

const MAX_DEPTH: u32 = 64;

impl Parser {
    fn new(text: &str) -> Self {
        let mut s: Vec<char> = Vec::with_capacity(text.len());
        for c in text.chars() {
            match c {
                '×' | '·' => s.push('*'),
                '÷' => s.push('/'),
                '−' => s.push('-'),
                'π' => s.extend([' ', 'p', 'i', ' ']),
                _ => s.extend(c.to_lowercase()),
            }
        }
        Self { s, i: 0, ops: 0 }
    }
    fn peek(&mut self) -> Option<char> {
        while self.s.get(self.i).is_some_and(|c| c.is_whitespace()) {
            self.i += 1;
        }
        self.s.get(self.i).copied()
    }
    fn eat(&mut self, c: char) -> bool {
        let hit = self.peek() == Some(c);
        self.i += usize::from(hit);
        hit
    }
    fn word(&self) -> String {
        self.s[self.i..].iter().take_while(|c| c.is_alphabetic()).collect()
    }

    fn expr(&mut self, depth: u32) -> Option<f64> {
        if depth > MAX_DEPTH {
            return None;
        }
        let mut v = self.term(depth)?;
        loop {
            let sign = match self.peek() {
                Some('+') => 1.0,
                Some('-') => -1.0,
                _ => return Some(v),
            };
            self.i += 1;
            self.ops += 1;
            // "200 + 15%" adds 15% of 200.
            let start = self.i;
            if let Some(p) = self.unary(depth)
                && self.eat('%')
                && matches!(self.peek(), None | Some(')' | '+' | '-'))
            {
                v *= 1.0 + sign * p / 100.0;
                continue;
            }
            self.i = start;
            v += sign * self.term(depth)?;
        }
    }

    fn term(&mut self, depth: u32) -> Option<f64> {
        let mut v = self.unary(depth)?;
        loop {
            match self.peek() {
                Some('*') => {
                    self.i += 1;
                    self.ops += 1;
                    if self.s.get(self.i) == Some(&'*') {
                        self.i += 1;
                        v = v.powf(self.unary(depth)?);
                    } else {
                        v *= self.unary(depth)?;
                    }
                }
                Some('/') => {
                    self.i += 1;
                    self.ops += 1;
                    v /= self.unary(depth)?;
                }
                Some('%') => {
                    self.i += 1;
                    v /= 100.0;
                    if self.peek().is_some() && self.word() == "of" {
                        self.i += 2;
                        self.ops += 1;
                        v *= self.unary(depth)?;
                    }
                }
                Some('x') if self.word() == "x" => {
                    self.i += 1;
                    self.ops += 1;
                    v *= self.unary(depth)?;
                }
                Some('(') => {
                    self.ops += 1;
                    v *= self.unary(depth)?;
                }
                Some(c) if c.is_alphabetic() && self.word() != "of" => {
                    self.ops += u32::from(self.word() != "e");
                    v *= self.unary(depth)?;
                }
                _ => return Some(v),
            }
        }
    }

    fn unary(&mut self, depth: u32) -> Option<f64> {
        if depth > MAX_DEPTH {
            return None;
        }
        if self.eat('-') {
            return Some(-self.unary(depth + 1)?);
        }
        if self.eat('+') {
            return self.unary(depth + 1);
        }
        let base = self.atom(depth)?;
        if self.eat('^') {
            self.ops += 1;
            return Some(base.powf(self.unary(depth + 1)?));
        }
        Some(base)
    }

    fn atom(&mut self, depth: u32) -> Option<f64> {
        let c = self.peek()?;
        if c == '(' {
            self.i += 1;
            let v = self.expr(depth + 1)?;
            return self.eat(')').then_some(v);
        }
        if c.is_ascii_digit() || c == '.' {
            let start = self.i;
            while let Some(c) = self.s.get(self.i) {
                let digit_next = |n: usize| self.s.get(self.i + n).is_some_and(char::is_ascii_digit);
                let exponent = *c == 'e' && (digit_next(1) || (self.s.get(self.i + 1) == Some(&'-') && digit_next(2)));
                if exponent {
                    self.i += 2;
                } else if c.is_ascii_digit() || *c == '.' || (*c == ',' && digit_next(1)) {
                    self.i += 1;
                } else {
                    break;
                }
            }
            return parse(&self.s[start..self.i].iter().collect::<String>());
        }
        let mut name = self.word();
        self.i += name.chars().count();
        if name == "log" && self.s.get(self.i) == Some(&'2') {
            name.push('2');
            self.i += 1;
        }
        match name.as_str() {
            "pi" => return Some(std::f64::consts::PI),
            "e" => return Some(std::f64::consts::E),
            _ => {}
        }
        if name.is_empty() || !self.eat('(') {
            return None;
        }
        let v = self.expr(depth + 1)?;
        if !self.eat(')') {
            return None;
        }
        self.ops += 1;
        Some(match name.as_str() {
            "sqrt" => v.sqrt(),
            "cbrt" => v.cbrt(),
            "abs" => v.abs(),
            "ln" => v.ln(),
            "log" => v.log10(),
            "log2" => v.log2(),
            "sin" => v.sin(),
            "cos" => v.cos(),
            "tan" => v.tan(),
            "exp" => v.exp(),
            "round" => v.round_ties_even(),
            "floor" => v.floor(),
            "ceil" => v.ceil(),
            _ => return None,
        })
    }
}

fn run(text: &str) -> Option<(f64, u32)> {
    let mut p = Parser::new(text);
    let v = p.expr(0)?;
    (p.peek().is_none() && v.is_finite()).then_some((v, p.ops))
}

pub fn evaluate(text: &str) -> Option<f64> {
    run(text).map(|r| r.0)
}

pub fn format(v: f64) -> String {
    let a = v.abs();
    if a != 0.0 && !(1e-9..1e15).contains(&a) { scientific(v, 9) } else { grouped(v, decimals(v, 10).min(10)) }
}

fn is_iso_date(s: &str) -> bool {
    let p: Vec<&str> = s.split('-').collect();
    p.len() == 3 && p[0].len() == 4 && p.iter().all(|x| x.len() <= 4 && x.parse::<u32>().is_ok())
}

pub fn convert(q: &str) -> Option<Reply> {
    let text = q.trim().trim_end_matches('=').trim();
    if text.len() < 3 || !text.contains(|c: char| c.is_ascii_digit() || c == 'p' || c == 'π') || is_iso_date(text) {
        return None;
    }
    let (raw, ops) = run(text)?;
    if ops == 0 {
        return None;
    }
    // Hide binary noise such as 0.1 + 0.2.
    let a = raw.abs();
    let v = if a == 0.0 || !(1e-9..1e15).contains(&a) {
        raw
    } else {
        format!("{raw:.*}", decimals(raw, 13)).parse().unwrap_or(raw)
    };
    let a = v.abs();
    let out = format(v);
    let mut answers = vec![Answer::new(out.clone(), format!("{text} = {out}"))];
    if a > 0.0 && a < 1.0 && text.contains(['/', '÷']) {
        answers.push(Answer::new(format!("{}%", grouped(v * 100.0, 4)), "as a percentage"));
    }
    if a >= 0.01 && two(v).parse::<f64>().ok() != Some(v) && (v * 100.0).fract() != 0.0 {
        answers.push(Answer::new(format!("≈ {}", two(v)), "rounded to 2 decimals").copying(two(v)));
    }
    let scale = match a {
        1e12..1e15 => Some((1e12, "trillion")),
        1e9..1e12 => Some((1e9, "billion")),
        1e6..1e9 => Some((1e6, "million")),
        _ => None,
    };
    if let Some((f, name)) = scale {
        answers.push(Answer::new(format!("{} {name}", format(v / f)), "in words"));
    }
    Some(Reply { kind: Kind::Math, input: text.into(), answers, certain: true })
}
