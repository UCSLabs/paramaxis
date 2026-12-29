//! What comes with elements in an IFC file, as it is kept in a project and as
//! it is written back.

use std::collections::HashMap;

use paramaxis_core::{BuildingModel, Color, ElementId, Enclosure, Item, Point2, Prism, RoomShape};

use crate::step::{Entities, Entity, Ref, Value, Writer, list, text};

/// Sets that this program writes itself, from what it knows.
pub const OWN_SET: &str = "Paramaxis";

/// Units that every file written here has. Values in others are changed to these.
const COMMON: [&str; 4] = ["LENGTHUNIT", "AREAUNIT", "VOLUMEUNIT", "PLANEANGLEUNIT"];

/// How many of the units written here are in each of a file's: millimetres,
/// square metres, cubic metres and radians.
pub struct Units([f64; 4]);

impl Units {
    pub fn new(entities: &Entities, size: impl Fn(&Entity) -> Option<f64>) -> Self {
        let mut all = [1000.0, 1.0, 1.0, 1.0];
        for unit in assigned(entities).filter_map(|id| entities.get(&id)) {
            let Value::Word(kind) = unit.value(1) else {
                continue;
            };
            if let Some(i) = COMMON.iter().position(|c| c == kind)
                && let Some(size) = size(unit)
            {
                all[i] = if i == 0 { size * 1000.0 } else { size };
            }
        }
        Self(all)
    }

    /// For a measure or quantity, going by the name of its type.
    fn of(&self, kind: &str) -> f64 {
        let [length, area, volume, angle] = self.0;
        match kind {
            "IFCLENGTHMEASURE"
            | "IFCPOSITIVELENGTHMEASURE"
            | "IFCNONNEGATIVELENGTHMEASURE"
            | "IFCQUANTITYLENGTH" => length,
            "IFCAREAMEASURE" | "IFCQUANTITYAREA" => area,
            "IFCVOLUMEMEASURE" | "IFCQUANTITYVOLUME" => volume,
            "IFCPLANEANGLEMEASURE" | "IFCPOSITIVEPLANEANGLEMEASURE" => angle,
            _ => 1.0,
        }
    }
}

/// How much may be kept of one thing, and of a file besides what its size allows.
/// What entities refer to is kept with each of them, so a small file could
/// otherwise come to more than there is memory for.
const LIMIT: usize = 1_000_000;
const FILE_LIMIT: usize = 1_000_000;

/// What is left out, and how many more values may be kept.
pub struct Tally {
    pub lost: usize,
    left: usize,
}

impl Tally {
    /// Takes one more value, if there may be one.
    pub fn take(&mut self) -> Option<()> {
        self.left = self.left.checked_sub(1)?;
        Some(())
    }

    /// Reads one thing, and gives it if it is not too large and can be saved.
    pub fn limited(&mut self, read: impl FnOnce(&mut Self) -> Option<Item>) -> Option<Item> {
        let before = self.left;
        let allowed = before.min(LIMIT);
        self.left = allowed;
        let found = read(self);
        let is_over = self.left == 0;
        self.left += before - allowed;
        // Files with anything else are refused when they are opened.
        found.filter(|item| !is_over && item.is_sound(0))
    }

    pub fn new(entities: &Entities) -> Self {
        Self {
            lost: 0,
            left: FILE_LIMIT + 50 * entities.len(),
        }
    }
}

fn assigned(entities: &Entities) -> impl Iterator<Item = u64> {
    let all = entities.values().filter(|e| e.kind == "IFCUNITASSIGNMENT");
    all.flat_map(|a| a.value(0).references())
}

/// Units that files written here do not always have, or nothing for those that
/// cannot be kept.
pub fn other_units(
    entities: &Entities,
    units: &Units,
    tally: &mut Tally,
) -> Vec<(u64, Option<Item>)> {
    let there = |id: &u64| entities.contains_key(id);
    let mut ids: Vec<_> = assigned(entities).filter(there).collect();
    ids.sort_unstable();
    ids.dedup();
    let is_other = |id: &u64| {
        let kind = entities.get(id).map(|e| e.value(1));
        !matches!(kind, Some(Value::Word(kind)) if COMMON.contains(&kind.as_str()))
    };
    let ids = ids.into_iter().filter(is_other);
    ids.map(|id| (id, whole(entities, id, units, tally)))
        .collect()
}

/// The kinds of thing that may be part of what is kept, and how many values
/// each has in IFC4, where that is more than before.
fn length_of(kind: &str) -> Option<usize> {
    Some(match kind {
        "IFCPROPERTYSET"
        | "IFCELEMENTQUANTITY"
        | "IFCPROPERTYSINGLEVALUE"
        | "IFCPROPERTYENUMERATEDVALUE"
        | "IFCPROPERTYLISTVALUE"
        | "IFCPROPERTYENUMERATION"
        | "IFCCOMPLEXPROPERTY"
        | "IFCPHYSICALCOMPLEXQUANTITY"
        | "IFCSIUNIT"
        | "IFCCONVERSIONBASEDUNIT"
        | "IFCCONVERSIONBASEDUNITWITHOFFSET"
        | "IFCCONTEXTDEPENDENTUNIT"
        | "IFCDERIVEDUNIT"
        | "IFCDERIVEDUNITELEMENT"
        | "IFCMONETARYUNIT"
        | "IFCMEASUREWITHUNIT"
        | "IFCDIMENSIONALEXPONENTS" => 0,
        "IFCPROPERTYBOUNDEDVALUE" => 6,
        "IFCPROPERTYTABLEVALUE" => 8,
        "IFCQUANTITYLENGTH" | "IFCQUANTITYAREA" | "IFCQUANTITYVOLUME" | "IFCQUANTITYCOUNT"
        | "IFCQUANTITYWEIGHT" | "IFCQUANTITYTIME" => 5,
        "IFCCLASSIFICATIONREFERENCE" => 6,
        "IFCCLASSIFICATION" => 7,
        _ => return None,
    })
}

/// An entity with all that it refers to, or nothing if that is not something
/// that can be kept. Properties that cannot are left out and counted.
pub fn whole(entities: &Entities, id: u64, units: &Units, tally: &mut Tally) -> Option<Item> {
    tally.limited(|tally| thing(entities, id, units, tally, 0))
}

fn thing(
    entities: &Entities,
    id: u64,
    units: &Units,
    tally: &mut Tally,
    depth: usize,
) -> Option<Item> {
    let entity = entities.get(&id)?;
    let kind = entity.kind.as_str();
    let length = length_of(kind).filter(|_| depth < 16)?;
    // Theirs, and their history, are not part of what a set says.
    let rooted = matches!(kind, "IFCPROPERTYSET" | "IFCELEMENTQUANTITY");
    let to = |v: &Value| v.reference().and_then(|id| entities.get(&id));
    let is_a_unit = |v: &Value| to(v).is_some_and(|e| e.kind.contains("UNIT"));
    // What has units of its own is in those.
    let is_unit = kind.contains("UNIT");
    let is_scaled = |i: usize| {
        let has_unit = match (kind, i) {
            // Each column has its own.
            ("IFCPROPERTYTABLEVALUE", 2) => is_a_unit(entity.value(5)),
            ("IFCPROPERTYTABLEVALUE", 3) => is_a_unit(entity.value(6)),
            // They are in the unit of what they are chosen from.
            ("IFCPROPERTYENUMERATEDVALUE", _) => {
                to(entity.value(3)).is_some_and(|e| is_a_unit(e.value(2)))
            }
            _ => entity.values.iter().any(is_a_unit),
        };
        !has_unit && !is_unit
    };
    let is_set = rooted || kind.contains("COMPLEX");
    let values = entity.values.iter().enumerate();
    let mut values: Vec<_> = values
        .skip(if rooted { 2 } else { 0 })
        .map(|(i, value)| {
            let scaled = is_scaled(i);
            let mut value = item(entities, value, units, scaled, is_set, tally, depth)?;
            if scaled && i == 3 && kind.starts_with("IFCQUANTITY") {
                scale(&mut value, units.of(kind));
            }
            Some(value)
        })
        .collect::<Option<_>>()?;
    match (kind, &mut values[..]) {
        // It was a word once, and is a label now.
        ("IFCMONETARYUNIT", [currency]) => {
            if let Item::Word(word) = currency {
                *currency = Item::Text(std::mem::take(word));
            }
        }
        ("IFCSIUNIT", values) if !matches!(values, [_, Item::Word(_), _, Item::Word(_)]) => {
            return None;
        }
        // Dates were things of their own.
        ("IFCCLASSIFICATION", [_, _, date, ..]) => {
            let old = entity.value(2).reference().and_then(|d| entities.get(&d));
            if let Some(old) = old {
                let part = |i: usize| old.value(i).number().unwrap_or(1.0);
                let day = format!("{:04.0}-{:02.0}-{:02.0}", part(2), part(1), part(0));
                *date = Item::Text(day);
            }
        }
        _ => {}
    }
    if values.len() < length {
        values.resize(length, Item::Missing);
    }
    Some(Item::Thing(kind.into(), values))
}

fn scale(item: &mut Item, by: f64) {
    if by == 1.0 {
        return;
    }
    match item {
        Item::Number(v) => *v *= by,
        Item::Whole(v) => *item = Item::Number(*v as f64 * by),
        _ => {}
    }
}

fn item(
    entities: &Entities,
    value: &Value,
    units: &Units,
    scaled: bool,
    may_lose: bool,
    tally: &mut Tally,
    depth: usize,
) -> Option<Item> {
    tally.take()?;
    Some(match value {
        Value::Ref(id) => match thing(entities, *id, units, tally, depth + 1) {
            None if entities
                .get(id)
                .is_some_and(|e| e.kind == "IFCCALENDARDATE") =>
            {
                Item::Missing
            }
            found => found?,
        },
        Value::Whole(v) => Item::Whole(*v),
        Value::Number(v) => Item::Number(*v),
        Value::Text(v) => Item::Text(v.clone()),
        Value::Word(v) => Item::Word(v.clone()),
        Value::Missing => Item::Missing,
        Value::List(items) => {
            let mut all = vec![];
            for value in items {
                match item(entities, value, units, scaled, false, tally, depth) {
                    Some(item) => all.push(item),
                    None if may_lose => tally.lost += 1,
                    None => return None,
                }
            }
            if may_lose && all.is_empty() {
                return None;
            }
            Item::List(all)
        }
        Value::Typed(kind, inner) => {
            let inner = inner.iter().map(|value| {
                let mut value = item(entities, value, units, scaled, false, tally, depth)?;
                if scaled {
                    scale(&mut value, units.of(kind));
                }
                Some(value)
            });
            Item::Typed(kind.clone(), inner.collect::<Option<_>>()?)
        }
    })
}

/// Writes an item, and before it whatever it refers to. Units and classes
/// that are the same are written once. `root` goes first in a set.
pub fn write_item(w: &mut Writer, item: &Item, root: Option<&str>) -> String {
    let all = |w: &mut Writer, items: &[Item]| {
        let items = items.iter().map(|i| write_item(w, i, None));
        items.collect::<Vec<_>>()
    };
    match item {
        Item::Whole(v) => v.to_string(),
        Item::Number(v) => {
            let shown = v.to_string();
            match shown.contains('.') {
                true => shown,
                false => format!("{shown}."),
            }
        }
        Item::Text(v) => text(v),
        Item::Word(v) => format!(".{v}."),
        Item::List(items) => list(all(w, items)),
        Item::Typed(kind, items) => format!("{kind}{}", list(all(w, items))),
        Item::Thing(kind, items) => {
            let mut values = all(w, items);
            if kind == "IFCSIUNIT"
                && let Some(first) = values.first_mut()
            {
                // Worked out from the rest.
                *first = "*".into();
            }
            if kind == "IFCORIENTEDEDGE" {
                values[..2].fill("*".into());
            }
            if let Some(root) = root {
                values.insert(0, root.into());
                return w.add(format!("{kind}{}", list(values))).to_string();
            }
            let entity = format!("{kind}{}", list(values));
            // A property, quantity or part of a material may only be part of one thing.
            let is_own = kind.contains("PROPERTY")
                || kind.contains("QUANTITY")
                || kind.starts_with("IFCMATERIAL") && kind != "IFCMATERIAL";
            match !is_own {
                true => w.add_once(entity),
                false => w.add(entity),
            }
            .to_string()
        }
        Item::Missing => "$".into(),
    }
}

/// The same for something that nothing else is to share, as it has a style.
pub fn write_whole(w: &mut Writer, item: &Item) -> Ref {
    let Item::Thing(kind, items) = item else {
        return w.add("IFCDIRECTION((0.,0.,1.))");
    };
    let values: Vec<_> = items.iter().map(|i| write_item(w, i, None)).collect();
    w.add(format!("{kind}{}", list(values)))
}

/// Corners of a box round something, and its volume.
#[derive(Default)]
struct Measured(Option<[f64; 6]>, f64);

impl Measured {
    fn add(&mut self, points: &[Point2], low: f64, high: f64) {
        for p in points {
            let [a, b, c, d, e, f] = self.0.unwrap_or([p.x, p.y, low, p.x, p.y, high]);
            self.0 = Some([
                a.min(p.x),
                b.min(p.y),
                c.min(low),
                d.max(p.x),
                e.max(p.y),
                f.max(high),
            ]);
        }
    }
}

/// Where everything is and how large, to tell later what has been edited.
pub fn measure(model: &BuildingModel) -> HashMap<ElementId, [f64; 7]> {
    let mut all: HashMap<ElementId, Measured> = HashMap::new();
    for (id, component) in model.components() {
        let m = all.entry(*id).or_default();
        for p in component.real_parts() {
            let (low, high) = p.extent();
            m.add(&p.outline, low, high);
            m.1 += p.volume();
        }
    }
    for (id, wall) in model.walls() {
        let g = &wall.geometry;
        let mut m = Measured(None, wall.volume());
        m.add(&wall.outline(), g.base_elevation, g.top_elevation);
        all.insert(*id, m);
        for o in wall.openings() {
            let mut m = Measured(None, (o.to - o.from) * (o.top - o.bottom) * g.width);
            let ends = [o.from, o.to].map(|x| g.centerline.at(x));
            m.add(&ends, o.bottom, o.top);
            all.insert(o.id, m);
        }
    }
    for (id, slab) in model.slabs() {
        let mut m = Measured(None, slab.volume());
        for region in slab.regions() {
            m.add(region.outline, slab.bottom, slab.top);
        }
        for (p, z) in slab.faces.iter().flat_map(|f| f.corners_up(0.0)) {
            m.add(&[p], z, z);
        }
        all.insert(*id, m);
    }
    for (id, room) in model.rooms() {
        if let Some(space) = room.enclosure() {
            // What is over it can be lower than its own top.
            let heights = room.lids.iter().flat_map(|l| &l.heights).copied();
            let top = heights.reduce(f64::max).unwrap_or(room.top);
            let mut m = Measured(None, room.volume());
            m.add(&space.outline, room.bottom, top);
            all.insert(*id, m);
        }
    }
    let all = all.into_iter().filter_map(|(id, m)| {
        let [a, b, c, d, e, f] = m.0?;
        Some((id, [a, b, c, d, e, f, m.1]))
    });
    all.collect()
}

/// Numbers that are only alike for parts of a family with the same shape, as two
/// can be as large as each other. Every corner counts by a different amount.
/// Sums can be compared with a little to spare, which a hash cannot.
pub fn measure_parts(parts: &[Prism]) -> [f64; 7] {
    let (mut sums, mut count) = ([0.0; 6], 0.0_f64);
    let mut add = |values: [f64; 4]| {
        count += 1.0;
        let share = 1.0 + (count * 0.618_033_988_749_895).fract();
        for (sum, v) in sums.iter_mut().zip(values) {
            *sum += v * share;
        }
        sums[4] = count;
    };
    for p in parts {
        let Some(mesh) = &p.mesh else {
            for (on, z) in [(&p.outline[..], p.low), (p.top_outline(), p.high)] {
                for (q, foot) in on.iter().zip(&p.outline) {
                    add([q.x, q.y, z + p.rise_at(*foot), 0.0]);
                }
            }
            continue;
        };
        for [x, y, z] in mesh.points() {
            add([x, y, z, 0.0]);
        }
        for l in mesh.mesh.faces().iter().flatten() {
            for i in l {
                add([0.0, 0.0, 0.0, f64::from(*i)]);
            }
            // Where one ends and the next starts.
            add([0.0, 0.0, 0.0, -1.0]);
        }
    }
    let [a, b, c, d, e, f] = sums;
    [a, b, c, d, e, f, parts.iter().map(Prism::volume).sum()]
}

/// Where a room was placed, and how what is round it lies about that. If there
/// is nothing all round, then its bottom and top from its level.
pub fn measure_room(room: &RoomShape, elevation: f64) -> [f64; 7] {
    let Point2 { x, y } = room.position;
    match room.enclosure() {
        Some(space) => {
            let [across, up, spread] = lie(space, room.position);
            [x, y, 0.0, 0.0, across, up, spread]
        }
        None => {
            let [low, high] = [room.bottom, room.top].map(|z| z - elevation);
            [x, y, low, high, 0.0, 0.0, 0.0]
        }
    }
}

/// Where the middle of a space is from a point, and how far it spreads about
/// that point. Two as large as each other seldom have both alike, and it does
/// not matter which corner is first.
fn lie(space: &Enclosure, from: Point2) -> [f64; 3] {
    let mut sums = [0.0; 3];
    // Islands run the other way, so they are taken off.
    for l in std::iter::once(&space.outline).chain(&space.islands) {
        for (a, b) in l.iter().zip(l.iter().cycle().skip(1)) {
            let (ax, ay, bx, by) = (a.x - from.x, a.y - from.y, b.x - from.x, b.y - from.y);
            let twice = ax * by - bx * ay;
            sums[0] += (ax + bx) * twice / 6.0;
            sums[1] += (ay + by) * twice / 6.0;
            let square = ax * (ax + bx) + bx * bx + ay * (ay + by) + by * by;
            sums[2] += square * twice / 12.0;
        }
    }
    let area = space.area().max(1.0);
    [sums[0] / area, sums[1] / area, sums[2]]
}

/// The colour of each part of a family.
pub fn colors(parts: &[Prism]) -> Vec<Color> {
    parts.iter().map(|p| p.color).collect()
}

/// Whether two measurements are of the same thing in the same place.
pub fn is_same(a: &[f64; 7], b: &[f64; 7]) -> bool {
    let corners = a[..6].iter().zip(&b[..6]);
    let near = |a: f64, b: f64| (a - b).abs() <= 1e-6 * a.abs().max(b.abs());
    corners.into_iter().all(|(a, b)| (a - b).abs() < 0.1) && near(a[6], b[6])
}

/// Which type of the format goes with a kind of element, and what follows the
/// values that all types have.
pub fn type_kind(kind: &str) -> (String, &'static str) {
    let after = match kind {
        "IFCDOOR" | "IFCWINDOW" => ".NOTDEFINED.,.NOTDEFINED.,$,$",
        "IFCFURNITURE" => ".NOTDEFINED.,$",
        "IFCREINFORCINGBAR" => ".NOTDEFINED.,$,$,$,$,$,$",
        "IFCREINFORCINGMESH" => ".NOTDEFINED.,$,$,$,$,$,$,$,$,$,$",
        "IFCMECHANICALFASTENER" => ".NOTDEFINED.,$,$",
        "IFCSPACE" => ".NOTDEFINED.,$",
        "IFCFURNISHINGELEMENT" | "IFCDISTRIBUTIONELEMENT" | "IFCCIVILELEMENT" => "",
        _ => ".NOTDEFINED.",
    };
    (format!("{kind}TYPE"), after)
}

/// Text, if there is any.
pub fn or_none(value: Option<&str>) -> String {
    value.map_or("$".into(), text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spaces_of_one_size_lie_in_their_own_ways() {
        let space = |corners: &[(f64, f64)]| Enclosure {
            outline: corners.iter().map(|(x, y)| Point2::new(*x, *y)).collect(),
            islands: vec![],
        };
        let left = [(0., 0.), (4., 0.), (4., 1.), (1., 1.), (1., 4.), (0., 4.)];
        let right = [(0., 0.), (4., 0.), (4., 4.), (3., 4.), (3., 1.), (0., 1.)];
        let large = |c: [(f64, f64); 6]| c.map(|(x, y)| (x * 1000.0, y * 1000.0));
        let from = Point2::new(2000.0, 500.0);
        let [a, b] = [large(left), large(right)].map(|c| lie(&space(&c), from));
        assert!((a[0] + b[0]).abs() < 1e-6 && a[0] < -500.0, "{a:?} {b:?}");
        // Another corner first is still the same.
        let mut turned = large(left);
        turned.rotate_left(2);
        let same = lie(&space(&turned), from);
        assert!(
            a.iter()
                .zip(same)
                .all(|(a, b)| (a - b).abs() <= 1e-9 * a.abs())
        );
        // A square about its own middle.
        let square = [(0., 0.), (6., 0.), (6., 6.), (0., 6.)];
        let [x, y, spread] = lie(&space(&square), Point2::new(3.0, 3.0));
        assert!(x.abs() + y.abs() < 1e-9 && (spread - 216.0).abs() < 1e-9);
    }
}
