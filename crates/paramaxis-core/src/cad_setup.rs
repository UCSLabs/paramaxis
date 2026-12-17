//! Ways of writing drawings to DWG and DXF files: what layers things go on, in
//! what colours, in what units and for what versions of the format.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// What layer a kind of thing goes on, and in what colour.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CadLayer {
    pub name: String,
    /// One of the 255 numbered colours of CAD programs, which everything on the
    /// layer is drawn in. `None` keeps each thing's own colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<u8>,
}

/// How colours are written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CadColors {
    /// The nearest of the 255 numbered colours, which every program has.
    Index,
    /// Exactly, as red, green and blue.
    #[default]
    True,
}

impl CadColors {
    pub const ALL: [Self; 2] = [Self::True, Self::Index];

    pub fn name(self) -> &'static str {
        match self {
            Self::Index => "Index colours (255)",
            Self::True => "True colours (RGB)",
        }
    }
}

/// What one unit of a drawing is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CadUnit {
    #[default]
    Millimetre,
    Centimetre,
    Metre,
    Inch,
    Foot,
}

impl CadUnit {
    pub const ALL: [Self; 5] = [
        Self::Millimetre,
        Self::Centimetre,
        Self::Metre,
        Self::Inch,
        Self::Foot,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Millimetre => "Millimetre",
            Self::Centimetre => "Centimetre",
            Self::Metre => "Metre",
            Self::Inch => "Inch",
            Self::Foot => "Foot",
        }
    }

    /// How many millimetres one is.
    pub fn millimetres(self) -> f64 {
        match self {
            Self::Millimetre => 1.0,
            Self::Centimetre => 10.0,
            Self::Metre => 1000.0,
            Self::Inch => 25.4,
            Self::Foot => 304.8,
        }
    }

    /// The number that DWG and DXF files give it.
    pub fn code(self) -> i16 {
        match self {
            Self::Millimetre => 4,
            Self::Centimetre => 5,
            Self::Metre => 6,
            Self::Inch => 1,
            Self::Foot => 2,
        }
    }
}

/// Which version of the formats is written, by the year of the program that
/// brought it in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CadVersion {
    #[default]
    Of2018,
    Of2013,
    Of2010,
    Of2007,
}

impl CadVersion {
    pub const ALL: [Self; 4] = [Self::Of2018, Self::Of2013, Self::Of2010, Self::Of2007];

    pub fn name(self) -> &'static str {
        match self {
            Self::Of2018 => "2018",
            Self::Of2013 => "2013",
            Self::Of2010 => "2010",
            Self::Of2007 => "2007",
        }
    }
}

/// A named way of writing DWG and DXF files.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CadSetup {
    pub name: String,
    /// By the name of what is drawn, such as a category: the layer it goes on,
    /// where that is not one named after it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub layers: BTreeMap<String, CadLayer>,
    #[serde(default)]
    pub colors: CadColors,
    #[serde(default)]
    pub unit: CadUnit,
    #[serde(default)]
    pub version: CadVersion,
}

/// Layer names in the way that the American Institute of Architects suggests,
/// for what has one.
const AIA: &[(&str, &str)] = &[
    ("Walls", "A-WALL"),
    ("Doors", "A-DOOR"),
    ("Windows", "A-GLAZ"),
    ("Curtain Panels", "A-GLAZ-CWMG"),
    ("Curtain Wall Mullions", "A-GLAZ-MULL"),
    ("Floors", "A-FLOR"),
    ("Roofs", "A-ROOF"),
    ("Ceilings", "A-CLNG"),
    ("Stairs", "A-FLOR-STRS"),
    ("Railings", "A-FLOR-HRAL"),
    ("Ramps", "A-FLOR-RAMP"),
    ("Columns", "A-COLS"),
    ("Structural Columns", "S-COLS"),
    ("Structural Framing", "S-BEAM"),
    ("Structural Foundations", "S-FNDN"),
    ("Furniture", "I-FURN"),
    ("Casework", "A-FLOR-CASE"),
    ("Plumbing Fixtures", "P-FIXT"),
    ("Lighting Fixtures", "E-LITE"),
    ("Rooms", "A-AREA-IDEN"),
    ("Areas", "A-AREA"),
    ("Grids", "S-GRID"),
    ("Levels", "A-ANNO-LEVL"),
    ("Dimensions", "A-ANNO-DIMS"),
    ("Text Notes", "A-ANNO-TEXT"),
    ("Tags", "A-ANNO-SYMB"),
    ("Topography", "C-TOPO"),
    ("Generic Models", "A-GENM"),
    ("Detail Items", "A-DETL"),
    ("Lines", "A-DETL-THIN"),
    ("Patterns", "A-PATT"),
    ("Title Blocks", "G-ANNO-TTLB"),
];

impl CadSetup {
    /// Layers named after the categories, in their own colours.
    pub fn usual() -> Self {
        Self {
            name: "Usual".into(),
            ..Self::default()
        }
    }

    /// Layers named in the way that is usual in America.
    pub fn aia(name: &str) -> Self {
        let layer = |(what, layer): &(&str, &str)| {
            let layer = CadLayer {
                name: (*layer).into(),
                color: None,
            };
            ((*what).to_string(), layer)
        };
        Self {
            name: name.into(),
            layers: AIA.iter().map(layer).collect(),
            ..Self::default()
        }
    }

    /// The layer that something of a kind goes on.
    pub fn layer<'a>(&'a self, what: &'a str) -> &'a str {
        self.layers.get(what).map_or(what, |l| l.name.as_str())
    }

    /// The colour that everything on it is drawn in, if it is one.
    pub fn color(&self, what: &str) -> Option<u8> {
        self.layers.get(what).and_then(|l| l.color)
    }

    fn problem(&self) -> Option<&'static str> {
        if self.name.trim().is_empty() {
            return Some("setups for CAD files need a name each");
        }
        if self.name.trim() == "Usual" {
            return Some("the usual setup for CAD files is already called that");
        }
        for (what, layer) in &self.layers {
            if !is_layer_name(&layer.name) || what.is_empty() {
                return Some("a layer has to have a name without any of < > / \\ \" : ; ? * | = `");
            }
            if layer.color == Some(0) {
                return Some("layer colours are numbered from 1 to 255");
            }
        }
        None
    }
}

/// Whether CAD programs allow a layer to be called that.
pub fn is_layer_name(name: &str) -> bool {
    let bad = |c: char| "<>/\\\":;?*|=`".contains(c) || c.is_control();
    !name.trim().is_empty() && name.len() <= 255 && !name.contains(bad)
}

pub(crate) fn problem_of(setups: &[CadSetup], chosen: Option<&str>) -> Option<&'static str> {
    if let Some(problem) = setups.iter().find_map(CadSetup::problem) {
        return Some(problem);
    }
    let mut names: Vec<_> = setups.iter().map(|s| s.name.trim()).collect();
    names.sort_unstable();
    if names.windows(2).any(|w| w[0] == w[1]) {
        return Some("two setups for CAD files cannot have the same name");
    }
    if chosen.is_some_and(|c| !names.contains(&c)) {
        return Some("the setup for CAD files that is used has to be one of them");
    }
    None
}

impl crate::Document {
    /// The setups that have names, in order.
    pub fn cad_setups(&self) -> Vec<CadSetup> {
        self.project().cad_setups
    }

    /// The setup that files are written with: the one chosen, or the usual one.
    pub fn cad_setup(&self) -> CadSetup {
        let project = self.project();
        let chosen = project.cad_setup.as_deref();
        let found = project
            .cad_setups
            .into_iter()
            .find(|s| Some(&*s.name) == chosen);
        found.unwrap_or_else(CadSetup::usual)
    }

    /// The name of that, if it is not the usual one.
    pub fn chosen_cad_setup(&self) -> Option<String> {
        self.project().cad_setup
    }
}

impl crate::transaction::Transaction<'_> {
    /// The setups with names, and the one used, or `None` for the usual one.
    pub fn set_cad_setups(
        &mut self,
        setups: Vec<CadSetup>,
        chosen: Option<String>,
    ) -> crate::Result<()> {
        let mut project = self.project();
        project.cad_setups = setups;
        project.cad_setup = chosen;
        self.set_project(project)
    }
}

/// What is drawn on layers besides the categories.
pub const OTHER_LAYERS: [&str; 9] = [
    "Cut",
    "Outlines",
    "Patterns",
    "Pictures",
    "Callouts",
    "Legend",
    "Underlay",
    "Schedules",
    "0",
];

/// What can go on a layer of its own, in the order it is listed.
pub fn cad_kinds() -> Vec<&'static str> {
    let categories = crate::Category::ALL.iter().map(|c| c.name());
    categories.chain(OTHER_LAYERS).collect()
}
