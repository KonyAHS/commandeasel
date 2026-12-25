//! Reading JSON and TOML, and as much of writing JSON as the history needs.

use crate::platform::float;

/// What either format can hold.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// JSON's `null`, and TOML dates, which nothing here uses.
    Other,
    Bool(bool),
    Number(f64),
    Text(String),
    List(Vec<Value>),
    Table(Vec<(String, Value)>),
}

impl Value {
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.table()?.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    pub fn text(&self) -> Option<&str> {
        if let Value::Text(s) = self { Some(s) } else { None }
    }
    pub fn number(&self) -> Option<f64> {
        if let Value::Number(n) = self { Some(*n) } else { None }
    }
    pub fn list(&self) -> Option<&[Value]> {
        if let Value::List(v) = self { Some(v) } else { None }
    }
    pub fn table(&self) -> Option<&[(String, Value)]> {
        if let Value::Table(v) = self { Some(v) } else { None }
    }
}

/// Deeper nesting than this is an attack, not data.
const MAX_DEPTH: u32 = 32;

type Read<T> = Result<T, &'static str>;

struct Reader<'a> {
    rest: &'a str,
    toml: bool,
    depth: u32,
}

pub fn json(bytes: &[u8]) -> Option<Value> {
    let mut r = Reader { rest: std::str::from_utf8(bytes).ok()?, toml: false, depth: 0 };
    let v = r.value().ok()?;
    r.space();
    r.rest.is_empty().then_some(v)
}

/// The error says which line is wrong and why.
pub fn toml(text: &str) -> Result<Value, String> {
    let mut r = Reader { rest: text.strip_prefix('\u{feff}').unwrap_or(text), toml: true, depth: 0 };
    r.document().map(Value::Table).map_err(|e| {
        let line = text[..text.len() - r.rest.len()].matches('\n').count() + 1;
        format!("line {line}: {e}")
    })
}

/// `s` in quotes, as JSON wants it.
pub fn quoted(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if c < ' ' => out += &format!("\\u{:04x}", c as u32),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

impl<'a> Reader<'a> {
    fn peek(&self) -> char {
        self.rest.chars().next().unwrap_or('\0')
    }
    fn eat(&mut self, s: &str) -> bool {
        self.rest.strip_prefix(s).inspect(|r| self.rest = r).is_some()
    }
    /// Characters from the front that fit.
    fn take(&mut self, fits: impl Fn(char) -> bool) -> &'a str {
        let (a, b) = self.rest.split_at(self.rest.find(|c| !fits(c)).unwrap_or(self.rest.len()));
        self.rest = b;
        a
    }
    /// Space within a line, and a comment behind it.
    fn blank(&mut self) {
        self.take(|c| c == ' ' || c == '\t');
        if self.toml && self.peek() == '#' {
            self.take(|c| c != '\n');
        }
    }
    /// Space, line breaks and comments.
    fn space(&mut self) {
        loop {
            self.blank();
            if self.take(|c| c == '\n' || c == '\r').is_empty() {
                return;
            }
        }
    }

    fn value(&mut self) -> Read<Value> {
        self.space();
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err("too many brackets");
        }
        let v = match self.peek() {
            '"' => Value::Text(self.string()?),
            '\'' if self.toml => Value::Text(self.string()?),
            '[' => self.list()?,
            '{' => self.inline_table()?,
            _ => {
                let word = self.take(|c| c.is_ascii_alphanumeric() || "+-._:".contains(c));
                match word {
                    "true" => Value::Bool(true),
                    "false" => Value::Bool(false),
                    "null" if !self.toml => Value::Other,
                    _ if word.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '+') => {
                        float::parse(&word.replace('_', "")).map_or(Value::Other, Value::Number)
                    }
                    _ => return Err("a value is missing, or a text without quotes"),
                }
            }
        };
        self.depth -= 1;
        Ok(v)
    }

    fn list(&mut self) -> Read<Value> {
        self.eat("[");
        let mut out = Vec::new();
        loop {
            self.space();
            // TOML allows a comma after the last one.
            if (self.toml || out.is_empty()) && self.eat("]") {
                return Ok(Value::List(out));
            }
            out.push(self.value()?);
            self.space();
            if !self.eat(",") {
                return if self.eat("]") { Ok(Value::List(out)) } else { Err("a list needs commas and a closing ]") };
            }
        }
    }

    /// `{...}` in both formats.
    fn inline_table(&mut self) -> Read<Value> {
        self.eat("{");
        let mut out = Vec::new();
        loop {
            self.space();
            if (self.toml || out.is_empty()) && self.eat("}") {
                return Ok(Value::Table(out));
            }
            if self.toml {
                self.pair(&mut out)?;
            } else {
                if self.peek() != '"' {
                    return Err("a name is missing");
                }
                let key = self.string()?;
                self.space();
                if !self.eat(":") {
                    return Err("a colon is missing");
                }
                out.push((key, self.value()?));
            }
            self.space();
            if !self.eat(",") {
                return if self.eat("}") { Ok(Value::Table(out)) } else { Err("a closing } is missing") };
            }
        }
    }

    fn string(&mut self) -> Read<String> {
        const OPEN: &str = "a closing quote is missing";
        let quote = if self.peek() == '"' { '"' } else { '\'' };
        let triple = if quote == '"' { "\"\"\"" } else { "'''" };
        let long = self.toml && self.eat(triple);
        if long {
            // A line break right after the quotes does not count.
            let _ = self.eat("\r\n") || self.eat("\n");
        } else {
            self.rest = &self.rest[1..];
        }
        let mut out = String::new();
        loop {
            out += self.take(|c| c != quote && c != '\\' && c != '\n');
            if long && self.eat(triple) {
                // Up to two quotes may touch the closing ones.
                out.extend(self.take(|c| c == quote).chars().take(2));
                return Ok(out);
            }
            let c = self.peek();
            if c == '\0' && self.rest.is_empty() || c == '\n' && !long {
                return Err(OPEN);
            }
            self.rest = &self.rest[1..];
            match c {
                '\\' if quote == '"' => {
                    if let Some(c) = self.escape(long)? {
                        out.push(c);
                    }
                }
                c if c == quote && !long => return Ok(out),
                c => out.push(c),
            }
        }
    }

    fn escape(&mut self, long: bool) -> Read<Option<char>> {
        const UNKNOWN: &str = r"unknown \ sequence; use '...' quotes for paths";
        let c = self.peek();
        if self.toml && long && c.is_whitespace() {
            // A backslash at the end of a line joins it with the next.
            self.take(char::is_whitespace);
            return Ok(None);
        }
        self.rest = &self.rest[c.len_utf8().min(self.rest.len())..];
        Ok(Some(match c {
            '"' | '\\' => c,
            '/' if !self.toml => c,
            'b' => '\u{8}',
            'f' => '\u{c}',
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            'e' if self.toml => '\u{1b}',
            'x' if self.toml => char::from_u32(self.hex(2)?).ok_or(UNKNOWN)?,
            'U' if self.toml => char::from_u32(self.hex(8)?).ok_or(UNKNOWN)?,
            'u' => {
                let mut n = self.hex(4)?;
                // JSON writes characters beyond the first 65536 as two halves.
                if !self.toml && (0xd800..0xdc00).contains(&n) && self.eat("\\u") {
                    n = 0x10000 + ((n - 0xd800) << 10) + (self.hex(4)?.wrapping_sub(0xdc00) & 0x3ff);
                }
                char::from_u32(n).ok_or(UNKNOWN)?
            }
            _ => return Err(UNKNOWN),
        }))
    }

    fn hex(&mut self, digits: usize) -> Read<u32> {
        let (a, b) = self.rest.split_at_checked(digits).ok_or("a character code is too short")?;
        self.rest = b;
        u32::from_str_radix(a, 16).map_err(|_| "a character code is wrong")
    }

    /// A TOML file: `name = value` lines under `[table]` headings.
    fn document(&mut self) -> Read<Vec<(String, Value)>> {
        let mut root = Vec::new();
        let mut path = Vec::new();
        let mut headings = Vec::new();
        loop {
            self.space();
            if self.rest.is_empty() {
                return Ok(root);
            }
            if self.eat("[") {
                if self.peek() == '[' {
                    return Err("there are no settings with [[ ]]");
                }
                path = self.path()?;
                if !self.eat("]") {
                    return Err("a closing ] is missing");
                }
                if headings.contains(&path) {
                    return Err("this heading is there twice");
                }
                headings.push(path.clone());
                inside(&mut root, &path)?;
            } else {
                self.pair(inside(&mut root, &path)?)?;
            }
            self.blank();
            if !self.rest.is_empty() && !matches!(self.peek(), '\n' | '\r') {
                return Err("only one setting fits on a line");
            }
        }
    }

    /// `a.b = value`
    fn pair(&mut self, table: &mut Vec<(String, Value)>) -> Read<()> {
        let mut path = self.path()?;
        if !self.eat("=") {
            return Err("an = is missing");
        }
        self.blank();
        let v = self.value()?;
        let key = path.pop().unwrap_or_default();
        let table = inside(table, &path)?;
        if table.iter().any(|(k, _)| *k == key) {
            return Err("this setting is there twice");
        }
        table.push((key, v));
        Ok(())
    }

    /// `a.b`, and the space around it.
    fn path(&mut self) -> Read<Vec<String>> {
        let mut out = Vec::new();
        loop {
            self.blank();
            let part = match self.peek() {
                '"' | '\'' => self.string()?,
                _ => self.take(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_').to_string(),
            };
            if part.is_empty() {
                return Err("a name is missing");
            }
            out.push(part);
            self.blank();
            if !self.eat(".") {
                return Ok(out);
            }
        }
    }
}

/// The table at `path`, which is made if it is not there.
fn inside<'t>(mut table: &'t mut Vec<(String, Value)>, path: &[String]) -> Read<&'t mut Vec<(String, Value)>> {
    for key in path {
        let n = table.iter().position(|(k, _)| k == key).unwrap_or_else(|| {
            table.push((key.clone(), Value::Table(Vec::new())));
            table.len() - 1
        });
        match &mut table[n].1 {
            Value::Table(t) => table = t,
            _ => return Err("this is a setting already, not a group of them"),
        }
    }
    Ok(table)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find<'v>(v: &'v Value, path: &str) -> &'v Value {
        path.split('.').fold(v, |v, k| v.get(k).unwrap())
    }

    #[test]
    fn reads_json() {
        let v = json(br#" {"a": [1, -2.5e3, true, null], "b\n\"\u00e4\ud83d\ude00\/": {"c": "x"}, "d": [], "e": {}} "#)
            .unwrap();
        assert_eq!(
            v.get("a").unwrap().list().unwrap(),
            [Value::Number(1.0), Value::Number(-2500.0), Value::Bool(true), Value::Other]
        );
        assert_eq!(v.get("b\n\"ä😀/").unwrap().get("c").unwrap().text(), Some("x"));
        for bad in ["", "{", "[1,]", "{\"a\" 1}", "[1] 2", "\"a", "{'a': 1}", "nul", "\"\\x41\"", "\"\\", "\"\\u12"] {
            assert_eq!(json(bad.as_bytes()), None, "{bad}");
        }
        assert_eq!(json("[".repeat(100_000).as_bytes()), None);
    }
    #[test]
    fn writes_what_it_reads() {
        for s in ["", "a\"b\\c", "line\nbreak\u{1}\t", "日本 😀 C:\\Users"] {
            assert_eq!(json(quoted(s).as_bytes()), Some(Value::Text(s.into())));
        }
    }
    #[test]
    fn reads_toml() {
        let v = toml(
            "\u{feff}# c\r\na = \"x # \\\"y\\\" \\u00e4\" # c\r\nb = 'C:\\new'\nlist = [ 'a', # c\n  \"b\",\n]\n\
             t.u = true\ninline = { n = 1_000, m.k = 'v' }\nd = 2026-12-25\n\n[ g . \"h i\" ]\nlong = \"\"\"\nab \\\n   c\"d\"\"\"\"\nraw = '''\na\\\nb'''\n[g]\nz = false",
        )
        .unwrap();
        let text = |p| find(&v, p).text().unwrap();
        assert_eq!((text("a"), text("b")), ("x # \"y\" ä", "C:\\new"));
        assert_eq!(find(&v, "list").list().unwrap().len(), 2);
        assert_eq!(find(&v, "t.u"), &Value::Bool(true));
        assert_eq!((find(&v, "inline.n"), text("inline.m.k")), (&Value::Number(1000.0), "v"));
        assert_eq!(find(&v, "d"), &Value::Other);
        assert_eq!((text("g.h i.long"), text("g.h i.raw")), ("ab c\"d\"", "a\\\nb"));
        assert_eq!(find(&v, "g.z"), &Value::Bool(false));
    }
    #[test]
    fn says_what_is_wrong() {
        for (bad, line) in [
            ("a = 1\nb = x", 2),
            ("a = 1 b = 2", 1),
            ("a = \"C:\\new\\users\"", 1),
            ("a = 1\n\na = 2", 3),
            ("a = 'x\ny'", 1),
            ("a = [1 2]", 1),
            ("[a\nb = 1", 1),
            ("[a]\n[a]", 2),
            ("a = 1\n[a]", 2),
            ("[[a]]", 1),
            ("= 1", 1),
            ("a", 1),
            ("a = ", 1),
            ("a = \"", 1),
            ("a = \"\\", 1),
        ] {
            let e = toml(bad).unwrap_err();
            assert!(e.starts_with(&format!("line {line}: ")), "{bad:?}: {e}");
        }
    }
}
