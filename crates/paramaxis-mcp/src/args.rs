//! Reads what a tool was given, saying plainly what is wrong with it if it
//! cannot be used.

use std::collections::BTreeSet;

use paramaxis_core::{Category, Document, ElementId, Point2};
use serde_json::{Map, Value as Json, json};

use crate::Names;

pub struct Args<'a> {
    map: &'a Map<String, Json>,
}

impl<'a> Args<'a> {
    pub fn new(map: &'a Map<String, Json>) -> Self {
        Self { map }
    }

    /// Refuses anything unknown, which is more likely a slip than meant.
    pub fn check(&self, known: impl Fn(&str) -> bool) -> Result<(), String> {
        match self.map.keys().find(|k| !known(k)) {
            Some(key) => Err(format!("{key:?} is not something this takes")),
            None => Ok(()),
        }
    }

    pub fn get(&self, key: &str) -> Option<&'a Json> {
        self.map.get(key).filter(|v| !v.is_null())
    }

    pub fn need(&self, key: &str) -> Result<&'a Json, String> {
        self.get(key).ok_or_else(|| format!("{key:?} is missing"))
    }

    pub fn optional(&self, key: &str) -> Result<Option<&'a str>, String> {
        let text = |v: &'a Json| v.as_str().ok_or_else(|| format!("{key:?} must be text"));
        self.get(key).map(text).transpose()
    }

    pub fn text(&self, key: &str) -> Result<&'a str, String> {
        self.optional(key)?
            .ok_or_else(|| format!("{key:?} is missing"))
    }

    pub fn flag(&self, key: &str) -> Result<bool, String> {
        match self.get(key) {
            None => Ok(false),
            Some(v) => v
                .as_bool()
                .ok_or_else(|| format!("{key:?} must be true or false")),
        }
    }

    pub fn number(&self, key: &str) -> Result<f64, String> {
        number(self.need(key)?, key)
    }

    pub fn number_or(&self, key: &str, usual: f64) -> Result<f64, String> {
        self.get(key).map_or(Ok(usual), |v| number(v, key))
    }

    pub fn point(&self, key: &str) -> Result<Point2, String> {
        point(self.need(key)?, key)
    }

    pub fn points(&self, key: &str) -> Result<Vec<Point2>, String> {
        points(self.need(key)?, key)
    }

    pub fn category(&self, key: &str) -> Result<Option<Category>, String> {
        let Some(name) = self.optional(key)? else {
            return Ok(None);
        };
        let mut all = Category::ALL.iter();
        let found = all.find(|c| c.name().eq_ignore_ascii_case(name.trim()));
        found.copied().map(Some).ok_or_else(|| {
            let names: Vec<_> = Category::ALL.iter().map(|c| c.name()).collect();
            format!(
                "there is no category {name:?}. There are: {}",
                names.join(", ")
            )
        })
    }

    /// One element, by number or by the name an operation gave it.
    pub fn numbers(&self, key: &str) -> Result<Option<Vec<f64>>, String> {
        let Some(given) = self.get(key) else {
            return Ok(None);
        };
        let given = given
            .as_array()
            .ok_or_else(|| format!("{key:?} must be a list"))?;
        given
            .iter()
            .map(|v| number(v, key))
            .collect::<Result<_, _>>()
            .map(Some)
    }

    /// Several categories by name.
    pub fn categories(&self, key: &str) -> Result<BTreeSet<Category>, String> {
        let given = self.need(key)?.as_array();
        let given = given.ok_or_else(|| format!("{key:?} must be a list of categories"))?;
        let named = given.iter().map(|name| {
            let name = name.as_str().unwrap_or_default().trim();
            let mut all = Category::ALL.iter();
            let found = all.find(|c| c.name().eq_ignore_ascii_case(name));
            found
                .copied()
                .ok_or_else(|| format!("there is no category {name:?}"))
        });
        named.collect()
    }

    pub fn id(&self, doc: &Document, names: &Names, key: &str) -> Result<ElementId, String> {
        match ids(doc, names, self.need(key)?, key)?[..] {
            [id] => Ok(id),
            _ => Err(format!("{key:?} must be a single element")),
        }
    }

    pub fn ids(&self, doc: &Document, names: &Names, key: &str) -> Result<Vec<ElementId>, String> {
        ids(doc, names, self.need(key)?, key)
    }

    /// A level, which may also go by its own name.
    pub fn level(&self, doc: &Document, names: &Names, key: &str) -> Result<ElementId, String> {
        let given = self.need(key)?;
        if let Some(name) = given.as_str().filter(|n| !n.starts_with('$')) {
            let levels = doc.levels();
            let named = |l: &&ElementId| doc.name(**l).is_ok_and(|n| n.eq_ignore_ascii_case(name));
            return levels.iter().find(named).copied().ok_or_else(|| {
                let names: Vec<_> = levels.iter().filter_map(|l| doc.name(*l).ok()).collect();
                format!(
                    "there is no level {name:?}. There are: {}",
                    names.join(", ")
                )
            });
        }
        let id = self.id(doc, names, key)?;
        match doc.levels().contains(&id) {
            true => Ok(id),
            false => Err(format!("element {id} is not a level")),
        }
    }
}

pub fn number(value: &Json, key: &str) -> Result<f64, String> {
    value
        .as_f64()
        .ok_or_else(|| format!("{key:?} must be a number"))
}

pub fn point(value: &Json, key: &str) -> Result<Point2, String> {
    let pair = value.as_array().filter(|a| a.len() == 2);
    let pair = pair.and_then(|a| Some(Point2::new(a[0].as_f64()?, a[1].as_f64()?)));
    pair.ok_or_else(|| format!("{key:?} must be made of points, each [x, y] in millimetres"))
}

pub fn points(value: &Json, key: &str) -> Result<Vec<Point2>, String> {
    let all = value.as_array();
    let all = all.ok_or_else(|| format!("{key:?} must be a list of points"))?;
    all.iter().map(|p| point(p, key)).collect()
}

fn ids(doc: &Document, names: &Names, value: &Json, key: &str) -> Result<Vec<ElementId>, String> {
    match value {
        Json::Number(n) => {
            let found = n.as_u64().and_then(|n| doc.element(n));
            Ok(vec![
                found.ok_or_else(|| format!("there is no element {n}"))?,
            ])
        }
        Json::String(name) => {
            let made = name.strip_prefix('$').and_then(|n| names.get(n));
            made.cloned().ok_or_else(|| {
                format!("{key:?} must be an element's number, or \"$name\" for something made earlier in the same edit, not {name:?}")
            })
        }
        Json::Array(all) => {
            let found = all.iter().map(|v| match v {
                Json::Array(_) => Err(format!("{key:?} must be a plain list")),
                v => ids(doc, names, v, key),
            });
            Ok(found.collect::<Result<Vec<_>, _>>()?.concat())
        }
        _ => Err(format!("{key:?} must be an element's number")),
    }
}

pub fn id_schema(about: &str) -> Json {
    json!({"type": ["integer", "string"], "description": about})
}

pub fn point_schema(about: &str) -> Json {
    let mut schema = json!({
        "type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2,
    });
    if !about.is_empty() {
        schema["description"] = json!(about);
    }
    schema
}
