// Cuts a clip and makes it smaller. The bottom right corner stays free for whoever lives there.
use crate::canvas::{Align, Canvas, Picture, Rect, fade};
use crate::cast::STRIP_END;
use crate::film::Film;
use crate::media::Command;
use crate::shrinker::{self, Cut, DISCORD_LIMIT};
use crate::{BOLD, DARK, ICONS, RED, TEXT, WHITE, clock};

pub const CONTROLS: [Command; 3] = [Command::PlayCut, Command::MuteCut, Command::CopyCut];
const STRIP: Rect = Rect::new(SCREEN.x + 4.0, 141.0, STRIP_END - SCREEN.x - 8.0, 24.0);
// Each picture stays about 30 wide, however long the strip is.
pub const FRAMES: usize = (STRIP.w / 29.0) as usize;
const CELL: f32 = STRIP.w / FRAMES as f32;
pub const CELL_SHAPE: f32 = (CELL - 1.0) / STRIP.h;
pub const CELL_SIZE: (f32, f32) = (STRIP.h * 16.0 / 9.0, STRIP.h);
pub const SCREEN: Rect = Rect::new(22.0, 40.0, 156.0, 88.0);
const SLIDER: Rect = Rect::new(202.0, 68.0, 150.0, 20.0);
pub const PILL: Rect = Rect::new(236.0, 100.0, 122.0, 28.0);
// Where each of the controls is.
pub const SPOTS: [(f32, f32); 3] = [(SCREEN.x + SCREEN.w / 2.0, SCREEN.y + SCREEN.h / 2.0), (210.0, 114.0), (PILL.x + PILL.w / 2.0, 114.0)];
// Over the preview, only while it is pointed at: the newer clip, the older one and the bin.
const EDGES: [(f32, f32, Command); 3] = [
    (SCREEN.x + 13.0, SPOTS[0].1, Command::OtherClip(false)),
    (SCREEN.x + SCREEN.w - 13.0, SPOTS[0].1, Command::OtherClip(true)),
    (SCREEN.x + SCREEN.w - 12.0, SCREEN.y + 12.0, Command::RemoveOpen),
];
const SHORTEST: f64 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grip {
    From,
    To,
    Head,
    Size,
}

// From, to, bytes and sound.
type Edit = (f64, f64, f64, bool);

pub struct Editor {
    pub clip: String,
    bytes: f64,
    length: f64,
    from: f64,
    to: f64,
    head: f64,
    // Between the smallest and the full size. Not picked yet means the best that fits on Discord.
    size: Option<f64>,
    pub has_sound: bool,
    pub held: Option<Grip>,
    pub is_playing: bool,
    pub film: Option<Film>,
    pub strip: Vec<Picture>,
    pub frame: Option<Picture>,
    pub percent: Option<u32>,
    // What it looked like when copying began, and what the last copy that worked looked like.
    asked: Option<Edit>,
    copied: Option<Edit>,
    // If there is a newer and an older clip.
    pub beside: [bool; 2],
    // A clip that was just picked plays as soon as it can.
    pub starts: bool,
}

impl Editor {
    pub fn new(clip: String, bytes: u64, length: f64) -> Self {
        Self {
            clip,
            bytes: bytes as f64,
            length,
            from: 0.0,
            to: length,
            head: 0.0,
            size: None,
            has_sound: true,
            held: None,
            is_playing: false,
            film: None,
            strip: Vec::new(),
            frame: None,
            percent: None,
            asked: None,
            copied: None,
            beside: [false; 2],
            starts: true,
        }
    }

    pub fn head(&self) -> f64 {
        self.head
    }

    fn kept(&self) -> f64 {
        self.to - self.from
    }

    fn full_bytes(&self) -> f64 {
        self.bytes * self.kept() / self.length
    }

    fn least_bytes(&self) -> f64 {
        shrinker::least_bytes(self.kept()).min(self.full_bytes())
    }

    fn size_of(&self, bytes: f64) -> f64 {
        let (least, full) = (self.least_bytes(), self.full_bytes());
        if full > least { ((bytes - least) / (full - least)).clamp(0.0, 1.0) } else { 1.0 }
    }

    fn size(&self) -> f64 {
        self.size.unwrap_or_else(|| self.size_of(DISCORD_LIMIT as f64))
    }

    pub fn bytes(&self) -> f64 {
        let (least, full) = (self.least_bytes(), self.full_bytes());
        least + (full - least) * self.size()
    }

    fn edit(&self) -> Edit {
        (self.from, self.to, self.bytes(), self.has_sound)
    }

    pub fn ask(&mut self) {
        self.asked = Some(self.edit());
    }

    pub fn answer(&mut self, is_copied: bool) {
        self.copied = self.asked.take().filter(|_| is_copied).or(self.copied);
    }

    // Until something changes there is nothing new to copy.
    pub fn is_copied(&self) -> bool {
        self.copied == Some(self.edit())
    }

    // Nothing to change, so the clip itself will do.
    pub fn is_untouched(&self) -> bool {
        self.has_sound && self.size() >= 1.0 && self.kept() >= self.length
    }

    pub fn cut(&self) -> Cut {
        Cut { part: (self.kept() < self.length).then_some((self.from, self.to)), sound: self.has_sound }
    }

    fn spot_of(&self, seconds: f64) -> f32 {
        STRIP.x + STRIP.w * (seconds / self.length) as f32
    }

    pub fn control_at(&self, x: f32, y: f32) -> Option<Command> {
        if PILL.contains(x, y) {
            return Some(Command::CopyCut);
        }
        let edge = self.edges().find(|(across, down, _)| (x - across).hypot(y - down) < 11.0);
        edge.map(|(.., command)| command).or_else(|| SCREEN.contains(x, y).then_some(Command::PlayCut))
    }

    fn edges(&self) -> impl Iterator<Item = (f32, f32, Command)> {
        let beside = self.beside;
        EDGES.into_iter().filter(move |(.., command)| match command {
            Command::OtherClip(is_older) => beside[*is_older as usize],
            _ => true,
        })
    }

    pub fn grip_at(&self, x: f32, y: f32) -> Option<Grip> {
        if SLIDER.contains(x, y) || Rect::new(SLIDER.x - 8.0, SLIDER.y, SLIDER.w + 16.0, SLIDER.h).contains(x, y) {
            return Some(Grip::Size);
        }
        if !Rect::new(STRIP.x - 9.0, STRIP.y - 4.0, STRIP.w + 18.0, STRIP.h + 8.0).contains(x, y) {
            return None;
        }
        let (from, to) = (x - self.spot_of(self.from), x - self.spot_of(self.to));
        Some(match (from.abs() < 9.0, to.abs() < 9.0) {
            // On top of each other, the side tells which one.
            (true, true) if from.abs() > to.abs() => Grip::To,
            (true, _) => Grip::From,
            (_, true) => Grip::To,
            _ => Grip::Head,
        })
    }

    pub fn drag(&mut self, x: f32) {
        let shortest = SHORTEST.min(self.length);
        let time = ((x - STRIP.x) / STRIP.w) as f64 * self.length;
        match self.held {
            Some(Grip::From) => (self.from, self.head) = [time.clamp(0.0, self.to - shortest); 2].into(),
            Some(Grip::To) => (self.to, self.head) = [time.clamp(self.from + shortest, self.length); 2].into(),
            Some(Grip::Head) => self.head = time.clamp(self.from, self.to),
            Some(Grip::Size) => {
                let size = (((x - SLIDER.x) / SLIDER.w) as f64).clamp(0.0, 1.0);
                // Easy to land right on what Discord takes.
                let limit = self.size_of(DISCORD_LIMIT as f64);
                self.size = Some(if (size - limit).abs() < 0.03 { limit } else { size });
                return;
            }
            None => return,
        }
        if let Some(film) = &self.film {
            film.seek(self.head);
        }
    }

    pub fn play(&mut self, on: bool) {
        let Some(film) = &self.film else {
            return;
        };
        if on {
            if self.head >= self.to - 0.05 {
                self.head = self.from;
            }
            film.mute(!self.has_sound);
            film.seek(self.head);
        }
        film.play(on);
        self.is_playing = on;
    }

    pub fn mute(&mut self) {
        self.has_sound = !self.has_sound;
        if let Some(film) = &self.film {
            film.mute(!self.has_sound);
        }
    }

    // A new frame came in.
    pub fn play_on(&mut self) {
        if let Some(film) = self.film.as_ref().filter(|_| self.is_playing && self.held.is_none()) {
            self.head = film.position().clamp(self.from, self.to);
        }
        if self.head >= self.to - 0.02 && self.is_playing {
            self.stop();
        }
    }

    pub fn stop(&mut self) {
        self.play(false);
        self.head = self.from;
    }

    // Where in the clip it is, or how much of it stays.
    fn time(&self) -> String {
        if self.shows_place() { format!("{}.{}", clock(self.head), (self.head * 10.0) as u64 % 10) } else { clock(self.kept()) }
    }

    fn shows_place(&self) -> bool {
        self.is_playing || matches!(self.held, Some(Grip::From | Grip::To | Grip::Head))
    }

    pub fn draw(&self, canvas: &Canvas, left: f32, opacity: f32, hovered: Option<Command>, focus: &[f32], (news, is_void): (Option<&str>, bool), ink: impl Fn(f32) -> u32, paper: u32) {
        let at = |area: Rect| Rect { x: left + area.x, ..area };
        match &self.frame {
            Some(frame) => canvas.picture(frame, at(SCREEN), 8.0, opacity),
            None => canvas.fill(at(SCREEN), 8.0, ink(0.14 * opacity)),
        }
        let is_pointed = hovered == Some(Command::PlayCut);
        if self.film.is_some() && self.held.is_none() && (is_pointed || !self.is_playing) {
            let radius = 14.0 + 1.5 * focus[0];
            let (x, y) = (left + SPOTS[0].0, SPOTS[0].1);
            canvas.fill(Rect::new(x - radius, y - radius, radius * 2.0, radius * 2.0), radius, fade(DARK, 0.75 * opacity));
            if self.is_playing {
                [-4.5, 1.5].into_iter().for_each(|across| canvas.fill(Rect::new(x + across, y - 5.0, 3.0, 10.0), 0.5, fade(WHITE, opacity)));
            } else {
                canvas.shape(x, y, &[(-3.0, -5.0), (5.0, 0.0), (-3.0, 5.0)], fade(WHITE, opacity));
            }
        }
        if hovered.is_some_and(|hovered| hovered == Command::PlayCut || EDGES.iter().any(|(.., command)| *command == hovered)) {
            for (x, y, command) in self.edges() {
                let is_on = hovered == Some(command);
                let circle = Rect::new(left + x - 8.0, y - 8.0, 16.0, 16.0);
                let (icon, lit) = match command {
                    Command::OtherClip(false) => ("\u{E76B}", WHITE),
                    Command::OtherClip(true) => ("\u{E76C}", WHITE),
                    _ => ("\u{E711}", RED),
                };
                canvas.fill(circle, 8.0, if is_on { fade(lit, opacity) } else { fade(DARK, 0.75 * opacity) });
                canvas.text(icon, ICONS, 7.5, fade(if is_on && lit == WHITE { DARK } else { WHITE }, opacity), circle, Align::Center);
            }
        }
        let time = self.time();
        let wide = canvas.measure(&time, BOLD, 10.5, 80.0).0 + 10.0;
        let chip = Rect::new(left + SCREEN.x + SCREEN.w - wide - 5.0, SCREEN.y + SCREEN.h - 20.0, wide, 15.0);
        canvas.fill(chip, 7.5, fade(DARK, 0.75 * opacity));
        canvas.text(&time, BOLD, 10.5, fade(WHITE, opacity), chip, Align::Center);

        for cell in 0..FRAMES {
            let area = Rect::new(left + STRIP.x + CELL * cell as f32, STRIP.y, CELL - 1.0, STRIP.h);
            match self.strip.get(cell) {
                Some(picture) => canvas.picture(picture, area, 3.0, opacity),
                None => canvas.fill(area, 3.0, ink(0.14 * opacity)),
            }
        }
        let (from, to) = (left + self.spot_of(self.from), left + self.spot_of(self.to));
        for (start, end) in [(left + STRIP.x, from), (to, left + STRIP.x + STRIP.w)] {
            if end - start > 0.5 {
                canvas.fill(Rect::new(start, STRIP.y, end - start, STRIP.h), 0.0, fade(paper, 0.6 * opacity));
            }
        }
        let white = fade(WHITE, opacity);
        for y in [STRIP.y - 2.0, STRIP.y + STRIP.h] {
            canvas.fill(Rect::new(from, y, to - from, 2.0), 0.0, white);
        }
        for (x, grip) in [(from, Grip::From), (to, Grip::To)] {
            let wide = if self.held == Some(grip) { 9.5 } else { 8.0 };
            canvas.fill(Rect::new(x - wide / 2.0, STRIP.y - 3.0, wide, STRIP.h + 6.0), 3.5, white);
            canvas.fill(Rect::new(x - 0.75, STRIP.y + STRIP.h / 2.0 - 4.0, 1.5, 8.0), 0.75, fade(DARK, 0.5 * opacity));
        }
        if self.shows_place() || self.head > self.from {
            let x = left + self.spot_of(self.head);
            canvas.fill(Rect::new(x - 1.0, STRIP.y - 5.0, 2.0, STRIP.h + 10.0), 1.0, fade(RED, opacity));
        }

        let middle = SLIDER.y + SLIDER.h / 2.0;
        let line = |from: f32, wide: f32| Rect::new(left + SLIDER.x + from, middle - 2.0, wide, 4.0);
        canvas.text("Size", TEXT, 12.0, ink(0.8 * opacity), Rect::new(left + 196.0, 48.0, 40.0, 18.0), Align::Left);
        canvas.fill(line(0.0, SLIDER.w), 2.0, ink(0.16 * opacity));
        let spot = SLIDER.w * self.size() as f32;
        canvas.fill(line(0.0, spot), 2.0, ink(0.9 * opacity));
        let limit = self.size_of(DISCORD_LIMIT as f64);
        if limit > 0.0 && limit < 1.0 {
            canvas.fill(Rect::new(left + SLIDER.x + SLIDER.w * limit as f32 - 0.75, middle - 6.0, 1.5, 12.0), 0.75, ink(0.45 * opacity));
        }
        let radius = if self.held == Some(Grip::Size) { 7.0 } else { 6.0 };
        canvas.fill(Rect::new(left + SLIDER.x + spot - radius, middle - radius, radius * 2.0, radius * 2.0), radius, ink(opacity));
        let megabytes = self.bytes() / 1e6;
        let size = if megabytes < 10.0 { format!("{megabytes:.1} MB") } else { format!("{megabytes:.0} MB") };
        canvas.text(&size, BOLD, 12.5, ink(opacity), Rect::new(left + 258.0, 47.0, 100.0, 20.0), Align::Right);

        let radius = 14.0 + 1.5 * focus[1];
        let circle = Rect::new(left + SPOTS[1].0 - radius, SPOTS[1].1 - radius, radius * 2.0, radius * 2.0);
        canvas.fill(circle, radius, ink((0.14 + 0.1 * focus[1].max(0.0)) * opacity));
        canvas.text(if self.has_sound { "\u{E767}" } else { "\u{E74F}" }, ICONS, 13.0, ink(opacity), circle, Align::Center);
        let grown = if hovered == Some(Command::CopyCut) && self.percent.is_none() && !is_void { 1.0 } else { 0.0 };
        let pill = Rect::new(left + PILL.x - grown, PILL.y - grown, PILL.w + 2.0 * grown, PILL.h + 2.0 * grown);
        let Some(percent) = self.percent else {
            canvas.fill(pill, pill.h / 2.0, ink(if is_void { 0.14 } else { 0.92 } * opacity));
            canvas.text(news.unwrap_or("Copy"), BOLD, 12.5, if is_void { ink(0.4 * opacity) } else { fade(paper, opacity) }, pill, Align::Center);
            return;
        };
        canvas.fill(pill, pill.h / 2.0, ink(0.14 * opacity));
        canvas.within(Rect { w: pill.w * percent as f32 / 100.0, ..pill }, || canvas.fill(pill, pill.h / 2.0, ink(0.24 * opacity)));
        canvas.text(&format!("{percent}%"), BOLD, 12.5, ink(opacity), pill, Align::Center);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor(bytes: u64, length: f64) -> Editor {
        Editor::new("a.mp4".into(), bytes, length)
    }

    #[test]
    fn a_small_clip_starts_untouched_and_a_big_one_at_what_discord_takes() {
        assert!(editor(16_000_000, 10.0).is_untouched());
        let mut long = editor(90_000_000, 60.0);
        assert!((long.bytes() - DISCORD_LIMIT as f64).abs() < 10.0 && !long.is_untouched());
        // Cut short enough, it needs no squeezing any more.
        long.held = Some(Grip::To);
        long.drag(STRIP.x + STRIP.w * 0.2);
        assert!((long.bytes() - 18e6).abs() < 10.0 && !long.is_untouched());
        assert!(long.cut().part.is_some_and(|(from, to)| from == 0.0 && (to - 12.0).abs() < 0.01));
    }

    #[test]
    fn a_copied_edit_can_only_be_copied_again_once_it_changes() {
        let mut clip = editor(16_000_000, 10.0);
        clip.ask();
        clip.answer(false);
        assert!(!clip.is_copied());
        clip.ask();
        clip.answer(true);
        assert!(clip.is_copied());
        clip.mute();
        assert!(!clip.is_copied());
        // Changed while the copy was still being made.
        clip.ask();
        clip.held = Some(Grip::To);
        clip.drag(STRIP.x + STRIP.w * 0.5);
        clip.answer(true);
        assert!(!clip.is_copied());
        clip.answer(false);
        clip.ask();
        clip.answer(true);
        clip.held = Some(Grip::Head);
        clip.drag(STRIP.x + 9.0);
        assert!(clip.is_copied() && !editor(16_000_000, 10.0).is_copied());
    }

    #[test]
    fn the_ends_never_cross_and_nothing_leaves_the_strip() {
        let mut clip = editor(16_000_000, 10.0);
        clip.held = Some(Grip::From);
        clip.drag(900.0);
        assert_eq!((clip.from, clip.to, clip.head), (9.5, 10.0, 9.5));
        clip.held = Some(Grip::To);
        clip.drag(-900.0);
        assert_eq!((clip.from, clip.to), (9.5, 10.0));
        clip.held = Some(Grip::Head);
        clip.drag(0.0);
        assert_eq!(clip.head, 9.5);
        clip.held = Some(Grip::Size);
        clip.drag(0.0);
        assert!(clip.bytes() > 0.0 && clip.bytes() < 100_000.0);
        let mut blink = editor(100_000, 0.3);
        blink.held = Some(Grip::From);
        blink.drag(300.0);
        assert_eq!((blink.from, blink.to), (0.0, 0.3));
    }

    #[test]
    fn finds_what_is_under_the_pointer() {
        let clip = editor(16_000_000, 10.0);
        let end = STRIP.x + STRIP.w;
        let hits = [(STRIP.x, Some(Grip::From)), (end, Some(Grip::To)), (100.0, Some(Grip::Head)), (end + 26.0, None)];
        assert_eq!(hits.map(|(x, _)| clip.grip_at(x, 152.0)), hits.map(|(_, grip)| grip));
        assert_eq!(clip.grip_at(300.0, 78.0), Some(Grip::Size));
    }
}
