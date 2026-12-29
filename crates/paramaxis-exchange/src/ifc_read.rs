//! Opens an IFC file as a model that can be edited.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use paramaxis_core::{
    Boundary, BuildingModel, BuiltIn, Category, Color, CurtainGrid, DataType, Design, Document,
    ElementId, Enclosure, EnergySettings, Error, Item, Kept, Layer, LayerFunction, Line2, Loop,
    NewParameter, OpeningPlacement, Origin, ParameterScope, PhaseStatus, Point2, ProjectInfo,
    Received, ReceivedProject, ReceivedShape, ReceivedType, SlopeArrow, Solid, SolidShape, Survey,
    SurveyPoint, Through, TopConstraint, Transaction, Value as Setting, WallExtent, WallPlacement,
    WallStructure, is_global_id,
};

use crate::described::{Descriptions, is_faceted};
use crate::ifc_write::{LOAD_BEARING, STATUSES, UNSPECIFIED};
use crate::received::{
    OWN_SET, Tally, Units, colors, measure, measure_parts, measure_room, other_units, whole,
};
use crate::solid::{Frame, Mesh, Part, Shape, Shapes, area, hull, inside, invert, pushed, tidy};
use crate::step::{self, Entities, Entity, Value};

/// A model read from a file, and anything the reader should be told about it.
#[derive(Debug, Clone)]
pub struct Imported {
    pub doc: Document,
    pub notes: Vec<String>,
}

/// What an unnamed thing is called.
const UNNAMED: &str = "Imported";
const GREY: Color = Color {
    r: 200,
    g: 200,
    b: 200,
};

/// Reads the text of an IFC2x3 or IFC4 file.
pub fn read_ifc(text: &str) -> Result<Imported, String> {
    if !text
        .trim_start_matches('\u{feff}')
        .trim_start()
        .starts_with("ISO-10303-21")
    {
        return Err("it is not an IFC file".into());
    }
    let entities = step::read(text).ok_or("the file is damaged or incomplete")?;
    if !entities.values().any(|e| e.kind == "IFCPROJECT") {
        return Err("it has no project in it".into());
    }
    let (scale, turn) = units(&entities);
    let mut doc = Document::new();
    let mut import = Import::new(&entities, Shapes::new(&entities, scale, turn));
    let schema = text.split_once("FILE_SCHEMA").map_or("", |(_, rest)| rest);
    import.schema = schema.split('\'').nth(1).unwrap_or("").to_uppercase();
    let result = doc.transact("Import IFC", |t| import.everything(t));
    result.map_err(|e| e.to_string())?;
    import.unplaced = located(&entities, &mut doc, scale, import.base);
    // Rooms go in once there are walls to find around them.
    let model = BuildingModel::new(&doc);
    let roofs = std::mem::take(&mut import.under_roofs);
    import.attach(&mut doc, &model, &roofs);
    let result = doc.transact("Import IFC", |t| {
        import.rooms(t);
        Ok(())
    });
    result.map_err(|e| e.to_string())?;
    let result = doc.transact("Import IFC", |t| import.keep_measures(t));
    result.map_err(|e| e.to_string())?;
    doc.clear_history();
    let moved = import.base != Frame::WORLD;
    let moved = moved.then(|| "moved near the origin from a long way off".to_string());
    Ok(Imported {
        doc,
        notes: import.notes().into_iter().chain(moved).collect(),
    })
}

/// What each identifier is of: elements before types, and those before what only
/// says something of them, and then whatever has the lowest number.
fn owners(entities: &Entities) -> HashMap<&str, u64> {
    let rank = |id: &u64| {
        let kind = entities[id].kind.as_str();
        let says = ["IFCREL", "IFCPROPERTYSET", "IFCELEMENTQUANTITY"];
        match says.iter().any(|s| kind.starts_with(s)) {
            true => 2,
            false => i32::from(kind.ends_with("TYPE") || kind.ends_with("STYLE")),
        }
    };
    let mut all = HashMap::new();
    for (id, entity) in entities {
        if let Some(text) = entity.value(0).text().filter(|t| is_global_id(t)) {
            let owner = all.entry(text).or_insert(*id);
            if (rank(id), id) < (rank(owner), owner) {
                *owner = *id;
            }
        }
    }
    all
}

/// Millimetres in the file's unit of length, and radians in its unit of angle.
fn units(entities: &Entities) -> (f64, f64) {
    let assigned = entities.values().filter(|e| e.kind == "IFCUNITASSIGNMENT");
    let units: Vec<u64> = assigned.flat_map(|a| a.value(0).references()).collect();
    let word = |v: &Value, word: &str| *v == Value::Word(word.into());
    let find = |kind: &str| {
        let mut units = units.iter().filter_map(|id| entities.get(id));
        units
            .find(|u| word(u.value(1), kind))
            .map(|u| size(entities, u, 0))
    };
    (
        find("LENGTHUNIT").flatten().unwrap_or(1.0) * 1000.0,
        find("PLANEANGLEUNIT").flatten().unwrap_or(1.0),
    )
}

/// Takes where the model is from the file. Gives what is wrong with that, if anything.
fn located(entities: &Entities, doc: &mut Document, scale: f64, base: Frame) -> Option<String> {
    let all = |kind: &'static str| entities.values().filter(move |e| e.kind == kind);
    let mut contexts = all("IFCGEOMETRICREPRESENTATIONCONTEXT");
    let mut turn = contexts.find_map(|c| {
        let way = entities.get(&c.value(5).reference()?)?.value(0).list();
        let (x, y) = (way.first()?.number()?, way.get(1)?.number()?);
        Some(x.atan2(y).to_degrees())
    });
    let mut point = None;
    if let Some(map) = all("IFCMAPCONVERSION").next() {
        let number = |i: usize| map.value(i).number();
        let grid = map.value(1).reference().and_then(|id| entities.get(&id));
        let unit = grid.and_then(|g| entities.get(&g.value(6).reference()?));
        // In the units of the model, unless the grid has its own.
        let size = unit.and_then(|u| size(entities, u, 0));
        let size = size.map_or(scale, |metres| metres * 1000.0);
        let length = |i| number(i).unwrap_or(0.0) * size;
        let name = grid.and_then(|g| g.value(0).text()).unwrap_or_default();
        point = Some(SurveyPoint {
            at: Point2::default(),
            east: length(2),
            north: length(3),
            height: length(4),
            grid: match name {
                "Unknown" => String::new(),
                name => name.into(),
            },
        });
        if let (Some(x), Some(y)) = (number(5), number(6)) {
            turn = Some(y.atan2(x).to_degrees());
        }
    }
    // What the file says is of its own origin, and that may be far from ours.
    if base != Frame::WORLD {
        let [x, y, z] = base.origin;
        let theirs = Survey {
            point: point.unwrap_or_default(),
            turn: turn.unwrap_or(0.0),
        };
        let here = theirs.of(Point2::new(x, y));
        point = Some(SurveyPoint {
            east: here.x,
            north: here.y,
            height: theirs.height(z),
            ..theirs.point
        });
        turn = Some(theirs.turn + base.angle().to_degrees());
    }
    let turn = turn.filter(|t| *t != 0.0);
    let angle = |v: &Value| {
        let parts: Vec<_> = v.list().iter().filter_map(Value::number).collect();
        let sizes = [1.0, 60.0, 3600.0, 3600.0 * 1e6];
        let sum = parts.iter().zip(sizes).map(|(v, size)| v / size).sum();
        (parts.len() > 2).then_some(sum)
    };
    let mut sites = all("IFCSITE");
    let place: Option<(f64, f64)> =
        sites.find_map(|s| Some((angle(s.value(9))?, angle(s.value(10))?)));
    if turn.is_none() && point.is_none() && place.is_none() {
        return None;
    }
    let result = doc.transact("Import IFC", |t| {
        if let Some((latitude, longitude)) = place {
            let energy = t.energy();
            t.set_energy(EnergySettings {
                latitude,
                longitude,
                ..energy
            })?;
        }
        if let Some(turn) = turn {
            t.set_true_north((turn * 1e6).round() / 1e6)?;
        }
        if point.is_some() {
            t.set_survey_point(point)?;
        }
        Ok(())
    });
    let why = result.err()?;
    Some(format!("where it is in the world was left out, as {why}"))
}

/// How many metres or radians there are in a unit.
fn size(entities: &Entities, unit: &Entity, depth: usize) -> Option<f64> {
    match unit.kind.as_str() {
        "IFCSIUNIT" => {
            // A square millimetre is of a millimetre, and not a thousandth of a
            // square metre.
            let power = match unit.value(3) {
                Value::Word(name) if name == "SQUARE_METRE" => 2,
                Value::Word(name) if name == "CUBIC_METRE" => 3,
                _ => 1,
            };
            let prefix = match unit.value(2) {
                Value::Word(prefix) => match prefix.as_str() {
                    "KILO" => 1e3_f64,
                    "DECI" => 1e-1,
                    "CENTI" => 1e-2,
                    "MILLI" => 1e-3,
                    "MICRO" => 1e-6,
                    _ => 1.0,
                },
                _ => 1.0,
            };
            Some(prefix.powi(power))
        }
        "IFCCONVERSIONBASEDUNIT" if depth < 4 => {
            let measure = entities.get(&unit.value(3).reference()?)?;
            let of = entities.get(&measure.value(1).reference()?)?;
            Some(measure.value(0).number()? * size(entities, of, depth + 1)?)
        }
        _ => None,
    }
}

/// How a set of properties says that something stands.
fn status_in(entities: &Entities, set: u64) -> Option<PhaseStatus> {
    let set = entities.get(&set).filter(|s| s.kind == "IFCPROPERTYSET")?;
    let mut all = set.value(4).references().filter_map(|id| entities.get(&id));
    let status = all.find(|p| p.value(0).text() == Some("Status"))?;
    let value = match status.value(2) {
        Value::List(all) => all.first()?,
        one => one,
    };
    let word = value.text()?;
    let known = STATUSES.iter().find(|(_, w)| w.eq_ignore_ascii_case(word));
    known.map(|(status, _)| *status)
}

/// Whether the format's own set for columns says that one is load-bearing.
fn load_bearing_in(entities: &Entities, set: u64) -> Option<bool> {
    let set = entities.get(&set).filter(|s| s.kind == "IFCPROPERTYSET")?;
    if set.value(2).text() != Some("Pset_ColumnCommon") {
        return None;
    }
    let mut all = set.value(4).references().filter_map(|id| entities.get(&id));
    let found = all.find(|p| p.value(0).text() == Some("LoadBearing"))?;
    match found.value(2) {
        Value::Typed(_, inner) => match inner.first()? {
            Value::Word(word) if word == "T" => Some(true),
            Value::Word(word) if word == "F" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

struct Level {
    storey: u64,
    id: ElementId,
    elevation: f64,
}

/// A wall, for finding where openings are along it.
struct Wall {
    id: ElementId,
    line: Line2,
    level: ElementId,
    elevation: f64,
    /// The area of the openings in it so far, counted twice where they overlap.
    taken: f64,
}

/// A wall whose top may follow a roof.
struct UnderRoof {
    from: u64,
    /// It has openings.
    cut: bool,
    wall: ElementId,
    /// Its middle is where to look for a roof.
    line: Line2,
    width: f64,
    /// Elevations of its lowest and highest points.
    low: f64,
    high: f64,
    /// Its top certainly follows something.
    sloping: bool,
}

struct Import<'a> {
    entities: &'a Entities,
    shapes: Shapes<'a>,
    levels: Vec<Level>,
    /// The storey, or the thing, that something is in or part of.
    within: HashMap<u64, u64>,
    parts: BTreeMap<u64, Vec<u64>>,
    /// Openings in each thing, and what fills each opening.
    openings: BTreeMap<u64, Vec<u64>>,
    fillings: HashMap<u64, u64>,
    types: HashMap<u64, u64>,
    materials: HashMap<u64, u64>,
    walls: HashMap<u64, Wall>,
    under_roofs: Vec<UnderRoof>,
    made_types: HashMap<String, ElementId>,
    /// Names of families that are taken, in small letters.
    families: BTreeSet<String>,
    made_materials: HashMap<String, ElementId>,
    /// Where the origin of the project is in the file. It is the same one, unless
    /// that is a long way off.
    base: Frame,
    /// The same the other way round.
    from_base: Frame,
    units: Units,
    /// Sets of properties and quantities, and classes, by what they are of.
    data: BTreeMap<u64, Vec<u64>>,
    /// Those that are kept already, and how each is written, to find any the same.
    kept: HashMap<u64, Option<ElementId>>,
    alike: HashMap<String, ElementId>,
    kept_types: HashMap<u64, ElementId>,
    /// Identifiers that have been used, and how many were used again.
    ids: BTreeSet<String>,
    /// What keeps each identifier, if several things have it.
    owners: HashMap<&'a str, u64>,
    /// The version of the format that the file is in.
    schema: String,
    repeated: usize,
    /// Properties that cannot be kept, and sets by their kind.
    tally: Tally,
    /// Openings that are not rectangles, but are here.
    odd_openings: usize,
    /// What each room was made from.
    rooms: Vec<(u64, ElementId)>,
    /// Rooms with no shape to write.
    open_rooms: usize,
    lost_sets: BTreeMap<String, usize>,
    /// Why where the model is could not be kept, if so.
    unplaced: Option<String>,
    /// How things stand, where the file says.
    statuses: HashMap<u64, PhaseStatus>,
    load_bearing: HashMap<u64, bool>,
    /// The parameter that keeps the last on columns, once there is one.
    bearing_parameter: Option<ElementId>,
    simplified: usize,
    /// Shapes that are described in ways that cannot be kept, by the first.
    kept_shapes: HashMap<Vec<u64>, Option<ElementId>>,
    skipped: BTreeMap<String, usize>,
    /// What became a block that is usually more than that, by why and by kind.
    blocks: BTreeMap<String, BTreeMap<String, usize>>,
    /// Openings that would have left nothing of their wall.
    uncut: usize,
}

impl<'a> Import<'a> {
    fn new(entities: &'a Entities, shapes: Shapes<'a>) -> Self {
        let mut import = Self {
            entities,
            shapes,
            levels: vec![],
            within: HashMap::new(),
            parts: BTreeMap::new(),
            openings: BTreeMap::new(),
            fillings: HashMap::new(),
            types: HashMap::new(),
            materials: HashMap::new(),
            walls: HashMap::new(),
            under_roofs: vec![],
            made_types: HashMap::new(),
            families: BTreeSet::new(),
            made_materials: HashMap::new(),
            base: Frame::WORLD,
            from_base: Frame::WORLD,
            units: Units::new(entities, |unit| size(entities, unit, 0)),
            data: BTreeMap::new(),
            kept: HashMap::new(),
            alike: HashMap::new(),
            kept_types: HashMap::new(),
            ids: BTreeSet::new(),
            owners: owners(entities),
            schema: String::new(),
            repeated: 0,
            tally: Tally::new(entities),
            odd_openings: 0,
            rooms: vec![],
            open_rooms: 0,
            lost_sets: BTreeMap::new(),
            unplaced: None,
            statuses: HashMap::new(),
            load_bearing: HashMap::new(),
            bearing_parameter: None,
            simplified: 0,
            kept_shapes: HashMap::new(),
            skipped: BTreeMap::new(),
            blocks: BTreeMap::new(),
            uncut: 0,
        };
        let mut sorted: Vec<_> = entities.iter().collect();
        sorted.sort_by_key(|(id, _)| **id);
        for (_, e) in sorted {
            // Most relations have the one thing in one place and the many in the other.
            let (one, many) = match e.kind.as_str() {
                "IFCRELAGGREGATES" | "IFCRELNESTS" | "IFCRELVOIDSELEMENT"
                | "IFCRELFILLSELEMENT" => (e.value(4), e.value(5)),
                "IFCRELCONTAINEDINSPATIALSTRUCTURE"
                | "IFCRELDEFINESBYTYPE"
                | "IFCRELASSOCIATESMATERIAL"
                | "IFCRELASSOCIATESCLASSIFICATION"
                | "IFCRELDEFINESBYPROPERTIES" => (e.value(5), e.value(4)),
                _ => continue,
            };
            if e.kind == "IFCRELDEFINESBYPROPERTIES" {
                // One set, or several together.
                let several = match one {
                    Value::Typed(_, inner) => inner.first(),
                    _ => None,
                };
                let several = several.into_iter().flat_map(Value::references);
                for set in one.reference().into_iter().chain(several) {
                    let all = || many.references().chain(many.reference());
                    for id in all() {
                        import.data.entry(id).or_default().push(set);
                    }
                    if let Some(status) = status_in(entities, set) {
                        import.statuses.extend(all().map(|id| (id, status)));
                    }
                    if let Some(is) = load_bearing_in(entities, set) {
                        import.load_bearing.extend(all().map(|id| (id, is)));
                    }
                }
                continue;
            }
            let Some(one) = one.reference() else {
                continue;
            };
            for other in many.references().chain(many.reference()) {
                match e.kind.as_str() {
                    "IFCRELAGGREGATES" | "IFCRELNESTS" => {
                        import.within.insert(other, one);
                        import.parts.entry(one).or_default().push(other);
                    }
                    "IFCRELCONTAINEDINSPATIALSTRUCTURE" => {
                        import.within.insert(other, one);
                    }
                    "IFCRELVOIDSELEMENT" => import.openings.entry(one).or_default().push(other),
                    "IFCRELFILLSELEMENT" => {
                        import.fillings.insert(one, other);
                    }
                    "IFCRELDEFINESBYTYPE" => {
                        import.types.insert(other, one);
                    }
                    "IFCRELASSOCIATESCLASSIFICATION" => {
                        import.data.entry(other).or_default().push(one);
                    }
                    _ => {
                        import.materials.insert(other, one);
                    }
                }
            }
        }
        import
    }

    fn entity(&self, id: u64) -> &'a Entity {
        &self.entities[&id]
    }

    /// Everything of a kind, in the order it was written.
    fn all(&self, wanted: impl Fn(&str) -> bool) -> Vec<u64> {
        let found = self.entities.iter().filter(|(_, e)| wanted(&e.kind));
        let mut found: Vec<_> = found.map(|(id, _)| *id).collect();
        found.sort_unstable();
        found
    }

    fn notes(&self) -> Vec<String> {
        let mut notes = vec![];
        if self.simplified > 0 {
            notes.push(format!(
                "{} with cuts that cannot be shown here are drawn without them",
                count(self.simplified, "thing")
            ));
        }
        let list = |kinds: &BTreeMap<String, usize>| {
            let kinds: Vec<_> = kinds
                .iter()
                .map(|(kind, n)| format!("{n} {kind}"))
                .collect();
            kinds.join(", ")
        };
        for (why, kinds) in &self.blocks {
            notes.push(format!("only shapes, as {why}: {}", list(kinds)));
        }
        if self.uncut > 0 {
            notes.push(format!(
                "{} not cut, as nothing would be left of the wall",
                count(self.uncut, "opening")
            ));
        }
        if !self.skipped.is_empty() {
            notes.push(format!("left out: {}", list(&self.skipped)));
        }
        if self.odd_openings > 0 {
            notes.push(format!(
                "{} of another shape made rectangular",
                count(self.odd_openings, "opening")
            ));
        }
        if self.open_rooms > 0 {
            notes.push(format!(
                "left out when exported, as nothing here goes all round: {}",
                count(self.open_rooms, "room")
            ));
        }
        if self.repeated > 0 {
            notes.push(format!(
                "{} used more than once, so given new ones",
                count(self.repeated, "identifier")
            ));
        }
        if self.tally.lost > 0 {
            notes.push(format!(
                "{} not kept",
                count(self.tally.lost, "property value").replace("values", "values were")
            ));
        }
        if !self.lost_sets.is_empty() {
            notes.push(format!("data not kept: {}", list(&self.lost_sets)));
        }
        notes.extend(self.unplaced.clone());
        notes
    }

    fn kind(&self, id: u64) -> String {
        let kind = &self.entity(id).kind;
        kind.trim_start_matches("IFC").to_lowercase()
    }

    fn skip(&mut self, id: u64) {
        *self.skipped.entry(self.kind(id)).or_default() += 1;
    }

    /// Puts something in as its shape alone, as it cannot be more for the reason given.
    fn block(&mut self, t: &mut Transaction<'_>, id: u64, why: &str) {
        if self.component(t, id).is_err() {
            return self.skip(id);
        }
        self.count_block(id, why);
    }

    /// Draws lines round a wall that is only a block, as rooms go through those.
    // lean: round all that it covers, so too far out for one that leans.
    fn bound_rooms(&mut self, t: &mut Transaction<'_>, id: u64) {
        if !self.entities.values().any(|e| e.kind == "IFCSPACE") {
            return;
        }
        let parts = self.parts(id, 0);
        let outline = hull(parts.iter().flat_map(Part::points).collect());
        let Some((outline, [low, high])) = outline.zip(extent(&parts)) else {
            return;
        };
        let (own, _) = self.level(id, low);
        let above = |l: &&Level| l.elevation > low && l.elevation < high - 1.0 && l.id != own;
        let levels: Vec<_> = self.levels.iter().filter(above).map(|l| l.id).collect();
        for level in levels.into_iter().chain([own]) {
            for (a, b) in outline.iter().zip(outline.iter().cycle().skip(1)) {
                let _ = t.create_separator(level, Line2::new(*a, *b));
            }
        }
    }

    fn count_block(&mut self, id: u64, why: &str) {
        let kind = self.kind(id);
        let kinds = self.blocks.entry(why.into()).or_default();
        *kinds.entry(kind).or_default() += 1;
    }

    fn frame(&self, id: u64) -> Frame {
        let frame = self.shapes.placement(self.entity(id).value(5).reference());
        match self.base == Frame::WORLD {
            true => frame,
            false => self.from_base.then(&frame),
        }
    }

    /// What a thing is made of, or failing that what its parts are.
    fn parts(&self, id: u64, depth: usize) -> Vec<Part> {
        let own = self.shapes.parts(id, &self.frame(id));
        if !own.is_empty() || depth > 8 {
            return own;
        }
        let inner = self.parts.get(&id).into_iter().flatten();
        inner
            .filter(|p| self.entities.contains_key(p))
            .flat_map(|p| self.parts(*p, depth + 1))
            .collect()
    }

    /// The family and type that something says it is of.
    fn names(&self, id: u64) -> (Option<String>, String) {
        let text = |id: u64, i| {
            let text = self.entity(id).value(i).text()?.trim();
            (!text.is_empty()).then(|| text.to_string())
        };
        let kind = self
            .types
            .get(&id)
            .filter(|t| self.entities.contains_key(t));
        let name = kind
            .and_then(|t| text(*t, 2))
            .or_else(|| text(id, 4))
            .or_else(|| text(id, 2))
            .unwrap_or_else(|| UNNAMED.into());
        match name.split_once(':') {
            Some((family, name)) if !name.trim().is_empty() => (
                Some(family.trim().to_string()),
                // Some programs put a number on the end as well.
                name.split(':').next().unwrap_or(name).trim().to_string(),
            ),
            _ => (None, name),
        }
    }

    fn word(&self, id: u64, i: usize) -> &'a str {
        match self.entity(id).value(i) {
            Value::Word(word) => word,
            _ => "",
        }
    }

    // ---- The whole file ----

    /// Puts the origin of the project where the site is, or else something on it,
    /// if that is far from the origin of the file.
    fn find_base(&mut self) {
        let far = |f: &Frame| f.origin[0].hypot(f.origin[1]) > 1e6;
        let site = self.all(|k| k == "IFCSITE").first().map(|s| self.frame(*s));
        let base = match site.filter(|s| far(s) && s.is_upright()) {
            Some(site) => site,
            None => {
                let mut storeys = self.all(|k| k == "IFCBUILDINGSTOREY").into_iter();
                let storey = storeys.next().map(|s| self.frame(s));
                let first = || {
                    let mut all = self.all(|k| k.starts_with("IFCWALL") || k == "IFCSLAB");
                    let first = all.drain(..).next()?;
                    // Its placement may be nought, and its shape far away.
                    let mut parts = self.parts(first, 0).into_iter();
                    let point = parts.find_map(|p| p.points().first().copied())?;
                    Some(Frame {
                        origin: [point.x, point.y, 0.0],
                        ..Frame::WORLD
                    })
                };
                let Some(at) = storey.filter(far).or_else(|| first().filter(far)) else {
                    return;
                };
                let [x, y, _] = at.origin.map(f64::round);
                Frame {
                    origin: [x, y, 0.0],
                    ..Frame::WORLD
                }
            }
        };
        (self.base, self.from_base) = (base, invert(&base));
    }

    fn everything(&mut self, t: &mut Transaction<'_>) -> Result<(), Error> {
        self.find_base();
        self.project(t)?;
        self.storeys(t)?;
        self.grids(t);
        let products = self.all(|_| true);
        let products: Vec<_> = products
            .into_iter()
            .filter(|id| {
                let e = self.entity(*id);
                let is = |i, kind: &str| {
                    let to = e.value(i).reference().and_then(|r| self.entities.get(&r));
                    to.is_some_and(|e| e.kind == kind)
                };
                // Parts go with what they are part of.
                let part = self
                    .within
                    .get(id)
                    .is_some_and(|w| self.entities.get(w).is_some_and(|w| !is_spatial(&w.kind)));
                let shown = is(6, "IFCPRODUCTDEFINITIONSHAPE") || self.parts.contains_key(id);
                is(5, "IFCLOCALPLACEMENT") && shown && !part && !is_spatial(&e.kind)
            })
            .filter(|id| {
                !matches!(
                    self.entity(*id).kind.as_str(),
                    "IFCOPENINGELEMENT"
                        | "IFCOPENINGSTANDARDCASE"
                        | "IFCGRID"
                        | "IFCANNOTATION"
                        | "IFCVIRTUALELEMENT"
                )
            })
            .collect();
        for id in self.all(|kind| kind == "IFCANNOTATION") {
            self.skip(id);
        }
        let filling: BTreeSet<u64> = self.fillings.values().copied().collect();
        for id in products {
            if filling.contains(&id) {
                continue;
            }
            let done = match self.entity(id).kind.as_str() {
                "IFCWALL" | "IFCWALLSTANDARDCASE" | "IFCWALLELEMENTEDCASE" | "IFCCURTAINWALL" => {
                    self.wall(t, id)
                }
                "IFCSLAB" | "IFCSLABSTANDARDCASE" | "IFCSLABELEMENTEDCASE" => {
                    let kind = match self.word(id, 8) {
                        "ROOF" => Category::Roofs,
                        _ => Category::Floors,
                    };
                    self.slab(t, id, kind)
                }
                "IFCROOF" => self.slab(t, id, Category::Roofs),
                "IFCCOVERING" if self.word(id, 8) == "CEILING" => {
                    self.slab(t, id, Category::Ceilings)
                }
                "IFCCOVERING"
                    if self.word(id, 8) == "USERDEFINED"
                        && (self.entity(id).value(4).text())
                            .is_some_and(|t| t.to_lowercase().contains("soffit")) =>
                {
                    self.slab(t, id, Category::Soffits)
                }
                _ => {
                    if self.component(t, id).is_err() {
                        self.skip(id);
                    }
                    continue;
                }
            };
            if let Err(why) = done {
                let why = match why {
                    Error::InvalidValue(why) => why,
                    why => why.to_string(),
                };
                self.block(t, id, &why);
                if self.entity(id).kind.starts_with("IFCWALL") {
                    self.bound_rooms(t, id);
                }
            }
        }
        self.all_openings(t);
        Ok(())
    }

    fn project(&mut self, t: &mut Transaction<'_>) -> Result<(), Error> {
        let Some(project) = self.all(|k| k == "IFCPROJECT").first().copied() else {
            return Ok(());
        };
        let e = self.entity(project);
        let text = |i| e.value(i).text().unwrap_or_default().to_string();
        let info = ProjectInfo {
            name: if text(5).is_empty() { text(2) } else { text(5) },
            status: text(6),
            ..t.project()
        };
        t.set_project(info)?;
        let mut of = |kind: &str| {
            let first = self.all(|k| k == kind).first().copied();
            first.map_or(Received::default(), |id| self.received(t, id, None))
        };
        let (project, site, building) = (of("IFCPROJECT"), of("IFCSITE"), of("IFCBUILDING"));
        let [x, y, z] = self.base.origin;
        let origin = Origin {
            x,
            y,
            z,
            turn: self.base.angle().to_degrees(),
        };
        let mut units = vec![];
        for (id, unit) in other_units(self.entities, &self.units, &mut self.tally) {
            match unit {
                Some(unit) => units.push(unit),
                None => *self.lost_sets.entry(self.kind(id)).or_default() += 1,
            }
        }
        t.set_received_project(ReceivedProject {
            lost: vec![],
            schema: String::new(),
            project,
            site,
            building,
            units,
            origin: (self.base != Frame::WORLD).then_some(origin),
        })
    }

    // ---- What comes with things ----

    /// An identifier, if it is valid and nothing else has it yet.
    fn global_id(&mut self, id: u64) -> Option<String> {
        let found = self.entity(id).value(0).text();
        // Without a valid one there is nothing to know it by, so it gets one of ours.
        let found = found.filter(|found| is_global_id(found))?;
        if self.owners.get(found) == Some(&id) && self.ids.insert(found.into()) {
            return Some(found.into());
        }
        self.repeated += 1;
        None
    }

    /// Keeps a set of properties or quantities, or a class, unless it is kept already.
    fn keep(&mut self, t: &mut Transaction<'_>, id: u64) -> Option<ElementId> {
        if let Some(kept) = self.kept.get(&id) {
            return *kept;
        }
        let kind = self.entities.get(&id)?.kind.as_str();
        let is_set = matches!(kind, "IFCPROPERTYSET" | "IFCELEMENTQUANTITY");
        // It is written again from what it says.
        let is_own = is_set && self.entity(id).value(2).text() == Some(OWN_SET);
        let item = match is_own || !(is_set || kind.starts_with("IFCCLASSIFICATION")) {
            true => None,
            false => whole(self.entities, id, &self.units, &mut self.tally),
        };
        if item.is_none() && !is_own {
            *self.lost_sets.entry(self.kind(id)).or_default() += 1;
        }
        // Some programs repeat the same one for every element.
        let kept = item.map(|item| {
            let key = format!("{item:?}");
            let alike = self.alike.get(&key).copied();
            alike.unwrap_or_else(|| {
                let kept = t.keep_received(Kept::Data(item));
                self.alike.insert(key, kept);
                kept
            })
        });
        self.kept.insert(id, kept);
        kept
    }

    fn keep_all(&mut self, t: &mut Transaction<'_>, ids: Vec<u64>) -> Vec<ElementId> {
        let mut all = vec![];
        for id in ids {
            if let Some(kept) = self.keep(t, id).filter(|k| !all.contains(k)) {
                all.push(kept);
            }
        }
        all
    }

    /// What something came with. `made` is the type that it was given here.
    fn received(&mut self, t: &mut Transaction<'_>, id: u64, made: Option<ElementId>) -> Received {
        let sets = self.data.get(&id).cloned().unwrap_or_default();
        let text = |i| self.entity(id).value(i).text().map(str::to_string);
        let (name, description, object_type) = (text(2), text(3), text(4));
        let kind = self.types.get(&id).copied();
        let kind = kind.filter(|k| self.entities.contains_key(k));
        let kind = made.and_then(|made| Some([self.received_type(t, kind?), made]));
        Received {
            global_id: self.global_id(id),
            name,
            description,
            object_type,
            kind,
            made: made.filter(|_| kind.is_none()),
            data: self.keep_all(t, sets),
            material: self.received_material(t, id),
            ..Received::default()
        }
    }

    fn descriptions(&self) -> Descriptions<'a> {
        Descriptions {
            entities: self.entities,
            scale: self.shapes.scale,
            turn: self.shapes.turn,
        }
    }

    fn received_material(&mut self, t: &mut Transaction<'_>, of: u64) -> Option<ElementId> {
        let id = *self.materials.get(&of)?;
        self.entities.get(&id)?;
        if let Some(kept) = self.kept.get(&id) {
            return *kept;
        }
        let item = self.descriptions().whole(id, &mut self.tally);
        if item.is_none() {
            *self.lost_sets.entry(self.kind(id)).or_default() += 1;
        }
        let kept = item.map(|item| t.keep_received(Kept::Data(item)));
        self.kept.insert(id, kept);
        kept
    }

    /// How the shape of something was described, if that says more than a mesh
    /// can. `local` takes what is in the file to the family made from it.
    fn received_shape(
        &mut self,
        t: &mut Transaction<'_>,
        id: u64,
        kind: ElementId,
        local: &Frame,
    ) -> Option<Box<ReceivedShape>> {
        let of_parts = self.shapes.sources(id).is_none_or(|s| s.is_empty());
        let things = match of_parts {
            true => self.parts.get(&id).cloned().unwrap_or_default(),
            false => vec![id],
        };
        let mut sources = vec![];
        for thing in things {
            self.entities.get(&thing)?;
            let frame = local.then(&self.frame(thing));
            let own = self.shapes.sources(thing)?;
            // Parts of parts are only kept as they look.
            if own.is_empty() {
                return None;
            }
            sources.extend(own.into_iter().map(|(items, f)| (items, frame.then(&f))));
        }
        let mut items = sources.iter().flat_map(|(items, _)| items);
        if items.all(|i| self.entities.get(i).is_none_or(|e| is_faceted(&e.kind))) {
            return None;
        }
        let parts = self.described(t, sources)?;
        let built = t.prisms(kind, None, 0.0).ok()?;
        Some(Box::new(ReceivedShape {
            parts,
            kind,
            measured: measure_parts(&built),
            colors: colors(&built),
        }))
    }

    /// Keeps the descriptions of items, each with where it goes.
    fn described(
        &mut self,
        t: &mut Transaction<'_>,
        sources: Vec<(Vec<u64>, Frame)>,
    ) -> Option<Vec<(ElementId, [f64; 12])>> {
        let mut parts = vec![];
        for (items, frame) in sources {
            // Only what is the same size all ways round can be put back.
            let [x, y, z] = frame.axes.map(|a| a[0].hypot(a[1]).hypot(a[2]));
            if (x - y).abs() > 1e-6 * x || (x - z).abs() > 1e-6 * x {
                return None;
            }
            let kept = match self.kept_shapes.get(&items) {
                Some(kept) => *kept,
                None => {
                    let read = self.descriptions();
                    let all = items.iter().map(|i| {
                        let color = self.shapes.color_of(*i);
                        Some((read.whole(*i, &mut self.tally)?, color))
                    });
                    let all = all.collect::<Option<Vec<_>>>();
                    let kept = all.map(|all| t.keep_received(Kept::Shape(all)));
                    self.kept_shapes.insert(items, kept);
                    kept
                }
            };
            let [x, y, z] = frame.axes;
            let all = [x, y, z, frame.origin].concat();
            parts.push((kept?, all.try_into().ok()?));
        }
        Some(parts)
    }

    /// Keeps the shapes of rooms, as what goes round them here may not be the same.
    /// Counts those that would have none to go back with.
    fn keep_rooms(&mut self, t: &mut Transaction<'_>, model: &BuildingModel) -> Result<(), Error> {
        for (id, made) in std::mem::take(&mut self.rooms) {
            let Some(room) = model.rooms().get(&made) else {
                continue;
            };
            let level = room.level;
            let elevation = t.elevation(level)?;
            let down = Frame {
                origin: [0.0, 0.0, -elevation],
                ..Frame::WORLD
            };
            let place = down.then(&self.frame(id));
            let sources = self.shapes.sources(id).unwrap_or_default();
            let sources = sources
                .into_iter()
                .map(|(items, f)| (items, place.then(&f)));
            let parts = self.described(t, sources.collect());
            let Some(parts) = parts.filter(|p| !p.is_empty()) else {
                self.open_rooms += usize::from(room.enclosure().is_none());
                continue;
            };
            let shape = ReceivedShape {
                parts,
                kind: level,
                measured: measure_room(room, elevation),
                colors: vec![],
            };
            let received = Received {
                shape: Some(Box::new(shape)),
                ..t.received(made).cloned().unwrap_or_default()
            };
            t.set_received(made, received)?;
        }
        Ok(())
    }

    fn received_type(&mut self, t: &mut Transaction<'_>, id: u64) -> ElementId {
        if let Some(kept) = self.kept_types.get(&id) {
            return *kept;
        }
        let entity = self.entity(id);
        let text = |i| entity.value(i).text().map(str::to_string);
        let mut sets: Vec<_> = entity.value(5).references().collect();
        sets.extend(self.data.get(&id).into_iter().flatten());
        let kind = Kept::Type(ReceivedType {
            global_id: self.global_id(id),
            kind: entity.kind.clone(),
            name: text(2),
            description: text(3),
            tag: text(7),
            element_type: text(8),
            predefined: match entity.value(9) {
                // Other versions had other words.
                Value::Word(word) if self.schema.starts_with("IFC4") => {
                    Some(word.clone()).filter(|w| Item::Word(w.clone()).is_sound(0))
                }
                _ => None,
            },
            data: self.keep_all(t, sets),
            material: self.received_material(t, id),
        });
        let kept = t.keep_received(kind);
        self.kept_types.insert(id, kept);
        kept
    }

    /// Keeps what an element came with, and the hole that it is in.
    fn receive(
        &mut self,
        t: &mut Transaction<'_>,
        from: Option<u64>,
        hole: Option<u64>,
        to: ElementId,
    ) {
        let made = t.type_of(to).ok();
        let own = from.map(|id| self.received(t, id, made));
        let opening = hole.map(|id| Box::new(self.received(t, id, None)));
        let _ = t.set_received(
            to,
            Received {
                opening,
                ..own.unwrap_or_default()
            },
        );
    }

    /// Says how large everything was, once it is all there.
    fn keep_measures(&mut self, t: &mut Transaction<'_>) -> Result<(), Error> {
        let model = BuildingModel::new(t);
        self.keep_rooms(t, &model)?;
        for (id, measured) in measure(&model) {
            if let Some(received) = t.received(id) {
                let measured = Some(measured);
                let received = Received {
                    measured,
                    ..received.clone()
                };
                t.set_received(id, received)?;
            }
        }
        let lost = self.notes();
        if let Some(whole) = t.project().received {
            t.set_received_project(ReceivedProject {
                schema: self.schema.clone(),
                lost,
                ..*whole
            })?;
        }
        Ok(())
    }

    fn storeys(&mut self, t: &mut Transaction<'_>) -> Result<(), Error> {
        let mut storeys: Vec<_> = self
            .all(|k| k == "IFCBUILDINGSTOREY")
            .into_iter()
            .map(|id| {
                let e = self.entity(id);
                let height = match e.value(5).reference() {
                    Some(_) => self.frame(id).origin[2],
                    None => e.value(9).number().unwrap_or(0.0) * self.shapes.scale,
                };
                (height, id)
            })
            .collect();
        storeys.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut names = BTreeSet::new();
        for (elevation, storey) in storeys {
            let name = self.entity(storey).value(2).text().unwrap_or("").trim();
            let name = if name.is_empty() { "Level" } else { name };
            let name = unique(name, |n| names.insert(n.to_string()));
            let id = t.create_level(Some(&name), elevation)?;
            let received = self.received(t, storey, None);
            t.set_received(id, received)?;
            self.levels.push(Level {
                storey,
                id,
                elevation,
            });
        }
        if self.levels.is_empty() {
            let id = t.create_level(None, 0.0)?;
            self.levels.push(Level {
                storey: 0,
                id,
                elevation: 0.0,
            });
        }
        Ok(())
    }

    fn grids(&mut self, t: &mut Transaction<'_>) {
        let mut names = BTreeSet::new();
        let mut drawn: Vec<(String, Vec<Line2>)> = vec![];
        for grid in self.all(|k| k == "IFCGRID") {
            let frame = self.frame(grid);
            let e = self.entity(grid);
            // Lines have no identifiers, so each has that of its grid.
            let received = self.received(t, grid, None);
            let axes = [7, 8, 9].into_iter().flat_map(|i| e.value(i).references());
            for axis in axes.collect::<Vec<_>>() {
                let Some(axis) = self.entities.get(&axis) else {
                    continue;
                };
                let curve = axis.value(1).reference();
                let parts = curve.map(|c| self.shapes.plan_lines(c, &frame));
                let parts = parts.unwrap_or_default();
                let name = axis.value(0).text().unwrap_or("").trim();
                let name = if name.is_empty() { "Grid" } else { name };
                // Some programs write a whole grid more than once.
                let same = |a: &Line2, b: &Line2| {
                    let near = |d: f64| {
                        let (a, b) = (a.at(a.length() * d), b.at(b.length() * d));
                        (a.x - b.x).hypot(a.y - b.y) < 1.0
                    };
                    [0.0, 0.5, 1.0].into_iter().all(near)
                };
                let again = drawn.iter().any(|(n, lines)| {
                    let mut pairs = lines.iter().zip(&parts);
                    n == name && lines.len() == parts.len() && pairs.all(|(a, b)| same(a, b))
                });
                if again {
                    continue;
                }
                let own = unique(name, |n| names.insert(n.to_string()));
                if let Ok(made) = t.create_jointed_grid(Some(&own), &parts) {
                    let _ = t.set_received(made, received.clone());
                    drawn.push((name.into(), parts));
                }
            }
        }
    }

    /// The level something is on: its storey, or else the one below it.
    fn level(&self, id: u64, low: f64) -> (ElementId, f64) {
        let mut at = Some(&id);
        for _ in 0..16 {
            let Some(here) = at else { break };
            if let Some(level) = self.levels.iter().find(|l| l.storey == *here) {
                return (level.id, level.elevation);
            }
            at = self.within.get(here);
        }
        let mut below = self.levels.iter().rev();
        let level = below.find(|l| l.elevation <= low + 1.0);
        let level = level.unwrap_or(&self.levels[0]);
        (level.id, level.elevation)
    }

    // ---- Walls ----

    fn wall(&mut self, t: &mut Transaction<'_>, id: u64) -> Result<(), Error> {
        let nothing = || Error::InvalidValue("it has no shape".into());
        let parts = self.parts(id, 0);
        let points: Vec<_> = parts.iter().flat_map(Part::points).collect();
        let [low, high] = extent(&parts).ok_or_else(nothing)?;
        let axis = self.shapes.axis(id, &self.frame(id));
        let axis = match axis {
            Some(axis) => axis,
            None => longest(&hull(points.clone()).ok_or_else(nothing)?),
        };
        // Its faces are as far as it goes to either side.
        let across = points.iter().map(|p| axis.left_of(*p));
        let right = across.clone().fold(f64::MAX, f64::min);
        let left = across.fold(f64::MIN, f64::max);
        let width = left - right;
        if width < 1.0 || width > axis.length().max(1500.0) * 2.0 {
            return Err(nothing());
        }
        let aside = (left + right) / 2.0;
        // Any less is only from rounding.
        let mut line = match aside.abs() > 0.05 {
            true => axis.offset_left(aside),
            false => axis,
        };
        if !line.is_arc() {
            // The line may stop short of, or go past, what is really there.
            let along = points.iter().map(|p| line.distance_along(*p));
            let near = along.clone().fold(f64::MAX, f64::min);
            let far = along.fold(f64::MIN, f64::max);
            let off = |a: f64, b: f64| (a - b).abs() > width;
            if off(near, 0.0) || off(far, line.length()) {
                let (dx, dy) = line.direction_at(0.0);
                let at = |d: f64| Point2::new(line.start.x + dx * d, line.start.y + dy * d);
                line = Line2::new(at(near), at(far));
            }
        }
        let is_curtain = self.entity(id).kind == "IFCCURTAINWALL";
        let wall_type = self.wall_type(t, id, width, is_curtain)?;
        let (level, elevation) = self.level(id, low);
        let (mut on_top, mut sloping) = (0.0, false);
        for part in &parts {
            let (level, slopes) = match &part.shape {
                Shape::Mesh(mesh) => mesh.top(high),
                Shape::Upright {
                    outline, high: top, ..
                } if high - top < 1.0 => (area(outline).abs(), false),
                Shape::Upright { .. } => (0.0, false),
            };
            on_top += level;
            sloping |= slopes || part.clipped;
        }
        let sloping = sloping && !is_curtain;
        // Walls here have no steps in their top or holes that are only in their faces.
        let meshed = parts.iter().any(|p| matches!(p.shape, Shape::Mesh(_)));
        let footprint = line.length() * width;
        let volume: f64 = parts.iter().map(Part::volume).sum();
        let holed = !self.openings.contains_key(&id) && volume < footprint * (high - low) * 0.98;
        if meshed && !sloping && !is_curtain && (holed || on_top < footprint * 0.95) {
            // No block can be cut by an opening, so one with any stays a wall.
            if !self.openings.contains_key(&id) {
                return Err(Error::InvalidValue("no wall here has that shape".into()));
            }
            self.simplified += 1;
        }
        let top = self
            .levels
            .iter()
            .find(|l| (l.elevation - high).abs() < 1.0 && l.elevation > elevation && l.id != level)
            .map(|l| l.id);
        let extent = match top {
            Some(top) => WallExtent::UpToLevel(top),
            None => WallExtent::Up(high - low),
        };
        let wall = t.create_wall(&WallPlacement {
            base_offset: low - elevation,
            ..WallPlacement::new(wall_type, level, line, extent)
        })?;
        let wall = kept(t, wall)?;
        self.mark(t, id, wall);
        self.receive(t, Some(id), None, wall);
        self.walls.insert(
            id,
            Wall {
                id: wall,
                line,
                level,
                elevation,
                taken: 0.0,
            },
        );
        if sloping || (top.is_none() && !is_curtain) {
            self.under_roofs.push(UnderRoof {
                from: id,
                cut: self.openings.contains_key(&id),
                wall,
                line,
                width,
                low,
                high,
                sloping,
            });
        }
        Ok(())
    }

    fn wall_type(
        &mut self,
        t: &mut Transaction<'_>,
        id: u64,
        width: f64,
        is_curtain: bool,
    ) -> Result<ElementId, Error> {
        let (_, name) = self.names(id);
        let key = format!("wall {is_curtain} {name} {width:.0}");
        if let Some(made) = self.made_types.get(&key) {
            return Ok(*made);
        }
        let structure = match self.structure(t, id, width) {
            Some(structure) if !is_curtain => structure,
            _ => WallStructure::single(round(width))?,
        };
        let made = self.new_type(t, t.default_wall_type(), &name, structure)?;
        if is_curtain {
            let grid = CurtainGrid {
                width: 1500.0,
                height: 1500.0,
                mullion: 50.0,
            };
            t.set_curtain_grid(made, Some(grid))?;
        }
        self.made_types.insert(key, made);
        Ok(made)
    }

    /// Copies a type, with a name nothing else in its family has. If there is
    /// already one just like it, that will do.
    fn new_type(
        &self,
        t: &mut Transaction<'_>,
        from: ElementId,
        name: &str,
        structure: WallStructure,
    ) -> Result<ElementId, Error> {
        let family = t.family_of(from)?;
        let same = |k: &ElementId| {
            t.name(*k) == Ok(name)
                && t.curtain_grid(*k).is_none()
                && t.structure(*k) == Ok(&structure)
        };
        if let Some(same) = t.types_of(family).into_iter().find(same) {
            return Ok(same);
        }
        let width = structure.width();
        let taken: BTreeSet<String> = t
            .types_of(family)
            .into_iter()
            .filter_map(|k| t.name(k).ok().map(str::to_lowercase))
            .collect();
        let free = |n: &str| !taken.contains(&n.to_lowercase());
        let name = match free(name) {
            true => name.to_string(),
            false => unique(&format!("{name} - {width:.0}mm"), free),
        };
        let made = t.duplicate_type(from, &name)?;
        t.set_structure(made, structure)?;
        Ok(made)
    }

    /// The layers of a wall from its left side to its right, if they are known
    /// and add up to its width.
    fn structure(&mut self, t: &mut Transaction<'_>, id: u64, width: f64) -> Option<WallStructure> {
        let own = self.materials.get(&id);
        let material = own.or_else(|| self.materials.get(self.types.get(&id)?))?;
        let mut set = self.entities.get(material)?;
        let mut reversed = false;
        if set.kind == "IFCMATERIALLAYERSETUSAGE" {
            reversed = *set.value(2) == Value::Word("POSITIVE".into());
            set = self.entities.get(&set.value(0).reference()?)?;
        }
        if set.kind != "IFCMATERIALLAYERSET" {
            // One material all the way through.
            let mut only = set;
            // One can be made of itself.
            let mut depth = 0;
            while only.kind != "IFCMATERIAL" {
                depth += 1;
                if depth > 8 {
                    return None;
                }
                let mut parts = match only.kind.as_str() {
                    "IFCMATERIALLIST" => only.value(0).references(),
                    "IFCMATERIALCONSTITUENTSET" => only.value(2).references(),
                    _ => return None,
                };
                let part = self
                    .entities
                    .get(&parts.next().filter(|_| parts.next().is_none())?)?;
                only = match part.kind.as_str() {
                    "IFCMATERIALCONSTITUENT" => self.entities.get(&part.value(2).reference()?)?,
                    "IFCMATERIAL" => part,
                    _ => return None,
                };
            }
            let name = only.value(0).text().map(str::trim);
            let name = name.filter(|n| !n.is_empty() && *n != UNSPECIFIED)?;
            let layer = Layer {
                material: self.material(t, name),
                ..Layer::new(LayerFunction::Structure, width)
            };
            return WallStructure::new(vec![], vec![layer], vec![]).ok();
        }
        let mut layers = vec![];
        for layer in set.value(0).references() {
            let layer = self.entities.get(&layer)?;
            let thickness = round(layer.value(1).number()? * self.shapes.scale);
            if thickness <= 0.0 {
                continue;
            }
            let name = layer.value(0).reference().and_then(|m| {
                let name = self.entities.get(&m)?.value(0).text()?.trim();
                (!name.is_empty() && name != UNSPECIFIED).then(|| name.to_string())
            });
            let material = name.and_then(|n| self.material(t, &n));
            layers.push((thickness, material));
        }
        if reversed {
            layers.reverse();
        }
        let total: f64 = layers.iter().map(|l| l.0).sum();
        if (total - width).abs() > 1.0 {
            return None;
        }
        // The thickest is most likely what holds it up.
        let thickest = layers.iter().map(|l| l.0).fold(0.0, f64::max);
        let core = layers.iter().position(|l| l.0 == thickest)?;
        let layer = |range: std::ops::Range<usize>, function| {
            let layers = layers[range].iter();
            layers
                .map(|(thickness, material)| Layer {
                    material: *material,
                    ..Layer::new(function, *thickness)
                })
                .collect::<Vec<_>>()
        };
        WallStructure::new(
            layer(0..core, LayerFunction::Finish),
            layer(core..core + 1, LayerFunction::Structure),
            layer(core + 1..layers.len(), LayerFunction::Finish),
        )
        .ok()
    }

    fn material(&mut self, t: &mut Transaction<'_>, name: &str) -> Option<ElementId> {
        let key = name.to_lowercase();
        if let Some(made) = self.made_materials.get(&key) {
            return Some(*made);
        }
        let made = t.add_material(name).ok()?;
        self.made_materials.insert(key, made);
        Some(made)
    }

    /// Lets walls with sloping tops follow the roofs above them.
    /// Each is a step of its own, so that a wall that would be left with no
    /// height, or a door above its top, stays as it was measured.
    fn attach(&mut self, doc: &mut Document, model: &BuildingModel, walls: &[UnderRoof]) {
        for wall in walls {
            let middle = wall.line.at(wall.line.length() / 2.0);
            let over = model.slabs().iter().find(|(_, s)| {
                let is_roof = s.category == Category::Roofs && !s.faces.is_empty();
                // One that slopes across it is higher at its middle than at its sides.
                let meets = |z: f64| match wall.sloping {
                    true => z < wall.high + wall.width,
                    false => (z - wall.high).abs() < 5.0,
                };
                is_roof && s.underside(middle).is_some_and(meets)
            });
            // One that started above the roof would have no wall around it.
            let holes = model.walls().get(&wall.wall);
            let mut holes = holes.into_iter().flat_map(|w| w.openings());
            let over = over.filter(|(_, roof)| {
                holes.all(|o| {
                    let mut along = [o.from, (o.from + o.to) / 2.0, o.to].into_iter();
                    let under = |a| roof.underside(wall.line.at(a));
                    along.any(|a| under(a).is_none_or(|z| z > o.bottom + 1.0))
                })
            });
            let attached = over.is_some_and(|(roof, _)| {
                let done = doc.transact("Import IFC", |t| t.attach_top(wall.wall, Some(*roof)));
                done.is_ok()
            });
            if !attached {
                // It keeps its slope as a block, but no block can be cut by an opening.
                let as_block = wall.sloping && !wall.cut;
                let done = as_block
                    && doc
                        .transact("Import IFC", |t| {
                            t.delete(wall.wall)?;
                            let own = self.entity(wall.from).value(0).text();
                            own.map(|own| self.ids.remove(own));
                            self.component(t, wall.from)?;
                            self.bound_rooms(t, wall.from);
                            Ok(())
                        })
                        .is_ok();
                if done {
                    self.count_block(wall.from, "no roof here fits their top");
                }
                self.simplified += usize::from(wall.sloping && !done);
                continue;
            }
            // By itself it would most likely go up to the storey.
            let storey =
                self.levels.iter().rev().find(|l| {
                    l.elevation < wall.high && l.elevation > (wall.low + wall.high) / 2.0
                });
            if let Some(level) = storey {
                let top = TopConstraint::Level {
                    level: level.id,
                    offset: 0.0,
                };
                // It is as tall as it was measured to be if this is refused.
                let _ = doc.transact("Import IFC", |t| t.set_wall_top(wall.wall, top));
            }
        }
    }

    // ---- Openings ----

    fn all_openings(&mut self, t: &mut Transaction<'_>) {
        for (host, openings) in std::mem::take(&mut self.openings) {
            let known = openings.into_iter();
            let mut openings: Vec<_> = known.filter(|o| self.entities.contains_key(o)).collect();
            // Doors and windows first, as only a cut with nothing in it can be left out.
            openings.sort_by_key(|o| !self.fillings.contains_key(o));
            for id in openings {
                let filling = self.fillings.get(&id).copied();
                let filling = filling.filter(|f| self.entities.contains_key(f));
                let done = self.walls.contains_key(&host) && self.opening(t, host, id, filling);
                // A door that is not in a wall can still stand where it is.
                if let Some(filling) = filling.filter(|_| !done) {
                    self.block(t, filling, "it does not fit in a wall");
                }
            }
        }
    }

    fn opening(
        &mut self,
        t: &mut Transaction<'_>,
        host: u64,
        id: u64,
        filling: Option<u64>,
    ) -> bool {
        let key = host;
        let wall = &self.walls[&host];
        let (line, level, elevation, host) = (wall.line, wall.level, wall.elevation, wall.id);
        let parts = self.parts(id, 0);
        let Some([low, high]) = extent(&parts) else {
            return false;
        };
        let points = || parts.iter().flat_map(Part::points);
        let along = points().map(|p| line.distance_along(p));
        let from = along.clone().fold(f64::MAX, f64::min);
        let to = along.fold(f64::MIN, f64::max);
        let across = points().map(|p| line.left_of(p));
        let deep = across.clone().fold(f64::MIN, f64::max) - across.fold(f64::MAX, f64::min);
        let volume: f64 = parts.iter().map(Part::volume).sum();
        // Every opening here is a rectangle.
        let is_odd = !line.is_arc() && volume < (to - from) * (high - low) * deep * 0.98;
        let Some(filling) = filling else {
            let done = self.cut(t, key, id, [from, to], [low, high]);
            self.odd_openings += usize::from(done && is_odd);
            return done;
        };
        let (middle, sill) = ((from + to) / 2.0, low - elevation);
        let size = [round(to - from), round(high - low)];
        let Some(type_id) = self.opening_type(t, filling, size) else {
            return false;
        };
        // It opens towards its own y, and with its back to us its x starts at
        // the left.
        let (dx, dy) = line.direction_at(middle);
        let y = self.frame(filling).axes[1];
        let opens_out = y[1] * dx - y[0] * dy >= 0.0;
        let operation = self.operation(filling);
        let left = !operation.ends_with("RIGHT");
        // Only these have one side that differs from the other.
        let handed = !left || operation.ends_with("LEFT");
        let placed = t.place_opening(&OpeningPlacement {
            type_id,
            host,
            level,
            along: middle,
            sill,
            opens_out,
            hinge_far: handed && opens_out != left,
        });
        let placed = placed.and_then(|placed| kept(t, placed));
        if let Ok(placed) = placed {
            self.mark(t, filling, placed);
            self.receive(t, Some(filling), Some(id), placed);
            self.take(key, size);
            self.odd_openings += usize::from(is_odd);
        }
        placed.is_ok()
    }

    /// Counts an opening towards what has been taken out of its wall.
    fn take(&mut self, host: u64, [width, height]: [f64; 2]) -> f64 {
        let wall = self.walls.get_mut(&host).expect("it has an opening");
        wall.taken += width * height;
        wall.taken
    }

    /// Cuts an opening with nothing in it, as far as there is wall to cut.
    fn cut(
        &mut self,
        t: &mut Transaction<'_>,
        key: u64,
        id: u64,
        [from, to]: [f64; 2],
        [low, high]: [f64; 2],
    ) -> bool {
        let (host, level) = (self.walls[&key].id, self.walls[&key].level);
        let Ok(wall) = t.wall_geometry(host) else {
            return false;
        };
        let (length, base, top) = (wall.length(), wall.base_elevation, wall.top_elevation);
        let (from, to) = (from.max(0.0), to.min(length));
        // Other programs keep openings that no longer reach their wall.
        if to - from < 1.0 || high.min(top) - low.max(base) < 1.0 {
            return true;
        }
        // Shapes cut to follow a roof can be far larger than what they take off.
        if to - from > length - 1.0 && low < base + 1.0 && high > top - 1.0 {
            self.uncut += 1;
            return false;
        }
        let (middle, width) = ((from + to) / 2.0, round(to - from));
        // Rounding must not take it past the end of the wall.
        let width = width.min(2.0 * middle.min(length - middle));
        let sill = low - t.elevation(level).unwrap_or_default();
        let made = t.create_wall_opening(host, level, middle, sill, [width, round(high - low)]);
        let Ok(made) = made.and_then(|made| kept(t, made)) else {
            return false;
        };
        // Several can take away the whole wall between them. Its shape is slow to work out,
        // so only once they are large enough: joins can leave less wall than its full length.
        let taken = self.take(key, [width, high.min(top) - low.max(base)]);
        let height = top - base;
        let emptied = taken > length * height / 2.0
            && t.wall_shape(host)
                .is_ok_and(|w| w.area() < length.max(height));
        if emptied && t.delete(made).is_ok() {
            self.uncut += 1;
            return false;
        }
        self.receive(t, None, Some(id), made);
        true
    }

    /// How a door works or a window is divided, from itself or its type.
    fn operation(&self, id: u64) -> &'a str {
        let kind = self.types.get(&id).and_then(|t| self.entities.get(t));
        let words = [self.entity(id)].into_iter().chain(kind);
        let words = words.flat_map(|e| &e.values).filter_map(|v| match v {
            Value::Word(w) => Some(w.as_str()),
            _ => None,
        });
        let mut words = words.filter(|w| {
            [
                "SWING",
                "SLIDING",
                "PANEL",
                "FOLDING",
                "REVOLVING",
                "ROLLING",
            ]
            .iter()
            .any(|part| w.contains(part))
        });
        words.next().unwrap_or("")
    }

    fn opening_type(
        &mut self,
        t: &mut Transaction<'_>,
        id: u64,
        [width, height]: [f64; 2],
    ) -> Option<ElementId> {
        let operation = self.operation(id);
        let (family, name) = self.names(id);
        let hint = format!("{} {name}", family.as_deref().unwrap_or("")).to_lowercase();
        let says = |word: &str| hint.contains(word);
        let design = if self.entity(id).kind.starts_with("IFCWINDOW") {
            match () {
                () if says("double casement") => Design::DoubleCasementWindow,
                () if says("top hung") || says("awning") => Design::TopHungWindow,
                () if says("sash") || says("hung") || operation == "DOUBLE_PANEL_HORIZONTAL" => {
                    Design::SashWindow
                }
                () if says("slid") || operation == "DOUBLE_PANEL_VERTICAL" => Design::SlidingWindow,
                () if says("casement") => Design::CasementWindow,
                () => Design::FixedWindow,
            }
        } else {
            match () {
                () if says("pocket") => Design::PocketDoor,
                () if operation.contains("FOLDING") || says("bifold") || says("folding") => {
                    Design::FoldingDoor
                }
                () if operation.contains("ROLLING") || says("garage") => Design::GarageDoor,
                () if operation.contains("SLIDING") => Design::SlidingDoor,
                () if operation.contains("DOUBLE") && says("glazed") => Design::GlazedDoubleDoor,
                () if operation.contains("SWING") && says("glazed") => Design::GlazedDoor,
                () if operation.contains("DOUBLE") => Design::DoubleDoor,
                () if operation.contains("SWING") => Design::SingleDoor,
                () if says("doorway") => Design::Doorway,
                () if says("slid") => Design::SlidingDoor,
                () if says("double") => Design::DoubleDoor,
                () => Design::SingleDoor,
            }
        };
        let key = format!("{design:?} {width:.0} {height:.0}");
        if let Some(made) = self.made_types.get(&key) {
            return Some(*made);
        }
        let of_design = format!("{design:?}");
        let family = match self.made_types.get(&of_design) {
            Some(family) => *family,
            None => {
                let made = t
                    .load_design(&self.free_family(t, design.name()), design)
                    .ok()?;
                self.made_types.insert(of_design, made);
                made
            }
        };
        let made = t
            .create_type(family, &format!("{width:.0} x {height:.0}mm"))
            .ok()?;
        for (parameter, value) in [(BuiltIn::Width, width), (BuiltIn::Height, height)] {
            t.set_parameter(made, parameter, Setting::Length(value))
                .ok()?;
        }
        self.made_types.insert(key, made);
        Some(made)
    }

    // ---- Slabs ----

    fn slab(&mut self, t: &mut Transaction<'_>, id: u64, category: Category) -> Result<(), Error> {
        let parts = self.parts(id, 0);
        let nothing = Error::InvalidValue("it has no shape".into());
        let [low, _] = extent(&parts).ok_or(nothing)?;
        let (level, elevation) = self.level(id, low);
        let holes = self.holes(id);
        let mut made = vec![];
        for part in &parts {
            let result = match &part.shape {
                Shape::Upright {
                    outline,
                    holes: own,
                    low,
                    high,
                } => {
                    let cut = holes.iter().filter(|(hole, [from, to])| {
                        let within = hole.iter().all(|p| inside(outline, *p));
                        within && *from < *high && *to > *low
                    });
                    let cut = cut.map(|(hole, _)| hole.clone());
                    let loops = std::iter::once(outline.clone()).chain(own.clone());
                    let loops: Vec<Loop> = loops.chain(cut).collect();
                    let thickness = high - low;
                    let at = match category {
                        Category::Floors => high,
                        _ => low,
                    };
                    self.slab_type(t, id, category, thickness)
                        .and_then(|k| t.create_slab(k, level, at - elevation, loops))
                }
                Shape::Mesh(mesh) => {
                    match self.tilted_slab(t, id, mesh, category, level, elevation) {
                        Err(_) if category == Category::Roofs => {
                            self.sloping_roof(t, id, mesh, level, elevation)
                        }
                        done => done,
                    }
                }
            };
            match result.and_then(|slab| kept(t, slab)) {
                Ok(slab) => made.push(slab),
                Err(error) => {
                    // All of it or none, so that nothing is there twice.
                    for slab in made {
                        t.delete(slab)?;
                    }
                    return Err(error);
                }
            }
            if part.clipped {
                self.simplified += 1;
            }
        }
        if let [slab] = made[..] {
            self.mark(t, id, slab);
        }
        let Some((first, others)) = made.split_first() else {
            return Ok(());
        };
        self.receive(t, Some(id), None, *first);
        if others.is_empty() {
            return Ok(());
        }
        // Only the first is still the one that came, and no quantities are of
        // one of them alone.
        let mut whole = t.received(*first).cloned().unwrap_or_default();
        whole.data.retain(|d| {
            let item = t.received_data(*d);
            item.is_some_and(|i| !i.is("IFCELEMENTQUANTITY"))
        });
        t.set_received(*first, whole.clone())?;
        for slab in others {
            let ours = t.type_of(*slab)?;
            let part = Received {
                global_id: None,
                kind: whole.kind.map(|[theirs, _]| [theirs, ours]),
                ..whole.clone()
            };
            t.set_received(*slab, part)?;
        }
        Ok(())
    }

    /// Outlines of the openings cut in something, and the heights they run between.
    fn holes(&self, id: u64) -> Vec<(Loop, [f64; 2])> {
        let openings = self.openings.get(&id).into_iter().flatten();
        let openings = openings.filter(|o| self.entities.contains_key(o));
        let parts = openings.flat_map(|o| self.parts(*o, 0));
        let holes = parts.filter_map(|part| match part.shape {
            Shape::Upright {
                outline, low, high, ..
            } => Some((outline, [low - 1.0, high + 1.0])),
            Shape::Mesh(_) => None,
        });
        holes.collect()
    }

    fn slab_type(
        &mut self,
        t: &mut Transaction<'_>,
        id: u64,
        category: Category,
        thickness: f64,
    ) -> Result<ElementId, Error> {
        let (_, name) = self.names(id);
        let key = format!("{category:?} {name} {thickness:.0}");
        if let Some(made) = self.made_types.get(&key) {
            return Ok(*made);
        }
        let from = t.types_in(category);
        let from = from.first().ok_or(Error::InvalidValue("no type".into()))?;
        let structure = WallStructure::single(round(thickness))?;
        let made = self.new_type(t, *from, &name, structure)?;
        self.made_types.insert(key, made);
        Ok(made)
    }

    /// Something whose top is all one slope.
    fn tilted_slab(
        &mut self,
        t: &mut Transaction<'_>,
        id: u64,
        mesh: &Mesh,
        category: Category,
        level: ElementId,
        elevation: f64,
    ) -> Result<ElementId, Error> {
        let odd = || Error::InvalidValue("it slopes more than one way".into());
        let rim = mesh.top_rim().ok_or_else(odd)?;
        let corners = || rim.iter().flatten();
        let (lowest, normal) = corners()
            .min_by(|a, b| a.0[2].total_cmp(&b.0[2]))
            .ok_or_else(odd)?;
        let same = |n: &[f64; 3]| (0..3).all(|i| (n[i] - normal[i]).abs() < 1e-4);
        let (gx, gy) = (-normal[0] / normal[2], -normal[1] / normal[2]);
        let steep = gx.hypot(gy);
        let [low, high] = mesh.heights();
        let thickness = lowest[2] - low;
        if !corners().all(|(_, n)| same(n)) || steep < 1e-4 || thickness < 1.0 {
            return Err(odd());
        }
        // Where it starts from, and a metre on up the slope.
        let tail = Point2::new(lowest[0], lowest[1]);
        let head = Point2::new(tail.x + gx / steep * 1000.0, tail.y + gy / steep * 1000.0);
        let arrow = SlopeArrow {
            line: Line2::new(tail, head),
            tail: 0.0,
            head: steep * 1000.0,
        };
        let outline = |l: &Vec<([f64; 3], [f64; 3])>| -> Loop {
            let points = l.iter().map(|(p, _)| Point2::new(p[0], p[1]));
            points.collect()
        };
        let boundary = Boundary {
            profile: Some(arrow.into()),
            ..Boundary::from(rim.iter().map(outline).collect::<Vec<_>>())
        };
        let kind = self.slab_type(t, id, category, thickness * steep.atan().cos())?;
        let at = match category {
            Category::Floors => lowest[2],
            _ => low,
        };
        let slab = t.create_slab(kind, level, at - elevation, boundary)?;
        if (t.slab_shape(slab)?.top - high).abs() > 50.0 {
            t.delete(slab)?;
            return Err(odd());
        }
        Ok(slab)
    }

    /// Works out the outline and slopes that would give a roof its shape.
    fn sloping_roof(
        &mut self,
        t: &mut Transaction<'_>,
        id: u64,
        mesh: &Mesh,
        level: ElementId,
        elevation: f64,
    ) -> Result<ElementId, Error> {
        let odd = || Error::InvalidValue("its faces do not meet".into());
        let rim = mesh.top_rim().ok_or_else(odd)?;
        let mut boundary = Boundary::default();
        // Nothing slopes up from these, so they are cut in the roof once it is there.
        let mut holes: Vec<Loop> = vec![];
        let mut eaves = f64::MAX;
        // The corners of whatever gives it its shape.
        let mut shaping = vec![];
        let lowest = rim
            .iter()
            .flatten()
            .map(|(p, _)| p[2])
            .fold(f64::MAX, f64::min);
        for l in &rim {
            let (mut outline, mut slopes): (Loop, Vec<Option<f64>>) = (vec![], vec![]);
            for (i, (a, normal)) in l.iter().enumerate() {
                let (b, _) = l[(i + 1) % l.len()];
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let length = dx.hypot(dy);
                if length < 1.0 {
                    continue;
                }
                let (dx, dy) = (dx / length, dy / length);
                // How fast it rises along the edge, and in from it.
                let (gx, gy) = (-normal[0] / normal[2], -normal[1] / normal[2]);
                let (along, inward) = (gx * dx + gy * dy, gy * dx - gx * dy);
                // Only eaves have a slope going up from them, and not holes further up.
                let is_eaves = along.abs() < 0.01 && inward > 0.02 && a[2] - lowest < 50.0;
                let slope = is_eaves.then(|| inward.atan());
                if slope.is_some() {
                    eaves = eaves.min(a[2]);
                }
                let same = |(p, s): (&Point2, &Option<f64>)| {
                    let before = Line2::new(*p, Point2::new(b[0], b[1]));
                    let straight = before.left_of(Point2::new(a[0], a[1])).abs() < 1.0;
                    let alike = match (s, slope) {
                        (Some(x), Some(y)) => (x - y).abs() < 0.001,
                        (x, y) => x.is_none() && y.is_none(),
                    };
                    straight && alike
                };
                if outline
                    .last()
                    .zip(slopes.last())
                    .is_none_or(|last| !same(last))
                {
                    outline.push(Point2::new(a[0], a[1]));
                    slopes.push(slope);
                }
            }
            // The last edge may carry on into the first.
            if let ([first, next, ..], Some(last)) = (&outline[..], outline.last())
                && slopes.first() == slopes.last()
                && Line2::new(*last, *next).left_of(*first).abs() < 1.0
            {
                outline.remove(0);
                slopes.remove(0);
            }
            match slopes.iter().all(Option::is_none) {
                true => holes.push(outline),
                false => {
                    shaping.extend(l.iter().map(|(p, _)| *p));
                    boundary.loops.push(outline);
                    boundary.slopes.push(slopes);
                }
            }
        }
        let steepest = boundary.slopes.iter().flatten().flatten();
        let steepest = steepest.copied().fold(0.0, f64::max);
        let [low, high] = mesh.heights();
        let thickness = eaves - low;
        if steepest == 0.0 || thickness < 1.0 {
            return Err(odd());
        }
        let kind = self.slab_type(t, id, Category::Roofs, thickness * steepest.cos())?;
        let roof = t.create_slab(kind, level, low - elevation, boundary)?;
        for hole in holes {
            let through = Through {
                host: roof,
                is_square: false,
            };
            if let Err(why) = t.create_opening_through(through, vec![hole]) {
                t.delete(roof)?;
                return Err(why);
            }
        }
        // If that came to something else, it was not that kind of roof.
        let shape = t.slab_shape(roof)?;
        let made: Vec<_> = shape
            .faces
            .iter()
            .flat_map(|f| f.corners_up(shape.thickness))
            .collect();
        let up = shape.bottom + shape.thickness;
        let astray = shaping.into_iter().any(|[x, y, z]| {
            let here = |p: &Point2| (p.x - x).hypot(p.y - y) < 1.0;
            made.iter()
                .any(|(p, h)| here(p) && (up + h - z).abs() > 50.0)
        });
        if astray || (shape.top - high).abs() > 50.0 {
            t.delete(roof)?;
            return Err(odd());
        }
        Ok(roof)
    }

    // ---- Everything else ----

    /// Makes a family out of anything, unless there is already one the same.
    fn component(&mut self, t: &mut Transaction<'_>, id: u64) -> Result<(), Error> {
        let frame = Some(self.frame(id)).filter(Frame::is_upright);
        let parts = self.parts(id, 0);
        let nothing = || Error::InvalidValue("it has no shape".into());
        let [low, _] = extent(&parts).ok_or_else(nothing)?;
        let (origin, angle) = match frame {
            Some(frame) => (frame.origin, frame.angle()),
            None => {
                let points: Vec<_> = parts.iter().flat_map(Part::points).collect();
                let p = points[0];
                ([p.x, p.y, low], 0.0)
            }
        };
        let mut simplified = false;
        let mut solids = vec![];
        let (sin, cos) = angle.sin_cos();
        let local = |[x, y, z]: [f64; 3]| {
            let (x, y) = (x - origin[0], y - origin[1]);
            let own = [x * cos + y * sin, y * cos - x * sin, z - origin[2]];
            own.map(round)
        };
        let meshed = |mesh: &Mesh| {
            let points = mesh.points.iter().map(|p| local(*p)).collect();
            let number = |l: &Vec<usize>| l.iter().map(|i| *i as u32).collect();
            let faces = mesh.faces.iter().map(|f| f.iter().map(number).collect());
            let made = paramaxis_core::Mesh::new(points, faces.collect());
            made.ok().map(|m| SolidShape::Mesh(Arc::new(m)))
        };
        for part in &parts {
            simplified |= part.clipped;
            let shape = match &part.shape {
                Shape::Upright {
                    outline,
                    holes,
                    low,
                    high,
                } if holes.is_empty() => {
                    let flat = outline.iter().map(|p| local([p.x, p.y, 0.0]));
                    let flat = tidy(flat.map(|p| Point2::new(p[0], p[1])).collect());
                    let [from, to] = [low, high].map(|z| round(z - origin[2]));
                    flat.filter(|o| area(o).abs() > 1.0 && to - from >= 1.0)
                        .map(|outline| SolidShape::Extrusion {
                            corners: outline
                                .iter()
                                .map(|p| [p.x.to_string(), p.y.to_string()])
                                .collect(),
                            from: from.to_string(),
                            to: to.to_string(),
                        })
                }
                Shape::Upright {
                    outline,
                    holes,
                    low,
                    high,
                } => {
                    let base = Frame {
                        origin: [0.0, 0.0, *low],
                        ..Frame::WORLD
                    };
                    let up = [0.0, 0.0, high - low];
                    let mesh = pushed(&base, outline.clone(), holes.clone(), up);
                    mesh.as_ref().and_then(meshed)
                }
                Shape::Mesh(mesh) => meshed(mesh),
            };
            let Some(shape) = shape else {
                continue;
            };
            solids.push(Solid {
                name: format!("Part {}", solids.len() + 1),
                shape,
                color: part.color.unwrap_or(GREY),
                visible: String::new(),
                material: String::new(),
                in_plan: true,
                when_cut: false,
                in_front: true,
                in_side: true,
                levels: Default::default(),
                void: false,
                part: String::new(),
            });
        }
        if solids.is_empty() {
            return Err(nothing());
        }
        let category = match self.entity(id).kind.as_str() {
            "IFCCOLUMN" | "IFCCOLUMNSTANDARDCASE" => Category::Columns,
            "IFCFURNITURE" | "IFCFURNISHINGELEMENT" | "IFCSYSTEMFURNITUREELEMENT" => {
                Category::Furniture
            }
            "IFCSANITARYTERMINAL" => Category::PlumbingFixtures,
            "IFCLIGHTFIXTURE" => Category::LightingFixtures,
            _ => Category::GenericModels,
        };
        // Some are far too long to keep as they are.
        let mut key = DefaultHasher::new();
        format!("{category:?} {solids:?}").hash(&mut key);
        let key = format!("{:x}", key.finish());
        let kind = match self.made_types.get(&key) {
            Some(kind) => *kind,
            None => {
                let (family, name) = self.names(id);
                let family = self.free_family(t, &family.unwrap_or_else(|| name.clone()));
                let family = t.load_family(&family, category)?;
                let set = t.set_solids(family, solids);
                let made = set.and_then(|()| t.create_type(family, &name));
                let Ok(made) = made else {
                    t.delete(family)?;
                    return made.map(drop);
                };
                self.made_types.insert(key, made);
                made
            }
        };
        let (level, elevation) = self.level(id, low);
        let at = Point2::new(origin[0], origin[1]);
        let placed = t.place_component(kind, level, origin[2] - elevation, at)?;
        let placed = kept(t, placed)?;
        if angle != 0.0 {
            t.set_rotation(placed, angle)?;
        }
        self.mark(t, id, placed);
        self.receive(t, Some(id), None, placed);
        let turned = Frame {
            axes: [[cos, sin, 0.0], [-sin, cos, 0.0], [0.0, 0.0, 1.0]],
            origin,
        };
        let shape = self.received_shape(t, id, kind, &invert(&turned));
        let of = self.types.get(&id).and_then(|t| self.entities.get(t));
        let class = self.descriptions().class(id, of.map(|e| e.kind.as_str()));
        if let Some(received) = t.received(placed).cloned() {
            let received = Received {
                class,
                shape,
                ..received
            };
            t.set_received(placed, received)?;
        }
        if category == Category::Columns {
            self.keep_load_bearing(t, id, placed);
        }
        self.simplified += usize::from(simplified);
        Ok(())
    }

    /// A name for a family that no other has. Those taken are kept, as looking
    /// through them all for each of thousands is slow.
    fn free_family(&mut self, doc: &Document, name: &str) -> String {
        if self.families.is_empty() {
            let names = doc.families().into_iter().filter_map(|f| doc.name(f).ok());
            self.families = names.map(str::to_lowercase).collect();
        }
        let name = unique(name, |n| !self.families.contains(&n.to_lowercase()));
        self.families.insert(name.to_lowercase());
        name
    }

    /// Keeps whether a column is load-bearing, where the file says so of it or
    /// of its type.
    fn keep_load_bearing(&mut self, t: &mut Transaction<'_>, from: u64, to: ElementId) {
        let of_type = || {
            let kind = self.entities.get(self.types.get(&from)?)?;
            let mut sets = kind.value(5).references();
            sets.find_map(|set| load_bearing_in(self.entities, set))
        };
        let Some(is) = self.load_bearing.get(&from).copied().or_else(of_type) else {
            return;
        };
        if self.bearing_parameter.is_none() {
            let new = NewParameter::new(LOAD_BEARING, DataType::YesNo, ParameterScope::Instance);
            self.bearing_parameter = t.add_project_parameter(new, &[Category::Columns]).ok();
        }
        if let Some(parameter) = self.bearing_parameter {
            let _ = t.set_parameter(to, parameter, Setting::YesNo(is));
        }
    }

    /// Keeps the mark that something was given, and how it stands.
    fn mark(&self, t: &mut Transaction<'_>, from: u64, to: ElementId) {
        if let Some(status) = self.statuses.get(&from)
            && let [first, .., last] = &t.phases()[..]
        {
            let (built, gone) = match status {
                PhaseStatus::New => (*last, None),
                PhaseStatus::Existing => (*first, None),
                PhaseStatus::Demolished => (*first, Some(*last)),
                PhaseStatus::Temporary => (*last, Some(*last)),
            };
            // Where phases mean nothing, it is as good without.
            let _ = t.set_phases(to, built, gone);
        }
        let Some(mark) = self.entity(from).value(7).text().filter(|m| !m.is_empty()) else {
            return;
        };
        // Where marks are not used, there is nowhere to keep it.
        let _ = t.set_parameter(to, BuiltIn::Mark, Setting::Text(mark.into()));
    }

    fn rooms(&mut self, t: &mut Transaction<'_>) {
        for id in self.all(|k| k == "IFCSPACE") {
            let parts = self.parts(id, 0);
            let middle = parts.iter().find_map(|part| {
                let (outline, islands) = match &part.shape {
                    Shape::Upright { outline, holes, .. } => (outline.clone(), holes.clone()),
                    Shape::Mesh(mesh) => (mesh.hull()?, vec![]),
                };
                Enclosure { outline, islands }.middle()
            });
            let Some((middle, [low, _])) = middle.zip(extent(&parts)) else {
                self.skip(id);
                continue;
            };
            let (level, _) = self.level(id, low);
            let room = t.create_room(level, middle);
            let Ok(room) = room.and_then(|room| kept(t, room)) else {
                self.skip(id);
                continue;
            };
            self.receive(t, Some(id), None, room);
            self.rooms.push((id, room));
            let e = self.entity(id);
            for (parameter, i) in [(BuiltIn::Number, 2), (BuiltIn::Name, 7)] {
                if let Some(text) = e.value(i).text().filter(|t| !t.trim().is_empty()) {
                    let _ = t.set_parameter(room, parameter, Setting::Text(text.trim().into()));
                }
            }
        }
    }
}

/// What was made, unless it could not stay, when it is taken out again. One
/// thing left in that cannot stay would stop the whole file opening.
fn kept(t: &mut Transaction<'_>, made: ElementId) -> Result<ElementId, Error> {
    if t.is_sound(made).unwrap_or(false) {
        return Ok(made);
    }
    t.delete(made)?;
    Err(Error::InvalidValue(
        "it has no size that can be built".into(),
    ))
}

fn is_spatial(kind: &str) -> bool {
    matches!(
        kind,
        "IFCPROJECT"
            | "IFCSITE"
            | "IFCBUILDING"
            | "IFCBUILDINGSTOREY"
            | "IFCSPACE"
            | "IFCSPATIALZONE"
            | "IFCEXTERNALSPATIALELEMENT"
    )
}

fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// To a hundredth of a millimetre, so that sizes that should be whole are.
fn round(v: f64) -> f64 {
    let rounded = (v * 100.0).round() / 100.0;
    // No such thing as minus nothing.
    rounded + 0.0
}

/// A name, with a number after it if that is what it takes to be free.
fn unique(name: &str, mut free: impl FnMut(&str) -> bool) -> String {
    if free(name) {
        return name.into();
    }
    let numbered = (2..).map(|n| format!("{name} ({n})"));
    let mut numbered = numbered.filter(|n| free(n));
    numbered.next().expect("numbers do not run out")
}

/// Elevations of the lowest and highest points of some parts.
fn extent(parts: &[Part]) -> Option<[f64; 2]> {
    let heights = parts.iter().map(Part::heights);
    let heights = heights.reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])])?;
    (heights[1] - heights[0] >= 1.0).then_some(heights)
}

/// The middle of the long side of an outline, as a line along it.
fn longest(outline: &Loop) -> Line2 {
    let next = outline.iter().cycle().skip(1);
    let edges = outline.iter().zip(next).map(|(a, b)| Line2::new(*a, *b));
    let longest = edges.max_by(|a, b| a.length().total_cmp(&b.length()));
    longest.expect("an outline has edges")
}
