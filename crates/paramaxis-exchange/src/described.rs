//! What the shapes, materials and kinds of elements in an IFC file say, kept to
//! be written back as they came.

use paramaxis_core::Item;

use crate::received::Tally;
use crate::step::{Entities, Value};

/// How the values of an entity are kept, one letter each: `l` for a length, `a`
/// for an angle, `n` for one that is never written, as later versions work it out,
/// and `.` for anything else. Those that a file leaves off the end are missing.
/// Anything not listed is not kept, and what it is part of is written as a mesh.
fn layout(kind: &str) -> Option<&'static str> {
    Some(match kind.strip_prefix("IFC")? {
        "CARTESIANPOINT" | "CARTESIANPOINTLIST2D" | "CARTESIANPOINTLIST3D" => "l",
        "DIRECTION" | "PLANE" | "POLYLINE" | "POLYLOOP" | "EDGELOOP" | "VERTEXPOINT" => ".",
        "VECTOR" | "CYLINDRICALSURFACE" | "SPHERICALSURFACE" | "CIRCLE" => ".l",
        "AXIS1PLACEMENT" | "AXIS2PLACEMENT2D" | "LINE" | "COMPOSITECURVE" => "..",
        "AXIS2PLACEMENT3D" | "COMPOSITECURVESEGMENT" | "INDEXEDPOLYCURVE" => "...",
        "ELLIPSE" | "TOROIDALSURFACE" => ".ll",
        "TRIMMEDCURVE" => ".....",
        "BSPLINECURVEWITHKNOTS" => "........",
        "RATIONALBSPLINECURVEWITHKNOTS" => ".........",
        "BSPLINESURFACEWITHKNOTS" => "............",
        "RATIONALBSPLINESURFACEWITHKNOTS" => ".............",
        "SURFACEOFLINEAREXTRUSION" => "...l",
        "SURFACEOFREVOLUTION" => "...",
        "ARBITRARYCLOSEDPROFILEDEF" | "ARBITRARYOPENPROFILEDEF" => "...",
        "ARBITRARYPROFILEDEFWITHVOIDS" | "COMPOSITEPROFILEDEF" => "....",
        "DERIVEDPROFILEDEF" => ".....",
        "CIRCLEPROFILEDEF" => "...l",
        "CIRCLEHOLLOWPROFILEDEF" | "RECTANGLEPROFILEDEF" | "ELLIPSEPROFILEDEF" => "...ll",
        "ROUNDEDRECTANGLEPROFILEDEF" => "...lll",
        "RECTANGLEHOLLOWPROFILEDEF" => "...lllll",
        "ISHAPEPROFILEDEF" => "...lllllla",
        "LSHAPEPROFILEDEF" => "...lllllann",
        "USHAPEPROFILEDEF" => "...llllllan",
        "CSHAPEPROFILEDEF" => "...llllln",
        "TSHAPEPROFILEDEF" => "...lllllllaan",
        "ZSHAPEPROFILEDEF" => "...llllll",
        "EXTRUDEDAREASOLID" => "...l",
        "REVOLVEDAREASOLID" => "...a",
        "SURFACECURVESWEPTAREASOLID" => "......",
        "SWEPTDISKSOLID" => ".ll..",
        "SWEPTDISKSOLIDPOLYGONAL" => ".ll..l",
        "BOOLEANRESULT" | "BOOLEANCLIPPINGRESULT" => "...",
        "CSGSOLID" => ".",
        "BLOCK" => ".lll",
        "HALFSPACESOLID" => "..",
        "POLYGONALBOUNDEDHALFSPACE" => "....",
        "FACETEDBREP"
        | "ADVANCEDBREP"
        | "CLOSEDSHELL"
        | "OPENSHELL"
        | "CONNECTEDFACESET"
        | "FACE"
        | "SHELLBASEDSURFACEMODEL"
        | "FACEBASEDSURFACEMODEL"
        | "INDEXEDPOLYGONALFACE" => ".",
        "FACEOUTERBOUND" | "FACEBOUND" | "INDEXEDPOLYGONALFACEWITHVOIDS" => "..",
        "POLYGONALFACESET" | "EDGECURVE" | "ORIENTEDEDGE" => "....",
        "TRIANGULATEDFACESET" => ".....",
        "ADVANCEDFACE" => "...",
        "MATERIAL" | "MATERIALLAYERSET" | "MATERIALCONSTITUENTSET" => "...",
        "MATERIALLIST" => ".",
        "MATERIALLAYER" => ".l.....",
        "MATERIALLAYERSETUSAGE" => "...ll",
        "MATERIALCONSTITUENT" => ".....",
        "MATERIALPROFILE" => "......",
        "MATERIALPROFILESET" => "....",
        "MATERIALPROFILESETUSAGE" => "..l",
        _ => return None,
    })
}

/// Whether an item of a shape is only flat faces, which a mesh is as good as.
pub fn is_faceted(kind: &str) -> bool {
    matches!(
        kind,
        "IFCFACETEDBREP"
            | "IFCFACETEDBREPWITHVOIDS"
            | "IFCPOLYGONALFACESET"
            | "IFCTRIANGULATEDFACESET"
            | "IFCSHELLBASEDSURFACEMODEL"
            | "IFCFACEBASEDSURFACEMODEL"
    )
}

/// Whether any of it is curved, which flat faces are not as good as.
pub fn has_curves(item: &Item) -> bool {
    match item {
        Item::Thing(kind, items) | Item::Typed(kind, items) => {
            let straight = ["RECTANGLEPROFILEDEF", "ARBITRARYCLOSEDPROFILEDEF"];
            let named = kind.trim_start_matches("IFC");
            let is_other_profile = named.ends_with("PROFILEDEF") && !straight.contains(&named);
            let round = [
                "CIRCLE", "ELLIPSE", "SPLINE", "ARCINDEX", "DISK", "REVOLVED",
            ];
            is_other_profile
                || round.iter().any(|r| named.contains(r))
                || items.iter().any(has_curves)
        }
        Item::List(items) => items.iter().any(has_curves),
        _ => false,
    }
}

/// Reads descriptions out of a file, in millimetres and radians.
#[derive(Clone, Copy)]
pub struct Descriptions<'a> {
    pub entities: &'a Entities,
    /// Millimetres in a unit of length, and radians in one of angle.
    pub scale: f64,
    pub turn: f64,
}

impl Descriptions<'_> {
    /// An entity with all that it refers to, or nothing if any of that is not
    /// something that can be kept.
    pub fn whole(&self, id: u64, tally: &mut Tally) -> Option<Item> {
        tally.limited(|tally| self.thing(id, tally, 0))
    }

    fn thing(&self, id: u64, tally: &mut Tally, depth: usize) -> Option<Item> {
        let entity = self.entities.get(&id).filter(|_| depth < 40)?;
        let kind = entity.kind.as_str();
        let layout: Vec<char> = layout(kind)?.chars().filter(|c| *c != ' ').collect();
        if entity.values.len() > layout.len() {
            return None;
        }
        // How far along a circle something is, and not along a line.
        let turns = kind == "IFCTRIMMEDCURVE"
            && entity.value(0).reference().is_some_and(|b| {
                let basis = self.entities.get(&b).map_or("", |e| e.kind.as_str());
                matches!(basis, "IFCCIRCLE" | "IFCELLIPSE")
            });
        let mut values = vec![];
        for (i, letter) in layout.into_iter().enumerate() {
            let by = match letter {
                'n' => continue,
                'l' => self.scale,
                'a' => self.turn,
                _ if turns && (i == 1 || i == 2) => self.turn,
                _ => 1.0,
            };
            values.push(self.item(entity.value(i), by, tally, depth)?);
        }
        Some(Item::Thing(kind.into(), values))
    }

    fn item(&self, value: &Value, by: f64, tally: &mut Tally, depth: usize) -> Option<Item> {
        tally.take()?;
        let mut all = |items: &[Value]| {
            let items = items.iter().map(|v| self.item(v, by, tally, depth));
            items.collect::<Option<Vec<_>>>()
        };
        Some(match value {
            Value::Ref(id) => self.thing(*id, tally, depth + 1)?,
            Value::Whole(v) if by == 1.0 => Item::Whole(*v),
            Value::Whole(v) => Item::Number(*v as f64 * by),
            Value::Number(v) => Item::Number(v * by),
            Value::Text(v) => Item::Text(v.clone()),
            Value::Word(v) => Item::Word(v.clone()),
            Value::Missing => Item::Missing,
            Value::List(items) => Item::List(all(items)?),
            Value::Typed(kind, items) => Item::Typed(kind.clone(), all(items)?),
        })
    }

    /// What kind of element something is in IFC4, with what only that kind has.
    /// `of` is the kind of its type. Nothing, if it is of no kind there.
    pub fn class(&self, id: u64, of: Option<&str>) -> Option<Item> {
        let entity = self.entities.get(&id)?;
        let mut kind = entity.kind.trim_end_matches("STANDARDCASE");
        let mut layout = extra(kind)?;
        // It was the type that said what something is, before each had a kind.
        let theirs = of.and_then(|of| of.strip_suffix("TYPE"));
        let theirs = theirs.filter(|_| layout.is_empty());
        if let Some((theirs, found)) = theirs.and_then(|k| Some((k, extra(k)?)))
            && !found.is_empty()
        {
            (kind, layout) = (theirs, found);
        }
        let values = layout.chars().enumerate().map(|(i, letter)| {
            let by = match letter {
                'l' => self.scale,
                's' => self.scale * self.scale / 1e6,
                _ => 1.0,
            };
            let value = match (entity.value(8 + i), letter) {
                (Value::Word(word), 'w') => Item::Word(word.clone()),
                (_, 'w') => Item::Word("NOTDEFINED".into()),
                (Value::Text(text), '.') => Item::Text(text.clone()),
                (Value::Whole(v), 'i') => Item::Whole(*v),
                (Value::Number(_) | Value::Whole(_), 'l' | 's') => {
                    Item::Number(entity.value(8 + i).number().unwrap_or(0.0) * by)
                }
                (Value::Word(word), 'o') => Item::Word(word.clone()),
                _ => Item::Missing,
            };
            // Nothing can be of no length.
            match value {
                Item::Number(v) if v <= 0.0 => Item::Missing,
                value => value,
            }
        });
        Some(Item::Thing(kind.into(), values.collect())).filter(|item| item.is_sound(0))
    }
}

/// What each kind of element has after what all have: `w` for a word that says
/// which of its kind it is, `o` for one that it need not have, `l` for a length,
/// `s` for an area, `i` for a count and `.` for text.
pub fn extra(kind: &str) -> Option<&'static str> {
    Some(match kind.strip_prefix("IFC")? {
        "FURNISHINGELEMENT"
        | "DISTRIBUTIONELEMENT"
        | "DISTRIBUTIONFLOWELEMENT"
        | "DISTRIBUTIONCONTROLELEMENT"
        | "FLOWSEGMENT"
        | "FLOWFITTING"
        | "FLOWTERMINAL"
        | "FLOWCONTROLLER"
        | "FLOWMOVINGDEVICE"
        | "FLOWSTORAGEDEVICE"
        | "FLOWTREATMENTDEVICE"
        | "ENERGYCONVERSIONDEVICE"
        | "CIVILELEMENT" => "",
        "PILE" => "wo",
        "ELEMENTASSEMBLY" => "ow",
        "STAIRFLIGHT" => "iillw",
        "REINFORCINGBAR" => ".lslwo",
        "REINFORCINGMESH" => ".llllssllw",
        "MECHANICALFASTENER" => "llw",
        "BEAM" | "COLUMN" | "MEMBER" | "PLATE" | "SLAB" | "ROOF" | "COVERING" | "CURTAINWALL"
        | "FOOTING" | "RAILING" | "RAMP" | "RAMPFLIGHT" | "STAIR" | "WALL" | "CHIMNEY"
        | "SHADINGDEVICE" | "BUILDINGELEMENTPROXY" | "BUILDINGELEMENTPART"
        | "GEOGRAPHICELEMENT" | "TRANSPORTELEMENT" | "FURNITURE" | "SYSTEMFURNITUREELEMENT"
        | "DISCRETEACCESSORY" | "FASTENER" | "VIBRATIONISOLATOR"
        // Services.
        | "ACTUATOR" | "AIRTERMINAL" | "AIRTERMINALBOX" | "AIRTOAIRHEATRECOVERY" | "ALARM"
        | "AUDIOVISUALAPPLIANCE" | "BOILER" | "BURNER" | "CABLECARRIERFITTING"
        | "CABLECARRIERSEGMENT" | "CABLEFITTING" | "CABLESEGMENT" | "CHILLER" | "COIL"
        | "COMMUNICATIONSAPPLIANCE" | "COMPRESSOR" | "CONDENSER" | "CONTROLLER"
        | "COOLEDBEAM" | "COOLINGTOWER" | "DAMPER" | "DISTRIBUTIONCHAMBERELEMENT"
        | "DUCTFITTING" | "DUCTSEGMENT" | "DUCTSILENCER" | "ELECTRICAPPLIANCE"
        | "ELECTRICDISTRIBUTIONBOARD" | "ELECTRICFLOWSTORAGEDEVICE" | "ELECTRICGENERATOR"
        | "ELECTRICMOTOR" | "ELECTRICTIMECONTROL" | "ENGINE" | "EVAPORATIVECOOLER"
        | "EVAPORATOR" | "FAN" | "FILTER" | "FIRESUPPRESSIONTERMINAL" | "FLOWINSTRUMENT"
        | "FLOWMETER" | "HEATEXCHANGER" | "HUMIDIFIER" | "INTERCEPTOR" | "JUNCTIONBOX"
        | "LAMP" | "LIGHTFIXTURE" | "MEDICALDEVICE" | "MOTORCONNECTION" | "OUTLET"
        | "PIPEFITTING" | "PIPESEGMENT" | "PROTECTIVEDEVICE" | "PROTECTIVEDEVICETRIPPINGUNIT"
        | "PUMP" | "SANITARYTERMINAL" | "SENSOR" | "SOLARDEVICE" | "SPACEHEATER"
        | "STACKTERMINAL" | "SWITCHINGDEVICE" | "TANK" | "TRANSFORMER" | "TUBEBUNDLE"
        | "UNITARYCONTROLELEMENT" | "UNITARYEQUIPMENT" | "VALVE" | "WASTETERMINAL" => "w",
        _ => return None,
    })
}
