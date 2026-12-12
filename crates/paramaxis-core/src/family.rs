//! What loadable families are made of: parts whose sizes are formulas of the
//! family's own parameters. Also families as files.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::formula::{Formula, Symbol};
use crate::geometry::MIN_SIZE;
use crate::model::{Component, Record, Shape};
use crate::parameter::Binding;
use crate::slab::signed_area;
use crate::transaction::{Transaction, check_name};
use crate::{
    BuiltIn, Category, Color, DataType, Design, Document, ElementId, Error, FamilyKind, Line2,
    Loop, NewParameter, ParameterScope, Point2, Result, Value,
};

/// One part of a family. Its sizes are formulas, in which a number without a
/// unit is in millimetres.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Solid {
    pub name: String,
    pub shape: SolidShape,
    pub color: Color,
    /// A condition for it to be there at all. Always, if blank.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub visible: String,
    /// Whether plans show it.
    pub in_plan: bool,
}

/// All shapes stand upright. In doors and windows, x runs along the wall from
/// the middle of the opening, y towards the exterior from the middle of the
/// wall, and z up from the sill.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SolidShape {
    Box {
        from: [String; 3],
        to: [String; 3],
    },
    Cylinder {
        centre: [String; 2],
        radius: String,
        from: String,
        to: String,
    },
    /// A closed outline, with its corners in order.
    Extrusion {
        corners: Vec<[String; 2]>,
        from: String,
        to: String,
    },
}

/// An upright solid with the same outline all the way up. Its bottom and top
/// may slope, both alike.
#[derive(Debug, Clone, PartialEq)]
pub struct Prism {
    pub outline: Loop,
    /// Heights of the bottom and top at the first corner.
    pub low: f64,
    pub high: f64,
    /// How much both rise for each millimetre east and north.
    pub tilt: (f64, f64),
    /// Corners of the top, each over the same one of the outline, if it leans
    /// or tapers. Its bottom and top are then level.
    pub top: Option<Loop>,
    pub color: Color,
    pub in_plan: bool,
    /// Its sides stand for a curve, so the edges between them are not shown.
    pub is_round: bool,
}

impl Prism {
    /// How much higher a point in plan is than the first corner.
    pub fn rise_at(&self, p: Point2) -> f64 {
        let from = self.outline[0];
        self.tilt.0 * (p.x - from.x) + self.tilt.1 * (p.y - from.y)
    }

    /// Corners of the top as seen from above.
    pub fn top_outline(&self) -> &[Point2] {
        self.top.as_deref().unwrap_or(&self.outline)
    }

    /// Its outline at an elevation between its bottom and its top.
    pub fn outline_at(&self, elevation: f64) -> Loop {
        let Some(top) = &self.top else {
            return self.outline.clone();
        };
        let t = ((elevation - self.low) / (self.high - self.low).max(1e-9)).clamp(0.0, 1.0);
        let pairs = self.outline.iter().zip(top);
        pairs
            .map(|(a, b)| Point2::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t))
            .collect()
    }

    /// Elevations of its lowest and highest points.
    pub fn extent(&self) -> (f64, f64) {
        let rises = || self.outline.iter().map(|p| self.rise_at(*p));
        let least = rises().fold(f64::INFINITY, f64::min);
        let most = rises().fold(f64::NEG_INFINITY, f64::max);
        (self.low + least, self.high + most)
    }
}

/// Something made of parts, as built: from a family, or a stair and the like.
#[derive(Debug, Clone, PartialEq)]
pub struct ComponentShape {
    pub id: ElementId,
    pub category: Category,
    pub position: Point2,
    pub prisms: Vec<Prism>,
    /// Lines that plans show on top, such as the way up a stair.
    pub symbol: Vec<Line2>,
}

impl ComponentShape {
    /// Elevations of its lowest and highest points.
    pub fn extent(&self) -> (f64, f64) {
        let low = self.prisms.iter().map(|p| p.extent().0);
        let high = self.prisms.iter().map(|p| p.extent().1);
        (
            low.fold(f64::INFINITY, f64::min),
            high.fold(f64::NEG_INFINITY, f64::max),
        )
    }
}

/// What building many components in a row can share.
pub(crate) struct Built {
    /// Parts by type and thickness of wall.
    prisms: HashMap<(ElementId, u64), Vec<Prism>>,
    varying: BTreeSet<ElementId>,
}

impl Built {
    pub fn new(doc: &Document) -> Self {
        Self {
            prisms: HashMap::new(),
            varying: doc.varying_families(),
        }
    }
}

/// Stand-ins for the built-in sizes that parts of doors and windows can use.
const WIDTH: ElementId = ElementId(u64::MAX);
const HEIGHT: ElementId = ElementId(u64::MAX - 1);
const DEPTH: ElementId = ElementId(u64::MAX - 2);

/// How finely round parts are divided.
const SIDES: u32 = 24;

impl SolidShape {
    /// Its formulas, all of which give lengths.
    pub fn formulas(&self) -> Vec<&String> {
        match self {
            Self::Box { from, to } => from.iter().chain(to).collect(),
            Self::Cylinder {
                centre,
                radius,
                from,
                to,
            } => centre.iter().chain([radius, from, to]).collect(),
            Self::Extrusion { corners, from, to } => {
                corners.iter().flatten().chain([from, to]).collect()
            }
        }
    }

    pub fn formulas_mut(&mut self) -> Vec<&mut String> {
        match self {
            Self::Box { from, to } => from.iter_mut().chain(to).collect(),
            Self::Cylinder {
                centre,
                radius,
                from,
                to,
            } => centre.iter_mut().chain([radius, from, to]).collect(),
            Self::Extrusion { corners, from, to } => {
                corners.iter_mut().flatten().chain([from, to]).collect()
            }
        }
    }

    /// Builds it from the values of its formulas, in order. Gives the outline,
    /// the bottom and the top.
    fn build(&self, v: &[f64]) -> (Loop, f64, f64) {
        match self {
            Self::Box { .. } => {
                let (x, y) = (
                    [v[0].min(v[3]), v[0].max(v[3])],
                    [v[1].min(v[4]), v[1].max(v[4])],
                );
                let corners = [(x[0], y[0]), (x[1], y[0]), (x[1], y[1]), (x[0], y[1])];
                (corners.map(|(x, y)| Point2::new(x, y)).to_vec(), v[2], v[5])
            }
            Self::Cylinder { .. } => {
                let corner = |i| {
                    let turn = std::f64::consts::TAU * f64::from(i) / f64::from(SIDES);
                    Point2::new(v[0] + v[2] * turn.cos(), v[1] + v[2] * turn.sin())
                };
                ((0..SIDES).map(corner).collect(), v[3], v[4])
            }
            Self::Extrusion { corners, .. } => {
                let mut outline: Loop = (0..corners.len())
                    .map(|i| Point2::new(v[2 * i], v[2 * i + 1]))
                    .collect();
                if outline.len() > 2 && signed_area(&outline) < 0.0 {
                    outline.reverse();
                }
                (outline, v[v.len() - 2], v[v.len() - 1])
            }
        }
    }
}

impl Document {
    /// The parts of a family, in the order they were added.
    pub fn solids(&self, family: ElementId) -> Result<&[Solid]> {
        Ok(&self.family_record(family)?.solids)
    }

    /// Parameters of a family, in the order they were added.
    pub fn family_parameters(&self, family: ElementId) -> Vec<ElementId> {
        let parameters = self.user_parameters();
        let own = parameters.filter(|(_, p)| p.binding == Binding::Family(family));
        own.map(|(id, _)| id).collect()
    }

    /// What a family parameter is where nothing else is said.
    pub fn parameter_default(&self, id: ElementId) -> Option<Value> {
        self.user_parameter(id).ok()?.default.clone()
    }

    pub fn parameter_type(&self, id: ElementId) -> Result<DataType> {
        Ok(self.user_parameter(id)?.def.data_type)
    }

    pub fn parameter_scope(&self, id: ElementId) -> Result<ParameterScope> {
        Ok(self.user_parameter(id)?.def.scope)
    }

    /// What formulas in a family's parts can refer to.
    fn part_symbols(&self, family: ElementId) -> Result<Vec<Symbol>> {
        let own = self.user_parameters();
        let own = own.filter(|(_, p)| p.binding == Binding::Family(family));
        let mut symbols: Vec<_> = own
            .map(|(id, p)| Symbol {
                id,
                name: p.def.name.clone(),
                data_type: p.def.data_type,
            })
            .collect();
        if self.family_record(family)?.category.is_hosted() {
            let sizes = [
                (WIDTH, "Width"),
                (HEIGHT, "Height"),
                (DEPTH, "Wall Thickness"),
            ];
            symbols.extend(sizes.map(|(id, name)| Symbol {
                id,
                name: name.into(),
                data_type: DataType::Length,
            }));
        }
        Ok(symbols)
    }

    /// Parameters that the parts of a family depend on.
    pub(crate) fn solids_use(&self, family: ElementId, parameter: ElementId) -> bool {
        let (Ok(solids), Ok(symbols)) = (self.solids(family), self.part_symbols(family)) else {
            return false;
        };
        let uses = |text: &str, kind| {
            let formula = Formula::parse_in_family(text, &symbols, kind);
            formula.is_ok_and(|f| f.references().contains(&parameter))
        };
        solids.iter().any(|s| {
            s.shape.formulas().iter().any(|f| uses(f, DataType::Length))
                || uses(&s.visible, DataType::YesNo)
        })
    }

    /// A family's parts for one of its types, or for one thing placed from it.
    /// `depth` is the thickness of the wall that a door or window is in.
    pub fn prisms(
        &self,
        type_id: ElementId,
        instance: Option<ElementId>,
        depth: f64,
    ) -> Result<Vec<Prism>> {
        let kind = self.type_record(type_id)?;
        let family = self.family_record(kind.family)?;
        if family.solids.is_empty() {
            return Ok(vec![]);
        }
        let symbols = self.part_symbols(kind.family)?;
        let cache = RefCell::default();
        let resolve = |id: ElementId| -> Result<Value> {
            match (id, kind.size) {
                (WIDTH, Some(size)) => return Ok(Value::Length(size.width)),
                (HEIGHT, Some(size)) => return Ok(Value::Length(size.height)),
                (DEPTH, _) => return Ok(Value::Length(depth)),
                _ => {}
            }
            let parameter = self.user_parameter(id)?;
            let value = match (parameter.def.scope, instance) {
                // Before anything is placed, there is only the usual value.
                (ParameterScope::Instance, None) => parameter.default.clone(),
                (ParameterScope::Type, _) => self.user_value(type_id, id, &cache)?,
                (ParameterScope::Instance, Some(placed)) => self.user_value(placed, id, &cache)?,
            };
            value.ok_or_else(|| Error::Formula("a referenced parameter has no value".into()))
        };
        let length = |text: &String| -> Result<f64> {
            let formula = Formula::parse_in_family(text, &symbols, DataType::Length)?;
            match formula.evaluate(DataType::Length, &resolve)? {
                Value::Length(v) => Ok(v),
                _ => Err(Error::Formula("the result is not a length".into())),
            }
        };
        let mut prisms = vec![];
        for solid in &family.solids {
            let named = |e: Error| Error::Formula(format!("{}: {e}", solid.name));
            if !solid.visible.trim().is_empty() {
                let shown = Formula::parse_in_family(&solid.visible, &symbols, DataType::YesNo)
                    .and_then(|f| f.evaluate(DataType::YesNo, &resolve))
                    .map_err(named)?;
                if shown == Value::YesNo(false) {
                    continue;
                }
            }
            let values = solid.shape.formulas().into_iter().map(length);
            let values: Vec<f64> = values.collect::<Result<_>>().map_err(named)?;
            let (outline, low, high) = solid.shape.build(&values);
            let solid_enough = outline.len() >= 3
                && signed_area(&outline).abs() >= MIN_SIZE * MIN_SIZE
                && high - low >= MIN_SIZE;
            if !solid_enough {
                return Err(Error::InvalidValue(format!(
                    "{:?} would have no size in type {:?}",
                    solid.name, kind.name
                )));
            }
            prisms.push(Prism {
                top: None,
                outline,
                low,
                high,
                tilt: (0.0, 0.0),
                color: solid.color,
                in_plan: solid.in_plan,
                is_round: matches!(solid.shape, SolidShape::Cylinder { .. }),
            });
        }
        Ok(prisms)
    }

    /// Families with parts whose parameters can differ between things of one type.
    pub(crate) fn varying_families(&self) -> BTreeSet<ElementId> {
        let own = self.user_parameters();
        let own = own.filter(|(_, p)| p.def.scope == ParameterScope::Instance);
        let families = own.filter_map(|(_, p)| match p.binding {
            Binding::Family(family) => Some(family),
            Binding::Categories(_) => None,
        });
        families
            .filter(|f| self.solids(*f).is_ok_and(|s| !s.is_empty()))
            .collect()
    }

    /// Checks that every type of a family can be built.
    pub(crate) fn check_family(&self, family: ElementId) -> Result<()> {
        if self.solids(family)?.is_empty() {
            return Ok(());
        }
        let types = self.types_of(family).into_iter();
        for type_id in types {
            self.prisms(type_id, None, 200.0)?;
        }
        Ok(())
    }

    /// Something placed from a family with parts. `None` for anything else.
    /// `built` remembers parts that are the same for everything of a type.
    pub(crate) fn component_shape(
        &self,
        id: ElementId,
        built: &mut Built,
    ) -> Option<ComponentShape> {
        let instance = self.instance(id).ok()?;
        if matches!(instance.shape, Shape::Stair(_) | Shape::Railing(_)) {
            return self.stair_shape(id);
        }
        if matches!(instance.shape, Shape::Run(_)) {
            let network = crate::services::Network::new(self, |_| true);
            return self.run_shape(id, &network);
        }
        if matches!(instance.shape, Shape::Site(_)) {
            return self.site_shape(id, &[]).map(|(shape, _)| shape);
        }
        if matches!(instance.shape, Shape::Structural(_)) {
            return self.structural_shape(id);
        }
        let family = self.family_of(id).ok()?;
        if self.solids(family).ok()?.is_empty() {
            return None;
        }
        let (position, along, mirrored, bottom, depth) = match &instance.shape {
            Shape::Component(c) => {
                let (sin, cos) = c.rotation.sin_cos();
                (
                    c.position,
                    (cos, sin),
                    c.mirrored,
                    self.elevation(id).ok()?,
                    0.0,
                )
            }
            Shape::Opening(o) => {
                let g = self.wall_geometry(o.host).ok()?;
                // Across the opening, from one side to the other.
                let half = self.size_of(id).ok()?.width / 2.0;
                let share = g.centerline.length() / g.length();
                let ends = [-half, half].map(|x| g.centerline.at((o.along + x) * share));
                let across = Line2::new(ends[0], ends[1]);
                let (mut dx, mut dy) = across.direction_at(0.0);
                let exterior_left = across.left_of(g.exterior_face.at(0.0)) > 0.0;
                // Towards the way it opens, with its hinge where it was put.
                let turned = exterior_left != o.opens_out;
                if turned {
                    (dx, dy) = (-dx, -dy);
                }
                let mirrored = o.hinge_far != turned;
                let middle = across.at(across.length() / 2.0);
                (
                    middle,
                    (dx, dy),
                    mirrored,
                    self.elevation(id).ok()?,
                    g.width,
                )
            }
            _ => return None,
        };
        let varies = built.varying.contains(&family);
        let key = (instance.type_id, depth.to_bits());
        let local = match built.prisms.get(&key).filter(|_| !varies) {
            Some(prisms) => prisms.clone(),
            None => {
                let prisms = self.prisms(instance.type_id, Some(id), depth).ok()?;
                built.prisms.insert(key, prisms.clone());
                prisms
            }
        };
        let place = |p: &Point2| {
            let x = if mirrored { -p.x } else { p.x };
            Point2::new(
                position.x + x * along.0 - p.y * along.1,
                position.y + x * along.1 + p.y * along.0,
            )
        };
        let prisms = local.into_iter().map(|prism| {
            let mut outline: Loop = prism.outline.iter().map(place).collect();
            if mirrored {
                outline.reverse();
            }
            Prism {
                outline,
                low: prism.low + bottom,
                high: prism.high + bottom,
                ..prism
            }
        });
        Some(ComponentShape {
            id,
            category: self.category(id).ok()?,
            position,
            prisms: prisms.collect(),
            symbol: vec![],
        })
    }

    /// One thing placed from a family with parts, as built.
    pub fn component_as_built(&self, id: ElementId) -> Option<ComponentShape> {
        self.component_shape(id, &mut Built::new(self))
    }

    pub(crate) fn component(&self, id: ElementId) -> Result<&Component> {
        match &self.instance(id)?.shape {
            Shape::Component(c) => Ok(c),
            _ => Err(wrong_kind(id, "component")),
        }
    }

    /// Every family that can be loaded, with its category.
    pub fn loaded_families(&self) -> Vec<(ElementId, Category)> {
        let families = self.iter().filter_map(|(id, r)| match r {
            Record::Family(f) if f.kind == FamilyKind::Loadable => Some((id, f.category)),
            _ => None,
        });
        families.collect()
    }
}

impl Transaction<'_> {
    /// Replaces the parts of a family.
    pub fn set_solids(&mut self, family: ElementId, solids: Vec<Solid>) -> Result<()> {
        let mut record = self.family_record(family)?.clone();
        if record.kind == FamilyKind::System {
            return Err(Error::Locked(format!("system family {:?}", record.name)));
        }
        let symbols = self.part_symbols(family)?;
        for solid in &solids {
            check_name(&solid.name)?;
            let named = |e: Error| Error::Formula(format!("{}: {e}", solid.name));
            for text in solid.shape.formulas() {
                Formula::parse_in_family(text, &symbols, DataType::Length).map_err(named)?;
            }
            if !solid.visible.trim().is_empty() {
                Formula::parse_in_family(&solid.visible, &symbols, DataType::YesNo)
                    .map_err(named)?;
            }
        }
        record.solids = solids;
        self.write(family, Some(Record::Family(record)));
        self.check_family(family)
    }

    pub fn set_parameter_default(&mut self, id: ElementId, value: Value) -> Result<()> {
        let mut parameter = self.user_parameter(id)?.clone();
        value.check(parameter.def.data_type, &parameter.def.name)?;
        parameter.default = Some(value);
        self.write(id, Some(Record::Parameter(parameter)));
        Ok(())
    }

    /// Turns a component by an angle in radians about its own position.
    pub fn set_rotation(&mut self, id: ElementId, rotation: f64) -> Result<()> {
        if !rotation.is_finite() {
            return Err(Error::InvalidValue("rotation must be finite".into()));
        }
        self.component(id)?;
        self.update_instance(id, |i| {
            if let Shape::Component(c) = &mut i.shape {
                c.rotation = rotation;
            }
        })
    }
}

// ---- Files ----

const FORMAT: &str = "paramaxis-family";
const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct FamilyFile {
    format: String,
    version: u32,
    name: String,
    category: Category,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    design: Option<Design>,
    #[serde(default)]
    parameters: Vec<SavedParameter>,
    #[serde(default)]
    solids: Vec<Solid>,
    types: Vec<SavedType>,
}

#[derive(Serialize, Deserialize)]
struct SavedParameter {
    name: String,
    kind: DataType,
    /// Each thing placed has its own, rather than sharing its type's.
    #[serde(default)]
    per_instance: bool,
    default: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    formula: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct SavedType {
    name: String,
    /// Width and height, for doors and windows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    size: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    values: BTreeMap<String, Value>,
}

impl Document {
    /// The text of a file holding one family, to load into other projects.
    pub fn family_to_file(&self, id: ElementId) -> Result<String> {
        let family = self.family_record(id)?;
        if family.kind != FamilyKind::Loadable {
            return Err(wrong_kind(id, "loadable family"));
        }
        let parameters = self.family_parameters(id);
        let saved = parameters.iter().map(|p| {
            let p = self.user_parameter(*p)?;
            Ok(SavedParameter {
                name: p.def.name.clone(),
                kind: p.def.data_type,
                per_instance: p.def.scope == ParameterScope::Instance,
                default: p.default.clone().ok_or_else(|| wrong_kind(id, "family"))?,
                formula: p.formula.as_ref().map(|f| f.text.clone()),
            })
        });
        let types = self.types_of(id).into_iter().map(|t| {
            let kind = self.type_record(t)?;
            let mut values = BTreeMap::new();
            for p in &parameters {
                let parameter = self.user_parameter(*p)?;
                let own =
                    parameter.def.scope == ParameterScope::Type && parameter.formula.is_none();
                if let Some(value) = kind.values.get(&(*p).into()).filter(|_| own) {
                    values.insert(parameter.def.name.clone(), value.clone());
                }
            }
            Ok(SavedType {
                name: kind.name.clone(),
                size: kind.size.map(|s| [s.width, s.height]),
                values,
            })
        });
        let file = FamilyFile {
            format: FORMAT.into(),
            version: VERSION,
            name: family.name.clone(),
            category: family.category,
            design: family.design,
            parameters: saved.collect::<Result<_>>()?,
            solids: family.solids.clone(),
            types: types.collect::<Result<_>>()?,
        };
        Ok(serde_json::to_string_pretty(&file).expect("families are always valid JSON"))
    }
}

impl Transaction<'_> {
    /// Loads a family from a file. One that the project already has, by name,
    /// is brought up to date: everything placed from it changes to match.
    pub fn load_family_file(&mut self, text: &str) -> Result<ElementId> {
        let file: FamilyFile =
            serde_json::from_str(text).map_err(|e| Error::BadFile(e.to_string()))?;
        if file.format != FORMAT {
            return Err(Error::BadFile("it does not hold a family".into()));
        }
        if file.version > VERSION {
            return Err(Error::NewerFormat(file.version));
        }
        let mut families = self.loaded_families().into_iter();
        let old = families
            .find(|(id, c)| *c == file.category && self.name(*id).is_ok_and(|n| n == file.name));
        let family = match (old, file.design) {
            (Some((id, _)), _) => id,
            (None, Some(design)) if design.category() == file.category => {
                self.load_design(&file.name, design)?
            }
            (None, _) => self.load_family(&file.name, file.category)?,
        };
        // Parts come last, as they may refer to any of the parameters.
        let mut parameters = BTreeMap::new();
        let known = self.family_parameters(family);
        for p in &file.parameters {
            let same = known.iter().copied().find(|id| {
                let old = self.user_parameter(*id);
                old.is_ok_and(|o| o.def.name == p.name && o.def.data_type == p.kind)
            });
            let id = match same {
                Some(id) => id,
                None => {
                    let scope = match p.per_instance {
                        true => ParameterScope::Instance,
                        false => ParameterScope::Type,
                    };
                    let def = NewParameter::new(&p.name, p.kind, scope);
                    self.add_family_parameter(family, def, p.default.clone())?
                }
            };
            parameters.insert(p.name.clone(), id);
        }
        for p in &file.parameters {
            self.set_formula(parameters[&p.name], p.formula.as_deref())?;
        }
        for saved in &file.types {
            let mut types = self.types_of(family).into_iter();
            let old = types.find(|t| self.name(*t).is_ok_and(|n| n == saved.name));
            let kind = match old {
                Some(id) => id,
                None => self.create_type(family, &saved.name)?,
            };
            if let Some([width, height]) = saved.size {
                self.set_parameter(kind, BuiltIn::Width, Value::Length(width))?;
                self.set_parameter(kind, BuiltIn::Height, Value::Length(height))?;
            }
            for (name, value) in &saved.values {
                let id = parameters.get(name).ok_or_else(|| {
                    Error::BadFile(format!("type {:?} has a value for {name:?}", saved.name))
                })?;
                self.set_parameter(kind, *id, value.clone())?;
            }
        }
        self.set_solids(family, file.solids)?;
        Ok(family)
    }
}
