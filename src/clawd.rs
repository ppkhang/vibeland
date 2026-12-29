// Clawd in his own tab: what he feels, what he wears and how he is drawn. The walks around the island are in cast/critter.rs.
use std::f32::consts::{PI, TAU};
use std::time::Instant;

use crate::canvas::{Align, Canvas, Rect, fade};
use crate::{DARK, PANEL_WIDTH};

pub const ORANGE: u32 = 0xD97757;
pub const PINK: u32 = 0xFF7A9C;
pub const HEADPHONES: u32 = 0x17171A;
pub const CUSHIONS: u32 = 0x5C5C66;
pub const GRAPHITE: u32 = 0x63636E;
pub const FRAME: u32 = 0xF4F4F6;
pub const RED_LENS: u32 = 0xE8404A;
pub const BLUE_LENS: u32 = 0x35B6E8;
pub const POPCORN: u32 = 0xFFE9A8;
pub const CONTROLLER: u32 = 0xE9E9EF;
pub const STICKS: u32 = 0x33333B;
pub const LAPTOP: u32 = 0xC4C8D2;
pub const LAPTOP_BASE: u32 = 0x8E939F;

#[derive(Clone, Copy, Default)]
pub struct Gear {
    pub headphones: Option<u32>,
    pub glasses: bool,
    pub controller: bool,
    pub laptop: bool,
    pub nightcap: bool,
    pub late: bool,
    pub taped: bool,
    #[cfg(feature = "cast")]
    pub bandaged: bool,
    #[cfg(feature = "cast")]
    pub rock: Option<usize>,
}

impl Gear {
    pub fn is_worn(&self) -> bool {
        self.glasses || self.controller || self.laptop || self.nightcap
    }
}

pub const PIXEL: f32 = 4.0;
pub const LEFT: f32 = 20.0;
pub const FEET: f32 = 124.0;
pub const SYMBOLS: &str = "Segoe UI Symbol";
pub const AREA: Rect = Rect::new(LEFT - 4.0, FEET - 38.0, 12.0 * PIXEL + 8.0, 42.0);

pub const FLIP_TIME: f32 = 0.6;
pub const GRAVITY: f32 = 900.0;
pub const JUMP_TIME: f32 = 0.6;
pub const LINE_TIME: f32 = 1.8;
pub const DIZZY_TIME: f32 = 2.5;
pub const DIZZY_POKES: usize = 5;
pub const POKE_GAP: f32 = 0.9;
pub const LOVE_TIME: f32 = 2.0;
pub const PET_LENGTH: f32 = 150.0;
pub const PET_GAP: f32 = 0.5;
pub const TAP_TIME: f32 = 0.25;
pub const RUN_SPEED: f32 = 170.0;
pub const BORED_TIME: f32 = 20.0;
pub const CRAB_LINE: &str = "*happy crab noises*";
pub const LINES: [&str; 6] = ["Hehe!", "Hey, that tickles!", "Boop.", "Yes? Ask away!", CRAB_LINE, "Again!"];

#[derive(Clone, Copy, PartialEq)]
pub enum Busy {
    Nothing,
    Music,
    Typing,
    Thinking,
    Talking,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mood {
    Calm,
    Asleep,
    Dancing,
    Typing,
    Thinking,
    Talking,
    Jumping,
    Loved,
    Dizzy,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Eyes {
    Open,
    Closed,
    Happy,
    Crossed,
}

pub struct Critter {
    born: Instant,
    touched: Instant,
    poked: Option<Instant>,
    petted: Option<Instant>,
    cheered: Option<Instant>,
    tapped: Option<Instant>,
    stroked: Option<(Instant, f32)>,
    stroke: f32,
    pokes: usize,
    line: usize,
    woken: bool,
    flipped: Option<Instant>,
    held: bool,
    offset: (f32, f32),
    fall: f32,
    // On his way back in, to the gear he left behind.
    pub fetching: bool,
}

pub fn since(moment: Option<Instant>) -> f32 {
    moment.map_or(f32::MAX, |moment| moment.elapsed().as_secs_f32())
}

pub fn draw_glasses(draw: impl Fn(f32, f32, f32, f32, u32), x: f32, y: f32) {
    draw(x + 1.6, y + 1.2, 8.8, 1.0, FRAME);
    for (side, lens) in [(1.9, RED_LENS), (6.5, BLUE_LENS)] {
        draw(x + side, y + 1.2, 3.6, 2.9, FRAME);
        draw(x + side + 0.4, y + 1.6, 2.8, 2.1, lens);
    }
}

pub fn draw_popcorn(draw: impl Fn(f32, f32, f32, f32, u32), x: f32, hop: f32) {
    draw(x + 10.6, 3.2 - hop, 0.8, 0.8, POPCORN);
    for (across, down) in [(9.6, 4.0), (10.6, 3.7), (11.6, 4.0)] {
        draw(x + across, down, 1.0, 1.0, POPCORN);
    }
    draw(x + 9.5, 4.8, 3.2, 3.2, FRAME);
    for stripe in [9.5, 10.8, 12.1] {
        draw(x + stripe, 4.8, 0.6, 3.2, RED_LENS);
    }
}

pub fn draw_controller(draw: impl Fn(f32, f32, f32, f32, u32), x: f32, y: f32) {
    draw(x + 2.4, y + 5.0, 7.2, 1.9, CONTROLLER);
    draw(x + 1.9, y + 4.3, 1.8, 2.1, CONTROLLER);
    draw(x + 8.3, y + 4.3, 1.8, 2.1, CONTROLLER);
    draw(x + 7.5, y + 5.6, 1.5, 0.5, STICKS);
    draw(x + 8.0, y + 5.1, 0.5, 1.5, STICKS);
    draw(x + 3.9, y + 5.3, 0.7, 0.7, BLUE_LENS);
    draw(x + 3.0, y + 5.8, 0.7, 0.7, RED_LENS);
}

pub fn draw_laptop(draw: impl Fn(f32, f32, f32, f32, u32), x: f32) {
    draw(x + 2.5, 3.9, 7.0, 3.4, LAPTOP);
    draw(x + 5.5, 5.1, 1.0, 1.0, FRAME);
    draw(x + 1.8, 7.2, 8.4, 0.8, LAPTOP_BASE);
}

pub fn draw_headphones(draw: impl Fn(f32, f32, f32, f32, u32), x: f32, y: f32, ink: u32) {
    let mut parts = vec![(3.0, -1.4, 6.0, 1.0)];
    for (corner, side, cup) in [(2.0, 1.2, 0.6), (9.0, 10.0, 10.2)] {
        parts.extend([(corner, -0.8, 1.0, 1.0), (side, 0.0, 0.8, 1.4), (cup, 1.0, 1.2, 2.8)]);
    }
    let on_dark = ink & 0xFF > 0x7F;
    let (color, cushions) = if on_dark { (GRAPHITE, HEADPHONES) } else { (HEADPHONES, CUSHIONS) };
    for (across, down, w, h) in parts {
        draw(x + across, y + down, w, h, color);
    }
    for cushion in [1.8, 9.6] {
        draw(x + cushion, y + 1.2, 0.6, 2.4, cushions);
    }
}

pub fn draw_eyes(draw: impl Fn(f32, f32, f32, f32, u32), x: f32, y: f32, eyes: Eyes, look: (f32, f32)) {
    for eye in [3.0, 8.0] {
        let (x, y) = (x + eye, y + 2.0);
        let dots: &[(f32, f32)] = match eyes {
            Eyes::Open => {
                draw(x + look.0, y + look.1, 1.0, 1.5, DARK);
                &[]
            }
            Eyes::Closed => {
                draw(x - 0.2, y + 0.9, 1.4, 0.4, DARK);
                &[]
            }
            Eyes::Happy => &[(-0.25, 0.8), (0.25, 0.3), (0.75, 0.8)],
            Eyes::Crossed => &[(-0.25, 0.0), (0.75, 0.0), (0.25, 0.5), (-0.25, 1.0), (0.75, 1.0)],
        };
        for (across, down) in dots {
            draw(x + across, y + down, 0.5, 0.5, DARK);
        }
    }
}

pub fn draw_floating(canvas: &Canvas, symbol: &str, (x, top): (f32, f32), pixel: f32, time: f32, color: u32) {
    for (index, start) in [1.5, 8.0].into_iter().enumerate() {
        let rise = (time * 0.7 + index as f32 * 0.5) % 1.0;
        let size = (3.0 * pixel).max(9.0);
        let side = size * 4.0 / 3.0;
        let x = x + start * pixel + (rise * TAU).sin() * 0.75 * pixel;
        let spot = Rect::new(x, top - side * 0.75 - rise * 4.5 * pixel, side, side);
        canvas.text(symbol, SYMBOLS, size, fade(color, 1.0 - rise), spot, Align::Center);
    }
}

pub fn draw_nightcap(draw: impl Fn(f32, f32, f32, f32, u32), x: f32, y: f32) {
    draw(x + 3.5, y - 2.8, 6.0, 1.8, BLUE_LENS);
    draw(x + 7.0, y - 4.0, 4.0, 1.4, BLUE_LENS);
    draw(x + 2.0, y - 1.2, 8.0, 1.4, FRAME);
    draw(x + 10.4, y - 3.2, 1.6, 1.6, FRAME);
}

pub fn draw_yawn(draw: impl Fn(f32, f32, f32, f32, u32), x: f32, y: f32) {
    draw(x + 5.3, y + 4.0, 1.4, 1.2, DARK);
}

pub fn is_yawning(gear: Gear, time: f32) -> bool {
    gear.late && !gear.glasses && !gear.taped && time % 9.0 < 1.6
}

pub fn flip_angle(flipped: Option<Instant>) -> f32 {
    -360.0 * (since(flipped) / FLIP_TIME).min(1.0)
}

pub fn flip_height(flipped: Option<Instant>) -> f32 {
    ((since(flipped) / FLIP_TIME).min(1.0) * PI).sin().max(0.0) * 6.0
}

impl Critter {
    pub fn new() -> Self {
        let now = Instant::now();
        Self {
            born: now,
            touched: now,
            poked: None,
            petted: None,
            cheered: None,
            tapped: None,
            stroked: None,
            stroke: 0.0,
            pokes: 0,
            line: 0,
            woken: false,
            flipped: None,
            held: false,
            offset: (0.0, 0.0),
            fetching: false,
            fall: 0.0,
        }
    }

    pub fn mood(&self, busy: Busy) -> Mood {
        let poked = since(self.poked);
        match busy {
            _ if self.pokes >= DIZZY_POKES && poked < DIZZY_TIME => Mood::Dizzy,
            _ if poked < JUMP_TIME || since(self.cheered) < JUMP_TIME => Mood::Jumping,
            _ if since(self.petted) < LOVE_TIME => Mood::Loved,
            Busy::Thinking => Mood::Thinking,
            Busy::Talking => Mood::Talking,
            Busy::Typing => Mood::Typing,
            Busy::Music => Mood::Dancing,
            Busy::Nothing if since(Some(self.touched)) > BORED_TIME => Mood::Asleep,
            Busy::Nothing => Mood::Calm,
        }
    }

    pub fn says(&self, mood: Mood) -> Option<&'static str> {
        match mood {
            Mood::Dizzy => Some("Whoa… everything's spinning"),
            Mood::Loved => Some("Aww, more pets please!"),
            _ if since(self.poked) < LINE_TIME && self.woken => Some("Huh? I'm awake!"),
            _ if since(self.poked) < LINE_TIME => Some(LINES[self.line % LINES.len()]),
            _ => None,
        }
    }

    pub fn touch(&mut self) {
        self.touched = Instant::now();
    }

    pub fn poke(&mut self, busy: Busy) {
        self.woken = self.mood(busy) == Mood::Asleep;
        self.pokes = if since(self.poked) < POKE_GAP { self.pokes + 1 } else { 1 };
        self.line += 1;
        self.poked = Some(Instant::now());
        self.touch();
    }

    pub fn pet(&mut self, x: f32) {
        self.stroke = match self.stroked {
            Some((when, from)) if since(Some(when)) < PET_GAP => self.stroke + (x - from).abs(),
            _ => 0.0,
        };
        self.stroked = Some((Instant::now(), x));
        if self.stroke > PET_LENGTH {
            self.stroke = 0.0;
            self.petted = Some(Instant::now());
            self.touch();
        }
    }

    pub fn cheer(&mut self) {
        self.cheered = Some(Instant::now());
        self.touch();
    }

    pub fn tap(&mut self) {
        self.tapped = Some(Instant::now());
        self.touch();
    }

    pub fn flip(&mut self) {
        if since(self.flipped) > FLIP_TIME {
            self.flipped = Some(Instant::now());
            self.touch();
        }
    }

    pub fn time(&self) -> f32 {
        self.born.elapsed().as_secs_f32() % 3600.0
    }

    // How far he is from his place.
    pub fn shift(&self) -> (f32, f32) {
        (self.offset.0, self.offset.1 - flip_height(self.flipped) * PIXEL)
    }

    pub fn turned(&self) -> f32 {
        flip_angle(self.flipped)
    }

    pub fn is_tapping(&self) -> bool {
        since(self.tapped) < TAP_TIME
    }

    // From the ground up to 1 and back.
    pub fn jump(&self) -> f32 {
        (since(self.poked).min(since(self.cheered)) / JUMP_TIME * PI).sin().max(0.0)
    }

    pub fn is_held(&self) -> bool {
        self.held
    }

    pub fn hold(&mut self, x: f32, y: f32) {
        let x = x.clamp(6.0 * PIXEL, PANEL_WIDTH - 6.0 * PIXEL) - LEFT - 6.0 * PIXEL;
        (self.held, self.offset) = (true, (x, y.clamp(4.0, FEET - 8.0 * PIXEL) - FEET + 8.0 * PIXEL));
        self.touch();
    }

    pub fn release(&mut self) {
        self.held = false;
    }

    // Back from another tab, from the side it is on.
    #[cfg(feature = "cast")]
    pub fn come_in(&mut self, from_left: bool) {
        self.fetching = true;
        self.offset = (if from_left { -LEFT - 13.0 * PIXEL } else { PANEL_WIDTH - LEFT }, 0.0);
        self.touch();
    }

    // Whether he just got back to his gear.
    pub fn settle(&mut self, seconds: f32) -> bool {
        if self.held || self.offset == (0.0, 0.0) {
            self.fall = 0.0;
            return false;
        }
        self.fall += GRAVITY * seconds;
        let back = RUN_SPEED * seconds;
        self.offset.0 -= self.offset.0.clamp(-back, back);
        self.offset.1 = (self.offset.1 + self.fall * seconds).min(0.0);
        self.offset == (0.0, 0.0) && std::mem::take(&mut self.fetching)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        canvas: &Canvas,
        left: f32,
        mood: Mood,
        pointer: (f32, f32),
        hovered: bool,
        gear: Gear,
        ink: u32,
        opacity: f32,
    ) {
        let shift = self.shift();
        let middle = (left + LEFT + shift.0 + 6.0 * PIXEL, FEET + shift.1 - 4.0 * PIXEL);
        canvas.turned(middle, self.turned(), || {
            self.draw_upright(canvas, left, shift, mood, pointer, hovered, gear, ink, opacity);
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_upright(
        &self,
        canvas: &Canvas,
        left: f32,
        shift: (f32, f32),
        mood: Mood,
        pointer: (f32, f32),
        hovered: bool,
        gear: Gear,
        ink: u32,
        opacity: f32,
    ) {
        let time = self.time();
        let toward = |distance: f32| (distance / 160.0).clamp(-0.6, 0.6);
        let mut look = (toward(pointer.0 - LEFT - 6.0 * PIXEL), toward(pointer.1 - FEET + 5.0 * PIXEL));
        let mut eyes = if time % 3.7 < 0.13 { Eyes::Closed } else { Eyes::Open };
        let (mut lift, mut lean, mut arms) = (0.0, 0.0, [(time * 2.0).sin() * 0.3; 2]);
        let mut floating = None;
        match mood {
            Mood::Calm if hovered => arms = [0.0, 1.5 + (time * 12.0).sin()],
            Mood::Calm => {}
            Mood::Asleep => {
                (eyes, arms) = (Eyes::Closed, [-1.0; 2]);
                lift = -0.25 + (time * 1.6).sin() * 0.25;
                floating = Some(("z", ink));
            }
            Mood::Dancing => {
                let beat = (time * TAU).sin();
                (lean, lift, arms) = (beat, beat.abs() * 0.8, [beat * 1.5, -beat * 1.5]);
                floating = Some(("♪", ink));
            }
            Mood::Typing => {
                look = (0.5, 0.7);
                let tap = if self.is_tapping() { (time * 40.0).sin() } else { 0.0 };
                arms = [tap - 0.5, -tap - 0.5];
            }
            Mood::Thinking => {
                look = ((time * 1.5).sin() * 0.6, -0.6);
                lift = (time * 7.0).sin().abs() * 1.5;
            }
            Mood::Talking => {
                let wave = (time * 14.0).sin();
                arms = [wave, -wave];
            }
            Mood::Jumping => {
                (eyes, arms) = (Eyes::Happy, [2.0; 2]);
                lift = self.jump() * 3.5;
            }
            Mood::Loved => {
                (eyes, lean, arms) = (Eyes::Happy, (time * 6.0).sin() * 0.5, [0.8; 2]);
                floating = Some(("♥", PINK));
            }
            Mood::Dizzy => {
                let sway = (time * 9.0).sin();
                (eyes, lean, arms) = (Eyes::Crossed, sway * 1.4, [sway, -sway]);
            }
        }

        if gear.controller && matches!(mood, Mood::Calm | Mood::Dancing) {
            let press = (time * 9.0).sin() * 0.25;
            arms = [press - 1.3, -press - 1.3];
        }
        if gear.laptop && matches!(mood, Mood::Calm | Mood::Dancing) {
            let tap = (time * 16.0).sin() * 0.5;
            (arms, look) = ([tap - 1.6, -tap - 1.6], (look.0 * 0.5, 0.35));
        }

        if self.held {
            (arms, look, floating) = ([2.8; 2], (0.0, -0.5), None);
        } else if self.offset.0.abs() > 1.0 && self.offset.1 == 0.0 {
            lift = (time * 16.0).sin().abs() * 0.8;
        }
        let yawning = is_yawning(gear, time) && matches!(mood, Mood::Calm | Mood::Dancing);
        if yawning {
            eyes = Eyes::Closed;
        }

        let top = FEET - 8.0 * PIXEL + shift.1;
        let draw = |x: f32, y: f32, w: f32, h: f32, color: u32| {
            let [x, y, w, h] = [x, y, w, h].map(|pixels| pixels * PIXEL);
            canvas.fill(Rect::new(left + LEFT + shift.0 + x, top + y, w, h), 0.2, fade(color, opacity));
        };
        let feet = -lift.max(0.0);
        let body = -lift;
        for leg in [2.0, 4.0, 7.0, 9.0] {
            draw(leg + lean * 0.3, 5.5 + body, 1.0, 2.5 + feet - body, ORANGE);
        }
        draw(2.0 + lean, body, 8.0, 6.0, ORANGE);
        draw(lean, 3.0 + body - arms[0], 2.1, 1.5, ORANGE);
        draw(9.9 + lean, 3.0 + body - arms[1], 2.1, 1.5, ORANGE);
        if gear.glasses {
            draw_glasses(draw, lean, body);
        }
        if !gear.glasses {
            draw_eyes(draw, lean, body, eyes, look);
        }
        if let Some(ink) = gear.headphones {
            draw_headphones(draw, lean, body, ink);
        }
        if gear.nightcap {
            draw_nightcap(draw, lean, body);
        }
        if yawning {
            draw_yawn(draw, lean, body);
        }
        if gear.controller {
            draw_controller(draw, lean, body);
        }
        if gear.laptop {
            draw_laptop(draw, 0.0);
        }
        if gear.glasses {
            draw_popcorn(draw, 0.0, (time * 5.0).sin().max(0.0) * 1.6);
        }
        if let Some((symbol, color)) = floating {
            draw_floating(canvas, symbol, (left + LEFT + shift.0, top), PIXEL, time, fade(color, opacity));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn ago(seconds: f32) -> Option<Instant> {
        Instant::now().checked_sub(Duration::from_secs_f32(seconds))
    }

    #[test]
    fn too_many_pokes_make_him_dizzy_and_then_he_recovers() {
        let mut critter = Critter::new();
        critter.poke(Busy::Nothing);
        assert_eq!(critter.mood(Busy::Nothing), Mood::Jumping);
        (1..DIZZY_POKES).for_each(|_| critter.poke(Busy::Nothing));
        assert_eq!(critter.mood(Busy::Thinking), Mood::Dizzy);
        critter.poked = ago(3.0);
        assert_eq!(critter.mood(Busy::Thinking), Mood::Thinking);
        critter.poke(Busy::Nothing);
        assert_eq!(critter.mood(Busy::Nothing), Mood::Jumping);
    }

    #[test]
    fn he_dozes_off_when_bored_and_a_poke_wakes_him() {
        let mut critter = Critter::new();
        critter.touched = ago(30.0).unwrap();
        assert_eq!(critter.mood(Busy::Nothing), Mood::Asleep);
        assert_eq!(critter.mood(Busy::Music), Mood::Dancing);
        critter.pet(0.0);
        critter.poke(Busy::Nothing);
        assert_eq!(critter.says(critter.mood(Busy::Nothing)), Some("Huh? I'm awake!"));
    }

    #[test]
    fn petting_needs_strokes_not_one_pass() {
        let mut critter = Critter::new();
        critter.pet(0.0);
        critter.pet(50.0);
        assert_eq!(critter.mood(Busy::Nothing), Mood::Calm);
        [0.0, 50.0, 0.0].into_iter().for_each(|x| critter.pet(x));
        assert_eq!(critter.mood(Busy::Nothing), Mood::Loved);
    }
}
