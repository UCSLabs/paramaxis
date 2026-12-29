//! Writes a model as IFC4.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use paramaxis_core::{
    BuildingModel, Category, Color, ComponentShape, Design, DetailLevel, Document, ElementId,
    Enclosure, EnergySettings, Face, Item, Lid, Line2, Loop, ParameterScope, PhaseStatus, Point2,
    Prism, Received, Region, RoomShape, SlabShape, Survey, SurveyPoint, Value, WallOpening,
    WallShape,
};

use crate::described::{extra, has_curves};
use crate::received::{
    OWN_SET, colors, is_same, measure, measure_parts, measure_room, or_none, type_kind, write_item,
    write_whole,
};
use crate::step::{Ref, Writer, list, real, text};

/// The material of layers that have none, as the format insists on one.
pub const UNSPECIFIED: &str = "Unspecified";

/// What the format calls how things stand in a phase.
pub const STATUSES: [(PhaseStatus, &str); 4] = [
    (PhaseStatus::New, "NEW"),
    (PhaseStatus::Existing, "EXISTING"),
    (PhaseStatus::Demolished, "DEMOLISH"),
    (PhaseStatus::Temporary, "TEMPORARY"),
];

/// The parameter of columns that says what the format calls `LoadBearing`.
pub const LOAD_BEARING: &str = "Load Bearing";

/// The format's own set of properties for a kind of element that has a status
/// in it.
fn status_set(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "IFCWALL" => "Pset_WallCommon",
        "IFCCURTAINWALL" => "Pset_CurtainWallCommon",
        "IFCDOOR" => "Pset_DoorCommon",
        "IFCWINDOW" => "Pset_WindowCommon",
        "IFCSLAB" => "Pset_SlabCommon",
        "IFCCOVERING" => "Pset_CoveringCommon",
        "IFCROOF" => "Pset_RoofCommon",
        "IFCCOLUMN" => "Pset_ColumnCommon",
        "IFCMEMBER" => "Pset_MemberCommon",
        "IFCBEAM" => "Pset_BeamCommon",
        "IFCFOOTING" => "Pset_FootingCommon",
        "IFCSTAIR" => "Pset_StairCommon",
        "IFCRAMP" => "Pset_RampCommon",
        "IFCRAILING" => "Pset_RailingCommon",
        "IFCBUILDINGELEMENTPROXY" => "Pset_BuildingElementProxyCommon",
        _ => return None,
    })
}

/// An angle as degrees, minutes, seconds and millionths of one.
fn in_degrees(v: f64) -> String {
    let sign = if v < 0.0 { -1 } else { 1 };
    let all = (v.abs() * 3600.0 * 1e6).round() as i64;
    let (seconds, rest) = (all / 1_000_000, all % 1_000_000);
    let parts = [seconds / 3600, seconds / 60 % 60, seconds % 60, rest];
    list(parts.map(|p| p * sign))
}

/// Something solid to write, with heights as elevations.
enum Body {
    Extrusion {
        outline: Loop,
        holes: Vec<Loop>,
        low: f64,
        high: f64,
    },
    /// Corners and the faces between them.
    Mesh {
        points: Vec<[f64; 3]>,
        faces: Vec<Vec<usize>>,
    },
    /// The same, where faces can have holes.
    Holed {
        points: Vec<[f64; 3]>,
        faces: Vec<Face>,
    },
}

/// Axes and an origin that leave things where they are.
const UNMOVED: [f64; 12] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];

/// Where an element's own coordinates start, and which way its x runs.
#[derive(Clone, Copy)]
struct Place {
    at: Point2,
    elevation: f64,
    angle: f64,
}

struct Export<'a> {
    doc: &'a Document,
    model: &'a BuildingModel,
    w: Writer,
    /// Makes identifiers differ between projects.
    seed: u64,
    history: Ref,
    body: Ref,
    axis: Ref,
    /// Levels from the bottom up: elevation, storey and its placement.
    storeys: Vec<(ElementId, f64, Ref, Ref)>,
    /// What stands on each storey.
    contents: BTreeMap<ElementId, Vec<Ref>>,
    spaces: BTreeMap<ElementId, Vec<Ref>>,
    styles: HashMap<[u8; 3], Ref>,
    /// What is in each system.
    systems: BTreeMap<ElementId, Vec<Ref>>,
    /// Walls and their types' layers, to say which go together.
    layers: BTreeMap<ElementId, Vec<Ref>>,
    measured: HashMap<ElementId, [f64; 7]>,
    /// Shapes for others to stand for, by what was received or the type here.
    /// By what they show, and the colour of what has none of its own.
    maps: HashMap<(ElementId, Option<[u8; 3]>), Vec<Ref>>,
    /// How large each type is, and its colours.
    built: HashMap<ElementId, ([f64; 7], Vec<Color>)>,
    /// What came with each material, and the types that were received of blocks.
    materials: BTreeMap<ElementId, Vec<Ref>>,
    block_types: BTreeSet<ElementId>,
    /// Received identifiers that have been written, so that none is there twice.
    ids: HashSet<String>,
    /// All that were received, so that nothing new is given one of them.
    received: HashSet<&'a str>,
    written: HashMap<ElementId, String>,
    /// What each received set or class is of.
    sets: BTreeMap<ElementId, Vec<Ref>>,
    /// Elements by the kind they are written as and their type, which is one that
    /// was received or one of ours.
    types: BTreeMap<(String, ElementId), Vec<Ref>>,
}

/// The text of an IFC file holding everything built. `when` is the date and
/// time now, as `2026-12-31T23:59:59`.
pub fn write_ifc(doc: &Document, model: &BuildingModel, name: &str, when: &str) -> String {
    let mut w = Writer::default();
    let project = doc.project();
    // Saving the same project under another name should not make everything in
    // it look new to other programs. Without a name to go by, the file's has to do.
    let named = !(project.name.is_empty() && project.number.is_empty());
    let seed = match named {
        true => hash(&[&project.name, &project.number], 0),
        false => hash(&[name], 1),
    };
    let person = w.add("IFCPERSON($,$,'',$,$,$,$,$)");
    let organization = w.add("IFCORGANIZATION($,'',$,$,$)");
    let both = w.add(format!(
        "IFCPERSONANDORGANIZATION({person},{organization},$)"
    ));
    let maker = w.add("IFCORGANIZATION($,'Paramaxis',$,$,$)");
    let version = text(env!("CARGO_PKG_VERSION"));
    let application = w.add(format!(
        "IFCAPPLICATION({maker},{version},'Paramaxis','Paramaxis')"
    ));
    let history = w.add(format!(
        "IFCOWNERHISTORY({both},{application},$,.NOCHANGE.,$,$,$,0)"
    ));
    let received = project.received.as_deref();
    let units = [
        "IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.)",
        "IFCSIUNIT(*,.AREAUNIT.,$,.SQUARE_METRE.)",
        "IFCSIUNIT(*,.VOLUMEUNIT.,$,.CUBIC_METRE.)",
        "IFCSIUNIT(*,.PLANEANGLEUNIT.,$,.RADIAN.)",
    ]
    .map(|u| w.add_once(u.into()).to_string());
    let others = received.iter().flat_map(|r| &r.units);
    let others: Vec<_> = others.map(|u| write_item(&mut w, u, None)).collect();
    let mut units: Vec<_> = units.into_iter().chain(others).collect();
    units.dedup();
    let units = w.add(format!("IFCUNITASSIGNMENT({})", list(units)));
    let origin = w.add("IFCCARTESIANPOINT((0.,0.,0.))");
    let world = w.add(format!("IFCAXIS2PLACEMENT3D({origin},$,$)"));
    // It goes back to where it was in the file it came from, if that was far off,
    // and what is said of the world is of the origin of that file.
    let place = received.and_then(|r| r.origin);
    let (mut survey, mut point) = (doc.survey(), doc.survey_point());
    if let Some(o) = place {
        let of_file = Survey {
            point: SurveyPoint {
                east: o.x,
                north: o.y,
                height: o.z,
                ..SurveyPoint::default()
            },
            turn: o.turn,
        };
        let start = survey.of(of_file.place(Point2::default()));
        survey = Survey {
            point: SurveyPoint {
                at: Point2::default(),
                east: start.x,
                north: start.y,
                height: survey.point.height - o.z,
                grid: survey.point.grid,
            },
            turn: survey.turn - o.turn,
        };
        let near = |v: f64| v.abs() < 0.5;
        let stays = near(start.x) && near(start.y) && near(survey.point.height);
        // Turns are kept to a millionth of a degree.
        if survey.turn.abs() < 1e-5 {
            survey.turn = 0.0;
        }
        // Nothing more to say than where it is in the file.
        if point.is_none() || (stays && survey.turn == 0.0 && survey.point.grid.is_empty()) {
            (survey, point) = (Survey::default(), None);
        }
    }
    let (sin, cos) = survey.turn.to_radians().sin_cos();
    let north = match survey.turn {
        0.0 => "$".into(),
        _ => w
            .add(format!("IFCDIRECTION(({},{}))", real(sin), real(cos)))
            .to_string(),
    };
    let context = w.add(format!(
        "IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-05,{world},{north})"
    ));
    if let Some(point) = point {
        // Millimetres here, and metres there.
        let grid = match point.grid.is_empty() {
            true => "Unknown",
            false => &point.grid,
        };
        let metre = w.add("IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.)");
        let grid = w.add(format!("IFCPROJECTEDCRS({},$,$,$,$,$,{metre})", text(grid)));
        let origin = survey.of(Point2::default());
        let [east, north, height] =
            [origin.x, origin.y, survey.height(0.0)].map(|v| real(v / 1000.0));
        w.add(format!(
            "IFCMAPCONVERSION({context},{grid},{east},{north},{height},{},{},0.001)",
            real(cos),
            real(sin)
        ));
    }
    let [body, axis] = [("Body", "MODEL_VIEW"), ("Axis", "GRAPH_VIEW")].map(|(name, view)| {
        w.add(format!(
            "IFCGEOMETRICREPRESENTATIONSUBCONTEXT('{name}','Model',*,*,*,*,{context},$,.{view}.,$)"
        ))
    });
    let mut export = Export {
        doc,
        model,
        w,
        seed,
        history,
        body,
        axis,
        storeys: vec![],
        contents: BTreeMap::new(),
        spaces: BTreeMap::new(),
        styles: HashMap::new(),
        systems: BTreeMap::new(),
        layers: BTreeMap::new(),
        measured: measure(model),
        maps: HashMap::new(),
        built: HashMap::new(),
        materials: BTreeMap::new(),
        block_types: BTreeSet::new(),
        ids: HashSet::new(),
        received: doc.received_ids().collect(),
        written: HashMap::new(),
        sets: BTreeMap::new(),
        types: BTreeMap::new(),
    };
    export.everything(context, units, world, name);
    export.w.finish(name, when)
}

/// A number that depends on all of some text. The same text always gives the
/// same one, whatever the version of the program.
fn hash(parts: &[&str], start: u64) -> u64 {
    let bytes = parts.iter().flat_map(|p| p.bytes().chain([0]));
    bytes.fold(start ^ 0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn corner(p: Point2) -> String {
    format!("({},{})", real(p.x), real(p.y))
}

impl Export<'_> {
    /// An identifier for something, the same every time it is written.
    fn guid(&self, kind: &str, id: u64) -> String {
        const DIGITS: &[u8; 64] =
            b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_$";
        let number = id.to_string();
        let mut kind = kind.to_string();
        loop {
            let high = hash(&[&kind, &number], self.seed);
            let low = hash(&[&number, &kind], self.seed.rotate_left(17));
            let mut bits = u128::from(high) << 64 | u128::from(low);
            let mut out = [0u8; 22];
            for digit in out.iter_mut().rev() {
                *digit = DIGITS[(bits & 63) as usize];
                bits >>= 6;
            }
            let out = String::from_utf8_lossy(&out);
            if !self.received.contains(&*out) {
                return format!("'{out}'");
            }
            // It was given out here before, and has come back with something else.
            kind.push('+');
        }
    }

    /// The start of something that may have come from another program, with the
    /// identifier, and failing any other the name, that it has there.
    fn known(&mut self, kind: &str, id: u64, name: &str, from: Option<&Received>) -> String {
        let theirs = from.and_then(|r| r.global_id.as_deref());
        let theirs = theirs.filter(|g| self.ids.insert(g.to_string()));
        let guid = match theirs {
            Some(id) => text(id),
            None => self.guid(kind, id),
        };
        let name = or_none(Some(name).filter(|n| !n.is_empty()));
        let about = or_none(from.and_then(|r| r.description.as_deref()));
        format!("{guid},{},{name},{about}", self.history)
    }

    /// Says what data something came with. Quantities are only right for as long
    /// as it is as it was.
    fn has(&mut self, data: &[ElementId], is_as_it_was: bool, to: Ref) {
        for id in data {
            let Some(item) = self.doc.received_data(*id) else {
                continue;
            };
            if is_as_it_was || !item.is("IFCELEMENTQUANTITY") {
                self.sets.entry(*id).or_default().push(to);
            }
        }
    }

    fn is_as_it_was(&self, id: ElementId) -> bool {
        let doc = self.doc;
        let was = doc.received(id).and_then(|r| r.measured.as_ref());
        let now = self.measured.get(&id);
        let same_type = match doc.received(id).and_then(|r| r.made_as()) {
            Some(ours) => doc.type_of(id) == Ok(ours),
            None => true,
        };
        same_type && was.zip(now).is_some_and(|(was, now)| is_same(was, now))
    }

    /// Gives something the type that it came with, or else its type here. What
    /// came with none goes back with none, unless it has been given another here.
    fn typed(&mut self, kind: &str, id: ElementId, to: Ref) {
        let doc = self.doc;
        let of = match doc.received(id) {
            Some(received)
                if received.kind.is_none()
                    && received.global_id.is_some()
                    && received.made.is_none_or(|made| doc.type_of(id) == Ok(made)) =>
            {
                None
            }
            _ => {
                let theirs = doc.received_type_of(id).map(|(theirs, _)| theirs);
                theirs.or(doc.type_of(id).ok())
            }
        };
        // Of those that are of no kind in particular, only some may have types, which
        // are only worth it for what theirs say.
        let may_have = |of: &ElementId| match extra(kind) {
            Some("") => type_kind(kind).1.is_empty() && doc.received_type(*of).is_some(),
            _ => true,
        };
        if let Some(of) = of.filter(may_have) {
            self.types.entry((kind.into(), of)).or_default().push(to);
        }
    }

    /// Writes types, and then the sets and classes of everything.
    fn types_and_sets(&mut self) {
        let doc = self.doc;
        for ((kind, of), things) in std::mem::take(&mut self.types) {
            let theirs = doc.received_type(of);
            let (type_kind, mut after) = type_kind(&kind);
            let name = match theirs {
                Some(theirs) => theirs.name.clone().unwrap_or_default(),
                None => {
                    let family = doc.family_of(of).map(|f| self.name(f));
                    format!("{}:{}", family.unwrap_or_default(), self.name(of))
                }
            };
            let from = theirs.map(|t| Received {
                global_id: t.global_id.clone(),
                description: t.description.clone(),
                ..Received::default()
            });
            let root = self.known(&type_kind, of.number(), &name, from.as_ref());
            let is_same = theirs.is_some_and(|t| t.kind == type_kind);
            let word = theirs.and_then(|t| t.predefined.as_deref());
            let word = word.filter(|_| is_same && after == ".NOTDEFINED.");
            let word = word.map(|w| format!(".{w}."));
            after = word.as_deref().unwrap_or(after);
            let tag = or_none(theirs.and_then(|t| t.tag.as_deref()));
            let called = or_none(theirs.and_then(|t| t.element_type.as_deref()));
            let sets = theirs.map_or(&[][..], |t| &t.data);
            let (sets, classes): (Vec<ElementId>, Vec<ElementId>) = sets.iter().partition(|d| {
                let item = doc.received_data(**d);
                item.is_some_and(|i| i.is("IFCPROPERTYSET") || i.is("IFCELEMENTQUANTITY"))
            });
            let sets: Vec<_> = sets.into_iter().filter_map(|d| self.set(d)).collect();
            let sets = match sets.is_empty() {
                true => "$".into(),
                false => list(sets),
            };
            let after = match after {
                "" => String::new(),
                after => format!(",{after}"),
            };
            let made = self.w.add(format!(
                "{type_kind}({root},$,{sets},$,{tag},{called}{after})"
            ));
            self.has(&classes, true, made);
            let material = theirs.and_then(|t| t.material);
            if let Some(material) = material.filter(|_| self.block_types.contains(&of)) {
                self.materials.entry(material).or_default().push(made);
            }
            let root = self.root(&format!("are {type_kind}"), of.number(), "");
            self.w.add(format!(
                "IFCRELDEFINESBYTYPE({root},{},{made})",
                list(things)
            ));
        }
        for (id, things) in std::mem::take(&mut self.materials) {
            if let Some(written) = self.set(id) {
                let root = self.root("are of", id.number(), "");
                self.w.add(format!(
                    "IFCRELASSOCIATESMATERIAL({root},{},{written})",
                    list(things)
                ));
            }
        }
        for (id, things) in std::mem::take(&mut self.sets) {
            let Some(written) = self.set(id) else {
                continue;
            };
            let is_class = doc
                .received_data(id)
                .is_some_and(|i| !(i.is("IFCPROPERTYSET") || i.is("IFCELEMENTQUANTITY")));
            let root = self.root("have received", id.number(), "");
            let kind = match is_class {
                true => "IFCRELASSOCIATESCLASSIFICATION",
                false => "IFCRELDEFINESBYPROPERTIES",
            };
            self.w
                .add(format!("{kind}({root},{},{written})", list(things)));
        }
    }

    /// A received set or class, written the first time it is wanted.
    fn set(&mut self, id: ElementId) -> Option<String> {
        if let Some(written) = self.written.get(&id) {
            return Some(written.clone());
        }
        let item = self.doc.received_data(id)?;
        let is_set = item.is("IFCPROPERTYSET") || item.is("IFCELEMENTQUANTITY");
        let guid = self.guid("received", id.number());
        let root = is_set.then(|| format!("{guid},{}", self.history));
        let written = write_item(&mut self.w, item, root.as_deref());
        self.written.insert(id, written.clone());
        Some(written)
    }

    /// The start of every rooted entity: its identifier, history, name and description.
    fn root(&self, kind: &str, id: u64, name: &str) -> String {
        let (guid, history) = (self.guid(kind, id), self.history);
        let name = if name.is_empty() {
            "$".into()
        } else {
            text(name)
        };
        format!("{guid},{history},{name},$")
    }

    fn name(&self, id: ElementId) -> String {
        self.doc.name(id).unwrap_or_default().to_string()
    }

    fn everything(&mut self, context: Ref, units: Ref, world: Ref, file: &str) {
        let info = self.doc.project();
        let name = if info.name.is_empty() {
            file
        } else {
            &info.name
        };
        let whole = info.received.as_deref();
        let own = |r: Option<&Received>, usual: &str| {
            let name = r.and_then(|r| r.name.clone()).filter(|n| !n.is_empty());
            name.unwrap_or_else(|| usual.into())
        };
        let from = whole.map(|w| &w.project);
        let root = self.known("project", 0, &own(from, name), from);
        let project = self.w.add(format!(
            "IFCPROJECT({root},$,{},{},({context}),{units})",
            text(name),
            if info.status.is_empty() {
                "$".into()
            } else {
                text(&info.status)
            },
        ));
        let place = match whole.and_then(|w| w.origin) {
            Some(o) => {
                let at = self.w.add(format!(
                    "IFCCARTESIANPOINT(({},{},{}))",
                    real(o.x),
                    real(o.y),
                    real(o.z)
                ));
                let up = self.w.add("IFCDIRECTION((0.,0.,1.))");
                let (sin, cos) = o.turn.to_radians().sin_cos();
                let along = format!("IFCDIRECTION(({cos:.15},{sin:.15},0.))");
                let along = self.w.add(along);
                self.w
                    .add(format!("IFCAXIS2PLACEMENT3D({at},{up},{along})"))
            }
            None => world,
        };
        let place = self.w.add(format!("IFCLOCALPLACEMENT($,{place})"));
        // Only where somebody has said, and not the place taken without.
        let (now, usual) = (self.doc.energy(), EnergySettings::default());
        let at = match (now.latitude, now.longitude) == (usual.latitude, usual.longitude) {
            true => "$,$".into(),
            false => format!("{},{}", in_degrees(now.latitude), in_degrees(now.longitude)),
        };
        let from = whole.map(|w| &w.site);
        let root = self.known("site", 0, &own(from, "Site"), from);
        let site = self.w.add(format!(
            "IFCSITE({root},$,{place},$,$,.ELEMENT.,{at},$,$,$)"
        ));
        let place = self.w.add(format!("IFCLOCALPLACEMENT({place},{world})"));
        let from = whole.map(|w| &w.building);
        let root = self.known("building", 0, &own(from, name), from);
        let building = self
            .w
            .add(format!("IFCBUILDING({root},$,{place},$,$,.ELEMENT.,$,$,$)"));
        if let Some(whole) = whole {
            // lean: whether anything at all was edited is not looked into, so
            // quantities of the whole are left out.
            self.has(&whole.project.data, false, project);
            self.has(&whole.site.data, false, site);
            self.has(&whole.building.data, false, building);
        }
        self.aggregate("project", 0, project, &[site]);
        self.aggregate("site", 0, site, &[building]);

        let mut levels: Vec<_> = self.doc.levels().into_iter().collect();
        levels.sort_by(|a, b| {
            let height = |id: &ElementId| self.doc.elevation(*id).unwrap_or_default();
            height(a).total_cmp(&height(b))
        });
        for level in levels {
            let elevation = self.doc.elevation(level).unwrap_or_default();
            let point = self
                .w
                .add(format!("IFCCARTESIANPOINT((0.,0.,{}))", real(elevation)));
            let axes = self.w.add(format!("IFCAXIS2PLACEMENT3D({point},$,$)"));
            let placement = self.w.add(format!("IFCLOCALPLACEMENT({place},{axes})"));
            let from = self.doc.received(level);
            let root = self.known("storey", level.number(), &self.name(level), from);
            let storey = self.w.add(format!(
                "IFCBUILDINGSTOREY({root},$,{placement},$,$,.ELEMENT.,{})",
                real(elevation)
            ));
            if let Some(from) = from {
                self.has(&from.data, false, storey);
            }
            self.storeys.push((level, elevation, storey, placement));
        }
        if self.storeys.is_empty() {
            return;
        }
        let storeys: Vec<_> = self.storeys.iter().map(|s| s.2).collect();
        self.aggregate("building", 0, building, &storeys);
        self.grids();

        let model = self.model;
        for (id, wall) in model.walls() {
            self.wall(*id, wall);
        }
        for (id, slab) in model.slabs() {
            self.slab(*id, slab);
        }
        for (id, component) in model.components() {
            // Curtain walls, doors and windows are written with their walls.
            if component.category != Category::Walls && !component.category.is_hosted() {
                self.component(*id, component);
            }
        }
        for (id, room) in model.rooms() {
            if room.scheme.is_none() {
                self.room(*id);
            }
        }

        for (kind, walls) in std::mem::take(&mut self.layers) {
            self.layer_set(kind, &walls);
        }
        for (id, members) in std::mem::take(&mut self.systems) {
            let root = self.root("system", id.number(), &self.name(id));
            let name = text(&self.name(id));
            let system = self.w.add(format!(
                "IFCDISTRIBUTIONSYSTEM({root},$,{name},.NOTDEFINED.)"
            ));
            let root = self.root("in system", id.number(), "");
            self.w.add(format!(
                "IFCRELASSIGNSTOGROUP({root},{},$,{system})",
                list(members)
            ));
        }
        for (level, things) in std::mem::take(&mut self.contents) {
            let storey = self.storey(level).2;
            let root = self.root("contents", level.number(), "");
            self.w.add(format!(
                "IFCRELCONTAINEDINSPATIALSTRUCTURE({root},{},{storey})",
                list(things)
            ));
        }
        for (level, spaces) in std::mem::take(&mut self.spaces) {
            let storey = self.storey(level).2;
            self.aggregate("spaces", level.number(), storey, &spaces);
        }
        self.types_and_sets();
    }

    fn aggregate(&mut self, kind: &str, id: u64, whole: Ref, parts: &[Ref]) {
        let root = self.root(&format!("parts of {kind}"), id, "");
        self.w
            .add(format!("IFCRELAGGREGATES({root},{whole},{})", list(parts)));
    }

    fn storey(&self, level: ElementId) -> (ElementId, f64, Ref, Ref) {
        let mut storeys = self.storeys.iter();
        *storeys.find(|s| s.0 == level).unwrap_or(&self.storeys[0])
    }

    /// The highest level at or below an elevation, or failing that the lowest.
    fn level_at(&self, elevation: f64) -> ElementId {
        let below = self.storeys.iter().rev();
        let mut below = below.filter(|s| s.1 <= elevation + 1.0);
        below.next().unwrap_or(&self.storeys[0]).0
    }

    /// Adds an element to its storey, and gives it and its placement. `rest`
    /// follows its shape.
    fn element(
        &mut self,
        [kind, rest]: [&str; 2],
        id: ElementId,
        level: ElementId,
        bodies: &[(Body, Option<Color>)],
        axis: Option<Ref>,
        place: Option<Place>,
    ) -> (Ref, Ref) {
        let place = place.unwrap_or(Place {
            at: Point2::new(0.0, 0.0),
            elevation: self.storey(level).1,
            angle: 0.0,
        });
        // An assembly has only the shapes of its parts.
        let shape = (!bodies.is_empty()).then(|| self.shape(bodies, axis, place));
        self.shaped([kind, rest], id, level, shape, place)
    }

    /// Writes an element with a shape that has been written.
    fn shaped(
        &mut self,
        [kind, rest]: [&str; 2],
        id: ElementId,
        level: ElementId,
        shape: Option<Ref>,
        place: Place,
    ) -> (Ref, Ref) {
        let (_, elevation, _, storey) = self.storey(level);
        let shape = shape.map_or("$".into(), |s| s.to_string());
        let place = self.placement(storey, elevation, place);
        let names = self.doc.type_of(id).and_then(|t| {
            let family = self.doc.family_of(t)?;
            Ok(format!("{}:{}", self.name(family), self.name(t)))
        });
        let type_name = names.unwrap_or_default();
        let mark = self.doc.parameter(id, paramaxis_core::BuiltIn::Mark);
        let mark = match mark.ok().and_then(|p| p.value) {
            Some(Value::Text(mark)) if !mark.is_empty() => text(&mark),
            _ => "$".into(),
        };
        // What it is called goes with its type, so another type has another name.
        let from = self.doc.received(id);
        let kept = from.filter(|r| match r.made_as() {
            Some(ours) => self.doc.type_of(id) == Ok(ours),
            None => true,
        });
        let name = kept.and_then(|r| r.name.clone());
        let name = name.unwrap_or_else(|| type_name.clone());
        let called = match kept.filter(|r| r.name.is_some() || r.object_type.is_some()) {
            Some(kept) => or_none(kept.object_type.as_deref()),
            None => text(&type_name),
        };
        let root = self.known("element", id.number(), &name, from);
        let element = self.w.add(format!(
            "{kind}({root},{called},{place},{shape},{mark}{rest})"
        ));
        self.properties(id, element);
        self.typed(kind, id, element);
        let mut data = from.map_or(vec![], |r| r.data.clone());
        self.status(kind, id, element, &mut data);
        self.has(&data, self.is_as_it_was(id), element);
        (element, place)
    }

    fn placement(&mut self, storey: Ref, elevation: f64, place: Place) -> Ref {
        let Place { at, angle, .. } = place;
        let z = real(place.elevation - elevation);
        let origin = self.w.add(format!(
            "IFCCARTESIANPOINT(({},{},{z}))",
            real(at.x),
            real(at.y)
        ));
        let axes = if angle == 0.0 {
            format!("IFCAXIS2PLACEMENT3D({origin},$,$)")
        } else {
            let up = self.w.add("IFCDIRECTION((0.,0.,1.))");
            let (sin, cos) = angle.sin_cos();
            // Finer than lengths need, as any error grows with distance.
            let along = self
                .w
                .add(format!("IFCDIRECTION(({cos:.12},{sin:.12},0.))"));
            format!("IFCAXIS2PLACEMENT3D({origin},{up},{along})")
        };
        let axes = self.w.add(axes);
        self.w.add(format!("IFCLOCALPLACEMENT({storey},{axes})"))
    }

    fn contain(&mut self, level: ElementId, element: Ref) {
        self.contents.entry(level).or_default().push(element);
    }

    fn representation(&mut self, bodies: &[(Body, Option<Color>)], place: Place) -> Ref {
        let base = place.elevation;
        let own = |p: Point2| {
            let (x, y) = (p.x - place.at.x, p.y - place.at.y);
            let (sin, cos) = place.angle.sin_cos();
            Point2::new(x * cos + y * sin, y * cos - x * sin)
        };
        let own_loop = |l: &Loop| l.iter().map(|p| own(*p)).collect::<Loop>();
        // One representation cannot mix the two kinds.
        let meshed = bodies
            .iter()
            .any(|(b, _)| !matches!(b, Body::Extrusion { .. }));
        let items: Vec<_> = bodies
            .iter()
            .map(|(body, color)| {
                let item = match body {
                    Body::Extrusion {
                        outline,
                        holes,
                        low,
                        high,
                    } if meshed && holes.is_empty() => {
                        let mesh = upright(&own_loop(outline), [*low, *high], |_| 0.0);
                        self.mesh(&mesh, base)
                    }
                    Body::Extrusion {
                        outline,
                        holes,
                        low,
                        high,
                    } => {
                        let holes: Vec<_> = holes.iter().map(own_loop).collect();
                        self.extrusion(&own_loop(outline), &holes, low - base, high - low)
                    }
                    Body::Mesh { points, faces } => {
                        let points = points.iter().map(|[x, y, z]| {
                            let p = own(Point2::new(*x, *y));
                            [p.x, p.y, *z]
                        });
                        let mesh = Body::Mesh {
                            points: points.collect(),
                            faces: faces.clone(),
                        };
                        self.mesh(&mesh, base)
                    }
                    Body::Holed { points, faces } => {
                        let points = points.iter().map(|[x, y, z]| {
                            let p = own(Point2::new(*x, *y));
                            [p.x, p.y, *z]
                        });
                        self.faces(points.collect(), faces, base)
                    }
                };
                if let Some(color) = color {
                    let style = self.style(*color);
                    self.w.add(format!("IFCSTYLEDITEM({item},({style}),$)"));
                }
                item
            })
            .collect();
        let kind = if meshed { "Tessellation" } else { "SweptSolid" };
        self.w.add(format!(
            "IFCSHAPEREPRESENTATION({},'Body','{kind}',{})",
            self.body,
            list(items)
        ))
    }

    fn shape(&mut self, bodies: &[(Body, Option<Color>)], axis: Option<Ref>, place: Place) -> Ref {
        let body = self.representation(bodies, place);
        let representations = list(axis.into_iter().chain([body]));
        self.w
            .add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,{representations})"))
    }

    fn polyline(&mut self, points: &[Point2]) -> Ref {
        let points: Vec<_> = points
            .iter()
            .map(|p| self.w.add(format!("IFCCARTESIANPOINT({})", corner(*p))))
            .collect();
        // It ends where it starts.
        let closed = points.iter().chain(&points[..1]);
        self.w.add(format!("IFCPOLYLINE({})", list(closed)))
    }

    fn extrusion(&mut self, outline: &Loop, holes: &[Loop], low: f64, height: f64) -> Ref {
        let outer = self.polyline(outline);
        let profile = if holes.is_empty() {
            self.w
                .add(format!("IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,{outer})"))
        } else {
            let holes: Vec<_> = holes.iter().map(|h| self.polyline(h)).collect();
            self.w.add(format!(
                "IFCARBITRARYPROFILEDEFWITHVOIDS(.AREA.,$,{outer},{})",
                list(holes)
            ))
        };
        let origin = self
            .w
            .add(format!("IFCCARTESIANPOINT((0.,0.,{}))", real(low)));
        let axes = self.w.add(format!("IFCAXIS2PLACEMENT3D({origin},$,$)"));
        let up = self.w.add("IFCDIRECTION((0.,0.,1.))");
        self.w.add(format!(
            "IFCEXTRUDEDAREASOLID({profile},{axes},{up},{})",
            real(height)
        ))
    }

    fn mesh(&mut self, body: &Body, base: f64) -> Ref {
        let Body::Mesh { points, faces } = body else {
            unreachable!("only meshes are written as meshes");
        };
        let points = points
            .iter()
            .map(|[x, y, z]| format!("({},{},{})", real(*x), real(*y), real(z - base)));
        let points = self
            .w
            .add(format!("IFCCARTESIANPOINTLIST3D({})", list(points)));
        let faces: Vec<_> = faces
            .iter()
            .map(|f| {
                let corners = list(f.iter().map(|i| i + 1));
                self.w.add(format!("IFCINDEXEDPOLYGONALFACE({corners})"))
            })
            .collect();
        self.w.add(format!(
            "IFCPOLYGONALFACESET({points},.T.,{},$)",
            list(faces)
        ))
    }

    /// Faces that can have holes.
    fn faces(&mut self, points: Vec<[f64; 3]>, faces: &[Face], base: f64) -> Ref {
        let points = points
            .iter()
            .map(|[x, y, z]| format!("({},{},{})", real(*x), real(*y), real(z - base)));
        let points = list(points);
        let points = self.w.add(format!("IFCCARTESIANPOINTLIST3D({points})"));
        // It is closed if each edge is there once each way.
        let mut edges: HashMap<(u32, u32), i32> = HashMap::new();
        for l in faces.iter().flatten() {
            for (a, b) in l.iter().zip(l.iter().cycle().skip(1)) {
                let by = if a < b { 1 } else { -1 };
                *edges.entry((*a.min(b), *a.max(b))).or_default() += by;
            }
        }
        let closed = match edges.values().all(|n| *n == 0) {
            true => ".T.",
            false => ".F.",
        };
        let written = faces.iter().map(|face| {
            let mut loops = face.iter().map(|l| list(l.iter().map(|i| i + 1)));
            let outline = loops.next().unwrap_or_default();
            let holes = list(loops);
            match face.len() {
                1 => format!("IFCINDEXEDPOLYGONALFACE({outline})"),
                _ => format!("IFCINDEXEDPOLYGONALFACEWITHVOIDS({outline},{holes})"),
            }
        });
        let written: Vec<_> = written.collect();
        let written: Vec<_> = written.into_iter().map(|f| self.w.add(f)).collect();
        self.w.add(format!(
            "IFCPOLYGONALFACESET({points},{closed},{},$)",
            list(written)
        ))
    }

    /// The shape of something that came from another file and has not been
    /// edited, as it was described there. Those that are alike share it.
    fn as_received(&mut self, id: ElementId) -> Option<Ref> {
        let doc = self.doc;
        let kind = doc.type_of(id).ok()?;
        let (_, _, _, mirrored) = doc.component_place(id)?;
        let received = doc.received(id).filter(|_| !mirrored)?;
        let is_column = doc.category(id) == Ok(Category::Columns);
        let for_show = is_column && self.is_load_bearing(id) != Some(true);
        let mut items = vec![];
        let described = received.shape.as_ref().filter(|shape| {
            let (measured, colors) = self.built.entry(kind).or_insert_with(|| {
                let parts = doc.prisms(kind, None, 0.0).unwrap_or_default();
                (measure_parts(&parts), colors(&parts))
            });
            // Columns for show that are plain are written with an outline of their
            // own, for what Revit does with them.
            let mut items = shape.parts.iter();
            let mut items = items.by_ref().filter_map(|(id, _)| doc.received_shape(*id));
            let is_plain = for_show && !items.any(|i| i.iter().any(|(i, _)| has_curves(i)));
            !is_plain
                && shape.kind == kind
                && *colors == shape.colors
                && is_same(measured, &shape.measured)
        });
        match described {
            Some(shape) => {
                for (kept, frame) in &shape.parts {
                    for map in self.described(*kept, shape.colors.first().copied())? {
                        items.push(self.mapped(map, frame));
                    }
                }
            }
            None => {
                received.class.as_ref().filter(|_| !is_column)?;
                let map = match self.maps.get(&(kind, None)) {
                    Some(maps) => maps[0],
                    None => {
                        // Each can be another size.
                        let family = doc.family_of(kind).ok()?;
                        let mut own = doc.family_parameters(family).into_iter();
                        if own.any(|p| doc.parameter_scope(p) == Ok(ParameterScope::Instance)) {
                            return None;
                        }
                        let mut parts = doc.prisms(kind, None, 0.0).ok()?;
                        parts.retain(|p| p.levels.has(DetailLevel::Fine));
                        if parts.is_empty() {
                            return None;
                        }
                        let start = Place {
                            at: Point2::new(0.0, 0.0),
                            elevation: 0.0,
                            angle: 0.0,
                        };
                        let bodies: Vec<_> = parts.iter().map(body).collect();
                        let shape = self.representation(&bodies, start);
                        let map = self.map(shape);
                        self.maps.insert((kind, None), vec![map]);
                        map
                    }
                };
                items.push(self.mapped(map, &UNMOVED));
            }
        }
        Some(self.mapped_shape(items))
    }

    /// The shape of something made of what others share.
    fn mapped_shape(&mut self, items: Vec<Ref>) -> Ref {
        let shape = self.w.add(format!(
            "IFCSHAPEREPRESENTATION({},'Body','MappedRepresentation',{})",
            self.body,
            list(items)
        ));
        self.w
            .add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,({shape}))"))
    }

    /// Something for others to stand for.
    fn map(&mut self, shape: Ref) -> Ref {
        let origin = self.w.add_once("IFCCARTESIANPOINT((0.,0.,0.))".into());
        let axes = self
            .w
            .add_once(format!("IFCAXIS2PLACEMENT3D({origin},$,$)"));
        self.w.add(format!("IFCREPRESENTATIONMAP({axes},{shape})"))
    }

    fn mapped(&mut self, map: Ref, frame: &[f64; 12]) -> Ref {
        let point = list(frame[9..].iter().map(|v| real(*v)));
        let origin = self.w.add_once(format!("IFCCARTESIANPOINT({point})"));
        let size = frame[0].hypot(frame[1]).hypot(frame[2]);
        let to = match frame[..9] == UNMOVED[..9] {
            true => format!("IFCCARTESIANTRANSFORMATIONOPERATOR3D($,$,{origin},$,$)"),
            false => {
                let [x, y, z] = [0, 3, 6].map(|i| {
                    let along = frame[i..i + 3].iter().map(|v| format!("{:.12}", v / size));
                    self.w.add_once(format!("IFCDIRECTION({})", list(along)))
                });
                let size = format!("{size:.9}");
                format!("IFCCARTESIANTRANSFORMATIONOPERATOR3D({x},{y},{origin},{size},{z})")
            }
        };
        let to = self.w.add_once(to);
        self.w.add(format!("IFCMAPPEDITEM({map},{to})"))
    }

    /// What was received of a shape, for others to stand for. One representation
    /// cannot mix different kinds of item, so there can be several.
    fn described(&mut self, kept: ElementId, other: Option<Color>) -> Option<Vec<Ref>> {
        let all = self.doc.received_shape(kept)?;
        let other = other.filter(|_| all.iter().any(|(_, color)| color.is_none()));
        let key = (kept, other.map(|c| [c.r, c.g, c.b]));
        if let Some(maps) = self.maps.get(&key) {
            return Some(maps.clone());
        }
        let mut kinds: BTreeMap<&str, Vec<Ref>> = BTreeMap::new();
        for (item, color) in all {
            let Item::Thing(kind, _) = item else {
                return None;
            };
            let called = match kind.as_str() {
                "IFCEXTRUDEDAREASOLID" | "IFCREVOLVEDAREASOLID" => "SweptSolid",
                "IFCSURFACECURVESWEPTAREASOLID" => "AdvancedSweptSolid",
                "IFCSWEPTDISKSOLID" | "IFCSWEPTDISKSOLIDPOLYGONAL" => "AdvancedSweptSolid",
                "IFCBOOLEANCLIPPINGRESULT" => "Clipping",
                "IFCBOOLEANRESULT" | "IFCCSGSOLID" | "IFCBLOCK" => "CSG",
                "IFCADVANCEDBREP" => "AdvancedBrep",
                "IFCFACETEDBREP" => "Brep",
                "IFCPOLYGONALFACESET" | "IFCTRIANGULATEDFACESET" => "Tessellation",
                _ => "SurfaceModel",
            };
            let written = write_whole(&mut self.w, item);
            if let Some(color) = color.or(other) {
                let style = self.style(color);
                self.w.add(format!("IFCSTYLEDITEM({written},({style}),$)"));
            }
            kinds.entry(called).or_default().push(written);
        }
        let mut maps = vec![];
        for (kind, items) in kinds {
            let shape = self.w.add(format!(
                "IFCSHAPEREPRESENTATION({},'Body','{kind}',{})",
                self.body,
                list(items)
            ));
            maps.push(self.map(shape));
        }
        self.maps.insert(key, maps.clone());
        Some(maps)
    }

    fn style(&mut self, color: Color) -> Ref {
        let key = [color.r, color.g, color.b];
        if let Some(style) = self.styles.get(&key) {
            return *style;
        }
        let [r, g, b] = key.map(|v| real(f64::from(v) / 255.0));
        let color = self.w.add(format!("IFCCOLOURRGB($,{r},{g},{b})"));
        let shading = self.w.add(format!("IFCSURFACESTYLESHADING({color},0.)"));
        let style = self.w.add(format!("IFCSURFACESTYLE($,.BOTH.,({shading}))"));
        self.styles.insert(key, style);
        style
    }

    /// What Properties shows for an element, as a set of its own.
    fn properties(&mut self, id: ElementId, element: Ref) {
        let parameters = self
            .doc
            .common_parameters(&BTreeSet::from([id]), Some(self.model));
        let mut written = vec![];
        for p in parameters.unwrap_or_default() {
            let value = match p.value {
                Some(Value::Length(v)) => format!("IFCLENGTHMEASURE({})", real(v)),
                Some(Value::Area(v)) => format!("IFCAREAMEASURE({})", real(v / 1e6)),
                Some(Value::Volume(v)) => format!("IFCVOLUMEMEASURE({})", real(v / 1e9)),
                Some(Value::Angle(v)) => format!("IFCPLANEANGLEMEASURE({})", real(v)),
                Some(Value::Number(v) | Value::Currency(v)) => format!("IFCREAL({})", real(v)),
                Some(Value::Integer(v)) => format!("IFCINTEGER({v})"),
                Some(Value::YesNo(v)) => {
                    format!("IFCBOOLEAN({})", if v { ".T." } else { ".F." })
                }
                Some(Value::Text(v) | Value::Url(v) | Value::Choice(v)) if !v.is_empty() => {
                    format!("IFCTEXT({})", text(&v))
                }
                Some(Value::Element(Some(v)) | Value::Material(Some(v))) => {
                    format!("IFCLABEL({})", text(&self.name(v)))
                }
                _ => continue,
            };
            let name = text(&p.name);
            let property = format!("IFCPROPERTYSINGLEVALUE({name},$,{value},$)");
            written.push(self.w.add(property));
        }
        if written.is_empty() {
            return;
        }
        let root = self.root("properties", id.number(), OWN_SET);
        let set = self
            .w
            .add(format!("IFCPROPERTYSET({root},{})", list(written)));
        let root = self.root("has properties", id.number(), "");
        self.w.add(format!(
            "IFCRELDEFINESBYPROPERTIES({root},({element}),{set})"
        ));
    }

    /// Whether a column holds anything up, if that is known of it or its type.
    /// Without this Revit takes it for part of the walls that it touches, and
    /// they cut it.
    fn is_load_bearing(&self, id: ElementId) -> Option<bool> {
        if self.doc.category(id) == Ok(Category::StructuralColumns) {
            return Some(true);
        }
        let own = [Some(id), self.doc.type_of(id).ok()].into_iter().flatten();
        let mut values = own.filter_map(|of| {
            let all = self.doc.common_parameters(&BTreeSet::from([of]), None);
            let mut all = all.ok()?.into_iter();
            all.find(|p| p.name == LOAD_BEARING)?.value
        });
        values.find_map(|value| match value {
            Value::YesNo(is) => Some(is),
            _ => None,
        })
    }

    /// Whether it is new, was there before or is taken down, and whether a
    /// column is load-bearing, in the set that other programs look for that in.
    /// If that set came with it, this goes in there, and it is taken off `data`
    /// if it had to change.
    fn status(&mut self, kind: &str, id: ElementId, element: Ref, data: &mut Vec<ElementId>) {
        let Some(set) = status_set(kind) else {
            return;
        };
        let property = |kind: &str, name: &str, value: Item| {
            let start = [Item::Text(name.into()), Item::Missing, value, Item::Missing];
            Item::Thing(kind.into(), start.into())
        };
        let came = self.doc.received(id).is_some();
        let is_set = |d: &ElementId| {
            let item = self.doc.received_data(*d);
            item.is_some_and(|i| i.is("IFCPROPERTYSET") && i.name() == set)
        };
        let theirs = data.iter().position(is_set);
        let old = theirs.and_then(|i| self.doc.received_data(data[i]));
        let mut members = old.map_or(vec![], |o| o.members().to_vec());
        let mut has_changed = false;
        let mut say = |new: Item, is_usual: bool| {
            let there = members.iter_mut().find(|m| m.name() == new.name());
            match there {
                Some(there) if there.shown() == new.shown() => {}
                Some(there) => (*there, has_changed) = (new, true),
                // Something that came without it is as it was without saying so.
                None if came && is_usual => {}
                None => {
                    members.push(new);
                    has_changed = true;
                }
            }
        };
        if let Some(status) = self.model.status_of(self.doc, id) {
            let word = STATUSES.iter().find(|(s, _)| *s == status);
            let word = word.map_or("NOTKNOWN", |(_, word)| word);
            let word = Item::Typed("IFCLABEL".into(), vec![Item::Text(word.into())]);
            let value = property(
                "IFCPROPERTYENUMERATEDVALUE",
                "Status",
                Item::List(vec![word]),
            );
            say(value, status == PhaseStatus::New);
        }
        if kind == "IFCCOLUMN"
            && let Some(is) = self.is_load_bearing(id)
        {
            let is = Item::Word(if is { "T" } else { "F" }.into());
            let is = Item::Typed("IFCBOOLEAN".into(), vec![is]);
            say(property("IFCPROPERTYSINGLEVALUE", "LoadBearing", is), false);
        }
        if !has_changed {
            return;
        }
        if let Some(i) = theirs {
            data.remove(i);
        }
        let about = match old {
            Some(Item::Thing(_, values)) => values.get(1).cloned(),
            _ => None,
        };
        let new = Item::Thing(
            "IFCPROPERTYSET".into(),
            vec![
                Item::Text(set.into()),
                about.unwrap_or(Item::Missing),
                Item::List(members),
            ],
        );
        let root = format!("{},{}", self.guid("status", id.number()), self.history);
        let set = write_item(&mut self.w, &new, Some(&root));
        let root = self.root("has status", id.number(), "");
        self.w.add(format!(
            "IFCRELDEFINESBYPROPERTIES({root},({element}),{set})"
        ));
    }

    /// Grid lines, which the format wants in at least two sets.
    fn grids(&mut self) {
        let mut sets = [vec![], vec![]];
        let mut first = None;
        let grids: BTreeSet<_> = self.doc.grids().into_iter().map(|(id, _)| id).collect();
        for id in grids {
            let parts = self.doc.grid_parts(id).unwrap_or_default();
            let Some(line) = parts.first() else { continue };
            let (x, y) = line.direction_at(0.0);
            let (a, b) = *first.get_or_insert((x, y));
            let across = (a * x + b * y).abs() < 0.7;
            sets[usize::from(across)].push((id, parts));
        }
        if sets[1].is_empty() {
            let spare = if sets[0].len() > 1 {
                sets[0].pop()
            } else {
                None
            };
            sets[1].extend(spare);
        }
        if sets[1].is_empty() {
            return;
        }
        let mut curves = vec![];
        let sets = sets.map(|set| {
            let axes = set.into_iter().map(|(id, parts)| {
                let curve = self.lines(&parts);
                curves.push(curve);
                let name = text(&self.name(id));
                self.w.add(format!("IFCGRIDAXIS({name},{curve},.T.)"))
            });
            list(axes.collect::<Vec<_>>())
        });
        let (level, elevation, _, storey) = self.storeys[0];
        let place = Place {
            at: Point2::new(0.0, 0.0),
            elevation,
            angle: 0.0,
        };
        let place = self.placement(storey, elevation, place);
        let items = self
            .w
            .add(format!("IFCGEOMETRICCURVESET({})", list(curves)));
        let shape = self.w.add(format!(
            "IFCSHAPEREPRESENTATION({},'FootPrint','GeometricCurveSet',({items}))",
            self.axis
        ));
        let shape = self
            .w
            .add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,({shape}))"));
        let from = self.doc.grids().into_iter();
        let mut from = from.filter_map(|(id, _)| self.doc.received(id));
        let from = from.find(|r| r.global_id.is_some());
        let name = from.and_then(|r| r.name.clone());
        let root = self.known("grid", 0, name.as_deref().unwrap_or("Grid"), from);
        let [u, v] = sets;
        let grid = self
            .w
            .add(format!("IFCGRID({root},$,{place},{shape},{u},{v},$,$)"));
        if let Some(from) = from {
            self.has(&from.data, false, grid);
        }
        self.contain(level, grid);
    }

    // ---- Elements ----

    fn wall(&mut self, id: ElementId, wall: &WallShape) {
        let g = &wall.geometry;
        let level = self.level_at(g.base_elevation);
        let axis = self.wall_axis(g.centerline);
        if wall.is_in_parts() {
            let model = self.model;
            let parts = model.components().get(&id).map(bodies);
            let parts = parts.unwrap_or_default();
            if !parts.is_empty() {
                let (element, _) = self.element(
                    match wall.curtain.is_some() {
                        true => ["IFCCURTAINWALL", ",.NOTDEFINED."],
                        false => ["IFCWALL", ",.NOTDEFINED."],
                    },
                    id,
                    level,
                    &parts,
                    Some(axis),
                    None,
                );
                self.contain(level, element);
            }
            // Its body has the holes already, so there is nothing to cut.
            for o in wall.openings().iter().filter(|o| o.design.is_some()) {
                self.filling(wall, o, level);
            }
            return;
        }
        let flat = wall.has_level_top() && !wall.has_sloping_foot();
        let courses = wall.courses();
        let parts = if flat && !wall.is_crossed() && courses.is_none() {
            vec![(
                Body::Extrusion {
                    outline: anticlockwise(wall.outline()),
                    holes: vec![],
                    low: g.base_elevation,
                    high: g.top_elevation,
                },
                None,
            )]
        } else {
            // Under a roof, crossed by another wall or with reveals, as the pieces
            // between openings, changes of slope and of thickness, and the other wall.
            let pieces: Vec<_> = match &courses {
                Some(courses) => courses.iter().flat_map(WallShape::pieces).collect(),
                None => wall.pieces(),
            };
            let pieces = pieces.iter().flat_map(|piece| {
                piece.solid.iter().map(|(low, high)| {
                    let (lower, upper) = (piece.lower(*low), piece.upper(*high));
                    let outline = piece.outline();
                    let far = 1..=piece.far.len();
                    let heights = (0..outline.len()).map(|i| {
                        let end = usize::from(far.contains(&i));
                        [lower[end], upper[end]]
                    });
                    (between(&outline, &heights.collect::<Vec<_>>()), None)
                })
            });
            pieces.collect()
        };
        let (element, _) = self.element(
            ["IFCWALL", ",.STANDARD."],
            id,
            level,
            &parts,
            Some(axis),
            None,
        );
        self.contain(level, element);
        if let Ok(kind) = self.doc.type_of(id) {
            self.layers.entry(kind).or_default().push(element);
        }
        for opening in wall.openings() {
            self.opening(wall, element, opening, level);
        }
    }

    /// A line in plan, with a curved one as a true arc.
    fn line(&mut self, line: Line2) -> Ref {
        if line.is_arc() {
            let points = [line.start, line.at(line.length() / 2.0), line.end].map(corner);
            let points = self
                .w
                .add(format!("IFCCARTESIANPOINTLIST2D({})", list(points)));
            self.w.add(format!(
                "IFCINDEXEDPOLYCURVE({points},(IFCARCINDEX((1,2,3))),.F.)"
            ))
        } else {
            let ends = [line.start, line.end]
                .map(|p| self.w.add(format!("IFCCARTESIANPOINT({})", corner(p))));
            self.w.add(format!("IFCPOLYLINE({})", list(ends)))
        }
    }

    /// Lines and arcs that follow on from each other, as one curve.
    fn lines(&mut self, parts: &[Line2]) -> Ref {
        if let [line] = parts {
            return self.line(*line);
        }
        let mut points = vec![corner(parts[0].start)];
        let mut segments = vec![];
        for part in parts {
            let from = points.len();
            if part.is_arc() {
                points.push(corner(part.at(part.length() / 2.0)));
                segments.push(format!("IFCARCINDEX(({from},{},{}))", from + 1, from + 2));
            } else {
                segments.push(format!("IFCLINEINDEX(({from},{}))", from + 1));
            }
            points.push(corner(part.end));
        }
        let points = self
            .w
            .add(format!("IFCCARTESIANPOINTLIST2D({})", list(points)));
        self.w.add(format!(
            "IFCINDEXEDPOLYCURVE({points},{},.F.)",
            list(segments)
        ))
    }

    fn wall_axis(&mut self, line: Line2) -> Ref {
        let curve = self.line(line);
        self.w.add(format!(
            "IFCSHAPEREPRESENTATION({},'Axis','Curve2D',({curve}))",
            self.axis
        ))
    }

    /// Where an opening is: at one jamb, with y towards the side it opens on.
    /// Seen looking that way, hinges at x = 0 are on the left.
    fn jamb(wall: &WallShape, o: &WallOpening) -> Place {
        let line = wall.geometry.centerline;
        let (from, to) = match o.opens_out {
            true => (o.from, o.to),
            false => (o.to, o.from),
        };
        let (a, b) = (line.at(from), line.at(to));
        Place {
            at: a,
            elevation: o.bottom,
            angle: (b.y - a.y).atan2(b.x - a.x),
        }
    }

    fn opening(&mut self, wall: &WallShape, host: Ref, o: &WallOpening, level: ElementId) {
        let ends = [o.from, o.to].map(|x| wall.across(x));
        let hole = anticlockwise(vec![ends[0][0], ends[1][0], ends[1][1], ends[0][1]]);
        let body = |low, high| Body::Extrusion {
            outline: hole.clone(),
            holes: vec![],
            low,
            high,
        };
        let (_, elevation, _, storey) = self.storey(level);
        let frame = Self::jamb(wall, o);
        let shape = self.shape(&[(body(o.bottom, o.top), None)], None, frame);
        let place = self.placement(storey, elevation, frame);
        let from = self.doc.received(o.id).and_then(|r| r.opening.as_deref());
        let name = from.and_then(|r| r.name.clone());
        let name = name.unwrap_or_else(|| "Opening".into());
        let root = self.known("hole", o.id.number(), &name, from);
        let hole = self.w.add(format!(
            "IFCOPENINGELEMENT({root},$,{place},{shape},$,.OPENING.)"
        ));
        if let Some(from) = from {
            self.has(&from.data, self.is_as_it_was(o.id), hole);
        }
        let root = self.root("cuts", o.id.number(), "");
        self.w
            .add(format!("IFCRELVOIDSELEMENT({root},{host},{hole})"));
        if let Some(filling) = self.filling(wall, o, level) {
            let root = self.root("fills", o.id.number(), "");
            self.w
                .add(format!("IFCRELFILLSELEMENT({root},{hole},{filling})"));
        }
    }

    /// What is in an opening, if anything.
    fn filling(&mut self, wall: &WallShape, o: &WallOpening, level: ElementId) -> Option<Ref> {
        let design = o.design?;
        let frame = Self::jamb(wall, o);
        let left = o.opens_out != o.hinge_far;
        let model = self.model;
        let own = model.components().get(&o.id).map(bodies);
        let parts = own.unwrap_or_else(|| built(wall, o));
        let size = format!("{},{}", real(o.top - o.bottom), real(o.to - o.from));
        let (kind, rest) = if o.category == Category::Doors {
            let swing = match (design, left) {
                (Design::SingleDoor | Design::GlazedDoor, true) => ".SINGLE_SWING_LEFT.",
                (Design::SingleDoor | Design::GlazedDoor, false) => ".SINGLE_SWING_RIGHT.",
                (Design::DoubleDoor | Design::GlazedDoubleDoor, _) => ".DOUBLE_DOOR_SINGLE_SWING.",
                (Design::SlidingDoor | Design::PocketDoor, true) => ".SLIDING_TO_LEFT.",
                (Design::SlidingDoor | Design::PocketDoor, false) => ".SLIDING_TO_RIGHT.",
                (Design::FoldingDoor, true) => ".FOLDING_TO_LEFT.",
                (Design::FoldingDoor, false) => ".FOLDING_TO_RIGHT.",
                (Design::GarageDoor, _) => ".ROLLINGUP.",
                _ => ".NOTDEFINED.",
            };
            ("IFCDOOR", format!(",{size},.DOOR.,{swing},$"))
        } else {
            let panels = match design {
                Design::SlidingWindow | Design::DoubleCasementWindow => ".DOUBLE_PANEL_VERTICAL.",
                Design::SashWindow => ".DOUBLE_PANEL_HORIZONTAL.",
                _ => ".SINGLE_PANEL.",
            };
            ("IFCWINDOW", format!(",{size},.WINDOW.,{panels},$"))
        };
        let (filling, _) = self.element([kind, &rest], o.id, level, &parts, None, Some(frame));
        self.contain(level, filling);
        Some(filling)
    }

    /// The layers that walls of one type are made of, from the exterior in.
    fn layer_set(&mut self, kind: ElementId, walls: &[Ref]) {
        let Ok(structure) = self.doc.structure(kind) else {
            return;
        };
        let layers = structure.exterior().iter();
        let layers: Vec<_> = layers
            .chain(structure.core())
            .chain(structure.interior())
            .filter(|l| l.thickness > 0.0)
            .map(|l| (l.thickness, l.material))
            .collect();
        let layers: Vec<_> = layers
            .into_iter()
            .map(|(thickness, material)| {
                let name = material.map_or(UNSPECIFIED.into(), |m| self.name(m));
                let material = self.w.add(format!("IFCMATERIAL({},$,$)", text(&name)));
                self.w.add(format!(
                    "IFCMATERIALLAYER({material},{},$,$,$,$,$)",
                    real(thickness)
                ))
            })
            .collect();
        let half = structure.width() / 2.0;
        let name = text(&self.name(kind));
        let set = self
            .w
            .add(format!("IFCMATERIALLAYERSET({},{name},$)", list(layers)));
        let usage = self.w.add(format!(
            "IFCMATERIALLAYERSETUSAGE({set},.AXIS2.,.NEGATIVE.,{},$)",
            real(half)
        ));
        let root = self.root("layers", kind.number(), "");
        self.w.add(format!(
            "IFCRELASSOCIATESMATERIAL({root},{},{usage})",
            list(walls)
        ));
    }

    fn slab(&mut self, id: ElementId, slab: &SlabShape) {
        let level = self.doc.slab_level(id).unwrap_or(self.storeys[0].0);
        let parts: Vec<_> = if slab.faces.is_empty() {
            let solid = |r: &Region<'_>| Body::Extrusion {
                outline: anticlockwise(r.outline.to_vec()),
                holes: r.holes.iter().map(|h| anticlockwise(h.to_vec())).collect(),
                low: slab.bottom,
                high: slab.top,
            };
            slab.regions().iter().map(|r| (solid(r), None)).collect()
        } else {
            vec![(sloping(slab), None)]
        };
        if parts.is_empty() {
            return;
        }
        let (kind, rest) = match slab.category {
            Category::Floors => ("IFCSLAB", ",.FLOOR."),
            Category::Ceilings => ("IFCCOVERING", ",.CEILING."),
            // The format has no word of its own for these, so the type says it.
            Category::Soffits => ("IFCCOVERING", ",.USERDEFINED."),
            _ => ("IFCROOF", ",.NOTDEFINED."),
        };
        let (element, _) = self.element([kind, rest], id, level, &parts, None, None);
        self.contain(level, element);
    }

    fn component(&mut self, id: ElementId, component: &ComponentShape) {
        let category = component.category;
        let prisms: Vec<_> = component.real_parts().collect();
        // Other projects are for their own files.
        // Reveals are part of the shape of their walls.
        if prisms.is_empty() || matches!(category, Category::Links | Category::WallReveals) {
            return;
        }
        let (kind, rest) = match category {
            Category::Columns | Category::StructuralColumns => ("IFCCOLUMN", ",.COLUMN."),
            Category::StructuralFraming => ("IFCBEAM", ",.BEAM."),
            Category::Trusses => ("IFCELEMENTASSEMBLY", ",$,.TRUSS."),
            Category::BeamSystems => ("IFCELEMENTASSEMBLY", ",$,.BEAM_GRID."),
            Category::Foundations => ("IFCFOOTING", ",.NOTDEFINED."),
            Category::Rebar => ("IFCREINFORCINGBAR", ",$,$,$,$,.NOTDEFINED.,$"),
            Category::Connections => ("IFCDISCRETEACCESSORY", ",.NOTDEFINED."),
            Category::Stairs => ("IFCSTAIR", ",.NOTDEFINED."),
            Category::Ramps => ("IFCRAMP", ",.NOTDEFINED."),
            Category::Railings => ("IFCRAILING", ",.NOTDEFINED."),
            Category::WallSweeps => ("IFCCOVERING", ",.MOLDING."),
            Category::Fascias => ("IFCMEMBER", ",.NOTDEFINED."),
            Category::Gutters => ("IFCPIPESEGMENT", ",.GUTTER."),
            Category::Furniture | Category::Casework => ("IFCFURNITURE", ",.NOTDEFINED."),
            Category::Ducts => ("IFCDUCTSEGMENT", ",.RIGIDSEGMENT."),
            Category::Pipes => ("IFCPIPESEGMENT", ",.RIGIDSEGMENT."),
            Category::CableTrays => ("IFCCABLECARRIERSEGMENT", ",.CABLETRAYSEGMENT."),
            Category::Conduits => ("IFCCABLECARRIERSEGMENT", ",.CONDUITSEGMENT."),
            Category::AirTerminals => ("IFCAIRTERMINAL", ",.NOTDEFINED."),
            Category::MechanicalEquipment => ("IFCUNITARYEQUIPMENT", ",.NOTDEFINED."),
            Category::PlumbingEquipment => ("IFCTANK", ",.NOTDEFINED."),
            Category::Sprinklers => ("IFCFIRESUPPRESSIONTERMINAL", ",.SPRINKLER."),
            Category::ElectricalEquipment => {
                ("IFCELECTRICDISTRIBUTIONBOARD", ",.DISTRIBUTIONBOARD.")
            }
            Category::ElectricalFixtures => ("IFCOUTLET", ",.NOTDEFINED."),
            Category::PlumbingFixtures => ("IFCSANITARYTERMINAL", ",.NOTDEFINED."),
            Category::LightingFixtures => ("IFCLIGHTFIXTURE", ",.NOTDEFINED."),
            Category::Topography => ("IFCGEOGRAPHICELEMENT", ",.TERRAIN."),
            Category::Planting => ("IFCGEOGRAPHICELEMENT", ",.NOTDEFINED."),
            _ => ("IFCBUILDINGELEMENTPROXY", ",.NOTDEFINED."),
        };
        // Once it is made from another family it is what that says.
        let family = |of: ElementId| self.doc.family_of(of).ok();
        let from = self.doc.received(id).filter(|r| {
            let now = self.doc.type_of(id).ok();
            r.made_as()
                .is_none_or(|m| Some(m) == now || now.and_then(family) == family(m))
        });
        let class = from.and_then(|r| r.class.as_ref());
        let class = match class {
            Some(Item::Thing(kind, values)) => {
                let values = values.iter().map(|v| write_item(&mut self.w, v, None));
                Some((kind.as_str(), values.map(|v| format!(",{v}")).collect()))
            }
            _ => None,
        };
        let (kind, rest): (&str, String) = class.unwrap_or((kind, rest.into()));
        let rest = rest.as_str();
        let low = prisms.iter().map(|p| p.extent().0);
        let low = low.fold(f64::INFINITY, f64::min);
        let level = self.level_at(low);
        let rotation = self.doc.parameter(id, paramaxis_core::BuiltIn::Rotation);
        let place = Place {
            at: component.position,
            elevation: low,
            angle: match rotation.ok().and_then(|p| p.value) {
                Some(Value::Angle(angle)) => angle,
                _ => 0.0,
            },
        };
        if let Some(shape) = self.as_received(id)
            && let Some((at, elevation, angle, _)) = self.doc.component_place(id)
        {
            let place = Place {
                at,
                elevation,
                angle,
            };
            // Some programs only show the parts of an assembly.
            let is_whole = kind == "IFCELEMENTASSEMBLY";
            let own = (!is_whole).then_some(shape);
            let (element, there) = self.shaped([kind, rest], id, level, own, place);
            if is_whole {
                let start = Place {
                    at: Point2::new(0.0, 0.0),
                    elevation: 0.0,
                    angle: 0.0,
                };
                let there = self.placement(there, 0.0, start);
                let root = self.root("shape of", id.number(), "");
                let part = format!("IFCMEMBER({root},$,{there},{shape},$,.NOTDEFINED.)");
                let part = self.w.add(part);
                self.aggregate("assembly", id.number(), element, &[part]);
            }
            self.made_of(id, element);
            if let Some(system) = self.doc.system_of(id) {
                self.systems.entry(system).or_default().push(element);
            }
            self.contain(level, element);
            return;
        }
        let mut bodies = bodies(component);
        if kind == "IFCCOLUMN" && self.is_load_bearing(id) != Some(true) {
            // Revit makes one family of all columns with the same outline, and puts
            // them all with the structural ones if any is. A point half way along a
            // side keeps these apart, and leaves the shape as it is.
            for (body, _) in &mut bodies {
                if let Body::Extrusion { outline, .. } = body {
                    // Not the first, as families can have corners on top of each other.
                    let next = outline.iter().cycle().skip(1);
                    let sides = outline.iter().zip(next).map(|(a, b)| Line2::new(*a, *b));
                    let longest = sides
                        .enumerate()
                        .max_by(|(_, a), (_, b)| a.length().total_cmp(&b.length()));
                    if let Some((i, side)) = longest {
                        outline.insert(i + 1, side.at(side.length() / 2.0));
                    }
                }
            }
        }
        let members = self.doc.members_of(id);
        // Some programs only show the parts of an assembly, and not a shape of its own.
        let own = if members.is_empty() { &bodies[..] } else { &[] };
        let (element, at) = self.element([kind, rest], id, level, own, None, Some(place));
        self.members(id, (element, at), &bodies, &members, place);
        self.made_of(id, element);
        if let Some(system) = self.doc.system_of(id) {
            self.systems.entry(system).or_default().push(element);
        }
        self.contain(level, element);
    }

    /// Says what materials a block came with, and that its type did.
    fn made_of(&mut self, id: ElementId, element: Ref) {
        let material = self.doc.received(id).and_then(|r| r.material);
        if let Some(material) = material {
            self.materials.entry(material).or_default().push(element);
        }
        let of = self.doc.received_type_of(id).map(|(theirs, _)| theirs);
        self.block_types.extend(of);
    }

    /// Writes what an assembly is made of.
    fn members(
        &mut self,
        id: ElementId,
        (whole, whole_at): (Ref, Ref),
        mut bodies: &[(Body, Option<Color>)],
        members: &[(usize, bool)],
        place: Place,
    ) {
        if members.is_empty() {
            return;
        }
        let start = Place {
            at: Point2::new(0.0, 0.0),
            elevation: 0.0,
            angle: 0.0,
        };
        let at = self.placement(whole_at, 0.0, start);
        let mut parts = vec![];
        for (i, (count, is_chord)) in members.iter().enumerate() {
            let (own, rest) = bodies.split_at((*count).min(bodies.len()));
            bodies = rest;
            if own.is_empty() {
                break;
            }
            let shape = self.shape(own, None, place);
            let kind = match (self.doc.category(id), is_chord) {
                (Ok(Category::BeamSystems), _) => "IFCBEAM",
                _ => "IFCMEMBER",
            };
            let (name, word) = match (kind, is_chord) {
                ("IFCBEAM", _) => ("Joist", "JOIST"),
                (_, true) => ("Chord", "CHORD"),
                _ => ("Web", "MEMBER"),
            };
            let root = self.root(&format!("member {i} of"), id.number(), name);
            let part = format!("{kind}({root},$,{at},{shape},$,.{word}.)");
            parts.push(self.w.add(part));
        }
        if !parts.is_empty() {
            self.aggregate("assembly", id.number(), whole, &parts);
        }
    }

    fn room(&mut self, id: ElementId) {
        let model = self.model;
        let room = &model.rooms()[&id];
        let (level, elevation, _, storey) = self.storey(room.level);
        let place = Place {
            at: Point2::new(0.0, 0.0),
            elevation,
            angle: 0.0,
        };
        let shape = match (self.room_as_received(room), room.enclosure()) {
            (Some(shape), _) => shape,
            (None, Some(space)) => self.room_shape(room, space, place),
            (None, None) => return,
        };
        let place = self.placement(storey, elevation, place);
        let from = self.doc.received(id);
        let root = self.known("element", id.number(), &room.number, from);
        let element = self.w.add(format!(
            "IFCSPACE({root},$,{place},{shape},{},.ELEMENT.,.INTERNAL.,$)",
            text(&room.name)
        ));
        self.properties(id, element);
        if let Some(from) = from {
            self.typed("IFCSPACE", id, element);
            self.has(&from.data, self.is_as_it_was(id), element);
        }
        self.spaces.entry(level).or_default().push(element);
    }

    /// The shape that a room came with, unless it or what is round it was edited.
    fn room_as_received(&mut self, room: &RoomShape) -> Option<Ref> {
        let shape = self.doc.received(room.id)?.shape.as_ref()?;
        let is_same = match room.enclosure() {
            Some(_) => {
                let [x, y, ..] = shape.measured;
                let moved = (room.position.x - x).hypot(room.position.y - y) > 0.1;
                !moved && shape.kind == room.level && self.is_as_it_was(room.id)
            }
            None => open_as_received(self.doc, room),
        };
        if !is_same {
            return None;
        }
        let mut items = vec![];
        for (kept, frame) in &shape.parts {
            for map in self.described(*kept, None)? {
                items.push(self.mapped(map, frame));
            }
        }
        Some(self.mapped_shape(items))
    }

    fn room_shape(&mut self, room: &RoomShape, space: &Enclosure, place: Place) -> Ref {
        let heights = room.lids.iter().flat_map(|l| &l.heights);
        let highest = heights.clone().copied().fold(f64::MIN, f64::max);
        let is_level = heights.copied().all(|z| (z - highest).abs() < 0.1);
        let body = Body::Extrusion {
            outline: space.outline.clone(),
            holes: space
                .islands
                .iter()
                .map(|i| anticlockwise(i.clone()))
                .collect(),
            low: room.bottom,
            high: if room.lids.is_empty() {
                room.top
            } else {
                highest
            },
        };
        let bodies: Vec<_> = match is_level {
            true => vec![(body, None)],
            false => {
                let lids = room.lids.iter();
                lids.map(|lid| (under(lid, room.bottom), None)).collect()
            }
        };
        self.shape(&bodies, None, place)
    }
}

/// Whether a room with nothing all round it is still where it came, and as high.
fn open_as_received(doc: &Document, room: &RoomShape) -> bool {
    let is_same = || {
        let received = doc.received(room.id)?;
        let shape = received.shape.as_ref()?;
        let now = measure_room(room, doc.elevation(room.level).ok()?);
        let is_there = received.measured.is_none() && shape.kind == room.level;
        Some(is_there && is_same(&now, &shape.measured))
    };
    is_same().unwrap_or(false)
}

/// What came with a shape and is left out now that it has been edited, if anything.
pub fn left_out(doc: &Document, model: &BuildingModel) -> Option<String> {
    let rooms = model.rooms().values().filter(|room| {
        let had_shape = doc.received(room.id).is_some_and(|r| r.shape.is_some());
        had_shape && room.enclosure().is_none() && !open_as_received(doc, room)
    });
    let rooms: Vec<_> = rooms.map(|r| format!("{} {}", r.number, r.name)).collect();
    let why = "rooms left out, as they were edited and nothing here goes all round";
    (!rooms.is_empty()).then(|| format!("{why}: {}", rooms.join(", ")))
}

/// The part of a room that is under one part of its top.
fn under(lid: &Lid, bottom: f64) -> Body {
    let count = lid.outline.len();
    let tops = lid.outline.iter().zip(&lid.heights);
    let mut points: Vec<[f64; 3]> = tops.map(|(p, z)| [p.x, p.y, *z]).collect();
    // Corners where the top comes right down to the floor are there once.
    let mut feet = vec![];
    for (i, p) in lid.outline.iter().enumerate() {
        if lid.heights[i] - bottom < 0.1 {
            feet.push(i);
            continue;
        }
        feet.push(points.len());
        points.push([p.x, p.y, bottom]);
    }
    let mut faces = vec![(0..count).collect(), feet.iter().rev().copied().collect()];
    for i in 0..count {
        let j = (i + 1) % count;
        let mut side = vec![feet[i], feet[j], j, i];
        side.dedup();
        if side.first() == side.last() {
            side.pop();
        }
        if side.len() > 2 {
            faces.push(side);
        }
    }
    Body::Mesh { points, faces }
}

/// A sloping roof as one closed solid.
fn sloping(slab: &SlabShape) -> Body {
    let mut points: Vec<[f64; 3]> = vec![];
    let mut find = |p: Point2, z: f64| {
        let near = |q: &[f64; 3]| {
            (q[0] - p.x).abs() < 0.1 && (q[1] - p.y).abs() < 0.1 && (q[2] - z).abs() < 0.1
        };
        points.iter().position(near).unwrap_or_else(|| {
            points.push([p.x, p.y, z]);
            points.len() - 1
        })
    };
    let mut tops: Vec<Vec<usize>> = vec![];
    // What is under each corner of the top.
    let mut feet = BTreeMap::new();
    let mut faces = vec![];
    for face in &slab.faces {
        let [under, over] = [0.0, slab.thickness].map(|up| {
            let outline = face.corners_up(up).iter().map(|(p, _)| *p).collect();
            let corners = anticlockwise(outline).into_iter();
            let corners = corners.map(|p| find(p, slab.bottom + face.height_at(p) + up));
            corners.collect::<Vec<_>>()
        });
        feet.extend(over.iter().copied().zip(under.iter().copied()));
        let [under, over] = [under, over].map(|mut corners| {
            corners.dedup();
            corners
        });
        faces.push(under.into_iter().rev().collect());
        tops.push(over);
    }
    // An opening can divide a face up to an edge that it shares with one that is whole. Both need
    // the corner that makes, or they do not meet there.
    for face in faces.iter_mut().chain(&mut tops) {
        *face = with_corners_between(&points, face);
    }
    // Sides wherever no other face carries on from this one.
    let edges = |f: &Vec<usize>| {
        let next = f.iter().copied().cycle().skip(1);
        f.iter().copied().zip(next).collect::<Vec<_>>()
    };
    let all: BTreeSet<_> = tops.iter().flat_map(edges).collect();
    for (a, b) in &all {
        if !all.contains(&(*b, *a)) {
            faces.push(vec![feet[a], feet[b], *b, *a]);
        }
    }
    faces.extend(tops);
    Body::Mesh { points, faces }
}

/// The same face, with every point of others that lies along one of its edges as a corner.
fn with_corners_between(points: &[[f64; 3]], face: &[usize]) -> Vec<usize> {
    let mut corners = vec![];
    for (i, &a) in face.iter().enumerate() {
        corners.push(a);
        let b = face[(i + 1) % face.len()];
        let along: [f64; 3] = std::array::from_fn(|k| points[b][k] - points[a][k]);
        let length = along.iter().map(|d| d * d).sum::<f64>().sqrt();
        let between = points.iter().enumerate().filter_map(|(n, p)| {
            let from: [f64; 3] = std::array::from_fn(|k| p[k] - points[a][k]);
            let far = from.iter().zip(along).map(|(f, d)| f * d).sum::<f64>() / length;
            let off = (0..3).map(|k| (from[k] - along[k] * far / length).powi(2));
            let is_on = !face.contains(&n) && far > 0.0 && far < length;
            (is_on && off.sum::<f64>().sqrt() < 0.1).then_some((far, n))
        });
        let mut between: Vec<_> = between.collect();
        between.sort_by(|x, y| x.0.total_cmp(&y.0));
        corners.extend(between.into_iter().map(|(_, n)| n));
    }
    corners
}

fn anticlockwise(mut outline: Loop) -> Loop {
    let next = outline.iter().cycle().skip(1);
    let twice: f64 = outline
        .iter()
        .zip(next)
        .map(|(a, b)| a.x * b.y - b.x * a.y)
        .sum();
    if twice < 0.0 {
        outline.reverse();
    }
    outline
}

/// A solid with upright sides, whose bottom and top both rise alike.
fn upright(outline: &Loop, [low, high]: [f64; 2], rise: impl Fn(Point2) -> f64) -> Body {
    let outline = anticlockwise(outline.clone());
    let at = |z: f64| {
        outline
            .iter()
            .map(|p| [p.x, p.y, z + rise(*p)])
            .collect::<Vec<_>>()
    };
    sides(outline.len(), [at(low), at(high)].concat())
}

/// A solid from a level bottom up to a height at each corner.
fn between(outline: &Loop, heights: &[[f64; 2]]) -> Body {
    let mut corners: Vec<_> = outline
        .iter()
        .copied()
        .zip(heights.iter().copied())
        .collect();
    if anticlockwise(outline.clone()) != *outline {
        corners.reverse();
    }
    let under = corners.iter().map(|(p, [z, _])| [p.x, p.y, *z]);
    let over = corners.iter().map(|(p, [_, z])| [p.x, p.y, *z]);
    sides(outline.len(), under.chain(over).collect())
}

/// The faces of a solid given by its bottom corners and then its top ones.
fn sides(count: usize, points: Vec<[f64; 3]>) -> Body {
    let mut faces = vec![
        (0..count).rev().collect::<Vec<_>>(),
        (count..2 * count).collect(),
    ];
    faces.extend((0..count).map(|i| {
        let next = (i + 1) % count;
        vec![i, next, next + count, i + count]
    }));
    Body::Mesh { points, faces }
}

fn bodies(component: &ComponentShape) -> Vec<(Body, Option<Color>)> {
    component.real_parts().map(body).collect()
}

fn body(p: &Prism) -> (Body, Option<Color>) {
    let body = if let Some(mesh) = &p.mesh {
        let mut faces = mesh.mesh.faces().to_vec();
        if mesh.is_flipped() {
            faces.iter_mut().flatten().for_each(|l| l.reverse());
        }
        Body::Holed {
            points: mesh.points().collect(),
            faces,
        }
    } else if let Some(top) = &p.top {
        let at = |l: &[Point2], z: f64| l.iter().map(|q| [q.x, q.y, z]).collect::<Vec<_>>();
        sides(top.len(), [at(&p.outline, p.low), at(top, p.high)].concat())
    } else if p.tilt == (0.0, 0.0) {
        Body::Extrusion {
            outline: p.outline.clone(),
            holes: vec![],
            low: p.low,
            high: p.high,
        }
    } else {
        upright(&p.outline, [p.low, p.high], |q| p.rise_at(q))
    };
    (body, Some(p.color))
}

/// The frame, leaves and glass of a door or window with no parts of its own.
fn built(wall: &WallShape, o: &WallOpening) -> Vec<(Body, Option<Color>)> {
    let usual = [[232, 232, 228], [184, 135, 92], [160, 204, 228]];
    let parts = o.parts(wall).into_iter().map(|part| {
        let at = |x: f64, t: f64| {
            let [a, b] = wall.across(x);
            Point2::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
        };
        let ([from, to], [out, inside]) = (part.along, part.depth);
        let outline = vec![at(from, out), at(to, out), at(to, inside), at(from, inside)];
        let i = match part.piece {
            paramaxis_core::Piece::Frame => 0,
            paramaxis_core::Piece::Panel => 1,
            paramaxis_core::Piece::Glass => 2,
        };
        let [r, g, b] = usual[i];
        let color = o.coats[i].map_or(Color { r, g, b }, |c| c.color);
        let body = Body::Extrusion {
            outline: anticlockwise(outline),
            holes: vec![],
            low: part.up[0],
            high: part.up[1],
        };
        (body, Some(color))
    });
    parts.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// By adding up what is between each face and a point.
    fn volume(points: &[[f64; 3]], faces: &[Vec<usize>]) -> f64 {
        let triangles = faces
            .iter()
            .flat_map(|f| (2..f.len()).map(|i| [f[0], f[i - 1], f[i]]));
        let sixths = triangles.map(|t| {
            let [a, b, c] = t.map(|i| points[i]);
            a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0])
        });
        sixths.sum::<f64>() / 6.0
    }

    fn is_closed(faces: &[Vec<usize>]) -> bool {
        let sides = |f: &Vec<usize>| -> Vec<_> {
            let next = f.iter().copied().cycle().skip(1);
            f.iter().copied().zip(next).collect()
        };
        let all: Vec<_> = faces.iter().flat_map(sides).collect();
        // Once each way, or there are walls inside it.
        let once: BTreeSet<_> = all.iter().collect();
        once.len() == all.len() && all.iter().all(|(a, b)| once.contains(&(*b, *a)))
    }

    #[test]
    fn corners_of_a_thin_face_are_not_put_in_twice() {
        let points = [[0.0; 3], [1000.0, 0.0, 0.0], [500.0, 0.05, 0.0]];
        assert_eq!(with_corners_between(&points, &[0, 1, 2]), [0, 1, 2]);
    }

    #[test]
    fn roofs_are_closed_around_openings() {
        use paramaxis_core::{Boundary, Document, Through};
        let mut doc = Document::new();
        let outline = |x: f64, y: f64, w: f64, h: f64| {
            let corners = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
            corners.map(|(x, y)| Point2::new(x, y)).to_vec()
        };
        let roof = doc
            .transact("Roof", |t| {
                let level = t.create_level(None, 0.0)?;
                let kind = t.types_in(Category::Roofs)[0];
                let slope = Some(0.6);
                let boundary = Boundary {
                    loops: vec![outline(0.0, 0.0, 9000.0, 6000.0)],
                    slopes: vec![vec![slope, None, slope, None]],
                    bulges: vec![],
                    profile: None,
                };
                t.create_slab(kind, level, 0.0, boundary)
            })
            .unwrap();
        let whole = doc.slab_shape(roof).unwrap().volume();
        for (x, is_square) in [(1000.0, false), (3000.0, true), (5000.0, true)] {
            let through = Through {
                host: roof,
                is_square,
            };
            doc.transact("Opening", |t| {
                t.create_opening_through(through, vec![outline(x, 800.0, 900.0, 1200.0)])
            })
            .unwrap();
        }
        let shape = doc.slab_shape(roof).unwrap();
        let Body::Mesh { points, faces } = sloping(&shape) else {
            panic!()
        };
        let gone = 3.0 * 900.0 * 1200.0 * shape.thickness;
        assert!((whole - shape.volume() - gone).abs() < 1e4);
        assert!((volume(&points, &faces) / (whole - gone) - 1.0).abs() < 1e-4);
        assert!(is_closed(&faces));
        // So are ones with their eaves cut square.
        doc.transact("Cut", |t| {
            let cut = paramaxis_core::RafterCut::Square.name();
            let cut = paramaxis_core::Value::Choice(cut.into());
            t.set_parameter(roof, paramaxis_core::BuiltIn::RafterCut, cut)
        })
        .unwrap();
        let shape = doc.slab_shape(roof).unwrap();
        let Body::Mesh { points, faces } = sloping(&shape) else {
            panic!()
        };
        assert!(is_closed(&faces));
        assert!((volume(&points, &faces) / shape.volume() - 1.0).abs() < 1e-4);
    }

    #[test]
    fn walls_that_stand_on_a_roof_are_closed_solids() {
        let outline = vec![
            Point2::new(0.0, 0.0),
            Point2::new(1000.0, 0.0),
            Point2::new(1000.0, 200.0),
            Point2::new(0.0, 200.0),
        ];
        // Down to nothing at its far end.
        let far = [2000.0, 2500.0];
        for (near, height) in [(1000.0, 1000.0), (2000.0, 500.0)] {
            let near = [near, 2500.0];
            let Body::Mesh { points, faces } = between(&outline, &[near, far, far, near]) else {
                panic!("not a mesh");
            };
            assert!(is_closed(&faces));
            let expected = 1000.0 * 200.0 * height;
            assert!((volume(&points, &faces) - expected).abs() < 1.0);
        }
    }

    #[test]
    fn parts_of_rooms_are_closed_solids() {
        let corners = [(0.0, 0.0), (4000.0, 0.0), (4000.0, 3000.0), (0.0, 3000.0)];
        // Down to the floor along one side, or clear of it all round.
        for (low, height) in [(100.0, 1000.0), (600.0, 1250.0)] {
            let lid = Lid {
                outline: corners.map(|(x, y)| Point2::new(x, y)).to_vec(),
                heights: vec![low, 2100.0, 2100.0, low],
            };
            let Body::Mesh { points, faces } = under(&lid, 100.0) else {
                panic!()
            };
            assert!((volume(&points, &faces) - 4000.0 * 3000.0 * height).abs() < 1.0);
            assert!(is_closed(&faces));
        }
    }
}
