//! Tools that only look.

use std::collections::BTreeMap;

use paramaxis_core::{
    BuildingModel, Category, Document, ElementId, Hatch, MemberCheck, ParameterScope, ScheduleRow,
    Value, Way, starter,
};
use serde_json::{Map, Value as Json, json};

use crate::args::Args;
use crate::{Outcome, Project};

/// A number with no more digits than mean anything.
pub fn tidy(v: f64) -> Json {
    let v = (v * 1000.0).round() / 1000.0 + 0.0;
    match v.fract() == 0.0 && v.abs() < 1e15 {
        true => json!(v as i64),
        false => json!(v),
    }
}

pub fn at(p: paramaxis_core::Point2) -> Json {
    json!([tidy(p.x), tidy(p.y)])
}

/// A value in the units that people use.
pub fn value(doc: &Document, value: &Value) -> Json {
    match value {
        Value::Length(v) | Value::Number(v) | Value::Currency(v) => tidy(*v),
        Value::Area(v) => tidy(v / 1e6),
        Value::Volume(v) => tidy(v / 1e9),
        Value::Angle(v) => tidy(v.to_degrees()),
        Value::Integer(v) => json!(v),
        Value::YesNo(v) => json!(v),
        Value::Text(v) | Value::Url(v) | Value::Choice(v) => json!(v),
        Value::Element(id) | Value::Material(id) => match id {
            Some(id) => json!({"id": id.number(), "name": doc.name(*id).unwrap_or_default()}),
            None => Json::Null,
        },
    }
}

fn unit(value: &Value) -> Option<&'static str> {
    match value {
        Value::Length(_) => Some("mm"),
        Value::Area(_) => Some("m²"),
        Value::Volume(_) => Some("m³"),
        Value::Angle(_) => Some("degrees"),
        _ => None,
    }
}

/// Every element, as opposed to types, views and the like.
fn elements(doc: &Document) -> Vec<(ElementId, Category)> {
    let mut all = vec![];
    for category in Category::ALL {
        for kind in doc.types_in(*category) {
            all.extend(doc.instances_of(kind).into_iter().map(|id| (id, *category)));
        }
    }
    all.sort();
    all
}

pub fn overview(project: &mut Project) -> Outcome {
    let doc = &project.doc;
    let levels = doc.levels().into_iter().map(|l| {
        json!({
            "id": l.number(),
            "name": doc.name(l).unwrap_or_default(),
            "elevation": tidy(doc.elevation(l).unwrap_or_default()),
        })
    });
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for (_, category) in elements(doc) {
        *counts.entry(category.name()).or_default() += 1;
    }
    let info = doc.project();
    let schedules = doc.schedules().into_iter();
    let schedules = schedules.filter_map(|s| doc.name(s).ok());
    let path = project.path.as_ref().map(|p| p.display().to_string());
    Ok(json!({
        "project": {
            "name": info.name, "number": info.number, "client": info.client,
            "address": info.address, "status": info.status,
        },
        "file": path,
        "true_north": doc.survey().turn,
        "survey_point": doc.survey_point().map(|s| json!({
            "at": [tidy(s.at.x), tidy(s.at.y)], "east": s.east / 1000.0,
            "north": s.north / 1000.0, "height": s.height / 1000.0, "grid": s.grid,
        })),
        "unsaved_changes": doc.state() != project.saved,
        "room_measurement": {
            "edge": doc.room_sums().edge.name(), "areas_only": doc.room_sums().areas_only,
        },
        "levels": levels.collect::<Vec<_>>(),
        "phases": doc.phases().into_iter().map(|p| {
            json!({"id": p.number(), "name": doc.name(p).unwrap_or_default()})
        }).collect::<Vec<_>>(),
        "groups": doc.groups().map(|(id, g)| {
            json!({"id": id.number(), "name": doc.name(id).unwrap_or_default(),
                   "members": g.members().len()})
        }).collect::<Vec<_>>(),
        "global_parameters": doc.global_parameters().into_iter().filter_map(|id| {
            let now = doc.global_value(id).ok()?;
            Some(json!({"id": id.number(), "name": doc.name(id).ok()?, "value": value(doc, &now),
                        "formula": doc.formula(id).ok()?,
                        "group": doc.global_group(id).ok()?.name(),
                        "says_length_of": doc.reported_by(id).map(|d| d.number()), "drives": doc.driven_by(id).iter()
                            .map(|d| d.number()).collect::<Vec<_>>()}))
        }).collect::<Vec<_>>(),
        "project_parameters": doc.project_parameters().into_iter().filter_map(|id| {
            let p = doc.project_parameter(id).ok()?;
            Some(json!({"id": id.number(), "name": p.name, "holds": p.data_type.name(),
                        "per_type": p.scope == ParameterScope::Type, "group": p.group.name(),
                        "shared_guid": p.shared.map(|g| g.to_string()), "about": p.about,
                        "categories": p.categories.iter().map(|c| c.name()).collect::<Vec<_>>()}))
        }).collect::<Vec<_>>(),
        "systems": doc.systems().into_iter().filter_map(|s| doc.name(s).ok()).collect::<Vec<_>>(),
        "circuits": doc.circuits().into_iter().map(|(id, c)| {
            json!({"id": id.number(), "number": c.number, "panel": c.panel.number(),
                   "devices": c.members().iter().map(|m| m.number()).collect::<Vec<_>>(),
                   "rating": c.rating, "load_va": tidy(doc.circuit_load(c))})
        }).collect::<Vec<_>>(),
        "sharing": doc.sharing().map(|s| json!({
            "central_file": s.local.is_none(),
            "user": doc.user(),
            "worksets": doc.worksets().into_iter().filter_map(|id| {
                let workset = doc.workset(id).ok()?;
                Some(json!({"id": id.number(), "name": workset.name, "kept_by": workset.owner}))
            }).collect::<Vec<_>>(),
        })),
        "elements": counts,
        "schedules": schedules.collect::<Vec<_>>(),
        "materials": doc.materials().into_iter().map(|m| {
            let coat = doc.material(m).map(|m| m.coat).ok();
            json!({
                "id": m.number(),
                "name": doc.name(m).unwrap_or_default(),
                "surface": coat.map(|c| c.texture.name()),
                "hatch": coat.map(|c| doc.hatch_name(c.hatch)),
                "face": doc.material(m).map(|m| doc.hatch_name(m.coat.face)).ok(),
                "colour": coat.map(|c| [c.color.r, c.color.g, c.color.b]),
            })
        }).collect::<Vec<_>>(),
        "patterns": doc.hatches().into_iter().filter_map(|(hatch, name)| {
            let Hatch::Own(id) = hatch else { return None };
            Some(json!({"id": id.number(), "name": name}))
        }).collect::<Vec<_>>(),
        "object_styles": object_styles(doc),
        "cad_setups": doc.cad_setups().into_iter().map(|s| json!({
            "name": s.name,
            "used": doc.chosen_cad_setup().as_deref() == Some(s.name.as_str()),
            "layers": s.layers.iter().map(|(what, l)| json!({"of": what, "layer": l.name, "colour": l.color})).collect::<Vec<_>>(),
            "colors": format!("{:?}", s.colors),
            "unit": s.unit.name(),
            "version": s.version.name(),
        })).collect::<Vec<_>>(),
        "library": starter::LIBRARY.iter().map(|e| e.name).collect::<Vec<_>>(),
        "symbols": starter::SYMBOLS.iter().map(|e| e.name).collect::<Vec<_>>(),
        "can_undo": doc.undo_names().take(10).collect::<Vec<_>>(),
    }))
}

/// Object styles that are not as usual, and subcategories of the project's
/// own.
fn object_styles(doc: &Document) -> Vec<Json> {
    let mut all = vec![];
    for category in Category::ALL {
        let parts = doc
            .subcategory_styles(*category)
            .into_iter()
            .map(|(id, n)| (id, Some(n)));
        let whole = doc.object_style_id(*category, None).map(|id| (id, None));
        for (id, part) in whole.into_iter().chain(parts) {
            let Some((_, _, style)) = doc.object_style_of(id) else {
                continue;
            };
            let own = part.is_some() && !doc.is_built_in_style(id);
            if !own && style.graphics.is_usual() && style.material.is_none() {
                continue;
            }
            let g = style.graphics;
            let patterns = doc.line_patterns();
            let pattern = g
                .pattern
                .and_then(|p| patterns.iter().find(|(q, _)| *q == p));
            all.push(json!({
                "category": category.name(),
                "subcategory": part,
                "own": own,
                "color": g.color.map(|c| c.hex()),
                "weight": g.weight,
                "cut_weight": g.cut_weight,
                "pattern": pattern.map(|(_, d)| d.name),
                "material": style.material.and_then(|m| doc.name(m).ok()),
            }));
        }
    }
    all
}

/// Clashes between two sets of categories, and faults in the services.
pub fn check(project: &mut Project, args: &Args<'_>) -> Outcome {
    let (doc, model) = (&project.doc, &project.model);
    let limit = args.number_or("limit", 100.0)?.clamp(1.0, 1000.0) as usize;
    let mut out = Map::new();
    let sides = [args.get("any_of"), args.get("with_any_of")];
    if sides.iter().any(Option::is_some) {
        let (a, b) = (args.categories("any_of")?, args.categories("with_any_of")?);
        let found = model.clashes(doc, &a, &b);
        let listed = found.iter().take(limit).map(|c| {
            let [first, second] = c.pair.map(ElementId::number);
            json!({"ids": [first, second], "at": at(c.at), "elevation": tidy(c.elevation),
                   "overlap_m3": tidy(c.volume / 1e9)})
        });
        out.insert("clashes".into(), listed.collect());
        out.insert("clashes_found".into(), json!(found.len()));
    }
    let faults = doc.faults(model);
    let listed = faults.iter().take(limit);
    let listed = listed.map(|f| json!({"id": f.element.number(), "problem": f.problem}));
    out.insert("services".into(), listed.collect());
    out.insert("services_found".into(), json!(faults.len()));
    Ok(Json::Object(out))
}

/// Flow and pressure along each system of ducts and pipes.
pub fn flows(project: &mut Project) -> Outcome {
    let doc = &project.doc;
    let all = doc.flows(&project.model);
    let all = all.iter().map(|b| {
        let terminals = b.terminals.iter().map(|t| {
            json!({"id": t.element.number(), "flow": tidy(t.flow), "pressure_lost_pa": tidy(t.loss)})
        });
        let sections = b.sections.iter().map(|s| {
            json!({"run": s.run.number(), "length": tidy(s.length), "flow": tidy(s.flow),
                   "velocity": tidy(s.velocity), "friction_pa": tidy(s.friction),
                   "fitting_pa": tidy(s.fitting)})
        });
        json!({
            "system": doc.name(b.system).unwrap_or_default(),
            "driven_by": b.source.map(ElementId::number),
            "problem": b.problem,
            "runs": b.runs.iter().map(|r| r.number()).collect::<Vec<_>>(),
            "flow": tidy(b.flow()),
            "pressure_lost_pa": tidy(b.loss()),
            "terminals": terminals.collect::<Vec<_>>(),
            "sections": sections.collect::<Vec<_>>(),
        })
    });
    Ok(json!({"systems": all.collect::<Vec<_>>()}))
}

/// Steady-state heating and cooling for each room.
pub fn loads(project: &mut Project, args: &Args<'_>) -> Outcome {
    let mut climate = project.doc.energy().climate;
    for (key, field) in [
        ("winter_outside", &mut climate.winter_outside),
        ("winter_inside", &mut climate.winter_inside),
        ("summer_outside", &mut climate.summer_outside),
        ("summer_inside", &mut climate.summer_inside),
        ("air_changes", &mut climate.air_changes),
        ("gains", &mut climate.gains),
        ("wall_u", &mut climate.wall),
        ("window_u", &mut climate.window),
        ("door_u", &mut climate.door),
        ("roof_u", &mut climate.roof),
        ("floor_u", &mut climate.floor),
    ] {
        *field = args.number_or(key, *field)?;
    }
    if let Some(problem) = climate.problem() {
        return Err(problem.into());
    }
    let loads = project.doc.room_loads(&project.model, &climate);
    let rooms = loads.iter().map(|l| {
        json!({
            "room": l.room.map(ElementId::number), "area": tidy(l.area),
            "outside_wall": tidy(l.walls), "window": tidy(l.windows), "door": tidy(l.doors),
            "roof": tidy(l.roof), "ground_floor": tidy(l.floor),
            "heating_w": tidy(l.heating()), "cooling_w": tidy(l.cooling()),
            "sun_w": tidy(l.sun),
        })
    });
    Ok(json!({
        "indicative": paramaxis_core::indicative::LOADS,
        "rooms": rooms.collect::<Vec<_>>(),
    }))
}

/// What the rooms need in a year, and what that assumes.
pub fn energy(project: &mut Project) -> Outcome {
    let settings = project.doc.energy();
    let model = project.doc.energy_model(&project.model, &settings);
    if model.spaces.is_empty() {
        return Err("there are no enclosed rooms".into());
    }
    let year = model.year(&settings);
    let [walls, glass, doors, roofs, floors] = model.envelope().map(tidy);
    let months = year.months.iter().map(|m| {
        json!({
            "lost": tidy(m.loss), "sun": tidy(m.sun), "inside_gains": tidy(m.inside),
            "heating": tidy(m.heating), "cooling": tidy(m.cooling),
        })
    });
    let spaces = year.spaces.iter().map(|(room, heating, cooling)| {
        json!({"room": room.number(), "heating": tidy(*heating), "cooling": tidy(*cooling)})
    });
    Ok(json!({
        "indicative": paramaxis_core::indicative::ENERGY,
        "heating_kwh": tidy(year.heating()),
        "cooling_kwh": tidy(year.cooling()),
        "bought_kwh": tidy(
            year.heating() / settings.heating_efficiency
                + year.cooling() / settings.cooling_efficiency
        ),
        "months_kwh": months.collect::<Vec<_>>(),
        "rooms_kwh": spaces.collect::<Vec<_>>(),
        "envelope_m2": {
            "walls": walls, "glass": glass, "doors": doors, "roofs": roofs, "floors": floors,
        },
        "assumed": serde_json::to_value(settings).map_err(|e| e.to_string())?,
    }))
}

fn used(check: MemberCheck) -> Json {
    match check {
        MemberCheck::Used { share, by } => json!({"share": tidy(share), "governed_by": by}),
        MemberCheck::NoBars => json!("not checked: it has no reinforcement"),
        MemberCheck::NotCovered => json!(null),
    }
}

/// Forces in the structure under each combination of loads.
pub fn structure(project: &mut Project, args: &Args<'_>) -> Outcome {
    let doc = &project.doc;
    let usual = paramaxis_core::Joints::default();
    let joints = paramaxis_core::Joints {
        beams_pinned: args
            .get("beams_pinned")
            .map_or(Ok(usual.beams_pinned), |_| args.flag("beams_pinned"))?,
        feet_fixed: args
            .get("feet_fixed")
            .map_or(Ok(usual.feet_fixed), |_| args.flag("feet_fixed"))?,
    };
    let wanted = args.optional("grade")?.unwrap_or("S355");
    let mut grades = paramaxis_core::Grade::ALL.into_iter();
    let grade = grades.find(|g| g.name().eq_ignore_ascii_case(wanted));
    let wanted = args.optional("concrete")?.unwrap_or("C30/37");
    let mut mixes = paramaxis_core::ConcreteGrade::ALL.into_iter();
    let concrete = mixes.find(|g| g.name().eq_ignore_ascii_case(wanted));
    let wanted = args.optional("timber")?.unwrap_or("C24");
    let mut woods = paramaxis_core::TimberGrade::ALL.into_iter();
    let timber = woods.find(|g| g.name().eq_ignore_ascii_case(wanted));
    let rules = paramaxis_core::MemberRules {
        timber: timber.ok_or("\"timber\" must be C16, C24 or GL24h")?,
        steel: paramaxis_core::SteelRules {
            grade: grade.ok_or("\"grade\" must be S275 or S355")?,
            restrained: args.flag("beams_restrained")?,
        },
        concrete: concrete.ok_or("\"concrete\" must be C25/30, C30/37, C35/45 or C40/50")?,
    };
    let analysis = doc.analyse(&project.model, &joints);
    let results = analysis.results.iter().map(|r| {
        let checks = doc.check_strength(r, &rules);
        let members = r.members.iter().zip(checks).map(|(m, check)| {
            json!({"id": m.element.number(), "length": tidy(m.length),
            "moment_knm": tidy(m.moment), "minor_moment_knm": tidy(m.minor_moment),
            "shear_kn": tidy(m.shear), "push_kn": tidy(m.axial[0]),
            "pull_kn": tidy(m.axial[1]), "stress_n_mm2": tidy(m.stress),
            "sag": tidy(m.sag), "moved": tidy(m.moved),
            "strength_used": used(check)})
        });
        let reactions = r.reactions.iter().map(
            |s| json!({"id": s.element.number(), "at": at(s.at), "force_kn": s.force.map(tidy)}),
        );
        let connections = doc.check_connections(r, &joints, &rules).into_iter();
        let connections = connections.map(|(id, member, check)| {
            json!({"id": id.number(), "member": member.number(), "strength_used": used(check)})
        });
        json!({"combination": doc.name(r.combination).unwrap_or_default(),
               "connections": connections.collect::<Vec<_>>(),
               "members": members.collect::<Vec<_>>(),
               "reactions": reactions.collect::<Vec<_>>()})
    });
    let unsound = analysis.unsound.iter().map(|u| {
        json!({"ids": u.members.iter().map(|m| m.number()).collect::<Vec<_>>(),
               "problem": u.problem})
    });
    Ok(json!({"indicative": paramaxis_core::indicative::STRUCTURE,
               "combinations": results.collect::<Vec<_>>(), "not_worked_out": unsound.collect::<Vec<_>>()}))
}

/// What something is, and roughly where.
fn brief(doc: &Document, id: ElementId, category: Category) -> Json {
    let mut out = Map::new();
    out.insert("id".into(), json!(id.number()));
    out.insert("category".into(), json!(category.name()));
    if let Ok(kind) = doc.type_of(id) {
        let name = doc.name(kind).unwrap_or_default();
        out.insert("type".into(), json!({"id": kind.number(), "name": name}));
    }
    if let Ok(parameters) = doc.parameters(id) {
        for (key, names) in [
            ("level", &["Level", "Base Constraint"][..]),
            ("name", &["Name"]),
            ("number", &["Number"]),
            ("mark", &["Mark"]),
        ] {
            let found = parameters.iter().find(|p| names.contains(&p.name.as_str()));
            let shown = found.and_then(|p| p.value.as_ref()).map(|v| value(doc, v));
            let blank = |v: &Json| v.is_null() || *v == "";
            if let Some(shown) = shown.filter(|v| !blank(v)) {
                let shown = shown.get("name").cloned().unwrap_or(shown);
                out.insert(key.into(), shown);
            }
        }
    }
    if let Some(anchor) = doc.anchor(id) {
        out.insert("at".into(), at(anchor));
    }
    Json::Object(out)
}

/// The level that something is on.
fn level_of(doc: &Document, id: ElementId) -> Option<ElementId> {
    let parameters = doc.parameters(id).ok()?;
    let names = ["Level", "Base Constraint"];
    let level = parameters
        .iter()
        .find(|p| names.contains(&p.name.as_str()))?;
    match level.value {
        Some(Value::Element(level)) => level,
        _ => None,
    }
}

pub fn list(project: &mut Project, args: &Args<'_>) -> Outcome {
    let doc = &project.doc;
    let names = crate::Names::new();
    let category = args.category("category")?;
    let level = args.get("level").map(|_| args.level(doc, &names, "level"));
    let level = level.transpose()?;
    let kind = args.get("type").map(|_| args.id(doc, &names, "type"));
    let kind = kind.transpose()?;
    let within = args.get("within").map(|_| args.points("within"));
    let within = match within.transpose()?.as_deref() {
        None => None,
        Some([a, b]) => Some((*a, *b)),
        Some(_) => return Err("\"within\" must be two points".into()),
    };
    let offset = args.number_or("offset", 0.0)? as usize;
    let limit = args.number_or("limit", 100.0)?.clamp(1.0, 1000.0) as usize;
    let inside = |id: ElementId| {
        let Some((a, b)) = within else { return true };
        let between = |v: f64, a: f64, b: f64| v >= a.min(b) && v <= a.max(b);
        let points = doc.plan_extent(id);
        let mut points = points.iter();
        points.any(|p| between(p.x, a.x, b.x) && between(p.y, a.y, b.y))
    };
    let found: Vec<_> = elements(doc)
        .into_iter()
        .filter(|(_, c)| category.is_none_or(|wanted| wanted == *c))
        .filter(|(id, _)| kind.is_none_or(|k| doc.type_of(*id) == Ok(k)))
        .filter(|(id, _)| level.is_none_or(|l| level_of(doc, *id) == Some(l)))
        .filter(|(id, _)| inside(*id))
        .collect();
    let shown = found.iter().skip(offset).take(limit);
    let shown: Vec<_> = shown.map(|(id, c)| brief(doc, *id, *c)).collect();
    let more = found.len() > offset.saturating_add(shown.len());
    Ok(json!({"total": found.len(), "more": more, "elements": shown}))
}

/// The shape of something as built.
fn geometry(model: &BuildingModel, doc: &Document, id: ElementId) -> Json {
    if let Some(wall) = model.walls().get(&id) {
        let g = &wall.geometry;
        let openings = wall.openings().iter().map(|o| {
            json!({
                "id": o.id.number(), "category": o.category.name(),
                "from": tidy(o.from), "to": tidy(o.to),
                "sill": tidy(o.bottom), "head": tidy(o.top),
            })
        });
        let mut out = json!({
            "start": at(g.centerline.start), "end": at(g.centerline.end),
            "bottom": tidy(g.base_elevation), "top": tidy(g.top_elevation),
            "openings": openings.collect::<Vec<_>>(),
            "about": "start and end are of the centreline, and openings are measured along it",
        });
        if let Some(outline) = doc
            .has_wall_profile(id)
            .then(|| doc.wall_profile(id).ok()?.loops.pop())
            .flatten()
        {
            let outline: Vec<_> = outline.into_iter().map(at).collect();
            out["profile"] = json!(outline);
        }
        if let Ok(grid) = doc.glazing(id) {
            let at = |way| {
                grid.lines(way)
                    .iter()
                    .map(|l| tidy(l.at))
                    .collect::<Vec<_>>()
            };
            out["curtain_grid"] = json!({
                "upright": at(Way::Upright), "level": at(Way::Level),
                "by_hand": doc.has_own_grid(id),
                "not_glass": grid.panels().iter().map(|(p, panel)| json!({
                    "at": [tidy(p.x), tidy(p.y)],
                    "panel": panel.name().to_lowercase(),
                    "type": match panel {
                        paramaxis_core::Panel::Wall(kind) => Some(kind.number()),
                        _ => None,
                    },
                })).collect::<Vec<_>>(),
            });
        }
        if g.centerline.is_arc() {
            let middle = g.centerline.at(g.centerline.length() / 2.0);
            out["through"] = at(middle);
        }
        return out;
    }
    let outline = |l: &[paramaxis_core::Point2]| l.iter().map(|p| at(*p)).collect::<Vec<_>>();
    if let Some(slab) = model.slabs().get(&id) {
        return json!({
            "outlines": slab.loops.iter().map(|l| outline(l)).collect::<Vec<_>>(),
            "bottom": tidy(slab.bottom), "top": tidy(slab.top),
            "slopes": !slab.faces.is_empty(),
        });
    }
    if let Some(room) = model.rooms().get(&id) {
        return match room.enclosure() {
            Some(space) => json!({
                "outline": outline(&space.outline),
                "islands": space.islands.iter().map(|l| outline(l)).collect::<Vec<_>>(),
                "bottom": tidy(room.bottom), "top": tidy(room.top),
            }),
            None => json!({"problem": "it is not enclosed"}),
        };
    }
    let points = doc.plan_extent(id);
    let mut out = json!({"points": outline(&points)});
    if let Some(component) = model.components().get(&id) {
        let corners = component.prisms.iter().flat_map(|p| &p.outline);
        let (xs, ys): (Vec<f64>, Vec<f64>) = corners.map(|p| (p.x, p.y)).unzip();
        let ends = |v: &[f64]| {
            let low = v.iter().copied().fold(f64::MAX, f64::min);
            [low, v.iter().copied().fold(f64::MIN, f64::max)]
        };
        if !xs.is_empty() {
            let ([x0, x1], [y0, y1]) = (ends(&xs), ends(&ys));
            let (bottom, top) = component.extent();
            out = json!({
                "position": at(component.position),
                "box": [[tidy(x0), tidy(y0)], [tidy(x1), tidy(y1)]],
                "bottom": tidy(bottom), "top": tidy(top),
            });
        }
    }
    out
}

pub fn get(project: &mut Project, args: &Args<'_>) -> Outcome {
    let (doc, model) = (&project.doc, &project.model);
    let ids = args.ids(doc, &crate::Names::new(), "ids")?;
    if ids.len() > 100 {
        return Err("ask for no more than 100 at once".into());
    }
    let all = ids.into_iter().map(|id| {
        let category = doc.category(id).map_err(|e| e.to_string())?;
        let is_element = doc.type_of(id).is_ok();
        let mut out = match is_element {
            true => brief(doc, id, category),
            false => json!({
                "id": id.number(), "category": category.name(),
                "name": doc.name(id).unwrap_or_default(),
            }),
        };
        let only = std::collections::BTreeSet::from([id]);
        let parameters = match is_element {
            // Worked out with joins and openings taken into account.
            true => doc.common_parameters(&only, Some(model)),
            false => doc.parameters(id),
        };
        let parameters = parameters.unwrap_or_default().into_iter().map(|p| {
            let mut about = json!({
                "name": p.name,
                "value": p.value.as_ref().map(|v| value(doc, v)),
                "can_set": !p.read_only,
            });
            if let Some(unit) = p.value.as_ref().and_then(unit) {
                about["unit"] = json!(unit);
            }
            about
        });
        out["parameters"] = parameters.collect();
        // Some lines that are drawn by hand say more than their category.
        match doc.draft(id) {
            Some(paramaxis_core::Draft::Cloud { revision, .. }) => {
                out["drawn"] = json!({"as": "revision cloud", "revision": revision});
            }
            Some(paramaxis_core::Draft::Matchline { everywhere, .. }) => {
                out["drawn"] = json!({"as": "matchline", "on_every_plan": everywhere});
            }
            _ => {}
        }
        if is_element {
            out["geometry"] = geometry(model, doc, id);
            let otherwise = doc.drawn_otherwise(id);
            if !otherwise.is_empty() {
                out["drawn_otherwise"] = otherwise
                    .into_iter()
                    .map(|(view, g)| {
                        let named = |id| doc.name(id).unwrap_or_default().to_string();
                        let view = match view {
                            Ok(plan) => named(plan),
                            Err(None) => "3D".into(),
                            Err(Some(paramaxis_core::Side::Facing(f))) => format!("{f:?}"),
                            Err(Some(
                                paramaxis_core::Side::Section(v)
                                | paramaxis_core::Side::Model(v)
                                | paramaxis_core::Side::Sheet(v),
                            )) => named(v),
                        };
                        let patterns = doc.line_patterns();
                        let pattern = g
                            .pattern
                            .and_then(|p| patterns.into_iter().find(|(q, _)| *q == p));
                        json!({"view": view, "color": g.color.map(|c| c.hex()),
                            "halftone": g.halftone, "weight": g.weight, "cut_weight": g.cut_weight,
                            "pattern": pattern.map(|(_, d)| d.name)})
                    })
                    .collect();
            }
        }
        Ok(out)
    });
    let all = all.collect::<Result<Vec<_>, String>>()?;
    Ok(json!({"elements": all}))
}

pub fn types(project: &mut Project, args: &Args<'_>) -> Outcome {
    let doc = &project.doc;
    let wanted = args.category("category")?;
    let categories = Category::ALL.iter();
    let categories = categories.filter(|c| wanted.is_none_or(|w| w == **c));
    let mut all = vec![];
    for category in categories {
        for kind in doc.types_in(*category) {
            let family = doc.family_of(kind).and_then(|f| doc.name(f));
            let mut out = json!({
                "id": kind.number(),
                "category": category.name(),
                "family": family.unwrap_or_default(),
                "name": doc.name(kind).unwrap_or_default(),
            });
            if let Ok(structure) = doc.structure(kind) {
                let layers = structure.exterior().iter();
                let layers = layers.chain(structure.core()).chain(structure.interior());
                let layers = layers.map(|l| {
                    let material = l.material.and_then(|m| doc.name(m).ok());
                    json!({"thickness": tidy(l.thickness), "material": material})
                });
                out["thickness"] = tidy(structure.width());
                out["layers"] = layers.collect();
            }
            for name in ["Width", "Height", "Depth"] {
                let parameters = doc.parameters(kind).unwrap_or_default();
                let size = parameters.iter().find(|p| p.name == name);
                if let Some(v @ Value::Length(_)) = size.and_then(|p| p.value.as_ref())
                    && out.get("thickness").is_none()
                {
                    out[name.to_lowercase()] = value(doc, v);
                }
            }
            if doc.curtain_grid(kind).is_some() {
                out["curtain_wall"] = json!(true);
            }
            all.push(out);
        }
    }
    Ok(json!({"types": all}))
}

pub fn schedule(project: &mut Project, args: &Args<'_>) -> Outcome {
    const MOST: usize = 1000;
    let doc = &project.doc;
    let name = args.text("name")?;
    let all = doc.schedules();
    let named = |s: &&ElementId| doc.name(**s).is_ok_and(|n| n.eq_ignore_ascii_case(name));
    let id = all.iter().find(named).ok_or_else(|| {
        let names: Vec<_> = all.iter().filter_map(|s| doc.name(*s).ok()).collect();
        format!(
            "there is no schedule {name:?}. There are: {}",
            names.join(", ")
        )
    })?;
    let wrong = |e: paramaxis_core::Error| e.to_string();
    let schedule = doc.schedule(*id).map_err(wrong)?;
    let model = &*doc.model_listed(*id, &project.model);
    let rows = doc.schedule_rows(*id, model).map_err(wrong)?;
    let worked = doc.schedule_worked(schedule, &rows, model);
    let total = rows.len();
    let shown = |v: Option<&Value>| match v.map(|v| value(doc, v)) {
        // A name says enough in a table.
        Some(v) => v.get("name").cloned().unwrap_or(v),
        None => Json::Null,
    };
    let rows = rows.into_iter().take(MOST).map(|row| match row {
        ScheduleRow::Elements(ids) => {
            let cells = schedule.fields.iter().map(|f| {
                shown(
                    doc.schedule_cell(schedule, f, &ids, model, &worked)
                        .as_ref(),
                )
            });
            let cells: Vec<_> = cells.collect();
            let ids: Vec<_> = ids.iter().map(|i| i.number()).collect();
            json!({"ids": ids, "cells": cells})
        }
        ScheduleRow::Header(title) => json!({"header": title}),
        ScheduleRow::Blank => json!({"blank": true}),
        ScheduleRow::Footer {
            title,
            count,
            totals,
        } => {
            let totals: Vec<_> = totals.iter().map(|t| shown(t.as_ref())).collect();
            json!({"footer": title, "count": count, "totals": totals})
        }
    });
    Ok(json!({
        "name": schedule.name,
        "category": schedule.category.name(),
        "headings": schedule.fields.iter().map(|f| match schedule.is_share(f.column) {
            true => format!("{} (%)", f.heading),
            false => f.heading.clone(),
        }).collect::<Vec<_>>(),
        "headings_over": schedule.headings_over(),
        "total_rows": total,
        "rows": rows.collect::<Vec<_>>(),
        "units": "mm, m², m³ and degrees",
    }))
}
