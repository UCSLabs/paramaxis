//! The records a document stores. Every one is keyed by an [`ElementId`].

use std::collections::BTreeMap;
use std::fmt;

use crate::formula::Formula;
use crate::parameter::{ParameterId, UserParameter, Value};
use crate::wall::{Wall, WallStructure};
use crate::{Category, DataType, ObjectStyle, Point2};

/// Identifies a record for the life of the document. Never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ElementId(pub(crate) u64);

impl fmt::Display for ElementId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FamilyKind {
    /// Built in; cannot be loaded or deleted.
    System,
    /// Authored separately and loaded into the project.
    Loadable,
    /// A one-off authored inside the project: one type, one instance.
    InPlace,
}

pub(crate) type Values = BTreeMap<ParameterId, Value>;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Family {
    pub name: String,
    pub category: Category,
    pub kind: FamilyKind,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FamilyType {
    pub family: ElementId,
    pub name: String,
    /// Present exactly on types of the built-in wall family.
    pub structure: Option<WallStructure>,
    pub values: Values,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Instance {
    pub type_id: ElementId,
    pub shape: Shape,
    pub values: Values,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Shape {
    Level(Level),
    Wall(Wall),
    Component(Component),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Level {
    pub name: String,
    pub elevation: f64,
}

/// A point-placed instance of a loadable or in-place family.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Component {
    pub level: ElementId,
    pub offset: f64,
    pub position: Point2,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GlobalParameter {
    pub name: String,
    pub data_type: DataType,
    pub value: Value,
    pub formula: Option<Formula>,
}

/// Graphics of a category, or of one of its subcategories.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Style {
    pub category: Category,
    pub subcategory: Option<String>,
    pub built_in: bool,
    pub style: ObjectStyle,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Record {
    Family(Family),
    Type(FamilyType),
    Instance(Instance),
    Parameter(UserParameter),
    Global(GlobalParameter),
    Material(String),
    Style(Style),
}
