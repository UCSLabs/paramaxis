//! Saving and opening documents.
//!
//! A file is JSON: readable, easy to compare, and open to other tools. It holds
//! the records as they are in memory. Nothing in it is trusted on opening.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::model::{Grid, OpeningSize, Record, RefPlane, Shape};
use crate::parameter::Binding;
use crate::transaction::{
    check_finite, check_jointed, check_line, check_name, check_points, check_size, check_straight,
    is_stored,
};
use crate::{
    Boundary, Category, DataType, Document, ElementId, Error, FamilyKind, ParameterId, PhaseFilter,
    Result, Schedule, TopConstraint, ViewSettings,
};

/// Raised whenever the layout of the file changes.
///
/// 2 added doors and windows, 3 floors, roofs and ceilings, 4 grids and
/// sections, 5 sloping roofs and walls attached to them, 6 rooms, 7
/// schedules, 8 plain wall openings and more designs of door and window, and 9
/// shafts and ceiling plans, 10 curved walls and edges, 11 area plans and
/// colour fills, 12 dimensions, tags and text, 13 view templates and
/// filters, 14 sheets, 15 families made of parts, 16 stairs, railings and
/// curtain walls, 17 imported drawings, 18 phases, design
/// options, groups and assemblies, 19 structure, 20 building services, 21
/// sites and worksharing, 22 masses and dug ground, 23
/// loads on the structure, 24 linked projects, 25
/// pins, 26 calculated columns and highlights, 27 drafting, 28 borrowed
/// elements, 29 spiral stairs,
/// 30 drafting on elevations, 31 keynotes and revisions, 32 what
/// upright views hide, 33 slanted walls and tapering masses, 34 winders on stairs, 35 extruded roofs, 36 linked
/// drawings and hidden layers of them, 37 cropped views and callouts,
/// 38 title blocks of one's own, 39 blends, turned parts, strips and voids, 40
/// detail items and insulation, 41 the settings of an energy model, 42 point clouds, 43
/// reference planes, 44 parts, 45 detail levels, visual styles and elements hidden on upright
/// views, 46 ways to sort the browser, 47 how walls join, 48 lines on work planes, 49 the sun, shadows
/// and a locked 3D view, 50 reference planes in families, 51
/// solid text, 52 how materials look, 53 parts of families for some levels of detail, 54 which scales those are for,
/// 55 which sides of families show their parts, 56 3D views with names, 57 section boxes, 58 shadows on plans, 59 what materials are hatched with, 60 patterns of a project's own, 61 types of hatched region, 62 walkthroughs, 63 templates for
/// elevations, sections and 3D views, 64 what templates leave to each view, 65
/// colours and filters in elevations, sections and 3D views, 66 pens and patterns of lines,
/// 67 how the whole project draws each
/// category, 68 styles of lines, 69 widths of pens and line
/// patterns of a project's own, 70 pens for 3D views, holes in
/// regions and lines for each edge, 71 edges that one view draws in its own way,
/// 72 phases of elevations, sections and 3D views, 73 curves in detail
/// and model lines, 74 notes of several lines that can point to things, 75
/// crops of 3D views, 76 crops of plans that are off or have no edges,
/// 77 crops of elevations and sections,
/// 78 levels under those of plans,
/// 79 sun studies and saved settings of the sun,
/// 80 phases of schedules,
/// 81 things along the edges of roofs and floors,
/// 82 sweeps and reveals on walls,
/// 83 soffits, and slope arrows of floors and ceilings,
/// 84 how rooms are measured,
/// 85 edges of floors that follow walls,
/// 86 patterns on the faces of things,
/// 87 openings through one floor, ceiling or roof,
/// 88 walls that stand on a roof,
/// 89 roofs that stop at another,
/// 90 locked and equal dimensions,
/// 91 names at either end of grids,
/// 92 sections that jog,
/// 93 dimensions and tags that follow the model in elevations,
/// 94 equal dimensions that say EQ,
/// 95 which of two crossing walls runs through,
/// 96 names to the side of their grids,
/// 97 curved grids,
/// 98 openings that follow their dormer,
/// 99 names to the side of their levels,
/// 100 grids that turn,
/// 101 more than one title block,
/// 102 what is filled in drawings, and how wide their lines are,
/// 103 a project's revisions,
/// 104 guide grids,
/// 105 views that are parts of others,
/// 106 matchlines and references to views,
/// 107 numbers of views on sheets,
/// 108 bold, italic and underlined words and lists in notes,
/// 109 what is drawn on sheets themselves,
/// 110 pictures in title blocks,
/// 111 several leaders on a note, and curved ones,
/// 112 raised and lowered letters, capitals, and lists from other numbers,
/// 113 keynotes from a file,
/// 114 those that types and materials have,
/// 115 what to print and how,
/// 116 numbers of clouds put elsewhere,
/// 117 parts of pictures,
/// 118 heights on elevations and sections,
/// 119 courses of bricks, blocks, tiles and boards on faces,
/// 120 widths and other looks of columns in schedules,
/// 121 parts of schedules on sheets,
/// 122 what railings go up and down with,
/// 123 grids of curtain walls changed by hand,
/// 124 stairs that go on past their top level,
/// 125 arrays,
/// 126 callouts of elevations and sections,
/// 127 elevations from a place in a plan,
/// 128 scales of elevations and sections,
/// 129 drafting views,
/// 130 legends,
/// 131 templates that say the scale of elevations and sections, 132 stairs on
/// strings and beams, 133 landings of any outline, 134 runs of one,
/// 135 copies of elevations, 136 schedules of what their sheets show, 137
/// marks for views that there are already, 138 walls with profiles, 139
/// percentages in schedules, 140 dimensions driven by global parameters, 141
/// reference planes that are level or slope, 142 curtain panels of wall types, 143
/// rooms that go up to another level, 144 labels of tags, 145 headings over
/// several columns, 146 sizes and colours of schedules, 147 what
/// parameters are for, and 148 headings and order of global parameters, and
/// those that say how long something is, and 149 diameters, lengths of arcs,
/// coordinates and slopes, 150 numbers of steps, 151 tags of materials,
/// 152 how types of dimension look, 153 tags that are turned, 154 which way floors span, 155 where the lines of tags bend and end, 156 tags about several things, 157 layers that wrap, 158 room lines that follow walls, 159 materials of doors, windows, structure and parts of families, 160 more designs of door and window, and the sizes of their frames, 161 lines for plans in families, 162 eaves cut square and returns at the ends of fascias, 163 the gaps at the ends of beams, 164 what is written with groups, 165 angles, curves and places on elevations and sections, 166 symbols, scale bars and writing in families, 167 parameters of views, sheets and schedules, 168 sheets that are upright or as large as their title block, 169 survey points and plans with true north up the sheet, 170 crops of other shapes, 171 colour schemes, 172 parts of families drawn as subcategories, 173 views set to design options, phase filters of the project's own and how phases are drawn, 174 ways of writing DWG and DXF files, 175 areas of ground and lines of contour labels, 176 row heights and lettering for each part of a schedule, 177 the sides that property lines are made from, 178 elements drawn otherwise in one view, 179 lists of sheets and views, 180 scope boxes, 181 grids and 3D views within them, 182 panel schedules, 183 summer time,
/// 184 posts and rails of railing types, 185 shafts that follow walls, and
/// 186 phases of model lines, 187 materials of model text, and 188 materials
/// of railing types, 189 those of the frames of curtain walls, and 190 the
/// detail of single categories in plans, 191 types of the rails of stairs, and
/// 192 what area schemes are for,
/// 193 balusters of railing types,
/// 194 the corners of plans that keys to colours are in,
/// 195 stairs that cut what they go up through,
/// 196 years of suns,
/// 197 walls that stand on the ground,
/// 198 plans that show where walls meet,
/// 199 arrowheads on the lines of tags,
/// 200 second units under the line of dimensions,
/// 201 curtain walls with bare edges,
/// 202 railings with panes of glass,
/// 203 sweeps and revolves in families,
/// 204 what came with elements from other programs, and
/// 205 the exact shapes, kinds and materials that they came with.
/// Earlier files open as they are.
pub const FORMAT_VERSION: u32 = 205;
const FORMAT: &str = "paramaxis";

/// Read first, so that a file from the future gives a clear message.
#[derive(Deserialize)]
struct Header {
    format: String,
    version: u32,
}

#[derive(Serialize)]
struct Saved<'a> {
    format: &'static str,
    version: u32,
    next_id: u64,
    default_wall_type: ElementId,
    #[serde(skip_serializing_if = "Option::is_none")]
    sharing: Option<&'a crate::Sharing>,
    records: Vec<(ElementId, &'a Record)>,
}

#[derive(Deserialize)]
struct Opened {
    next_id: u64,
    default_wall_type: ElementId,
    #[serde(default)]
    sharing: Option<crate::Sharing>,
    records: Vec<(ElementId, Record)>,
}

fn bad<T>(why: impl ToString) -> Result<T> {
    Err(Error::BadFile(why.to_string()))
}

impl Document {
    /// The document as the text of a file. Undo history is not included.
    pub fn to_file(&self) -> String {
        let saved = Saved {
            format: FORMAT,
            version: FORMAT_VERSION,
            next_id: self.next_id,
            default_wall_type: self.wall_type,
            sharing: self.sharing.as_ref(),
            records: self.iter().collect(),
        };
        serde_json::to_string(&saved).expect("records are always valid JSON")
    }

    /// Opens the text of a file, checking everything the rest of the program relies on.
    pub fn from_file(text: &str) -> Result<Self> {
        let header: Header = match serde_json::from_str(text) {
            Ok(header) => header,
            Err(error) => return bad(error),
        };
        if header.format != FORMAT {
            return bad("it is another kind of file");
        }
        if header.version > FORMAT_VERSION {
            return Err(Error::NewerFormat(header.version));
        }
        let opened: Opened = match serde_json::from_str(text) {
            Ok(opened) => opened,
            Err(error) => return bad(error),
        };

        let mut doc = Self::new();
        let count = opened.records.len();
        let mut formulas = vec![];
        doc.records = BTreeMap::new();
        doc.others = BTreeSet::new();
        doc.in_families = BTreeSet::new();
        for (id, mut record) in opened.records {
            let formula = match &mut record {
                Record::Parameter(p) => p.formula.take(),
                Record::Global(g) => g.formula.take(),
                _ => None,
            };
            formulas.extend(formula.map(|f| (id, f.text)));
            doc.put(id, Arc::new(record));
        }
        if doc.records.len() != count {
            return bad("element numbers are repeated or out of range");
        }
        // Leaves room to number new elements for ever.
        if opened.next_id > u64::MAX / 2 {
            return bad("element numbers are out of range");
        }
        doc.next_id = opened.next_id;
        doc.sharing = opened.sharing;
        if !doc.has_free_numbers() {
            return bad("element numbers are repeated or out of range");
        }
        doc.wall_type = opened.default_wall_type;

        doc.add_missing_styles();
        doc.add_missing_families();
        doc.add_missing_phases();
        doc.find_system_families()?;
        doc.check_records().or_else(bad)?;
        doc.check_received()?;
        doc.transact("Open", |t| {
            for (id, text) in &formulas {
                t.set_formula(*id, Some(text))?;
            }
            // There was one for every sheet, if any.
            if header.version < 101
                && let Some(block) = t.project().title_blocks.first()
            {
                for id in t.sheets() {
                    let sheet = crate::Sheet {
                        title_block: Some(block.name.clone()),
                        ..t.sheet(id)?.clone()
                    };
                    t.set_sheet(id, sheet)?;
                }
            }
            if header.version < 74 {
                t.centre_old_notes();
            }
            // Every level had a plan, though it was not written down.
            if header.version < 9 {
                for level in t.levels() {
                    t.add_plans(level);
                }
            }
            // It meant nothing in these before, and they showed what was complete.
            if header.version < 72 {
                for id in t.templates_for(true) {
                    let settings = ViewSettings {
                        phase_filter: PhaseFilter::ShowComplete,
                        ..t.template(id)?.settings.clone()
                    };
                    t.set_view_settings(id, settings)?;
                }
            }
            // Those for elevations and sections had one, but nothing went by it.
            if header.version < 131 {
                for id in t.templates_for(true) {
                    let mut free = t.template(id)?.free.clone();
                    free.insert(crate::Setting::Scale);
                    t.set_template_free(id, free)?;
                }
            }
            if header.version < 16 {
                t.add_curtain_type()?;
            }
            // Walls always had a schedule, before there were any others.
            if header.version < 7 {
                t.create_schedule(Schedule::standard(Category::Walls))?;
            }
            Ok(())
        })
        .or_else(bad)?;
        doc.validate_everything().or_else(bad)?;
        doc.clear_history();
        Ok(doc)
    }

    fn find_system_families(&mut self) -> Result<()> {
        let only = |category| {
            let mut found = self.iter().filter(|(_, r)| {
                matches!(r, Record::Family(f)
                    if f.kind == FamilyKind::System && f.category == category)
            });
            match (found.next(), found.next()) {
                (Some((id, _)), None) => Ok(id),
                _ => bad("its built-in families are missing or repeated"),
            }
        };
        for category in [
            Category::Floors,
            Category::Roofs,
            Category::Ceilings,
            Category::Soffits,
            Category::Grids,
            Category::Sections,
            Category::ReferencePlanes,
            Category::Rooms,
            Category::RoomSeparation,
            Category::WallOpenings,
            Category::Shafts,
            Category::Areas,
            Category::AreaBoundaries,
            Category::Dimensions,
            Category::Tags,
            Category::TextNotes,
            Category::SpotElevations,
            Category::DetailLines,
            Category::FilledRegions,
            Category::ImportedDrawings,
            Category::Stairs,
            Category::Ramps,
            Category::Railings,
            Category::StructuralFraming,
            Category::StructuralColumns,
            Category::BeamSystems,
            Category::Trusses,
            Category::Foundations,
            Category::Rebar,
            Category::Connections,
            Category::WallSweeps,
            Category::WallReveals,
            Category::Fascias,
            Category::Gutters,
            Category::SlabEdges,
            Category::Ducts,
            Category::Pipes,
            Category::CableTrays,
            Category::Conduits,
            Category::Topography,
            Category::GroundAreas,
            Category::ContourLabels,
            Category::PropertyLines,
            Category::PathsOfTravel,
            Category::Parts,
            Category::Lines,
            Category::ModelText,
            Category::Mass,
            Category::Links,
            Category::PointClouds,
        ] {
            if self.types_of(only(category)?).is_empty() {
                return bad("its built-in types are missing");
            }
        }
        let (walls, levels) = (only(Category::Walls)?, only(Category::Levels)?);
        let level_type = self.types_of(levels).first().copied();
        self.wall_family = walls;
        self.level_type = match level_type {
            Some(id) if !self.types_of(walls).is_empty() => id,
            _ => return bad("its built-in types are missing"),
        };
        Ok(())
    }

    /// Checks each record by itself, and that everything it refers to is there.
    pub(crate) fn check_records(&self) -> Result<()> {
        let mut names = BTreeSet::new();
        let mut unique = |scope: String, name: &str| {
            check_name(name)?;
            if names.insert((scope, name.to_string())) {
                Ok(())
            } else {
                Err(Error::DuplicateName(name.into()))
            }
        };
        let mut styles = BTreeSet::new();
        for (id, record) in self.iter() {
            match record {
                Record::Family(f) => {
                    let fits = match f.kind {
                        FamilyKind::System => f.category.is_system(),
                        FamilyKind::Loadable => !f.category.is_system(),
                        FamilyKind::InPlace => self.types_of(id).len() == 1,
                    };
                    let suits = f.design.is_none_or(|d| d.category() == f.category);
                    if !fits || !suits {
                        return bad(format!("family {:?} is of the wrong kind", f.name));
                    }
                    unique(format!("family {:?}", f.category), &f.name)?;
                }
                Record::Type(t) => {
                    if let Some(region) = &t.region {
                        if self.category(t.family)? != Category::FilledRegions {
                            return bad("something that is no region is filled like one");
                        }
                        self.check_region_style(region)?;
                    }
                    if let Some(style) = &t.dimension {
                        if self.category(t.family)? != Category::Dimensions {
                            return bad("something that is no dimension looks like one");
                        }
                        style.check()?;
                    }
                    let family = self.family_record(t.family)?;
                    let sized = family.category.is_hosted() && family.kind == FamilyKind::Loadable;
                    let usable = |v: f64| v.is_finite() && v > 0.0;
                    let layered = family.kind == FamilyKind::System
                        && (family.category == Category::Walls || family.category.is_slab());
                    if let Some(mut stair) = t.stair {
                        stair.check()?;
                        for material in stair.parts.materials() {
                            self.check_material(*material)?;
                        }
                    }
                    t.curtain.map_or(Ok(()), |c| c.check())?;
                    t.structural.map_or(Ok(()), |s| s.check())?;
                    let structural = crate::structure::usual_types();
                    let structural = structural.iter().any(|(c, ..)| *c == family.category);
                    if t.structural.is_some() != structural
                        || !t.structural.is_none_or(|s| s.suits(family.category))
                    {
                        return bad(format!("type {:?} has the wrong contents", t.name));
                    }
                    if t.run.is_some() != family.category.is_run()
                        || !t.run.is_none_or(|r| r.category() == family.category)
                    {
                        return bad(format!("type {:?} has the wrong contents", t.name));
                    }
                    let climbs = matches!(family.category, Category::Stairs | Category::Ramps);
                    if t.stair.is_some() != climbs
                        || t.curtain.is_some() && family.category != Category::Walls
                    {
                        return bad(format!("type {:?} has the wrong contents", t.name));
                    }
                    if t.structure.is_some() != layered
                        || t.size.is_some() != sized
                        || !t.size.is_none_or(|s| usable(s.width) && usable(s.height))
                    {
                        return bad(format!("type {:?} has the wrong contents", t.name));
                    }
                    for layers in t
                        .structure
                        .iter()
                        .map(|s| [s.exterior(), s.core(), s.interior()])
                    {
                        for layer in layers.into_iter().flatten() {
                            self.check_material(layer.material)?;
                        }
                    }
                    unique(format!("type {}", t.family), &t.name)?;
                    self.check_values(id, &t.values)?;
                }
                Record::Instance(i) => {
                    let kind = self.type_record(i.type_id)?;
                    let system = self.family_kind(kind.family)? == FamilyKind::System;
                    let order = |p: ElementId| self.phase(p).map(|p| p.order);
                    let created = i.created.map(order).transpose()?;
                    let demolished = i.demolished.map(order).transpose()?;
                    let phased = crate::phase::is_phased(&i.shape);
                    i.option
                        .map_or(Ok(()), |o| self.design_option(o).map(|_| ()))?;
                    // Model lines drawn before they had phases are in all of them.
                    let timeless = created.is_none() && matches!(i.shape, Shape::Line(_));
                    if created.is_some() != phased && !timeless
                        || demolished.is_some() && demolished < created
                        || i.option.is_some() && !phased
                    {
                        return bad(format!(
                            "element {id} has phases or options that make no sense"
                        ));
                    }
                    i.workset.map_or(Ok(()), |w| self.workset(w).map(|_| ()))?;
                    self.check_line_style(&i.shape, i.line_style)?;
                    let fits = match &i.shape {
                        Shape::Level(level) => {
                            unique("level".into(), &level.name)?;
                            i.type_id == self.level_type
                        }
                        Shape::Wall(wall) => {
                            check_line(wall.line)?;
                            if let Some(glazing) = &wall.glazing {
                                self.check_panels(glazing)?;
                            }
                            self.level(wall.base_level)?;
                            if let TopConstraint::Level { level, .. } = wall.top {
                                self.level(level)?;
                            }
                            if let Some(roof) = wall.attached {
                                self.slab(roof)?;
                            }
                            if let Some(on) = wall.standing
                                && self.slab(on).is_err()
                            {
                                self.ground_slab(on).ok_or_else(|| {
                                    crate::document::wrong_kind(on, "roof or ground")
                                })?;
                            }
                            for other in &wall.through {
                                self.wall(*other)?;
                            }
                            kind.family == self.wall_family
                        }
                        Shape::Component(c) => {
                            check_points(&[c.position])?;
                            self.level(c.level)?;
                            !system && kind.size.is_none()
                        }
                        Shape::Grid(grid) => {
                            let Grid { name, elbows, .. } = grid;
                            if elbows.iter().any(|e| !e.is_finite()) {
                                return Err(Error::InvalidValue("a grid name is nowhere".into()));
                            }
                            unique("grid".into(), name)?;
                            check_jointed(&grid.parts().collect::<Vec<_>>())?;
                            self.category(i.type_id)? == Category::Grids
                        }
                        Shape::Line(line) => {
                            line.check()?;
                            self.surface(&line.plane)?;
                            self.category(i.type_id)? == Category::Lines
                        }
                        Shape::Text(text) => {
                            text.check()?;
                            self.surface(&text.plane)?;
                            self.category(i.type_id)? == Category::ModelText
                        }
                        Shape::Part(part) => {
                            part.check()?;
                            if self.wall(part.host).is_err() {
                                self.slab(part.host)?;
                            }
                            self.category(i.type_id)? == Category::Parts
                        }
                        Shape::Scope(scope) => {
                            unique("scope box".into(), &scope.name)?;
                            crate::view::check_crop(scope.corners)?;
                            if !scope.height.is_finite() || scope.height <= 0.0 {
                                return bad("a scope box has no height");
                            }
                            self.category(i.type_id)? == Category::ScopeBoxes
                        }
                        Shape::Plane(RefPlane {
                            name,
                            line,
                            heights,
                        }) => {
                            unique("reference plane".into(), name)?;
                            check_straight(*line)?;
                            if heights.iter().flatten().any(|z| !z.is_finite()) {
                                return bad("a reference plane has no height");
                            }
                            self.category(i.type_id)? == Category::ReferencePlanes
                        }
                        Shape::Room(room) => {
                            check_name(&room.name)?;
                            check_name(&room.number)?;
                            check_points(&[room.position])?;
                            self.level(room.level)?;
                            room.upper.map_or(Ok(()), |l| self.level(l).map(|_| ()))?;
                            let category = match room.scheme {
                                Some(scheme) => {
                                    self.area_scheme(scheme)?;
                                    Category::Areas
                                }
                                None => Category::Rooms,
                            };
                            room.base_offset.is_finite()
                                && room.limit_offset.is_finite()
                                && self.category(i.type_id)? == category
                        }
                        Shape::Separator(separator) => {
                            check_straight(separator.line)?;
                            for wall in separator.walls.all() {
                                self.wall(wall.wall)?;
                                check_finite(wall.out, "distance")?;
                            }
                            self.level(separator.level)?;
                            let category = match separator.scheme {
                                Some(scheme) => {
                                    self.area_scheme(scheme)?;
                                    Category::AreaBoundaries
                                }
                                None => Category::RoomSeparation,
                            };
                            self.category(i.type_id)? == category
                        }
                        Shape::Section(section) => {
                            unique("section".into(), &section.name)?;
                            check_straight(section.line)?;
                            if let Some(of) = section.of {
                                self.check_callout(of)?;
                            }
                            check_points(&section.mark.into_iter().collect::<Vec<_>>())?;
                            section.depth.is_finite()
                                && section.depth > 0.0
                                && (section.jogs.is_empty() || section.check().is_ok())
                                && self.category(i.type_id)? == Category::Sections
                        }
                        Shape::Dimension(d) => {
                            self.view_kind(d.view)?;
                            check_points(&[d.at])?;
                            for reference in &d.references {
                                self.instance(reference.element)?;
                            }
                            let is_sound = |l: &crate::lock::Lock| {
                                l.length.is_finite()
                                    && l.length >= 0.0
                                    && l.between.iter().all(|r| d.references.contains(r))
                            };
                            if !d.locks.iter().all(is_sound) {
                                return bad("a locked dimension is damaged");
                            }
                            for global in d.locks.iter().filter_map(|l| l.by) {
                                if self.global_record(global)?.data_type != DataType::Length {
                                    return bad("a dimension is driven by something else");
                                }
                            }
                            self.category(i.type_id)? == Category::Dimensions
                        }
                        Shape::Tag(tag) => {
                            self.view_kind(tag.view)?;
                            for host in i.shape.tag_hosts() {
                                self.instance(host.of)?;
                                host.line.check()?;
                            }
                            check_points(&[tag.at])?;
                            self.category(i.type_id)? == Category::Tags
                        }
                        Shape::Note(note) => {
                            self.view_kind(note.view)?;
                            note.note.check()?;
                            self.category(i.type_id)? == Category::TextNotes
                        }
                        Shape::Drafting(drafting) => {
                            self.check_drafting(drafting)?;
                            let kind = drafting.kind.item();
                            kind.is_none_or(|k| k == i.type_id)
                                && self.category(i.type_id)? == drafting.kind.category()
                        }
                        Shape::Import(import) => {
                            self.level(import.level)?;
                            check_points(&[import.position, import.drawing.origin])?;
                            import.drawing.check()?;
                            import.rotation.is_finite()
                                && self.category(i.type_id)? == Category::ImportedDrawings
                        }
                        Shape::Stair(stair) => {
                            self.level(stair.level)?;
                            if let TopConstraint::Level { level, .. } = stair.top {
                                self.level(level)?;
                            }
                            stair.on_to.map_or(Ok(()), |l| self.level(l).map(drop))?;
                            stair.runs.iter().try_for_each(|r| check_straight(*r))?;
                            stair.check_sketched_runs()?;
                            stair.check_landings()?;
                            kind.stair.is_some()
                        }
                        Shape::Run(run) => {
                            run.check()?;
                            self.level(run.level)?;
                            self.system(run.system)?;
                            kind.run.is_some()
                        }
                        Shape::Site(site) => {
                            site.check()?;
                            self.level(site.level())?;
                            self.category(i.type_id)? == site.category()
                        }
                        Shape::Structural(structural) => {
                            self.check_structural_record(structural)?;
                            let category = self.category(i.type_id)?;
                            kind.structural.is_some() && structural.belongs_in(category)
                        }
                        Shape::Railing(railing) => {
                            self.level(railing.level)?;
                            check_points(&railing.path)?;
                            railing.path.len() >= 2
                                && self.category(i.type_id)? == Category::Railings
                        }
                        Shape::Shaft(shaft) => {
                            let boundary = Boundary {
                                loops: shaft.loops.clone(),
                                bulges: shaft.bulges.clone(),
                                profile: None,
                                slopes: vec![],
                            };
                            boundary.check_edges()?;
                            if let Some(through) = shaft.through {
                                self.slab(through.host)?;
                                if let Some(small) = shaft.dormer {
                                    self.slab(small)?;
                                }
                            } else {
                                self.level(shaft.level)?;
                            }
                            if let TopConstraint::Level { level, .. } = shaft.top {
                                self.level(level)?;
                            }
                            shaft.base_offset.is_finite()
                                && self.category(i.type_id)? == Category::Shafts
                        }
                        Shape::Slab(slab) => {
                            let boundary = Boundary {
                                loops: slab.loops.clone(),
                                bulges: slab.bulges.clone(),
                                slopes: slab.slopes.clone(),
                                profile: slab.profile.clone(),
                            };
                            boundary.check(self.category(i.type_id)?)?;
                            if let Some(roof) = slab.joined {
                                self.slab(roof)?;
                            }
                            self.level(slab.level)?;
                            kind.structure.is_some() && kind.family != self.wall_family
                        }
                        Shape::Opening(o) => {
                            self.wall(o.host)?;
                            self.level(o.level)?;
                            let usable = |v: f64| v.is_finite() && v > 0.0;
                            let sized = |s: OpeningSize| usable(s.width) && usable(s.height);
                            let plain = self.category(i.type_id)? == Category::WallOpenings;
                            kind.size.is_some() != plain
                                && o.size.is_some() == plain
                                && o.size.is_none_or(sized)
                        }
                    };
                    if !fits {
                        return bad(format!("element {id} does not match its type"));
                    }
                    self.check_values(id, &i.values)?;
                }
                Record::Parameter(p) => {
                    check_name(&p.def.name)?;
                    if p.def.data_type == DataType::Choice {
                        return bad(format!("{:?} has an unusable data type", p.def.name));
                    }
                    if let Some(default) = &p.default {
                        self.check_value(default, p.def.data_type, &p.def.name)?;
                    }
                    if let Binding::Family(family) = p.binding {
                        self.family_record(family)?;
                        if p.default.is_none() {
                            return bad(format!("{:?} has no default", p.def.name));
                        }
                        unique(format!("parameter {family}"), &p.def.name)?;
                    }
                }
                Record::Global(g) => {
                    self.check_value(&g.value, g.data_type, &g.name)?;
                    unique("global".into(), &g.name)?;
                    if let Some(report) = g.reports {
                        self.dimension(report.dimension)?;
                        if g.data_type != DataType::Length || g.formula.is_some() {
                            return bad(format!("{:?} cannot say how long something is", g.name));
                        }
                    }
                }
                Record::View(view) => {
                    self.level(view.kind.level())?;
                    view.settings.check(self)?;
                    self.check_view_edges(&view.linework)?;
                    self.check_own_values(Category::Views, &view.values)?;
                    view.phase.map_or(Ok(()), |p| self.phase(p).map(|_| ()))?;
                    view.only.map_or(Ok(()), |a| self.assembly(a).map(|_| ()))?;
                    view.callout_of
                        .map_or(Ok(()), |v| self.view(v).map(|_| ()))?;
                    if let Some(whole) = view.part_of {
                        let whole = self.view(whole)?;
                        if whole.part_of.is_some() || whole.kind != view.kind {
                            return bad("part of a view is of the wrong one");
                        }
                    }
                    view.crop.map_or(Ok(()), crate::view::check_crop)?;
                    if let Some(shape) = &view.crop_shape {
                        crate::crop_shape::check_shape(shape, view.crop)?;
                    }
                    let of = view.kind.level();
                    view.underlay
                        .map_or(Ok(()), |u| self.check_underlay(of, u))?;
                    if let Some(template) = view.template {
                        self.check_template(template, false)?;
                    }
                    if let Some(scope) = view.scope_box {
                        self.scope_box(scope)?;
                    }
                    view.kind.scheme().map_or(Ok(()), |s| self.area_scheme(s))?;
                    if let Some(ParameterId::User(id)) = view.color_by {
                        self.user_parameter(id)?;
                    }
                    if let Some(id) = view.color_scheme
                        && self.color_scheme(id)?.areas != view.kind.scheme()
                    {
                        let why = "a plan has a colour scheme of another kind";
                        return Err(Error::InvalidValue(why.into()));
                    }
                    if let Some(name) = &view.name {
                        check_name(name)?;
                    }
                }
                Record::Schedule(s) => {
                    s.check(self)?;
                    unique("schedule".into(), &s.name)?;
                }
                Record::Sheet(sheet) => {
                    sheet.check(self)?;
                    unique("sheet".into(), &sheet.number)?;
                }
                Record::Project(project) => {
                    project.check_title_blocks()?;
                    crate::guide::check_guides(&project.guides)?;
                    if let Some(problem) = project.problem() {
                        return bad(problem);
                    }
                    crate::browse::check_arrangements(self, &project.browsing)?;
                    project.underlay.map_or(Ok(()), |u| u.check(self))?;
                }
                Record::Phase(phase) => {
                    phase.check()?;
                    unique("phase".into(), &phase.name)?;
                    unique("phase order".into(), &phase.order.to_string())?;
                }
                Record::OptionSet(set) => {
                    set.check(id, self)?;
                    unique("option set".into(), &set.name)?;
                }
                Record::DesignOption(option) => {
                    option.check(self)?;
                    unique(format!("option {}", option.set), &option.name)?;
                }
                Record::GroupKind(name) => unique("group".into(), name)?,
                Record::Group(group) => {
                    if !matches!(self.record(group.kind)?, Record::GroupKind(_)) {
                        return bad(format!("group {id} is not of any kind"));
                    }
                    self.level(group.level)?;
                    check_points(&[group.position])?;
                    group.array.map_or(Ok(()), |a| a.check())?;
                    if !group.rotation.is_finite() || group.members().is_empty() {
                        return bad(format!("group {id} has the wrong contents"));
                    }
                    self.check_members(id, group.members())?;
                    let mut written = group.written().iter();
                    if written.any(|w| self.plan_written_on(*w).is_none()) {
                        return bad(format!("group {id} has the wrong writing"));
                    }
                }
                Record::System(system) => {
                    system.check()?;
                    unique("system".into(), &system.name)?;
                }
                Record::Workset(workset) => {
                    workset.check()?;
                    unique("workset".into(), &workset.name)?;
                }
                Record::LoadCase(case) => unique("load case".into(), &case.name)?,
                Record::Combination(combination) => {
                    self.check_combination(combination)?;
                    unique("combination".into(), &combination.name)?;
                }
                Record::Load(load) => self.check_load(load)?,
                Record::Monitor(monitor) => self.check_monitor(monitor)?,
                // All of it is checked together.
                Record::Received(_) => {}
                Record::Upright(upright) => {
                    self.check_upright(upright)?;
                    unique("upright view".into(), &format!("{:?}", upright.on))?;
                    if let Some(name) = &upright.name {
                        unique("3D view".into(), name)?;
                        if upright.on != Some(crate::Side::Model(id)) {
                            return bad("a 3D view is kept under another number");
                        }
                    }
                }
                Record::Circuit(circuit) => self.check_circuit(id, circuit)?,
                Record::Assembly(assembly) => {
                    assembly.check()?;
                    self.check_members(id, assembly.members())?;
                    unique("assembly".into(), &assembly.name)?;
                }
                Record::Template(template) => {
                    template.settings.check(self)?;
                    unique("view template".into(), &template.name)?;
                }
                Record::Filter(filter) => {
                    filter.check(self)?;
                    unique("filter".into(), &filter.name)?;
                }
                Record::AreaScheme(name) => unique("area scheme".into(), name)?,
                Record::ColorScheme(scheme) => {
                    self.check_color_scheme(scheme)?;
                    unique("colour scheme".into(), &scheme.name)?;
                }
                Record::Material(m) => {
                    self.check_hatch(m.coat.hatch)?;
                    self.check_hatch(m.coat.face)?;
                    unique("material".into(), &m.name)?;
                }
                Record::Pattern(pattern) => {
                    pattern.check()?;
                    unique("fill pattern".into(), &pattern.name)?;
                }
                Record::LinePattern(pattern) => {
                    pattern.check()?;
                    unique("line pattern".into(), &pattern.name)?;
                }
                Record::PhaseFilter(filter) => {
                    check_name(&filter.name)?;
                    unique("phase filter".into(), &filter.name)?;
                }
                Record::Style(s) => {
                    s.style.validate(s.category)?;
                    self.check_graphics(&s.style.graphics)?;
                    self.check_material(s.style.material)?;
                    if !styles.insert((s.category, s.subcategory.clone())) {
                        if let Some(name) = &s.subcategory {
                            return Err(Error::DuplicateName(name.clone()));
                        }
                        return bad("an object style is repeated");
                    }
                }
            }
        }
        if Category::ALL.iter().any(|c| !styles.contains(&(*c, None))) {
            return bad("an object style is missing");
        }
        Ok(())
    }

    fn check_values(&self, target: ElementId, values: &crate::model::Values) -> Result<()> {
        for (id, value) in values {
            let (applies, data_type, name) = match *id {
                ParameterId::BuiltIn(b) => {
                    use crate::BuiltIn::{TextBold, TextHeight, TextItalic};
                    let kept = is_stored(b) || matches!(b, TextHeight | TextBold | TextItalic);
                    let applies = kept && self.built_ins_on(target)?.contains(&b);
                    if let (TextHeight, crate::Value::Length(height)) = (b, value) {
                        check_size(*height, "the height of the text")?;
                    }
                    (applies, b.data_type(), b.name())
                }
                ParameterId::User(id) => {
                    let p = self.user_parameter(id)?;
                    let applies = self.applies_to(p, target)?;
                    (applies, p.def.data_type, p.def.name.as_str())
                }
            };
            if !applies {
                return Err(Error::NotApplicable {
                    parameter: name.into(),
                });
            }
            self.check_value(value, data_type, name)?;
        }
        Ok(())
    }
}
