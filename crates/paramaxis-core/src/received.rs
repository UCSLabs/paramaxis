//! What came with elements from another program's IFC file: who they are there,
//! and their data. It is kept as it was sent, to go back with them.

use serde::{Deserialize, Serialize};

use crate::model::Record;
use crate::{Color, Document, ElementId, Error, ProjectInfo, Result, Transaction};

/// Anything that an IFC file says, with what it refers to inside it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Item {
    Whole(i64),
    Number(f64),
    Text(String),
    /// A word between full stops.
    Word(String),
    List(Vec<Item>),
    /// A value with the name of its type.
    Typed(String, Vec<Item>),
    /// An entity. Those that have an identifier are without it and its history.
    Thing(String, Vec<Item>),
    Missing,
}

impl Item {
    /// What a set of properties, or one of them, is called.
    pub fn name(&self) -> &str {
        match self {
            Self::Thing(kind, values) => {
                // A reference has a code before its name.
                let at = usize::from(kind == "IFCCLASSIFICATIONREFERENCE");
                values.get(at).map_or("", Self::text)
            }
            _ => "",
        }
    }

    fn text(&self) -> &str {
        match self {
            Self::Text(text) => text,
            _ => "",
        }
    }

    pub fn is(&self, wanted: &str) -> bool {
        matches!(self, Self::Thing(kind, _) if kind == wanted)
    }

    /// The properties or quantities in a set.
    pub fn members(&self) -> &[Item] {
        let list = match self {
            Self::Thing(kind, values) if kind == "IFCPHYSICALCOMPLEXQUANTITY" => values.get(2),
            Self::Thing(_, values) => values.last(),
            _ => None,
        };
        match list {
            Some(Self::List(members)) => members,
            _ => &[],
        }
    }

    /// As it is shown to people.
    pub fn shown(&self) -> String {
        let all = |items: &[Item]| {
            let items = items.iter().map(Self::shown).filter(|s| !s.is_empty());
            items.collect::<Vec<_>>().join(", ")
        };
        match self {
            Self::Whole(v) => v.to_string(),
            Self::Number(v) => ((v * 1e6).round() / 1e6).to_string(),
            Self::Text(v) => v.clone(),
            Self::Word(v) => match v.as_str() {
                "T" => "Yes".into(),
                "F" => "No".into(),
                "U" => "Unknown".into(),
                _ => v.clone(),
            },
            Self::List(items) | Self::Typed(_, items) => all(items),
            Self::Thing(kind, values) => match kind.as_str() {
                "IFCPROPERTYSINGLEVALUE"
                | "IFCPROPERTYENUMERATEDVALUE"
                | "IFCPROPERTYLISTVALUE" => values.get(2).map_or(String::new(), Self::shown),
                "IFCPROPERTYBOUNDEDVALUE" => {
                    let end = |i: usize| values.get(i).map_or(String::new(), Self::shown);
                    format!("{} to {}", end(3), end(2))
                }
                "IFCPROPERTYTABLEVALUE" => match (values.get(2), values.get(3)) {
                    (Some(Self::List(from)), Some(Self::List(to))) => {
                        let rows = from.iter().zip(to);
                        let rows = rows.map(|(a, b)| format!("{}: {}", a.shown(), b.shown()));
                        rows.collect::<Vec<_>>().join(", ")
                    }
                    _ => String::new(),
                },
                "IFCCOMPLEXPROPERTY" | "IFCPHYSICALCOMPLEXQUANTITY" => all(self.members()),
                kind if kind.starts_with("IFCQUANTITY") => {
                    values.get(3).map_or(String::new(), Self::shown)
                }
                _ => String::new(),
            },
            Self::Missing => String::new(),
        }
    }

    /// Gives values that go by the units of their project those units as their
    /// own, for when they leave it.
    pub(crate) fn say_units(&mut self, units: &[Item]) {
        let (kind, values) = match self {
            Self::List(items) => return items.iter_mut().for_each(|i| i.say_units(units)),
            Self::Thing(kind, values) if !kind.contains("UNIT") => (kind.as_str(), values),
            _ => return,
        };
        values.iter_mut().for_each(|v| v.say_units(units));
        // Where values are, and where their unit goes.
        let places: &[(usize, usize)] = match kind {
            "IFCPROPERTYSINGLEVALUE" | "IFCPROPERTYLISTVALUE" => &[(2, 3)],
            "IFCPROPERTYBOUNDEDVALUE" => &[(2, 4), (3, 4), (5, 4)],
            "IFCPROPERTYTABLEVALUE" => &[(2, 5), (3, 6)],
            "IFCPROPERTYENUMERATION" => &[(1, 2)],
            "IFCQUANTITYTIME" | "IFCQUANTITYWEIGHT" => &[(3, 2)],
            _ => &[],
        };
        for &(value, unit) in places {
            let first = match values.get(value) {
                Some(Self::List(items)) => items.first(),
                other => other,
            };
            let wanted = match (kind, first) {
                ("IFCQUANTITYTIME", _) => "TIMEUNIT".into(),
                ("IFCQUANTITYWEIGHT", _) => "MASSUNIT".into(),
                // Every measure is named after its unit.
                (_, Some(Self::Typed(measure, _))) => {
                    let name = measure.trim_start_matches("IFC");
                    name.replace("MEASURE", "UNIT")
                }
                _ => continue,
            };
            let is_wanted = |u: &&Item| match u {
                Self::Thing(kind, _) if kind == "IFCMONETARYUNIT" => wanted == "MONETARYUNIT",
                Self::Thing(_, values) => {
                    matches!(values.get(1), Some(Self::Word(w)) if *w == wanted)
                }
                _ => false,
            };
            if let Some(slot @ Self::Missing) = values.get_mut(unit)
                && let Some(unit) = units.iter().find(is_wanted)
            {
                *slot = unit.clone();
            }
        }
    }

    /// Whether it can be written in a file with nothing else getting in.
    pub fn is_sound(&self, depth: usize) -> bool {
        let word = |w: &str| {
            let plain = |c: char| c.is_ascii_alphanumeric() || c == '_';
            !w.is_empty() && w.chars().all(plain)
        };
        let all = |items: &[Item]| items.iter().all(|i| i.is_sound(depth + 1));
        depth < 48
            && match self {
                Self::Number(v) => v.is_finite(),
                Self::Word(w) => word(w),
                Self::List(items) => all(items),
                Self::Typed(kind, items) | Self::Thing(kind, items) => word(kind) && all(items),
                Self::Whole(_) | Self::Text(_) | Self::Missing => true,
            }
    }
}

/// A type as another program has it. Types here are made to suit shapes, so one
/// of theirs can be several of ours, or the other way round.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ReceivedType {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub global_id: Option<String>,
    /// What the format calls it, such as `IFCWALLTYPE`.
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element_type: Option<String>,
    /// Which of the usual ones of its kind it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub predefined: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub data: Vec<ElementId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<ElementId>,
}

/// Something that elements share, once for all of them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Kept {
    /// A set of properties or quantities, or a classification.
    /// Or a material, with its layers and so on.
    Data(Item),
    Type(ReceivedType),
    /// What a shape was described with, and the colour of each part of it.
    Shape(Vec<(Item, Option<Color>)>),
}

/// How the shape of an element was described, which can say more than the solid
/// made from it here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReceivedShape {
    /// Descriptions, and where each goes in the family made for it here: its
    /// three axes, and then its origin.
    pub parts: Vec<(ElementId, [f64; 12])>,
    /// The type made for it here, or the level of a room.
    pub kind: ElementId,
    /// What the corners of that add up to, and the colour of each part, to tell
    /// whether it has been edited. For a room, the point that it was placed by,
    /// with how what is round it lies, or else its bottom and top.
    pub measured: [f64; 7],
    pub colors: Vec<Color>,
}

/// What one element came with.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Received {
    /// Never that of a copy, which is something new.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub global_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object_type: Option<String>,
    /// The type it had there, and the one here that stands for that. Once it is
    /// given another, theirs no longer counts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<[ElementId; 2]>,
    /// The type here that it was given if it had none there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made: Option<ElementId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub data: Vec<ElementId>,
    /// Where it was and how large, to tell whether it has been edited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measured: Option<[f64; 7]>,
    /// What kind of thing it is there, with what only that kind has, if it is
    /// only a shape here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<Item>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<ElementId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<Box<ReceivedShape>>,
    /// The hole that it is in, or is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opening: Option<Box<Received>>,
}

impl Received {
    /// What a copy has of it.
    pub(crate) fn for_copy(&mut self) {
        (self.global_id, self.measured) = (None, None);
        if let Some(opening) = &mut self.opening {
            opening.for_copy();
        }
    }

    /// The type here that it was given when it came.
    pub fn made_as(&self) -> Option<ElementId> {
        self.kind.map(|[_, ours]| ours).or(self.made)
    }

    fn all_data(&self) -> impl Iterator<Item = ElementId> {
        let hole = self.opening.iter().flat_map(|o| &o.data);
        self.data.iter().chain(hole).chain(&self.material).copied()
    }

    fn all_ids(&self) -> impl Iterator<Item = &str> {
        let hole = self.opening.as_ref().and_then(|o| o.global_id.as_deref());
        self.global_id.as_deref().into_iter().chain(hole)
    }
}

/// Where the origin of the project is in the file it came from.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Origin {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// Degrees anticlockwise from the axes of the file to those here.
    pub turn: f64,
}

/// What a whole project came with.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ReceivedProject {
    /// The version of the format, such as `IFC2X3`.
    pub schema: String,
    pub project: Received,
    pub site: Received,
    pub building: Received,
    /// Units that properties are in, besides those that all files here have.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub units: Vec<Item>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
    /// What could not be kept, as people were told when it was opened.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lost: Vec<String>,
}

/// Whether text can be the identifier of something in an IFC file.
pub fn is_global_id(id: &str) -> bool {
    let plain = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c == b'$';
    id.len() == 22 && id.bytes().all(plain) && (b'0'..=b'3').contains(&id.as_bytes()[0])
}

/// A set of what was received, by its name, for showing.
pub type ShownSet = (String, Vec<(String, String)>);

impl Document {
    /// What an element came with from another program, if it did.
    pub fn received(&self, id: ElementId) -> Option<&Received> {
        self.instance(id).ok()?.received.as_deref()
    }

    /// The version of the format that a project came in, if that is older than the
    /// one it is written in.
    pub fn goes_back_newer(&self) -> Option<String> {
        let schema = self.project().received?.schema;
        schema
            .starts_with("IFC2X")
            .then(|| schema.replace('X', "x"))
    }

    /// Every identifier that came from another program.
    pub fn received_ids(&self) -> impl Iterator<Item = &str> {
        self.iter().flat_map(|(_, record)| {
            let (one, kind, whole) = match record {
                Record::Instance(i) => (i.received.as_deref(), None, None),
                Record::Received(kept) => match &**kept {
                    Kept::Type(kind) => (None, kind.global_id.as_deref(), None),
                    Kept::Data(_) | Kept::Shape(_) => (None, None, None),
                },
                Record::Project(p) => (None, None, p.received.as_deref()),
                _ => (None, None, None),
            };
            let whole = whole.map(|w| [&w.project, &w.site, &w.building]);
            let all = one.into_iter().chain(whole.into_iter().flatten());
            all.flat_map(Received::all_ids).chain(kind)
        })
    }

    fn kept(&self, id: ElementId) -> Option<&Kept> {
        match self.record(id) {
            Ok(Record::Received(kept)) => Some(kept),
            _ => None,
        }
    }

    pub fn received_data(&self, id: ElementId) -> Option<&Item> {
        match self.kept(id)? {
            Kept::Data(item) => Some(item),
            _ => None,
        }
    }

    pub fn received_shape(&self, id: ElementId) -> Option<&[(Item, Option<Color>)]> {
        match self.kept(id)? {
            Kept::Shape(items) => Some(items),
            _ => None,
        }
    }

    pub fn received_type(&self, id: ElementId) -> Option<&ReceivedType> {
        match self.kept(id)? {
            Kept::Type(kind) => Some(kind),
            _ => None,
        }
    }

    /// The type that an element had in the file it came from, unless it has
    /// been given another since.
    pub fn received_type_of(&self, id: ElementId) -> Option<(ElementId, &ReceivedType)> {
        let [theirs, ours] = self.received(id)?.kind?;
        let is_same = self.type_of(id) == Ok(ours);
        self.received_type(theirs)
            .filter(|_| is_same)
            .map(|t| (theirs, t))
    }

    /// The properties, quantities and classifications that came with an element
    /// and its type, as text.
    pub fn received_shown(&self, id: ElementId) -> Vec<ShownSet> {
        let Some(received) = self.received(id) else {
            return vec![];
        };
        let own = received.data.iter().map(|d| (d, ""));
        let kind = self.received_type_of(id);
        let of_type = kind.iter().flat_map(|(_, t)| &t.data);
        let all = own.chain(of_type.map(|d| (d, " (type)")));
        let mut sets: Vec<ShownSet> = vec![];
        let mut codes = vec![];
        for (item, whose) in all.filter_map(|(d, w)| Some((self.received_data(*d)?, w))) {
            if let Item::Thing(kind, values) = item
                && kind.starts_with("IFCCLASSIFICATION")
            {
                let system = match kind.as_str() {
                    "IFCCLASSIFICATIONREFERENCE" => values.get(3),
                    _ => None,
                };
                let system = match system {
                    Some(Item::Thing(_, v)) => v.get(3).map_or("", Item::text),
                    _ => "",
                };
                let title = values.get(2).map_or("", Item::text);
                let value = [item.name(), title].join(" ").trim().to_string();
                let name = if system.is_empty() { "Code" } else { system };
                codes.push((name.to_string(), value));
                continue;
            }
            let members = item.members().iter();
            let rows = members.map(|m| (m.name().to_string(), m.shown()));
            sets.push((format!("{}{whose}", item.name()), rows.collect()));
        }
        if !codes.is_empty() {
            sets.push(("Classification".into(), codes));
        }
        sets
    }

    /// Checks what a file has of all this, as it goes into others as it is.
    pub(crate) fn check_received(&self) -> Result<()> {
        let bad = |why: &str| Err(Error::BadFile(why.into()));
        let check = |received: &Received| {
            if received.all_ids().any(|id| !is_global_id(id)) {
                return bad("an IFC identifier is not valid");
            }
            if received.all_data().any(|d| self.received_data(d).is_none()) {
                return bad("data that came with an element is missing");
            }
            Ok(())
        };
        for (id, record) in self.iter() {
            match record {
                Record::Instance(i) => {
                    let Some(received) = &i.received else {
                        continue;
                    };
                    check(received)?;
                    if received.class.as_ref().is_some_and(|c| !c.is_sound(0)) {
                        return bad("the kind that an element came as is not valid");
                    }
                    if let Some(shape) = &received.shape {
                        let mut numbers = shape.parts.iter().flat_map(|(_, frame)| frame);
                        let there = |(id, _): &(ElementId, _)| self.received_shape(*id).is_some();
                        if !numbers.all(|v| v.is_finite()) || !shape.parts.iter().all(there) {
                            return bad("the shape that came with an element is not valid");
                        }
                    }
                    if let Some([theirs, _]) = received.kind
                        && self.received_type(theirs).is_none()
                    {
                        return bad("the type that came with an element is missing");
                    }
                }
                Record::Received(kept) => match &**kept {
                    Kept::Data(item) if !item.is_sound(0) => {
                        return bad("data that came with an element is not valid");
                    }
                    Kept::Shape(items) if !items.iter().all(|(i, _)| i.is_sound(0)) => {
                        return bad("a shape that came with an element is not valid");
                    }
                    Kept::Type(_) => {
                        let kind = self.received_type(id).expect("it is one");
                        let received = Received {
                            global_id: kind.global_id.clone(),
                            data: kind.data.clone(),
                            material: kind.material,
                            ..Received::default()
                        };
                        check(&received)?;
                        let words = std::iter::once(&kind.kind).chain(&kind.predefined);
                        if !words.cloned().all(|w| Item::Word(w).is_sound(0)) {
                            return bad("the type that came with an element is not valid");
                        }
                    }
                    Kept::Data(_) | Kept::Shape(_) => {}
                },
                _ => {}
            }
        }
        if let Some(whole) = &self.project().received {
            for received in [&whole.project, &whole.site, &whole.building] {
                check(received)?;
            }
            if !whole.units.iter().all(|u| u.is_sound(0)) {
                return bad("units that came with the project are not valid");
            }
            let o = whole.origin.unwrap_or_default();
            if ![o.x, o.y, o.z, o.turn].iter().all(|v| v.is_finite()) {
                return bad("the origin that came with the project is not valid");
            }
        }
        Ok(())
    }
}

impl Transaction<'_> {
    /// Keeps something for elements to share.
    // lean: it stays once nothing uses it, as a shared project could not tell
    // that from one still used in another copy. Purge them if files grow.
    pub fn keep_received(&mut self, kept: Kept) -> ElementId {
        self.add(Record::Received(Box::new(kept)))
    }

    pub fn set_received(&mut self, id: ElementId, received: Received) -> Result<()> {
        self.update_instance(id, |i| i.received = Some(Box::new(received)))
    }

    pub fn set_received_project(&mut self, received: ReceivedProject) -> Result<()> {
        self.set_project(ProjectInfo {
            received: Some(Box::new(received)),
            ..self.project()
        })
    }
}
