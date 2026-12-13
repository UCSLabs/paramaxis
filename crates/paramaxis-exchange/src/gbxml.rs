//! Writes an energy model as gbXML 6.01, which analysis programs read.

use std::collections::BTreeSet;
use std::fmt::Write;

use paramaxis_core::{
    Beyond, Document, EnergyModel, EnergyOpening, EnergySettings, EnergySurface, SurfaceKind,
};

fn safe(text: &str) -> String {
    let plain = text.chars().filter(|c| !c.is_control());
    let plain: String = plain.collect();
    plain
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// A number with no exponent, and no more places than mean anything.
fn number(value: f64, places: usize) -> String {
    let text = format!("{value:.places$}");
    match text
        .trim_start_matches('-')
        .chars()
        .all(|c| "0.".contains(c))
    {
        true => text.trim_start_matches('-').into(),
        false => text,
    }
}

fn metres(mm: f64) -> String {
    number(mm / 1000.0, 4)
}

/// Tells constructions apart, in thousandths of a W/m²K.
fn thousandths(u: f64) -> u64 {
    (u * 1000.0).round().max(0.0) as u64
}

fn point(out: &mut String, at: &[f64; 3]) {
    out.push_str("<CartesianPoint>");
    for v in at {
        let _ = write!(out, "<Coordinate>{}</Coordinate>", metres(*v));
    }
    out.push_str("</CartesianPoint>");
}

fn shape(out: &mut String, corners: &[[f64; 3]]) {
    out.push_str("<PlanarGeometry><PolyLoop>");
    corners.iter().for_each(|c| point(out, c));
    out.push_str("</PolyLoop></PlanarGeometry>\n");
}

/// Where a wall or a hole in one starts, how large it is and how it faces.
fn rectangle(out: &mut String, corners: &[[f64; 3]], azimuth: f64) {
    let [a, b, c] = [corners[0], corners[1], corners[2]];
    let width = (b[0] - a[0]).hypot(b[1] - a[1]);
    let _ = write!(
        out,
        "<RectangularGeometry><Azimuth>{}</Azimuth>",
        number(azimuth, 3)
    );
    point(out, &a);
    let _ = writeln!(
        out,
        "<Tilt>90</Tilt><Height>{}</Height><Width>{}</Width></RectangularGeometry>",
        metres(c[2] - b[2]),
        metres(width)
    );
}

fn opening(out: &mut String, id: &str, o: &EnergyOpening, azimuth: f64) {
    let u = thousandths(o.u);
    let kind = match o.is_door {
        true => format!("openingType=\"NonSlidingDoor\" constructionIdRef=\"door-{u}\""),
        false => format!("openingType=\"FixedWindow\" windowTypeIdRef=\"window-{u}\""),
    };
    let _ = writeln!(out, "<Opening id=\"{id}\" {kind}>");
    rectangle(out, &o.corners, azimuth);
    shape(out, &o.corners);
    out.push_str("</Opening>\n");
}

fn surface(out: &mut String, i: usize, s: &EnergySurface) {
    let inside = matches!(s.beyond, Beyond::Space(_) | Beyond::Unused);
    let between = matches!(s.beyond, Beyond::Space(_));
    let kind = match (s.kind, s.beyond) {
        (SurfaceKind::Air, _) => "Air",
        (SurfaceKind::Wall, _) if inside => "InteriorWall",
        (SurfaceKind::Wall, _) => "ExteriorWall",
        (SurfaceKind::Ceiling, _) if between => "InteriorFloor",
        (SurfaceKind::Ceiling, _) if inside => "Ceiling",
        (SurfaceKind::Ceiling, _) => "Roof",
        (SurfaceKind::Floor, Beyond::Ground) => "SlabOnGrade",
        (SurfaceKind::Floor, _) if inside => "InteriorFloor",
        (SurfaceKind::Floor, _) => "ExposedFloor",
    };
    let construction = match s.kind {
        SurfaceKind::Air => String::new(),
        kind => format!(
            " constructionIdRef=\"{}-{}\"",
            construction(kind),
            thousandths(s.u)
        ),
    };
    let open = match matches!(s.beyond, Beyond::Outside) {
        true => " exposedToSun=\"true\"",
        false => "",
    };
    let _ = writeln!(
        out,
        "<Surface id=\"surface-{i}\" surfaceType=\"{kind}\"{construction}{open}>"
    );
    // A floor between two spaces is described from the upper one.
    let mut spaces = vec![s.space];
    if let Beyond::Space(other) = s.beyond {
        spaces.push(other);
    }
    let mut corners = s.corners.clone();
    if s.kind == SurfaceKind::Ceiling && between {
        spaces.reverse();
        corners.reverse();
    }
    for space in spaces {
        let _ = writeln!(
            out,
            "<AdjacentSpaceId spaceIdRef=\"space-{}\"/>",
            space.number()
        );
    }
    if matches!(s.kind, SurfaceKind::Wall | SurfaceKind::Air) {
        rectangle(out, &corners, s.azimuth);
    }
    shape(out, &corners);
    for (j, o) in s.openings.iter().enumerate() {
        opening(out, &format!("opening-{i}-{j}"), o, s.azimuth);
    }
    if let Some(element) = s.element {
        let _ = writeln!(out, "<CADObjectId>{}</CADObjectId>", element.number());
    }
    out.push_str("</Surface>\n");
}

fn construction(kind: SurfaceKind) -> &'static str {
    match kind {
        SurfaceKind::Wall | SurfaceKind::Air => "wall",
        SurfaceKind::Ceiling => "roof",
        SurfaceKind::Floor => "floor",
    }
}

/// The text of a gbXML file, in metres and degrees Celsius.
pub fn write_gbxml(
    doc: &Document,
    model: &EnergyModel,
    settings: &EnergySettings,
    name: &str,
) -> String {
    let climate = &settings.climate;
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <gbXML xmlns=\"http://www.gbxml.org/schema\" temperatureUnit=\"C\" \
         lengthUnit=\"Meters\" areaUnit=\"SquareMeters\" volumeUnit=\"CubicMeters\" \
         useSIUnitsForResults=\"true\" version=\"6.01\" \
         SurfaceReferenceLocation=\"Centerline\">\n",
    );
    let _ = writeln!(
        out,
        "<Campus id=\"campus\">\n<Name>{}</Name>\n<Location><ZipcodeOrPostalCode/>\
         <Longitude>{}</Longitude><Latitude>{}</Latitude>\
         <CADModelAzimuth>{}</CADModelAzimuth></Location>",
        safe(name),
        number(settings.longitude, 6),
        number(settings.latitude, 6),
        number(settings.north, 3),
    );
    let area: f64 = model.spaces.iter().map(|s| s.area).sum();
    let _ = writeln!(
        out,
        "<Building id=\"building\" buildingType=\"Unknown\">\n<Name>{}</Name>\n<Area>{}</Area>",
        safe(name),
        number(area, 3)
    );
    let levels: BTreeSet<_> = model.spaces.iter().map(|s| s.level).collect();
    for level in levels {
        let _ = writeln!(
            out,
            "<BuildingStorey id=\"level-{}\"><Name>{}</Name><Level>{}</Level></BuildingStorey>",
            level.number(),
            safe(doc.name(level).unwrap_or_default()),
            metres(doc.elevation(level).unwrap_or_default())
        );
    }
    for s in &model.spaces {
        let _ = writeln!(
            out,
            "<Space id=\"space-{}\" zoneIdRef=\"zone\" buildingStoreyIdRef=\"level-{}\">\
             <Name>{}</Name><EquipPowerPerArea unit=\"WattPerSquareMeter\">{}</EquipPowerPerArea>\
             <AirChangesPerHour>{}</AirChangesPerHour>\
             <Area>{}</Area><Volume>{}</Volume></Space>",
            s.room.number(),
            s.level.number(),
            safe(&s.name),
            number(climate.gains, 3),
            number(climate.air_changes, 3),
            number(s.area, 3),
            number(s.volume, 3)
        );
    }
    out.push_str("</Building>\n");
    for (i, s) in model.surfaces.iter().enumerate() {
        surface(&mut out, i, s);
    }
    out.push_str("</Campus>\n");

    let solid = model.surfaces.iter().filter(|s| s.kind != SurfaceKind::Air);
    let mut kinds: BTreeSet<_> = solid
        .map(|s| (construction(s.kind), thousandths(s.u)))
        .collect();
    let openings = || model.surfaces.iter().flat_map(|s| &s.openings);
    let doors = openings().filter(|o| o.is_door);
    kinds.extend(doors.map(|o| ("door", thousandths(o.u))));
    for (kind, u) in kinds {
        let value = number(u as f64 / 1000.0, 3);
        let _ = writeln!(
            out,
            "<Construction id=\"{kind}-{u}\"><Name>{kind} {value}</Name>\
             <U-value unit=\"WPerSquareMeterK\">{value}</U-value></Construction>"
        );
    }
    let panes = openings().filter(|o| !o.is_door).map(|o| thousandths(o.u));
    for u in panes.collect::<BTreeSet<_>>() {
        let value = number(u as f64 / 1000.0, 3);
        let _ = writeln!(
            out,
            "<WindowType id=\"window-{u}\"><Name>window {value}</Name>\
             <U-value unit=\"WPerSquareMeterK\">{value}</U-value>\
             <SolarHeatGainCoeff unit=\"Fraction\">{}</SolarHeatGainCoeff></WindowType>",
            number(climate.solar_share, 3)
        );
    }
    let _ = writeln!(
        out,
        "<Zone id=\"zone\"><Name>Heated</Name><DesignHeatT unit=\"C\">{}</DesignHeatT>\
         <DesignCoolT unit=\"C\">{}</DesignCoolT></Zone>\n</gbXML>",
        number(climate.winter_inside, 2),
        number(climate.summer_inside, 2)
    );
    out
}
