//! What things are made of, as far as it can be seen.

use serde::{Deserialize, Serialize};

use crate::model::Record;
use crate::{Color, Document, ElementId, Error, Hatch, Result, Transaction};

/// What a material looks like close to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Texture {
    /// One colour all over, like paint.
    #[default]
    Plain,
    Plaster,
    Concrete,
    Brick,
    Block,
    Stone,
    /// Wood in one piece.
    Timber,
    /// Wood side by side.
    Boards,
    Tiles,
    RoofTiles,
    Metal,
    Glass,
    Grass,
    Gravel,
    Carpet,
}

impl Texture {
    pub const ALL: [Self; 15] = [
        Self::Plain,
        Self::Plaster,
        Self::Concrete,
        Self::Brick,
        Self::Block,
        Self::Stone,
        Self::Timber,
        Self::Boards,
        Self::Tiles,
        Self::RoofTiles,
        Self::Metal,
        Self::Glass,
        Self::Grass,
        Self::Gravel,
        Self::Carpet,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Plain => "Plain",
            Self::Plaster => "Plaster",
            Self::Concrete => "Concrete",
            Self::Brick => "Brickwork",
            Self::Block => "Blockwork",
            Self::Stone => "Stone",
            Self::Timber => "Timber",
            Self::Boards => "Boards",
            Self::Tiles => "Tiles",
            Self::RoofTiles => "Roof tiles",
            Self::Metal => "Metal",
            Self::Glass => "Glass",
            Self::Grass => "Grass",
            Self::Gravel => "Gravel",
            Self::Carpet => "Carpet",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        let mut all = Self::ALL.into_iter();
        all.find(|s| s.name().eq_ignore_ascii_case(name.trim()))
    }
}

/// What something is made of, from the exterior or the top: how far through
/// it each layer ends, as a share, and how that looks if a material says.
pub type Layers = std::sync::Arc<[(f64, Option<Coat>)]>;

/// How the two sides of something with layers look: the exterior or top, and
/// the interior or bottom. `None` where nothing says.
pub(crate) fn coats(layers: &Layers) -> [Option<Coat>; 2] {
    [layers.first(), layers.last()].map(|layer| layer.and_then(|(_, coat)| *coat))
}

/// Each layer by itself as built, if that says more than the whole does.
pub(crate) fn each_layer<T>(
    layers: &Layers,
    slice: impl Fn([f64; 2]) -> T,
) -> Vec<(T, Option<Coat>)> {
    if let [] | [(_, None)] = layers[..] {
        return vec![];
    }
    let from = std::iter::once(0.0).chain(layers.iter().map(|(to, _)| *to));
    let each = from.zip(layers.iter());
    each.map(|(from, (to, coat))| (slice([from, *to]), *coat))
        .collect()
}

/// How one face of something looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Coat {
    pub color: Color,
    pub texture: Texture,
    /// What drawings fill it with where it is cut.
    #[serde(default)]
    pub hatch: Hatch,
    /// What drawings fill it with where they look at it, and do not cut it.
    #[serde(default, skip_serializing_if = "is_plain")]
    pub face: Hatch,
}

impl Coat {
    /// Gives it another surface, and the patterns that usually go with that
    /// unless it had some others already.
    pub fn set_texture(&mut self, texture: Texture) {
        if self.hatch == Hatch::usual(self.texture) {
            self.hatch = Hatch::usual(texture);
        }
        if self.face == Hatch::usual_face(self.texture, &[]) {
            self.face = Hatch::usual_face(texture, &[]);
        }
        self.texture = texture;
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "Stored")]
pub struct Material {
    pub name: String,
    #[serde(flatten)]
    pub coat: Coat,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub manufacturer: String,
    /// The key of the keynote that says what it is.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub keynote: String,
}

fn is_plain(hatch: &Hatch) -> bool {
    *hatch == Hatch::None
}

/// Materials were once only names.
#[derive(Deserialize)]
#[serde(untagged)]
enum Stored {
    Name(String),
    Whole {
        name: String,
        color: Color,
        texture: Texture,
        /// Older files do not say.
        hatch: Option<Hatch>,
        #[serde(default)]
        face: Hatch,
        #[serde(default)]
        description: String,
        #[serde(default)]
        manufacturer: String,
        #[serde(default)]
        keynote: String,
    },
}

impl From<Stored> for Material {
    fn from(stored: Stored) -> Self {
        match stored {
            Stored::Name(name) => Self::named(name),
            Stored::Whole {
                name,
                color,
                texture,
                hatch,
                face,
                description,
                manufacturer,
                keynote,
            } => Self {
                coat: Coat {
                    face,
                    color,
                    texture,
                    hatch: hatch.unwrap_or_else(|| Self::named(&*name).coat.hatch),
                },
                name,
                description,
                manufacturer,
                keynote,
            },
        }
    }
}

/// Words, and what something looks like that has one of them in its name.
type Hint = (&'static [&'static str], Texture, (u8, u8, u8));

/// Words that say what something is made of, the more telling first.
const LOOKS: [Hint; 24] = [
    (
        &["roof tile", "roof tiles", "pantile", "pantiles"],
        Texture::RoofTiles,
        (164, 88, 64),
    ),
    (&["slate", "slates"], Texture::RoofTiles, (88, 96, 108)),
    (
        &["plasterboard", "plaster", "gypsum", "render", "stucco"],
        Texture::Plaster,
        (236, 232, 224),
    ),
    (
        &["blockwork", "block", "blocks"],
        Texture::Block,
        (176, 176, 172),
    ),
    (
        &["brickwork", "brick", "bricks"],
        Texture::Brick,
        (166, 88, 68),
    ),
    (
        &["concrete", "screed", "cement"],
        Texture::Concrete,
        (178, 176, 170),
    ),
    (
        &["stone", "limestone", "sandstone", "granite", "marble"],
        Texture::Stone,
        (206, 194, 170),
    ),
    (
        &["cladding", "boards", "boarding", "decking", "floorboards"],
        Texture::Boards,
        (178, 132, 88),
    ),
    (&["oak"], Texture::Timber, (176, 137, 92)),
    (&["walnut"], Texture::Timber, (108, 76, 54)),
    (
        &["timber", "wood", "softwood", "hardwood", "pine", "studs"],
        Texture::Timber,
        (205, 170, 125),
    ),
    (&["plywood", "osb", "mdf"], Texture::Timber, (212, 184, 142)),
    (&["glass", "glazing"], Texture::Glass, (160, 204, 228)),
    (&["copper"], Texture::Metal, (184, 115, 80)),
    (&["brass"], Texture::Metal, (191, 160, 84)),
    (&["zinc", "lead"], Texture::Metal, (132, 138, 146)),
    (
        &["steel", "metal", "aluminium", "aluminum"],
        Texture::Metal,
        (158, 163, 170),
    ),
    (
        &["tile", "tiles", "ceramic", "porcelain"],
        Texture::Tiles,
        (226, 224, 218),
    ),
    (&["carpet"], Texture::Carpet, (112, 118, 130)),
    (&["grass", "turf", "lawn"], Texture::Grass, (106, 142, 74)),
    (
        &["gravel", "hardcore", "ballast"],
        Texture::Gravel,
        (168, 160, 146),
    ),
    (&["asphalt", "bitumen"], Texture::Gravel, (78, 80, 84)),
    (&["insulation", "wool"], Texture::Plain, (232, 206, 120)),
    (&["membrane", "barrier"], Texture::Plain, (84, 92, 110)),
];

impl Material {
    /// One that looks as its name suggests, or grey if that says nothing.
    pub fn named(name: impl Into<String>) -> Self {
        let name = name.into();
        let words = name.to_lowercase();
        let words: Vec<_> = words
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect();
        let says = |phrase: &&str| {
            let phrase: Vec<_> = phrase.split(' ').collect();
            words.windows(phrase.len()).any(|w| w == phrase)
        };
        let look = LOOKS.iter().find(|(all, ..)| all.iter().any(says));
        let (texture, (r, g, b)) =
            look.map_or((Texture::Plain, (200, 200, 198)), |(_, s, c)| (*s, *c));
        let color = Color { r, g, b };
        let hatch = match words.iter().any(|w| ["insulation", "wool"].contains(w)) {
            true => Hatch::Diamonds,
            false => Hatch::usual(texture),
        };
        Self {
            coat: Coat {
                color,
                texture,
                hatch,
                face: Hatch::usual_face(texture, &words),
            },
            name,
            description: String::new(),
            manufacturer: String::new(),
            keynote: String::new(),
        }
    }
}

/// Materials that most buildings need.
pub const USUAL: [&str; 16] = [
    "Facing Brick",
    "Concrete Block",
    "Concrete",
    "Limestone",
    "White Render",
    "Plaster",
    "Timber Cladding",
    "Oak",
    "Floorboards",
    "Ceramic Tile",
    "Clay Roof Tile",
    "Slate",
    "Steel",
    "Insulation",
    "Carpet",
    "Ceiling Tile",
];

impl Document {
    pub fn material(&self, id: ElementId) -> Result<&Material> {
        match self.record(id)? {
            Record::Material(material) => Ok(material),
            _ => Err(crate::document::wrong_kind(id, "material")),
        }
    }

    /// The types that are made of a material, or have a layer of it, and how many there are of each.
    pub fn uses_of_material(&self, id: ElementId) -> Vec<(ElementId, usize)> {
        let types = self.others().filter_map(|(kind, record)| {
            if !matches!(record, Record::Type(_)) {
                return None;
            }
            let in_layers = self.structure(kind).is_ok_and(|s| {
                let mut layers = [s.exterior(), s.core(), s.interior()].into_iter().flatten();
                layers.any(|l| l.material == Some(id))
            });
            (in_layers || self.has_finish(kind, id)).then_some(kind)
        });
        types.map(|k| (k, self.instances_of(k).len())).collect()
    }

    /// What each of those that [`Self::made_of`] gives is of.
    pub(crate) fn materials_in(&self, type_id: ElementId) -> Vec<Option<ElementId>> {
        let Ok(structure) = self.structure(type_id) else {
            return vec![];
        };
        let all = [structure.exterior(), structure.core(), structure.interior()];
        let layers = all.into_iter().flatten().filter(|l| l.thickness > 0.0);
        layers.map(|l| l.material).collect()
    }

    /// The layers of a type that have a thickness.
    pub(crate) fn made_of(&self, type_id: ElementId) -> Layers {
        let Ok(structure) = self.structure(type_id) else {
            return Layers::default();
        };
        let width = structure.width();
        let all = [structure.exterior(), structure.core(), structure.interior()];
        let layers = all.into_iter().flatten().filter(|l| l.thickness > 0.0);
        let mut depth = 0.0;
        let layers = layers.map(|l| {
            depth += l.thickness;
            let coat = l.material.and_then(|m| Some(self.material(m).ok()?.coat));
            (depth / width, coat)
        });
        layers.collect()
    }
}

impl Transaction<'_> {
    /// Changes how a material looks and what is said about it, and its name.
    pub fn set_material(&mut self, id: ElementId, material: Material) -> Result<()> {
        if self.material(id)?.name != material.name {
            self.rename(id, &material.name)?;
        }
        self.check_hatch(material.coat.hatch)?;
        self.check_hatch(material.coat.face)?;
        let name = self.material(id)?.name.clone();
        self.write(id, Some(Record::Material(Material { name, ..material })));
        Ok(())
    }

    /// Adds the materials that most buildings need, if they are not there.
    pub fn add_usual_materials(&mut self) -> Result<Vec<ElementId>> {
        let mut made = vec![];
        for name in USUAL {
            match self.add_material(name) {
                Ok(id) => made.push(id),
                Err(Error::DuplicateName(_)) => {}
                Err(problem) => return Err(problem),
            }
        }
        Ok(made)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_say_what_materials_look_like() {
        let look = |name: &str| Material::named(name).coat.texture;
        assert_eq!(look("Brick, Common"), Texture::Brick);
        assert_eq!(look("Plasterboard 12.5mm"), Texture::Plaster);
        assert_eq!(look("Clay Roof Tile"), Texture::RoofTiles);
        assert_eq!(look("Ceramic Tile"), Texture::Tiles);
        assert_eq!(look("Concrete Block"), Texture::Block);
        // Not "lead", nor "oak".
        assert_eq!(look("Leaden Soakaway"), Texture::Plain);
        for name in USUAL {
            let is_plain = look(name) == Texture::Plain;
            assert_eq!(is_plain, name == "Insulation", "{name}");
        }
    }
}
