//! How far anything that a view fades goes towards the background.

use std::sync::atomic::{AtomicU8, Ordering};

/// Out of 100. It is the same for all that is drawn, so that 3D views, plans
/// and paper agree.
static FADE: AtomicU8 = AtomicU8::new(65);

pub fn set_fade(of_100: u8) {
    FADE.store(of_100.min(100), Ordering::Relaxed);
}

/// The share of the background, from 0 to 1.
pub fn fade() -> f32 {
    f32::from(FADE.load(Ordering::Relaxed)) / 100.0
}
