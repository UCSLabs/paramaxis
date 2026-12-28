//! The text format that IFC files are in, as entities that refer to each other
//! by number.

use std::collections::HashMap;
use std::fmt::Write;

/// Entities being written.
#[derive(Default)]
pub struct Writer {
    text: String,
    last: u64,
    /// What must not be there twice.
    once: HashMap<String, Ref>,
}

impl Writer {
    /// Adds an entity, given in full but for its number.
    pub fn add(&mut self, entity: impl AsRef<str>) -> Ref {
        self.last += 1;
        writeln!(self.text, "#{}={};", self.last, entity.as_ref()).expect("writing to text");
        Ref(self.last)
    }

    /// The same, unless there is already one just like it.
    pub fn add_once(&mut self, entity: String) -> Ref {
        if let Some(there) = self.once.get(&entity) {
            return *there;
        }
        let added = self.add(&entity);
        self.once.insert(entity, added);
        added
    }

    /// The whole file. `name` is what it was saved as, and `when` the date and time.
    pub fn finish(self, name: &str, when: &str) -> String {
        let (name, when) = (text(name), text(when));
        format!(
            "ISO-10303-21;\nHEADER;\n\
             FILE_DESCRIPTION(('ViewDefinition [DesignTransferView_V1.0]'),'2;1');\n\
             FILE_NAME({name},{when},(''),(''),'Paramaxis','Paramaxis','');\n\
             FILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n{}ENDSEC;\nEND-ISO-10303-21;\n",
            self.text
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Ref(pub u64);

impl std::fmt::Display for Ref {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "#{}", self.0)
    }
}

/// Text in quotes, with anything beyond plain ASCII written as numbers.
pub fn text(s: &str) -> String {
    let mut out = String::from("'");
    let mut wide = false;
    for c in s.chars() {
        let plain = (' '..='~').contains(&c);
        if plain == wide {
            out.push_str(if wide { "\\X0\\" } else { "\\X2\\" });
            wide = !wide;
        }
        match c {
            '\'' => out.push_str("''"),
            '\\' => out.push_str("\\\\"),
            _ if plain => out.push(c),
            _ => {
                let mut units = [0; 2];
                for unit in c.encode_utf16(&mut units) {
                    write!(out, "{unit:04X}").expect("writing to text");
                }
            }
        }
    }
    if wide {
        out.push_str("\\X0\\");
    }
    out.push('\'');
    out
}

/// A number, which always has a point in it.
pub fn real(v: f64) -> String {
    // A thousandth of a micrometre is finer than anything needs.
    let v = (v * 1e6).round() / 1e6;
    let shown = format!("{v}");
    match shown.contains('.') {
        true => shown,
        false => format!("{shown}."),
    }
}

pub fn list<T: std::fmt::Display>(items: impl IntoIterator<Item = T>) -> String {
    let items: Vec<_> = items.into_iter().map(|i| i.to_string()).collect();
    format!("({})", items.join(","))
}

// ---- Reading ----

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Ref(u64),
    Whole(i64),
    Number(f64),
    Text(String),
    /// A word between full stops.
    Word(String),
    List(Vec<Value>),
    /// A value with the name of its type.
    Typed(String, Vec<Value>),
    /// Left out, or worked out from the rest.
    Missing,
}

impl Value {
    pub fn number(&self) -> Option<f64> {
        match self {
            Self::Number(v) => Some(*v),
            Self::Whole(v) => Some(*v as f64),
            Self::Typed(_, inner) => inner.first()?.number(),
            _ => None,
        }
    }

    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text(t) => Some(t),
            Self::Typed(_, inner) => inner.first()?.text(),
            _ => None,
        }
    }

    pub fn list(&self) -> &[Value] {
        match self {
            Self::List(items) => items,
            _ => &[],
        }
    }

    pub fn reference(&self) -> Option<u64> {
        match self {
            Self::Ref(id) => Some(*id),
            _ => None,
        }
    }

    pub fn references(&self) -> impl Iterator<Item = u64> {
        self.list().iter().filter_map(Self::reference)
    }
}

#[derive(Debug)]
pub struct Entity {
    /// Its name, in capitals.
    pub kind: String,
    pub values: Vec<Value>,
}

impl Entity {
    pub fn value(&self, i: usize) -> &Value {
        self.values.get(i).unwrap_or(&Value::Missing)
    }
}

/// Every entity in a file, by number.
pub type Entities = HashMap<u64, Entity>;

/// How deeply lists may be inside one another.
const MAX_DEPTH: usize = 32;

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn peek(&mut self) -> Option<u8> {
        loop {
            match *self.bytes.get(self.at)? {
                c if c.is_ascii_whitespace() => self.at += 1,
                b'/' if self.bytes.get(self.at + 1) == Some(&b'*') => {
                    let rest = &self.bytes[self.at + 2..];
                    let end = rest.windows(2).position(|w| w == b"*/")?;
                    self.at += end + 4;
                }
                c => return Some(c),
            }
        }
    }

    fn take(&mut self, c: u8) -> bool {
        let found = self.peek() == Some(c);
        self.at += usize::from(found);
        found
    }

    fn while_(&mut self, keep: fn(&u8) -> bool) -> String {
        let rest = &self.bytes[self.at..];
        let length = rest.iter().position(|c| !keep(c)).unwrap_or(rest.len());
        self.at += length;
        String::from_utf8_lossy(&rest[..length]).into_owned()
    }

    fn word(&mut self) -> String {
        self.peek();
        self.while_(|c| c.is_ascii_alphanumeric() || *c == b'_' || *c == b'-')
    }

    fn values(&mut self, depth: usize) -> Option<Vec<Value>> {
        if depth > MAX_DEPTH || !self.take(b'(') {
            return None;
        }
        let mut values = vec![];
        if self.take(b')') {
            return Some(values);
        }
        loop {
            values.push(self.value(depth)?);
            if self.take(b')') {
                return Some(values);
            }
            if !self.take(b',') {
                return None;
            }
        }
    }

    fn value(&mut self, depth: usize) -> Option<Value> {
        Some(match self.peek()? {
            b'#' => {
                self.at += 1;
                Value::Ref(self.word().parse().ok()?)
            }
            b'$' | b'*' => {
                self.at += 1;
                Value::Missing
            }
            b'(' => Value::List(self.values(depth + 1)?),
            b'.' => {
                self.at += 1;
                let word = self.word();
                self.take(b'.').then_some(Value::Word(word))?
            }
            b'\'' => Value::Text(self.quoted()?),
            b'"' => {
                self.at += 1;
                self.while_(|c| *c != b'"');
                self.at += 1;
                Value::Missing
            }
            c if c.is_ascii_alphabetic() => {
                let name = self.word().to_ascii_uppercase();
                Value::Typed(name, self.values(depth + 1)?)
            }
            _ => {
                let number = self.while_(|c| {
                    c.is_ascii_digit() || matches!(c, b'+' | b'-' | b'.' | b'e' | b'E')
                });
                match number.parse() {
                    Ok(whole) => Value::Whole(whole),
                    _ => Value::Number(number.parse().ok().filter(|v: &f64| v.is_finite())?),
                }
            }
        })
    }

    fn quoted(&mut self) -> Option<String> {
        self.at += 1;
        let mut bytes = vec![];
        loop {
            let c = *self.bytes.get(self.at)?;
            self.at += 1;
            if c == b'\'' {
                if self.bytes.get(self.at) != Some(&b'\'') {
                    break;
                }
                self.at += 1;
            }
            bytes.push(c);
        }
        Some(decode(&String::from_utf8_lossy(&bytes)))
    }
}

/// Puts back characters that were written as numbers.
fn decode(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('\\') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let after = |skip: usize| rest.get(skip..).unwrap_or("");
        if let Some(wide) = rest.strip_prefix("\\X2\\") {
            let end = wide.find("\\X0\\").unwrap_or(wide.len());
            let digits: Vec<char> = wide[..end].chars().collect();
            let units = digits.chunks(4).filter_map(|c| {
                let hex: String = c.iter().collect();
                u16::from_str_radix(&hex, 16).ok()
            });
            let units: Vec<_> = units.collect();
            out.push_str(&String::from_utf16_lossy(&units));
            rest = wide.get(end + 4..).unwrap_or("");
        } else if let Some(c) = rest
            .strip_prefix("\\X\\")
            .and_then(|r| u8::from_str_radix(r.get(..2)?, 16).ok())
        {
            out.push(c as char);
            rest = after(5);
        } else if let Some(c) = rest.strip_prefix("\\S\\").and_then(|r| r.chars().next()) {
            out.push((c as u32 as u8).wrapping_add(128) as char);
            rest = &rest[3 + c.len_utf8()..];
        } else if rest.starts_with("\\\\") {
            out.push('\\');
            rest = after(2);
        } else {
            out.push('\\');
            rest = after(1);
        }
    }
    out.push_str(rest);
    out
}

/// Reads every entity in a file. Any that make no sense are left out.
pub fn read(text: &str) -> Option<Entities> {
    let start = text.find("DATA;")? + 5;
    let mut reader = Reader {
        bytes: text.as_bytes(),
        at: start,
    };
    let mut entities = HashMap::new();
    while reader.take(b'#') {
        let id = reader.word().parse::<u64>().ok()?;
        let entity = reader.take(b'=').then(|| {
            let kind = reader.word().to_ascii_uppercase();
            Some((kind, reader.values(0)?))
        });
        if let Some(Some((kind, values))) = entity {
            entities.insert(id, Entity { kind, values });
        }
        // On to the next, whatever state this one was in.
        while !reader.take(b';') {
            match reader.peek()? {
                b'\'' => drop(reader.quoted()?),
                _ => reader.at += 1,
            }
        }
    }
    Some(entities)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_survives_being_written() {
        for s in ["Plain", "It's 1 \\ 2", "Café – Ø200 ✓", "Überall 😀!", ""] {
            let written = text(s);
            assert!(written.is_ascii());
            let file = format!("DATA;#1=X({written});ENDSEC;");
            let entities = read(&file).unwrap();
            assert_eq!(entities[&1].value(0).text(), Some(s));
        }
    }

    #[test]
    fn all_kinds_of_value_are_read() {
        let file = "HEADER;ENDSEC;DATA;\n/* a note; */ #7 = IfcThing( $, *, -1.5E2, .AREA. ,\
                    (#1,(2.,3)), IFCLABEL('a;b') );\n#8=BAD(1,;\n#9=IFCOK();\nENDSEC;";
        let entities = read(file).unwrap();
        let thing = &entities[&7];
        assert_eq!(thing.kind, "IFCTHING");
        assert_eq!(thing.value(2).number(), Some(-150.0));
        assert_eq!(thing.value(3), &Value::Word("AREA".into()));
        assert_eq!(thing.value(4).references().collect::<Vec<_>>(), [1]);
        assert_eq!(thing.value(5).text(), Some("a;b"));
        assert_eq!(thing.value(99), &Value::Missing);
        assert!(!entities.contains_key(&8) && entities.contains_key(&9));
        assert!(read("nonsense").is_none());
        let deep = format!("DATA;#1=X({}{});", "(".repeat(99), ")".repeat(99));
        assert!(read(&deep).unwrap().is_empty());
    }

    #[test]
    fn numbers_always_have_a_point() {
        assert_eq!(real(3.0), "3.");
        assert_eq!(real(-0.25), "-0.25");
        assert_eq!(real(1e9), "1000000000.");
        assert_eq!(real(1e-9), "0.");
    }
}
