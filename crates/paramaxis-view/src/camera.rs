use std::f32::consts::FRAC_PI_2;

use glam::{Mat4, Vec2, Vec3};
use paramaxis_core::MOST_STEPS;

/// The usual field of view across the shorter side, so that a fitted model fits any shape of view.
const FOV: f32 = 45.0 * std::f32::consts::PI / 180.0;

/// A perspective camera orbiting a target. Scene units are metres, Z is up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    target: Vec3,
    distance: f32,
    yaw: f32,
    pitch: f32,
    /// Field of view across the shorter side, in radians.
    angle: f32,
}

/// What counts as close to a line, as part of half the height of a view.
const CLOSE: f32 = 0.015;

#[derive(Debug, Clone, Copy)]
pub struct Ray {
    pub origin: Vec3,
    pub direction: Vec3,
    /// How far it goes.
    pub reach: f32,
    /// How close it must pass to a line to pick it, and how much more for
    /// every metre along.
    pub slack: (f32, f32),
}

/// How a scene is seen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Projection {
    Perspective(Camera),
    Flat(FlatView),
}

impl Projection {
    /// For each part of the view that starts further on, from which pixel to
    /// which across it goes, and the greatest depth to show there.
    pub(crate) fn steps(&self, size: Vec2) -> [[f32; 4]; MOST_STEPS] {
        let Self::Flat(view) = self else {
            return [[0.0; 4]; MOST_STEPS];
        };
        let half = view.half_height * size.x / size.y;
        let pixel = |across: f32| (across / half * 0.5 + 0.5) * size.x;
        view.steps.map(|[from, to, start]| match to > from {
            true => [
                pixel(from),
                pixel(to),
                1.0 - start / (view.depth * 1.001),
                1.0,
            ],
            false => [0.0; 4],
        })
    }

    pub fn matrix(&self, aspect: f32) -> Mat4 {
        match self {
            Self::Perspective(camera) => camera.view_projection(aspect),
            Self::Flat(view) => view.view_projection(aspect),
        }
    }

    pub fn eye(&self) -> Vec3 {
        match self {
            Self::Perspective(camera) => camera.eye(),
            // Far off, so that it looks the same way at everything.
            Self::Flat(view) => view.centre - view.forward * 1.0e6,
        }
    }
}

/// A level view without perspective, as in an elevation or section.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlatView {
    /// The middle of the view, on the plane where it starts. Anything nearer is cut away.
    pub centre: Vec3,
    /// Direction it looks in, of unit length. Up is north if that is straight
    /// up or down.
    pub forward: Vec3,
    /// Half the height of the view, in metres.
    pub half_height: f32,
    /// How far it sees.
    pub depth: f32,
    /// Parts that start further on than the rest, for sections that jog: from
    /// where to where across, measured from the middle, and how much further.
    /// Those of no width are not there.
    pub steps: [[f32; 3]; MOST_STEPS],
}

/// For a view that starts at the same place all the way across.
pub const NO_STEPS: [[f32; 3]; MOST_STEPS] = [[0.0; 3]; MOST_STEPS];

impl FlatView {
    fn up(&self) -> Vec3 {
        match self.forward.z.abs() > 0.999 {
            true => Vec3::Y,
            false => Vec3::Z,
        }
    }

    fn right(&self) -> Vec3 {
        self.forward.cross(self.up())
    }

    fn view_projection(&self, aspect: f32) -> Mat4 {
        let (h, w) = (self.half_height, self.half_height * aspect);
        // Far and near are swapped to match the reversed depth of the camera.
        // The margin keeps depths above zero, which is where nothing is.
        Mat4::orthographic_rh(-w, w, -h, h, self.depth * 1.001, 0.0)
            * Mat4::look_to_rh(self.centre, self.forward, self.up())
    }

    /// The ray into the view at a point given in normalised device coordinates.
    pub fn ray(&self, at: Vec2, aspect: f32) -> Ray {
        let off = at.x * self.half_height * aspect;
        let mut steps = self.steps.iter();
        let step = steps.find(|[from, to, _]| off >= *from && off < *to);
        let start = step.map_or(0.0, |s| s[2]);
        let across = self.right() * off + self.forward * start;
        Ray {
            origin: self.centre + across + Vec3::Z * (at.y * self.half_height),
            direction: self.forward,
            reach: self.depth - start,
            slack: (self.half_height * CLOSE, 0.0),
        }
    }
}

impl Camera {
    /// Looks at a sphere from the south-west, slightly above.
    pub fn fit(centre: Vec3, radius: f32) -> Self {
        Self {
            target: centre,
            distance: radius.max(1.0) / (FOV / 2.0).sin(),
            yaw: -2.2,
            pitch: 0.5,
            angle: FOV,
        }
    }

    /// Where it looks, how far from there it is, and which way round and up it
    /// is from there, in radians.
    pub fn parts(&self) -> (Vec3, f32, [f32; 2]) {
        (self.target, self.distance, [self.yaw, self.pitch])
    }

    pub fn from_parts(target: Vec3, distance: f32, [yaw, pitch]: [f32; 2]) -> Self {
        let limit = FRAC_PI_2 - 0.01;
        Self {
            target,
            distance: distance.clamp(0.5, 100_000.0),
            yaw,
            pitch: pitch.clamp(-limit, limit),
            angle: FOV,
        }
    }

    /// How much it takes in across the shorter side of a view, in radians.
    pub fn angle(&self) -> f32 {
        self.angle
    }

    /// The same one, taking in more or less.
    pub fn seeing(self, angle: f32) -> Self {
        Self {
            angle: angle.clamp(0.1, 2.5),
            ..self
        }
    }

    /// Half the view's height at unit distance.
    fn half_height(&self, aspect: f32) -> f32 {
        (self.angle / 2.0).tan() / aspect.min(1.0)
    }

    /// How far from the middle it takes in, across and up, for each unit ahead.
    pub fn spread(&self, aspect: f32) -> Vec2 {
        let half = self.half_height(aspect);
        Vec2::new(half * aspect, half)
    }

    /// How far off the way it looks something is seen, across and up, for each
    /// unit ahead. `None` if it is not ahead.
    pub fn bearing(&self, p: Vec3) -> Option<Vec2> {
        let (right, up) = self.right_and_up();
        let from = p - self.eye();
        let ahead = -from.dot(self.back());
        (ahead > 0.01).then(|| Vec2::new(from.dot(right), from.dot(up)) / ahead)
    }

    /// Unit vector from the target to the eye.
    fn back(&self) -> Vec3 {
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        let (sin_pitch, cos_pitch) = self.pitch.sin_cos();
        Vec3::new(cos_pitch * cos_yaw, cos_pitch * sin_yaw, sin_pitch)
    }

    pub fn eye(&self) -> Vec3 {
        self.target + self.back() * self.distance
    }

    fn right_and_up(&self) -> (Vec3, Vec3) {
        let right = Vec3::Z.cross(self.back()).normalize();
        (right, self.back().cross(right))
    }

    /// Turns by a pointer movement in logical pixels.
    pub fn orbit(&mut self, delta: Vec2) {
        let limit = FRAC_PI_2 - 0.01;
        self.yaw = (self.yaw - delta.x * 0.008) % std::f32::consts::TAU;
        self.pitch = (self.pitch + delta.y * 0.008).clamp(-limit, limit);
    }

    /// Looks another way from the same place, by a pointer movement.
    pub fn look(&mut self, delta: Vec2) {
        let eye = self.eye();
        // Dragging brings what is seen along, so it turns the other way.
        self.orbit(delta * -0.4);
        self.target = eye - self.back() * self.distance;
    }

    /// Goes some metres towards what is seen at `at`, in normalised device
    /// coordinates, still looking the same way.
    pub fn step(&mut self, metres: f32, at: Vec2, aspect: f32) {
        self.target += self.ray(at, aspect).direction * metres;
    }

    /// Slides so that the point at the target's depth follows the pointer.
    pub fn pan(&mut self, delta: Vec2, view: Vec2) {
        let view = view.max(Vec2::ONE);
        let scale = 2.0 * self.distance * self.half_height(view.x / view.y) / view.y;
        let (right, up) = self.right_and_up();
        self.target += (up * delta.y - right * delta.x) * scale;
    }

    /// Scales the distance by `factor`, holding the point under the pointer
    /// still. `at` is in normalised device coordinates.
    pub fn zoom(&mut self, factor: f32, at: Vec2, aspect: f32) {
        let distance = (self.distance * factor).clamp(0.5, 100_000.0);
        let factor = distance / self.distance;
        let half = self.distance * self.half_height(aspect);
        let (right, up) = self.right_and_up();
        let anchor = right * (at.x * half * aspect) + up * (at.y * half);
        self.target += anchor * (1.0 - factor);
        self.distance = distance;
    }

    /// Reversed-depth projection, which keeps precision over large sites.
    pub fn view_projection(&self, aspect: f32) -> Mat4 {
        let near = (self.distance * 0.001).max(0.01);
        Mat4::perspective_infinite_reverse_rh(2.0 * self.half_height(aspect).atan(), aspect, near)
            * Mat4::look_at_rh(self.eye(), self.target, Vec3::Z)
    }

    /// Where something is seen, in normalised device coordinates, if it is
    /// ahead at all.
    pub fn see(&self, p: Vec3, aspect: f32) -> Option<Vec2> {
        let p = self.view_projection(aspect) * p.extend(1.0);
        (p.w > 1e-3).then(|| p.truncate().truncate() / p.w)
    }

    /// The ray through a point given in normalised device coordinates.
    pub fn ray(&self, at: Vec2, aspect: f32) -> Ray {
        let half = self.half_height(aspect);
        let (right, up) = self.right_and_up();
        let direction = right * (at.x * half * aspect) + up * (at.y * half) - self.back();
        Ray {
            origin: self.eye(),
            direction: direction.normalize(),
            reach: f32::INFINITY,
            slack: (0.0, half * CLOSE),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(camera: &Camera, point: Vec3) -> Vec2 {
        let p = camera.view_projection(1.5).project_point3(point);
        Vec2::new(p.x, p.y)
    }

    #[test]
    fn rays_agree_with_the_projection() {
        let mut camera = Camera::fit(Vec3::new(3.0, -2.0, 1.0), 20.0);
        camera.orbit(Vec2::new(130.0, -40.0));
        camera.pan(Vec2::new(50.0, 20.0), Vec2::new(900.0, 600.0));
        for at in [Vec2::ZERO, Vec2::new(0.7, -0.4), Vec2::new(-0.9, 0.9)] {
            let ray = camera.ray(at, 1.5);
            let seen = project(&camera, ray.origin + ray.direction * 30.0);
            assert!(seen.distance(at) < 1e-3, "{at} became {seen}");
        }
    }

    #[test]
    fn a_fitted_sphere_is_inside_any_shape_of_view() {
        let centre = Vec3::new(3.0, -2.0, 1.0);
        let camera = Camera::fit(centre, 20.0);
        let (right, up) = camera.right_and_up();
        for aspect in [0.4, 1.0, 2.5] {
            for side in [right, -right, up, -up] {
                let p = camera
                    .view_projection(aspect)
                    .project_point3(centre + side * 20.0);
                assert!(p.x.abs() <= 1.0 && p.y.abs() <= 1.0, "{aspect}: {p}");
            }
        }
    }

    #[test]
    fn looking_round_stays_in_one_place() {
        let mut camera = Camera::fit(Vec3::new(3.0, -2.0, 1.0), 20.0);
        let (eye, ahead) = (camera.eye(), -camera.back());
        camera.look(Vec2::new(90.0, 20.0));
        assert!(camera.eye().distance(eye) < 1e-3);
        assert!(ahead.distance(-camera.back()) > 0.1);
        let ahead = -camera.back();
        camera.step(2.0, Vec2::ZERO, 1.5);
        assert!(camera.eye().distance(eye + ahead * 2.0) < 1e-3);
        assert!(ahead.distance(-camera.back()) < 1e-6);
    }

    #[test]
    fn zooming_holds_the_point_under_the_pointer() {
        let mut camera = Camera::fit(Vec3::new(3.0, -2.0, 1.0), 20.0);
        let at = Vec2::new(0.6, -0.5);
        let ray = camera.ray(at, 1.5);
        // Where the ray meets the plane through the target that faces the eye.
        let depth = camera.distance / ray.direction.dot(-camera.back());
        let point = ray.origin + ray.direction * depth;
        camera.zoom(0.5, at, 1.5);
        assert!(project(&camera, point).distance(at) < 1e-3);
    }
}
