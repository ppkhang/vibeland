// A copied clip on its way back: its picture pops out of the editor, flies to its place in the row and glows for a moment.
use std::time::{Duration, Instant};

use crate::canvas::Rect;
use crate::editor::{Editor, SCREEN};

pub const LANDS: Duration = Duration::from_millis(1250);
const LIFTED: f32 = 0.17;
const DOWN: f32 = 0.56;
const LIFT: f32 = 9.0;

pub struct Landing {
    pub clip: String,
    // Fades away while its picture flies.
    pub editor: Editor,
    // The others make room for it.
    pub is_new: bool,
    pub since: Instant,
}

fn ease(progress: f32) -> f32 {
    let progress = progress.clamp(0.0, 1.0);
    progress * progress * (3.0 - 2.0 * progress)
}

impl Landing {
    fn seconds(&self) -> f32 {
        self.since.elapsed().as_secs_f32()
    }

    pub fn is_flying(&self) -> bool {
        self.seconds() < DOWN
    }

    // From the editor at 0 to its place in the row at 1.
    pub fn way(&self) -> f32 {
        way(self.seconds())
    }

    pub fn lift(&self) -> f32 {
        lift(self.seconds())
    }

    pub fn spot(&self, place: Rect) -> Rect {
        spot(self.seconds(), place)
    }

    // The editor, and the row that takes over from it.
    pub fn shows(&self) -> (f32, f32) {
        let seconds = self.seconds();
        (1.0 - ease(seconds / LIFTED), ease((seconds - 0.12) / 0.24))
    }

    pub fn glow(&self) -> f32 {
        glow(self.seconds())
    }
}

fn way(seconds: f32) -> f32 {
    ease((seconds - LIFTED) / (DOWN - LIFTED))
}

// How far it is off the island, up at once and down by the time it is there.
fn lift(seconds: f32) -> f32 {
    ease(seconds / LIFTED) * (1.0 - way(seconds))
}

fn spot(seconds: f32, place: Rect) -> Rect {
    let (way, lift) = (way(seconds), LIFT * lift(seconds));
    let mix = |from: f32, to: f32| from + (to - from) * way;
    let area = Rect::new(mix(SCREEN.x, place.x), mix(SCREEN.y, place.y), mix(SCREEN.w, place.w), mix(SCREEN.h, place.h));
    Rect::new(area.x - lift, area.y - lift * 0.56, area.w + 2.0 * lift, area.h + 1.12 * lift)
}

fn glow(seconds: f32) -> f32 {
    let since = seconds - DOWN + 0.08;
    ease(since / 0.12) * (1.0 - ease((since - 0.12) / 0.62))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_leaves_from_the_editor_pops_and_ends_in_its_place() {
        let place = Rect::new(108.0, 60.0, 78.0, 44.0);
        let far = |a: Rect, b: Rect| (a.x - b.x).abs() + (a.y - b.y).abs() + (a.w - b.w).abs() + (a.h - b.h).abs();
        assert!(far(spot(0.0, place), SCREEN) < 0.01);
        assert!(spot(LIFTED, place).w > SCREEN.w + 15.0 && lift(LIFTED) > 0.99 && lift(DOWN) == 0.0);
        assert!(far(spot(DOWN, place), place) < 0.01 && far(spot(9.0, place), place) < 0.01);
        // Never a jump from one frame to the next.
        for frame in 0..90 {
            let at = |frame: i32| spot(frame as f32 / 60.0, place);
            assert!(far(at(frame), at(frame + 1)) < 40.0, "it jumps at frame {frame}");
        }
        assert!(glow(0.3) == 0.0 && glow(DOWN + 0.04) > 0.9 && glow(LANDS.as_secs_f32()) < 0.01);
    }
}
