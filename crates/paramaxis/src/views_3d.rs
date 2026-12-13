//! Which 3D views are open. The one being worked in is the app's own `view`,
//! and the others wait beside it, kept up to date as long as they can be seen.

use std::collections::BTreeSet;

use glam::Vec3;
use paramaxis_core::{ElementId, Orientation, Side};
use paramaxis_view::Camera;

use crate::app::App;
use crate::dock::Panel;
use crate::viewport::View;
use crate::walk::{Walking, camera_at};

/// A 3D view that is open, but not the one being worked in.
pub struct Waiting {
    pub view: View,
    auto_fit: bool,
    pub walking: Walking,
    /// It could not be seen when something changed, so it has yet to.
    stale: bool,
}

/// The tab of a 3D view: the usual one, or one with a name.
pub fn panel_of(view: Option<ElementId>) -> Panel {
    view.map_or(Panel::View, Panel::Saved)
}

/// The 3D view that a tab shows, if it shows one.
pub fn view_of(panel: Panel) -> Option<Option<ElementId>> {
    match panel {
        Panel::View => Some(None),
        Panel::Saved(id) => Some(Some(id)),
        _ => None,
    }
}

/// Far enough off for everything in a view to be in sight, from where it
/// looks if that is locked.
pub fn fitted(view: &View) -> Camera {
    let scene = &view.scene;
    // The sun's path goes round it all.
    let path = view.sky.iter();
    let path = path.map(|p| scene.centre().distance(Vec3::from_array(*p)));
    let fitted = Camera::fit(scene.centre(), path.fold(scene.radius(), f32::max));
    match view.locked {
        true => {
            let (target, distance, _) = fitted.parts();
            Camera::from_parts(target, distance, view.camera.parts().2)
        }
        false => fitted,
    }
}

impl App {
    /// The tab of the 3D view being worked in.
    pub fn panel_3d(&self) -> Panel {
        panel_of(self.saved_view)
    }

    /// Any 3D view that is open, with how far it has walked.
    pub fn open_3d(&self, id: Option<ElementId>) -> Option<(&View, &Walking)> {
        if id == self.saved_view {
            return Some((&self.view, &self.walking));
        }
        self.waiting.get(&id).map(|w| (&w.view, &w.walking))
    }

    /// Where a 3D view looks from now.
    pub fn orientation_of(&self, id: Option<ElementId>, view: &View) -> Orientation {
        let (target, distance, [yaw, pitch]) = view.camera.parts();
        // As exact as it was saved, if it was.
        let now = view.camera.angle();
        let saved = self.doc.upright(id.map(Side::Model)).saved;
        let known = saved.map(|s| s.angle).into_iter();
        let mut known = known.chain([Orientation::USUAL]);
        let angle = known.find(|angle| (*angle as f32 - now).abs() < 1e-5);
        Orientation {
            target: view.scene.place(target),
            distance: f64::from(distance) * 1000.0,
            yaw: f64::from(yaw),
            pitch: f64::from(pitch),
            angle: angle.unwrap_or(f64::from(now)),
        }
    }

    /// Has a 3D view show what there is now, the way that it shows things.
    fn dress(&self, id: Option<ElementId>, view: &mut View) {
        let upright = self.doc.upright(id.map(Side::Model));
        view.style = upright.visual_style();
        view.detail = upright.detail_level();
        let pens = self.doc.perspective_pens();
        if *view.pens != pens {
            view.pens = pens.into();
        }
        let (target, distance, turned) = view.camera.parts();
        let (origin, target) = (view.scene.place(Vec3::ZERO), view.scene.place(target));
        let scene = match self.without(panel_of(id)) {
            Some((_, scene)) => scene,
            None => self.scene.clone(),
        };
        view.show(scene, upright.cut_to());
        view.crop = upright.cropped_to();
        if view.section_box.is_some() {
            view.square = self.squarely();
        }
        if view.scene.place(Vec3::ZERO) != origin {
            // Places are measured from somewhere else now.
            let [x, y, z] = target;
            let target = view.scene.locate(paramaxis_core::Point2::new(x, y), z);
            let angle = view.camera.angle();
            view.camera = Camera::from_parts(target, distance, turned).seeing(angle);
        }
        self.light(&upright, view);
        view.locked = upright.locked;
        view.on_foot = upright.walk.is_some();
    }

    fn dress_active(&mut self) {
        let mut view = self.view.clone();
        self.dress(self.saved_view, &mut view);
        self.view = view;
    }

    /// Brings one that waits up to date.
    fn wake(&mut self, id: Option<ElementId>) {
        if let Some(mut waiting) = self.waiting.remove(&id) {
            self.dress(id, &mut waiting.view);
            if waiting.auto_fit {
                waiting.view.camera = fitted(&waiting.view);
            }
            waiting.stale = false;
            self.waiting.insert(id, waiting);
        }
    }

    /// Has every 3D view show what there is now, but for those out of sight.
    pub fn refresh_3d(&mut self) {
        self.check_3d();
        self.dress_active();
        let ids: Vec<_> = self.waiting.keys().copied().collect();
        for id in ids {
            match self.dock.is_visible(panel_of(id)) {
                true => self.wake(id),
                false => {
                    if let Some(waiting) = self.waiting.get_mut(&id) {
                        waiting.stale = true;
                    }
                }
            }
        }
    }

    /// Whether any 3D view still frames the whole model by itself.
    pub fn fits_itself(&self) -> bool {
        self.auto_fit || self.waiting.values().any(|w| w.auto_fit)
    }

    /// Frames the model again in those that do.
    pub fn fit_again(&mut self) {
        if self.auto_fit {
            self.view.camera = fitted(&self.view);
        }
        for waiting in self.waiting.values_mut().filter(|w| w.auto_fit) {
            waiting.view.camera = fitted(&waiting.view);
        }
    }

    /// Shows in all of them what is selected.
    pub fn share_selection(&mut self) {
        for waiting in self.waiting.values_mut() {
            waiting.view.selected = self.view.selected.clone();
        }
    }

    /// Goes to work in another 3D view. The one before waits as it is.
    pub fn turn_to(&mut self, id: Option<ElementId>) {
        if id == self.saved_view {
            return;
        }
        self.walking.pause();
        let found = self.waiting.remove(&id);
        let is_new = found.is_none();
        let mut other = found.unwrap_or_else(|| Waiting {
            view: View {
                key: id.map_or(0, |id| 1 << 41 | id.number()),
                ..self.view.clone()
            },
            auto_fit: false,
            walking: Walking::default(),
            stale: true,
        });
        other.view.selected = self.view.selected.clone();
        std::mem::swap(&mut self.view, &mut other.view);
        std::mem::swap(&mut self.auto_fit, &mut other.auto_fit);
        std::mem::swap(&mut self.walking, &mut other.walking);
        // Pictures go on being saved, whichever is worked in.
        self.walking.take_saving(&mut other.walking);
        let was_stale = std::mem::replace(&mut other.stale, false);
        let before = std::mem::replace(&mut self.saved_view, id);
        self.waiting.insert(before, other);
        if was_stale {
            self.dress_active();
            if self.auto_fit {
                self.fit_view();
            }
        }
        if is_new {
            let before = self.looked_from.get(&id).copied();
            let before = before.filter(|_| self.open_walk().is_none());
            match before {
                Some(from) => self.view.camera = camera_at(&self.view.scene, &from),
                None if self.doc.upright(self.shown_3d()).saved.is_some() => self.restore_view(),
                None => self.fit_view(),
            }
            self.start_walk();
        }
    }

    /// Opens a 3D view, where it was last looked at from. `None` for the
    /// usual one.
    pub fn show_3d(&mut self, id: Option<ElementId>) {
        self.turn_to(id);
        self.last_view = Some(panel_of(id));
        self.dock.open(panel_of(id));
    }

    /// Follows tabs that were opened, closed or brought to the front.
    pub fn sync_3d(&mut self) {
        let closed = self.waiting.keys().copied();
        let closed: Vec<_> = closed
            .filter(|id| !self.dock.is_open(panel_of(*id)))
            .collect();
        for id in closed {
            if let Some(waiting) = self.waiting.remove(&id)
                && !waiting.auto_fit
            {
                let from = self.orientation_of(id, &waiting.view);
                self.looked_from.insert(id, from);
            }
        }
        let seen = self.dock.visible().into_iter().filter_map(view_of);
        let seen: BTreeSet<_> = seen.collect();
        // One that is in sight is worked in, rather than one that is not.
        if !seen.contains(&self.saved_view)
            && let Some(id) = seen.first()
        {
            self.turn_to(*id);
        }
        let active = self.saved_view;
        for id in seen.into_iter().filter(|id| *id != active) {
            match self.waiting.get(&id) {
                Some(waiting) if waiting.stale => self.wake(id),
                Some(_) => {}
                None => {
                    // Opened as if to work in, and left again.
                    self.turn_to(id);
                    self.turn_to(active);
                }
            }
        }
    }

    /// Lets go of 3D views that are not in the project any more.
    fn check_3d(&mut self) {
        let doc = &self.doc;
        self.waiting
            .retain(|id, _| id.is_none_or(|id| doc.is_named_view(id)));
        let Some(id) = self.saved_view.filter(|id| !self.doc.is_named_view(*id)) else {
            return;
        };
        let from = self.orientation_of(Some(id), &self.view);
        self.looked_from.remove(&Some(id));
        let usual = self.waiting.contains_key(&None);
        self.turn_to(None);
        self.waiting.remove(&Some(id));
        // Left as it looks, unless it is open already or meant to stay put.
        if !usual && !self.view.locked && !self.looked_from.contains_key(&None) {
            self.auto_fit = false;
            self.view.camera = camera_at(&self.view.scene, &from);
        }
    }

    /// Makes a 3D view of its own from how one looks now, and lets it be named.
    /// `None` for the one being worked in.
    pub fn add_3d(&mut self, of: Option<ElementId>) {
        let like = of.or(self.saved_view);
        let mut upright = self.doc.upright(like.map(Side::Model));
        if let Some((view, _)) = self.open_3d(like) {
            upright.saved = Some(self.orientation_of(like, view));
        }
        upright.locked = false;
        // One that stays where a walkthrough has got to.
        upright.walk = upright.walk.filter(|_| of.is_some());
        let name = self.doc.fresh_view_name("View");
        let mut made = None;
        self.notice = None;
        self.change("New 3D View", |t| {
            made = Some(t.create_named_view(&name, upright)?);
            Ok(())
        });
        if let Some(id) = made {
            self.show_3d(Some(id));
            self.browser.folded.remove("Views");
            self.browser.folded.remove("3D Views");
            self.browser.renaming = Some((id, name));
        }
    }
}
