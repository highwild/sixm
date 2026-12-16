//! Noclip, for staff: a server script turns it on, and the player (or the car
//! they drive) flies where the camera looks, passing through everything. W,
//! A, S and D move, Space and Ctrl go up and down, Shift goes faster. A
//! passenger flies nothing: the car is its driver's. It belongs to the
//! resource that turned it on, and goes off when that resource ends.

use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use larp_mod_api::{Args, Guid, Mod, Vector3, game, natives as n, vk};

use crate::world;

struct State {
    on: Option<String>,
    body: Option<Guid>,
    last: Option<Instant>,
}

static STATE: Mutex<State> = Mutex::new(State { on: None, body: None, last: None });

/// Metres a second, and the factor Shift multiplies it by.
const SPEED: f32 = 12.0;
const FAST: f32 = 6.0;

pub fn set(owner: &str, on: bool) {
    let mut s = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    s.on = on.then(|| owner.to_owned());
}

pub fn on() -> bool {
    STATE.lock().unwrap_or_else(PoisonError::into_inner).on.is_some()
}

/// The resource ended: noclip it turned on goes off.
pub fn release(owner: &str) {
    let mut s = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    if s.on.as_deref() == Some(owner) {
        s.on = None;
    }
}

fn hold(m: &Mod, g: Guid, on: bool) {
    m.call(n::FREEZE_ENTITY_POSITION, &Args::new().guid(g).bool(on));
    m.call(n::SET_ENTITY_COLLISION, &Args::new().guid(g).bool(!on).bool(false));
}

/// The way the camera faces and its right-hand side, from its rotation in
/// radians (x pitch, z heading; heading 0 faces north, `(-sin h, cos h)`).
fn axes(pitch: f32, heading: f32) -> (Vector3, Vector3) {
    let ahead = Vector3::new(-heading.sin() * pitch.cos(), heading.cos() * pitch.cos(), pitch.sin());
    (ahead, Vector3::new(heading.cos(), heading.sin(), 0.))
}

pub fn tick(m: &Mod) {
    let mut s = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    if s.on.is_none() && s.body.is_none() {
        s.last = None;
        return;
    }
    let want = s.on.as_ref().and(game::player_ped(m)).and_then(|ped| match world::vehicle_of(m, ped) {
        None => Some(ped),
        Some(car) => (world::seat_of(m, ped, car) == Some(-1)).then_some(car),
    });
    if s.body != want {
        if let Some(old) = s.body { hold(m, old, false); }
        if let Some(new) = want { hold(m, new, true); }
        s.body = want;
    }
    let now = Instant::now();
    let dt = s.last.map_or(0., |t| now.duration_since(t).as_secs_f32().min(0.1));
    s.last = Some(now);
    let Some(g) = s.body else { return };
    if crate::console::is_open() || crate::menu::is_open() || crate::nui::captures_game_input() { return; }
    let (Some(at), Some(rot)) = (
        game::coords(m, g),
        m.call(n::GET_FINAL_RENDERED_CAM_ROT, &Args::new().int(2)).map(|r| r.vector()),
    ) else { return };
    let key = |c: char| m.key_down(vk::key(c));
    let axis = |plus: bool, minus: bool| f32::from(u8::from(plus)) - f32::from(u8::from(minus));
    let (ahead, right) = axes(rot.x, rot.z);
    let up = axis(m.key_down(vk::SPACE), m.key_down(vk::CTRL));
    let fwd = axis(key('w'), key('s'));
    let side = axis(key('d'), key('a'));
    let step = SPEED * dt * if m.key_down(vk::SHIFT) { FAST } else { 1. };
    let to = Vector3::new(
        at.x + (ahead.x * fwd + right.x * side) * step,
        at.y + (ahead.y * fwd + right.y * side) * step,
        at.z + (ahead.z * fwd + up) * step,
    );
    let _ = world::set_coords_no_offset(m, g, to);
    let _ = world::set_heading(m, g, rot.z.to_degrees());
}

#[cfg(test)]
mod tests {
    use super::{axes, on, release, set};

    #[test]
    fn noclip_goes_off_with_the_resource_that_turned_it_on() {
        set("staff", true);
        release("other");
        assert!(on(), "another resource ending leaves it on");
        release("staff");
        assert!(!on());
        set("staff", true);
        set("staff", false);
        assert!(!on());
    }

    #[test]
    fn the_camera_axes_follow_the_game_heading() {
        let (ahead, right) = axes(0., 0.);
        assert!(ahead.x.abs() < 1e-6 && (ahead.y - 1.).abs() < 1e-6, "heading 0 faces north");
        assert!((right.x - 1.).abs() < 1e-6 && right.y.abs() < 1e-6, "with east on the right");
        let (ahead, _) = axes(std::f32::consts::FRAC_PI_2, 0.);
        assert!((ahead.z - 1.).abs() < 1e-6, "looking up flies up");
        let (ahead, _) = axes(0., std::f32::consts::FRAC_PI_2);
        assert!((ahead.x + 1.).abs() < 1e-6, "heading 90 faces west");
    }
}
