use std::f32::consts::FRAC_PI_2;

use glam::{Mat4, Vec2, Vec3};

const FOV: f32 = 45.0 * std::f32::consts::PI / 180.0;

/// A perspective camera orbiting a target. Scene units are metres, Z is up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    target: Vec3,
    distance: f32,
    yaw: f32,
    pitch: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct Ray {
    pub origin: Vec3,
    pub direction: Vec3,
}

impl Camera {
    /// Looks at a sphere around the scene origin from the south-west, slightly above.
    pub fn fit(radius: f32) -> Self {
        Self {
            target: Vec3::ZERO,
            distance: radius.max(1.0) / (FOV / 2.0).sin(),
            yaw: -2.2,
            pitch: 0.5,
        }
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

    /// Slides so that the point at the target's depth follows the pointer.
    pub fn pan(&mut self, delta: Vec2, view_height: f32) {
        let scale = self.visible_height() / view_height.max(1.0);
        let (right, up) = self.right_and_up();
        self.target += (up * delta.y - right * delta.x) * scale;
    }

    /// Scales the distance by `factor`, holding the point under the pointer
    /// still. `at` is in normalised device coordinates.
    pub fn zoom(&mut self, factor: f32, at: Vec2, aspect: f32) {
        let distance = (self.distance * factor).clamp(0.5, 100_000.0);
        let factor = distance / self.distance;
        let half = self.visible_height() / 2.0;
        let (right, up) = self.right_and_up();
        let anchor = right * (at.x * half * aspect) + up * (at.y * half);
        self.target += anchor * (1.0 - factor);
        self.distance = distance;
    }

    /// Height of the view at the target's depth.
    fn visible_height(&self) -> f32 {
        2.0 * self.distance * (FOV / 2.0).tan()
    }

    /// Reversed-depth projection, which keeps precision over large sites.
    pub fn view_projection(&self, aspect: f32) -> Mat4 {
        let near = (self.distance * 0.001).max(0.01);
        Mat4::perspective_infinite_reverse_rh(FOV, aspect, near)
            * Mat4::look_at_rh(self.eye(), self.target, Vec3::Z)
    }

    /// The ray through a point given in normalised device coordinates.
    pub fn ray(&self, at: Vec2, aspect: f32) -> Ray {
        let half = (FOV / 2.0).tan();
        let (right, up) = self.right_and_up();
        let direction = right * (at.x * half * aspect) + up * (at.y * half) - self.back();
        Ray {
            origin: self.eye(),
            direction: direction.normalize(),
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
        let mut camera = Camera::fit(20.0);
        camera.orbit(Vec2::new(130.0, -40.0));
        camera.pan(Vec2::new(50.0, 20.0), 600.0);
        for at in [Vec2::ZERO, Vec2::new(0.7, -0.4), Vec2::new(-0.9, 0.9)] {
            let ray = camera.ray(at, 1.5);
            let seen = project(&camera, ray.origin + ray.direction * 30.0);
            assert!(seen.distance(at) < 1e-3, "{at} became {seen}");
        }
    }

    #[test]
    fn zooming_holds_the_point_under_the_pointer() {
        let mut camera = Camera::fit(20.0);
        let at = Vec2::new(0.6, -0.5);
        let ray = camera.ray(at, 1.5);
        // Where the ray meets the plane through the target that faces the eye.
        let depth = camera.distance / ray.direction.dot(-camera.back());
        let point = ray.origin + ray.direction * depth;
        camera.zoom(0.5, at, 1.5);
        assert!(project(&camera, point).distance(at) < 1e-3);
    }
}
