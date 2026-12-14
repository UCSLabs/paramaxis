//! Formulas that drive family and global parameters.
//!
//! A formula is parsed and unit-checked once, when it is set. References are
//! stored by id. `size_lookup` is not supported yet, as there are no lookup tables.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::{DataType, ElementId, Error, Result, Value};

const MAX_LENGTH: usize = 2_000;
const MAX_DEPTH: usize = 64;

const FUNCTIONS: [&str; 18] = [
    "sqrt",
    "exp",
    "ln",
    "log",
    "abs",
    "sin",
    "cos",
    "tan",
    "asin",
    "acos",
    "atan",
    "round",
    "roundup",
    "rounddown",
    "if",
    "and",
    "or",
    "not",
];

/// Saved as its text alone, and parsed again on opening.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(into = "String", from = "String")]
pub(crate) struct Formula {
    pub text: String,
    expr: Expr,
}

impl From<Formula> for String {
    fn from(formula: Formula) -> Self {
        formula.text
    }
}

impl From<String> for Formula {
    /// Only carries the text: opening a document replaces it with a parsed one.
    fn from(text: String) -> Self {
        Self {
            text,
            expr: Expr::Text(String::new()),
        }
    }
}

/// A parameter the formula may refer to.
#[derive(Debug, Clone)]
pub(crate) struct Symbol {
    pub id: ElementId,
    pub name: String,
    pub data_type: DataType,
}

/// Exponents of length, angle and currency.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Dim {
    length: i32,
    angle: i32,
    currency: i32,
}

const SCALAR: Dim = Dim {
    length: 0,
    angle: 0,
    currency: 0,
};
const LENGTH: Dim = Dim {
    length: 1,
    ..SCALAR
};
const AREA: Dim = Dim {
    length: 2,
    ..SCALAR
};
const VOLUME: Dim = Dim {
    length: 3,
    ..SCALAR
};
const ANGLE: Dim = Dim { angle: 1, ..SCALAR };

impl Dim {
    fn combine(self, other: Self, sign: i32) -> Self {
        Self {
            length: self.length + sign * other.length,
            angle: self.angle + sign * other.angle,
            currency: self.currency + sign * other.currency,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Number(Dim),
    Bool,
    Text,
}

fn kind_of(data_type: DataType) -> Option<Kind> {
    let length = |length| Kind::Number(Dim { length, ..SCALAR });
    Some(match data_type {
        DataType::Length => length(1),
        DataType::Area => length(2),
        DataType::Volume => length(3),
        DataType::Angle => Kind::Number(ANGLE),
        DataType::Number | DataType::Integer => Kind::Number(SCALAR),
        DataType::Currency => Kind::Number(Dim {
            currency: 1,
            ..SCALAR
        }),
        DataType::YesNo => Kind::Bool,
        DataType::Text | DataType::Url => Kind::Text,
        DataType::Material | DataType::Element | DataType::Choice => return None,
    })
}

#[derive(Debug, Clone, PartialEq)]
enum Expr {
    Number(f64, Dim),
    Text(String),
    Parameter(ElementId, Kind),
    Negate(Box<Expr>),
    Binary(char, Box<Expr>, Box<Expr>),
    Call(&'static str, Vec<Expr>),
}

#[derive(Debug, Clone, PartialEq)]
enum Evaluated {
    Number(f64),
    Bool(bool),
    Text(String),
}

fn error<T>(why: impl Into<String>) -> Result<T> {
    Err(Error::Formula(why.into()))
}

/// Whether `name` can be written in a formula without ambiguity.
pub(crate) fn is_referable(name: &str) -> bool {
    name.starts_with(|c: char| c.is_alphabetic())
        && !name.contains(|c: char| "+-*/^()<>=,\"".contains(c))
        && name != "pi"
        && !FUNCTIONS.contains(&name)
}

impl Formula {
    pub fn parse(text: &str, symbols: &[Symbol], target: DataType) -> Result<Self> {
        Self::parse_with(text, symbols, target, false)
    }

    /// As [`Self::parse`], but a number without a unit next to a length is in
    /// millimetres.
    pub fn parse_in_family(text: &str, symbols: &[Symbol], target: DataType) -> Result<Self> {
        Self::parse_with(text, symbols, target, true)
    }

    fn parse_with(
        text: &str,
        symbols: &[Symbol],
        target: DataType,
        millimetres: bool,
    ) -> Result<Self> {
        if text.len() > MAX_LENGTH {
            return error("the formula is too long");
        }
        let mut parser = Parser {
            rest: text,
            symbols,
            depth: 0,
            millimetres,
            named: vec![],
        };
        let mut expr = parser.comparison()?;
        parser.skip_space();
        if !parser.rest.is_empty() {
            return error(format!("unexpected {:?}", parser.rest));
        }
        if millimetres && target == DataType::Length {
            expr = expr.in_millimetres();
        }
        if Some(expr.kind()?) != kind_of(target) {
            return error(format!("the result is not a {target:?}"));
        }
        Ok(Self {
            text: text.into(),
            expr,
        })
    }

    /// The text of a family's formula with `instead` wherever it refers to `id`.
    pub fn swapped(
        text: &str,
        symbols: &[Symbol],
        target: DataType,
        id: ElementId,
        instead: &str,
    ) -> Result<String> {
        Self::parse_in_family(text, symbols, target)?;
        Self::renamed(text, symbols, id, instead, true)
    }

    /// The text of any other formula with `instead` wherever it refers to `id`.
    pub fn respelled(
        text: &str,
        symbols: &[Symbol],
        id: ElementId,
        instead: &str,
    ) -> Result<String> {
        Self::renamed(text, symbols, id, instead, false)
    }

    fn renamed(
        text: &str,
        symbols: &[Symbol],
        id: ElementId,
        instead: &str,
        millimetres: bool,
    ) -> Result<String> {
        let mut parser = Parser {
            rest: text,
            symbols,
            depth: 0,
            millimetres,
            named: vec![],
        };
        parser.comparison()?;
        let mut swapped = text.to_string();
        let uses = parser.named.iter().rev().filter(|(used, ..)| *used == id);
        for (_, before, after) in uses {
            swapped.replace_range(text.len() - before..text.len() - after, instead);
        }
        Ok(swapped)
    }

    pub fn references(&self) -> BTreeSet<ElementId> {
        let mut found = BTreeSet::new();
        self.expr.collect_references(&mut found);
        found
    }

    /// Evaluates to a value of `target`, the type the formula was parsed for.
    pub fn evaluate(
        &self,
        target: DataType,
        resolve: &dyn Fn(ElementId) -> Result<Value>,
    ) -> Result<Value> {
        Ok(match (self.expr.evaluate(resolve)?, target) {
            (Evaluated::Number(v), DataType::Length) => Value::Length(v),
            (Evaluated::Number(v), DataType::Area) => Value::Area(v),
            (Evaluated::Number(v), DataType::Volume) => Value::Volume(v),
            (Evaluated::Number(v), DataType::Angle) => Value::Angle(v),
            (Evaluated::Number(v), DataType::Number) => Value::Number(v),
            (Evaluated::Number(v), DataType::Currency) => Value::Currency(v),
            (Evaluated::Number(v), DataType::Integer) => {
                // 2^53: beyond this an f64 no longer holds every integer.
                if v.abs() > 9_007_199_254_740_992.0 {
                    return error("the result is too large for an integer");
                }
                Value::Integer(v.round() as i64)
            }
            (Evaluated::Bool(v), DataType::YesNo) => Value::YesNo(v),
            (Evaluated::Text(v), DataType::Text) => Value::Text(v),
            (Evaluated::Text(v), DataType::Url) => Value::Url(v),
            _ => return error("the result has the wrong type"),
        })
    }
}

struct Parser<'a> {
    rest: &'a str,
    symbols: &'a [Symbol],
    depth: usize,
    /// Numbers without a unit can stand for lengths.
    millimetres: bool,
    /// What has been referred to so far, each with how much of the text was
    /// left before its name and after it.
    named: Vec<(ElementId, usize, usize)>,
}

impl<'a> Parser<'a> {
    fn skip_space(&mut self) {
        self.rest = self.rest.trim_start();
    }

    /// Consumes one of `options` if it comes next.
    fn operator(&mut self, options: &str) -> Option<char> {
        self.skip_space();
        let c = self.rest.chars().next().filter(|c| options.contains(*c))?;
        self.rest = &self.rest[c.len_utf8()..];
        Some(c)
    }

    fn expect(&mut self, c: char) -> Result<()> {
        match self.operator(c.encode_utf8(&mut [0; 4])) {
            Some(_) => Ok(()),
            None => error(format!("expected {c:?}")),
        }
    }

    /// Consumes `word` if it comes next and is not part of a longer word.
    fn word(&mut self, word: &str) -> bool {
        match self.rest.strip_prefix(word) {
            Some(after) if !after.starts_with(|c: char| c.is_alphanumeric() || c == '_') => {
                self.rest = after;
                true
            }
            _ => false,
        }
    }

    fn comparison(&mut self) -> Result<Expr> {
        let left = self.sum()?;
        match self.operator("<>=") {
            Some(op) => {
                let right = self.sum()?;
                Ok(self.binary(op, left, right))
            }
            None => Ok(left),
        }
    }

    /// Puts two values together that need the same units.
    fn binary(&self, op: char, mut left: Expr, mut right: Expr) -> Expr {
        let is_length = |e: &Expr| e.kind().is_ok_and(|k| k == Kind::Number(LENGTH));
        if self.millimetres && is_length(&left) {
            right = right.in_millimetres();
        } else if self.millimetres && is_length(&right) {
            left = left.in_millimetres();
        }
        Expr::Binary(op, Box::new(left), Box::new(right))
    }

    fn sum(&mut self) -> Result<Expr> {
        let mut left = self.product()?;
        while let Some(op) = self.operator("+-") {
            let right = self.product()?;
            left = self.binary(op, left, right);
        }
        Ok(left)
    }

    fn product(&mut self) -> Result<Expr> {
        let mut left = self.unary()?;
        while let Some(op) = self.operator("*/") {
            left = Expr::Binary(op, Box::new(left), Box::new(self.unary()?));
        }
        Ok(left)
    }

    /// Every recursive path passes through here, so this bounds the nesting.
    fn unary(&mut self) -> Result<Expr> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return error("the formula is nested too deeply");
        }
        let result = if self.operator("-").is_some() {
            Expr::Negate(Box::new(self.unary()?))
        } else {
            let base = self.primary()?;
            match self.operator("^") {
                Some(op) => Expr::Binary(op, Box::new(base), Box::new(self.unary()?)),
                None => base,
            }
        };
        self.depth -= 1;
        Ok(result)
    }

    fn primary(&mut self) -> Result<Expr> {
        if self.operator("(").is_some() {
            let inner = self.comparison()?;
            self.expect(')')?;
            return Ok(inner);
        }
        if self.operator("\"").is_some() {
            let Some((text, after)) = self.rest.split_once('"') else {
                return error("unterminated text");
            };
            self.rest = after;
            return Ok(Expr::Text(text.into()));
        }
        if let Some(parameter) = self.parameter()? {
            return Ok(parameter);
        }
        if self.word("pi") {
            return Ok(Expr::Number(std::f64::consts::PI, SCALAR));
        }
        for name in FUNCTIONS {
            if self.word(name) {
                return self.call(name);
            }
        }
        self.number()
    }

    /// Names may contain spaces, so the longest one that matches wins.
    fn parameter(&mut self) -> Result<Option<Expr>> {
        let start = self.rest;
        let mut best: Option<(&Symbol, &'a str)> = None;
        for symbol in self.symbols {
            self.rest = start;
            if self.word(&symbol.name) && best.is_none_or(|(b, _)| symbol.name.len() > b.name.len())
            {
                best = Some((symbol, self.rest));
            }
        }
        let Some((symbol, after)) = best else {
            self.rest = start;
            return Ok(None);
        };
        self.rest = after;
        self.named.push((symbol.id, start.len(), after.len()));
        match kind_of(symbol.data_type) {
            Some(kind) => Ok(Some(Expr::Parameter(symbol.id, kind))),
            None => error(format!("{:?} cannot be used in a formula", symbol.name)),
        }
    }

    fn call(&mut self, name: &'static str) -> Result<Expr> {
        self.expect('(')?;
        let mut args = vec![self.comparison()?];
        while self.operator(",").is_some() {
            args.push(self.comparison()?);
        }
        self.expect(')')?;
        Ok(Expr::Call(name, args))
    }

    fn number(&mut self) -> Result<Expr> {
        let end = self
            .rest
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(self.rest.len());
        let (digits, after) = self.rest.split_at(end);
        let Ok(value) = digits.parse::<f64>() else {
            return error(match self.rest {
                "" => "the formula is incomplete".into(),
                rest => format!("cannot read {rest:?}"),
            });
        };
        if !value.is_finite() {
            return error("number out of range");
        }
        self.rest = after;
        self.skip_space();
        for (unit, scale, dim) in [
            ("mm²", 1.0, AREA),
            ("mm2", 1.0, AREA),
            ("m²", 1e6, AREA),
            ("m2", 1e6, AREA),
            ("m³", 1e9, VOLUME),
            ("m3", 1e9, VOLUME),
            ("mm", 1.0, LENGTH),
            ("cm", 10.0, LENGTH),
            ("m", 1000.0, LENGTH),
            ("deg", 1f64.to_radians(), ANGLE),
        ] {
            if self.word(unit) {
                return Ok(Expr::Number(value * scale, dim));
            }
        }
        if self.operator("°").is_some() {
            return Ok(Expr::Number(value.to_radians(), ANGLE));
        }
        Ok(Expr::Number(value, SCALAR))
    }
}

impl Expr {
    /// Takes plain numbers to be lengths, leaving anything else alone.
    fn in_millimetres(self) -> Self {
        match self {
            Self::Number(v, dim) if dim == SCALAR => Self::Number(v, LENGTH),
            Self::Negate(inner) => Self::Negate(Box::new(inner.in_millimetres())),
            Self::Binary(op @ ('+' | '-'), a, b) => Self::Binary(
                op,
                Box::new(a.in_millimetres()),
                Box::new(b.in_millimetres()),
            ),
            Self::Call(name @ "if", mut args) if args.len() == 3 => {
                let last = args.split_off(1).into_iter().map(Self::in_millimetres);
                args.extend(last);
                Self::Call(name, args)
            }
            other => other,
        }
    }

    /// Infers the result kind, rejecting inconsistent units.
    fn kind(&self) -> Result<Kind> {
        match self {
            Self::Number(_, dim) => Ok(Kind::Number(*dim)),
            Self::Text(_) => Ok(Kind::Text),
            Self::Parameter(_, kind) => Ok(*kind),
            Self::Negate(inner) => Ok(Kind::Number(inner.dim()?)),
            Self::Binary('=', a, b) => {
                if a.kind()? != b.kind()? {
                    return error("the units on either side of '=' differ");
                }
                Ok(Kind::Bool)
            }
            Self::Binary(op, a, b) => {
                let (x, y) = (a.dim()?, b.dim()?);
                match op {
                    '*' => Ok(Kind::Number(x.combine(y, 1))),
                    '/' => Ok(Kind::Number(x.combine(y, -1))),
                    '^' => Self::power_kind(x, y, b),
                    _ if x != y => error(format!("the units on either side of {op:?} differ")),
                    '<' | '>' => Ok(Kind::Bool),
                    _ => Ok(Kind::Number(x)),
                }
            }
            Self::Call(name, args) => Self::call_kind(name, args),
        }
    }

    fn power_kind(base: Dim, exponent: Dim, power: &Expr) -> Result<Kind> {
        if exponent != SCALAR {
            return error("an exponent cannot have units");
        }
        if base == SCALAR {
            return Ok(Kind::Number(SCALAR));
        }
        // The resulting unit must be known without evaluating parameters.
        match power {
            Self::Number(n, _) if n.fract() == 0.0 && (1.0..=9.0).contains(n) => {
                let n = *n as i32;
                Ok(Kind::Number(Dim {
                    length: base.length * n,
                    angle: base.angle * n,
                    currency: base.currency * n,
                }))
            }
            _ => error("a value with units can only be raised to a whole number from 1 to 9"),
        }
    }

    fn call_kind(name: &str, args: &[Expr]) -> Result<Kind> {
        let expected = match name {
            "if" => args.len() == 3,
            "and" | "or" => args.len() >= 2,
            _ => args.len() == 1,
        };
        if !expected {
            return error(format!("wrong number of values for {name}()"));
        }
        match name {
            "if" => {
                if args[0].kind()? != Kind::Bool {
                    return error("if() needs a condition first");
                }
                let kind = args[1].kind()?;
                if kind != args[2].kind()? {
                    return error("the two results of if() have different units");
                }
                Ok(kind)
            }
            "and" | "or" | "not" => {
                for arg in args {
                    if arg.kind()? != Kind::Bool {
                        return error(format!("{name}() needs conditions"));
                    }
                }
                Ok(Kind::Bool)
            }
            "abs" => Ok(Kind::Number(args[0].dim()?)),
            "sqrt" => {
                let d = args[0].dim()?;
                if d.length % 2 != 0 || d.angle % 2 != 0 || d.currency % 2 != 0 {
                    return error("sqrt() of these units has no meaning");
                }
                Ok(Kind::Number(Dim {
                    length: d.length / 2,
                    angle: d.angle / 2,
                    currency: d.currency / 2,
                }))
            }
            "sin" | "cos" | "tan" => match args[0].dim()? {
                ANGLE | SCALAR => Ok(Kind::Number(SCALAR)),
                _ => error(format!("{name}() needs an angle")),
            },
            _ if args[0].dim()? != SCALAR => error(format!("{name}() needs a value without units")),
            "asin" | "acos" | "atan" => Ok(Kind::Number(ANGLE)),
            _ => Ok(Kind::Number(SCALAR)),
        }
    }

    fn dim(&self) -> Result<Dim> {
        match self.kind()? {
            Kind::Number(dim) => Ok(dim),
            _ => error("expected a number"),
        }
    }

    fn collect_references(&self, found: &mut BTreeSet<ElementId>) {
        match self {
            Self::Number(..) | Self::Text(_) => {}
            Self::Parameter(id, _) => {
                found.insert(*id);
            }
            Self::Negate(inner) => inner.collect_references(found),
            Self::Binary(_, a, b) => {
                a.collect_references(found);
                b.collect_references(found);
            }
            Self::Call(_, args) => args.iter().for_each(|a| a.collect_references(found)),
        }
    }

    fn evaluate(&self, resolve: &dyn Fn(ElementId) -> Result<Value>) -> Result<Evaluated> {
        let result = match self {
            Self::Number(v, _) => Evaluated::Number(*v),
            Self::Text(text) => Evaluated::Text(text.clone()),
            Self::Parameter(id, _) => match resolve(*id)? {
                Value::Length(v)
                | Value::Area(v)
                | Value::Volume(v)
                | Value::Angle(v)
                | Value::Number(v)
                | Value::Currency(v) => Evaluated::Number(v),
                Value::Integer(v) => Evaluated::Number(v as f64),
                Value::YesNo(v) => Evaluated::Bool(v),
                Value::Text(v) | Value::Url(v) => Evaluated::Text(v),
                Value::Material(_) | Value::Element(_) | Value::Choice(_) => {
                    return error("this parameter cannot be used in a formula");
                }
            },
            Self::Negate(inner) => Evaluated::Number(-inner.number(resolve)?),
            Self::Binary('=', a, b) => {
                Evaluated::Bool(a.evaluate(resolve)? == b.evaluate(resolve)?)
            }
            Self::Binary(op, a, b) => {
                let (x, y) = (a.number(resolve)?, b.number(resolve)?);
                match op {
                    '+' => Evaluated::Number(x + y),
                    '-' => Evaluated::Number(x - y),
                    '*' => Evaluated::Number(x * y),
                    '/' => Evaluated::Number(x / y),
                    '^' => Evaluated::Number(x.powf(y)),
                    '<' => Evaluated::Bool(x < y),
                    _ => Evaluated::Bool(x > y),
                }
            }
            Self::Call("if", args) => {
                return args[if args[0].truth(resolve)? { 1 } else { 2 }].evaluate(resolve);
            }
            Self::Call("not", args) => Evaluated::Bool(!args[0].truth(resolve)?),
            Self::Call(name @ ("and" | "or"), args) => {
                let stop_on = *name == "or";
                for arg in args {
                    if arg.truth(resolve)? == stop_on {
                        return Ok(Evaluated::Bool(stop_on));
                    }
                }
                Evaluated::Bool(!stop_on)
            }
            Self::Call(name, args) => {
                let x = args[0].number(resolve)?;
                // A bare number given to a trigonometric function is in degrees.
                let angle = || {
                    Ok::<_, Error>(if args[0].dim()? == ANGLE {
                        x
                    } else {
                        x.to_radians()
                    })
                };
                Evaluated::Number(match *name {
                    "sqrt" => x.sqrt(),
                    "exp" => x.exp(),
                    "ln" => x.ln(),
                    "log" => x.log10(),
                    "abs" => x.abs(),
                    "sin" => angle()?.sin(),
                    "cos" => angle()?.cos(),
                    "tan" => angle()?.tan(),
                    "asin" => x.asin(),
                    "acos" => x.acos(),
                    "atan" => x.atan(),
                    "round" => x.round(),
                    "roundup" => x.ceil(),
                    _ => x.floor(),
                })
            }
        };
        match result {
            Evaluated::Number(v) if !v.is_finite() => error("the result is not a finite number"),
            ok => Ok(ok),
        }
    }

    fn number(&self, resolve: &dyn Fn(ElementId) -> Result<Value>) -> Result<f64> {
        match self.evaluate(resolve)? {
            Evaluated::Number(v) => Ok(v),
            _ => error("expected a number"),
        }
    }

    fn truth(&self, resolve: &dyn Fn(ElementId) -> Result<Value>) -> Result<bool> {
        match self.evaluate(resolve)? {
            Evaluated::Bool(v) => Ok(v),
            _ => error("expected a condition"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eval(text: &str, target: DataType) -> Result<Value> {
        let symbol = |id, name: &str, data_type| Symbol {
            id: ElementId(id),
            name: name.into(),
            data_type,
        };
        let symbols = [
            symbol(1, "Width", DataType::Length),
            symbol(2, "Width Extra", DataType::Length),
            symbol(3, "Glazed", DataType::YesNo),
            symbol(4, "Finish", DataType::Material),
        ];
        Formula::parse(text, &symbols, target)?.evaluate(target, &|id| {
            Ok(match id.0 {
                1 => Value::Length(900.0),
                2 => Value::Length(50.0),
                _ => Value::YesNo(true),
            })
        })
    }

    #[track_caller]
    fn number(text: &str, expected: f64) {
        match eval(text, DataType::Number) {
            Ok(Value::Number(v)) => assert!((v - expected).abs() < 1e-9, "{text} = {v}"),
            other => panic!("{text}: {other:?}"),
        }
    }

    #[test]
    fn arithmetic_follows_precedence() {
        number("1 + 2 * 3", 7.0);
        number("(1 + 2) * 3", 9.0);
        number("10 - 4 - 3", 3.0);
        number("2 ^ 3 ^ 2", 512.0);
        number("-2 ^ 2", -4.0);
        number("2 * -3", -6.0);
    }

    #[test]
    fn functions() {
        number("sqrt(16) + abs(-2)", 6.0);
        number("ln(exp(2)) + log(1000)", 5.0);
        number("round(2.5) + roundup(2.1) + rounddown(2.9)", 8.0);
        number("sin(30) + cos(60 deg) + tan(45°)", 2.0);
        number("2 * pi", std::f64::consts::TAU);
        assert_eq!(
            eval("asin(1)", DataType::Angle),
            Ok(Value::Angle(std::f64::consts::FRAC_PI_2))
        );
        assert!(eval("acos(0) + atan(1)", DataType::Angle).is_ok());
    }

    #[test]
    fn conditions() {
        number("if(Glazed, 1, 2)", 1.0);
        number("if(not(Glazed), 1, 2)", 2.0);
        number("if(and(Width > 800 mm, Width < 1 m), 1, 2)", 1.0);
        number("if(or(Width = 1 mm, Width = 90 cm), 1, 2)", 1.0);
        assert_eq!(
            eval("if(Glazed, \"A\", \"B\")", DataType::Text),
            Ok(Value::Text("A".into()))
        );
    }

    #[test]
    fn areas_and_volumes_have_units() {
        number("Width * Width / 1 m²", 0.81);
        number("(2 m * 3 m * 4 m) / 2 m3", 12.0);
        number("if(1 m2 = 1000000 mm², 1, 0)", 1.0);
        assert_eq!(eval("2.5m²", DataType::Area), Ok(Value::Area(2.5e6)));
        assert_eq!(eval("2 m³", DataType::Volume), Ok(Value::Volume(2e9)));
    }

    #[test]
    fn longest_parameter_name_wins() {
        assert_eq!(
            eval("Width + Width Extra", DataType::Length),
            Ok(Value::Length(950.0))
        );
    }

    #[test]
    fn units_must_be_consistent() {
        assert_eq!(
            eval("Width * 2 m", DataType::Area),
            Ok(Value::Area(1_800_000.0))
        );
        assert_eq!(
            eval("sqrt(Width ^ 2)", DataType::Length),
            Ok(Value::Length(900.0))
        );
        for text in [
            "Width + 1",
            "Width * Width",
            "Width > 3",
            "if(Glazed, Width, 1)",
            "sqrt(Width)",
            "sin(Width)",
            "Width ^ 0.5",
            "Glazed",
            "Finish",
        ] {
            assert!(
                matches!(eval(text, DataType::Length), Err(Error::Formula(_))),
                "{text}"
            );
        }
    }

    #[test]
    fn malformed_and_undefined_results_are_errors() {
        let deep = format!("{}1{}", "(".repeat(900), ")".repeat(900));
        for text in [
            "",
            "1 +",
            "(1",
            "1 2",
            "Widths",
            "foo(1)",
            "if(1, 2, 3)",
            "sin(1, 2)",
            "1..2",
            "\"open",
            "1 / 0",
            "sqrt(-1)",
            "ln(0)",
            &deep,
        ] {
            assert!(
                matches!(eval(text, DataType::Number), Err(Error::Formula(_))),
                "{text}"
            );
        }
    }
}
