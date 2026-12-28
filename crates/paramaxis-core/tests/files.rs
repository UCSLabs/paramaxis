//! Saving and opening.

mod common;
use common::*;
use paramaxis_core::*;

/// A document with at least one of every kind of record.
fn everything() -> (Project, ElementId) {
    let mut p = project();
    let mut placement = p.placement(WallExtent::UpToLevel(p.l2));
    // Numbers with no exact short decimal form.
    placement.line = line(0.1 + 0.2, 1.0 / 3.0, 4321.987654321, 1e-7);
    placement.flipped = true;
    placement.location_line = LocationLine::CoreFaceExterior;
    let wall = p.wall(&placement);
    let (l1, ty) = (p.l1, p.doc.default_wall_type());
    p.doc
        .transact("Everything", |t| {
            let brick = t.add_material("Brick \"red\"\n".trim())?;
            let mut look = t.material(brick)?.clone();
            look.coat.texture = Texture::Block;
            let mut courses = Pattern::plain("Courses", 12.5, 75.0, Some(0.1 + 0.2));
            courses.is_real = true;
            courses.families[0].dashes = vec![1.0 / 3.0, -2.0, 0.0].into();
            look.coat.hatch = Hatch::Own(t.add_pattern(courses)?);
            let mask = t.masking_type()?;
            let metres = t.types_in(Category::Dimensions)[0];
            let style = DimensionStyle {
                tick: TickMark::Arrow,
                unit: LengthUnit::Metres,
                places: 2,
                suffix: " m".into(),
                also: Some(LengthUnit::FeetAndInches),
                under: true,
                ..t.dimension_style(metres)?
            };
            t.set_dimension_style(metres, style)?;
            let style = RegionStyle {
                hatch: look.coat.hatch,
                ..t.region_style(mask)?
            };
            t.set_region_style(mask, style)?;
            look.manufacturer = "Kiln & Co".into();
            look.coat.face = Hatch::Brickwork;
            t.set_material(brick, look)?;
            let mut layer = Layer::new(LayerFunction::Structure, 215.0);
            layer.material = Some(brick);
            let structure = WallStructure::new(vec![], vec![layer], vec![])?;
            t.set_structure(ty, structure)?;
            let wrapped = t.duplicate_type(ty, "Wrapped")?;
            let finish = Layer {
                wraps: Some(false),
                ..Layer::new(LayerFunction::Finish, 12.0)
            };
            let core = vec![Layer::new(LayerFunction::Structure, 100.0)];
            let wrapping = paramaxis_core::Wrapping {
                openings: paramaxis_core::Wrap::Both,
                ends: paramaxis_core::Wrap::Exterior,
            };
            let structure = WallStructure::new(vec![finish], core, vec![])?;
            t.set_structure(wrapped, structure.with_wrapping(wrapping))?;
            t.add_subcategory(Category::Walls, "Trim")?;
            let shared = NewParameter {
                shared: Some(SharedGuid(u128::MAX - 7)),
                about: "What is on the outside – “skin”".into(),
                ..NewParameter::new("Skin", DataType::Material, ParameterScope::Instance)
            };
            let skin = t.add_project_parameter(shared, &[Category::Walls])?;
            t.set_parameter(wall, skin, Value::Material(Some(brick)))?;
            t.set_parameter(wall, BuiltIn::Mark, Value::Text("W1 – ü".into()))?;
            t.set_wall_join(wall, 0, WallJoin::Square)?;
            t.set_wall_join(wall, 1, WallJoin::Free)?;

            let desk = t.load_family("Desk", Category::Furniture)?;
            let add = |t: &mut Transaction<'_>, name| {
                let def = NewParameter::new(name, DataType::Length, ParameterScope::Type);
                t.add_family_parameter(desk, def, Value::Length(600.0))
            };
            let half = add(t, "Half Depth")?;
            let depth = add(t, "Depth")?;
            t.set_formula(half, Some("Depth / 2"))?;
            let desk_type = t.create_type(desk, "A")?;
            t.set_parameter(desk_type, depth, Value::Length(750.0))?;
            t.place_component(desk_type, l1, 10.0, Point2::new(1.0, 2.0))?;
            t.create_in_place_family("Plinth", Category::GenericModels)?;
            let doors = t.load_family("Door", Category::Doors)?;
            let door = t.create_type(doors, "926")?;
            t.place_opening(&OpeningPlacement {
                type_id: door,
                host: wall,
                level: l1,
                along: 1500.0,
                sill: 0.0,
                opens_out: true,
                hinge_far: false,
            })?;
            let floors = t.system_family(Category::Floors).unwrap();
            let floor = t.types_of(floors)[0];
            let corner = |x, y| Point2::new(x, y);
            let outline = vec![
                corner(0.0, 0.0),
                corner(0.1 + 0.2, 4000.0),
                corner(5000.0, 0.0),
            ];
            let tiled = t.create_slab(floor, l1, 0.0, vec![outline])?;
            t.set_parameter(tiled, BuiltIn::PatternAcross, Value::Length(0.1 + 0.2))?;
            t.set_parameter(tiled, BuiltIn::PatternTurn, Value::Angle(1.0 / 3.0))?;
            t.set_parameter(tiled, BuiltIn::SpanDirection, Value::Angle(0.25))?;
            t.set_parameter(tiled, BuiltIn::SpansBothWays, Value::YesNo(true))?;
            let way = Draft::Way {
                of: tiled,
                at: corner(1000.0, 1000.0),
            };
            t.create_draft(t.views()[0].0, way)?;
            let roofs = t.types_in(Category::Roofs)[0];
            let slopes = vec![vec![Some(0.5), None, Some(0.1 + 0.2), Some(0.5)]];
            let corners = [(0.0, 0.0), (6000.0, 0.0), (6000.0, 5000.0), (0.0, 5000.0)];
            let loops = vec![corners.map(|(x, y)| corner(x, y)).to_vec()];
            let roof = t.create_slab(
                roofs,
                l1,
                2800.0,
                Boundary {
                    profile: None,
                    loops,
                    slopes,
                    bulges: vec![],
                },
            )?;
            t.attach_top(wall, Some(roof))?;
            t.attach_base(wall, Some(tiled))?;
            let cabin = [
                (1000.0, 500.0),
                (2500.0, 500.0),
                (2500.0, 4000.0),
                (1000.0, 4000.0),
            ];
            let cabin = vec![cabin.map(|(x, y)| corner(x, y)).to_vec()];
            let cabin = t.create_slab(roofs, l1, 3400.0, cabin)?;
            t.join_roof(cabin, Some(roof))?;
            let far = |x: f64, y: f64| corner(x, y + 500_000.0);
            let roof = |t: &mut Transaction<'_>, [x, y, u, v]: [f64; 4], up, along: bool| {
                let slopes = [along, !along, along, !along].map(|s| s.then_some(0.5));
                let shape = Boundary {
                    profile: None,
                    loops: vec![vec![far(x, y), far(u, y), far(u, v), far(x, v)]],
                    slopes: vec![slopes.to_vec()],
                    bulges: vec![],
                };
                t.create_slab(roofs, l1, up, shape)
            };
            let main = roof(t, [0.0, 0.0, 10e3, 8e3], 3000.0, true)?;
            let small = roof(t, [3e3, 700.0, 7e3, 4e3], 3900.0, false)?;
            for (a, b) in [
                (far(3300.0, 1e3), far(6700.0, 1e3)),
                (far(3300.0, 1e3), far(3300.0, 3500.0)),
                (far(6700.0, 1e3), far(6700.0, 3500.0)),
            ] {
                let (kind, up) = (t.default_wall_type(), WallExtent::Up(5200.0));
                t.create_wall(&WallPlacement::new(kind, l1, Line2::new(a, b), up))?;
            }
            t.create_dormer(main, small)?;
            let side = line(0.0, -170_000.0, 1000.0, -170_000.0);
            let vault = [corner(0.0, 0.1), corner(1500.0, 700.0), corner(3000.0, 0.0)];
            t.create_extruded_roof(roofs, l1, side, &vault, 1000.0 / 3.0, true)?;
            let tall = t.create_room(l1, corner(1.0, 2.0))?;
            t.set_parameter(tall, BuiltIn::UpperLimit, Value::Element(Some(p.l2)))?;
            t.set_parameter(tall, BuiltIn::LimitOffset, Value::Length(-0.1 - 0.2))?;
            let stair = t.types_in(Category::Stairs)[0];
            let up = TopConstraint::Unconnected { height: 1000.0 };
            let run = line(0.0, 0.0, 1500.0, 0.0);
            let stairs = t.create_stair(stair, l1, up, 900.0, vec![run])?;
            t.set_parameter(stairs, BuiltIn::HasWinders, Value::YesNo(true))?;
            let numbers = Draft::Steps {
                stair: stairs,
                aside: -1.0 / 3.0,
                risers: true,
                first: 7,
            };
            t.create_draft(t.views()[0].0, numbers)?;
            let dog = [
                line(0.0, 0.0, 0.0, 2000.0),
                line(1200.0, 2000.0, 1200.0, 0.0),
            ];
            let dog = t.create_stair(stair, l1, up, 1000.0, dog.to_vec())?;
            let mut landings = t.stair_landings(dog)?;
            landings.bulges = vec![vec![0.0; landings.loops[0].len()]];
            landings.bulges[0][2] = 0.1;
            t.set_stair_landings(dog, Some(landings))?;
            let wide = [
                (-700.0, 0.0),
                (500.0, 0.0),
                (500.0, 2000.0),
                (-500.0, 2000.0),
            ];
            let wide = wide.map(|(x, y)| corner(x, y)).to_vec();
            t.set_stair_run(dog, 0, vec![wide].into())?;
            let over = t.levels_over_stair(stairs).last().copied();
            t.continue_stair(stairs, over)?;
            let ends = [corner(60_000.0, 0.1), corner(61_000.0, 0.0)];
            t.create_spiral_stair(stair, l1, up, 900.0, ends, true)?;
            let rail = t.create_railing(l1, vec![corner(0.0, 0.0), corner(900.0, 0.0)])?;
            t.host_railing(rail, Some(stairs))?;
            let bars = t.duplicate_type(t.type_of(rail)?, "Bars")?;
            t.set_parameter(bars, BuiltIn::LowerRails, Value::Integer(4))?;
            t.set_parameter(bars, BuiltIn::PostSpacing, Value::Length(800.0))?;
            t.set_parameter(bars, BuiltIn::BalusterSpacing, Value::Length(120.0))?;
            t.set_parameter(bars, BuiltIn::GlassPanels, Value::YesNo(true))?;
            let bronze = Value::Material(Some(t.add_material("Bronze")?));
            t.set_parameter(bars, BuiltIn::RailMaterial, bronze.clone())?;
            t.change_type(rail, bars)?;
            t.set_parameter(dog, BuiltIn::StairRailing, Value::Element(Some(bars)))?;
            t.set_parameter(dog, BuiltIn::CutsFloors, Value::YesNo(true))?;
            let curtain = t.duplicate_type(t.default_wall_type(), "Curtain")?;
            let grid = CurtainGrid {
                width: 900.0,
                height: 900.0,
                mullion: 50.0,
            };
            t.set_curtain_grid(curtain, Some(grid))?;
            t.set_parameter(curtain, BuiltIn::FrameMaterial, bronze.clone())?;
            let glazed = line(0.0, -180_000.0, 4000.0, -180_000.0);
            let glazed = WallPlacement::new(curtain, l1, glazed, WallExtent::Up(2700.0));
            let glazed = t.create_wall(&glazed)?;
            let brick_panel = t.default_wall_type();
            t.edit_glazing(glazed, |g, size| {
                g.add(size, Way::Upright, 1000.0 / 3.0, Some(100.0))?;
                g.set_bar(size, (Way::Level, 900.0), Some(100.0), Bar::Joint)?;
                g.set_panel(size, corner(1000.1, 1000.0), Panel::Solid)?;
                g.set_bare(Rim::Top, true);
                g.set_panel(size, corner(2000.0, 1000.0), Panel::Wall(brick_panel))
            })?;
            let stool = t.load_family("Stool", Category::Furniture)?;
            t.add_subcategory(Category::Furniture, "Cushion")?;
            let cushion = Graphics {
                color: Some(Color { r: 0, g: 90, b: 0 }),
                ..Graphics::default()
            };
            let cushion = ObjectStyle {
                graphics: cushion,
                material: None,
            };
            t.set_object_style(Category::Furniture, Some("Cushion"), cushion)?;
            let seat = Solid {
                name: "Seat".into(),
                shape: SolidShape::Cylinder {
                    centre: ["0".into(), "0".into()],
                    radius: "200".into(),
                    from: "400".into(),
                    to: "450".into(),
                },
                color: Color { r: 9, g: 9, b: 9 },
                visible: "1 < 2".into(),
                material: String::new(),
                in_plan: true,
                when_cut: true,
                in_front: false,
                in_side: true,
                levels: Levels::new([DetailLevel::Medium, DetailLevel::Fine]),
                void: false,
                part: "Cushion".into(),
            };
            let place = |x: &str, y: &str| [x.to_string(), y.to_string()];
            let path = vec![place("0", "0"), place("0.1 + 0.2", "90"), place("90", "90")];
            let shaped = |shape, void| Solid {
                shape,
                void,
                ..seat.clone()
            };
            let (from, to) = ("0".to_string(), "40".to_string());
            let solids = vec![
                seat.clone(),
                shaped(
                    SolidShape::Blend {
                        corners: path.clone(),
                        top: path.clone(),
                        from: from.clone(),
                        to: to.clone(),
                    },
                    false,
                ),
                shaped(
                    SolidShape::Turned {
                        centre: place("0", "0"),
                        profile: vec![place("30", "0"), place("20", "300")],
                    },
                    false,
                ),
                shaped(
                    SolidShape::Strip {
                        path: path.clone(),
                        width: "9".into(),
                        from,
                        to,
                    },
                    true,
                ),
                shaped(
                    SolidShape::Sweep {
                        path,
                        profile: vec![place("-5", "0"), place("5", "0"), place("0", "8")],
                        offset: place("0", "40"),
                        angle: 15.0,
                        flip: true,
                    },
                    false,
                ),
                shaped(
                    SolidShape::Revolve {
                        centre: place("0", "0"),
                        profile: vec![
                            place("10", "300"),
                            place("40", "300"),
                            place("40", "320"),
                            place("10", "320"),
                        ],
                        start: 30.0,
                        end: 300.0,
                    },
                    false,
                ),
            ];
            let of = NewParameter::new("Seat Of", DataType::Material, ParameterScope::Type);
            t.add_family_parameter(stool, of, Value::Material(Some(brick)))?;
            let mut solids = solids;
            solids[0].material = "Seat Of".into();
            let sash = t.load_design("Sashes", Design::SashWindow)?;
            let sash = t.create_type(sash, "Barred")?;
            t.set_parameter(sash, BuiltIn::FrameSetback, Value::Length(0.1 + 0.2))?;
            t.set_parameter(sash, BuiltIn::PanesAcross, Value::Integer(2))?;
            let mark = |shape| Solid {
                name: "Mark".into(),
                shape,
                ..solids[1].clone()
            };
            let turn = |a: &str| ["0.1 + 0.2".to_string(), a.to_string()];
            let marks = [
                mark(SolidShape::Line {
                    path: vec![turn("0"), turn("90")],
                }),
                mark(SolidShape::Arc {
                    centre: turn("0"),
                    from: turn("90"),
                    to: ["80".into(), "0".into()],
                }),
            ];
            solids.extend(marks);
            t.set_solids(stool, solids)?;
            let edge = FamilyPlane {
                name: "Edge".into(),
                axis: FamilyAxis::X,
                at: "0.1 + 0.2".into(),
            };
            t.add_family_plane(stool, edge)?;
            let lettering = t.types_in(Category::ModelText)[0];
            t.set_parameter(lettering, BuiltIn::TextBold, Value::YesNo(true))?;
            let sign = ModelText {
                rotation: 0.1 + 0.2,
                backwards: true,
                align: TextAlign::Right,
                finish: TextFinish::Oak,
                material: Some(t.add_material("Lettering")?),
                ..ModelText::new(WorkPlane::Level(l1), corner(0.1, 0.2), "One\nTwo")
            };
            t.create_model_text(lettering, sign)?;
            let stool = t.create_type(stool, "Stool")?;
            let stool = t.place_component(stool, l1, 0.0, corner(9.0, 9.0))?;
            t.set_rotation(stool, 0.5)?;
            let scheme = t.area_schemes()[0];
            let plot = [vec![
                corner(0.0, 0.0),
                corner(5000.0, 0.0),
                corner(0.0, 5000.0),
            ]];
            let plan = t.create_area_plan(l1, scheme, &plot)?;
            t.create_space(l1, Some(scheme), corner(1000.0, 1000.0))?;
            let ends = [Part::Exterior, Part::Interior];
            let ends = ends.map(|part| Reference {
                element: wall,
                part,
            });
            t.create_dimension(plan, ends.to_vec(), corner(0.0, 100.0))?;
            // Out of the way, where they hold nothing else.
            let mut upright = |x: f64| t.create_reference_plane(None, line(x, 9e5, x, 9.1e5));
            let planes = [upright(9e5)?, upright(9.1e5)?, upright(9.3e5)?];
            let planes = planes.map(|element| Reference {
                element,
                part: Part::Centre,
            });
            let locked = t.create_dimension(plan, planes.to_vec(), corner(9e5, 9e5))?;
            t.lock_dimension(locked, [planes[0], planes[2]], true)?;
            let mut upright = |x: f64| t.create_reference_plane(None, line(x, 9e5, x, 9.1e5));
            let pair = [upright(8e5)?, upright(8.1e5)?].map(|element| Reference {
                element,
                part: Part::Centre,
            });
            let bay = t.add_global_parameter("Apart", Value::Length(6000.0))?;
            let driven = t.create_dimension(plan, pair.to_vec(), corner(8e5, 9e5))?;
            t.hold_length(driven, pair, Hold::By(bay))?;
            let told = t.create_dimension(plan, pair.to_vec(), corner(8e5, 9.2e5))?;
            let says = t.add_global_parameter("As Built", Value::Length(0.0))?;
            t.hold_length(told, pair, Hold::Tells(says))?;
            t.set_global_group(says, ParameterGroup::Construction)?;
            let equal = t.create_dimension(plan, planes.to_vec(), corner(9e5, 9.1e5))?;
            t.space_equally(equal, true)?;
            t.set_parameter(equal, BuiltIn::EqualityDisplay, Value::YesNo(true))?;
            // Out of the way too, with the one that usually would not run through.
            let mut cross = |l| {
                let kind = t.default_wall_type();
                t.create_wall(&WallPlacement::new(kind, l1, l, WallExtent::Up(2400.0)))
            };
            let crossing = [
                cross(line(8e5, 0.0, 8.06e5, 0.0))?,
                cross(line(8.02e5, -3e3, 8.02e5, 3e3))?,
            ];
            t.set_crossing(crossing, Some(crossing[1]))?;
            let tag = t.create_tag(plan, wall, corner(0.0, 200.0), true)?;
            let kind = t.duplicate_type(t.type_of(tag)?, "Type and mark")?;
            let label = Value::Text("{Type}{New line}{Mark}".into());
            t.set_parameter(kind, BuiltIn::TagLabel, label)?;
            t.set_parameter(kind, BuiltIn::TagArrow, Value::YesNo(true))?;
            t.change_type(tag, kind)?;
            let note = Draft::Text(paramaxis_core::Note::new(corner(0.1 + 0.2, 0.0), "Upright"));
            t.create_draft_on(Side::Facing(Facing::West), note)?;
            let edges = [Edge::Bottom, Edge::Top];
            let edges = edges.map(|edge| SideReference {
                element: wall,
                edge,
            });
            let height = Draft::Dimension {
                references: edges.to_vec(),
                at: corner(-500.0, 0.0),
            };
            t.create_draft_on(Side::Facing(Facing::South), height)?;
            let tag = Draft::Tag {
                target: wall,
                at: corner(0.0, 900.0),
                leader: true,
                turn: TagTurn::Angle(0.5),
                line: TagLine {
                    end: Some(corner(100.0, 700.0)),
                    corner: Some(corner(50.0, 900.0)),
                },
                also: vec![],
            };
            t.create_draft_on(Side::Facing(Facing::South), tag)?;
            let sill = Draft::Height {
                at: corner(0.1 + 0.2, 900.0),
                to: corner(0.0, 0.0),
                of: Some(edges[1]),
            };
            t.create_draft_on(Side::Facing(Facing::South), sill)?;
            let edge = |way: f64| SideEdge {
                element: wall,
                way,
                at: [0.1 + 0.2, 1.0 / 3.0],
            };
            let angle = Draft::SideAngle {
                edges: [edge(0.1 + 0.2), edge(0.0)],
                at: corner(0.1 + 0.2, 900.0),
            };
            let radius = Draft::SideRadius {
                edge: edge(-1.0 / 3.0),
                at: corner(1.0 / 3.0, 900.0),
                says: CurveSays::Length,
            };
            let fall = Draft::SideSpot {
                edge: edge(1.0 / 3.0),
                share: 0.1 + 0.2,
                to: corner(1.0 / 3.0, 800.0),
                at: corner(0.1 + 0.2, 900.0),
                says: SpotSays::Triangle,
            };
            for draft in [angle, radius, fall] {
                t.create_draft_on(Side::Facing(Facing::South), draft)?;
            }
            t.set_hidden_on(None, [Category::Roofs, Category::Ceilings].into())?;
            t.set_upright(Upright {
                elements: [wall].into(),
                element_graphics: [(
                    wall,
                    Graphics {
                        weight: Some(7),
                        halftone: true,
                        ..Graphics::default()
                    },
                )]
                .into(),
                graphics: [(
                    Category::Floors,
                    Graphics {
                        color: Some(Color { r: 9, g: 8, b: 7 }),
                        halftone: false,
                        ..Graphics::default()
                    },
                )]
                .into(),
                style: Some(VisualStyle::Wireframe),
                detail: Some(DetailLevel::Medium),
                shadows: true,
                sun_path: true,
                saved: Some(Orientation {
                    target: [0.1 + 0.2, -5.0, 1500.0],
                    distance: 20_000.0,
                    yaw: -2.2,
                    pitch: 1.0 / 3.0,
                    angle: 0.9,
                }),
                section_box: Some(SectionBox {
                    low: [0.1 + 0.2, -500.0, 0.0],
                    high: [4000.0, 1.0e4 / 3.0, 2500.0],
                    turn: 0.1,
                    off: true,
                }),
                crop: Some(CropFrame {
                    low: [-0.1 - 0.2, -0.25],
                    high: [1.0 / 3.0, 0.2],
                    off: true,
                    unseen: true,
                }),
                locked: true,
                phase: t.phases().first().copied(),
                phase_filter: Some(PhaseFilter::ShowPrevious),
                ..t.upright(None)
            })?;
            let like = t.upright(None);
            t.create_named_view("From the garden", like)?;
            let north = Some(Side::Facing(Facing::North));
            let template = t.create_upright_template("Outside", None)?;
            t.set_upright_template(north, Some(template))?;
            t.set_template_free(template, [Setting::Detail].into())?;
            let way = [corner(0.1 + 0.2, 0.0), corner(1.0e4 / 3.0, 500.0)];
            t.create_walk(l1, &way)?;
            let key = Draft::Keynote {
                at: corner(0.0, 0.0),
                to: corner(1.0 / 3.0, 0.0),
                key: "F10".into(),
                about: None,
            };
            t.create_draft(plan, key)?;
            let brick = t.materials()[0];
            let mut known = t.material(brick)?.clone();
            known.keynote = "F10.1".into();
            t.set_material(brick, known)?;
            let key = Value::Text("F10".into());
            t.set_parameter(ty, BuiltIn::Keynote, key)?;
            let of = wall;
            for about in [
                KeynoteOf::Element(of),
                KeynoteOf::Material {
                    of,
                    material: brick,
                },
                KeynoteOf::Description {
                    of,
                    material: brick,
                },
            ] {
                let key = Draft::Keynote {
                    at: corner(0.1 + 0.2, 0.0),
                    to: corner(1.0 / 3.0, 0.0),
                    key: String::new(),
                    about: Some(about),
                };
                t.create_draft(plan, key)?;
            }
            for draft in [
                Draft::Spot {
                    at: corner(0.1 + 0.2, 0.0),
                    says: SpotSays::Height,
                },
                Draft::Spot {
                    at: corner(0.1 + 0.2, 1.0),
                    says: SpotSays::Slope,
                },
                Draft::Line {
                    points: vec![
                        corner(0.0, 0.0),
                        corner(1.0 / 3.0, 900.0),
                        corner(800.0, 0.0),
                    ],
                    dashed: true,
                    bulges: vec![0.0, -1.0 / 3.0],
                },
            ] {
                let made = t.create_draft(plan, draft)?;
                if t.category(made)? == Category::DetailLines {
                    let style = t.create_line_style("Fence", None)?;
                    let pattern = t.add_line_pattern(OwnLinePattern {
                        name: "Fence".into(),
                        marks: vec![
                            LineMark::Dash(1.0 / 3.0),
                            LineMark::Space(0.1 + 0.2),
                            LineMark::Dot,
                            LineMark::Space(1.0),
                        ],
                    })?;
                    let graphics = Graphics {
                        pattern: Some(LinePattern::Own(pattern)),
                        ..Graphics::default()
                    };
                    t.set_line_style(style, graphics)?;
                    let mut weights = t.line_weights();
                    weights.model.insert(50, [1.0 / 3.0; 16]);
                    weights.perspective = [0.1 + 0.2; 16];
                    t.set_line_weights(weights)?;
                    t.style_lines(&[made].into(), Some(style))?;
                }
            }
            let mut note = paramaxis_core::Note::new(corner(0.0, 300.0), "A note\nin two lines");
            note.width = Some(40.0);
            note.align = paramaxis_core::TextAlign::Right;
            note.leader = vec![corner(900.0, 0.0), corner(500.0, 300.0)];
            note.set_look(2..6, |l| (l.bold, l.underline) = (true, true));
            note.set_list(1..=1, Some(paramaxis_core::ListKind::Letters));
            note.indent(1..=1, true);
            note.count(1, true);
            note.set_look(7..9, |l| (l.capitals, l.raised) = (true, true));
            note.set_look(9..11, |l| l.lowered = true);
            t.create_note(plan, note)?;
            let family = t.load_family_file(starter::DETAILS[0].file)?;
            let kind = t.types_of(family)[0];
            let around = |a: f64, b: f64| {
                let corners = [(a, a), (b, a), (b, b), (a, b)];
                corners.map(|(x, y)| Point2::new(x, y)).to_vec()
            };
            let style = t.line_styles()[0];
            let region = RegionShape {
                others: vec![around(500.0, 1000.0 / 3.0 + 600.0)],
                bulges: vec![vec![1.0 / 3.0, 0.0, 0.0, 0.0], vec![0.0; 4]],
                lines: vec![
                    vec![
                        EdgeLine::Invisible,
                        EdgeLine::Style(style),
                        EdgeLine::Usual,
                        EdgeLine::Usual,
                    ],
                    vec![EdgeLine::Usual; 4],
                ],
                ..around(0.0, 2000.0).into()
            };
            t.create_draft(plan, Draft::Region(region))?;
            let cloud = Draft::Cloud {
                outline: vec![corner(0.0, 0.0), corner(900.1, 0.0), corner(900.1, 700.0)],
                revision: None,
                number_at: Some(corner(0.1 + 0.2, -400.0)),
            };
            t.create_draft(plan, cloud)?;
            let item = Draft::Item {
                kind,
                at: corner(0.1 + 0.2, 0.0),
                turn: 0.1,
                mirrored: true,
            };
            t.create_draft(plan, item)?;
            let symbol = starter::SYMBOLS.iter().find(|e| e.name == "Fall Arrow");
            let symbol = t.load_family_file(symbol.unwrap().file)?;
            let sign = Draft::Sign {
                kind: t.types_of(symbol)[0],
                at: corner(0.1 + 0.2, 50.0),
                turn: 0.1,
                mirrored: true,
            };
            let sign = t.create_draft(plan, sign)?;
            let says = t.family_parameters(symbol)[0];
            t.set_parameter(sign, says, Value::Text("1:80".into()))?;
            let bar = corner(0.1 + 0.2, -90.0);
            t.create_draft(plan, Draft::ScaleBar { at: bar })?;
            let row = Draft::Row {
                kind,
                from: corner(0.0, 0.0),
                to: corner(900.0, 0.0),
                spacing: Some(225.0),
            };
            t.create_draft(plan, row)?;
            let quilt = Draft::Insulation {
                from: corner(0.0, 0.0),
                to: corner(900.0, 0.0),
                width: -100.0,
            };
            t.create_draft(plan, quilt)?;
            let model = BuildingModel::new(t);
            let edge = [[0.1 + 0.2, 0.0, 0.0], [1.0e4 / 3.0, 0.0, 0.0]];
            let own = EdgeLine::Style(style);
            t.set_view_edges(EdgeView::Plan(plan), &model, wall, &[edge], own)?;
            let mut cropped = t.upright(north);
            cropped.crop = Some(CropFrame {
                low: [-0.1 - 0.2, 0.0],
                high: [1.0e4 / 3.0, 2500.0],
                off: false,
                unseen: true,
            });
            t.set_upright(cropped)?;
            let shape = [(0.1 + 0.2, 0.0), (1.0e4 / 3.0, 0.0), (0.1 + 0.2, 2500.0)];
            let shape: Loop = shape.map(|(x, y)| corner(x, y)).into();
            t.set_side_crop_shape(Side::Facing(Facing::East), shape.clone())?;
            t.set_crop_shape(plan, shape)?;
            let on = EdgeView::Upright(north);
            t.set_view_edges(on, &model, wall, &[edge], EdgeLine::Invisible)?;
            let enlarged = t.create_callout(
                plan,
                "Enlarged",
                [corner(900.0, 0.1 + 0.2), corner(0.0, 700.0)],
            )?;
            t.set_crop_off(enlarged, true)?;
            let mut under = t.levels().into_iter().rev();
            let of = t.view_kind(enlarged)?.level();
            let under = under.find(|l| *l != of).unwrap();
            t.set_underlay(
                enlarged,
                Some(Underlay {
                    level: under,
                    up: true,
                }),
            )?;
            t.hide_crop(enlarged, true)?;
            let black = Color { r: 0, g: 0, b: 0 };
            let drawing = ImportedDrawing {
                pictures: vec![],
                origin: corner(0.1 + 0.2, 5e6),
                name: "Survey".into(),
                layers: vec!["Walls".into()],
                paths: vec![ImportedPath {
                    layer: 0,
                    color: black,
                    points: vec![corner(0.0, 0.0), corner(1.0 / 3.0, 9.0), corner(5.0, 9.0)],
                    bulges: vec![0.5, 0.0],
                    width: Some(0.1 + 0.2),
                }],
                fills: vec![ImportedFill {
                    layer: 0,
                    color: black,
                    loops: vec![vec![
                        corner(0.0, 0.0),
                        corner(1.0 / 3.0, 9.0),
                        corner(5.0, 9.0),
                    ]],
                }],
                texts: vec![ImportedText {
                    layer: 0,
                    color: black,
                    at: corner(3.0, 4.0),
                    height: 250.0,
                    angle: 0.1,
                    text: "Ø200".into(),
                }],
            };
            let mut block = drawing.clone();
            block.pictures = vec![ImportedPicture {
                layer: 0,
                name: "logo.png".into(),
                corner: corner(0.1 + 0.2, 4.0),
                across: corner(30.0, 1.0 / 3.0),
                up: corner(0.0, 12.0),
                file: (0..=255).collect::<Vec<u8>>().into(),
                clip: Some(PictureClip {
                    outline: vec![corner(0.1 + 0.2, 0.0), corner(1.0, 0.0), corner(1.0, 1.0)],
                    is_hole: true,
                }),
            }];
            t.import_drawing(l1, corner(100.0, 0.1 + 0.2), drawing.clone())?;
            let linked = t.link_drawing(l1, corner(0.0, 0.0), drawing, "Survey.dwg")?;
            t.set_layer_shown(linked, "Walls", false)?;
            let half = t.create_part(plan, "Left half")?;
            let points = vec![Point2::new(0.0, 0.0), Point2::new(0.0, 5000.0)];
            let everywhere = true;
            t.create_draft(plan, Draft::Matchline { points, everywhere })?;
            let to = Some(Placed::Plan(half));
            let at = Point2::new(9.0, 9.0);
            let mark = None;
            t.create_draft(plan, Draft::Reference { at, to, mark })?;
            let mark = Some(ViewMark {
                shape: MarkShape::Section,
                end: Point2::new(at.x + 500.0, at.y),
            });
            t.create_draft(plan, Draft::Reference { at, to, mark })?;
            let sheet = t.create_sheet(Sheet {
                shape: SheetShape::Upright,
                number: "A101".into(),
                name: "Plans".into(),
                drawn_by: "A".into(),
                revised: [3].into(),
                guide: Some("Plans".into()),
                viewports: vec![
                    Viewport {
                        view: Placed::Plan(plan),
                        at: corner(400.0, 300.0),
                        scale: 100,
                        part: None,
                    },
                    Viewport {
                        view: Placed::Elevation(Facing::South),
                        at: corner(200.0, 100.0),
                        scale: 50,
                        part: None,
                    },
                ],
                ..Default::default()
            })?;
            let words = Note {
                leader: vec![corner(0.1 + 0.2, 3.0)],
                more: vec![vec![corner(1.0, 1.0), corner(2.0, 1.0 / 3.0)]],
                curved: true,
                meets: [Meets::Last, Meets::Middle],
                ..Note::new(Point2::new(20.0, 30.0), "On paper")
            };
            t.create_draft_on(Side::Sheet(sheet), Draft::Text(words))?;
            assert!(t.sheet(sheet).is_ok());
            t.set_project(ProjectInfo {
                name: "A building".into(),
                keynote_table: paramaxis_core::KeynoteTable {
                    file: "Office keynotes.txt".into(),
                    notes: paramaxis_core::read_keynotes("F\tMasonry\nF10\tBrick\tF")
                        .unwrap()
                        .into(),
                    by_sheet: true,
                },
                guides: vec![GuideGrid {
                    name: "Plans".into(),
                    spacing: 25.1 + 0.2,
                    low: corner(10.0, 10.0),
                    high: corner(800.0, 500.0),
                }],
                revisions: Some(Revisions {
                    all: vec![Revision {
                        id: 3,
                        numbering: Some("Letters".into()),
                        date: "2 Mar".into(),
                        description: "First issue".into(),
                        issued: true,
                        issued_to: "Builder".into(),
                        issued_by: "A".into(),
                        show: CloudShow::Tag,
                    }],
                    per_sheet: true,
                    arc: 0.1 + 6.2,
                    ..Revisions::default()
                }),
                measure: Some(RoomSums {
                    areas_only: true,
                    edge: RoomEdge::Core,
                }),
                energy: Some(EnergySettings {
                    created: true,
                    north: 0.1 + 0.2,
                    ..Default::default()
                }),
                survey: Some(SurveyPoint {
                    at: corner(0.1 + 0.2, -5.0),
                    east: 531_234_567.8,
                    north: 1.0 / 3.0,
                    height: -42.0,
                    grid: "EPSG:27700".into(),
                }),
                sun: Some(SunSettings {
                    year: Some(2028),
                    minutes: 601,
                    zone: 5.5,
                    summer: Some([[10, 5], [4, 6]]),
                    fixed: Some([0.1 + 0.2, 45.0]),
                    ground: GroundPlane::Off,
                    ..SunSettings::default()
                }),
                suns: vec![SunPreset {
                    name: "Spring".into(),
                    sun: SunSettings {
                        study: Some(SunStudy {
                            until: Some([3, 1]),
                            daylight: true,
                            step: StudyStep::Months,
                            ..SunStudy::default()
                        }),
                        ..SunSettings::default()
                    },
                }],
                print_sets: vec![PrintSet {
                    name: "For the builder".into(),
                    of: vec![
                        Printed::View(Placed::Elevation(Facing::South)),
                        Printed::View(Placed::Model),
                    ],
                }],
                print_setups: vec![NamedSetup {
                    name: "Half size".into(),
                    setup: PrintSetup {
                        paper: Some(PaperSize::A3),
                        turned: Turned::Portrait,
                        corner: Some(corner(0.1 + 0.2, 5.0)),
                        zoom: Some(50),
                        inks: Inks::BlackLines,
                    },
                }],
                title_blocks: vec![TitleBlock {
                    name: "Ours A3".into(),
                    drawing: std::sync::Arc::new(block),
                }],
                underlay: Some(UnderlayStyle {
                    brightness: 40,
                    ..UnderlayStyle::default()
                }),
                detail: Some(DetailScales {
                    fine: 5,
                    medium: 100,
                }),
                browsing: vec![browse::Arrangement {
                    active: true,
                    descending: true,
                    rules: vec![browse::BrowseRule {
                        fact: browse::Fact::Number,
                        test: browse::Test::Begins,
                        text: "A".into(),
                    }],
                    ..browse::Arrangement::new(browse::Shelf::Sheets, "By letter")
                }],
                ..Default::default()
            })?;
            let stage = NewParameter::new("Stage", DataType::Text, ParameterScope::Instance);
            let listed = [Category::Views, Category::Sheets, Category::Schedules];
            let stage = t.add_project_parameter(stage, &listed)?;
            for on in [
                browse::Listed::Plan(t.views()[0].0),
                browse::Listed::Upright(None),
                browse::Listed::Upright(Some(Side::Facing(Facing::West))),
                browse::Listed::Sheet(t.sheets()[0]),
            ] {
                t.set_own_value(on, stage, Some(Value::Text("Tender".into())))?;
            }
            let mut project = t.project();
            project.browsing[0].sort = browse::Fact::Own(stage);
            t.set_project(project)?;
            let of = |t: &Transaction<'_>, category, i: usize| t.types_in(category)[i];
            let up = TopConstraint::Unconnected { height: 2000.0 };
            let place = corner(20_000.0, 0.1 + 0.2);
            let post = of(t, Category::StructuralColumns, 3);
            let post = t.create_post(post, l1, up, place, 0.1)?;
            t.create_rebar(of(t, Category::Rebar, 0), post, 200.0, 40.0)?;
            let case = t.load_cases()[1].0;
            t.create_load(Load {
                member: post,
                case,
                kind: LoadKind::Point {
                    force: 0.1 + 0.2,
                    at: 1.0 / 3.0,
                },
                direction: LoadDirection::North,
            })?;
            t.set_combination("Mine", "0.3 Dead + Live")?;
            t.set_pinned(&[post].into(), true)?;
            let mut doors = Schedule::standard(Category::Floors);
            doors.name = "Worked out".into();
            doors.calculations = vec![
                Calculation::new("{Mark} – {Type}"),
                Calculation {
                    share: Some(Share {
                        by: Some(Column::Type),
                    }),
                    ..Calculation::new("Area")
                },
            ];
            doors.fields.push(ScheduleField {
                column: Column::Calculated(0),
                heading: "Both".into(),
                width: Some(0.1 + 24.2),
                align: Some(CellAlign::Centre),
                hidden: true,
                over: Some("Names".into()),
                total: false,
                highlight: Some(Highlight {
                    test: Test::Contains,
                    value: Value::Text("x".into()),
                    color: Color {
                        r: 250,
                        g: 200,
                        b: 200,
                    },
                }),
            });
            let doors = t.create_schedule(doors)?;
            let half = Viewport {
                view: Placed::Schedule(doors),
                at: corner(20.0, 0.1 + 0.2),
                scale: 100,
                part: Some(SchedulePart { nth: 2, of: 2 }),
            };
            t.create_sheet(Sheet {
                number: "A901".into(),
                name: "Doors".into(),
                viewports: vec![half],
                ..Default::default()
            })?;
            t.create_link(l1, corner(0.1 + 0.2, 0.0), "other project.paramaxis")?;
            t.create_connection(of(t, Category::Connections, 2), post, 0)?;
            t.create_pad(of(t, Category::Foundations, 0), l1, place)?;
            t.create_strip(of(t, Category::Foundations, 1), wall)?;
            t.create_wall_trim(of(t, Category::WallSweeps, 0), wall, true, 0.1 + 0.2)?;
            t.create_wall_trim(of(t, Category::WallReveals, 0), wall, false, 900.0)?;
            let square = [(0.0, 0.0), (4000.0, 0.0), (4000.0, 3000.0), (0.0, 3000.0)];
            let square = square.map(|(x, y)| corner(x - 30_000.0, y)).to_vec();
            let roof = t.create_slab(of(t, Category::Roofs, 0), l1, 3000.0, vec![square])?;
            let hole = [(0.1 + 0.2, 1.0 / 3.0), (900.0, 0.0), (900.0, 900.0)];
            let hole = hole.map(|(x, y)| corner(x - 29_000.0, y + 500.0)).to_vec();
            let through = Through {
                host: roof,
                is_square: true,
            };
            t.create_opening_through(through, vec![hole])?;
            let edges = std::collections::BTreeSet::from([0, 2]);
            let board = t.create_edging(of(t, Category::Fascias, 0), roof, &edges)?;
            t.set_parameter(board, BuiltIn::EdgeOffset, Value::Length(0.1 + 0.2))?;
            t.set_parameter(board, BuiltIn::ReturnLength, Value::Length(100.0 / 3.0))?;
            let cut = Value::Choice(RafterCut::Square.name().into());
            let lean_to = [(0.0, 0.0), (2000.0, 0.0), (2000.0, 1500.0), (0.0, 1500.0)];
            let lean_to = Boundary {
                loops: vec![lean_to.map(|(x, y)| corner(x - 40_000.0, y)).to_vec()],
                slopes: vec![vec![Some(0.1 + 0.2), None, None, None]],
                ..Boundary::default()
            };
            let lean_to = t.create_slab(of(t, Category::Roofs, 0), l1, 2000.0, lean_to)?;
            t.set_parameter(lean_to, BuiltIn::RafterCut, cut)?;
            let arrow = SlopeArrow {
                line: line(-30_000.0, 0.0, -29_000.0, 1000.0 / 3.0),
                tail: 0.1 + 0.2,
                head: -50.0,
            };
            for category in [Category::Soffits, Category::Floors] {
                let mut boundary = t.slab_boundary(roof)?;
                boundary.profile = Some(arrow.into());
                t.create_slab(of(t, category, 0), l1, 2000.0, boundary)?;
            }
            let beside = t.wall_geometry(wall)?.location_line;
            let near = beside.offset_left(1000.0 / 3.0);
            let far = beside.offset_left(3000.0);
            let strip = vec![near.start, near.end, far.end, far.start];
            let strip = t.create_slab(of(t, Category::Floors, 0), l1, 5000.0, vec![strip])?;
            t.follow_walls(strip, &[(near, wall)])?;
            assert_eq!(t.slab_walls(strip)?[0][0], Some(wall));
            let hole = vec![
                near.start,
                near.end,
                near.offset_left(500.0).end,
                near.offset_left(500.0).start,
            ];
            let up = TopConstraint::Unconnected { height: 2000.0 };
            let hole = t.create_shaft(l1, 5000.0, up, vec![hole])?;
            t.follow_walls(hole, &[(near, wall)])?;
            let framing = of(t, Category::StructuralFraming, 0);
            let bay = [(0.0, 0.0), (4000.0, 0.0), (4000.0, 3000.0), (0.0, 3000.0)];
            for i in 0..4 {
                let ((a, b), (c, d)) = (bay[i], bay[(i + 1) % 4]);
                let side = line(a + 30_000.0, b, c + 30_000.0, d);
                let beam = t.create_beam(framing, l1, side, [0.0, 10.0])?;
                t.set_parameter(beam, BuiltIn::EndCutback, Value::Length(0.1 + 0.2))?;
            }
            let inside = corner(32_000.0, 1000.0);
            t.create_beam_system(of(t, Category::BeamSystems, 0), l1, inside, 0.5, 400.0)?;
            let along = line(40_000.0, 0.0, 50_000.0, 0.0);
            t.create_truss(of(t, Category::Trusses, 0), l1, along)?;
            let copper = of(t, Category::Pipes, 0);
            let cold = t.systems_for(RunKind::Pipe)[0];
            let ends = [(corner(0.1 + 0.2, 0.0), 300.0), (corner(900.0, 0.0), 310.0)];
            let pipe = t.create_run(copper, l1, cold, ends, [22.0; 2])?;
            t.set_parameter(pipe, BuiltIn::Flow, Value::Number(0.3))?;
            let mut place = |name: &str, x: f64| {
                let mut all = starter::LIBRARY.iter();
                let family = t.load_family_file(all.find(|e| e.name == name).unwrap().file)?;
                let kind = t.types_of(family)[0];
                t.place_component(kind, l1, 0.0, corner(x, 70_000.0))
            };
            let (board, socket) = (
                place("Distribution Board", 0.0)?,
                place("Socket Outlet", 9.0)?,
            );
            t.create_circuit(board, &[socket].into(), 32.0)?;
            t.create_panel_schedule(board)?;
            let land = [(0.0, 0.0), (9000.0, 0.1 + 0.2), (9000.0, 9000.0)];
            let land = land.map(|(x, y)| corner(x, y - 90_000.0)).to_vec();
            t.create_property_line(l1, land.clone())?;
            let bowed = Course {
                arc: Some(Bend {
                    radius: 7000.0,
                    left: false,
                }),
                ..Course::line(9000.0, 1.0 / 3.0)
            };
            let sides = vec![Course::line(9000.0, 0.1 + 0.2), bowed];
            t.create_property_line_from(l1, corner(0.0, -120_000.0), sides)?;
            t.create_travel(l1, land.clone())?;
            let spots = vec![(corner(5000.0, -88_000.0), 1.0 / 3.0)];
            let ground = t.create_terrain(l1, land, spots)?;
            t.set_parameter(ground, BuiltIn::ContourInterval, Value::Length(250.0))?;
            let path = t.materials()[0];
            let inside = |x: f64, y: f64| corner(x, y - 90_000.0);
            let patch = vec![
                inside(6000.0, 2000.0),
                inside(8000.0, 2000.0),
                inside(8000.0, 4000.0),
            ];
            t.create_ground_area(ground, patch, Some(path))?;
            t.create_contour_labels(ground, [inside(1000.0, 500.0), inside(8500.0, 8000.0)])?;
            let fence = Line2::new(inside(2000.0, 6000.0), inside(5000.0, 6000.0));
            let fence = WallPlacement::new(t.default_wall_type(), l1, fence, WallExtent::Up(900.0));
            let fence = t.create_wall(&fence)?;
            t.attach_base(fence, Some(ground))?;
            let block = [(0.0, 0.0), (100.1, 0.0), (0.0, 0.1 + 99.0)];
            let block = block.map(|(x, y)| corner(x, y - 120_000.0)).to_vec();
            let mass = t.create_mass(l1, block, 1000.0 / 3.0)?;
            t.set_parameter(mass, BuiltIn::TopSize, Value::Number(100.0 / 3.0))?;
            let kind = t.default_wall_type();
            let leaning = line(0.0, -150_000.0, 3000.0, -150_000.0);
            let leaning = WallPlacement::new(kind, l1, leaning, WallExtent::Up(900.0));
            let leaning = t.create_wall(&leaning)?;
            t.set_parameter(leaning, BuiltIn::Slant, Value::Angle(0.1 + 0.2))?;
            let sets = t.create_option_set("Desk")?;
            let other = t.create_option(sets)?;
            t.assign_option(&[stool].into(), Some(other))?;
            let before = t.create_phase("Enabling", None)?;
            let last = t.phases()[2];
            t.set_phase_description(before, "Before anything")?;
            t.set_phases(wall, before, Some(last))?;
            t.set_view_phase(plan, Some(last))?;
            let pair = t.create_group("Pair", &[wall].into())?;
            let words = t.create_note(plan, Note::new(corner(0.1 + 0.2, 1.0 / 3.0), "Pair"))?;
            t.set_group_writing(pair, &[words].into())?;
            let kind = t.default_wall_type();
            let post = line(0.0, -190_000.0, 1000.0, -190_000.0);
            let post = WallPlacement::new(kind, l1, post, WallExtent::Up(900.0));
            let post = t.create_wall(&post)?;
            let step = ArrayStep::Ring(corner(-5000.1, -190_000.0), 100.0 / 3.0);
            t.create_array(&[post].into(), step, 3, ArrayKeeps::Whole)?;
            let assembly = t.create_assembly("Wall", &[wall].into())?;
            t.create_assembly_views(assembly)?;
            let filter = t.create_filter(ViewFilter {
                name: "Marked".into(),
                category: Category::Walls,
                rules: vec![],
            })?;
            let mut settings = ViewSettings {
                scale: 50,
                cut_height: Some(1500.0),
                detail: Some(DetailLevel::Fine),
                style: VisualStyle::Shaded,
                shadows: true,
                to_north: true,
                joins_shown: true,
                hidden: [Category::Grids].into(),
                filters: vec![FilterUse {
                    filter,
                    visible: true,
                    graphics: Graphics::default(),
                }],
                ..Default::default()
            };
            let faded = Graphics {
                color: Some(Color { r: 1, g: 2, b: 3 }),
                halftone: true,
                weight: Some(2),
                cut_weight: Some(16),
                pattern: Some(LinePattern::Centre),
            };
            settings.set_graphics(Category::Walls, faded);
            settings
                .details
                .insert(Category::Doors, DetailLevel::Coarse);
            let style = ObjectStyle {
                graphics: Graphics {
                    halftone: false,
                    ..faded
                },
                material: Some(brick),
            };
            t.set_object_style(Category::Walls, None, style)?;
            let shows = [
                paramaxis_core::Shown::Usual,
                paramaxis_core::Shown::Overridden,
                paramaxis_core::Shown::Hidden,
                paramaxis_core::Shown::Overridden,
            ];
            let mine = t.create_phase_filter("Mine", shows)?;
            settings.phase_filter = PhaseFilter::Own(mine);
            settings.options.insert(sets, other);
            let grey = Graphics {
                color: Some(Color {
                    r: 90,
                    g: 90,
                    b: 90,
                }),
                ..Graphics::default()
            };
            t.set_status_graphics(paramaxis_core::PhaseStatus::Existing, Some(grey))?;
            let mut cad = paramaxis_core::CadSetup::aia("Office");
            cad.layers.insert(
                "Walls".into(),
                paramaxis_core::CadLayer {
                    name: "WALLS-CUT".into(),
                    color: Some(3),
                },
            );
            (cad.colors, cad.unit) = (
                paramaxis_core::CadColors::Index,
                paramaxis_core::CadUnit::Metre,
            );
            cad.version = paramaxis_core::CadVersion::Of2013;
            t.set_cad_setups(vec![cad], Some("Office".into()))?;
            t.set_view_settings(plan, settings)?;
            let template = t.create_template("Template", plan)?;
            t.set_view_template(plan, Some(template))?;
            t.set_hidden(plan, &[wall].into(), true)?;
            let red = Graphics {
                color: Some(Color { r: 200, g: 1, b: 2 }),
                pattern: Some(LinePattern::Dashed),
                ..Graphics::default()
            };
            t.set_element_graphics(plan, &[wall].into(), red)?;
            t.create_schedule(Schedule::standard(Category::Sheets))?;
            t.create_schedule(Schedule::standard(Category::Views))?;
            let scope = t.create_scope_box(
                Some("Wing"),
                [corner(-500.0, -500.0), corner(9000.0, 9000.0)],
            )?;
            t.set_view_scope_box(plan, Some(scope))?;
            let gridded = t.create_grid(
                Some("Z9"),
                Line2::new(corner(0.0, 100.0), corner(5000.0, 100.0)),
            )?;
            t.set_grid_scope_box(gridded, Some(scope))?;
            t.set_upright_scope_box(None, Some(scope))?;
            t.set_view_color(plan, Some(BuiltIn::Number.into()))?;
            let own = Pattern::plain("Scheme", 20.0, 0.1 + 0.2, None);
            let mut row = ColorRow::new(None, Color::nth(3));
            (row.hatch, row.hidden) = (Hatch::Own(t.add_pattern(own)?), true);
            let of = t.create_area_scheme("Coloured")?;
            t.describe_area_scheme(of, "To show the tenants")?;
            let start = Some(Value::Area(1.0e7 / 3.0));
            let scheme = t.add_color_scheme(ColorScheme {
                name: "Sizes".into(),
                title: "Sizes of areas".into(),
                areas: Some(of),
                by: BuiltIn::Area.into(),
                ranges: true,
                rows: vec![row, ColorRow::new(start, Color::nth(4))],
            })?;
            let areas = t.create_area_plan(l1, of, &[])?;
            t.set_view_scheme(areas, Some(scheme))?;
            t.set_key_corner(areas, KeyCorner::UpperRight)?;
            let arc = Line2::arc(corner(0.0, 9000.0), corner(3000.0, 9000.0), 0.25);
            let up = WallExtent::Up(2500.0);
            t.create_wall(&WallPlacement::new(t.default_wall_type(), l1, arc, up))?;
            let floor = t.types_in(Category::Floors)[0];
            let half = Boundary {
                profile: None,
                loops: vec![vec![
                    corner(0.0, 0.0),
                    corner(900.0, 0.0),
                    corner(900.0, 900.0),
                ]],
                bulges: vec![vec![0.0, 0.0, 0.5]],
                slopes: vec![],
            };
            t.create_slab(floor, l1, 0.0, half)?;
            let well = vec![
                corner(100.0, 100.0),
                corner(300.0, 100.0),
                corner(200.0, 300.0),
            ];
            t.create_shaft(
                l1,
                100.0,
                TopConstraint::Level {
                    level: l1,
                    offset: 2000.0,
                },
                vec![well],
            )?;
            t.load_design("Slider", Design::SlidingWindow)?;
            t.create_wall_opening(wall, l1, 300.0, 0.0, [200.0, 500.0])?;
            let mark = Column::Parameter(BuiltIn::Mark.into());
            t.create_schedule(Schedule {
                filters: vec![ScheduleFilter {
                    column: Column::Parameter(skin.into()),
                    test: Test::HasValue,
                    value: Value::Text(String::new()),
                }],
                sorting: vec![ScheduleSort {
                    column: mark,
                    descending: true,
                    header: false,
                    footer: true,
                    blank: true,
                }],
                look: ScheduleLook {
                    stripes: true,
                    no_lines: true,
                    tint: Some(Color {
                        r: 205,
                        g: 225,
                        b: 250,
                    }),
                    row: Some(0.1 + 8.2),
                    title: Some(5.0),
                    headings: Some(3.5),
                    text: Some(1.8),
                    heading_row: Some(9.0),
                    headings_look: Lettering {
                        bold: true,
                        ..Lettering::default()
                    },
                    title_look: Lettering {
                        italic: true,
                        underline: true,
                        ..Lettering::default()
                    },
                    ..ScheduleLook::default()
                },
                phase: t.phases().first().copied(),
                phase_filter: PhaseFilter::ShowNew,
                by_sheet: true,
                ..Schedule::standard(Category::Walls)
            })?;
            t.create_separator(l1, line(0.0, 0.0, 500.0, 0.0))?;
            let grid = t.create_grid(Some("A"), line(0.0, 0.0, 0.0, 9000.0))?;
            t.set_grid_bubble(grid, 0, true)?;
            t.set_grid_elbow(grid, 0, -9.0)?;
            let on = [
                corner(8e5, 0.0),
                corner(8e5, 5000.0),
                corner(8.1e5, 0.1 + 0.2),
            ];
            let round = Line2::arc(on[1], on[2], -0.3);
            t.create_jointed_grid(None, &[Line2::new(on[0], on[1]), round])?;
            t.set_level_bubble(l1, 0, true)?;
            t.set_level_elbow(l1, 1, 0.1 + 7.0)?;
            t.create_grid(None, Line2::arc(corner(7e5, 0.0), corner(7.1e5, 0.0), 0.4))?;
            let parted = line(40_000.0, 0.0, 44_000.0, 0.0);
            let kind = t.default_wall_type();
            let parted = WallPlacement::new(kind, l1, parted, WallExtent::Up(3000.0));
            let parted = t.create_wall(&parted)?;
            let parts = std::collections::BTreeSet::from_iter(t.create_parts(&[parted].into())?);
            t.divide_parts(&parts, line(42_000.0, -900.0, 42_000.0, 900.0))?;
            let jogged = t.create_section(line(0.0, 500.0, 9000.0, 500.0), 5000.0)?;
            t.split_section(jogged, corner(4000.0, 500.0))?;
            t.drag_section(jogged, 1, corner(0.0, 1500.0), 100.0)?;
            let part = [corner(500.0, 0.0), corner(3000.0, 2500.0)];
            t.create_side_callout(Side::Section(jogged), "Part of a section", part)?;
            let facing = Side::Facing(paramaxis_core::Facing::North);
            t.create_side_callout(facing, "Part of an elevation", part)?;
            let inside = t.create_elevation(l1, corner(700.0, 600.0), None)?;
            t.set_side_scale(Side::Section(inside), 20)?;
            t.create_drafting_view(None, 5)?;
            t.duplicate_side(Side::Facing(Facing::East), true)?;
            t.add_stair_types()?;
            let legend = t.create_legend(None, 20)?;
            let symbol = Symbol {
                kind: t.types_in(Category::Walls)[0],
                at: corner(0.0, 0.0),
                view: SymbolView::Front,
                length: 1500.0,
            };
            t.create_symbol(legend, symbol)?;
            let mut gabled = WallPlacement::new(
                ty,
                l1,
                line(0.0, 90000.0, 5000.1, 90000.0),
                WallExtent::Up(3000.0),
            );
            gabled.room_bounding = false;
            let gabled = t.create_wall(&gabled)?;
            let outline = [
                (0.0, 0.0),
                (5000.1, 0.0),
                (5000.1, 3000.0),
                (2500.0, 4000.0 + 1.0 / 3.0),
                (0.0, 3000.0),
            ];
            let outline = outline.map(|(x, y)| Point2::new(x, y)).to_vec();
            let bulges = vec![vec![0.0, 0.0, 0.1 + 0.2, 0.0, 0.0]];
            t.set_wall_profile(
                gabled,
                Some(Boundary {
                    bulges,
                    ..vec![outline].into()
                }),
            )?;
            let plane = t.create_reference_plane(None, line(0.0, 700.0, 900.0, 700.0))?;
            t.create_sloping_plane(None, line(0.0, 0.0, 900.0, 0.0), [2400.0, 3100.0])?;
            let corners = || vec![Point2::new(0.0, 0.0), Point2::new(900.0, 400.0)];
            for plane in [
                WorkPlane::Level(l1),
                WorkPlane::Datum(plane),
                WorkPlane::Flat(1200.0),
                WorkPlane::Upright(line(0.0, 0.0, 800.0, 600.0)),
            ] {
                t.create_model_line(plane, corners(), plane == WorkPlane::Level(l1))?;
                t.create_model_curve(plane, corners(), vec![0.1 + 0.2], false)?;
            }

            let bay = t.add_global_parameter("Bay", Value::Length(6000.0))?;
            let double = t.add_global_parameter("Two Bays", Value::Length(0.0))?;
            t.set_formula(double, Some("Bay * 2"))?;
            t.set_global_value(bay, Value::Length(7000.0))
        })
        .unwrap();
    p.doc.share().unwrap();
    let mut ann = p.doc.make_local("Ann", "central.paramaxis").unwrap();
    ann.borrow_elements(&mut p.doc, &[wall].into()).unwrap();
    p.doc = ann;
    (p, wall)
}

#[test]
fn opening_a_saved_document_gives_the_same_model() {
    let (p, wall) = everything();
    let text = p.doc.to_file();
    let mut opened = Document::from_file(&text).unwrap();
    assert!(opened.same_contents(&p.doc));
    assert_eq!(opened.wall_geometry(wall), p.doc.wall_geometry(wall));
    assert_eq!(opened.to_file(), text, "saving again changes nothing");
    assert_eq!(opened.undo_names().next(), None);

    // Formulas still work, and new elements get fresh numbers.
    let globals: Vec<_> = opened.global_parameters();
    assert_eq!(
        opened.global_value(*globals.last().unwrap()),
        Ok(Value::Length(14_000.0))
    );
    let new = opened
        .transact("Level", |t| t.create_level(None, 9000.0))
        .unwrap();
    assert!(p.doc.name(new).is_err());
}

#[test]
fn state_tells_whether_there_is_anything_to_save() {
    let mut p = project();
    let l2 = p.l2;
    let saved = p.doc.state();
    p.doc.transact("A", |t| t.move_level(l2, 3100.0)).unwrap();
    assert_ne!(p.doc.state(), saved);
    p.doc.undo(1);
    assert_eq!(p.doc.state(), saved);
    p.doc.transact("B", |t| t.move_level(l2, 3200.0)).unwrap();
    let changed = p.doc.state();
    assert_ne!(changed, saved);
    p.doc.clear_history();
    assert_eq!(p.doc.state(), changed);
}

#[test]
fn other_files_are_refused_with_a_reason() {
    let newer = r#"{"format":"paramaxis","version":999,"surprise":true}"#;
    assert_eq!(
        Document::from_file(newer).unwrap_err(),
        Error::NewerFormat(999)
    );
    for text in [
        "",
        "not json",
        "[]",
        r#"{"format":"other","version":1}"#,
        r#"{"format":"paramaxis","version":1}"#,
        r#"{"format":"paramaxis","version":1,"next_id":1,"default_wall_type":1,"records":[]}"#,
    ] {
        assert!(
            matches!(Document::from_file(text), Err(Error::BadFile(_))),
            "{text}"
        );
    }
}

#[test]
fn tampered_files_are_refused() {
    let (p, wall) = everything();
    let text = p.doc.to_file();
    let swap = |from: &str, to: &str| {
        assert!(text.contains(from), "{from}");
        text.replacen(from, to, 1)
    };
    let (l1, next) = (p.l1, text.split("\"next_id\":").nth(1).unwrap());
    let next = next.split(',').next().unwrap();
    for (why, text) in [
        (
            "missing level",
            swap(&format!("\"base_level\":{l1}"), "\"base_level\":99999"),
        ),
        (
            "level that is a wall",
            swap(
                &format!("\"base_level\":{l1}"),
                &format!("\"base_level\":{wall}"),
            ),
        ),
        (
            "reused numbers",
            swap(&format!("\"next_id\":{next}"), "\"next_id\":2"),
        ),
        ("repeated name", swap("\"name\":\"L2\"", "\"name\":\"L1\"")),
        (
            "no thickness",
            swap("\"thickness\":215.0", "\"thickness\":0.0"),
        ),
        (
            "crushed wall",
            swap("\"elevation\":3000.0", "\"elevation\":-3000.0"),
        ),
        ("bad formula", swap("Depth / 2", "Depth / Width")),
        ("circular formula", swap("Bay * 2", "Two Bays * 2")),
        ("huge number", swap("4321.987654321", "1e999")),
        ("wrong value type", swap("{\"Text\":\"W1", "{\"Url\":\"W1")),
    ] {
        assert!(
            matches!(Document::from_file(&text), Err(Error::BadFile(_))),
            "{why}"
        );
    }
}

/// Whatever happens to a file, opening it gives a model or says what is wrong.
#[test]
fn damaged_files_never_stop_the_program() {
    let text = everything().0.doc.to_file();
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut pick = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let tries = std::env::var("PARAMAXIS_DAMAGE").ok();
    let tries: usize = tries.and_then(|t| t.parse().ok()).unwrap_or(150);
    let digits: Vec<_> = text
        .bytes()
        .enumerate()
        .filter(|(_, b)| b.is_ascii_digit())
        .map(|(i, _)| i)
        .collect();
    let mut opened = 0;
    for i in 0..tries {
        let mut bytes = text.clone().into_bytes();
        match i % 5 {
            0 => bytes.truncate(pick(text.len())),
            1 => {
                let from = pick(bytes.len());
                let to = (from + 1 + pick(60)).min(bytes.len());
                bytes.drain(from..to);
            }
            // Numbers that are wrong can still be read, and have to be noticed.
            _ => {
                for _ in 0..1 + pick(3) {
                    let at = digits[pick(digits.len())];
                    bytes[at] = b'0' + pick(10) as u8;
                }
            }
        }
        let damaged = String::from_utf8_lossy(&bytes);
        if let Ok(doc) = Document::from_file(&damaged) {
            let _ = BuildingModel::new(&doc);
            let _ = Document::from_file(&doc.to_file());
            opened += 1;
        }
    }
    assert!(opened < tries);
}

/// Files from every earlier format still open.
#[test]
fn files_saved_by_format_1_still_open() {
    let doc = Document::from_file(include_str!("data/format-1.paramaxis")).unwrap();
    assert_eq!(doc.instances_of(doc.default_wall_type()).len(), 1);
    assert_eq!(doc.global_parameters().len(), 2);
}

#[test]
fn files_saved_by_format_2_still_open() {
    let doc = Document::from_file(include_str!("data/format-2.paramaxis")).unwrap();
    let door = doc.types_in(Category::Doors)[0];
    assert_eq!(doc.instances_of(door).len(), 1);
    // Built-in families that did not exist then are there now.
    assert_eq!(doc.types_in(Category::Floors).len(), 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_3_still_open() {
    let doc = Document::from_file(include_str!("data/format-3.paramaxis")).unwrap();
    let floor = doc.types_in(Category::Floors)[0];
    assert_eq!(doc.instances_of(floor).len(), 1);
    assert!(doc.object_style(Category::Sections, None).is_some());
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_4_still_open() {
    let doc = Document::from_file(include_str!("data/format-4.paramaxis")).unwrap();
    assert_eq!((doc.grids().len(), doc.sections().len()), (1, 1));
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_5_still_open() {
    let doc = Document::from_file(include_str!("data/format-5.paramaxis")).unwrap();
    let wall = doc.instances_of(doc.default_wall_type())[0];
    assert!(doc.attached_to(wall).unwrap().is_some());
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_6_still_open() {
    let doc = Document::from_file(include_str!("data/format-6.paramaxis")).unwrap();
    assert_eq!(BuildingModel::new(&doc).rooms().len(), 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_7_still_open() {
    let doc = Document::from_file(include_str!("data/format-7.paramaxis")).unwrap();
    assert_eq!(doc.schedules().len(), 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_8_still_open() {
    let doc = Document::from_file(include_str!("data/format-8.paramaxis")).unwrap();
    assert_eq!(doc.views().len(), 2 * doc.levels().len());
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_9_still_open() {
    let doc = Document::from_file(include_str!("data/format-9.paramaxis")).unwrap();
    assert_eq!(BuildingModel::new(&doc).shafts().len(), 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_10_still_open() {
    let doc = Document::from_file(include_str!("data/format-10.paramaxis")).unwrap();
    assert_eq!(doc.area_schemes().len(), 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_11_still_open() {
    let doc = Document::from_file(include_str!("data/format-11.paramaxis")).unwrap();
    assert!(
        doc.views()
            .iter()
            .all(|(v, _)| doc.view_scale(*v) == Ok(100))
    );
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_12_still_open() {
    let doc = Document::from_file(include_str!("data/format-12.paramaxis")).unwrap();
    assert!(doc.templates().is_empty() && doc.filters().is_empty());
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_13_still_open() {
    let doc = Document::from_file(include_str!("data/format-13.paramaxis")).unwrap();
    assert!(doc.sheets().is_empty() && doc.templates().len() == 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_14_still_open() {
    let doc = Document::from_file(include_str!("data/format-14.paramaxis")).unwrap();
    assert_eq!(doc.sheets().len(), 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_15_still_open() {
    let doc = Document::from_file(include_str!("data/format-15.paramaxis")).unwrap();
    assert_eq!(doc.loaded_families().len(), 4);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_16_still_open() {
    let doc = Document::from_file(include_str!("data/format-16.paramaxis")).unwrap();
    assert!(doc.system_family(Category::ImportedDrawings).is_some());
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_17_still_open() {
    let doc = Document::from_file(include_str!("data/format-17.paramaxis")).unwrap();
    assert_eq!(doc.phases().len(), 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_18_still_open() {
    let doc = Document::from_file(include_str!("data/format-18.paramaxis")).unwrap();
    assert!(!doc.types_in(Category::StructuralFraming).is_empty());
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_19_still_open() {
    let doc = Document::from_file(include_str!("data/format-19.paramaxis")).unwrap();
    assert_eq!(doc.systems().len(), 14);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_20_still_open() {
    let doc = Document::from_file(include_str!("data/format-20.paramaxis")).unwrap();
    assert!(doc.system_family(Category::Topography).is_some());
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_21_still_open() {
    let doc = Document::from_file(include_str!("data/format-21.paramaxis")).unwrap();
    assert!(doc.user() == Some("Ann"));
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_22_still_open() {
    let doc = Document::from_file(include_str!("data/format-22.paramaxis")).unwrap();
    assert_eq!(doc.load_cases().len(), 3);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_23_still_open() {
    let doc = Document::from_file(include_str!("data/format-23.paramaxis")).unwrap();
    assert_eq!(doc.loads().len(), 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_24_still_open() {
    let doc = Document::from_file(include_str!("data/format-24.paramaxis")).unwrap();
    assert_eq!(doc.links().len(), 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_25_still_open() {
    let doc = Document::from_file(include_str!("data/format-25.paramaxis")).unwrap();
    assert_eq!(doc.monitors().len(), 0);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_26_still_open() {
    let doc = Document::from_file(include_str!("data/format-26.paramaxis")).unwrap();
    assert_eq!(doc.schedules().len(), 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_27_still_open() {
    let doc = Document::from_file(include_str!("data/format-27.paramaxis")).unwrap();
    assert!(doc.user().is_some());
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_28_still_open() {
    let doc = Document::from_file(include_str!("data/format-28.paramaxis")).unwrap();
    assert_eq!(doc.levels().len(), 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_29_still_open() {
    let doc = Document::from_file(include_str!("data/format-29.paramaxis")).unwrap();
    assert_eq!(doc.levels().len(), 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_30_still_open() {
    let doc = Document::from_file(include_str!("data/format-30.paramaxis")).unwrap();
    assert!(doc.keynotes_used().is_empty());
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_31_still_open() {
    let doc = Document::from_file(include_str!("data/format-31.paramaxis")).unwrap();
    assert_eq!(doc.keynotes_used().len(), 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_32_still_open() {
    let doc = Document::from_file(include_str!("data/format-32.paramaxis")).unwrap();
    assert_eq!(doc.hidden_on(None).len(), 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_33_still_open() {
    let doc = Document::from_file(include_str!("data/format-33.paramaxis")).unwrap();
    assert_eq!(doc.hidden_on(None).len(), 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_34_still_open() {
    let doc = Document::from_file(include_str!("data/format-34.paramaxis")).unwrap();
    assert_eq!(doc.hidden_on(None).len(), 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_35_still_open() {
    let doc = Document::from_file(include_str!("data/format-35.paramaxis")).unwrap();
    assert_eq!(doc.hidden_on(None).len(), 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_36_still_open() {
    let doc = Document::from_file(include_str!("data/format-36.paramaxis")).unwrap();
    assert_eq!(doc.hidden_on(None).len(), 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_37_still_open() {
    let doc = Document::from_file(include_str!("data/format-37.paramaxis")).unwrap();
    assert_eq!(doc.hidden_on(None).len(), 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_38_still_open() {
    let doc = Document::from_file(include_str!("data/format-38.paramaxis")).unwrap();
    assert_eq!(doc.hidden_on(None).len(), 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_39_still_open() {
    let doc = Document::from_file(include_str!("data/format-39.paramaxis")).unwrap();
    assert_eq!(doc.hidden_on(None).len(), 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_40_still_open() {
    let doc = Document::from_file(include_str!("data/format-40.paramaxis")).unwrap();
    assert_eq!(doc.hidden_on(None).len(), 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_41_still_open() {
    let doc = Document::from_file(include_str!("data/format-41.paramaxis")).unwrap();
    assert!(doc.energy().created);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_42_still_open() {
    let doc = Document::from_file(include_str!("data/format-42.paramaxis")).unwrap();
    assert_eq!(doc.reference_planes().len(), 0);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_43_still_open() {
    let doc = Document::from_file(include_str!("data/format-43.paramaxis")).unwrap();
    assert!(!doc.has_parts());
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_44_still_open() {
    let doc = Document::from_file(include_str!("data/format-44.paramaxis")).unwrap();
    assert!(doc.has_parts());
    assert!(!doc.upright(None).hidden.is_empty());
    assert_eq!(doc.upright(None).style, None);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_45_still_open() {
    let doc = Document::from_file(include_str!("data/format-45.paramaxis")).unwrap();
    assert!(doc.project().browsing.is_empty());
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_46_still_open() {
    let doc = Document::from_file(include_str!("data/format-46.paramaxis")).unwrap();
    assert!(
        doc.wall_joins(doc.wall_shapes().into_keys().next().unwrap()) == Ok([WallJoin::Miter; 2])
    );
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_47_still_open() {
    let doc = Document::from_file(include_str!("data/format-47.paramaxis")).unwrap();
    assert_eq!(doc.model_lines().count(), 0);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_48_still_open() {
    let doc = Document::from_file(include_str!("data/format-48.paramaxis")).unwrap();
    assert_eq!(doc.sun(), SunSettings::default());
    assert!(!doc.upright(None).shadows && !doc.upright(None).locked);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_49_still_open() {
    let doc = Document::from_file(include_str!("data/format-49.paramaxis")).unwrap();
    assert!(
        doc.loaded_families()
            .iter()
            .all(|(id, _)| doc.family_planes(*id) == Ok(&[]))
    );
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_50_still_open() {
    let doc = Document::from_file(include_str!("data/format-50.paramaxis")).unwrap();
    assert_eq!(doc.model_texts().count(), 0);
    assert_eq!(doc.types_in(Category::ModelText).len(), 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_51_still_open() {
    let doc = Document::from_file(include_str!("data/format-51.paramaxis")).unwrap();
    for id in doc.materials() {
        assert_eq!(doc.material(id).unwrap().coat.texture, Texture::Brick);
    }
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_52_still_open() {
    let doc = Document::from_file(include_str!("data/format-52.paramaxis")).unwrap();
    let levels = |s: &Solid| s.levels.is_all();
    for (id, _) in doc.loaded_families() {
        assert!(doc.solids(id).unwrap().iter().all(levels));
    }
    assert_eq!(doc.upright(None).detail_level(), DetailLevel::Fine);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_53_still_open() {
    let doc = Document::from_file(include_str!("data/format-53.paramaxis")).unwrap();
    assert_eq!(doc.detail_scales(), DetailScales::default());
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_54_still_open() {
    let doc = Document::from_file(include_str!("data/format-54.paramaxis")).unwrap();
    let all = |s: &Solid| s.in_front && s.in_side && !s.when_cut;
    for (id, _) in doc.loaded_families() {
        assert!(doc.solids(id).unwrap().iter().all(all));
    }
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_55_still_open() {
    let doc = Document::from_file(include_str!("data/format-55.paramaxis")).unwrap();
    assert!(doc.named_views().is_empty() && doc.upright(None).locked);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_56_still_open() {
    let doc = Document::from_file(include_str!("data/format-56.paramaxis")).unwrap();
    assert!(doc.upright(None).section_box.is_none());
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_57_still_open() {
    let doc = Document::from_file(include_str!("data/format-57.paramaxis")).unwrap();
    assert!(
        doc.views()
            .iter()
            .all(|(v, _)| !doc.view_settings(*v).unwrap().shadows)
    );
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_58_still_open() {
    let doc = Document::from_file(include_str!("data/format-58.paramaxis")).unwrap();
    assert!(
        doc.materials()
            .iter()
            .all(|m| doc.material(*m).unwrap().coat.hatch != Hatch::None)
    );
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_59_still_open() {
    let doc = Document::from_file(include_str!("data/format-59.paramaxis")).unwrap();
    assert!(
        doc.materials()
            .iter()
            .any(|m| doc.material(*m).unwrap().coat.hatch == Hatch::Double)
    );
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_60_still_open() {
    let doc = Document::from_file(include_str!("data/format-60.paramaxis")).unwrap();
    assert_eq!(doc.hatches().len(), 18);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_61_still_open() {
    let doc = Document::from_file(include_str!("data/format-61.paramaxis")).unwrap();
    assert!(doc.named_views().iter().all(|v| !doc.is_walk(*v)));
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_62_still_open() {
    let doc = Document::from_file(include_str!("data/format-62.paramaxis")).unwrap();
    assert!(doc.templates_for(true).is_empty() && !doc.templates().is_empty());
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_63_still_open() {
    let doc = Document::from_file(include_str!("data/format-63.paramaxis")).unwrap();
    let free = |t: &ElementId| doc.template(*t).unwrap().free.clone();
    assert!(doc.templates_for(false).iter().all(|t| free(t).is_empty()));
    // Nothing went by the scale of these until format 131.
    let only_scale = [Setting::Scale].into();
    assert!(
        doc.templates_for(true)
            .iter()
            .all(|t| free(t) == only_scale)
    );
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_64_still_open() {
    let doc = Document::from_file(include_str!("data/format-64.paramaxis")).unwrap();
    assert!(doc.upright(None).graphics.is_empty() && doc.upright(None).filters.is_empty());
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_65_still_open() {
    let doc = Document::from_file(include_str!("data/format-65.paramaxis")).unwrap();
    assert!(!doc.views().is_empty());
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_66_still_open() {
    let doc = Document::from_file(include_str!("data/format-66.paramaxis")).unwrap();
    assert!(
        doc.restyled().is_empty(),
        "older files draw everything as usual"
    );
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_67_still_open() {
    let doc = Document::from_file(include_str!("data/format-67.paramaxis")).unwrap();
    assert!(doc.line_styles().len() == 8 && !doc.restyled().is_empty());
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_68_still_open() {
    let doc = Document::from_file(include_str!("data/format-68.paramaxis")).unwrap();
    assert!(doc.line_patterns().len() == 5 && doc.line_styles().len() == 9);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_69_still_open() {
    let doc = Document::from_file(include_str!("data/format-69.paramaxis")).unwrap();
    assert_eq!(doc.line_weights().perspective, PENS);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_70_still_open() {
    let doc = Document::from_file(include_str!("data/format-70.paramaxis")).unwrap();
    assert_eq!(doc.line_styles().len(), 9);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_71_still_open() {
    let doc = Document::from_file(include_str!("data/format-71.paramaxis")).unwrap();
    assert_eq!(
        doc.upright(None).filter_of_phases(),
        PhaseFilter::ShowComplete
    );
    let north = doc.upright(Some(Side::Facing(Facing::North)));
    assert_eq!(north.filter_of_phases(), PhaseFilter::ShowComplete);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_72_still_open() {
    let doc = Document::from_file(include_str!("data/format-72.paramaxis")).unwrap();
    assert!(doc.model_lines().all(|(_, l)| l.bulges.is_empty()));
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_73_still_open() {
    let doc = Document::from_file(include_str!("data/format-73.paramaxis")).unwrap();
    let west = doc.drawn_on(Side::Facing(Facing::West), 100.0);
    let note = west.iter().find_map(|(_, _, d)| d.note.as_ref());
    assert_eq!(note.unwrap().note.align, paramaxis_core::TextAlign::Center);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_74_still_open() {
    let doc = Document::from_file(include_str!("data/format-74.paramaxis")).unwrap();
    assert!(doc.upright(None).crop.is_none());
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_75_still_open() {
    let doc = Document::from_file(include_str!("data/format-75.paramaxis")).unwrap();
    assert!(
        doc.views()
            .iter()
            .all(|(v, _)| doc.crop(*v) == doc.stored_crop(*v))
    );
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_76_still_open() {
    let doc = Document::from_file(include_str!("data/format-76.paramaxis")).unwrap();
    assert!(doc.named_views().iter().all(|v| doc.name(*v).is_ok()));
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_77_still_open() {
    let doc = Document::from_file(include_str!("data/format-77.paramaxis")).unwrap();
    let north = doc.upright(Some(Side::Facing(Facing::North)));
    assert!(north.crop.is_some_and(|c| c.unseen));
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_78_still_open() {
    let doc = Document::from_file(include_str!("data/format-78.paramaxis")).unwrap();
    assert!(doc.views().iter().any(|(v, _)| doc.underlay(*v).is_some()));
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_79_still_open() {
    let doc = Document::from_file(include_str!("data/format-79.paramaxis")).unwrap();
    assert!(!doc.sun_presets().is_empty());
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_80_still_open() {
    let doc = Document::from_file(include_str!("data/format-80.paramaxis")).unwrap();
    assert!(
        doc.types_in(Category::Gutters).len() == 2 && doc.types_in(Category::SlabEdges).len() == 1
    );
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_81_still_open() {
    let doc = Document::from_file(include_str!("data/format-81.paramaxis")).unwrap();
    assert!(
        doc.types_in(Category::WallSweeps).len() == 4
            && doc.types_in(Category::WallReveals).len() == 2
    );
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_82_still_open() {
    let doc = Document::from_file(include_str!("data/format-82.paramaxis")).unwrap();
    assert_eq!(doc.types_in(Category::Soffits).len(), 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_83_still_open() {
    let doc = Document::from_file(include_str!("data/format-83.paramaxis")).unwrap();
    assert_eq!(doc.room_sums(), RoomSums::default());
    assert_eq!(
        doc.instances_of(doc.types_in(Category::Soffits)[0]).len(),
        1
    );
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_84_still_open() {
    let doc = Document::from_file(include_str!("data/format-84.paramaxis")).unwrap();
    assert!(doc.room_sums().areas_only);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_85_still_open() {
    let doc = Document::from_file(include_str!("data/format-85.paramaxis")).unwrap();
    assert_eq!(doc.hatches().len(), 18);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_86_still_open() {
    let doc = Document::from_file(include_str!("data/format-86.paramaxis")).unwrap();
    assert!(
        doc.materials()
            .iter()
            .any(|m| doc.material(*m).unwrap().coat.face == Hatch::Grid1200)
    );
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_87_still_open() {
    let doc = Document::from_file(include_str!("data/format-87.paramaxis")).unwrap();
    assert!(doc.to_file().contains("through"));
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_88_still_open() {
    let doc = Document::from_file(include_str!("data/format-88.paramaxis")).unwrap();
    assert!(doc.to_file().contains("standing"));
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_89_still_open() {
    let doc = Document::from_file(include_str!("data/format-89.paramaxis")).unwrap();
    assert!(!doc.to_file().contains("\"locks\""));
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_90_still_open() {
    let doc = Document::from_file(include_str!("data/format-90.paramaxis")).unwrap();
    assert!(!doc.to_file().contains("\"bubbles\""));
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_91_still_open() {
    let doc = Document::from_file(include_str!("data/format-91.paramaxis")).unwrap();
    assert!(!doc.to_file().contains("\"jogs\""));
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_92_still_open() {
    let doc = Document::from_file(include_str!("data/format-92.paramaxis")).unwrap();
    assert!(doc.tagged_on(Side::Facing(Facing::South)).is_empty());
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_93_still_open() {
    let doc = Document::from_file(include_str!("data/format-93.paramaxis")).unwrap();
    assert!(!doc.to_file().contains("\"says_equal\""));
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_94_still_open() {
    let doc = Document::from_file(include_str!("data/format-94.paramaxis")).unwrap();
    assert!(!doc.to_file().contains("\"through\":["));
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_95_still_open() {
    let doc = Document::from_file(include_str!("data/format-95.paramaxis")).unwrap();
    assert!(!doc.to_file().contains("\"elbows\""));
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_96_still_open() {
    let doc = Document::from_file(include_str!("data/format-96.paramaxis")).unwrap();
    assert!(doc.grids().iter().all(|(_, l)| !l.is_arc()));
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_97_still_open() {
    let doc = Document::from_file(include_str!("data/format-97.paramaxis")).unwrap();
    let model = BuildingModel::new(&doc);
    assert!(model.shafts().keys().all(|s| doc.dormer_of(*s).is_none()));
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_98_still_open() {
    let doc = Document::from_file(include_str!("data/format-98.paramaxis")).unwrap();
    assert!(
        doc.levels()
            .iter()
            .all(|l| doc.level_elbows(*l) == Ok([0.0; 2]))
    );
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_99_still_open() {
    let doc = Document::from_file(include_str!("data/format-99.paramaxis")).unwrap();
    let parts = |g: ElementId| doc.grid_parts(g).unwrap().len();
    assert!(doc.grids().iter().all(|g| parts(g.0) == 1));
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_100_still_open() {
    let doc = Document::from_file(include_str!("data/format-100.paramaxis")).unwrap();
    let block = doc.project().title_blocks.remove(0);
    let sheets = doc.sheets();
    assert!(!sheets.is_empty());
    for id in sheets {
        let sheet = doc.sheet(id).unwrap();
        assert_eq!(doc.title_block_of(sheet), Some(block.drawing.clone()));
    }
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_101_still_open() {
    let doc = Document::from_file(include_str!("data/format-101.paramaxis")).unwrap();
    let block = doc.project().title_blocks.remove(0);
    assert_eq!(
        (block.name.as_str(), block.drawing.fills.len()),
        ("Ours A3", 0)
    );
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_102_still_open() {
    let doc = Document::from_file(include_str!("data/format-102.paramaxis")).unwrap();
    assert!(doc.revisions().all.is_empty());
    assert_eq!(doc.project().title_blocks[0].drawing.fills.len(), 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_103_still_open() {
    let doc = Document::from_file(include_str!("data/format-103.paramaxis")).unwrap();
    assert!(doc.project().guides.is_empty());
    assert_eq!(doc.revisions().all.len(), 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_104_still_open() {
    let doc = Document::from_file(include_str!("data/format-104.paramaxis")).unwrap();
    assert!(doc.views().iter().all(|(id, _)| doc.whole_view(*id) == *id));
    assert_eq!(doc.project().guides.len(), 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_105_still_open() {
    let doc = Document::from_file(include_str!("data/format-105.paramaxis")).unwrap();
    assert!(doc.views().iter().any(|(id, _)| doc.whole_view(*id) != *id));
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_106_still_open() {
    let doc = Document::from_file(include_str!("data/format-106.paramaxis")).unwrap();
    assert!(doc.views().iter().any(|(id, _)| doc.whole_view(*id) != *id));
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_107_still_open() {
    let doc = Document::from_file(include_str!("data/format-107.paramaxis")).unwrap();
    assert!(
        doc.notes()
            .iter()
            .all(|(_, _, n)| n.looks.is_empty() && n.lists.is_empty())
    );
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_108_still_open() {
    let doc = Document::from_file(include_str!("data/format-108.paramaxis")).unwrap();
    assert!(
        doc.sheets()
            .iter()
            .all(|id| doc.drawn_on(Side::Sheet(*id), 1.0).is_empty())
    );
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_109_still_open() {
    let doc = Document::from_file(include_str!("data/format-109.paramaxis")).unwrap();
    assert!(
        doc.project()
            .title_blocks
            .iter()
            .all(|b| b.drawing.pictures.is_empty())
    );
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_110_still_open() {
    let doc = Document::from_file(include_str!("data/format-110.paramaxis")).unwrap();
    assert!(
        doc.notes()
            .iter()
            .all(|(_, _, n)| n.more.is_empty() && !n.curved)
    );
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_111_still_open() {
    let doc = Document::from_file(include_str!("data/format-111.paramaxis")).unwrap();
    assert!(
        doc.notes()
            .iter()
            .all(|n| n.2.lists.iter().all(|l| l.start.is_none()))
    );
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_112_still_open() {
    let doc = Document::from_file(include_str!("data/format-112.paramaxis")).unwrap();
    assert!(doc.project().keynote_table.notes.is_empty());
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_113_still_open() {
    let doc = Document::from_file(include_str!("data/format-113.paramaxis")).unwrap();
    assert!(
        doc.materials()
            .iter()
            .all(|m| doc.material(*m).unwrap().keynote.is_empty())
    );
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_114_still_open() {
    let doc = Document::from_file(include_str!("data/format-114.paramaxis")).unwrap();
    assert!(doc.project().print_sets.is_empty());
    assert!(doc.project().print_setups.is_empty());
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_115_still_open() {
    let doc = Document::from_file(include_str!("data/format-115.paramaxis")).unwrap();
    assert_eq!(doc.project().print_sets.len(), 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_116_still_open() {
    let doc = Document::from_file(include_str!("data/format-116.paramaxis")).unwrap();
    assert!(
        doc.project()
            .title_blocks
            .iter()
            .flat_map(|b| &b.drawing.pictures)
            .all(|p| p.clip.is_none())
    );
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_117_still_open() {
    let doc = Document::from_file(include_str!("data/format-117.paramaxis")).unwrap();
    assert_eq!(doc.project().title_blocks.len(), 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_118_still_open() {
    let doc = Document::from_file(include_str!("data/format-118.paramaxis")).unwrap();
    assert_eq!(doc.hatches().len(), 18);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_119_still_open() {
    let doc = Document::from_file(include_str!("data/format-119.paramaxis")).unwrap();
    assert!(
        doc.materials()
            .iter()
            .any(|m| doc.material(*m).unwrap().coat.face == Hatch::Brickwork)
    );
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_120_still_open() {
    let doc = Document::from_file(include_str!("data/format-120.paramaxis")).unwrap();
    assert!(doc.schedules().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_121_still_open() {
    let doc = Document::from_file(include_str!("data/format-121.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_122_still_open() {
    let doc = Document::from_file(include_str!("data/format-122.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_123_still_open() {
    let doc = Document::from_file(include_str!("data/format-123.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_124_still_open() {
    let doc = Document::from_file(include_str!("data/format-124.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_125_still_open() {
    let doc = Document::from_file(include_str!("data/format-125.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_126_still_open() {
    let doc = Document::from_file(include_str!("data/format-126.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_127_still_open() {
    let doc = Document::from_file(include_str!("data/format-127.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_128_still_open() {
    let doc = Document::from_file(include_str!("data/format-128.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_129_still_open() {
    let doc = Document::from_file(include_str!("data/format-129.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_130_still_open() {
    let doc = Document::from_file(include_str!("data/format-130.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_131_still_open() {
    let doc = Document::from_file(include_str!("data/format-131.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_132_still_open() {
    let doc = Document::from_file(include_str!("data/format-132.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_133_still_open() {
    let doc = Document::from_file(include_str!("data/format-133.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_134_still_open() {
    let doc = Document::from_file(include_str!("data/format-134.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_135_still_open() {
    let doc = Document::from_file(include_str!("data/format-135.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_136_still_open() {
    let doc = Document::from_file(include_str!("data/format-136.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_137_still_open() {
    let doc = Document::from_file(include_str!("data/format-137.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_138_still_open() {
    let doc = Document::from_file(include_str!("data/format-138.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_139_still_open() {
    let doc = Document::from_file(include_str!("data/format-139.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_140_still_open() {
    let doc = Document::from_file(include_str!("data/format-140.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_141_still_open() {
    let doc = Document::from_file(include_str!("data/format-141.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_142_still_open() {
    let doc = Document::from_file(include_str!("data/format-142.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_143_still_open() {
    let doc = Document::from_file(include_str!("data/format-143.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_144_still_open() {
    let doc = Document::from_file(include_str!("data/format-144.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_145_still_open() {
    let doc = Document::from_file(include_str!("data/format-145.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_146_still_open() {
    let doc = Document::from_file(include_str!("data/format-146.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_147_still_open() {
    let doc = Document::from_file(include_str!("data/format-147.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_148_still_open() {
    let doc = Document::from_file(include_str!("data/format-148.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_149_still_open() {
    let doc = Document::from_file(include_str!("data/format-149.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_150_still_open() {
    let doc = Document::from_file(include_str!("data/format-150.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_151_still_open() {
    let doc = Document::from_file(include_str!("data/format-151.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_152_still_open() {
    let doc = Document::from_file(include_str!("data/format-152.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_153_still_open() {
    let doc = Document::from_file(include_str!("data/format-153.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_154_still_open() {
    let doc = Document::from_file(include_str!("data/format-154.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_155_still_open() {
    let doc = Document::from_file(include_str!("data/format-155.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_156_still_open() {
    let doc = Document::from_file(include_str!("data/format-156.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_157_still_open() {
    let doc = Document::from_file(include_str!("data/format-157.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_158_still_open() {
    let doc = Document::from_file(include_str!("data/format-158.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_159_still_open() {
    let doc = Document::from_file(include_str!("data/format-159.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_160_still_open() {
    let doc = Document::from_file(include_str!("data/format-160.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_161_still_open() {
    let doc = Document::from_file(include_str!("data/format-161.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_162_still_open() {
    let doc = Document::from_file(include_str!("data/format-162.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_163_still_open() {
    let doc = Document::from_file(include_str!("data/format-163.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_164_still_open() {
    let doc = Document::from_file(include_str!("data/format-164.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_165_still_open() {
    let doc = Document::from_file(include_str!("data/format-165.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_166_still_open() {
    let doc = Document::from_file(include_str!("data/format-166.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_167_still_open() {
    let doc = Document::from_file(include_str!("data/format-167.paramaxis")).unwrap();
    assert!(doc.sheets().len() > 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_168_still_open() {
    let doc = Document::from_file(include_str!("data/format-168.paramaxis")).unwrap();
    assert!(doc.survey_point().is_none());
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_169_still_open() {
    let doc = Document::from_file(include_str!("data/format-169.paramaxis")).unwrap();
    assert!(
        doc.views()
            .iter()
            .all(|(v, _)| doc.stored_crop_shape(*v).is_none())
    );
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_170_still_open() {
    let doc = Document::from_file(include_str!("data/format-170.paramaxis")).unwrap();
    assert!(doc.color_schemes().is_empty());
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_171_still_open() {
    let doc = Document::from_file(include_str!("data/format-171.paramaxis")).unwrap();
    assert!(
        !doc.subcategories(paramaxis_core::Category::Furniture)
            .is_empty()
    );
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_172_still_open() {
    let doc = Document::from_file(include_str!("data/format-172.paramaxis")).unwrap();
    assert_eq!(doc.phase_filters().len(), 7);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_173_still_open() {
    let doc = Document::from_file(include_str!("data/format-173.paramaxis")).unwrap();
    assert!(doc.cad_setups().is_empty());
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_174_still_open() {
    let doc = Document::from_file(include_str!("data/format-174.paramaxis")).unwrap();
    assert_eq!(doc.cad_setups().len(), 1);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_175_still_open() {
    let doc = Document::from_file(include_str!("data/format-175.paramaxis")).unwrap();
    assert!(!doc.schedules().is_empty());
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_176_still_open() {
    let doc = Document::from_file(include_str!("data/format-176.paramaxis")).unwrap();
    assert!(doc.levels().len() >= 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_177_still_open() {
    let doc = Document::from_file(include_str!("data/format-177.paramaxis")).unwrap();
    assert!(doc.levels().len() >= 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_178_still_open() {
    let doc = Document::from_file(include_str!("data/format-178.paramaxis")).unwrap();
    assert!(doc.levels().len() >= 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_179_still_open() {
    let doc = Document::from_file(include_str!("data/format-179.paramaxis")).unwrap();
    assert!(doc.levels().len() >= 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_180_still_open() {
    let doc = Document::from_file(include_str!("data/format-180.paramaxis")).unwrap();
    assert!(doc.levels().len() >= 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_181_still_open() {
    let doc = Document::from_file(include_str!("data/format-181.paramaxis")).unwrap();
    assert!(doc.levels().len() >= 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_182_still_open() {
    let doc = Document::from_file(include_str!("data/format-182.paramaxis")).unwrap();
    assert!(doc.levels().len() >= 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_183_still_open() {
    let doc = Document::from_file(include_str!("data/format-183.paramaxis")).unwrap();
    assert!(doc.levels().len() >= 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_184_still_open() {
    let doc = Document::from_file(include_str!("data/format-184.paramaxis")).unwrap();
    assert!(doc.levels().len() >= 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_185_still_open() {
    let doc = Document::from_file(include_str!("data/format-185.paramaxis")).unwrap();
    assert!(doc.levels().len() >= 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_186_still_open() {
    let doc = Document::from_file(include_str!("data/format-186.paramaxis")).unwrap();
    assert!(doc.levels().len() >= 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_187_still_open() {
    let doc = Document::from_file(include_str!("data/format-187.paramaxis")).unwrap();
    assert!(doc.levels().len() >= 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_188_still_open() {
    let doc = Document::from_file(include_str!("data/format-188.paramaxis")).unwrap();
    assert!(doc.levels().len() >= 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_189_still_open() {
    let doc = Document::from_file(include_str!("data/format-189.paramaxis")).unwrap();
    assert!(doc.levels().len() >= 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_190_still_open() {
    let doc = Document::from_file(include_str!("data/format-190.paramaxis")).unwrap();
    assert!(doc.levels().len() >= 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_191_still_open() {
    let doc = Document::from_file(include_str!("data/format-191.paramaxis")).unwrap();
    assert!(doc.levels().len() >= 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_192_still_open() {
    let doc = Document::from_file(include_str!("data/format-192.paramaxis")).unwrap();
    assert!(doc.levels().len() >= 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_193_still_open() {
    let doc = Document::from_file(include_str!("data/format-193.paramaxis")).unwrap();
    assert!(doc.levels().len() >= 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_194_still_open() {
    let doc = Document::from_file(include_str!("data/format-194.paramaxis")).unwrap();
    assert!(doc.levels().len() >= 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_195_still_open() {
    let doc = Document::from_file(include_str!("data/format-195.paramaxis")).unwrap();
    assert!(doc.levels().len() >= 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_196_still_open() {
    let doc = Document::from_file(include_str!("data/format-196.paramaxis")).unwrap();
    assert!(doc.levels().len() >= 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_197_still_open() {
    let doc = Document::from_file(include_str!("data/format-197.paramaxis")).unwrap();
    assert!(doc.levels().len() >= 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_198_still_open() {
    let doc = Document::from_file(include_str!("data/format-198.paramaxis")).unwrap();
    assert!(doc.levels().len() >= 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_199_still_open() {
    let doc = Document::from_file(include_str!("data/format-199.paramaxis")).unwrap();
    assert!(doc.levels().len() >= 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_200_still_open() {
    let doc = Document::from_file(include_str!("data/format-200.paramaxis")).unwrap();
    assert!(doc.levels().len() >= 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_201_still_open() {
    let doc = Document::from_file(include_str!("data/format-201.paramaxis")).unwrap();
    assert!(doc.levels().len() >= 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_202_still_open() {
    let doc = Document::from_file(include_str!("data/format-202.paramaxis")).unwrap();
    assert!(doc.levels().len() >= 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_203_still_open() {
    let doc = Document::from_file(include_str!("data/format-203.paramaxis")).unwrap();
    assert!(doc.levels().len() >= 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

#[test]
fn files_saved_by_format_204_still_open() {
    let doc = Document::from_file(include_str!("data/format-204.paramaxis")).unwrap();
    assert!(doc.levels().len() >= 2);
    assert!(Document::from_file(&doc.to_file()).is_ok());
}

/// Guards against changing the format without meaning to. If this fails, raise
/// `FORMAT_VERSION`, keep opening the old layout, and add a new sample.
#[test]
fn files_saved_by_format_205_still_open() {
    assert_eq!(FORMAT_VERSION, 205);
    let text = include_str!("data/format-205.paramaxis");
    let doc = Document::from_file(text).unwrap();
    assert_eq!(doc.to_file(), text.trim_end());
}

#[test]
fn files_with_bad_received_data_are_refused() {
    let text = include_str!("data/format-205.paramaxis");
    for (from, to) in [
        // It could otherwise put anything at all in an IFC file.
        ("IFCPROPERTYSINGLEVALUE", "IFCWALL();#1=X"),
        ("2kQjEKvCj50gtVfaj0aFjk", "2kQjEKvCj50gtVfaj0aF');"),
        ("\"IFCWALLTYPE\"", "\"IFC WALL\""),
        ("\"TIMEUNIT\"", "\"TIME.UNIT\""),
        ("IFCREINFORCINGBAR", "IFCWALL();#1=X"),
        ("IFCSWEPTDISKSOLID", "IFC DISK"),
    ] {
        let changed = text.replacen(from, to, 1);
        assert_ne!(changed, text);
        assert!(Document::from_file(&changed).is_err(), "{to}");
    }
}
