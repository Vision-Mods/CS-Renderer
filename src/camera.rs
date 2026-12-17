//! Where the player's eye is in front of the window while the view rotates. A port of OpenLoco's `DesktopCamera`
//! (MIT).
//!
//! At rest the eye sits square in front of the window, where the world's cards line up with the 2D frame, so the
//! host shows its 2D frame. A 90° rotation, which is a cut, swings the eye the way the camera orbits just before the
//! cut and back in from the other side just after it, so the cut reads as one continuous turn. Panning leans the eye
//! the way the view goes, as far as it is fast, and springs back; zooming never moves it, so the perspective stays
//! once the view stops (the "Lean with panning" option turns them off). Moving the eye is what shows the world's depth as
//! parallax. At rest the 3D view is exactly the 2D frame, so the frame a move starts on can be the game's own.

/// Metres from where the eye rests: x right, y up, z towards the player
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Eye {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/// The swing's width (metres, the window being 2 m across and the eye 2.5 m from it), in before the cut and back out
/// after it. The out lasts long enough that its start is as fast as the in's end, so the two read as one movement
/// (ease-in quad, then ease-out quint).
const SWING: f64 = 0.45;
const SWING_IN: f64 = 0.12;
const SWING_OUT: f64 = SWING_IN * 5.0 / 2.0;
/// The most a swing goes in its first frame (at 30 frames a second, ease-in quad), with some to spare
const SWING_STARTING: f64 = SWING * 0.1;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Swing {
    #[default]
    None,
    In,
    Out,
}

/// Panning: the most the eye leans across and up (metres), the speed (view widths a second) that leans it about
/// three quarters of the way, how stiffly it follows (radians a second, critically damped), and how long the view's
/// speed takes to settle (seconds), its steps being uneven
const MAX_LEAN_X: f64 = 0.3;
const MAX_LEAN_Y: f64 = 0.2;
const LEAN_SPEED: f64 = 0.8;
const LEAN_STIFFNESS: f64 = 9.0;
const SPEED_SETTLING: f64 = 0.1;
/// A move of more than this (view widths) between frames is a jump to elsewhere, not a pan
const JUMP: f64 = 0.5;
/// Longer between frames than this (seconds) is a pause: the next counts as one frame
const PAUSE: f64 = 0.1;
const FRAME: f64 = 1.0 / 60.0;
const SUBSTEP: f64 = 1.0 / 240.0;
/// Closer to rest than this (metres, metres a second, view widths a second) is at rest
const REST: f64 = 5e-4;
const REST_SPEED: f64 = 5e-3;
const REST_PAN: f64 = 0.01;

/// The main view as the game has it in a frame
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pose {
    pub rotation: u32,
    pub zoom: i32, // a pixel spans 2^zoom view units
    pub view_x: i32,
    pub view_y: i32,
    pub width: u32,
    pub height: u32,
}

/// A critically damped spring
#[derive(Debug, Default, Clone, Copy)]
struct Spring {
    at: f64,
    speed: f64,
}

impl Spring {
    fn pull(&mut self, target: f64, stiffness: f64, dt: f64) {
        let acceleration = stiffness * stiffness * (target - self.at) - 2.0 * stiffness * self.speed;
        self.speed += acceleration * dt;
        self.at += self.speed * dt;
    }

    // Comes to rest at 0 once close enough
    fn settle(&mut self, target: f64) {
        if target == 0.0 && self.at.abs() < REST && self.speed.abs() < REST_SPEED {
            *self = Self::default();
        }
    }

    fn still(&self) -> bool {
        self.at == 0.0 && self.speed == 0.0
    }
}

/// The eye's lean as the view pans and zooms
#[derive(Debug)]
struct Lean {
    follows: bool,
    affordable: bool, // the renderer draws the view leaned fast enough
    last: Option<Pose>,
    last_time: Option<f64>,
    pan: [f64; 2], // the view's speed, smoothed: view widths and heights a second
    x: Spring,
    y: Spring,
}

impl Default for Lean {
    fn default() -> Self {
        Self {
            follows: true,
            affordable: true,
            last: None,
            last_time: None,
            pan: [0.0; 2],
            x: Spring::default(),
            y: Spring::default(),
        }
    }
}

impl Lean {
    fn still(&self) -> bool {
        self.pan == [0.0; 2] && self.x.still() && self.y.still()
    }

    fn observe(&mut self, pose: Option<Pose>, now: f64) {
        let mut dt = self.last_time.map_or(0.0, |last| (now - last).max(0.0));
        if dt > PAUSE {
            dt = FRAME;
        }
        self.last_time = Some(now);
        let last = std::mem::replace(&mut self.last, pose);

        // How fast the view moved since the last frame, in its widths and heights a second
        let mut pan = [0.0; 2];
        if let (true, Some(last), Some(pose)) = (self.follows && self.affordable && crate::options::lean(), last, pose)
        {
            let same_size = pose.width == last.width && pose.height == last.height && pose.width > 0 && pose.height > 0;
            // Zooming is no pan, and does not move the eye: the perspective stays as it is
            if same_size && pose.zoom == last.zoom && pose.rotation == last.rotation && dt > 0.0 {
                // In view widths and heights
                let view_per_pixel = 2f64.powi(pose.zoom);
                let dx = f64::from(pose.view_x - last.view_x) / (f64::from(pose.width) * view_per_pixel);
                let dy = f64::from(pose.view_y - last.view_y) / (f64::from(pose.height) * view_per_pixel);
                if dx.abs() <= JUMP && dy.abs() <= JUMP {
                    let seconds = dt.max(SUBSTEP);
                    pan = [dx / seconds, dy / seconds];
                }
            }
        }

        let settling = if dt > 0.0 {
            1.0 - (-dt / SPEED_SETTLING).exp()
        } else {
            0.0
        };
        for (speed, raw) in self.pan.iter_mut().zip(pan) {
            *speed += (raw - *speed) * settling;
            if raw == 0.0 && speed.abs() < REST_PAN {
                *speed = 0.0;
            }
        }

        // The eye leans the way the view goes: right, and up the screen as the view goes up it
        let target_x = MAX_LEAN_X * (self.pan[0] / LEAN_SPEED).tanh();
        let target_y = -MAX_LEAN_Y * (self.pan[1] / LEAN_SPEED).tanh();
        let mut left = dt;
        while left > 0.0 {
            let step = left.min(SUBSTEP);
            self.x.pull(target_x, LEAN_STIFFNESS, step);
            self.y.pull(target_y, LEAN_STIFFNESS, step);
            left -= step;
        }
        self.x.settle(target_x);
        self.y.settle(target_y);
    }
}

#[derive(Debug, Default)]
pub struct Camera {
    lean: Lean,
    swing: Swing,
    swing_start: f64,
    swing_from: f64,
    swing_direction: i32, // +1 or -1, the way the eye goes
    pending_rotation: i32,
}

impl Camera {
    /// Where the eye is at a time in seconds
    pub fn eye(&self, now: f64) -> Eye {
        let t = now - self.swing_start;
        let x = match self.swing {
            Swing::In => {
                let u = (t / SWING_IN).clamp(0.0, 1.0);
                self.swing_from + (SWING * f64::from(self.swing_direction) - self.swing_from) * u * u
            }
            Swing::Out => {
                let u = (t / SWING_OUT).clamp(0.0, 1.0);
                -SWING * f64::from(self.swing_direction) * (1.0 - u).powf(5.0)
            }
            Swing::None => 0.0,
        };
        Eye {
            x: (x + self.lean.x.at) as f32,
            y: self.lean.y.at as f32,
            z: 0.0,
        }
    }

    /// The main view as it is this frame (None without one): pans and zooms lean the eye. Call once a frame.
    pub fn observe(&mut self, pose: Option<Pose>, now: f64) {
        self.lean.observe(pose, now);
    }

    /// Whether the view can be drawn leaned at a good frame rate: if not, panning no longer leans the eye (a lean
    /// under way springs back), so the game shows its own 2D frame as it pans
    pub fn afford_lean(&mut self, affordable: bool) {
        self.lean.affordable = affordable;
    }

    /// The furthest the eye can be across and up (metres) in this frame or the next: what the game paints past the
    /// view's edges is for it. Panning only leans it; swinging into a rotation (which can start next frame, a few
    /// centimetres in) takes it much further.
    pub fn reach(&self) -> (f64, f64) {
        let swing = match self.swing {
            Swing::None => SWING_STARTING,
            Swing::In | Swing::Out => SWING,
        };
        (swing + MAX_LEAN_X, MAX_LEAN_Y)
    }

    /// True while the eye is at rest, so the 2D frame shows
    pub fn at_rest(&self) -> bool {
        self.swing == Swing::None && self.lean.still()
    }

    /// A rotation the player asked for: the eye swings into it, and `rotation_due` says when to cut
    pub fn begin_rotation(&mut self, direction: i32, now: f64) {
        if direction == 0 {
            return;
        }
        if self.swing == Swing::In {
            // Another press before the cut: one cut for both
            self.pending_rotation += direction;
            return;
        }
        // The camera orbits towards the view's right turning clockwise (+1): the eye goes with it
        self.swing_from = f64::from(self.eye(now).x) - self.lean.x.at;
        self.swing = Swing::In;
        self.swing_start = now;
        self.swing_direction = direction.signum();
        self.pending_rotation = direction;
    }

    /// The rotation to make now (its total direction), or 0. Call once a frame.
    pub fn rotation_due(&mut self, now: f64) -> i32 {
        if self.swing == Swing::Out && now - self.swing_start >= SWING_OUT {
            self.swing = Swing::None;
        }
        if self.swing != Swing::In || now - self.swing_start < SWING_IN {
            return 0;
        }
        let rotation = std::mem::take(&mut self.pending_rotation);
        self.swing = if rotation != 0 { Swing::Out } else { Swing::None };
        self.swing_start = now;
        rotation
    }

    /// Makes any pending rotation at once, ending the swing
    pub fn flush_rotation(&mut self) -> i32 {
        self.swing = Swing::None;
        std::mem::take(&mut self.pending_rotation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swings_in_cuts_and_swings_out() {
        let mut camera = Camera::default();
        assert!(camera.at_rest());
        assert_eq!(camera.eye(5.0), Eye::default());
        camera.begin_rotation(1, 10.0);
        assert!(!camera.at_rest());
        assert_eq!(camera.rotation_due(10.05), 0, "not before the swing in ends");
        assert!(camera.eye(10.06).x > 0.0 && camera.eye(10.06).x < SWING as f32);
        assert_eq!(camera.eye(10.2).x, SWING as f32, "fully in");
        assert_eq!(camera.rotation_due(10.2), 1, "the cut");
        assert_eq!(camera.eye(10.2).x, -SWING as f32, "back in from the other side");
        assert_eq!(camera.rotation_due(10.25), 0);
        assert!(!camera.at_rest());
        assert_eq!(camera.rotation_due(10.2 + SWING_OUT + 0.01), 0);
        assert!(camera.at_rest());
    }

    #[test]
    fn presses_during_the_swing_in_make_one_cut() {
        let mut camera = Camera::default();
        camera.begin_rotation(-1, 0.0);
        camera.begin_rotation(-1, 0.05);
        assert!(camera.eye(0.1).x < 0.0, "anticlockwise swings left");
        assert_eq!(camera.rotation_due(0.2), -2);
    }

    // A view of 800 × 400 pixels, view_width view units across
    fn pose(view_x: i32, view_y: i32, view_width: u32) -> Option<Pose> {
        Some(Pose {
            rotation: 0,
            zoom: (f64::from(view_width) / 800.0).log2().round() as i32,
            view_x,
            view_y,
            width: 800,
            height: 400,
        })
    }

    #[test]
    fn panning_leans_the_way_the_view_goes_then_springs_back() {
        let mut camera = Camera::default();
        camera.lean.follows = true;
        camera.observe(pose(0, 0, 800), 0.0);
        assert!(camera.at_rest(), "the first frame is no move");
        // Right and down the screen at half a width a second
        let mut t = 0.0;
        for frame in 1..=30 {
            t = f64::from(frame) / 60.0;
            camera.observe(pose(frame * 400 / 60, frame * 100 / 60, 800), t);
        }
        let eye = camera.eye(t);
        assert!(!camera.at_rest());
        assert!(eye.x > 0.1 && eye.x < MAX_LEAN_X as f32, "{eye:?}");
        assert!(eye.y < -0.05 && eye.y > -MAX_LEAN_Y as f32, "{eye:?}");
        // Stopped: back to rest, where the 2D frame shows
        for frame in 1..=180 {
            camera.observe(pose(200, 50, 800), t + f64::from(frame) / 60.0);
        }
        assert!(camera.at_rest());
        assert_eq!(camera.eye(10.0), Eye::default());
    }

    #[test]
    fn zooming_and_jumps_do_nothing() {
        let mut camera = Camera::default();
        camera.lean.follows = true;
        camera.observe(pose(0, 0, 800), 0.0);
        camera.observe(pose(0, 0, 400), 1.0 / 60.0);
        camera.observe(pose(0, 0, 400), 2.0 / 60.0);
        assert_eq!(camera.eye(0.0), Eye::default(), "zooming does not move the eye");
        assert!(camera.at_rest());
        camera.observe(pose(5000, 0, 400), 2.1);
        camera.observe(pose(5000, 0, 400), 2.12);
        assert!(camera.at_rest(), "a jump across the map is no pan");
        camera.lean.follows = false;
        camera.observe(pose(5010, 0, 400), 2.14);
        camera.observe(pose(5020, 0, 400), 2.16);
        assert!(camera.at_rest(), "turned off");
    }

    #[test]
    fn reaches_further_while_swinging() {
        let mut camera = Camera::default();
        let (panning, up) = camera.reach();
        assert!(panning < SWING && up == MAX_LEAN_Y);
        // The first frame of a swing is within reach of a panning view
        camera.begin_rotation(1, 0.0);
        assert!(f64::from(camera.eye(1.0 / 30.0).x) < panning - MAX_LEAN_X);
        assert!(camera.reach().0 >= SWING + MAX_LEAN_X);
    }

    #[test]
    fn no_lean_when_too_slow_to_draw() {
        let mut camera = Camera::default();
        camera.afford_lean(false);
        for frame in 0..30 {
            camera.observe(pose(frame * 10, 0, 800), f64::from(frame) / 60.0);
        }
        assert!(camera.at_rest(), "panning shows the 2D frame");
        // Rotations still swing
        camera.begin_rotation(1, 1.0);
        assert!(!camera.at_rest());
    }

    #[test]
    fn flush_ends_the_swing() {
        let mut camera = Camera::default();
        camera.begin_rotation(1, 0.0);
        assert_eq!(camera.flush_rotation(), 1);
        assert!(camera.at_rest());
        assert_eq!(camera.rotation_due(1.0), 0);
    }
}
