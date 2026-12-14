//! Shadows on plans, which are drawn over them from what each shows.

use std::collections::BTreeSet;
use std::sync::Arc;

use glam::{Vec2, Vec3};
use iced::widget::shader;
use iced::{Rectangle, mouse};
use paramaxis_core::{
    BuildingModel, Document, ElementId, Point2, SectionBox, SunSettings, Upright,
};
use paramaxis_view::{FlatView, Projection, Scene, Shot, Sunlight};

use crate::plan::Plan;
use crate::viewport;

/// What casts shadows on a plan, and takes them: all that it shows, as far up
/// as it is cut.
#[derive(Debug, Clone)]
pub struct Cast {
    scene: Arc<Scene>,
    sun: Sunlight,
    /// Nothing is seen outside this outline.
    within: Arc<[Vec2]>,
}

/// Ground this far above or below a plan, in millimetres, still has shadows on it.
const GROUND: f64 = 1500.0;
/// Further than anything is, in millimetres.
const FAR: f64 = 1.0e9;

impl Cast {
    /// `None` if it has no shadows. `whole` is a scene of the same model, if
    /// there is one already.
    pub fn new(
        doc: &Document,
        sun: &SunSettings,
        model: &BuildingModel,
        whole: Option<&Scene>,
        plan: &Plan,
    ) -> Option<Self> {
        let settings = doc.view_settings(plan.id()).ok()?;
        if !settings.shadows || plan.kind.is_ceiling() {
            return None;
        }
        if doc.position_of(sun).altitude <= 0.0 {
            return None;
        }
        let level = doc.elevation(plan.level()).ok()?;
        let shown = plan.ids();
        // What is shown as parts is still needed to make those.
        let hosts = shown.iter().filter_map(|id| doc.host_of_part(*id).ok());
        let kept: BTreeSet<_> = hosts.chain(shown.iter().copied()).collect();
        let walls = model.walls().iter();
        let walls = walls.flat_map(|(id, w)| w.openings().iter().map(|o| o.id).chain([*id]));
        let built = walls.chain(model.slabs().keys().copied());
        let built = built.chain(model.components().keys().copied());
        let others: BTreeSet<ElementId> = built.filter(|id| !kept.contains(id)).collect();
        let (model, gone) = model.hiding(doc, &settings.hidden, &others);
        let scene = match whole {
            Some(whole) => whole.updated(&model, &gone),
            None => Scene::new(&model),
        };
        let scene = scene.cut_plainly(&SectionBox {
            low: [-FAR; 3],
            high: [FAR, FAR, plan.cut_at(doc)],
            turn: 0.0,
            off: false,
        });
        if scene.is_empty() {
            return None;
        }
        let lit = Upright {
            shadows: true,
            ..Upright::default()
        };
        let sun = crate::sun::light_of(doc, sun, &lit, Some(&scene))?;
        let near = |z: f64| (z - level).abs() <= GROUND;
        let sun = Sunlight {
            ground: sun.ground.filter(|_| doc.shadow_ground().is_some_and(near)),
            ..sun
        };
        if sun.direction.z <= 0.0 {
            return None;
        }
        let corners = plan.crop;
        let corners = corners.unwrap_or([Point2::new(-FAR, -FAR), Point2::new(FAR, FAR)]);
        let round = plan.shape.clone();
        let round = round.unwrap_or_else(|| crate::plan::corners(corners).into());
        let within = round.iter().map(|p| scene.locate(*p, 0.0).truncate());
        let within = within.collect();
        Some(Self {
            scene: Arc::new(scene),
            sun,
            within,
        })
    }

    /// Has the sun shine from elsewhere, towards which this is.
    pub fn face(&mut self, sun: Vec3) {
        self.sun.direction = sun;
    }

    /// Straight down on a place, with so many millimetres from the middle to
    /// the top.
    fn view(&self, centre: Point2, half_height: f64) -> FlatView {
        let (middle, radius) = (self.scene.centre().z, self.scene.radius());
        let top = middle + radius + 1.0;
        let lowest = self.sun.ground.unwrap_or(top).min(middle - radius);
        FlatView {
            steps: paramaxis_view::NO_STEPS,
            centre: Vec3 {
                z: top,
                ..self.scene.locate(centre, 0.0)
            },
            forward: -Vec3::Z,
            half_height: (half_height / 1000.0) as f32,
            depth: top - lowest + 1.0,
        }
    }

    /// The same for paper, with the corners of what is in it.
    pub fn shot(&self, sight: paramaxis_core::Sight) -> (Shot, [Point2; 2]) {
        // As far as shadows mostly go.
        let reach = f64::from(self.scene.radius()) * 1000.0 * 1.6;
        let [x, y, _] = self.scene.place(self.scene.centre());
        let shot = Shot {
            scene: self.scene.clone(),
            view: Projection::Flat(self.view(Point2::new(x, y), reach)),
            style: paramaxis_core::VisualStyle::HiddenLine,
            sight,
            sun: Some(self.sun),
            only_shadows: Some(self.within.clone()),
            dark: false,
            lines: Default::default(),
            size: (0, 0),
        };
        let corner = |by: f64| Point2::new(x + by, y + by);
        (shot, [corner(-reach), corner(reach)])
    }
}

/// The GPU's part of a plan.
pub struct Over<'a> {
    pub plan: &'a Plan,
    pub cast: &'a Cast,
}

impl<Message> shader::Program<Message> for Over<'_> {
    type State = ();
    type Primitive = viewport::Primitive;

    fn draw(&self, _: &(), _: mouse::Cursor, bounds: Rectangle) -> viewport::Primitive {
        let seen = self.plan.transform(bounds.size());
        let half = f64::from(bounds.height) * seen.scale() / 2.0;
        viewport::Primitive {
            // Sections have the rest of the numbers from 16 on, by the same count.
            key: 16 + self.plan.id().number(),
            scene: self.cast.scene.clone(),
            projection: Projection::Flat(self.cast.view(seen.centre(), half)),
            selected: Arc::default(),
            style: paramaxis_core::VisualStyle::HiddenLine,
            sight: self.plan.detail.into(),
            sun: Some(self.cast.sun),
            sky: Arc::default(),
            pens: Arc::default(),
            dark: crate::plan::is_dark(),
            only_shadows: Some(self.cast.within.clone()),
        }
    }
}
