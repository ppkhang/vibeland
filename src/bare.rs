// The same places as in cast/stage.rs, for an island without characters.
use windows::core::{PCWSTR, w};

use std::sync::Mutex;

use crate::buddy::{self, Buddy};
use crate::clawd::{self, Critter, Gear, Mood};
use crate::*;

pub const INSTANCE: PCWSTR = w!("Vibeland");
pub const NAME: &str = "Vibeland";
// The first start is an ordinary island. Ask needs an AI program, so it waits in the settings.
pub const SETTINGS: &str = "hidden tabs = Ask";
pub const HAS_SETTINGS: bool = true;
// Under %LOCALAPPDATA%, not next to the exe.
pub const HAS_OWN_FOLDER: bool = true;
// In the title of the settings, and in the taskbar.
pub const APP_ICONS: [&[u8]; 2] = [include_bytes!("../logo/vibeland-plain.ico"), include_bytes!("../logo/vibeland.ico")];
pub const ASK_TAB: &str = "Ask";
pub const PLAYS_MINIMIZED: &[&str] = &[];
pub const CALL_VOLUME_WIDTH: f32 = 152.0;
// shortcut: always the full width, a buddy in that corner needs it shorter while it is shown.
pub const STRIP_END: f32 = editor::PILL.x + editor::PILL.w;
pub const HOLDS: &str = "Let go to keep it here";
pub const SHRINKS: &str = "Let go to make it smaller, videos too";
// Whatever plays, from any program.
pub const PLAYER: &str = "";
pub const KEEPS_NONE: &str = "Drop files here to keep them close";
pub const KEEPS_ONE: &str = "Here until you take it out";
pub const KEEPS_MORE: &str = "Here until you take them out";

const LARGEST_FILE: u64 = 1 << 16;
const LOOK_AROUND: Duration = Duration::from_secs(3);
const STYLE: &str = "You answer quick questions in a tiny chat bubble. \
                     Questions are typed fast and may have typos: work out the likely meaning and answer that, \
                     without pointing out the typos. \
                     Use plain, everyday words and plain text with no markdown. Start with the answer. \
                     The bubble only fits 2 or 3 short sentences, 45 words in total, in one paragraph: \
                     stop there, with no extra facts, unless asked for more. \
                     Reply in the language of the question.";

// What their own buddy is called and how it talks.
static MANNER: Mutex<String> = Mutex::new(String::new());

pub fn style() -> String {
    format!("{STYLE}{}", MANNER.lock().unwrap())
}

#[derive(Clone, Copy, PartialEq)]
pub enum Part {
    Buddy,
}

// No pages of its own, so none ever exists.

#[derive(Clone, Copy, PartialEq)]
pub enum Page {}

impl Page {
    pub fn title(self) -> &'static str {
        match self {}
    }
}

pub struct Cast {
    // How it feels, whoever it is.
    critter: Critter,
    // Nobody here means it is Clawd.
    buddy: Option<Buddy>,
    trouble: Option<String>,
    tells: bool,
    is_untold: bool,
    looked_around: Option<Instant>,
}

impl Cast {
    pub fn new() -> Self {
        Self { critter: Critter::new(), buddy: None, trouble: None, tells: false, is_untold: false, looked_around: None }
    }

    // A buddy of their own stands there for every AI. Without one it is whoever belongs to the AI.
    fn meet(&mut self, own: Option<std::result::Result<String, String>>, agent: Agent) {
        let is_own = own.is_some();
        let own = own.map(|text| text.and_then(|text| Buddy::read(&text, true)));
        self.trouble = own.as_ref().and_then(|own| own.as_ref().err()).cloned();
        let usual = match agent {
            _ if is_own => buddy::BOX,
            Agent::Claude => "",
            Agent::Codex => buddy::CODEY,
            Agent::Gemini => buddy::SPARK,
            Agent::Other => buddy::BOX,
        };
        let own = own.and_then(std::result::Result::ok);
        *MANNER.lock().unwrap() = own.as_ref().map(manner).unwrap_or_default();
        self.buddy = own.or_else(|| Buddy::read(usual, false).ok());
    }
}

fn manner(buddy: &Buddy) -> String {
    let voice = if buddy.talks_like.is_empty() { String::new() } else { format!(" Talk like this: {}.", buddy.talks_like.trim_end_matches('.')) };
    format!(" Your name is {}.{voice}", buddy.name)
}

fn own_buddy() -> Option<std::result::Result<String, String>> {
    let file = settings::file(buddy::FILE)?;
    if std::fs::metadata(&file).is_ok_and(|about| about.len() > LARGEST_FILE) {
        return Some(Err(format!("{} is far too big", buddy::FILE)));
    }
    match std::fs::read(file) {
        Err(problem) if problem.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => Some(Err(format!("Couldn't read {}", buddy::FILE))),
        Ok(bytes) => Some(String::from_utf8(bytes).map_err(|_| format!("{} should be saved as UTF-8", buddy::FILE))),
    }
}

// The instructions for their AI agent, next to their buddy.txt.
// shortcut: one that is there already stays, even an old one, replace it when the format changes.
pub fn write_guide() -> std::io::Result<std::path::PathBuf> {
    let file = settings::file("BUDDY.md").ok_or(std::io::ErrorKind::NotFound)?;
    if !file.exists() {
        std::fs::write(&file, buddy::GUIDE)?;
    }
    Ok(file)
}

impl App {
    pub fn wake_up(&mut self, _seed: u32) {}
    pub fn let_go(&mut self) {
        self.put_down();
    }
    pub fn draw_grip(&self, _middle: f32, _ink: u32, _opacity: f32) {}
    pub fn draw_on_clips(&self, _left: f32, _opacity: f32) {}
    pub fn draw_loft(&self, _left: f32, _opacity: f32) {}
    pub fn draw_behind(&self, _left: f32, _opacity: f32) {}
    pub fn draw_cast(&self, _left: f32, _width: f32, _opacity: f32) {}
    pub fn draw_company(&self, _left: f32, _height: f32, _opacity: f32) {}
    pub fn draw_empty_chat(&self, _left: f32, _opacity: f32) {}
    pub fn draw_wardrobe(&self, _left: f32, _opacity: f32) {}
    pub fn draw_on_shelf(&self, _left: f32, _opacity: f32) {}
    pub fn draw_dust(&self, _file: &str, _x: f32, _opacity: f32) {}

    // Their file is read again whenever the tab opens.
    pub fn welcome(&mut self) {
        if self.tab == Tab::Claude {
            let old = self.cast.trouble.take();
            self.cast.meet(own_buddy(), settings::now().agent);
            // Once in front of an old answer, that is there again the next time.
            let is_new = self.cast.trouble != old || self.cast.is_untold;
            let can_tell = !self.chat.thinking && !self.chat.is_talking();
            self.cast.tells = is_new && can_tell && self.cast.trouble.is_some();
            self.cast.is_untold = is_new && !can_tell;
        }
    }

    pub fn notice(&mut self, moment: Moment) {
        match moment {
            Moment::Opened => self.cast.critter.touch(),
            Moment::Asked => self.cast.tells = false,
            Moment::Typed => self.cast.critter.tap(),
            Moment::Answered => self.cast.critter.cheer(),
            _ => {}
        }
    }

    pub fn has_talker(&self) -> bool {
        settings::now().buddy
    }

    pub fn is_cast_lively(&self) -> bool {
        self.tab == Tab::Claude && self.has_talker()
    }

    pub fn cast_ticks(&mut self) {
        if !self.is_cast_lively() {
            return;
        }
        // Only Clawd dresses up for what is going on.
        if self.cast.buddy.is_none() && self.cast.looked_around.is_none_or(|last| last.elapsed() > LOOK_AROUND) {
            self.cast.looked_around = Some(Instant::now());
            thread::spawn(activity::check);
        }
        self.cast.critter.settle(LIVELY_INTERVAL_MS as f32 / 1000.0);
        if self.busy() != Busy::Nothing {
            self.cast.critter.touch();
        }
    }

    pub fn pet(&mut self, who: Option<Command>, x: f32) {
        if who == Some(Command::Cast(Part::Buddy)) {
            self.cast.critter.pet(x);
        }
    }

    fn gear(&self) -> Gear {
        let now = *activity::NOW.lock().unwrap();
        Gear {
            headphones: self.media.playing.then(|| self.ink(1.0) & 0xFFFFFF),
            glasses: now.watching,
            controller: now.gaming,
            laptop: now.coding && !now.gaming,
            nightcap: now.late,
            late: now.late,
            taped: false,
        }
    }

    // Gives back what it says by itself, while nothing was asked, and while it thinks.
    pub fn draw_talker(&self, left: f32, opacity: f32) -> (Option<&str>, &str, &str) {
        const HELLO: &str = "Hi! Ask me something.";
        if !self.has_talker() {
            return (None, HELLO, "Hmm…");
        }
        let (critter, point) = (&self.cast.critter, pointer());
        let point = self.panel_point((point.x - self.screen_left()) as f32, point.y as f32);
        let mood = if self.animations { critter.mood(self.busy()) } else { Mood::Calm };
        let remark = critter.says(mood).filter(|_| self.animations && !self.chat.thinking);
        let (is_asleep, ink) = (mood == Mood::Asleep, self.ink(1.0));
        let Some(buddy) = &self.cast.buddy else {
            let hovered = self.hovered == Some(Command::Cast(Part::Buddy));
            critter.draw(&self.canvas, left, mood, point, hovered, self.gear(), ink, opacity);
            return (remark, if is_asleep { "Zzz…" } else { HELLO }, "Hmm…");
        };
        buddy.draw(&self.canvas, left, critter, mood, point, self.media.playing, ink, opacity);
        let remark = remark.map(|remark| if remark == clawd::CRAB_LINE { "*happy noises*" } else { remark });
        let remark = self.cast.trouble.as_deref().filter(|_| self.cast.tells).or(remark);
        let idle = match &self.cast.trouble {
            Some(trouble) => trouble,
            None if is_asleep => &buddy.asleep,
            None => &buddy.hello,
        };
        (remark, idle, &buddy.thinking)
    }

    pub fn press_cast(&mut self, part: Part, _x: f32) {
        match part {
            Part::Buddy => self.cast.critter.poke(self.busy()),
        }
    }

    pub fn put_down(&mut self) -> bool {
        let is_held = self.is_cast_held();
        self.cast.critter.release();
        is_held
    }

    pub fn is_cast_held(&self) -> bool {
        self.cast.critter.is_held()
    }

    pub fn carries_someone(&mut self, x: f32, y: f32, button_down: bool) -> bool {
        if !button_down || !self.animations || self.pressed != Some(Command::Cast(Part::Buddy)) {
            self.put_down();
            return false;
        }
        let (from_x, from_y) = self.pressed_at;
        if !self.is_cast_held() && (x - from_x).hypot(y - from_y) < DRAG_START * self.canvas.scale() {
            return false;
        }
        let (x, y) = self.panel_point(x, y);
        // The head of a tall one stays on the island.
        let top = self.cast.buddy.as_ref().map_or(0.0, |buddy| buddy.tall() - 37.0);
        self.cast.critter.hold(x, y.max(top));
        true
    }

    pub fn may_pull(&self, _x: f32, _y: f32) -> bool {
        false
    }

    pub fn grabs(&mut self, _x: f32, _y: f32) -> bool {
        self.pressed == Some(Command::Cast(Part::Buddy))
    }

    pub fn cast_scrolls(&mut self, _notches: f32) -> bool {
        let is_on = self.animations && self.hovered == Some(Command::Cast(Part::Buddy));
        if is_on {
            self.cast.critter.flip();
        }
        is_on
    }

    pub fn cast_spot_at(&self, x: f32, y: f32) -> Option<Command> {
        let area = self.cast.buddy.as_ref().map_or(clawd::AREA, Buddy::area);
        (self.is_cast_lively() && area.contains(x, y)).then_some(Command::Cast(Part::Buddy))
    }

    pub fn cast_page_words(&self, page: Page) -> String {
        match page {}
    }

    pub fn cast_page_at(&self, page: Page, _x: f32, _y: f32) -> Option<Command> {
        match page {}
    }

    pub fn draw_cast_page(&self, page: Page, _left: f32, _opacity: f32) {
        match page {}
    }

    pub fn grip_under(&self, _x: f32, _y: f32) -> Option<Command> {
        None
    }

    pub fn who_waits_at(&self, _x: f32, _y: f32) -> Option<Command> {
        None
    }

    pub fn who_is_at(&self, _x: f32, _y: f32) -> Option<Command> {
        None
    }

    pub fn is_glass_covered(&self) -> bool {
        false
    }

    pub fn is_chat_empty(&self) -> bool {
        false
    }

    pub fn pulls(&mut self, _x: f32, _y: f32, _button_down: bool) -> bool {
        false
    }

    pub fn let_go_of_record(&mut self) -> bool {
        false
    }

    pub fn cast_slides(&mut self, _step: f32) -> bool {
        false
    }

    pub fn company_ticks(&mut self) -> bool {
        false
    }

    pub fn company_width(&self) -> Option<f32> {
        None
    }

    pub fn room_covers(&self, _left: f32, _width: f32, _height: f32, _open: f32) -> Option<[Option<Cover<'_>>; 2]> {
        None
    }
}
