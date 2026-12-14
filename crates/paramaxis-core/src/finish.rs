//! What doors, windows, structure and the parts of families are made of, where
//! their types say.

use crate::{BuiltIn, Coat, DataType, Document, ElementId, Prism, Texture, Value};

/// How the frame, the leaf or sash, and the glass of a door or window look.
/// `None` is as usual.
pub type OpeningCoats = [Option<Coat>; 3];

/// Which parameter says so for each of those.
const OF_OPENINGS: [BuiltIn; 3] = [
    BuiltIn::FrameMaterial,
    BuiltIn::PanelMaterial,
    BuiltIn::GlassMaterial,
];

impl Coat {
    /// Gives something built this look.
    pub(crate) fn put_on(self, prism: &mut Prism) {
        prism.color = self.color;
        prism.texture = self.texture;
    }
}

impl Document {
    /// What a type says is the material of it, or of some of it.
    pub(crate) fn finish(&self, type_id: ElementId, of: BuiltIn) -> Option<Coat> {
        match self.type_record(type_id).ok()?.values.get(&of.into())? {
            Value::Material(Some(id)) => Some(self.material(*id).ok()?.coat),
            _ => None,
        }
    }

    pub(crate) fn opening_coats(&self, type_id: ElementId) -> OpeningCoats {
        OF_OPENINGS.map(|of| self.finish(type_id, of))
    }

    /// Whether a type has a material other than in its layers.
    pub(crate) fn has_finish(&self, type_id: ElementId, material: ElementId) -> bool {
        let Ok(kind) = self.type_record(type_id) else {
            return false;
        };
        let is_it = |id: Option<ElementId>| id == Some(material);
        let stair = kind.stair.is_some_and(|s| {
            let mut parts = s.parts;
            parts.materials().into_iter().any(|id| is_it(*id))
        });
        let mut values = kind.values.values();
        stair || values.any(|v| matches!(v, Value::Material(id) if is_it(*id)))
    }

    /// The parameters of a family that its parts can have the material of.
    pub fn material_parameters(&self, family: ElementId) -> Vec<(ElementId, String)> {
        let all = self.family_parameters(family).into_iter();
        let all = all.filter_map(|id| {
            let parameter = self.user_parameter(id).ok()?;
            let is_one = parameter.def.data_type == DataType::Material;
            is_one.then(|| (id, parameter.def.name.clone()))
        });
        all.collect()
    }
}

/// How something of a colour looks by itself.
pub(crate) fn texture_of(color: crate::Color) -> Texture {
    // Glass is all that is told from its colour.
    match color == crate::Color::GLASS {
        true => Texture::Glass,
        false => Texture::Plain,
    }
}
