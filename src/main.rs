#![windows_subsystem = "windows"]
// shortcut: hides the few helpers only the cast needs, remove it when Vibeland gets its own copy.
#![cfg_attr(not(feature = "cast"), allow(dead_code))]

mod account;
mod activity;
mod agent;
mod artwork;
#[cfg(not(feature = "cast"))]
mod buddy;
mod canvas;
#[cfg(feature = "cast")]
mod cast;
#[cfg(not(feature = "cast"))]
#[path = "bare.rs"]
mod cast;
mod catcher;
mod claude;
mod clawd;
mod discord;
mod editor;
mod emoji;
mod film;
mod glass;
mod health;
mod landing;
mod media;
mod motion;
mod options;
mod packer;
mod pixels;
mod playlist;
mod recorder;
mod screen;
mod settings;
mod shelf;
mod shrinker;
mod update;
mod volume;

use std::f32::consts::TAU;
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::ops::Range;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Sender, channel};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use artwork::Artwork;
use cast::Cast;
use canvas::{Align, Canvas, Picture, Rect, fade, mix_color};
use agent::Agent;
use claude::News;
use clawd::Busy;
use discord::{EMOJI_ADDRESS, Person, Ping, Request, VOICE, Voice};
use glass::{FROST, LiveGlass, Pane, live_tone};
use media::{CURRENT, Command, Snapshot};
use motion::{Spring, mix};
use screen::{
    FRONT_CHANGED, FRONT_MOVED, FrontWatcher, Presence, WheelCatcher, bring_up, clicked_since_last_check,
    is_button_held, let_clicks_through, only_wallpaper_behind, pointer, pointer_is_showing, stay_on_top,
    wanted_presence,
};
use catcher::Catch;
use health::Health;
use editor::{Editor, Grip};
use packer::{POCKETS, Pocket, pocket_at};
use landing::Landing;
use options::Options;
use shelf::{Icon, NEW_FILES, SHELF_CHANGED, SHELF_DRAG, Shelf};
use recorder::Recorder;
use volume::{AppVolume, DISCORD};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::System::Power::{POWERBROADCAST_SETTING, RegisterPowerSettingNotification};
use windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, TerminateProcess};
use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_NOREPEAT, RegisterHotKey, ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
    UnregisterHotKey, VK_F10,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, Result, w};

const MARGIN: f32 = 32.0;
const PANEL_WIDTH: f32 = 380.0;
const PANEL_HEIGHT: f32 = 186.0;
const TILE_SIZE: f32 = 24.0;
const COVER_SIZE: f32 = 228.0;
const COLUMN_X: f32 = 60.0;
const COLUMN_WIDTH: f32 = PANEL_WIDTH - 2.0 * COLUMN_X;
const PLAY_Y: f32 = 117.0;
const VOLUME_Y: f32 = 150.0;
const PROGRESS_Y: f32 = 87.0;
const PROGRESS_X: f32 = COLUMN_X + 36.0;
const PROGRESS_WIDTH: f32 = PANEL_WIDTH - 2.0 * PROGRESS_X;
const TITLE_AREA: Rect = Rect::new(COLUMN_X, 20.0, COLUMN_WIDTH, 28.0);
const TITLE_SIZE: f32 = 18.0;
const TITLE_SPEED: f32 = 45.0;
const TITLE_PAUSE: f32 = 0.6;
const LOGO: (f32, f32) = (PANEL_WIDTH - 25.0, 22.0);
// Left of the round icon, on an island that has a page for its settings.
const GEAR_ROOM: f32 = if cast::HAS_SETTINGS { 26.0 } else { 0.0 };
const LOGO_RADIUS: f32 = 9.0;
const CLAUDE_RAYS: usize = 11;
const DARK_SIDE: f32 = 119.0;
const CONTROL_GAP: f32 = 48.0;
const VOLUME_WIDTH: f32 = 156.0;
const CANVAS_WIDTH: f32 = PANEL_WIDTH + 2.0 * MARGIN;
const CANVAS_HEIGHT: f32 = PANEL_HEIGHT + 40.0;
const COMPACT_HEIGHT: f32 = 36.0;
const OPEN_CORNER: f32 = 34.0;
const FLARE: f32 = 14.0;
const SLANT: f32 = 5.0;
const SAFE_ZONE: f32 = 20.0;
const LIGHT_UP: f32 = 4.0;
const STRIP_WIDTH: f32 = 110.0;
const STRIP_HEIGHT: f32 = 5.0;

const CONTROLS_Y: f32 = 153.0;
const BAR_THICKNESS: f32 = 4.0;
const BAR_FOCUSED: f32 = 6.0;
const CONTROLS: [Command; 5] =
    [Command::Shuffle, Command::Previous, Command::Toggle, Command::Next, Command::Add];
const VOICE_CONTROLS: [Command; 3] = [Command::Mute, Command::Deafen, Command::Leave];
const VOICE_RADIUS: f32 = 19.0;
const PEOPLE_Y: f32 = 87.0;
const PING_LINE: Rect = Rect::new(22.0, 32.0, PANEL_WIDTH - 64.0, 22.0);
const PING_AREA: Rect = Rect::new(22.0, 62.0, PANEL_WIDTH - 44.0, 72.0);
const PING_NAME_WIDTH: f32 = 120.0;
const PING_BOX: (f32, f32) = (300.0, 56.0);
const PEOPLE_X: f32 = 41.0;
const PEOPLE_GAP: f32 = 58.0;
const PEOPLE_SHOWN: usize = 6;
const FACE_RADIUS: f32 = 18.0;
const SMALL_FACE: f32 = 11.0;
const SMALL_FACE_GAP: f32 = 28.0;
const PEOPLE_COLORS: [u32; 5] = [0x5865F2, 0xC2578F, 0x3B8F6B, 0xB9722D, 0x7A5CC0];
// Open, with nothing playing.
const EMPTY_SIZE: (f32, f32) = (230.0, 64.0);
const DOTS_Y: f32 = 179.0;
const DOTS_GAP: f32 = 10.0;
// The loft is not one of them: a drag down from the top opens it.
const TABS: [Tab; 5] = [Tab::Music, Tab::Discord, Tab::Claude, Tab::Shelf, Tab::Clips];
const CLIP_CONTROLS: [Command; 3] = [Command::Record, Command::LastSeconds, Command::Microphone];
const CLIPS_SHOWN: usize = 4;
const CLIP_ROW: Rect = Rect::new(22.0, 60.0, 342.0, 62.0);
const CLIP_GAP: f32 = 86.0;
const CLIP_SIZE: (f32, f32) = (78.0, 44.0);
// In the corner of a clip.
const CLIP_CROSS: (f32, f32) = (CLIP_SIZE.0 - 9.0, 9.0);
const CLIP_EDIT: (f32, f32) = (9.0, 9.0);
// The next clip slides under the pointer, so a double click may not remove two.
const REMOVE_PAUSE: Duration = Duration::from_millis(800);
// On the corner of the button that winds back.
const KEEP_CROSS: (f32, f32) = (104.0, CONTROLS_Y - 13.0);
const SAVED_TIME: Duration = Duration::from_secs(10);
const CLIP_NEWS_TIME: Duration = Duration::from_secs(3);
const SAVE_KEY: i32 = 1;
const FILE_Y: f32 = 94.0;
const NOTES_SPOT: (f32, f32) = (LOGO.0 - 51.0, LOGO.1);
const NOTES_ACROSS: usize = 2;
const NOTES_DOWN: usize = catcher::MOST_NOTES / NOTES_ACROSS;
const PAGE_AREA: Rect = Rect::new(20.0, 58.0, PANEL_WIDTH - 40.0, 96.0);
// Takes the last place in the row of files.
const ZIP_BUTTON: Rect = Rect::new(PEOPLE_X + PEOPLE_GAP * (PEOPLE_SHOWN - 1) as f32 - 25.0, FILE_Y - 25.0, 50.0, 66.0);
const STICKY: u32 = 0xFFE27A;
const BANDAGE_AREA: Rect = Rect::new(2.0, 0.0, 20.0, 20.0);
const FILE_SIZE: f32 = 40.0;
const NAME_WIDTH: f32 = 170.0;
const DRAG_START: f32 = 4.0;
// A file from the shelf that is dropped closer than this was only a clumsy click.
const SLIP: f32 = 24.0;
const PERSON_VOLUME_STEP: f32 = 5.0;
const LOUDEST_PERSON: f32 = 200.0;
const PERSON_VOLUME_TIME: Duration = Duration::from_millis(1200);
const RING_RADIUS: f32 = 21.0;
const TURN_PAUSE: Duration = Duration::from_millis(200);
const ANSWER_AREA: Rect = Rect::new(86.0, 41.0, 256.0, 80.0);
// With nobody next to it.
const WIDE_ANSWER_AREA: Rect = Rect::new(30.0, 41.0, 312.0, 80.0);
const ANSWER_LINE: f32 = 17.0;
const LONGEST_BUBBLE: f32 = 226.0;
const LETTERS_PER_SECOND: f32 = 150.0;
const ANSWER_SIZE: f32 = 13.0;
const SCROLL_STEP: f32 = 34.0;
const ASK_BOX: Rect = Rect::new(20.0, 131.0, PANEL_WIDTH - 40.0, 32.0);
const LONGEST_QUESTION: usize = 2000;
const LONGEST_NAME: usize = 80;
const DRAFT_SHOWN: usize = 80;
const BACKSPACE: u16 = 8;
const ENTER: u16 = 13;
const PASTE: u16 = 22;
const ESCAPE: u16 = 27;
const SPACE: u16 = 32;
const DELETE: u16 = 127;
const VOLUME_STEP: f32 = 0.02;

const LEFT_BUTTON: usize = 1;
const CONTROL_KEY: usize = 8;
const MEDIA_CHANGED: u32 = WM_APP;
const PLAYLIST_CHANGED: u32 = WM_APP + 3;
const VOICE_CHANGED: u32 = WM_APP + 4;
const FACES_CHANGED: u32 = WM_APP + 5;
const CLAUDE_ANSWERED: u32 = WM_APP + 6;
const PLAYING_TIMER: usize = 1;
const GUARD_TIMER: usize = 2;
const GLASS_TIMER: usize = 3;
const LIVELY_TIMER: usize = 4;
const HEALTH_TIMER: usize = 5;
const PING_TIMER: usize = 6;
// How long the closed island shows a new ping.
const PING_TIME_MS: u32 = 5000;
const HEALTH_INTERVAL_MS: u32 = 10_000;
// How long until a recorder that broke is tried again.
const MEND_TIME: Duration = Duration::from_secs(60);
const LIVELY_INTERVAL_MS: u32 = 33;
const COMPANY_INTERVAL_MS: u32 = 250;
const GLASS_INTERVAL_MS: u32 = 33;
const MOVING_LOOK: Duration = Duration::from_millis(250);
const GUARD_INTERVAL_MS: u32 = 100;
const CHAT_MEMORY: Duration = Duration::from_secs(600);
const REMEMBERED: usize = 5;
const STILL_AFTER: Duration = Duration::from_secs(1);
const STILL_CHECK: Duration = Duration::from_millis(150);
const RETURN_DELAY: Duration = Duration::from_millis(700);
const UNTUCK_DELAY: Duration = Duration::from_millis(150);
const TINY_TIME: Duration = Duration::from_secs(10);
const CLOSE_GUARD_INTERVAL_MS: u32 = 15;
const CLOSE_TO_TOP: f32 = 60.0;
const HOVER_TIME: Duration = Duration::from_millis(250);
const SETTLE_CHECKS: u32 = 10;

const WHITE: u32 = 0xFFFFFF;
const RED: u32 = 0xE5484D;
// Red that can be read as text on dark and on light glass.
const RED_TEXT: (u32, u32) = (0xFF8085, 0xB0141E);
const GREEN: u32 = 0x3BD16F;
const ORANGE: u32 = 0xF2803C;
const DARK: u32 = 0x16161A;
const LIGHT: u32 = 0xF6F6F8;
const BRIGHT: f32 = 0.5;
const DIM: f32 = 0.38;
const PURPLE: u32 = 0xB79AD6;
const PURPLE_TILE: u32 = 0x6F4F93;

const TEXT: &str = "Segoe UI";
const BOLD: &str = "Segoe UI Semibold";
const ICONS: &str = "Segoe MDL2 Assets";

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Loft,
    Music,
    Discord,
    Claude,
    Shelf,
    Clips,
    // Like the loft it is not in the row, and leads back to where it was opened.
}

impl Tab {
    fn name(self) -> &'static str {
        match self {
            Tab::Loft => "Loft",
            Tab::Music => "Music",
            Tab::Discord => "Discord",
            Tab::Claude => cast::ASK_TAB,
            Tab::Shelf => "Shelf",
            Tab::Clips => "Clips",
        }
    }
}

#[derive(Default)]
struct Chat {
    typing: bool,
    came_from: HWND,
    draft: Vec<u16>,
    asked: u32,
    question: String,
    answer: String,
    thinking: bool,
    since: Option<Instant>,
    scroll: f32,
    past: Vec<(String, String)>,
    answered_at: Option<Instant>,
}

impl Chat {
    fn seconds(&self) -> f32 {
        self.since.map_or(f32::MAX, |since| since.elapsed().as_secs_f32())
    }

    fn said(&self) -> &str {
        let letters = (self.seconds() * LETTERS_PER_SECOND) as usize;
        let end = self.answer.char_indices().nth(letters).map_or(self.answer.len(), |(end, _)| end);
        &self.answer[..end]
    }

    fn recall(&mut self) -> &[(String, String)] {
        if self.answered_at.is_some_and(|answered| answered.elapsed() > CHAT_MEMORY) {
            self.past.clear();
        }
        &self.past
    }

    fn remember(&mut self, answer: String) {
        self.past.push((self.question.clone(), answer));
        if self.past.len() > REMEMBERED {
            self.past.remove(0);
        }
        self.answered_at = Some(Instant::now());
    }

    fn is_talking(&self) -> bool {
        !self.thinking && self.said().len() < self.answer.len()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Adding {
    Ready,
    Busy,
    Added,
    Failed,
}

// A picture, where it goes and how much of it shows.
type Cover<'a> = (&'a Picture, Rect, f32);

struct App {
    cast: Cast,
    window: HWND,
    canvas: Canvas,
    commands: Sender<Command>,
    requests: Sender<Request>,
    voice: Voice,
    faces: HashMap<String, Option<Picture>>,
    first_person: usize,
    reading_ping: bool,
    read_ping: Option<Instant>,
    // A new ping turns the closed island into a small box for a moment.
    is_pinged: bool,
    ping_box: Spring,
    person_volume: Option<(String, f32, Instant)>,
    ring_level: Spring,
    ring_shown: Spring,
    shelf: Shelf,
    icons: HashMap<String, Option<Picture>>,
    recorder: Recorder,
    clips: Vec<String>,
    clip_lengths: HashMap<String, f64>,
    clip_times: HashMap<String, SystemTime>,
    first_clip: usize,
    clip_news: Option<(&'static str, Instant)>,
    clip_news_is: Told,
    clip_removed: Option<Instant>,
    editor: Option<Editor>,
    recording_since: Option<Instant>,
    has_save_key: bool,
    saves_last: bool,
    wants_last: bool,
    broke_at: Option<Instant>,
    screen_is_on: bool,
    // Where a tab that is not in the row leads back to.
    came_from: Tab,
    options: Options,
    // The newest clip jumping into the row.
    clip_pop: Spring,
    landing: Option<Landing>,
    saved_at: Option<Instant>,
    // Discord is asked often enough to see who is talking.
    watches_call: bool,
    first_file: usize,
    pressed_at: (f32, f32),
    carrying: bool,
    // Where the file that is dragged from the shelf was picked up.
    lifted_at: Option<(f32, f32)>,
    page: Page,
    notes: Vec<String>,
    news: Option<String>,
    packing: usize,
    // On the shelf like the rest, until the zip button is pressed.
    to_zip: Vec<String>,
    // The zip whose name is being typed, and what is typed so far.
    renaming: Option<(String, Vec<u16>)>,
    health: Health,
    trouble: Option<String>,
    tab: Tab,
    turn: Spring,
    turned_at: Instant,
    chat: Chat,
    front: FrontWatcher,
    presence: Presence,
    calmer_since: Option<Instant>,
    hover_since: Option<Instant>,
    close_guard: bool,
    tiny_since: Option<Instant>,
    // A middle click keeps the small island out, over games too, until the pointer comes back to it.
    pinned: bool,
    dismissed: bool,
    settle_checks: u32,
    media: Snapshot,
    artwork: Option<Artwork>,
    live_glass: Option<LiveGlass>,
    glass_on: bool,
    over_wallpaper: bool,
    ink: Spring,
    looked_at: Instant,
    changed_at: Instant,
    volume: Option<AppVolume>,
    call_volume: Option<AppVolume>,
    accent: u32,
    previous_accent: u32,
    expanded: bool,
    hovered: Option<Command>,
    pressed: Option<Command>,
    dragging: bool,
    seeking: Option<f32>,
    reading: Option<Instant>,
    slide: Spring,
    direction: f32,
    skipped: f32,
    previous_title: String,
    previous_artist: String,
    previous_artwork: Option<Artwork>,
    animations: bool,
    moving: bool,
    last_frame: Instant,
    width: Spring,
    height: Spring,
    open: Spring,
    live: Spring,
    arrival: Spring,
    clear: Spring,
    base: u32,
    wheel: Option<WheelCatcher>,
    slider_focus: Spring,
    seek_focus: Spring,
    logo_focus: Spring,
    button_focus: [Spring; 5],
    adding: Adding,
    adding_title: String,
    note: Option<String>,
    bars: [f32; 4],
    loudest: f32,
    beat: f32,
}

static NEW_FACES: Mutex<Vec<(String, Vec<u8>)>> = Mutex::new(Vec::new());
static NEW_ICONS: Mutex<Vec<(String, Icon)>> = Mutex::new(Vec::new());

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn clock(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn title_shift(seconds: f32, extra: f32) -> f32 {
    let travel = extra / TITLE_SPEED;
    let along = seconds % (2.0 * (travel + TITLE_PAUSE));
    let there = (along - TITLE_PAUSE).clamp(0.0, travel);
    let back = (along - travel - 2.0 * TITLE_PAUSE).max(0.0);
    (there - back) * TITLE_SPEED
}

fn progress_at(x: f32) -> f32 {
    ((x - PROGRESS_X) / PROGRESS_WIDTH).clamp(0.0, 1.0)
}

// The Discord thread keeps sending its latest ping, also after it was read here.
fn unread(ping: Option<Ping>, read: Option<Instant>) -> Option<Ping> {
    ping.filter(|ping| Some(ping.at) != read)
}

fn ago(seconds: u64) -> String {
    match seconds / 60 {
        0 => "now".into(),
        minutes @ 1..60 => format!("{minutes}m"),
        minutes @ 60..1440 => format!("{}h", minutes / 60),
        minutes => format!("{}d", minutes / 1440),
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Page {
    #[default]
    Files,
    Cast(cast::Page),
    Notes,
    Note(usize),
}

fn page_cell(spot: usize, across: usize, rows: usize) -> Rect {
    let (wide, tall) = (PAGE_AREA.w / across as f32, PAGE_AREA.h / rows as f32);
    let (column, row) = ((spot % across) as f32, (spot / across) as f32);
    Rect::new(PAGE_AREA.x + column * wide + 2.0, PAGE_AREA.y + row * tall + 2.0, wide - 4.0, tall - 4.0)
}

fn cross_spot(spot: usize) -> (f32, f32) {
    (PEOPLE_X + PEOPLE_GAP * spot as f32 + 19.0, FILE_Y - 19.0)
}

fn open_link(link: &str) {
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(link), None, None, SW_SHOWNORMAL) };
}

fn near((spot_x, spot_y): (f32, f32), x: f32, y: f32) -> bool {
    (x - spot_x).hypot(y - spot_y) < 12.0
}

fn edit(draft: &mut Vec<u16>, letter: u16, longest: usize) {
    match letter {
        BACKSPACE => {
            if draft.pop().is_some_and(|last| (0xDC00..0xE000).contains(&last)) {
                draft.pop();
            }
        }
        PASTE => draft.extend(claude::pasted().into_iter().map(|letter| letter.max(SPACE))),
        SPACE.. if letter != DELETE => draft.push(letter),
        _ => {}
    }
    draft.truncate(longest);
}

// How news about clips is told.
#[derive(Clone, Copy, PartialEq)]
enum Told {
    Plainly,
    Copied,
    Failed,
    // The copy button does nothing until it is gone.
    CopyFailed,
}

// What the cast may want to know about, as it happens.
enum Moment<'a> {
    Opened,
    Resized,
    Pinned,
    TurnsAway,
    // Files on the way into and out of the shelf.
    Caught(String),
    Made(&'a [String]),
    Shelved,
    Packs(Pocket, &'a [String]),
    Boxed(&'a str),
    Kept(usize),
    Lifts,
    Taken(&'a str),
    Removed(&'a str),
    // Songs.
    Played { is_new: bool },
    NewSong,
    Added,
    Shuffled,
    Skipped(f32),
    // The call.
    Pinged,
    Joined,
    Left,
    FullCall,
    OtherCall,
    // From one volume to another, in percent.
    Heard(f32, f32),
    Typed,
    Asked,
    Answered,
    // Clips.
    Filmed { is_last: bool },
    Trimmed,
    CutFailed,
    ClipRemoved,
}

fn people_shown(count: usize, first: usize, places: usize) -> Range<usize> {
    if count <= places {
        return 0..count;
    }
    let first = if first < count { first } else { 0 };
    first..count.min(first + places - 1)
}

fn animations_enabled() -> bool {
    let mut enabled = BOOL(1);
    let _ = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut enabled).cast()),
            Default::default(),
        )
    };
    enabled.as_bool()
}

impl App {
    fn has_track(&self) -> bool {
        !self.media.title.trim().is_empty()
    }

    fn has_slider(&self) -> bool {
        self.has_track() && self.volume.is_some()
    }

    fn controls(&self) -> &'static [Command] {
        match self.tab {
            Tab::Music => {}
            Tab::Discord => return &VOICE_CONTROLS[..if self.voice.call.is_some() { 3 } else { 2 }],
            Tab::Clips if self.editing().is_some() => return &editor::CONTROLS,
            Tab::Clips => return &CLIP_CONTROLS,
            Tab::Claude | Tab::Shelf | Tab::Loft => return &[],
        }
        let first = if self.media.shuffled.is_some() { 0 } else { 1 };
        let end = if self.has_slider() && playlist::is_set_up() && !self.media.is_elsewhere() { 5 } else { 4 };
        &CONTROLS[first..end]
    }

    fn control_spot(&self, index: usize) -> (f32, f32, f32) {
        let y = if self.has_slider() { PLAY_Y } else { PLAY_Y + 14.0 };
        let command = self.controls()[index];
        if self.editing().is_some() {
            let (x, y) = editor::SPOTS[index];
            return (x, y, 15.5);
        }
        match CONTROLS.iter().position(|control| *control == command) {
            Some(place) => (COLUMN_X + COLUMN_WIDTH / 2.0 + CONTROL_GAP * (place as f32 - 2.0), y, 16.5),
            _ => (41.0 + 50.0 * index as f32, CONTROLS_Y, VOICE_RADIUS + 3.0),
        }
    }

    fn slider_spot(&self) -> (f32, f32, f32) {
        match self.tab {
            Tab::Music => ((PANEL_WIDTH - VOLUME_WIDTH) / 2.0 + 12.0, VOLUME_Y, VOLUME_WIDTH),
            _ => (200.0, CONTROLS_Y, cast::CALL_VOLUME_WIDTH),
        }
    }

    fn panel_point(&self, x: f32, y: f32) -> (f32, f32) {
        let scale = self.canvas.scale();
        (x / scale - (CANVAS_WIDTH - self.width.target) / 2.0, y / scale)
    }

    fn control_at(&self, x: f32, y: f32) -> Option<Command> {
        if let Some(command) = self.grip_under(x, y) {
            return Some(command);
        }
        if self.expanded && self.on_gear(x, y) {
            return Some(Command::Settings);
        }
        if !self.expanded || (self.tab == Tab::Music && !self.has_track()) {
            return self.dot_at(x, y).map(Command::Show).or_else(|| self.who_waits_at(x, y)).filter(|_| self.expanded);
        }
        if let Some(command) = self.editing().and_then(|editor| editor.control_at(x, y)) {
            return Some(command);
        }
        // Whoever stands on the dots can still be clicked above them.
        if let Some(tab) = self.dot_at(x, y) {
            return Some(Command::Show(tab));
        }
        if self.tab == Tab::Clips && self.editing().is_none() && self.recorder.keeps && (x - KEEP_CROSS.0).hypot(y - KEEP_CROSS.1) < 9.0 {
            return Some(Command::StopKeeping);
        }
        (0..self.controls().len())
            .find(|&index| {
                let (middle_x, middle_y, reach) = self.control_spot(index);
                (x - middle_x).abs() < reach && (y - middle_y).abs() < reach
            })
            .map(|index| self.controls()[index])
            .or_else(|| (self.trouble.is_some() && BANDAGE_AREA.contains(x, y)).then_some(Command::Bandage))
            // Faces and pings win over whoever flies past them.
            .or_else(|| self.arrow_spot().is_some_and(|spot| near(spot, x, y)).then_some(Command::ToPing))
            .or_else(|| self.person_at(x, y))
            .or_else(|| (self.tab == Tab::Discord && self.on_ping(x, y)).then_some(Command::Pings))
            .or_else(|| self.who_is_at(x, y))
            .or_else(|| self.on_open_ping(x, y).then_some(Command::Pings))
            .or_else(|| self.on_progress(x, y).then_some(Command::Seek(0.0)))
            .or_else(|| self.on_logo(x, y).then_some(Command::Open))
            .or_else(|| (self.is_away() && self.title_spot().contains(x, y)).then_some(Command::Home))
            .or_else(|| match self.tab {
                Tab::Shelf if !self.notes.is_empty() && near(NOTES_SPOT, x, y) => Some(Command::Notes),
                Tab::Shelf if self.shows_zip() && ZIP_BUTTON.contains(x, y) => Some(Command::Zip),
                Tab::Shelf if let Some(command) = self.cast_spot_at(x, y) => Some(command),
                Tab::Shelf if self.page != Page::Files => self.on_page(x, y),
                Tab::Shelf => self.file_at(x, y),
                Tab::Clips if self.editing().is_none() => self.clip_at(x, y),
                Tab::Claude if ASK_BOX.contains(x, y) => Some(Command::Ask),
                Tab::Claude | Tab::Loft => self.cast_spot_at(x, y),
                _ => None,
            })
    }

    // Somewhere inside a tab, so its title leads back to the start of it.
    fn is_away(&self) -> bool {
        match self.tab {
            Tab::Shelf => self.page != Page::Files || people_shown(self.shelf.files.len(), self.first_file, self.file_places()).start > 0,
            Tab::Clips => self.editing().is_some() || self.is_paging_clips(),
            Tab::Discord => self.shows_ping_in_call() || people_shown(self.people().len(), self.first_person, PEOPLE_SHOWN).start > 0,
            _ => false,
        }
    }

    fn is_paging_clips(&self) -> bool {
        people_shown(self.clips.len(), self.first_clip, CLIPS_SHOWN).start > 0
    }

    fn go_home(&mut self) {
        // From a clip back to where it was picked, and only then to the newest ones.
        if self.editor.take().is_none() {
            self.first_clip = 0;
        }
        self.page = Page::Files;
        self.first_file = 0;
        self.first_person = 0;
        if self.reading_ping {
            self.mark_ping_read();
        }
        self.shelf_changed();
    }

    fn title(&self) -> &str {
        match (self.tab, self.page) {
            (Tab::Discord, _) => self.voice.call.as_ref().map(|call| call.name.as_str()).filter(|name| !name.is_empty()).unwrap_or("Discord"),
            (Tab::Clips, _) if self.editing().is_some() => "\u{2190} Edit clip",
            (Tab::Clips, _) if self.is_paging_clips() => "\u{2190} Clips",
            (Tab::Clips, _) => "Clips",
            (Tab::Shelf, Page::Files) => "Shelf",
            (Tab::Shelf, Page::Notes) => "Sticky notes",
            (Tab::Shelf, Page::Note(_)) => "Sticky note",
            (Tab::Shelf, Page::Cast(page)) => page.title(),
            _ => settings::now().agent.name(),
        }
    }

    fn title_spot(&self) -> Rect {
        let width = self.canvas.measure(self.title(), BOLD, 17.0, PANEL_WIDTH - 90.0 - GEAR_ROOM).0;
        Rect::new(15.0, 9.0, width + 14.0, 25.0)
    }

    fn draw_heading(&self, left: f32, opacity: f32) {
        if self.hovered == Some(Command::Home) && self.is_away() {
            let spot = self.title_spot();
            self.canvas.fill(Rect { x: left + spot.x, ..spot }, 8.0, self.ink(0.16 * opacity));
        }
        let icons = if self.tab == Tab::Shelf { 90.0 } else { 64.0 + GEAR_ROOM };
        let line = Rect::new(left + 22.0, 9.0, PANEL_WIDTH - icons, 26.0);
        self.canvas.text(self.title(), BOLD, 17.0, self.ink(opacity), line, Align::Left);
    }

    fn asks_for_pings(&self) -> bool {
        self.voice.ready && self.voice.call.is_none() && !self.voice.shares_pings && self.voice.ping.is_none()
    }

    // Next to the ping, wherever that is showing.
    fn arrow_spot(&self) -> Option<(f32, f32)> {
        self.voice.ping.as_ref().filter(|_| self.tab == Tab::Discord)?.link.as_ref()?;
        let is_line = self.voice.call.is_some() && !self.reading_ping;
        Some((LOGO.0, if is_line { PING_LINE.y + 11.0 } else { PING_AREA.y + 9.0 }))
    }

    fn on_ping(&self, x: f32, y: f32) -> bool {
        let line = self.voice.call.is_some() && self.voice.ping.is_some() && PING_LINE.contains(x, y);
        line || (self.asks_for_pings() || self.shows_ping_in_call()) && PING_AREA.contains(x, y)
    }

    // Outside a call the whole message shows, and a click marks it as read.
    fn on_open_ping(&self, x: f32, y: f32) -> bool {
        let shows = self.tab == Tab::Discord && self.voice.call.is_none() && self.voice.ping.is_some();
        shows && PING_AREA.contains(x, y)
    }

    fn mark_ping_read(&mut self) {
        self.reading_ping = false;
        if let Some(ping) = self.voice.ping.take() {
            self.read_ping = Some(ping.at);
        }
    }

    fn shows_ping_box(&self) -> bool {
        self.is_pinged && self.voice.ping.is_some() && !self.expanded && !self.is_hidden() && !self.is_strip()
    }

    fn show_ping_box(&mut self) {
        if self.expanded {
            return;
        }
        self.is_pinged = true;
        unsafe { SetTimer(Some(self.window), PING_TIMER, PING_TIME_MS, None) };
        // It grew under the pointer, which was there for something else.
        let (x, y) = self.pointer_spot();
        if x <= PING_BOX.0 / 2.0 && (0.0..=PING_BOX.1).contains(&y) {
            self.dismissed = true;
            unsafe { SetTimer(Some(self.window), GUARD_TIMER, GUARD_INTERVAL_MS, None) };
        }
    }

    fn end_ping_box(&mut self) {
        let _ = unsafe { KillTimer(Some(self.window), PING_TIMER) };
        self.is_pinged = false;
        self.retarget();
        self.update_timer();
    }

    fn shows_ping_in_call(&self) -> bool {
        self.reading_ping && self.voice.call.is_some() && self.voice.ping.is_some()
    }

    fn people(&self) -> &[Person] {
        self.voice.call.as_ref().map_or(&[], |call| &call.people)
    }

    fn shown_people(&self) -> &[Person] {
        let people = self.people();
        &people[people_shown(people.len(), self.first_person, PEOPLE_SHOWN)]
    }

    fn person_at(&self, x: f32, y: f32) -> Option<Command> {
        let row = Rect::new(PEOPLE_X - PEOPLE_GAP / 2.0, PEOPLE_Y - 20.0, PEOPLE_GAP * PEOPLE_SHOWN as f32, 56.0);
        if self.tab != Tab::Discord || self.shows_ping_in_call() || !row.contains(x, y) {
            return None;
        }
        let spot = ((x - row.x) / PEOPLE_GAP) as usize;
        if spot < self.shown_people().len() {
            Some(Command::Person(spot))
        } else {
            (self.people().len() > PEOPLE_SHOWN && spot == PEOPLE_SHOWN - 1).then_some(Command::MorePeople)
        }
    }

    fn shown_files(&self) -> &[String] {
        &self.shelf.files[people_shown(self.shelf.files.len(), self.first_file, self.file_places())]
    }

    fn hovered_file(&self) -> Option<&String> {
        let Some(Command::File(spot)) = self.hovered else {
            return None;
        };
        self.shown_files().get(spot)
    }

    // The zip box takes one place while it has something in it.
    fn file_places(&self) -> usize {
        PEOPLE_SHOWN - !self.to_zip.is_empty() as usize
    }

    fn on_page(&self, x: f32, y: f32) -> Option<Command> {
        if self.page == Page::Notes {
            let spot = (0..self.notes.len()).find(|spot| page_cell(*spot, NOTES_ACROSS, NOTES_DOWN).contains(x, y));
            if let Some(spot) = spot {
                let cell = page_cell(spot, NOTES_ACROSS, NOTES_DOWN);
                let on_cross = x > cell.x + cell.w - 20.0;
                return Some(if on_cross { Command::RemoveNote(spot) } else { Command::Note(spot) });
            }
        }
        if let Page::Note(spot) = self.page {
            return Some(if PAGE_AREA.contains(x, y) { Command::Note(spot) } else { Command::ClosePage });
        }
        if let Page::Cast(page) = self.page {
            return self.cast_page_at(page, x, y);
        }
        Some(Command::ClosePage)
    }

    fn shows_zip(&self) -> bool {
        self.page == Page::Files && !self.carrying && !self.to_zip.is_empty()
    }

    fn pick_for_zip(&mut self, file: String) {
        self.news = None;
        if self.to_zip.contains(&file) {
            self.to_zip.retain(|kept| *kept != file);
        } else {
            self.notice(Moment::Boxed(&file));
            self.to_zip.push(file);
        }
    }

    fn start_packing(&mut self, pocket: Pocket, files: Vec<String>) {
        let doing = if pocket == Pocket::Zip { "Zipping" } else { "Shrinking" };
        self.news = Some(format!("{doing} {}…", packer::count(files.len())));
        self.packing += 1;
        self.notice(Moment::Packs(pocket, &files));
        packer::start(self.window, pocket, files, self.shelf.files.clone());
    }

    fn show_page(&mut self, page: Page) {
        self.page = if self.page == page { Page::Files } else { page };
    }

    // Never opens the island or changes the tab, so it stays out of the way of games.
    fn caught(&mut self) {
        for catch in std::mem::take(&mut *catcher::CATCHES.lock().unwrap()) {
            match catch {
                Catch::Note(note) => {
                    catcher::add_note(&mut self.notes, note);
                    // The open note just moved down the list.
                    if let Page::Note(_) = self.page {
                        self.page = Page::Notes;
                    }
                }
                Catch::Picture(file) => {
                    self.shelf.catch(file.clone());
                    self.notice(Moment::Caught(file));
                }
                Catch::Download(file) => {
                    if settings::now().catches_downloads && is_shown(Tab::Shelf) {
                        self.shelf.download(file.clone());
                        self.notice(Moment::Caught(file));
                    }
                }
                Catch::Made(before, files, news) => {
                    // The smaller one takes the place of the one it was made from.
                    before.iter().filter(|file| !files.contains(file)).for_each(|file| self.shelf.remove(file));
                    self.notice(Moment::Made(&files));
                    self.shelf.add(files);
                    self.news = Some(news);
                    self.packing -= 1;
                }
            }
        }
        self.shelf_changed();
        self.notice(Moment::Shelved);
    }

    fn check_health(&mut self) {
        self.update_keeping();
        // A game gets the whole connection.
        if settings::now().updates && !matches!(self.presence, Presence::Strip | Presence::Hidden) {
            update::look();
        }
        self.health.check();
        // It is told on the shelf.
        let trouble = self.health.trouble().filter(|_| is_shown(Tab::Shelf));
        if trouble != self.trouble {
            self.trouble = trouble;
            self.moving = true;
        }
    }

    fn file_at(&self, x: f32, y: f32) -> Option<Command> {
        let shown = self.shown_files().len();
        let on_cross = |spot: &usize| {
            let (cross_x, cross_y) = cross_spot(*spot);
            (x - cross_x).hypot(y - cross_y) < 9.0
        };
        if let Some(spot) = (0..shown).find(on_cross) {
            return Some(Command::RemoveFile(spot));
        }
        let row = Rect::new(PEOPLE_X - PEOPLE_GAP / 2.0, FILE_Y - 24.0, PEOPLE_GAP * PEOPLE_SHOWN as f32, 66.0);
        let spot = row.contains(x, y).then_some(((x - row.x) / PEOPLE_GAP) as usize)?;
        if spot < shown {
            let on_name = y > FILE_Y + 22.0 && shelf::is_zip(&self.shown_files()[spot]);
            Some(if on_name { Command::RenameFile(spot) } else { Command::File(spot) })
        } else {
            (self.shelf.files.len() > self.file_places() && spot == self.file_places() - 1).then_some(Command::MoreFiles)
        }
    }

    // A file or a note that is being dragged away, and its path or text.
    fn to_take(&mut self, x: f32, y: f32, button_down: bool) -> Option<(Command, String)> {
        let pressed = self.pressed.filter(|pressed| button_down && matches!(pressed, Command::File(_) | Command::RenameFile(_) | Command::Note(_) | Command::Clip(_)))?;
        let (from_x, from_y) = self.pressed_at;
        if (x - from_x).hypot(y - from_y) < DRAG_START * self.canvas.scale() {
            return None;
        }
        self.pressed = None;
        self.lifted_at = matches!(pressed, Command::File(_) | Command::RenameFile(_)).then_some((from_x, from_y));
        let taken = match pressed {
            Command::File(spot) | Command::RenameFile(spot) => self.shown_files().get(spot).cloned(),
            Command::Note(spot) => self.notes.get(spot).cloned(),
            Command::Clip(spot) => self.shown_clips().get(spot).cloned(),
            _ => None,
        }?;
        self.notice(Moment::Lifts);
        Some((pressed, taken))
    }

    // Some text fields refuse a drop, so the note is copied instead and Ctrl+V still works.
    fn dropped_note(&mut self, note: &str, taken: bool) {
        let point = pointer();
        let (x, y) = self.panel_point((point.x - self.screen_left()) as f32, point.y as f32);
        let is_back = Rect::new(0.0, 0.0, PANEL_WIDTH, PANEL_HEIGHT).contains(x, y);
        let is_cancelled = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(ESCAPE as i32) } != 0;
        if !taken && !is_back && !is_cancelled {
            let _ = catcher::copy(self.window, note);
        }
    }

    fn took_file(&mut self, file: &str, taken: bool) {
        if taken && self.tab == Tab::Shelf {
            self.notice(Moment::Taken(file));
            self.shelf.remove(file);
        }
        self.shelf_changed();
        let window = self.window.0 as isize;
        thread::spawn(move || {
            // Explorer finishes a move after the drop returns, so look again for files that left.
            thread::sleep(Duration::from_secs(1));
            let _ = unsafe { PostMessageW(Some(HWND(window as _)), SHELF_CHANGED, WPARAM(0), LPARAM(0)) };
        });
    }

    fn pocket(&self, x: i32, y: i32) -> Pocket {
        let (x, y) = ((x - self.screen_left()) as f32, y as f32);
        if self.lifted_at.is_some_and(|(from_x, from_y)| (x - from_x).hypot(y - from_y) < SLIP * self.canvas.scale()) {
            return Pocket::Hold;
        }
        let (x, y) = self.panel_point(x, y);
        pocket_at(x, y)
    }

    fn file_dragged(&mut self, what: usize, (x, y): (i32, i32)) {
        if !is_shown(Tab::Shelf) {
            NEW_FILES.lock().unwrap().clear();
            return;
        }
        self.carrying = what == shelf::ENTERED;
        self.page = Page::Files;
        self.news = None;
        match what {
            shelf::ENTERED if self.is_hidden() || self.is_strip() => {}
            shelf::ENTERED => {
                self.dismissed = false;
                if !self.expanded {
                    self.expand();
                }
                self.turn_to(Tab::Shelf);
                let_clicks_through(self.window, false);
            }
            shelf::DROPPED => {
                let before = self.shelf.files.len();
                let files = std::mem::take(&mut *NEW_FILES.lock().unwrap());
                let pocket = self.pocket(x, y);
                self.lifted_at = None;
                match pocket {
                    Pocket::Hold => self.shelf.add(files),
                    _ if files.is_empty() => {}
                    Pocket::Zip => {
                        self.notice(Moment::Boxed(&files[0]));
                        self.to_zip.extend(files.clone());
                        self.shelf.add(files);
                    }
                    Pocket::Shrink => self.start_packing(Pocket::Shrink, files),
                }
                if self.shelf.files.len() > before {
                    if pocket == Pocket::Hold {
                        self.notice(Moment::Kept(before));
                    }
                    self.first_file = 0;
                }
                self.shelf_changed();
            }
            shelf::TAKEN_OUT => self.lifted_at = None,
            _ => self.collapse(),
        }
        self.retarget();
    }

    fn shelf_changed(&mut self) {
        self.shelf.forget_missing();
        if self.tab == Tab::Clips {
            self.clips = recorder::clips();
            for clip in self.shown_clips().to_vec() {
                if let Ok(time) = std::fs::metadata(&clip).and_then(|about| about.modified()) {
                    self.clip_times.insert(clip, time);
                }
            }
        }
        for (file, Icon { pixels, width, height, length }) in std::mem::take(&mut *NEW_ICONS.lock().unwrap()) {
            if let Some(length) = length {
                self.clip_lengths.insert(file.clone(), length);
            }
            self.icons.insert(file, Some(Picture::owning(pixels, width, height)));
        }
        self.icons.retain(|file, _| self.shelf.files.contains(file) || self.clips.contains(file));
        self.to_zip = self.shelf.files.iter().filter(|file| self.to_zip.contains(file)).cloned().collect();
        let (mut missing, wide) = match self.tab {
            Tab::Clips => (self.shown_clips().to_vec(), CLIP_SIZE.0),
            _ => (self.shown_files().to_vec(), FILE_SIZE),
        };
        if self.tab == Tab::Clips {
            missing.extend([false, true].into_iter().filter_map(|is_older| self.clip_beside(is_older)));
            self.look_beside();
        }
        missing.retain(|file| !self.icons.contains_key(file));
        self.icons.extend(missing.iter().map(|file| (file.clone(), None)));
        let (window, size) = (self.window.0 as isize, (wide * self.canvas.scale()).ceil() as i32);
        if !missing.is_empty() {
            thread::spawn(move || {
                for file in missing {
                    if let Some(icon) = shelf::icon(&file, size) {
                        NEW_ICONS.lock().unwrap().push((file, icon));
                        let _ = unsafe { PostMessageW(Some(HWND(window as _)), SHELF_CHANGED, WPARAM(0), LPARAM(0)) };
                    }
                }
            });
        }
        self.retarget();
        self.moving = true;
    }

    fn has_older_clips(&self) -> bool {
        people_shown(self.clips.len(), self.first_clip, CLIPS_SHOWN).end < self.clips.len()
    }

    fn shown_clips(&self) -> &[String] {
        &self.clips[people_shown(self.clips.len(), self.first_clip, CLIPS_SHOWN)]
    }

    fn clip_at(&self, x: f32, y: f32) -> Option<Command> {
        // A second click on Copy would open whatever the row brings there.
        if self.landing.as_ref().is_some_and(Landing::is_flying) {
            return None;
        }
        let spot = CLIP_ROW.contains(x, y).then_some(((x - CLIP_ROW.x) / CLIP_GAP) as usize)?;
        match spot {
            spot if spot < self.shown_clips().len() => {
                let (across, down) = (x - CLIP_ROW.x - CLIP_GAP * spot as f32, y - CLIP_ROW.y);
                let on_cross = (across - CLIP_CROSS.0).hypot(down - CLIP_CROSS.1) < 9.0;
                let on_corner = (across - CLIP_EDIT.0).hypot(down - CLIP_EDIT.1) < 9.0;
                Some(match (on_cross, on_corner) {
                    (true, _) => Command::RemoveClip(spot),
                    (_, true) => Command::EditClip(spot),
                    _ => Command::Clip(spot),
                })
            }
            _ => (self.clips.len() > CLIPS_SHOWN && spot == CLIPS_SHOWN - 1).then_some(Command::MoreClips),
        }
    }

    fn editing(&self) -> Option<&Editor> {
        self.editor.as_ref().filter(|_| self.tab == Tab::Clips)
    }

    fn grip_at(&self, x: f32, y: f32) -> Option<Grip> {
        self.editing().filter(|_| self.expanded)?.grip_at(x, y)
    }

    fn edit_clip(&mut self, clip: String) {
        self.land();
        let (Ok(about), Some(length)) = (std::fs::metadata(&clip), self.clip_lengths.get(&clip).copied()) else {
            return self.say_clip_news("Couldn't open that one", Told::Failed);
        };
        let sized = |(wide, tall): (f32, f32)| ((wide * self.canvas.scale()).ceil() as i32, (tall * self.canvas.scale()).ceil() as i32);
        // The clip that was open sends its last picture while it closes.
        self.editor = None;
        film::NEWS.lock().unwrap().retain(|news| !matches!(news, film::News::Frame(..) | film::News::Ended));
        film::open_strip(clip.clone(), length, editor::FRAMES, sized(editor::CELL_SIZE), self.window);
        if !self.shown_clips().contains(&clip) {
            let spot = self.clips.iter().position(|other| *other == clip).unwrap_or(0);
            self.first_clip = spot - spot % (CLIPS_SHOWN - 1);
        }
        self.editor = Some(Editor::new(clip, about.len(), length));
        self.shelf_changed();
        self.open_film();
    }

    fn clip_beside(&self, is_older: bool) -> Option<String> {
        let open = &self.editor.as_ref()?.clip;
        let spot = self.clips.iter().position(|clip| clip == open)?;
        self.clips.get(if is_older { spot + 1 } else { spot.checked_sub(1)? }).cloned()
    }

    // Can't be opened before its length is known.
    fn ready_beside(&self, is_older: bool) -> Option<String> {
        self.clip_beside(is_older).filter(|clip| self.clip_lengths.contains_key(clip))
    }

    fn look_beside(&mut self) {
        let beside = [false, true].map(|is_older| self.ready_beside(is_older).is_some());
        if let Some(editor) = &mut self.editor {
            editor.beside = beside;
        }
    }

    fn remove_open(&mut self) {
        let next = self.ready_beside(true).or_else(|| self.ready_beside(false));
        let Some(editor) = self.editor.take() else {
            return;
        };
        let clip = editor.clip.clone();
        // Windows can't move a clip that is still open.
        drop(editor);
        self.clips.retain(|other| *other != clip);
        recorder::remove(clip, self.window);
        if let Some(next) = next {
            self.edit_clip(next);
        }
    }

    // How long ago.
    fn made(&self, clip: &str) -> Option<String> {
        self.clip_times.get(clip)?.elapsed().ok().map(|since| ago(since.as_secs()))
    }

    // Only while the editor is showing, a player keeps the clip open and takes some memory.
    fn open_film(&mut self) {
        if let Some(editor) = self.editing().filter(|editor| self.expanded && editor.film.is_none()) {
            // Twice as big, so it stays sharp.
            let size = ((editor::SCREEN.w * 2.0 * self.canvas.scale()) as i32, (editor::SCREEN.h * 2.0 * self.canvas.scale()) as i32);
            film::open(editor.clip.clone(), size, self.window);
        }
    }

    fn close_film(&mut self) {
        self.let_go_of_cut();
        if let Some(editor) = &mut self.editor {
            editor.film = None;
        }
    }

    fn copy_cut(&mut self) {
        if self.told(Told::CopyFailed).is_some() {
            return;
        }
        let Some(editor) = self.editor.as_mut().filter(|editor| editor.percent.is_none() && !editor.is_copied()) else {
            return;
        };
        editor.ask();
        if editor.is_untouched() {
            let clip = editor.clip.clone();
            return self.copied(Some(clip), true);
        }
        editor.percent = Some(0);
        if let Some(folder) = packer::made_folder() {
            packer::forget_old(&folder, &self.shelf.files);
        }
        let is_shorter = editor.cut().part.is_some();
        let name = format!("{} cut", packer::stem(&editor.clip));
        film::copy(editor.clip.clone(), name, editor.cut(), editor.bytes() as u64, self.window);
        if is_shorter {
            self.notice(Moment::Trimmed);
        }
    }

    fn copied(&mut self, file: Option<String>, is_open: bool) {
        let bytes = file.as_ref().and_then(|file| std::fs::metadata(file).ok()).map_or(0, |about| about.len());
        let is_big = bytes > shrinker::DISCORD_LIMIT;
        let (said, told) = match &file {
            Some(file) if shelf::copy_file(file) => (if is_big { "Copied, over 20 MB" } else { "Copied" }, Told::Copied),
            Some(_) => ("Couldn't copy it, try again", Told::CopyFailed),
            None => {
                self.notice(Moment::CutFailed);
                ("Can't go that small", Told::CopyFailed)
            }
        };
        if let Some(editor) = self.editor.as_mut().filter(|_| is_open) {
            editor.answer(told == Told::Copied);
        }
        let Some(file) = file.filter(|_| is_open && self.is_done_cutting()) else {
            return self.say_clip_news(said, told);
        };
        self.leave_editor(file);
        self.say_clip_news(if is_big { "Copied, it's over 20 MB though" } else { "Copied, paste it anywhere" }, told);
    }

    // Not when it was changed again while the copy was being made, or left alone in the meantime.
    fn is_done_cutting(&self) -> bool {
        self.expanded && self.editing().is_some_and(|editor| editor.is_copied() && editor.held.is_none())
    }

    fn leave_editor(&mut self, clip: String) {
        let Some(mut editor) = self.editor.take() else {
            return;
        };
        editor.film = None;
        editor.is_playing = false;
        self.hovered = None;
        self.pressed = None;
        if self.animations && self.shown_clips().contains(&clip) {
            let is_new = clip != editor.clip;
            self.landing = Some(Landing { clip, editor, is_new, since: Instant::now() });
        }
        self.retarget();
    }

    // Its last picture stands in until Windows has made a small one.
    fn land(&mut self) {
        if let Some(Landing { clip, editor, .. }) = self.landing.take()
            && let Some(icon @ None) = self.icons.get_mut(&clip)
        {
            *icon = editor.frame;
        }
    }

    fn film_news(&mut self) {
        // Not held any longer: closing a player waits for its last frame, and that one wants in too.
        let waiting = std::mem::take(&mut *film::NEWS.lock().unwrap());
        for news in waiting {
            if let film::News::Copied(clip, file) = news {
                // Another one may be open by now.
                let is_open = self.editor.as_ref().is_some_and(|editor| editor.clip == clip);
                if let Some(editor) = self.editor.as_mut().filter(|_| is_open) {
                    editor.percent = None;
                }
                self.first_clip = 0;
                self.shelf_changed();
                self.copied(file, is_open);
                continue;
            }
            let Some(editor) = &mut self.editor else {
                continue;
            };
            match news {
                film::News::Ready(clip, film) if clip == editor.clip && self.expanded && self.tab == Tab::Clips => {
                    film.seek(editor.head());
                    editor.film = Some(film);
                    if std::mem::take(&mut editor.starts) {
                        editor.play(true);
                    }
                }
                film::News::Strip(clip, pictures) if clip == editor.clip => {
                    editor.strip = pictures.iter().filter_map(|picture| Picture::from_bytes(picture)).collect();
                    for picture in &mut editor.strip {
                        let (wide, tall) = picture.size();
                        let shown = (tall * editor::CELL_SHAPE).min(wide);
                        picture.crop(Rect::new((wide - shown) / 2.0, 0.0, shown, tall));
                    }
                }
                film::News::Frame(pixels, (wide, tall)) => {
                    editor.frame = Some(Picture::owning(pixels, wide, tall));
                    editor.play_on();
                }
                film::News::Ended => editor.stop(),
                // A second try starts over, which nobody needs to see.
                film::News::Percent(percent) => editor.percent = editor.percent.map(|before| before.max(percent.min(99))),
                _ => {}
            }
        }
        if self.expanded && self.editing().is_some() {
            self.draw();
        }
    }

    fn let_go_of_cut(&mut self) {
        if let Some(editor) = &mut self.editor {
            editor.held = None;
            if editor.is_playing {
                editor.play(false);
            }
        }
    }

    // Off is off until the next start, even if it can't be written down.
    fn want_last(&mut self, on: bool) {
        self.wants_last = on;
        self.broke_at = None;
        if settings::change("keep last seconds", if on { "on" } else { "off" }).is_err() {
            self.options.trouble = Some("This only lasts until the next start");
        }
        self.update_keeping();
        self.redraw_options();
    }

    pub fn want_microphone(&mut self, on: bool) {
        self.recorder.use_microphone(on);
        if settings::change("microphone", if on { "on" } else { "off" }).is_err() {
            self.options.trouble = Some("This only lasts until the next start");
        }
        self.redraw_options();
    }

    // Not with the screen off: there is nothing to see, and listening would keep the laptop awake.
    fn update_keeping(&mut self) {
        if self.broke_at.is_some_and(|since| since.elapsed() < MEND_TIME) {
            return;
        }
        let on = self.wants_last && self.screen_is_on && is_shown(Tab::Clips);
        if on != self.recorder.keeps {
            self.keep_last_seconds(on);
            self.draw();
        }
    }

    // The key only belongs to the island while there is something to save.
    fn keep_last_seconds(&mut self, on: bool) {
        self.recorder.keep(on);
        unsafe {
            self.has_save_key = on && RegisterHotKey(Some(self.window), SAVE_KEY, MOD_ALT | MOD_NOREPEAT, VK_F10.0 as u32).is_ok();
            if !on {
                let _ = UnregisterHotKey(Some(self.window), SAVE_KEY);
            }
        }
    }

    fn record(&mut self, on: bool) {
        self.recorder.record(on);
        self.recording_since = on.then(Instant::now);
    }

    fn save_last(&mut self) {
        self.saves_last = true;
        self.recorder.save();
    }

    fn say_clip_news(&mut self, news: &'static str, told: Told) {
        self.clip_news = Some((news, Instant::now()));
        self.clip_news_is = told;
        unsafe { SetTimer(Some(self.window), GUARD_TIMER, GUARD_INTERVAL_MS, None) };
        self.draw();
    }

    fn recorder_news(&mut self) {
        for news in std::mem::take(&mut *recorder::NEWS.lock().unwrap()) {
            let told = match news {
                recorder::News::Saved | recorder::News::Removed => Told::Plainly,
                _ => Told::Failed,
            };
            let said = match news {
                recorder::News::Saved => {
                    // Nothing of the island shows over most games.
                    if self.is_hidden() {
                        let _ = unsafe { PlaySoundW(w!("SystemAsterisk"), None, SND_ALIAS | SND_ASYNC) };
                    }
                    self.land();
                    self.first_clip = 0;
                    self.saved_at = Some(Instant::now());
                    let is_last = std::mem::take(&mut self.saves_last);
                    self.notice(Moment::Filmed { is_last });
                    if self.tab == Tab::Clips {
                        self.clip_pop = Spring::between(0.0, 1.0);
                        self.shelf_changed();
                    }
                    "Saved"
                }
                recorder::News::Removed => {
                    self.hovered = None;
                    self.notice(Moment::ClipRemoved);
                    if self.tab == Tab::Clips {
                        self.shelf_changed();
                    }
                    "It's in the Recycle Bin now"
                }
                recorder::News::NotRemoved => "Couldn't delete it, is it still open?",
                recorder::News::NotSaved => {
                    self.saves_last = false;
                    "That one didn't save, sorry"
                }
                recorder::News::RecordingLost => {
                    self.record(false);
                    "The recording stopped, is the disk full?"
                }
                recorder::News::NoMicrophone => {
                    self.redraw_options();
                    "Couldn't use your microphone"
                }
                recorder::News::NoEncoder => {
                    self.recorder.give_up();
                    self.record(false);
                    self.keep_last_seconds(false);
                    // Off until the next start or the next click, the setting stays as it is.
                    self.wants_last = false;
                    self.options.trouble = Some("This PC has no video encoder to record with");
                    self.redraw_options();
                    "This PC has no video encoder to record with"
                }
                recorder::News::Broken => {
                    // Trying again by itself is not news every time.
                    let is_old = !self.recorder.records && self.broke_at.is_some_and(|since| since.elapsed() < 2 * MEND_TIME);
                    self.broke_at = Some(Instant::now());
                    self.recorder.give_up();
                    self.record(false);
                    self.keep_last_seconds(false);
                    if is_old {
                        continue;
                    }
                    "Couldn't record the screen"
                }
            };
            self.say_clip_news(said, told);
        }
    }

    fn person_level(&self, person: &Person) -> Option<f32> {
        self.person_volume.as_ref().filter(|(id, ..)| *id == person.id).map(|(_, level, _)| *level)
    }

    fn fade_ring(&mut self) {
        let Some((_, _, changed)) = &self.person_volume else {
            return;
        };
        if changed.elapsed() >= PERSON_VOLUME_TIME {
            self.moving |= self.ring_shown.target > 0.0;
            self.ring_shown.target = 0.0;
            if self.ring_shown.value == 0.0 {
                self.person_volume = None;
            }
        }
    }

    fn turn_person_volume(&mut self, spot: usize, notches: f32) {
        let Some(person) = self.shown_people().get(spot).filter(|person| !person.is_me) else {
            return;
        };
        let known = self.person_level(person);
        let before = known.unwrap_or(person.volume);
        let level = (before + notches * PERSON_VOLUME_STEP).clamp(0.0, LOUDEST_PERSON).round();
        let id = person.id.clone();
        if known.is_none() {
            self.ring_level = Spring::between(before / 100.0, 0.0);
            self.ring_shown = Spring::default();
        }
        self.ring_level.target = level / 100.0;
        self.ring_shown.target = 1.0;
        if let Ok(number) = id.parse() {
            let _ = self.requests.send(Request::PersonVolume(number, level as u32));
        }
        self.person_volume = Some((id, level, Instant::now()));
        self.notice(Moment::Heard(before, level));
        self.retarget();
        self.moving = true;
    }

    fn show_more_people(&mut self) {
        self.first_person = people_shown(self.people().len(), self.first_person, PEOPLE_SHOWN).end;
        self.load_faces();
    }

    fn on_slider(&self, x: f32, y: f32) -> bool {
        let (left, middle, width) = self.slider_spot();
        let area = Rect::new(left - 6.0, middle - 11.0, width + 12.0, 22.0);
        self.expanded && self.slider().is_some() && area.contains(x, y)
    }

    fn on_logo(&self, x: f32, y: f32) -> bool {
        let leads_somewhere = match self.tab {
            Tab::Loft => false,
            Tab::Claude => settings::now().agent.home().is_some(),
            _ => true,
        };
        leads_somewhere && (x - LOGO.0).abs() < 16.0 && (y - LOGO.1).abs() < 16.0
    }

    fn title_length(&self) -> f32 {
        self.canvas.measure(&self.media.title, BOLD, TITLE_SIZE, 100_000.0).0 + 2.0
    }

    fn on_progress(&self, x: f32, y: f32) -> bool {
        let area = Rect::new(PROGRESS_X - 6.0, PROGRESS_Y - 10.0, PROGRESS_WIDTH + 12.0, 20.0);
        self.tab == Tab::Music && self.media.can_seek && self.media.length > 0.0 && area.contains(x, y)
    }

    fn position(&self) -> f64 {
        match self.seeking {
            Some(level) => level as f64 * self.media.length,
            None => self.media.position_now(),
        }
    }

    fn is_dragging(&self) -> bool {
        self.dragging || self.seeking.is_some() || self.is_cast_held() || self.is_cutting()
    }

    fn is_cutting(&self) -> bool {
        self.editor.as_ref().is_some_and(|editor| editor.held.is_some())
    }

    fn slider(&self) -> Option<&AppVolume> {
        match self.tab {
            Tab::Music => self.volume.as_ref().filter(|_| self.has_track()),
            Tab::Discord => self.call_volume.as_ref(),
            Tab::Claude | Tab::Shelf | Tab::Loft | Tab::Clips => None,
        }
    }

    fn set_volume(&mut self, level: f32) {
        if let Some(volume) = self.slider() {
            volume.set(level);
            self.moving = true;
        }
    }

    fn drag_to(&mut self, x: f32) {
        let (left, _, width) = self.slider_spot();
        self.set_volume((x - left) / width);
    }

    fn turn_to(&mut self, tab: Tab) {
        if tab == self.tab || !self.expanded {
            return;
        }
        self.end_typing();
        self.close_film();
        self.land();
        if self.is_glass_covered() && self.look_behind() {
            self.paint_glass();
        }
        self.notice(Moment::TurnsAway);
        if self.tab != Tab::Loft {
            self.came_from = self.tab;
        }
        self.tab = tab;
        self.page = Page::Files;
        self.turned_at = Instant::now();
        self.turn = Spring::between(0.0, 1.0);
        self.welcome();
        if matches!(tab, Tab::Shelf | Tab::Clips) {
            self.shelf_changed();
        }
        self.hovered = None;
        self.pressed = None;
        self.let_go();
        self.tab_shown();
        self.retarget();
    }

    fn scroll(&mut self, notches: f32) {
        if let Some(Command::Person(spot)) = self.hovered {
            self.turn_person_volume(spot, notches);
            return;
        }
        if self.cast_scrolls(notches) {
            return;
        }
        let point = pointer();
        let (x, y) = self.panel_point((point.x - self.screen_left()) as f32, point.y as f32);
        // Only on the answer itself, so the rest of the tab still turns to the next one.
        if self.tab == Tab::Claude && !self.is_chat_empty() && self.answer_area().contains(x, y) {
            let area = self.answer_area();
            let height = self.canvas.measure(&self.chat.answer, TEXT, ANSWER_SIZE, area.w).1;
            let furthest = (height - area.h).max(0.0);
            let scroll = (self.chat.scroll - notches * SCROLL_STEP).clamp(0.0, furthest);
            if scroll != self.chat.scroll {
                self.chat.scroll = scroll;
                self.turned_at = Instant::now();
                self.moving = true;
                return;
            }
        }
        if self.turned_at.elapsed() < TURN_PAUSE {
            return;
        }
        self.turn_to(next_tab(&tabs(is_shown), self.tab, self.came_from, notches));
    }

    fn start_typing(&mut self) {
        if !self.chat.typing {
            self.chat.came_from = unsafe { GetForegroundWindow() };
            self.chat.typing = unsafe { SetForegroundWindow(self.window) }.as_bool();
            let _ = unsafe { SetFocus(Some(self.window)) };
        }
    }

    fn end_typing(&mut self) {
        if std::mem::take(&mut self.chat.typing) {
            self.save_name();
            let _ = unsafe { SetForegroundWindow(self.chat.came_from) };
        }
    }

    fn start_renaming(&mut self, file: String) {
        self.start_typing();
        if self.chat.typing {
            self.renaming = Some((file, Vec::new()));
            self.news = None;
        }
    }

    fn name_box(&self) -> Option<Rect> {
        let (file, _) = self.renaming.as_ref()?;
        let spot = self.shown_files().iter().position(|shown| shown == file)?;
        let x = (PEOPLE_X + PEOPLE_GAP * spot as f32 - NAME_WIDTH / 2.0).clamp(14.0, PANEL_WIDTH - NAME_WIDTH - 14.0);
        Some(Rect::new(x, FILE_Y + 23.0, NAME_WIDTH, 20.0))
    }

    fn save_name(&mut self) {
        let Some((file, typed)) = self.renaming.take() else {
            return;
        };
        let stem = shelf::clean_name(&String::from_utf16_lossy(&typed));
        if stem.is_empty() || shelf::name(&file).rsplit_once('.').is_some_and(|(old, _)| old == stem) {
            return;
        }
        match self.shelf.rename(&file, &stem) {
            Ok(renamed) => {
                self.to_zip.iter_mut().filter(|kept| **kept == file).for_each(|kept| kept.clone_from(&renamed));
                if let Some(icon @ Some(_)) = self.icons.remove(&file) {
                    self.icons.insert(renamed, icon);
                }
            }
            Err(_) if Path::new(&file).with_file_name(format!("{stem}.zip")).exists() => {
                self.news = Some("Something's already called that".into());
            }
            Err(_) => self.news = Some("Couldn't rename that one".into()),
        }
        self.shelf_changed();
    }

    fn type_name(&mut self, letter: u16) {
        let Some((_, name)) = &mut self.renaming else {
            return;
        };
        match letter {
            ESCAPE | ENTER => {
                if letter == ESCAPE {
                    self.renaming = None;
                }
                self.done_typing();
            }
            _ => edit(name, letter, LONGEST_NAME),
        }
        self.moving = true;
    }

    fn done_typing(&mut self) {
        self.end_typing();
        let point = pointer();
        let (x, y) = self.panel_point((point.x - self.screen_left()) as f32, point.y as f32);
        if !Rect::new(0.0, 0.0, PANEL_WIDTH, PANEL_HEIGHT).contains(x, y) {
            self.collapse();
        }
    }

    fn type_letter(&mut self, letter: u16) {
        if !self.chat.typing {
            return;
        }
        if self.renaming.is_some() {
            self.type_name(letter);
            return;
        }
        match letter {
            ESCAPE => {
                self.end_typing();
                self.collapse();
            }
            ENTER => self.ask_claude(),
            _ => edit(&mut self.chat.draft, letter, LONGEST_QUESTION),
        }
        self.notice(Moment::Typed);
        self.moving = true;
    }

    fn ask_claude(&mut self) {
        let question = String::from_utf16_lossy(&self.chat.draft).trim().to_string();
        if question.is_empty() {
            return;
        }
        self.notice(Moment::Asked);
        self.chat.draft.clear();
        self.chat.asked += 1;
        self.chat.question = question.clone();
        self.chat.answer.clear();
        self.chat.thinking = true;
        self.chat.since = Some(Instant::now());
        self.chat.scroll = 0.0;
        let question = claude::with_past(self.chat.recall(), &question);
        let (asked, window) = (self.chat.asked, self.window.0 as isize);
        thread::spawn(move || {
            let tell = |answer, is_whole| {
                let mut news = claude::ANSWER.lock().unwrap();
                // One nobody waits for any more doesn't cover up a newer one.
                if news.as_ref().is_none_or(|news| news.asked <= asked) {
                    *news = Some(News { asked, answer, is_whole });
                }
                drop(news);
                let _ = unsafe { PostMessageW(Some(HWND(window as _)), CLAUDE_ANSWERED, WPARAM(0), LPARAM(0)) };
            };
            let answer = agent::ask(&question, |said| tell(Ok(said.into()), false));
            tell(answer, true);
        });
    }

    fn busy(&self) -> Busy {
        match &self.chat {
            chat if chat.thinking => Busy::Thinking,
            chat if chat.is_talking() => Busy::Talking,
            chat if chat.typing => Busy::Typing,
            _ if self.media.playing => Busy::Music,
            _ => Busy::Nothing,
        }
    }

    fn answer_area(&self) -> Rect {
        if self.has_talker() { ANSWER_AREA } else { WIDE_ANSWER_AREA }
    }

    // What one AI was told is not for the next one.
    fn agent_changed(&mut self) {
        agent::stop();
        self.chat = Chat { typing: self.chat.typing, came_from: self.chat.came_from, asked: self.chat.asked + 1, ..Chat::default() };
    }

    fn is_lively(&self) -> bool {
        self.expanded && !self.is_hidden() && (self.animations && (self.is_cast_lively() || self.chat.is_talking() || self.recording_since.is_some()) || self.carrying || self.person_volume.is_some())
    }

    fn tick(&mut self) {
        if self.company_ticks() {
            return;
        }
        if !self.is_lively() {
            let _ = unsafe { KillTimer(Some(self.window), LIVELY_TIMER) };
            // Without this the last letters of an answer wait for the next redraw.
            if self.expanded && !self.moving {
                self.draw();
            }
            return;
        }
        self.fade_ring();
        self.cast_ticks();
        if !self.moving {
            self.draw();
        }
    }

    fn claude_answered(&mut self) {
        let news = claude::ANSWER.lock().unwrap().take();
        if let Some(News { answer, is_whole, .. }) = news.filter(|news| news.asked == self.chat.asked) {
            if let Some(answer) = answer.as_ref().ok().filter(|_| is_whole) {
                self.chat.remember(answer.clone());
            }
            self.chat.answer = answer.unwrap_or_else(|problem| problem);
            if std::mem::take(&mut self.chat.thinking) {
                self.chat.since = self.animations.then(Instant::now);
                self.notice(Moment::Answered);
            }
            self.retarget();
        }
    }

    fn tab_shown(&mut self) {
        let shown = self.expanded && self.tab == Tab::Discord;
        if shown {
            self.call_volume = AppVolume::find(DISCORD);
        }
        self.watches_call = shown;
        let _ = self.requests.send(if shown { Request::Show } else { Request::Hide });
        claude::keep_ready(self.expanded && self.tab == Tab::Claude && settings::now().agent == Agent::Claude);
        self.open_film();
    }

    fn update_voice(&mut self, mut voice: Voice) {
        let known = self.voice.ping.as_ref().map(|ping| ping.at);
        voice.ping = unread(voice.ping, self.read_ping).or(self.voice.ping.take());
        if voice.ping.as_ref().is_some_and(|ping| Some(ping.at) != known) {
            self.notice(Moment::Pinged);
            self.show_ping_box();
        }
        let id = |voice: &Voice| voice.call.as_ref().map(|call| call.id.clone());
        let moved = id(&voice) != id(&self.voice);
        let people = |voice: &Voice| -> Vec<String> {
            voice.call.iter().flat_map(|call| call.people.iter().map(|person| person.id.clone())).collect()
        };
        let before = people(&self.voice);
        let after = people(&voice);
        if !moved && after.iter().any(|person| !before.contains(person)) {
            self.notice(Moment::Joined);
        } else if !moved && before.iter().any(|person| !after.contains(person)) {
            self.notice(Moment::Left);
        }
        let is_full = |voice: &Voice| voice.call.as_ref().is_some_and(|call| call.is_full());
        if is_full(&voice) && (moved || !is_full(&self.voice)) {
            self.notice(Moment::FullCall);
        }
        self.voice = voice;
        if moved {
            self.notice(Moment::OtherCall);
            self.reading_ping = false;
            self.faces.clear();
            self.first_person = 0;
        }
        self.load_faces();
        let shown = self.expanded && self.tab == Tab::Discord;
        if shown && !self.dragging && (moved || self.call_volume.is_none()) {
            self.call_volume = AppVolume::find(DISCORD);
        }
        self.retarget();
    }

    fn load_faces(&mut self) {
        let people = self.shown_people().iter();
        let pinged = self.voice.ping.iter().flat_map(|ping| ping.emojis.iter().chain(&ping.picture).cloned());
        let mut missing: Vec<String> = people.filter_map(|person| person.picture.clone()).chain(pinged).collect();
        missing.sort();
        missing.dedup();
        self.faces.retain(|url, _| !url.starts_with(EMOJI_ADDRESS) || missing.contains(url));
        missing.retain(|url| !self.faces.contains_key(url));
        if missing.is_empty() {
            return;
        }
        self.faces.extend(missing.iter().map(|url| (url.clone(), None)));
        let window = self.window.0 as isize;
        thread::spawn(move || {
            for url in missing {
                if let Ok(bytes) = discord::download(&url) {
                    NEW_FACES.lock().unwrap().push((url, bytes));
                    let _ = unsafe { PostMessageW(Some(HWND(window as _)), FACES_CHANGED, WPARAM(0), LPARAM(0)) };
                }
            }
        });
    }

    fn show_faces(&mut self) {
        let size = (FACE_RADIUS * 2.0 * self.canvas.scale()).ceil() as i32;
        for (url, bytes) in std::mem::take(&mut *NEW_FACES.lock().unwrap()) {
            if let Some(face) = self.faces.get_mut(&url) {
                let picture = Picture::from_bytes(&bytes);
                *face = match url.starts_with(EMOJI_ADDRESS) {
                    true => picture,
                    false => picture.and_then(|picture| picture.cover(size, size)),
                };
            }
        }
        self.retarget();
    }

    fn expand(&mut self) {
        let from_ping = self.shows_ping_box() && !self.carrying;
        self.is_pinged = false;
        self.expanded = true;
        self.pinned = false;
        self.notice(Moment::Opened);
        self.welcome();
        if self.open.value < 0.3 {
            self.clear = Spring::default();
        }
        self.tab_shown();
        let tucked = self.presence == Presence::Tucked;
        let_clicks_through(self.window, tucked && !self.carrying);
        self.wheel = tucked.then(|| WheelCatcher::start(self.window, self.panel_area())).flatten();
        self.see_look();
        self.start_glass();
        if matches!(self.tab, Tab::Shelf | Tab::Clips) {
            self.shelf_changed();
        }
        // Right after saving, what was saved is why it was opened.
        if self.saved_at.take().is_some_and(|since| since.elapsed() < SAVED_TIME) && is_shown(Tab::Clips) {
            self.editor = None;
            self.turn_to(Tab::Clips);
            self.clip_pop = Spring::between(0.0, 1.0);
        }
        if from_ping {
            self.turn_to(Tab::Discord);
            self.reading_ping = self.voice.call.is_some();
        }
        self.retarget();
        self.update_timer();
    }

    fn collapse(&mut self) {
        if self.is_glass_covered() && self.look_behind() {
            self.paint_glass();
        }
        self.put_down();
        self.close_film();
        self.land();
        self.hover_since = None;
        self.wheel = None;
        if self.expanded {
            self.expanded = false;
            if self.reading_ping {
                self.mark_ping_read();
            }
            self.page = Page::Files;
            self.news = self.news.take().filter(|_| self.packing > 0);
            self.person_volume = None;
            self.tab_shown();
        }
        self.hovered = None;
        self.pressed = None;
        self.reading = None;
        self.note = None;
        if self.adding == Adding::Failed {
            self.adding = Adding::Ready;
        }
        self.retarget();
        self.update_timer();
        let_clicks_through(self.window, self.is_strip() || self.presence != Presence::Normal);
    }

    fn update_media(&mut self, media: Snapshot) {
        let new_track = media.title != self.media.title;
        let new_song = new_track || media.artist != self.media.artist;
        if media.art != self.media.art {
            self.canvas.repaint_backdrop();
            self.previous_artwork = self.artwork.take();
            self.artwork = media.art.as_ref().and_then(|art| Artwork::decode(art, self.canvas.scale(), settings::now().glass && self.live_glass.is_none()));
            self.previous_accent = mix_color(self.previous_accent, self.accent, self.arrival.value);
            self.accent = self.artwork.as_ref().map_or(PURPLE, |artwork| artwork.accent);
            self.arrival = Spring::between(0.0, 1.0);
        }
        if !self.is_hidden() && (new_track || media.playing != self.media.playing || media.app != self.media.app) {
            self.volume = AppVolume::of_player(&media.app);
        }
        let previous = std::mem::replace(&mut self.media, media);
        if new_track {
            self.seeking = None;
            self.reading = None;
            self.direction = std::mem::replace(&mut self.skipped, 1.0);
            self.slide = Spring::between(1.0, 0.0);
            self.previous_title = previous.title.clone();
            self.previous_artist = previous.artist.clone();
        }
        if new_track && self.adding != Adding::Busy {
            self.adding = Adding::Ready;
            self.note = None;
        }
        if new_song {
            self.check_playlist();
        }
        let is_replayed = previous.position_now() > previous.length * 0.5 && self.media.position < 5.0;
        if self.has_track() && self.media.length > 0.0 && (new_song || is_replayed) {
            self.notice(Moment::Played { is_new: new_song });
        }
        if new_track && self.has_track() && self.expanded && self.tab == Tab::Music {
            self.notice(Moment::NewSong);
        }
        self.retarget();
        if self.is_hidden() || self.is_strip() {
            // Nobody sees the change, so there is nothing to animate.
            (self.arrival, self.slide) = (Spring::between(1.0, 1.0), Spring::default());
            self.live.value = self.live.target;
            self.previous_artwork = None;
        }
        self.update_timer();
    }

    fn check_playlist(&self) {
        if !self.has_track() || !playlist::is_set_up() || self.media.is_elsewhere() {
            return;
        }
        let (title, artist) = (self.media.title.clone(), self.media.artist.clone());
        let window = self.window.0 as isize;
        thread::spawn(move || {
            if playlist::has(&title, &artist) {
                *playlist::FOUND.lock().unwrap() = Some(title);
                let _ = unsafe { PostMessageW(Some(HWND(window as _)), PLAYLIST_CHANGED, WPARAM(0), LPARAM(0)) };
            }
        });
    }

    fn add_to_playlist(&mut self) {
        if matches!(self.adding, Adding::Busy | Adding::Added) {
            return;
        }
        self.adding = Adding::Busy;
        self.note = None;
        self.adding_title = self.media.title.clone();
        let (title, window) = (self.adding_title.clone(), self.window.0 as isize);
        thread::spawn(move || {
            let result = playlist::add(&title);
            *playlist::RESULT.lock().unwrap() = Some(result);
            let _ = unsafe { PostMessageW(Some(HWND(window as _)), PLAYLIST_CHANGED, WPARAM(0), LPARAM(0)) };
        });
    }

    fn playlist_changed(&mut self) {
        let found = playlist::FOUND.lock().unwrap().take();
        if self.adding != Adding::Busy && found.as_ref() == Some(&self.media.title) {
            self.adding = Adding::Added;
            self.retarget();
        }
        let Some(result) = playlist::RESULT.lock().unwrap().take() else {
            return;
        };
        self.adding = match result {
            _ if self.adding_title != self.media.title => Adding::Ready,
            Ok(_) => Adding::Added,
            Err(_) => Adding::Failed,
        };
        if self.adding == Adding::Added && self.expanded && self.tab == Tab::Music {
            self.notice(Moment::Added);
        }
        if self.adding == Adding::Ready {
            self.check_playlist();
        } else {
            self.note = Some(result.unwrap_or_else(|problem| problem));
        }
        self.retarget();
    }

    fn is_hidden(&self) -> bool {
        self.presence == Presence::Hidden
    }

    fn is_strip(&self) -> bool {
        self.rests_as_strip() && !self.expanded
    }

    fn rests_as_strip(&self) -> bool {
        rests_as_strip(self.presence, self.pinned, self.tiny_since.is_some(), self.is_pinged)
    }

    fn shrink(&mut self) {
        if self.is_strip() {
            return;
        }
        self.tiny_since = (self.presence == Presence::Normal && !self.expanded).then(Instant::now);
        self.pinned = false;
        self.put_away();
    }

    fn pin(&mut self) {
        if self.is_strip() {
            return;
        }
        (self.pinned, self.tiny_since) = (true, None);
        self.notice(Moment::Pinned);
        self.put_away();
    }

    // Stays small until the pointer has left.
    fn put_away(&mut self) {
        if self.is_dragging() {
            self.dragging = false;
            self.seeking = None;
            self.let_go();
            let _ = unsafe { ReleaseCapture() };
        }
        self.end_typing();
        self.dismissed = true;
        self.close_guard = false;
        self.slider_focus.target = 0.0;
        self.collapse();
        unsafe { SetTimer(Some(self.window), GUARD_TIMER, GUARD_INTERVAL_MS, None) };
    }

    fn change_presence(&mut self, presence: Presence) {
        if presence == self.presence {
            return;
        }
        let was_hidden = self.is_hidden();
        self.presence = presence;
        self.tiny_since = None;
        if self.is_dragging() {
            self.dragging = false;
            self.seeking = None;
            self.let_go();
            let _ = unsafe { ReleaseCapture() };
        }
        self.collapse();
        if self.is_hidden() {
            self.stop_glass();
            self.close_guard = false;
            unsafe { SetTimer(Some(self.window), GUARD_TIMER, GUARD_INTERVAL_MS, None) };
            self.moving = false;
            let _ = unsafe { ShowWindow(self.window, SW_HIDE) };
        } else if was_hidden {
            self.volume = AppVolume::of_player(&self.media.app);
            self.open = Spring::default();
            self.height = Spring::between(0.0, self.height.target);
            self.draw();
            let _ = unsafe { ShowWindow(self.window, SW_SHOWNA) };
        }
    }

    fn front_changed(&mut self) {
        self.front.follow_front();
        self.front_moved();
    }

    fn front_moved(&mut self) {
        self.settle_checks = SETTLE_CHECKS;
        self.close_guard = false;
        unsafe { SetTimer(Some(self.window), GUARD_TIMER, GUARD_INTERVAL_MS, None) };
        self.guard();
    }

    fn guard(&mut self) {
        if self.clip_news.is_some_and(|(_, since)| since.elapsed() > CLIP_NEWS_TIME) {
            self.clip_news = None;
            self.draw();
        }
        if self.chat.typing {
            return;
        }
        let wanted = wanted_presence(self.pinned);
        if wanted < self.presence {
            let since = *self.calmer_since.get_or_insert_with(Instant::now);
            let delay = if self.presence == Presence::Tucked { UNTUCK_DELAY } else { RETURN_DELAY };
            if since.elapsed() >= delay {
                self.calmer_since = None;
                self.change_presence(wanted);
            }
        } else {
            self.calmer_since = None;
            self.change_presence(wanted);
        }
        // Never while something is fullscreen, so games keep the screen to themselves.
        if matches!(wanted, Presence::Normal | Presence::Tucked) {
            stay_on_top(self.window);
        }

        match self.presence {
            Presence::Strip | Presence::Tucked => self.follow_pointer(),
            Presence::Hidden => {}
            Presence::Normal if self.tiny_since.is_some_and(|since| since.elapsed() >= TINY_TIME) => {
                self.tiny_since = None;
                if !self.expanded {
                    self.collapse();
                }
            }
            Presence::Normal if self.tiny_since.is_some() || self.dismissed => self.follow_pointer(),
            Presence::Normal if self.settle_checks > 0 => self.settle_checks -= 1,
            Presence::Normal if self.clip_news.is_some() => {}
            Presence::Normal => {
                let _ = unsafe { KillTimer(Some(self.window), GUARD_TIMER) };
            }
        }
    }

    fn catch_only_buttons(&mut self, point: POINT, clicked: bool) {
        let (x, y) = self.panel_point((point.x - self.screen_left()) as f32, point.y as f32);
        let busy = self.is_dragging() || self.carrying || self.pressed.is_some();
        let on_button = busy || self.control_at(x, y).is_some() || self.on_slider(x, y) || self.grip_at(x, y).is_some() || self.may_pull(x, y);
        let_clicks_through(self.window, !on_button);
        if on_button {
            return;
        }
        if clicked {
            self.send_away();
        } else if self.hovered.is_some() || self.slider_focus.target > 0.0 {
            self.hovered = None;
            self.slider_focus.target = 0.0;
            self.retarget();
        }
    }

    fn send_away(&mut self) {
        self.dismissed = true;
        self.slider_focus.target = 0.0;
        self.collapse();
    }

    // How far the pointer is from the middle of the screen, and from its top.
    fn pointer_spot(&self) -> (f32, f32) {
        let (point, scale) = (pointer(), self.canvas.scale());
        let center = unsafe { GetSystemMetrics(SM_CXSCREEN) } as f32 / 2.0;
        ((point.x as f32 - center).abs() / scale, point.y as f32 / scale)
    }

    fn follow_pointer(&mut self) {
        let clicked = clicked_since_last_check();
        let point = pointer();
        let (x, y) = self.pointer_spot();
        // The game has the pointer, or draws its own, so it only sends a pinned island away.
        let is_games = self.presence == Presence::Strip && !pointer_is_showing();
        if is_games && self.expanded {
            return self.collapse();
        }
        let within = |width: f32, height: f32| x <= width / 2.0 && (0.0..=height).contains(&y);
        let tucked = self.presence == Presence::Tucked;
        let close = match self.expanded {
            true => tucked && within(PANEL_WIDTH + 2.0 * SAFE_ZONE, PANEL_HEIGHT + SAFE_ZONE),
            false => within(PANEL_WIDTH, CLOSE_TO_TOP),
        };
        if close != self.close_guard {
            self.close_guard = close;
            let interval = if close { CLOSE_GUARD_INTERVAL_MS } else { GUARD_INTERVAL_MS };
            unsafe { SetTimer(Some(self.window), GUARD_TIMER, interval, None) };
        }
        if self.dismissed {
            self.dismissed = within(PANEL_WIDTH, PANEL_HEIGHT);
            return;
        }
        let zone = if self.expanded { SAFE_ZONE } else { 0.0 };
        let over = within(self.width.target + 2.0 * zone, self.height.target + zone) && (!is_games || self.pinned);
        if self.expanded {
            if !over && !self.is_dragging() {
                self.collapse();
            } else if tucked {
                self.catch_only_buttons(point, clicked);
            }
        } else if over && clicked {
            self.hover_since = None;
            self.dismissed = true;
        } else if over && tucked && is_button_held() {
            self.hover_since = None;
        } else if over {
            // A pinned one covers browser tabs, so it only opens for a pointer that stays.
            let wait = if tucked && !self.pinned { Duration::ZERO } else { HOVER_TIME };
            if self.hover_since.get_or_insert_with(Instant::now).elapsed() >= wait {
                if is_games {
                    self.pinned = false;
                    self.collapse();
                } else {
                    self.expand();
                }
            }
        } else {
            self.hover_since = None;
        }
    }
    fn start_glass(&mut self) {
        let clear = settings::now().glass && self.live_glass.as_ref().is_some_and(|glass| glass.see_through(&mut [self.window]));
        if clear && !self.glass_on {
            self.glass_on = true;
            self.look_behind();
            self.ink.value = self.ink.target;
            unsafe { SetTimer(Some(self.window), GLASS_TIMER, GLASS_INTERVAL_MS, None) };
        }
    }

    fn stop_glass(&mut self) {
        if self.glass_on {
            self.glass_on = false;
            self.ink = Spring::default();
            let _ = unsafe { KillTimer(Some(self.window), GLASS_TIMER) };
            self.canvas.rest();
            if let Some(glass) = &mut self.live_glass {
                glass.rest();
            }
        }
    }

    fn panel_area(&self) -> RECT {
        let left = self.screen_left();
        let margin = (MARGIN * self.canvas.scale()) as i32;
        RECT {
            left: left + margin,
            top: 0,
            right: left + self.canvas.width() - margin,
            bottom: (PANEL_HEIGHT * self.canvas.scale()) as i32,
        }
    }

    fn look_behind(&mut self) -> bool {
        self.looked_at = Instant::now();
        let left = self.screen_left();
        self.over_wallpaper = only_wallpaper_behind(self.window, self.panel_area());
        let clear = self.over_wallpaper;
        let Some(glass) = &mut self.live_glass else {
            return false;
        };
        let mut changed = glass.look_behind(&mut [self.window], (left, 0), if clear { 0 } else { FROST });
        let limit = if self.ink.target > 0.0 { DIM } else { BRIGHT };
        let ink = if glass.brightness() > limit { 1.0 } else { 0.0 };
        if ink != self.ink.target {
            changed = true;
            self.ink.target = ink;
            if !self.moving {
                self.last_frame = Instant::now();
            }
            self.moving = true;
        }
        if changed {
            self.base = glass.average(&live_tone(clear, ink > 0.0));
            self.changed_at = Instant::now();
        }
        changed
    }

    fn paint_glass(&mut self) {
        let (body, flare, corner) = self.shape();
        let pane = Pane { body, corner, flare, scale: self.canvas.scale() };
        let tone = live_tone(self.over_wallpaper, self.ink.target > 0.0);
        if let Some(glass) = &mut self.live_glass {
            glass.paint(&pane, tone);
            self.canvas.repaint_backdrop();
        }
    }

    fn glass_tick(&mut self) {
        if self.is_glass_covered() || self.changed_at.elapsed() > STILL_AFTER && self.looked_at.elapsed() < STILL_CHECK {
            return;
        }
        if !self.moving && self.look_behind() {
            self.paint_glass();
            if !self.is_lively() {
                self.draw();
            }
        }
    }

    fn screen_left(&self) -> i32 {
        (unsafe { GetSystemMetrics(SM_CXSCREEN) } - self.canvas.width()) / 2
    }

    fn shape(&self) -> (Rect, f32, f32) {
        let open = self.open.value.clamp(0.0, 1.0);
        let (width, height) = (self.width.value, self.height.value);
        let body = Rect::new((CANVAS_WIDTH - width) / 2.0, 0.0, width, height);
        (body, FLARE.min(height / 2.0), mix(15.0, OPEN_CORNER, open))
    }

    fn update_timer(&self) {
        let is_calm = self.is_hidden() || self.is_strip();
        if media::IS_CALM.swap(is_calm, Ordering::Relaxed) && !is_calm {
            // Nothing for the player, only a reason to look at once.
            let _ = self.commands.send(Command::StopKeeping);
        }
        let interval = match (self.animations, self.expanded) {
            (true, false) => 50,
            (true, true) => 250,
            (false, _) => 1000,
        };
        unsafe {
            let shows_music = self.expanded || self.tab != Tab::Clips && !self.has_small_faces();
            if self.media.playing && !is_calm && shows_music && self.company_width().is_none() {
                SetTimer(Some(self.window), PLAYING_TIMER, interval, None);
            } else {
                let _ = KillTimer(Some(self.window), PLAYING_TIMER);
            }
        }
    }

    fn retarget(&mut self) {
        let watches = self.tab == Tab::Discord && (self.expanded || self.has_small_faces() && !self.is_hidden() && !self.is_strip());
        if watches != self.watches_call {
            self.watches_call = watches;
            let _ = self.requests.send(if watches { Request::Show } else { Request::Hide });
        }
        if self.is_hidden() {
            return;
        }
        self.animations = animations_enabled();
        let (width, height) = match (self.expanded, self.has_track() || self.tab != Tab::Music) {
            (true, true) => (PANEL_WIDTH, PANEL_HEIGHT),
            (true, false) => EMPTY_SIZE,
            (false, _) if self.is_strip() => (STRIP_WIDTH, STRIP_HEIGHT),
            (false, _) if self.shows_ping_box() => PING_BOX,
            (false, _) if let Some(width) = self.company_width() => (width, COMPACT_HEIGHT),
            (false, _) if self.has_small_faces() => (self.small_faces_width(), COMPACT_HEIGHT),
            (false, _) if !self.has_track() => (72.0, COMPACT_HEIGHT),
            (false, _) if self.media.playing => (272.0, COMPACT_HEIGHT),
            (false, _) => (236.0, COMPACT_HEIGHT),
        };
        self.width.target = width;
        self.height.target = height;
        self.open.target = if self.expanded { 1.0 } else { 0.0 };
        self.ping_box.target = if self.shows_ping_box() { 1.0 } else { 0.0 };
        self.live.target = if self.media.playing { 1.0 } else { 0.0 };
        self.notice(Moment::Resized);
        if self.is_lively() {
            unsafe { SetTimer(Some(self.window), LIVELY_TIMER, LIVELY_INTERVAL_MS, None) };
        } else if self.company_width().is_some() {
            unsafe { SetTimer(Some(self.window), LIVELY_TIMER, COMPANY_INTERVAL_MS, None) };
        }
        let seek = self.seeking.is_some() || matches!(self.hovered, Some(Command::Seek(_)));
        self.seek_focus.target = if seek { 1.0 } else { 0.0 };
        self.logo_focus.target = if self.hovered == Some(Command::Open) { 1.0 } else { 0.0 };
        let controls = self.controls();
        for (focus, command) in self.button_focus.iter_mut().zip(controls) {
            focus.target = if self.pressed == Some(*command) {
                -0.8
            } else if self.hovered == Some(*command) {
                1.0
            } else {
                0.0
            };
        }
        if !self.moving {
            self.last_frame = Instant::now();
        }
        self.moving = true;
    }

    fn frame(&mut self) {
        let step = self.last_frame.elapsed().as_secs_f32().min(0.033);
        self.last_frame = Instant::now();
        let (stiffness, damping) = if self.expanded || self.shows_ping_box() { (260.0, 0.74) } else { (420.0, 1.0) };
        let mut moving = false;
        let looks = |app: &Self| [&app.width, &app.height, &app.open, &app.arrival].map(|spring| spring.value);
        let before = looks(self);
        for spring in [&mut self.width, &mut self.height, &mut self.open] {
            moving |= spring.step(step, stiffness, damping, self.animations);
        }
        let settled = [&self.width, &self.height].into_iter().zip(before).all(|(side, before)| {
            (side.target - side.value).abs() < 0.5 && (side.value - before).abs() < 0.2
        });
        let ready = settled && self.expanded && self.clear.target == 0.0;
        if ready {
            self.clear.target = 1.0;
            // Creeping over the last half pixel would paint new glass for another second.
            for spring in [&mut self.width, &mut self.height, &mut self.open] {
                *spring = Spring::between(spring.target, spring.target);
            }
            self.volume = AppVolume::of_player(&self.media.app);
        }
        moving |= self.cast_slides(step);
        moving |= self.turn.step(step, 320.0, 1.0, self.animations);
        moving |= self.arrival.step(step, 190.0, 0.68, self.animations);
        moving |= self.clip_pop.step(step, 220.0, 0.5, self.animations);
        if self.landing.as_ref().is_some_and(|landing| landing.since.elapsed() >= landing::LANDS) {
            self.land();
        }
        moving |= self.landing.is_some();
        moving |= self.ping_box.step(step, 260.0, 1.0, self.animations);
        moving |= self.ink.step(step, 300.0, 1.0, self.animations);
        moving |= self.live.step(step, 300.0, 1.0, self.animations);
        moving |= self.slider_focus.step(step, 500.0, 0.9, self.animations);
        moving |= self.slide.step(step, 150.0, 1.0, self.animations);
        moving |= self.reading.is_some() && self.animations;
        moving |= self.seek_focus.step(step, 500.0, 0.9, self.animations);
        moving |= self.ring_level.step(step, 500.0, 1.0, self.animations);
        moving |= self.ring_shown.step(step, 300.0, 1.0, self.animations);
        moving |= self.logo_focus.step(step, 700.0, 0.7, self.animations);
        for focus in &mut self.button_focus {
            moving |= focus.step(step, 700.0, 0.7, self.animations);
        }
        self.moving = moving;
        if self.arrival.value == self.arrival.target {
            self.previous_artwork = None;
        }
        if !moving && !self.expanded {
            self.stop_glass();
        }
        if self.glass_on {
            // Looking takes longer than a frame, so seldom while something moves and never before the glass shows.
            let due = self.expanded && !self.is_glass_covered() && self.clear.target > 0.0 && self.looked_at.elapsed() >= MOVING_LOOK;
            let changed = looks(self) != before && self.expanded && self.clear.target > 0.0;
            if ready || changed || (due && self.look_behind()) {
                self.paint_glass();
            }
        }
        moving |= self.clear.step(step, 120.0, 1.0, self.animations);
        self.moving = moving;
        self.draw();
    }

    fn pulse(&mut self) {
        if self.is_hidden() {
            return;
        }
        self.beat += 0.05;
        if self.animations {
            let peak = match self.volume.as_ref().and_then(AppVolume::peak) {
                Some(peak) => {
                    self.loudest = (self.loudest * 0.995).max(peak).max(0.001);
                    (peak / self.loudest).powf(1.6)
                }
                None => 0.55,
            };
            for (index, bar) in self.bars.iter_mut().enumerate() {
                let sway = (self.beat * (5.3 + 2.1 * index as f32) + 1.9 * index as f32).sin();
                let goal = peak * (0.72 + 0.28 * sway);
                let speed = if goal > *bar { 0.65 } else { 0.32 };
                *bar += (goal - *bar) * speed;
            }
        }
        if !self.moving && !self.is_lively() {
            self.draw();
        }
    }

    fn draw(&self) {
        if self.is_hidden() {
            return;
        }
        let open = self.open.value.clamp(0.0, 1.0);
        let (body, flare, radius) = self.shape();
        let Rect { x: left, w: width, h: height, .. } = body;
        let light = open * self.arrival.value.clamp(0.0, 1.0);
        let stretch = width / PANEL_WIDTH;
        let clear = self.clear.value.clamp(0.0, 1.0);
        let glass = match (self.live_glass.as_ref().filter(|_| self.glass_on), &self.artwork) {
            (Some(glass), _) => {
                Some((&glass.picture, Rect::new(0.0, 0.0, CANVAS_WIDTH, CANVAS_HEIGHT), self.lit() * clear))
            }
            (None, Some(Artwork { glass: Some(glass), .. })) if light > 0.0 && settings::now().glass => {
                let area = Rect::new(left - MARGIN * stretch, 0.0, CANVAS_WIDTH * stretch, height);
                Some((glass, area, light * clear))
            }
            _ => None,
        };
        let darkness = self.darkness();
        let mut covers = [
            (&self.previous_artwork, open - light, darkness > 0.5),
            (&self.artwork, light * (1.0 - darkness), false),
            (&self.artwork, light * darkness, true),
        ]
        .map(|(artwork, shown, bright)| {
            let artwork = artwork.as_ref().filter(|_| self.tab == Tab::Music && shown > 0.0)?;
            let tall = height / PANEL_HEIGHT * COVER_SIZE;
            let area = Rect::new(left - FLARE, (height - tall) / 2.0, width + 2.0 * FLARE, tall);
            Some((if bright { &artwork.light_cover } else { &artwork.cover }, area, shown))
        });
        if let Some([behind, over]) = self.room_covers(left, width, height, open) {
            (covers[0], covers[1]) = (behind, over);
        }
        let base = match self.glass_on {
            true => mix_color(0, self.base, self.lit()),
            false if self.options.is_light => mix_color(0, LIGHT, self.lit()),
            false => 0,
        };
        let slant = SLANT * (1.0 - self.lit()) * (height / COMPACT_HEIGHT).min(1.0);
        self.canvas.begin(body, flare, slant, radius, open, base, glass, covers);

        let details = ((open - 0.35) / 0.65).clamp(0.0, 1.0) * self.turn.value.clamp(0.0, 1.0);
        let accent = mix_color(self.previous_accent, self.accent, self.arrival.value);
        if open > 0.0 {
            self.draw_dots(left, ((open - 0.35) / 0.65).clamp(0.0, 1.0));
            self.draw_grip(body.x + width / 2.0, self.ink(1.0), ((open - 0.35) / 0.65).clamp(0.0, 1.0));
        }
        if self.tab == Tab::Discord && open > 0.3 {
            self.draw_voice(left, details);
        } else if self.tab == Tab::Claude && open > 0.3 {
            self.draw_chat(left, details);
        } else if self.tab == Tab::Shelf && open > 0.3 {
            self.draw_shelf(left, details);
        } else if self.tab == Tab::Clips {
            self.draw_clips(left, details);
            self.draw_on_clips(left, details);
        } else if self.tab == Tab::Loft {
            self.draw_loft(left + (width - PANEL_WIDTH) / 2.0, details);
        } else if self.has_small_faces() {
            // Drawn with the clock.
        } else if self.has_track() {
            let middle = left + (width - PANEL_WIDTH) / 2.0;
            if details > 0.0 {
                self.draw_behind(middle, details);
            }
            self.draw_track(body, open, details, accent);
            if details > 0.0 {
                self.draw_time(middle, details, accent);
                self.draw_controls(middle, details);
                self.draw_logo(left, details);
            }
        } else if open > 0.0 {
            self.draw_tile(Rect::new(left + 12.0, 12.0, 40.0, 40.0), 11.0, open);
            let area = Rect::new(left + 60.0, 0.0, width - 72.0, height);
            self.canvas.text("Nothing playing", BOLD, 14.0, self.ink(details), area, Align::Left);
        }

        if details > 0.0 {
            self.draw_cast(left, width, details);
            self.draw_gear(left, details);
        }

        let closed = (1.0 - open * 2.5).max(0.0);
        self.draw_ping_box(body, closed * (2.0 * self.ping_box.value - 1.0).clamp(0.0, 1.0));
        let time_opacity = closed * self.without_ping();
        if time_opacity > 0.0 {
            let color = fade(WHITE, time_opacity);
            let has_company = self.tab == Tab::Loft && self.animations || self.has_small_faces();
            // Also while it opens or shrinks, so they fade with the clock.
            self.draw_company(left, height, time_opacity);
            if self.has_small_faces() {
                self.draw_small_faces(left, time_opacity);
            }
            if self.has_track() || has_company {
                let area = Rect::new(left + width - 72.0, 0.0, 62.0, COMPACT_HEIGHT);
                self.canvas.text(&self.media.time, BOLD, 13.0, color, area, Align::Right);
                self.draw_recording_mark(left + width - 53.0, time_opacity);
            } else {
                let area = Rect::new(left, 0.0, width, COMPACT_HEIGHT);
                self.canvas.text(&self.media.time, BOLD, 13.0, color, area, Align::Center);
                self.draw_recording_mark(left + 10.0, time_opacity);
            }
        }

        let strip = 1.0 - (height - STRIP_HEIGHT) / 22.0;
        if self.rests_as_strip() && strip > 0.0 {
            let area = Rect::new(left, -10.0, width, height + 10.0);
            self.canvas.fill(area, 1.0, fade(0, strip));
            let mark = match self.clip_news {
                Some(("Saved", _)) => Some(WHITE),
                _ => self.recorder.records.then_some(RED),
            };
            if let Some(color) = mark {
                self.canvas.fill(Rect::new(left + width / 2.0 - 7.0, 0.0, 14.0, height), 1.0, fade(color, strip.min(1.0)));
            }
        }

        if self.trouble.is_some() {
            let resting = (1.0 - open * 2.5).clamp(0.0, 1.0) * (1.0 - strip.clamp(0.0, 1.0));
            pixels::draw_plaster(&self.canvas, left + width - 16.0, height - 7.0, resting);
            pixels::draw_plaster(&self.canvas, left + 12.0, 9.0, details);
            if self.presence != Presence::Strip && self.rests_as_strip() && strip > 0.0 {
                self.canvas.fill(Rect::new(left + width / 2.0 - 7.0, 0.0, 14.0, height), 1.0, fade(ORANGE, strip.min(1.0)));
            }
        }

        let position = POINT { x: self.screen_left(), y: 0 };
        self.canvas.present(self.window, position);
    }

    fn darkness(&self) -> f32 {
        // The loft is always dark, whatever is behind the island.
        match self.tab {
            Tab::Loft => 0.0,
            _ if self.options.is_light => self.lit(),
            _ => self.ink.value.clamp(0.0, 1.0) * self.lit(),
        }
    }

    fn lit(&self) -> f32 {
        (LIGHT_UP * self.open.value).clamp(0.0, 1.0)
    }

    fn ink(&self, opacity: f32) -> u32 {
        fade(mix_color(WHITE, DARK, self.darkness()), opacity)
    }

    fn is_dark_at(&self, area: Rect) -> bool {
        self.tab == Tab::Music && self.artwork.as_ref().is_some_and(|artwork| artwork.is_dark_at(area))
    }

    fn ink_at(&self, x: f32, y: f32, opacity: f32) -> u32 {
        let dark = self.is_dark_at(Rect::new(x - 8.0, y - 8.0, 16.0, 16.0));
        if dark { fade(WHITE, opacity) } else { self.ink(opacity) }
    }

    fn two_toned(&self, left: f32, y: f32, opacity: f32, draw: impl Fn(u32)) {
        if self.darkness() > 0.0 && self.is_dark_at(Rect::new(COLUMN_X, y - 8.0, DARK_SIDE - COLUMN_X, 16.0)) {
            let split = left + DARK_SIDE;
            let rest = Rect::new(split, 0.0, CANVAS_WIDTH - split, CANVAS_HEIGHT);
            self.canvas.within(Rect::new(0.0, 0.0, split, CANVAS_HEIGHT), || draw(fade(WHITE, opacity)));
            self.canvas.within(rest, || draw(self.ink(opacity)));
        } else {
            draw(self.ink(opacity));
        }
    }

    fn draw_tile(&self, area: Rect, radius: f32, opacity: f32) {
        self.canvas.fill(area, radius, fade(PURPLE_TILE, opacity));
        let size = area.w * 0.42;
        self.canvas.text("\u{E8D6}", ICONS, size, fade(WHITE, opacity), area, Align::Center);
    }

    fn tile_area(&self, body: Rect) -> Rect {
        let open = self.open.value.clamp(0.0, 1.0);
        let size = mix(TILE_SIZE, COVER_SIZE, open);
        let y = mix(6.0, (PANEL_HEIGHT - COVER_SIZE) / 2.0, open);
        Rect::new(body.x + mix(8.0, -FLARE, open), y, size, size)
    }

    fn draw_track(&self, body: Rect, open: f32, details: f32, accent: u32) {
        let small = (1.0 - 2.0 * open).max(0.0) * self.without_ping();
        if let Some(artwork) = self.artwork.as_ref().filter(|_| open < 1.0) {
            let area = self.tile_area(body);
            let shrink = area.w * 0.14 * (1.0 - self.arrival.value) * (1.0 - open);
            let area = Rect::new(area.x + shrink, area.y + shrink, area.w - 2.0 * shrink, area.h - 2.0 * shrink);
            self.canvas.picture(&artwork.tile, area, mix(7.0, 30.0, open), small);
        } else if self.artwork.is_none() && open < 0.5 {
            self.draw_tile(Rect::new(body.x + 8.0, 6.0, TILE_SIZE, TILE_SIZE), 7.0, small);
        }

        let live = self.live.value.clamp(0.0, 1.0) * small;
        let slide = self.slide.value.clamp(0.0, 1.0);
        let shift = self.direction * mix(12.0, 36.0, open);
        let old = (2.0 * slide - 1.0).max(0.0) * self.without_ping();
        if old > 0.0 {
            let shift = shift * (slide - 1.0);
            self.draw_title(body, open, live, &self.previous_title, shift, old);
            self.draw_artist(body, &self.previous_artist, details, shift, old);
        }
        let new = (1.0 - 2.0 * slide).max(0.0) * self.without_ping();
        self.draw_title(body, open, live, &self.media.title, shift * slide, new);
        let line = self.note.as_ref().unwrap_or(&self.media.artist);
        self.draw_artist(body, line, details, shift * slide, new);

        if live > 0.0 {
            let right = body.x + body.w - 56.0;
            let middle = COMPACT_HEIGHT / 2.0;
            for (index, bar) in self.bars.iter().enumerate() {
                let height = 3.0 + 12.0 * bar.clamp(0.0, 1.0) * live;
                let x = right - 3.0 - 5.5 * (3 - index) as f32;
                self.canvas.fill(Rect::new(x, middle - height / 2.0, 3.0, height), 1.5, fade(accent, live));
            }
        }
    }

    fn draw_title(&self, body: Rect, open: f32, live: f32, title: &str, shift: f32, opacity: f32) {
        let y = mix(COMPACT_HEIGHT / 2.0, 34.0, open);
        let size = mix(12.5, TITLE_SIZE, open);
        let room = mix(body.w - 96.0 - 34.0 * live, COLUMN_WIDTH, open);
        let length = self.canvas.measure(title, BOLD, size, 100_000.0).0 + 2.0;
        let x = body.x + mix(40.0, (body.w - length.min(room)) / 2.0, open) + shift;
        let area = Rect::new(x, y - 14.0, room, 28.0);
        self.two_toned(body.x, y, opacity, |color| match self.reading {
            Some(since) if length > room => self.canvas.within(area, || {
                let shift = title_shift(since.elapsed().as_secs_f32(), length - room);
                let whole = Rect::new(x - shift, area.y, length + 20.0, area.h);
                self.canvas.text(title, BOLD, size, color, whole, Align::Left);
            }),
            _ => drop(self.canvas.text(title, BOLD, size, color, area, Align::Left)),
        });
    }

    fn draw_artist(&self, body: Rect, artist: &str, details: f32, shift: f32, opacity: f32) {
        if details > 0.0 {
            let x = body.x + (body.w - COLUMN_WIDTH) / 2.0 + shift;
            let area = Rect::new(x, 45.0 + 8.0 * (1.0 - details), COLUMN_WIDTH, 22.0);
            self.two_toned(body.x, 56.0, 0.78 * details * opacity, |color| {
                self.canvas.text(artist, TEXT, 13.5, color, area, Align::Center);
            });
        }
    }

    fn draw_time(&self, left: f32, opacity: f32, accent: u32) {
        if self.media.length <= 0.0 {
            return;
        }
        let position = self.position();
        let y = PROGRESS_Y + 8.0 * (1.0 - opacity);
        let area = Rect::new(left + COLUMN_X, y - 9.0, COLUMN_WIDTH, 18.0);
        let color = self.ink(0.78 * opacity);
        // This one lies on the cover, so it needs a bit of an edge.
        let passed = self.ink_at(COLUMN_X + 12.0, PROGRESS_Y, opacity);
        let edge = if passed & 0xFF > 0x80 { DARK } else { WHITE };
        for (across, down) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
            let around = Rect::new(area.x + across, area.y + down, area.w, area.h);
            self.canvas.text(&clock(position), TEXT, 11.5, fade(edge, 0.3 * opacity), around, Align::Left);
        }
        self.canvas.text(&clock(position), TEXT, 11.5, passed, area, Align::Left);
        self.canvas.text(&clock(self.media.length), TEXT, 11.5, color, area, Align::Right);
        let focus = self.seek_focus.value.max(0.0);
        let (thickness, played) = (mix(BAR_THICKNESS, BAR_FOCUSED, focus), (position / self.media.length) as f32);
        let bar = Rect::new(left + PROGRESS_X, y - thickness / 2.0, PROGRESS_WIDTH, thickness);
        self.draw_bar(bar, played, mix_color(accent, DARK, self.darkness()), opacity);
        if focus > 0.0 {
            let radius = 6.0 * focus;
            let knob = Rect::new(bar.x + bar.w * played - radius, y - radius, radius * 2.0, radius * 2.0);
            self.canvas.fill(knob, radius, self.ink(opacity));
        }
    }

    fn draw_bar(&self, bar: Rect, level: f32, color: u32, opacity: f32) {
        self.canvas.fill(bar, bar.h / 2.0, self.ink(0.2 * opacity));
        if level > 0.0 {
            let filled = (bar.w * level.min(1.0)).max(bar.h);
            self.canvas.fill(Rect::new(bar.x, bar.y, filled, bar.h), bar.h / 2.0, fade(color, opacity));
        }
    }

    fn draw_logo(&self, left: f32, opacity: f32) {
        let (x, y) = (left + LOGO.0, LOGO.1);
        let size = 1.0 + 0.15 * self.logo_focus.value;
        let radius = LOGO_RADIUS * size;
        let area = Rect::new(x - radius, y - radius, radius * 2.0, radius * 2.0);
        // White would not show on the plain light island.
        let (circle, mark) = if self.options.is_light { (DARK, LIGHT) } else { (WHITE, DARK) };
        self.canvas.fill(area, radius, fade(circle, opacity));
        let dark = fade(mark, opacity);
        match self.tab {
            Tab::Music if self.media.is_elsewhere() => {
                self.canvas.text("\u{E8D6}", ICONS, 11.0 * size, dark, area, Align::Center);
            }
            Tab::Music => {
                for (down, bend, reach, thickness) in [(7.9, 11.0, 28.0, 1.8), (10.1, 10.0, 25.0, 1.6), (12.1, 9.0, 22.0, 1.4)] {
                    let (start, sweep) = (-90.0 - reach, 2.0 * reach);
                    self.canvas.arc(x, y + down * size, bend * size, thickness * size, start, sweep, dark);
                }
            }
            Tab::Discord => {
                let half = [(1.3, -2.7), (1.6, -3.2), (3.3, -2.7), (4.3, -0.3), (4.6, 2.4), (2.6, 3.4), (2.0, 2.5)];
                let other = half.iter().rev().map(|(across, down)| (-across, *down));
                let face: Vec<_> = half.iter().copied().chain(other).map(|(x, y)| (x * size, y * size)).collect();
                self.canvas.shape(x, y, &face, dark);
                for side in [-1.8, 1.8] {
                    let (wide, tall) = (1.1 * size, 1.3 * size);
                    let eye = Rect::new(x + side * size - wide, y + 0.4 * size - tall, wide * 2.0, tall * 2.0);
                    self.canvas.fill(eye, wide, fade(circle, opacity));
                }
            }
            Tab::Claude if settings::now().agent == Agent::Claude => {
                for ray in 0..CLAUDE_RAYS {
                    let (across, down) = (TAU * ray as f32 / CLAUDE_RAYS as f32 - 0.2).sin_cos();
                    let reach = 5.8 * size;
                    self.canvas.line((x, y), (x + across * reach, y - down * reach), 1.3 * size, dark);
                }
            }
            // A speech bubble.
            Tab::Claude => {
                self.canvas.fill(Rect::new(x - 5.2 * size, y - 4.6 * size, 10.4 * size, 7.4 * size), 2.2 * size, dark);
                self.canvas.shape(x, y, &[(-2.8, 2.0), (0.6, 2.0), (-2.8, 5.4)].map(|(across, down)| (across * size, down * size)), dark);
            }
            Tab::Shelf => {
                let folder = [(-5.2, -4.0), (-1.4, -4.0), (0.0, -2.6), (5.2, -2.6), (5.2, 4.0), (-5.2, 4.0)];
                self.canvas.shape(x, y, &folder.map(|(across, down)| (across * size, down * size)), dark);
                let lid = y - 0.9 * size;
                self.canvas.line((x - 5.2 * size, lid), (x + 5.2 * size, lid), 0.9 * size, fade(circle, opacity));
            }
            Tab::Clips => {
                self.canvas.fill(Rect::new(x - 5.5 * size, y - 3.2 * size, 7.0 * size, 6.4 * size), 1.4 * size, dark);
                self.canvas.shape(x, y, &[(2.8, -0.6), (5.0, -2.2), (5.0, 2.2), (2.8, 0.6)].map(|(across, down)| (across * size, down * size)), dark);
            }
            Tab::Loft => {}
        }
    }

    fn gear_spot(&self) -> (f32, f32) {
        // Without a song the tab is only a small box.
        if self.tab == Tab::Music && !self.has_track() { (206.0, 32.0) } else { (LOGO.0 - GEAR_ROOM, LOGO.1) }
    }

    fn on_gear(&self, x: f32, y: f32) -> bool {
        let (middle_x, middle_y) = self.gear_spot();
        cast::HAS_SETTINGS && self.tab != Tab::Loft && (x - middle_x).abs() < 11.0 && (y - middle_y).abs() < 12.0
    }

    fn draw_gear(&self, left: f32, opacity: f32) {
        if !cast::HAS_SETTINGS || self.tab == Tab::Loft {
            return;
        }
        let (x, y) = self.gear_spot();
        let (size, strength) = if self.hovered == Some(Command::Settings) { (17.0, 1.0) } else { (15.0, 0.7) };
        let area = Rect::new(left + x - 12.0, y - 12.0, 24.0, 24.0);
        self.canvas.text("\u{E713}", ICONS, size, self.ink(strength * opacity), area, Align::Center);
    }

    fn draw_controls(&self, left: f32, opacity: f32) {
        for (index, command) in self.controls().iter().copied().enumerate() {
            let (x, y, _) = self.control_spot(index);
            let ink = |opacity| self.ink_at(x, y, opacity);
            let (x, y) = (left + x, y + 8.0 * (1.0 - opacity));
            let focus = self.button_focus[index].value;
            if focus > 0.0 {
                let radius = mix(11.0, 16.0, focus);
                let area = Rect::new(x - radius, y - radius, radius * 2.0, radius * 2.0);
                self.canvas.fill(area, radius, ink(0.16 * focus * opacity));
            }
            let shuffling = command == Command::Shuffle && self.media.shuffled == Some(true);
            let off = command == Command::Shuffle && !shuffling;
            let color = ink(if off { 0.45 } else { 1.0 } * opacity);
            if shuffling {
                self.canvas.fill(Rect::new(x - 1.5, y + 10.0, 3.0, 3.0), 1.5, color);
            }
            self.draw_icon(command, x, y, 0.92 + 0.1 * focus, color);
        }
        self.draw_slider(left, opacity);
    }

    fn draw_slider(&self, left: f32, opacity: f32) {
        if let Some(volume) = self.slider() {
            let (x, y, width) = self.slider_spot();
            let (x, y) = (left + x, y + 8.0 * (1.0 - opacity));
            let level = volume.level();
            let focus = self.slider_focus.value;
            let color = self.ink_at(self.slider_spot().0 - 18.0, y, mix(0.8, 1.0, focus) * opacity);
            let speaker = [(-6.0, -2.0), (-3.0, -2.0), (1.0, -5.5), (1.0, 5.5), (-3.0, 2.0), (-6.0, 2.0)];
            self.canvas.shape(x - 18.0, y, &speaker, color);
            if level > 0.0 {
                self.canvas.arc(x - 18.0, y, 7.0, 2.0, -45.0, 90.0, color);
            }
            let thickness = mix(BAR_THICKNESS, BAR_FOCUSED, focus);
            let bar = Rect::new(x, y - thickness / 2.0, width, thickness);
            self.draw_bar(bar, level, self.ink(1.0) & WHITE, mix(0.85, 1.0, focus) * opacity);
        }
    }

    // The middle of the first dot. All of them together are centered.
    fn dots_spot(&self) -> (f32, f32) {
        let is_small = cast::HAS_SETTINGS && self.tab == Tab::Music && !self.has_track();
        let (width, y) = if is_small { (EMPTY_SIZE.0, EMPTY_SIZE.1 - 6.0) } else { (PANEL_WIDTH, DOTS_Y) };
        ((width - DOTS_GAP * (tabs(is_shown).len() - 1) as f32) / 2.0, y)
    }

    fn dot_at(&self, x: f32, y: f32) -> Option<Tab> {
        let (first, middle) = self.dots_spot();
        let place = ((x - first) / DOTS_GAP).round();
        let is_near = self.tab != Tab::Loft && place >= 0.0 && (y - middle).abs() < 7.0;
        tabs(is_shown).get(is_near.then_some(place as usize)?).copied()
    }

    fn draw_dots(&self, left: f32, opacity: f32) {
        if self.tab == Tab::Loft {
            return;
        }
        let (first, y) = self.dots_spot();
        for (index, tab) in tabs(is_shown).into_iter().enumerate() {
            let is_hovered = tab != self.tab && self.hovered == Some(Command::Show(tab));
            let radius = if is_hovered { 3.0 } else { 2.0 };
            let area = Rect::new(left + first + DOTS_GAP * index as f32 - radius, y - radius, 2.0 * radius, 2.0 * radius);
            let strength = if tab == self.tab { 0.9 } else if is_hovered { 0.7 } else { 0.3 };
            self.canvas.fill(area, radius, self.ink(strength * opacity));
        }
    }

    fn draw_chat(&self, left: f32, opacity: f32) {
        let chat = &self.chat;
        self.draw_logo(left, opacity);
        self.draw_heading(left, opacity);
        if self.is_chat_empty() {
            self.draw_empty_chat(left, opacity);
        } else {
            self.draw_talk(left, opacity);
        }
        let spot = Rect { x: left + ASK_BOX.x, ..ASK_BOX };
        let bright = chat.typing || self.hovered == Some(Command::Ask);
        self.canvas.fill(spot, 16.0, self.ink(if bright { 0.22 } else { 0.14 } * opacity));
        let line = Rect::new(spot.x + 14.0, spot.y, spot.w - 28.0, spot.h);
        if chat.draft.is_empty() && !chat.typing {
            self.canvas.text(settings::now().agent.invites(), TEXT, ANSWER_SIZE, self.ink(0.6 * opacity), line, Align::Left);
            return;
        }
        self.draw_draft(&chat.draft, ANSWER_SIZE, line, opacity);
    }

    fn draw_draft(&self, draft: &[u16], size: f32, line: Rect, opacity: f32) {
        let draft = String::from_utf16_lossy(draft);
        let (shown, width) = tail_of(&self.canvas, &draft, size, line.w - 4.0);
        self.canvas.text(shown, TEXT, size, self.ink(opacity), line, Align::Left);
        if self.chat.typing {
            let tall = size + 3.0;
            let caret = Rect::new(line.x + width + 1.0, line.y + (line.h - tall) / 2.0, 1.5, tall);
            self.canvas.fill(caret, 0.7, self.ink(opacity));
        }
    }

    // What you asked and what it says.
    fn draw_talk(&self, left: f32, opacity: f32) {
        let chat = &self.chat;
        let asked = !chat.question.is_empty();
        if asked {
            let width = self.canvas.measure(&chat.question, TEXT, ANSWER_SIZE, 10_000.0).0.min(LONGEST_BUBBLE - GEAR_ROOM) + 1.0;
            let right = left + LOGO.0 - 17.0 - GEAR_ROOM;
            let mine = Rect::new(right - width - 24.0, 9.0, width + 24.0, 25.0);
            self.canvas.fill(mine, 12.5, self.ink(0.24 * opacity));
            let line = Rect::new(mine.x + 12.0, mine.y, width, mine.h);
            self.canvas.text(&chat.question, TEXT, ANSWER_SIZE, self.ink(opacity), line, Align::Left);
        }
        let (remark, idle, thinking) = self.draw_talker(left, opacity);
        let answer = match chat {
            _ if remark.is_some() => remark.unwrap_or_default(),
            _ if !asked => idle,
            chat if chat.thinking => thinking,
            chat => chat.said(),
        };
        let place = self.answer_area();
        let (width, height) = self.canvas.measure(answer, TEXT, ANSWER_SIZE, place.w);
        let height = height.clamp(ANSWER_LINE, place.h);
        let area = Rect { x: left + place.x, y: place.y + place.h - height, h: height, ..place };
        let bubble = Rect::new(area.x - 10.0, area.y - 3.0, width + 20.0, height + 6.0);
        self.canvas.fill(bubble, 11.0, self.ink(0.1 * opacity));
        self.canvas.paragraph(answer, TEXT, ANSWER_SIZE, self.ink(0.9 * opacity), area, if remark.is_some() { 0.0 } else { chat.scroll });
        let whole = self.canvas.measure(&chat.answer, TEXT, ANSWER_SIZE, area.w).1;
        if whole > place.h && remark.is_none() {
            let (top, length) = (area.y + height * chat.scroll / whole, height * place.h / whole);
            self.canvas.fill(Rect::new(area.x + area.w + 14.0, top, 3.0, length), 1.5, self.ink(0.35 * opacity));
        }
    }

    fn draw_emojis(&self, spots: Vec<Rect>, opacity: f32) {
        let emojis = self.voice.ping.iter().flat_map(|ping| &ping.emojis);
        for (spot, url) in spots.into_iter().zip(emojis) {
            if let Some(emoji) = self.faces.get(url).and_then(Option::as_ref) {
                let (width, height) = emoji.size();
                let scale = spot.w / width.max(height);
                let (w, h) = (width * scale, height * scale);
                let area = Rect::new(spot.x + (spot.w - w) / 2.0, spot.y + (spot.h - h) / 2.0, w, h);
                self.canvas.picture(emoji, area, 1.0, opacity);
            } else {
                self.canvas.fill(spot, 4.0, self.ink(0.14 * opacity));
            }
        }
    }

    // What the closed island shows otherwise makes room for the ping first.
    fn without_ping(&self) -> f32 {
        (1.0 - 2.0 * self.ping_box.value).clamp(0.0, 1.0)
    }

    fn draw_ping_box(&self, body: Rect, opacity: f32) {
        let Some(ping) = self.voice.ping.as_ref().filter(|_| opacity > 0.0) else { return };
        let face = Rect::new(body.x + 14.0, 12.0, 32.0, 32.0);
        self.draw_portrait(ping.picture.as_ref(), &ping.from, &ping.from, face, 14.0, opacity);
        let line = Rect::new(body.x + 56.0, 10.0, body.w - 72.0, 18.0);
        self.draw_sender(ping, line, opacity);
        let text = Rect { y: 28.0, ..line };
        let spots = self.canvas.text(&ping.text, TEXT, 13.0, self.ink(0.85 * opacity), text, Align::Left);
        self.draw_emojis(spots, opacity);
    }

    fn draw_sender(&self, ping: &Ping, line: Rect, opacity: f32) {
        let room = if ping.place.is_empty() { line.w } else { PING_NAME_WIDTH };
        let taken = self.canvas.measure(&ping.from, BOLD, 13.0, 1000.0).0.min(room) + 8.0;
        self.canvas.text(&ping.from, BOLD, 13.0, self.ink(opacity), Rect { w: room, ..line }, Align::Left);
        let place = Rect { x: line.x + taken, w: line.w - taken, ..line };
        if place.w > 30.0 {
            self.canvas.text(&ping.place, TEXT, 12.0, self.ink(0.6 * opacity), place, Align::Left);
        }
    }

    fn draw_voice(&self, left: f32, opacity: f32) {
        let ping = self.voice.ping.as_ref().map(|ping| (ping, ago(ping.at.elapsed().as_secs())));
        let latest = ping.as_ref().map(|(ping, ago)| format!("{ago} · {}: {}", ping.from, ping.text));
        let status = match &self.voice {
            voice if !voice.ready => voice.note.as_str(),
            _ if self.shows_ping_in_call() => "Back to the call",
            voice if voice.call.is_some() && latest.is_some() => latest.as_deref().unwrap_or_default(),
            voice if voice.deafened => "Deafened",
            voice if voice.muted => "Muted",
            _ => "Mic on",
        };
        self.draw_logo(left, opacity);
        self.draw_heading(left, opacity);
        let line = Rect::new(left + 22.0, 33.0, PANEL_WIDTH - 64.0, 20.0);
        let on_ping = self.hovered == Some(Command::Pings);
        let strength = if on_ping && self.voice.call.is_some() { 1.0 } else { 0.78 };
        let spots = self.canvas.text(status, TEXT, 13.0, self.ink(strength * opacity), line, Align::Left);
        self.draw_emojis(spots, opacity);
        if let Some((x, y)) = self.arrow_spot() {
            let is_hovered = self.hovered == Some(Command::ToPing);
            let (size, strength) = if is_hovered { (14.0, 1.0) } else { (12.0, 0.78) };
            let area = Rect::new(left + x - 12.0, y - 10.0, 24.0, 20.0);
            self.canvas.text("\u{E72A}", ICONS, size, self.ink(strength * opacity), area, Align::Center);
        }

        if self.voice.call.is_some() && !self.shows_ping_in_call() {
            self.draw_people(left, opacity);
        } else if let Some((ping, ago)) = &ping {
            let from = Rect::new(left + PING_AREA.x, PING_AREA.y, PING_AREA.w - 52.0, 18.0);
            self.draw_sender(ping, from, opacity);
            let room = if ping.link.is_some() { 18.0 } else { 0.0 };
            let when = Rect::new(left + PING_AREA.x, PING_AREA.y, PING_AREA.w - room, 18.0);
            self.canvas.text(ago, TEXT, 12.0, self.ink(0.55 * opacity), when, Align::Right);
            let text = Rect::new(from.x, from.y + 18.0, PING_AREA.w, PING_AREA.h - 18.0);
            let spots = self.canvas.lines(&ping.text, TEXT, 13.0, self.ink(if on_ping { 1.0 } else { 0.85 } * opacity), text);
            self.draw_emojis(spots, opacity);
        } else if self.voice.ready {
            let area = Rect::new(left + 22.0, PEOPLE_Y - 11.0, PANEL_WIDTH - 44.0, 22.0);
            let asks = self.asks_for_pings();
            let note = if asks { "Want to see your pings? Click here" } else { "Nobody's pinged you" };
            let opacity = if on_ping { opacity / 0.55 } else { opacity };
            self.canvas.text(note, TEXT, 13.0, self.ink(0.55 * opacity), area, Align::Center);
        }

        let y = CONTROLS_Y + 8.0 * (1.0 - opacity);
        for (index, command) in self.controls().iter().copied().enumerate() {
            let x = left + self.control_spot(index).0;
            let (active, icon) = match command {
                Command::Mute if self.voice.muted || self.voice.deafened => (true, "\u{EC54}"),
                Command::Mute => (false, "\u{E720}"),
                Command::Deafen => (self.voice.deafened, "\u{E7F6}"),
                _ => (true, "\u{E778}"),
            };
            let focus = self.button_focus[index].value;
            let radius = VOICE_RADIUS + 1.5 * focus;
            let circle = Rect::new(x - radius, y - radius, radius * 2.0, radius * 2.0);
            let ready = if self.voice.ready { 1.0 } else { 0.6 };
            let (fill, color) = if active {
                (fade(RED, opacity), fade(WHITE, opacity))
            } else {
                (self.ink((0.14 + 0.1 * focus.max(0.0)) * opacity), self.ink(ready * opacity))
            };
            self.canvas.fill(circle, radius, fill);
            self.canvas.text(icon, ICONS, 17.0, color, circle, Align::Center);
        }
        self.draw_slider(left, opacity);
    }

    fn draw_shelf(&self, left: f32, opacity: f32) {
        let count = self.shelf.files.len();
        let status = match (self.page, count) {
            (Page::Cast(page), _) => self.cast_page_words(page),
            (Page::Notes, _) => "Things you copied. Open one or drag it out".into(),
            (Page::Note(_), _) => "Click to copy it, or drag it where you need it".into(),
            _ if self.carrying => {
                let point = pointer();
                match self.pocket(point.x, point.y) {
                    Pocket::Hold => cast::HOLDS.into(),
                    Pocket::Zip => "Let go, then click the box when you're ready".into(),
                    Pocket::Shrink => cast::SHRINKS.into(),
                }
            }
            _ if self.renaming.is_some() => "Enter to save it, Esc to leave it".into(),
            _ if matches!(self.hovered, Some(Command::RenameFile(_))) => "Click to give it a new name".into(),
            _ if self.shows_zip() && matches!(self.hovered, Some(Command::File(_))) => {
                let is_in = self.hovered_file().is_some_and(|file| self.to_zip.contains(file));
                if is_in { "Click to take it out of the box" } else { "Click to put it in the box" }.into()
            }
            _ if self.news.is_some() => self.news.clone().unwrap_or_default(),
            _ if !self.to_zip.is_empty() => "Click files to add them, then the box to zip".into(),
            _ if self.trouble.is_some() => self.trouble.clone().unwrap_or_default(),
            (_, 0) => cast::KEEPS_NONE.into(),
            (_, 1) => cast::KEEPS_ONE.into(),
            _ => cast::KEEPS_MORE.into(),
        };
        self.draw_logo(left, opacity);
        self.draw_heading(left, opacity);
        let line = Rect::new(left + 22.0, 33.0, PANEL_WIDTH - 64.0, 20.0);
        self.canvas.text(&status, TEXT, 13.0, self.ink(0.78 * opacity), line, Align::Left);
        self.draw_wardrobe(left, opacity);
        if !self.notes.is_empty() {
            let grown = if self.hovered == Some(Command::Notes) { 1.0 } else { 0.0 };
            let (x, y, size) = (left + NOTES_SPOT.0, NOTES_SPOT.1, 16.0 + 2.0 * grown);
            let area = Rect::new(x - size / 2.0, y - size / 2.0, size, size);
            self.canvas.fill(area, 3.0, fade(STICKY, opacity));
            self.canvas.text(&self.notes.len().to_string(), BOLD, 10.0, fade(DARK, opacity), area, Align::Center);
        }
        match self.page {
            Page::Files if self.carrying => self.draw_pockets(left, opacity),
            Page::Files => {
                self.draw_behind(left, opacity);
                self.draw_files(left, opacity);
            }
            Page::Cast(page) => self.draw_cast_page(page, left, opacity),
            Page::Notes => self.draw_notes(left, opacity),
            Page::Note(spot) => {
                let is_hovered = self.hovered == Some(Command::Note(spot));
                let color = if is_hovered { mix_color(STICKY, WHITE, 0.4) } else { STICKY };
                let area = Rect { x: left + PAGE_AREA.x, ..PAGE_AREA };
                self.canvas.fill(area, 4.0, fade(color, opacity));
                let words = Rect::new(area.x + 10.0, area.y + 6.0, area.w - 20.0, area.h - 10.0);
                // shortcut: a longer note ends in dots here, dragging or copying it still gives all of it.
                self.canvas.lines(self.notes.get(spot).map_or("", |note| note.trim()), TEXT, 12.0, fade(DARK, opacity), words);
            }
        }
        self.draw_on_shelf(left, opacity);
    }

    fn told(&self, told: Told) -> Option<&'static str> {
        self.clip_news.filter(|_| self.clip_news_is == told).map(|(news, _)| news)
    }

    fn draw_clips(&self, left: f32, opacity: f32) {
        let recording = self.recording_since.map(|since| format!("Recording {}", clock(since.elapsed().as_secs_f64())));
        let status = match self.hovered {
            _ if let Some((news, _)) = &self.clip_news => (*news).into(),
            Some(Command::StopKeeping) => format!("Stop keeping the last {} seconds", settings::now().clip_seconds).into(),
            Some(Command::RemoveClip(_)) => "Delete this clip".into(),
            Some(Command::Clip(_)) => "Watch it in your video player".into(),
            Some(Command::EditClip(_)) => "Cut it or make it smaller".into(),
            Some(Command::MoreClips) if self.has_older_clips() => "Older clips".into(),
            Some(Command::MoreClips) => "Back to the newest".into(),
            Some(Command::Microphone) if self.recorder.hears() => "Your voice is in it, click to leave it out".into(),
            Some(Command::Microphone) => "Click to get your voice in it too".into(),
            Some(Command::LastSeconds) if !self.recorder.keeps => "It's off, click to turn it back on".into(),
            Some(Command::LastSeconds) if self.has_save_key => format!("Save the last {} seconds, or press Alt+F10", settings::now().clip_seconds).into(),
            Some(Command::LastSeconds) => format!("Save the last {} seconds", settings::now().clip_seconds).into(),
            _ if let Some(recording) = recording => recording,
            _ if self.clips.is_empty() => "Your clips will show up here".into(),
            _ if self.clips.len() == 1 => "1 clip".into(),
            _ => format!("{} clips", self.clips.len()),
        };
        self.draw_logo(left, opacity);
        self.draw_heading(left, opacity);
        let failed = self.told(Told::Failed).or(self.told(Told::CopyFailed));
        let said_in = |usual: f32, opacity: f32| if failed.is_some() { fade(mix_color(RED_TEXT.0, RED_TEXT.1, self.darkness()), opacity) } else { self.ink(usual * opacity) };
        if let Some(editor) = self.editing() {
            let made = self.made(&editor.clip).map(|made| if made == "now" { "just now".into() } else { format!("{made} ago") });
            if let Some(said) = failed.or(self.told(Told::Plainly)).map(String::from).or(made) {
                let from = self.title_spot().w + 16.0;
                let line = Rect::new(left + from, 11.0, 330.0 - GEAR_ROOM - from, 24.0);
                self.canvas.text(&said, TEXT, 12.0, said_in(0.6, opacity), line, Align::Left);
            }
            let news = editor.is_copied().then(|| self.told(Told::Copied).unwrap_or("Copied"));
            let is_void = news.is_some() || self.told(Told::CopyFailed).is_some();
            self.draw_editor(editor, left, opacity, (news, is_void));
            return;
        }
        let whole = opacity;
        let opacity = match &self.landing {
            Some(landing) => {
                let (editor, row) = landing.shows();
                if editor > 0.0 {
                    self.draw_editor(&landing.editor, left, editor * opacity, (Some("Copied"), true));
                }
                row * opacity
            }
            None => opacity,
        };
        let line = Rect::new(left + 22.0, 33.0, PANEL_WIDTH - 64.0, 20.0);
        // The picture flies over it first.
        let is_clear = self.landing.as_ref().map_or(1.0, |landing| landing.way().powi(3));
        self.canvas.text(&status, TEXT, 13.0, said_in(0.78 * is_clear, opacity), line, Align::Left);

        let place = |spot: usize| Rect::new(left + CLIP_ROW.x + CLIP_GAP * spot as f32, CLIP_ROW.y, CLIP_SIZE.0, CLIP_SIZE.1);
        if self.clips.is_empty() {
            let area = Rect::new(left + CLIP_ROW.x, CLIP_ROW.y, PANEL_WIDTH - 44.0, 62.0);
            self.canvas.fill(area, 14.0, self.ink(0.08 * opacity));
            self.canvas.text("\u{E714}", ICONS, 26.0, self.ink(0.2 * opacity), area, Align::Center);
        }
        let landing = self.landing.as_ref().filter(|landing| self.shown_clips().contains(&landing.clip));
        for (spot, clip) in self.shown_clips().iter().enumerate() {
            let mut area = place(spot);
            let mut picture = self.icons.get(clip).and_then(Option::as_ref);
            match landing {
                Some(landing) if *clip == landing.clip && landing.is_flying() => continue,
                Some(landing) if *clip == landing.clip => {
                    self.draw_glow(area, landing.glow() * opacity);
                    picture = picture.or(landing.editor.frame.as_ref());
                }
                Some(landing) if landing.is_new => area.x -= CLIP_GAP * (1.0 - landing.way()),
                _ => {}
            }
            let is_hovered = [Command::Clip(spot), Command::RemoveClip(spot), Command::EditClip(spot)].map(Some).contains(&self.hovered);
            let hover = if is_hovered { 1.5 } else { 0.0 };
            let grown = if spot == 0 && self.first_clip == 0 { hover - 22.0 * (1.0 - self.clip_pop.value) } else { hover };
            let area = Rect::new(area.x - grown, area.y - grown, area.w + 2.0 * grown, area.h + 2.0 * grown);
            match picture {
                Some(picture) => self.canvas.picture(picture, area, 7.0, opacity),
                None => self.canvas.fill(area, 7.0, self.ink(0.14 * opacity)),
            }
            if is_hovered {
                let (x, y) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
                self.canvas.fill(Rect::new(x - 12.0, y - 12.0, 24.0, 24.0), 12.0, fade(DARK, 0.75 * opacity));
                self.canvas.shape(x, y, &[(-2.5, -4.0), (4.0, 0.0), (-2.5, 4.0)], fade(WHITE, opacity));
                let cross = Rect::new(place(spot).x + CLIP_CROSS.0 - 7.0, CLIP_ROW.y + CLIP_CROSS.1 - 7.0, 14.0, 14.0);
                self.canvas.fill(cross, 7.0, fade(if self.hovered == Some(Command::RemoveClip(spot)) { RED } else { DARK }, opacity));
                self.canvas.text("\u{E711}", ICONS, 6.5, fade(WHITE, opacity), cross, Align::Center);
                let edit = Rect::new(place(spot).x + CLIP_EDIT.0 - 7.0, CLIP_ROW.y + CLIP_EDIT.1 - 7.0, 14.0, 14.0);
                let is_on = self.hovered == Some(Command::EditClip(spot));
                self.canvas.fill(edit, 7.0, fade(if is_on { WHITE } else { DARK }, opacity));
                self.canvas.text("\u{E70F}", ICONS, 7.5, fade(if is_on { DARK } else { WHITE }, opacity), edit, Align::Center);
            }
            self.draw_clip_line(clip, area, opacity);
        }
        if self.clips.len() > CLIPS_SHOWN {
            let is_hovered = self.hovered == Some(Command::MoreClips);
            let area = place(CLIPS_SHOWN - 1);
            self.canvas.fill(area, 7.0, self.ink(if is_hovered { 0.24 } else { 0.14 } * opacity));
            if self.has_older_clips() {
                let older = self.clips.len() - people_shown(self.clips.len(), self.first_clip, CLIPS_SHOWN).end;
                self.canvas.text(&format!("+{older}"), BOLD, 14.0, self.ink(opacity), area, Align::Center);
            } else {
                self.canvas.text("\u{E72B}", ICONS, 13.0, self.ink(opacity), area, Align::Center);
            }
        }

        if let Some(landing) = landing.filter(|landing| landing.is_flying())
            && let Some(spot) = self.shown_clips().iter().position(|clip| *clip == landing.clip)
        {
            self.draw_landing(landing, place(spot), left, whole);
        }

        let y = CONTROLS_Y + 8.0 * (1.0 - opacity);
        let lit = |is_on: bool, focus: f32| if is_on { self.ink(0.92 * opacity) } else { self.ink((0.14 + 0.1 * focus.max(0.0)) * opacity) };
        let on_lit = |is_on: bool| if is_on { fade(mix_color(DARK, WHITE, self.darkness()), opacity) } else { self.ink(opacity) };
        for (index, command) in self.controls().iter().copied().enumerate() {
            let (x, focus) = (left + self.control_spot(index).0, self.button_focus[index].value);
            let radius = 16.0 + 1.5 * focus;
            let circle = Rect::new(x - radius, y - radius, radius * 2.0, radius * 2.0);
            if command == Command::Microphone {
                let hears = self.recorder.hears();
                self.canvas.fill(circle, radius, lit(hears, focus));
                self.canvas.text(if hears { "\u{E720}" } else { "\u{EC54}" }, ICONS, 15.0, on_lit(hears), circle, Align::Center);
            } else if command == Command::LastSeconds {
                let ready = if self.recorder.keeps { 1.0 } else { 0.4 };
                self.canvas.fill(circle, radius, lit(false, focus));
                let color = self.ink(ready * opacity);
                let arc = (0..=28).map(|step| (step as f32 * 10.0 - 90.0).to_radians()).map(|angle| (9.0 * angle.cos(), 9.0 * angle.sin()));
                self.canvas.shape(x, y, &arc.clone().chain(arc.rev()).collect::<Vec<_>>(), color);
                self.canvas.shape(x, y, &[(-3.0, -9.0), (0.5, -11.5), (0.5, -6.5)], color);
                self.canvas.fill(Rect::new(x - 4.0, y - 4.0, 8.0, 8.0), 4.0, fade(RED, ready * opacity));
            } else if self.recorder.records {
                self.canvas.fill(circle, radius, fade(RED, opacity));
                self.canvas.fill(Rect::new(x - 5.0, y - 5.0, 10.0, 10.0), 2.0, fade(WHITE, opacity));
            } else {
                self.canvas.fill(circle, radius, lit(false, focus));
                self.canvas.fill(Rect::new(x - 6.5, y - 6.5, 13.0, 13.0), 6.5, fade(RED, opacity));
            }
        }
        if self.recorder.keeps && matches!(self.hovered, Some(Command::LastSeconds | Command::StopKeeping)) {
            let cross = Rect::new(left + KEEP_CROSS.0 - 8.0, KEEP_CROSS.1 - 8.0, 16.0, 16.0);
            let color = if self.hovered == Some(Command::StopKeeping) { RED } else { DARK };
            self.canvas.fill(cross, 8.0, fade(color, opacity));
            self.canvas.text("\u{E711}", ICONS, 7.5, fade(WHITE, opacity), cross, Align::Center);
        }
    }

    fn draw_editor(&self, editor: &Editor, left: f32, opacity: f32, news: (Option<&str>, bool)) {
        let focus = self.button_focus.each_ref().map(|focus| focus.value);
        editor.draw(&self.canvas, left, opacity, self.hovered, &focus, news, |opacity| self.ink(opacity), mix_color(DARK, WHITE, self.darkness()));
    }

    fn draw_clip_line(&self, clip: &str, area: Rect, opacity: f32) {
        if let Some(length) = self.clip_lengths.get(clip) {
            let line = Rect::new(area.x, CLIP_ROW.y + CLIP_SIZE.1 + 3.0, area.w, 15.0);
            let made = self.made(clip).map_or(String::new(), |made| format!(" \u{B7} {made}"));
            self.canvas.text(&(clock(*length) + &made), TEXT, 11.0, self.ink(0.85 * opacity), line, Align::Center);
        }
    }

    fn draw_glow(&self, area: Rect, strength: f32) {
        for (by, part) in [(5.0, 0.16), (3.0, 0.3), (1.5, 0.75)] {
            let around = Rect::new(area.x - by, area.y - by, area.w + 2.0 * by, area.h + 2.0 * by);
            self.canvas.fill(around, 7.0 + by, fade(WHITE, part * strength));
        }
    }

    fn draw_landing(&self, landing: &Landing, place: Rect, left: f32, opacity: f32) {
        let way = landing.way();
        let area = landing.spot(Rect { x: place.x - left, ..place });
        let area = Rect { x: left + area.x, ..area };
        self.draw_glow(area, landing.glow() * opacity);
        for (by, strength) in [(5.0, 0.06), (3.0, 0.08), (1.0, 0.12)] {
            let shadow = Rect::new(area.x - by, area.y - by + 3.0, area.w + 2.0 * by, area.h + 2.0 * by);
            self.canvas.fill(shadow, 7.0 + by, fade(DARK, strength * landing.lift() * opacity));
        }
        let icon = self.icons.get(&landing.clip).and_then(Option::as_ref);
        match (&landing.editor.frame, icon) {
            (Some(frame), Some(icon)) => {
                self.canvas.picture(frame, area, 7.0, opacity);
                self.canvas.picture(icon, area, 7.0, way * opacity);
            }
            (Some(picture), None) | (None, Some(picture)) => self.canvas.picture(picture, area, 7.0, opacity),
            (None, None) => self.canvas.fill(area, 7.0, self.ink(0.14 * opacity)),
        }
        self.draw_clip_line(&landing.clip, place, way * way * opacity);
    }

    // On the small island: a check for a saved clip, red while it records.
    fn draw_recording_mark(&self, x: f32, opacity: f32) {
        let middle = COMPACT_HEIGHT / 2.0;
        if matches!(self.clip_news, Some(("Saved", _))) {
            self.canvas.text("\u{E73E}", ICONS, 10.0, fade(WHITE, opacity), Rect::new(x - 8.0, middle - 8.0, 16.0, 16.0), Align::Center);
        } else if self.recorder.records {
            self.canvas.fill(Rect::new(x - 2.5, middle - 2.5, 5.0, 5.0), 2.5, fade(RED, opacity));
        }
    }

    fn draw_notes(&self, left: f32, opacity: f32) {
        for (spot, note) in self.notes.iter().enumerate() {
            let Rect { x, y, w, h } = page_cell(spot, NOTES_ACROSS, NOTES_DOWN);
            let x = left + x;
            let hovered = [Command::Note(spot), Command::RemoveNote(spot)].map(Some).contains(&self.hovered);
            let color = if hovered { mix_color(STICKY, WHITE, 0.4) } else { STICKY };
            self.canvas.fill(Rect::new(x, y, w, h), 3.0, fade(color, opacity));
            let words = Rect::new(x + 6.0, y, w - 12.0 - if hovered { 14.0 } else { 0.0 }, h);
            let start: String = note.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(60).collect();
            self.canvas.text(&start, TEXT, 11.0, fade(DARK, opacity), words, Align::Left);
            if hovered {
                let is_red = self.hovered == Some(Command::RemoveNote(spot));
                let cross = Rect::new(x + w - 18.0, y, 16.0, h);
                let color = fade(if is_red { RED } else { DARK }, opacity);
                self.canvas.text("\u{E711}", ICONS, 7.5, color, cross, Align::Center);
            }
        }
    }

    fn draw_pockets(&self, left: f32, opacity: f32) {
        let point = pointer();
        let chosen = self.pocket(point.x, point.y);
        for (pocket, Rect { x, y, w, h }, icon, name) in POCKETS {
            let is_chosen = pocket == chosen;
            let strength = if is_chosen { 1.0 } else { 0.6 };
            self.canvas.fill(Rect::new(left + x, y, w, h), 14.0, self.ink(if is_chosen { 0.26 } else { 0.1 } * opacity));
            let row = |top: f32, tall: f32| Rect::new(left + x, y + top, w, tall);
            self.canvas.text(icon, ICONS, 24.0, self.ink(strength * opacity), row(14.0, 30.0), Align::Center);
            self.canvas.text(name, BOLD, 12.5, self.ink(strength * opacity), row(50.0, 18.0), Align::Center);
        }
    }

    fn draw_zip_box(&self, left: f32, opacity: f32) {
        let is_hovered = self.hovered == Some(Command::Zip);
        let size = FILE_SIZE + if is_hovered { 6.0 } else { 3.0 };
        let x = left + ZIP_BUTTON.x + ZIP_BUTTON.w / 2.0;
        let tile = Rect::new(x - size / 2.0, FILE_Y - size / 2.0, size, size);
        self.canvas.fill(tile, 10.0, self.ink(if is_hovered { 0.3 } else { 0.16 } * opacity));
        pixels::draw_zip_box(&self.canvas, (x, FILE_Y), self.to_zip.len(), opacity);
        let label = Rect::new(x - 29.0, FILE_Y + 24.0, 58.0, 16.0);
        self.canvas.text(&format!("Zip {}", self.to_zip.len()), BOLD, 11.5, self.ink(opacity), label, Align::Center);
    }

    fn draw_files(&self, left: f32, opacity: f32) {
        let count = self.shelf.files.len();
        if count == 0 {
            let area = Rect::new(left + 10.0, 64.0, PANEL_WIDTH - 20.0, 80.0);
            self.canvas.fill(area, 16.0, self.ink(0.08 * opacity));
        }

        if self.shows_zip() {
            self.draw_zip_box(left, opacity);
        }

        if count < self.file_places() {
            let (x, size) = match count {
                0 => (PANEL_WIDTH / 2.0, 40.0),
                _ => (PEOPLE_X + PEOPLE_GAP * count as f32, 30.0),
            };
            let area = Rect::new(left + x - 30.0, if count == 0 { 74.0 } else { FILE_Y - 30.0 }, 60.0, 60.0);
            self.canvas.text("\u{E7C3}", ICONS, size, self.ink(0.2 * opacity), area, Align::Center);
        }

        for (spot, file) in self.shown_files().iter().enumerate() {
            let x = left + PEOPLE_X + PEOPLE_GAP * spot as f32;
            let hovered = [Command::File(spot), Command::RemoveFile(spot), Command::RenameFile(spot)].map(Some).contains(&self.hovered);
            if let Some(icon) = self.icons.get(file).and_then(Option::as_ref) {
                let (width, height) = icon.size();
                let scale = (FILE_SIZE + if hovered { 3.0 } else { 0.0 }) / width.max(height);
                let (width, height) = (width * scale, height * scale);
                let area = Rect::new(x - width / 2.0, FILE_Y - height / 2.0, width, height);
                self.canvas.picture(icon, area, 3.0, opacity);
            } else {
                let half = FILE_SIZE / 2.0;
                let area = Rect::new(x - half, FILE_Y - half, FILE_SIZE, FILE_SIZE);
                self.canvas.fill(area, 8.0, self.ink(0.14 * opacity));
            }
            self.draw_dust(file, x, opacity);
            if self.to_zip.contains(file) {
                let badge = Rect::new(x + 9.0, FILE_Y + 7.0, 16.0, 16.0);
                self.canvas.fill(badge, 8.0, fade(DARK, opacity));
                self.canvas.text("\u{E7B8}", ICONS, 8.5, fade(WHITE, opacity), badge, Align::Center);
            }
            let name = Rect::new(x - 27.0, FILE_Y + 24.0, 54.0, 16.0);
            match &self.renaming {
                Some((renamed, typed)) if renamed == file => {
                    let area = self.name_box().unwrap_or(name);
                    let area = Rect { x: left + area.x, ..area };
                    self.canvas.fill(area, 7.0, self.ink(0.22 * opacity));
                    let line = Rect::new(area.x + 8.0, area.y, area.w - 16.0, area.h);
                    if typed.is_empty() {
                        self.canvas.text(shelf::name(file), TEXT, 12.0, self.ink(0.5 * opacity), line, Align::Left);
                    }
                    self.draw_draft(typed, 12.0, line, opacity);
                }
                // The box being typed in needs the room.
                Some(_) => {}
                None => {
                    if self.hovered == Some(Command::RenameFile(spot)) {
                        self.canvas.fill(Rect::new(x - 29.0, FILE_Y + 23.0, 58.0, 18.0), 6.0, self.ink(0.16 * opacity));
                    }
                    self.canvas.text(shelf::name(file), TEXT, 10.5, self.ink(0.85 * opacity), name, Align::Center);
                }
            }
            if hovered {
                let (cross_x, cross_y) = cross_spot(spot);
                let cross = Rect::new(left + cross_x - 8.0, cross_y - 8.0, 16.0, 16.0);
                let color = if self.hovered == Some(Command::RemoveFile(spot)) { RED } else { DARK };
                self.canvas.fill(cross, 8.0, fade(color, opacity));
                self.canvas.text("\u{E711}", ICONS, 7.5, fade(WHITE, opacity), cross, Align::Center);
            }
        }

        let hidden = count - self.shown_files().len();
        if hidden > 0 {
            let x = left + PEOPLE_X + PEOPLE_GAP * (self.file_places() - 1) as f32;
            let radius = FACE_RADIUS + if self.hovered == Some(Command::MoreFiles) { 1.5 } else { 0.0 };
            let area = Rect::new(x - radius, FILE_Y - radius, radius * 2.0, radius * 2.0);
            self.canvas.fill(area, radius, self.ink(0.14 * opacity));
            self.canvas.text(&format!("+{hidden}"), BOLD, 13.0, self.ink(opacity), area, Align::Center);
        }
    }

    fn draw_ring(&self, x: f32, opacity: f32) {
        let level = self.ring_level.value;
        self.canvas.arc(x, PEOPLE_Y, RING_RADIUS, 2.2, -90.0, 360.0, self.ink(0.16 * opacity));
        for (lap, color) in [(level.min(1.0), self.ink(0.9 * opacity)), (level - 1.0, fade(ORANGE, opacity))] {
            if lap > 0.0 {
                self.canvas.arc(x, PEOPLE_Y, RING_RADIUS, 2.2, -90.0, 360.0 * lap, color);
            }
        }
    }

    fn draw_face(&self, person: &Person, area: Rect, letter_size: f32, strength: f32) {
        self.draw_portrait(person.picture.as_ref(), &person.name, &person.id, area, letter_size, strength);
    }

    fn draw_portrait(&self, picture: Option<&String>, name: &str, id: &str, area: Rect, letter_size: f32, strength: f32) {
        let radius = area.w / 2.0;
        if let Some(face) = picture.and_then(|url| self.faces.get(url)?.as_ref()) {
            self.canvas.picture(face, area, radius, strength);
        } else {
            let color = PEOPLE_COLORS[id.bytes().map(usize::from).sum::<usize>() % PEOPLE_COLORS.len()];
            self.canvas.fill(area, radius, fade(color, strength));
            let letter = name.chars().next().map(|letter| letter.to_uppercase().to_string());
            let letter = letter.unwrap_or_default();
            self.canvas.text(&letter, BOLD, letter_size, fade(WHITE, strength), area, Align::Center);
        }
    }

    // Closed from the Discord tab, the small island shows who is in the call.
    fn has_small_faces(&self) -> bool {
        self.tab == Tab::Discord && !self.people().is_empty()
    }

    fn small_faces_width(&self) -> f32 {
        let hidden = self.people().len() > self.shown_people().len();
        72.0 + SMALL_FACE_GAP * (self.shown_people().len() + hidden as usize) as f32
    }

    fn draw_small_faces(&self, left: f32, opacity: f32) {
        let circle = |spot: usize, radius: f32| {
            let x = left + 24.0 + SMALL_FACE_GAP * spot as f32;
            Rect::new(x - radius, COMPACT_HEIGHT / 2.0 - radius, radius * 2.0, radius * 2.0)
        };
        let people = self.shown_people();
        for (spot, person) in people.iter().enumerate() {
            if person.talking && !person.silenced {
                self.canvas.fill(circle(spot, SMALL_FACE + 2.0), SMALL_FACE + 2.0, fade(GREEN, opacity));
            }
            let strength = opacity * if person.muted || person.silenced { 0.5 } else { 1.0 };
            self.draw_face(person, circle(spot, SMALL_FACE), 11.0, strength);
        }
        let hidden = self.people().len() - people.len();
        if hidden > 0 {
            let area = circle(people.len(), SMALL_FACE);
            self.canvas.fill(area, SMALL_FACE, fade(WHITE, 0.14 * opacity));
            self.canvas.text(&format!("+{hidden}"), BOLD, 10.0, fade(WHITE, opacity), area, Align::Center);
        }
    }

    fn draw_people(&self, left: f32, opacity: f32) {
        let circle = |spot: usize, radius: f32| {
            let x = left + PEOPLE_X + PEOPLE_GAP * spot as f32;
            Rect::new(x - radius, PEOPLE_Y - radius, radius * 2.0, radius * 2.0)
        };
        let grown = |command| if self.hovered == Some(command) { 1.5 } else { 0.0 };
        for (spot, person) in self.shown_people().iter().enumerate() {
            let strength = opacity * if person.muted || person.silenced { 0.5 } else { 1.0 };
            let mut radius = FACE_RADIUS + grown(Command::Person(spot));
            if self.person_level(person).is_some() {
                radius = mix(radius, FACE_RADIUS - 1.0, self.ring_shown.value);
                self.draw_ring(left + PEOPLE_X + PEOPLE_GAP * spot as f32, opacity * self.ring_shown.value);
            }
            if person.talking && !person.silenced {
                self.canvas.fill(circle(spot, radius + 1.5), radius + 1.5, fade(GREEN, opacity));
                radius -= 1.0;
            }
            let area = circle(spot, radius);
            self.draw_face(person, area, 15.0, strength);
            if person.silenced {
                let badge = Rect::new(area.x + area.w - 14.0, area.y + area.h - 14.0, 16.0, 16.0);
                self.canvas.fill(badge, 8.0, fade(RED, opacity));
                self.canvas.text("\u{E74F}", ICONS, 9.0, fade(WHITE, opacity), badge, Align::Center);
            }
            let name = Rect::new(circle(spot, 27.0).x, PEOPLE_Y + 20.0, 54.0, 16.0);
            self.canvas.text(&person.name, TEXT, 10.5, self.ink(0.85 * strength), name, Align::Center);
        }
        let hidden = self.people().len() - self.shown_people().len();
        if hidden > 0 {
            let radius = FACE_RADIUS + grown(Command::MorePeople);
            let area = circle(PEOPLE_SHOWN - 1, radius);
            self.canvas.fill(area, radius, self.ink(0.14 * opacity));
            self.canvas.text(&format!("+{hidden}"), BOLD, 13.0, self.ink(opacity), area, Align::Center);
        }
    }
    fn draw_icon(&self, command: Command, x: f32, y: f32, scale: f32, color: u32) {
        match command {
            Command::Shuffle => {
                let area = Rect::new(x - 16.0, y - 16.0, 32.0, 32.0);
                self.canvas.text("\u{E8B1}", ICONS, 17.0 * scale, color, area, Align::Center);
            }
            Command::Add => {
                let icon = match self.adding {
                    Adding::Ready => "\u{E710}",
                    Adding::Busy => "\u{E712}",
                    Adding::Added => "\u{E73E}",
                    Adding::Failed => "\u{E783}",
                };
                let area = Rect::new(x - 16.0, y - 16.0, 32.0, 32.0);
                self.canvas.text(icon, ICONS, 18.0 * scale, color, area, Align::Center);
            }
            Command::Toggle if self.media.playing => {
                let (w, h) = (6.0 * scale, 21.0 * scale);
                for offset in [-8.5, 2.5] {
                    let area = Rect::new(x + offset * scale, y - h / 2.0, w, h);
                    self.canvas.fill(area, 2.0 * scale, color);
                }
            }
            Command::Toggle => {
                let points = [(-6.0, -9.5), (10.0, 0.0), (-6.0, 9.5)];
                self.canvas.shape(x, y, &points.map(|(dx, dy)| (dx * scale, dy * scale)), color);
            }
            _ => {
                let side = if command == Command::Next { scale } else { -scale };
                for start in [-10.0, 0.5] {
                    let points = [(start, -5.5), (start + 9.0, 0.0), (start, 5.5)];
                    self.canvas.shape(x, y, &points.map(|(dx, dy)| (dx * side, dy * scale)), color);
                }
            }
        }
    }

    fn mouse_move(&mut self, x: f32, y: f32, button_down: bool) {
        if self.is_hidden() || self.is_strip() || self.dismissed {
            return;
        }
        if self.carries_someone(x, y, button_down) || self.pulls(x, y, button_down) {
            return;
        }
        if self.is_cutting() {
            let x = self.panel_point(x, y).0;
            if let Some(editor) = &mut self.editor {
                editor.held = editor.held.filter(|_| button_down);
                editor.drag(x);
            }
            self.draw();
            return;
        }
        self.dragging &= button_down;
        self.seeking = self.seeking.filter(|_| button_down);
        if self.seeking.is_some() {
            self.seeking = Some(progress_at(self.panel_point(x, y).0));
            self.retarget();
            return;
        }
        if self.dragging {
            self.drag_to(self.panel_point(x, y).0);
            return;
        }
        let scale = self.canvas.scale();
        let width = if self.expanded { self.width.target } else { self.width.value };
        let height = if self.expanded { self.height.target } else { self.height.value };
        let zone = if self.expanded { SAFE_ZONE } else { 0.0 };
        let body = Rect::new((CANVAS_WIDTH - width) / 2.0 - zone, 0.0, width + 2.0 * zone, height + zone);
        let inside = body.contains(x / scale, y / scale);
        if inside && !self.expanded {
            self.expand();
        } else if !inside && self.expanded && !self.chat.typing {
            self.collapse();
        }
        let (x, y) = self.panel_point(x, y);
        let hovered = self.control_at(x, y);
        self.pet(hovered, x);
        let on_title = self.tab == Tab::Music && self.expanded && TITLE_AREA.contains(x, y);
        let reading = on_title && self.title_length() > COLUMN_WIDTH;
        if reading != self.reading.is_some() {
            self.reading = reading.then(Instant::now);
            self.retarget();
        }
        let slider = if self.on_slider(x, y) { 1.0 } else { 0.0 };
        if hovered != self.hovered || slider != self.slider_focus.target {
            self.hovered = hovered;
            self.slider_focus.target = slider;
            self.retarget();
        }
    }

    fn mouse_down(&mut self, x: f32, y: f32) {
        self.pressed_at = (x, y);
        let (x, y) = self.panel_point(x, y);
        // The box covers the files next to it.
        if self.name_box().is_some_and(|area| area.contains(x, y)) {
            self.pressed = None;
            return;
        }
        if self.renaming.is_some() {
            self.end_typing();
        }
        if let Some(grip) = self.grip_at(x, y).filter(|_| self.control_at(x, y).is_none())
            && let Some(editor) = &mut self.editor
        {
            if editor.is_playing {
                editor.play(false);
            }
            editor.held = Some(grip);
            editor.drag(x);
            self.pressed = None;
            unsafe { SetCapture(self.window) };
            self.draw();
        } else if self.on_slider(x, y) {
            self.dragging = true;
            unsafe { SetCapture(self.window) };
            self.drag_to(x);
        } else if let Some(Command::Seek(_)) = self.control_at(x, y) {
            self.seeking = Some(progress_at(x));
            unsafe { SetCapture(self.window) };
            self.retarget();
        } else {
            self.pressed = self.control_at(x, y);
            let drags_file = matches!(self.pressed, Some(Command::File(_) | Command::RenameFile(_) | Command::Note(_) | Command::Clip(_)));
            if self.grabs(x, y) || drags_file {
                unsafe { SetCapture(self.window) };
            }
            self.retarget();
        }
    }

    fn skip(&mut self, side: f32) {
        self.skipped = side;
        self.notice(Moment::Skipped(side));
    }

    fn mouse_up(&mut self, x: f32, y: f32) {
        let _ = unsafe { ReleaseCapture() };
        let moved = (x - self.pressed_at.0).hypot(y - self.pressed_at.1);
        // Over a browser a click next to the buttons sends it away, also where the loft is pulled down.
        if self.presence == Presence::Tucked && self.is_cast_held() && self.pressed.is_none() && moved < DRAG_START * self.canvas.scale() {
            return self.send_away();
        }
        if self.put_down() {
            self.pressed = None;
            self.mouse_move(x, y, false);
            return;
        }
        if self.let_go_of_record() {
            self.pressed = None;
            self.mouse_move(x, y, false);
            return;
        }
        if self.is_dragging() {
            if self.seeking.is_some() {
                self.media.position = self.position();
                self.media.read_at = Some(Instant::now());
                let _ = self.commands.send(Command::Seek(self.media.position));
            }
            self.dragging = false;
            self.seeking = None;
            if self.editor.as_ref().is_some_and(|editor| matches!(editor.held, Some(Grip::From | Grip::To))) {
                self.notice(Moment::Trimmed);
            }
            self.let_go_of_cut();
            let _ = unsafe { ReleaseCapture() };
            self.draw();
            self.mouse_move(x, y, false);
            return;
        }
        let (x, y) = self.panel_point(x, y);
        let command = self.control_at(x, y);
        if let Some(command) = command.filter(|command| self.pressed == Some(*command)) {
            match command {
                Command::Previous => self.skip(-1.0),
                Command::Next => self.skip(1.0),
                Command::Shuffle => self.notice(Moment::Shuffled),
                _ => {}
            }
            let _ = match command {
                Command::Cast(part) => {
                    self.press_cast(part, x);
                    Ok(())
                }
                Command::Zip => {
                    let files = std::mem::take(&mut self.to_zip);
                    self.start_packing(Pocket::Zip, files.clone());
                    files.iter().for_each(|file| self.shelf.remove(file));
                    self.shelf_changed();
                    Ok(())
                }
                Command::Bandage => {
                    self.turn_to(Tab::Shelf);
                    Ok(())
                }
                Command::Notes => {
                    self.show_page(Page::Notes);
                    Ok(())
                }
                Command::Note(spot) => {
                    if self.page != Page::Note(spot) {
                        self.page = Page::Note(spot);
                    } else if self.notes.get(spot).is_some_and(|note| catcher::copy(self.window, note).is_ok()) {
                        self.page = Page::Notes;
                    }
                    Ok(())
                }
                Command::RemoveNote(spot) => {
                    self.notes.remove(spot);
                    if self.notes.is_empty() {
                        self.page = Page::Files;
                    }
                    Ok(())
                }
                Command::Show(tab) => {
                    self.turn_to(tab);
                    Ok(())
                }
                Command::Settings => {
                    self.open_options();
                    Ok(())
                }
                Command::Home => {
                    self.go_home();
                    Ok(())
                }
                Command::ClosePage => {
                    self.page = Page::Files;
                    Ok(())
                }
                Command::Open => {
                    let manager = settings::now().file_manager.as_str();
                    let its_name = manager[manager.rfind('\\').unwrap_or(0)..].to_lowercase();
                    let (program, link) = match self.tab {
                        Tab::Loft => return,
                        Tab::Clips => {
                            if let Some(folder) = recorder::folder().filter(|folder| std::fs::create_dir_all(folder).is_ok()) {
                                folder.to_str().map(|folder| shelf::open_file(folder.into()));
                            }
                            return;
                        }
                        Tab::Music if self.media.is_elsewhere() => {
                            let app = &self.media.app;
                            if !bring_up(|path| media::is_player(path, app)) {
                                open_link(&format!("shell:AppsFolder\\{app}"));
                            }
                            return;
                        }
                        Tab::Music => ("\\spotify.exe", "spotify:"),
                        Tab::Discord => ("\\discord.exe", "discord:"),
                        Tab::Claude if let Some(home) = settings::now().agent.home() => home,
                        Tab::Claude => return,
                        // The desktop is Explorer's too, so looking for its window would find that.
                        Tab::Shelf if manager.is_empty() => return open_link("explorer.exe"),
                        Tab::Shelf => (its_name.as_str(), manager),
                    };
                    if program.is_empty() || !bring_up(|path| path.ends_with(program)) {
                        open_link(link);
                    }
                    Ok(())
                }
                Command::ToPing => {
                    if let Some(link) = self.voice.ping.as_ref().and_then(|ping| ping.link.as_deref()) {
                        bring_up(|path| path.ends_with("\\discord.exe"));
                        open_link(link);
                    }
                    self.mark_ping_read();
                    Ok(())
                }
                Command::Add => {
                    self.add_to_playlist();
                    Ok(())
                }
                Command::Mute => self.requests.send(Request::Mute).map_err(drop),
                Command::Deafen => self.requests.send(Request::Deafen).map_err(drop),
                Command::Pings if self.voice.ping.is_some() => {
                    if self.voice.call.is_some() && !self.reading_ping {
                        self.reading_ping = true;
                    } else {
                        self.mark_ping_read();
                    }
                    Ok(())
                }
                Command::Pings => self.requests.send(Request::Pings).map_err(drop),
                Command::Leave => self.requests.send(Request::Leave).map_err(drop),
                Command::Person(spot) => match self.shown_people().get(spot).and_then(|person| person.id.parse().ok()) {
                    Some(id) => self.requests.send(Request::MutePerson(id)).map_err(drop),
                    None => Ok(()),
                },
                Command::RemoveFile(spot) => {
                    if let Some(file) = self.shown_files().get(spot).cloned() {
                        self.notice(Moment::Removed(&file));
                        self.shelf.remove(&file);
                        self.shelf_changed();
                    }
                    Ok(())
                }
                Command::MoreFiles => {
                    self.first_file = people_shown(self.shelf.files.len(), self.first_file, self.file_places()).end;
                    self.shelf_changed();
                    Ok(())
                }
                Command::RenameFile(spot) => {
                    if let Some(file) = self.shown_files().get(spot).cloned() {
                        self.start_renaming(file);
                    }
                    Ok(())
                }
                Command::File(spot) => {
                    match self.shown_files().get(spot).cloned() {
                        Some(file) if self.shows_zip() => self.pick_for_zip(file),
                        Some(file) => shelf::open_file(file),
                        None => {}
                    }
                    self.shelf_changed();
                    Ok(())
                }
                Command::Record => {
                    self.record(!self.recorder.records);
                    Ok(())
                }
                Command::Microphone => {
                    self.want_microphone(!self.recorder.hears());
                    Ok(())
                }
                Command::LastSeconds => {
                    if self.recorder.keeps {
                        self.save_last();
                    } else {
                        self.want_last(true);
                    }
                    Ok(())
                }
                Command::StopKeeping => {
                    self.want_last(false);
                    Ok(())
                }
                Command::Clip(spot) => {
                    if let Some(clip) = self.shown_clips().get(spot).cloned() {
                        shelf::open_file(clip);
                    }
                    Ok(())
                }
                Command::EditClip(spot) => {
                    if let Some(clip) = self.shown_clips().get(spot).cloned() {
                        self.edit_clip(clip);
                    }
                    Ok(())
                }
                Command::OtherClip(is_older) => {
                    if let Some(clip) = self.ready_beside(is_older) {
                        self.edit_clip(clip);
                    }
                    Ok(())
                }
                Command::RemoveOpen => {
                    if self.clip_removed.is_none_or(|removed| removed.elapsed() > REMOVE_PAUSE) {
                        self.clip_removed = Some(Instant::now());
                        self.remove_open();
                    }
                    Ok(())
                }
                Command::PlayCut | Command::MuteCut => {
                    if let Some(editor) = &mut self.editor {
                        match command {
                            Command::PlayCut => editor.play(!editor.is_playing),
                            _ => editor.mute(),
                        }
                    }
                    Ok(())
                }
                Command::CopyCut => {
                    self.copy_cut();
                    Ok(())
                }
                Command::RemoveClip(spot) => {
                    if self.clip_removed.is_none_or(|removed| removed.elapsed() > REMOVE_PAUSE)
                        && let Some(clip) = self.shown_clips().get(spot).cloned()
                    {
                        self.clip_removed = Some(Instant::now());
                        recorder::remove(clip, self.window);
                    }
                    Ok(())
                }
                Command::MoreClips => {
                    self.first_clip = people_shown(self.clips.len(), self.first_clip, CLIPS_SHOWN).end;
                    self.shelf_changed();
                    Ok(())
                }
                Command::Ask => {
                    self.start_typing();
                    Ok(())
                }
                Command::MorePeople => {
                    self.show_more_people();
                    Ok(())
                }
                _ => self.commands.send(command).map_err(drop),
            };
        }
        self.pressed = None;
        self.retarget();
    }
}

fn with_app<T>(run: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|app| app.try_borrow_mut().ok()?.as_mut().map(run))
}

fn notice_leaving(window: HWND) {
    let mut track = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: window,
        dwHoverTime: 0,
    };
    let _ = unsafe { TrackMouseEvent(&mut track) };
}

extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let x = (lparam.0 & 0xFFFF) as i16 as f32;
    let y = (lparam.0 >> 16 & 0xFFFF) as i16 as f32;
    match message {
        MEDIA_CHANGED => {
            let media = CURRENT.lock().unwrap().take();
            if let Some(media) = media {
                with_app(|app| app.update_media(media));
            }
        }
        WM_TIMER => {
            with_app(match wparam.0 {
                GUARD_TIMER => App::guard,
                GLASS_TIMER => App::glass_tick,
                LIVELY_TIMER => App::tick,
                HEALTH_TIMER => App::check_health,
                PING_TIMER => App::end_ping_box,
                _ => App::pulse,
            });
        }
        PLAYLIST_CHANGED => {
            with_app(App::playlist_changed);
        }
        VOICE_CHANGED => {
            let voice = VOICE.lock().unwrap().take();
            if let Some(voice) = voice {
                with_app(|app| app.update_voice(voice));
            }
        }
        CLAUDE_ANSWERED => {
            with_app(App::claude_answered);
        }
        WM_CHAR => {
            with_app(|app| app.type_letter(wparam.0 as u16));
        }
        WM_KILLFOCUS => {
            with_app(|app| {
                if std::mem::take(&mut app.chat.typing) {
                    app.save_name();
                    app.collapse();
                }
            });
        }
        FACES_CHANGED => {
            with_app(App::show_faces);
        }
        FRONT_CHANGED => {
            with_app(App::front_changed);
        }
        FRONT_MOVED => {
            with_app(App::front_moved);
        }
        WM_DISPLAYCHANGE => {
            with_app(|app| app.draw());
        }
        WM_CLIPBOARDUPDATE => {
            if settings::now().catches_copies && is_shown(Tab::Shelf) {
                catcher::clipboard_changed(window);
            }
        }
        recorder::RECORDER_NEWS => {
            with_app(App::recorder_news);
        }
        film::FILM_NEWS => {
            with_app(App::film_news);
        }
        WM_HOTKEY => {
            with_app(App::save_last);
        }
        WM_POWERBROADCAST => {
            let screen = (wparam.0 == PBT_POWERSETTINGCHANGE as usize).then(|| unsafe { &*(lparam.0 as *const POWERBROADCAST_SETTING) });
            with_app(|app| {
                if let Some(setting) = screen.filter(|setting| setting.PowerSetting == GUID_CONSOLE_DISPLAY_STATE) {
                    app.screen_is_on = setting.Data[0] != 0;
                }
                app.update_keeping();
            });
        }
        WM_ENDSESSION if wparam.0 != 0 => {
            with_app(|app| app.recorder.stop());
        }
        catcher::CAUGHT => {
            with_app(App::caught);
        }
        SHELF_CHANGED => {
            with_app(App::shelf_changed);
        }
        SHELF_DRAG => {
            with_app(|app| app.file_dragged(wparam.0, (lparam.0 as i32, (lparam.0 >> 32) as i32)));
            if wparam.0 == shelf::DROPPED {
                notice_leaving(window);
            }
        }
        WM_MOUSEMOVE => {
            let button_down = wparam.0 & LEFT_BUTTON != 0;
            if let Some((what, taken)) = with_app(|app| app.to_take(x, y, button_down)).flatten() {
                if let Command::Note(_) = what {
                    let is_dropped = shelf::drag_text(window, &taken);
                    with_app(|app| app.dropped_note(&taken, is_dropped));
                } else {
                    let from_shelf = matches!(what, Command::File(_) | Command::RenameFile(_));
                    let is_dropped = shelf::drag_out(window, &taken, from_shelf);
                    with_app(|app| app.took_file(&taken, is_dropped));
                }
                notice_leaving(window);
                return LRESULT(0);
            }
            notice_leaving(window);
            with_app(|app| app.mouse_move(x, y, button_down));
        }
        WM_MOUSELEAVE => {
            with_app(|app| {
                if !app.is_dragging() && !app.chat.typing && app.presence != Presence::Tucked {
                    app.slider_focus.target = 0.0;
                    app.collapse();
                }
            });
        }
        WM_MOUSEWHEEL => {
            with_app(|app| {
                if app.is_strip() {
                    return;
                }
                let notches = (wparam.0 >> 16) as i16 as f32 / WHEEL_DELTA as f32;
                if app.slider_focus.target > 0.0 {
                    if let Some(level) = app.slider().map(AppVolume::level) {
                        app.set_volume(level + notches * VOLUME_STEP);
                    }
                } else {
                    app.scroll(notches);
                }
            });
        }
        WM_LBUTTONDOWN => {
            with_app(|app| app.mouse_down(x, y));
        }
        WM_LBUTTONUP => {
            with_app(|app| app.mouse_up(x, y));
        }
        WM_RBUTTONUP => {
            if wparam.0 & CONTROL_KEY != 0 {
                let _ = unsafe { DestroyWindow(window) };
            } else {
                with_app(App::shrink);
            }
        }
        WM_MBUTTONUP => {
            with_app(App::pin);
        }
        WM_DESTROY => {
            with_app(|app| app.recorder.stop());
            unsafe { PostQuitMessage(0) }
        }
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    LRESULT(0)
}

fn run() {
    let mut message = MSG::default();
    loop {
        let moving = with_app(|app| app.moving).unwrap_or(false);
        if !moving && !unsafe { GetMessageW(&mut message, None, 0, 0) }.as_bool() {
            return;
        }
        if !moving {
            unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            if message.message == WM_QUIT {
                return;
            }
            unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        if with_app(|app| app.moving).unwrap_or(false) {
            with_app(App::frame);
            let _ = unsafe { DwmFlush() };
        }
    }
}

fn main() -> Result<()> {
    let instance = unsafe { CreateMutexW(None, true, cast::INSTANCE)? };
    unsafe {
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Ok(());
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        OleInitialize(None)?;
        canvas::start_graphics();

        let module = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: module.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("Island"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let window = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("Island"),
            w!("Island"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(module.into()),
            None,
        )?;

        let canvas = Canvas::new(CANVAS_WIDTH, CANVAS_HEIGHT, GetDpiForSystem() as f32 / 96.0)?;
        let (commands, receiver) = channel();
        let (requests, asked) = channel();
        APP.set(Some(App {
            window,
            live_glass: settings::now().glass.then(|| LiveGlass::new(canvas.width(), canvas.height()).ok()).flatten(),
            canvas,
            commands,
            requests,
            voice: Voice::default(),
            faces: HashMap::new(),
            first_person: 0,
            reading_ping: false,
            read_ping: None,
            is_pinged: false,
            ping_box: Spring::default(),
            person_volume: None,
            ring_level: Spring::default(),
            ring_shown: Spring::default(),
            recorder: Recorder::new(window, settings::now().microphone),
            clips: Vec::new(),
            clip_lengths: HashMap::new(),
            clip_times: HashMap::new(),
            saved_at: None,
            watches_call: false,
            first_clip: 0,
            clip_news: None,
            clip_news_is: Told::Plainly,
            clip_removed: None,
            editor: None,
            recording_since: None,
            has_save_key: false,
            saves_last: false,
            wants_last: settings::now().keeps_last,
            broke_at: None,
            screen_is_on: false,
            came_from: Tab::Music,
            options: Options::default(),
            cast: Cast::new(),
            clip_pop: Spring::between(1.0, 1.0),
            landing: None,
            shelf: Shelf::open(settings::file("shelf.txt").unwrap_or_default()),
            icons: HashMap::new(),
            first_file: 0,
            pressed_at: (0.0, 0.0),
            carrying: false,
            lifted_at: None,
            page: Page::Files,
            notes: Vec::new(),
            news: None,
            packing: 0,
            to_zip: Vec::new(),
            renaming: None,
            health: Health::default(),
            trouble: None,
            tab: tabs(is_shown)[0],
            turn: Spring::between(1.0, 1.0),
            turned_at: Instant::now(),
            chat: Chat::default(),
            front: FrontWatcher::start(window),
            presence: Presence::Hidden,
            calmer_since: None,
            hover_since: None,
            close_guard: false,
            tiny_since: None,
            pinned: false,
            dismissed: false,
            settle_checks: 0,
            media: Snapshot::default(),
            artwork: None,
            glass_on: false,
            over_wallpaper: false,
            ink: Spring::default(),
            looked_at: Instant::now(),
            changed_at: Instant::now(),
            volume: None,
            call_volume: None,
            accent: PURPLE,
            previous_accent: PURPLE,
            expanded: false,
            hovered: None,
            pressed: None,
            dragging: false,
            seeking: None,
            reading: None,
            slide: Spring::default(),
            direction: 1.0,
            skipped: 1.0,
            previous_title: String::new(),
            previous_artist: String::new(),
            previous_artwork: None,
            animations: animations_enabled(),
            moving: false,
            last_frame: Instant::now(),
            width: Spring::between(72.0, 72.0),
            height: Spring::between(0.0, COMPACT_HEIGHT),
            open: Spring::default(),
            live: Spring::default(),
            arrival: Spring::between(1.0, 1.0),
            clear: Spring::default(),
            base: 0,
            wheel: None,
            slider_focus: Spring::default(),
            seek_focus: Spring::default(),
            logo_focus: Spring::default(),
            button_focus: Default::default(),
            adding: Adding::Ready,
            adding_title: String::new(),
            note: None,
            bars: [0.0; 4],
            loudest: 0.001,
            beat: 0.0,
        }));
        // Before anything saves the shelf again.
        catcher::watch_downloads(window);
        with_app(|app| app.wake_up(RandomState::new().build_hasher().finish() as u32));
        with_app(|app| {
            app.change_presence(wanted_presence(false));
            SetTimer(Some(window), GUARD_TIMER, GUARD_INTERVAL_MS, None);
            SetTimer(Some(window), HEALTH_TIMER, HEALTH_INTERVAL_MS, None);
        });

        let _ = shelf::accept_files(window);
        let _ = catcher::start(window);
        // Windows answers right away with how the screen is now.
        let _ = RegisterPowerSettingNotification(HANDLE(window.0), &GUID_CONSOLE_DISPLAY_STATE, DEVICE_NOTIFY_WINDOW_HANDLE);
        let handle = window.0 as isize;
        thread::spawn(move || {
            discord::run(asked, || {
                let _ = PostMessageW(Some(HWND(handle as _)), VOICE_CHANGED, WPARAM(0), LPARAM(0));
            })
        });
        thread::spawn(move || {
            media::watch(receiver, || {
                let _ = PostMessageW(Some(HWND(handle as _)), MEDIA_CHANGED, WPARAM(0), LPARAM(0));
            })
        });
    }
    run();
    agent::stop();
    update::end(instance);
    unsafe { TerminateProcess(GetCurrentProcess(), 0) }
}

// The end of a long text, which is where it is being typed, and how wide it is.
fn tail_of<'a>(canvas: &Canvas, text: &'a str, size: f32, wide: f32) -> (&'a str, f32) {
    let mut shown = &text[text.char_indices().nth_back(DRAFT_SHOWN).map_or(0, |(start, _)| start)..];
    let mut width = canvas.measure(shown, TEXT, size, 10_000.0).0;
    while width > wide {
        shown = shown.split_at(shown.chars().next().map_or(0, char::len_utf8)).1;
        width = canvas.measure(shown, TEXT, size, 10_000.0).0;
    }
    (shown, width)
}

fn is_shown(tab: Tab) -> bool {
    if tab == Tab::Discord { discord::is_set_up() } else { !settings::now().hides(tab.name()) }
}

// Never none, whatever the settings say.
fn tabs(is_shown: impl Fn(Tab) -> bool) -> Vec<Tab> {
    let shown: Vec<_> = TABS.into_iter().filter(|tab| is_shown(*tab)).collect();
    if shown.is_empty() { vec![TABS[0]] } else { shown }
}

fn next_tab(tabs: &[Tab], now: Tab, came_from: Tab, notches: f32) -> Tab {
    let Some(place) = tabs.iter().position(|tab| *tab == now) else {
        return came_from;
    };
    tabs[if notches < 0.0 { (place + 1).min(tabs.len() - 1) } else { place.saturating_sub(1) }]
}

// Over a game or a browser the closed island is only a line at the top, unless it was pinned. A ping brings it out over a browser, never over a game.
fn rests_as_strip(presence: Presence, pinned: bool, is_tiny: bool, is_pinged: bool) -> bool {
    is_tiny || presence != Presence::Normal && !pinned && !(is_pinged && presence == Presence::Tucked)
}

#[cfg(test)]
mod tests {
    use super::{CHAT_MEMORY, Chat, Tab, PROGRESS_WIDTH, PROGRESS_X, ago, clock, next_tab, people_shown, progress_at, tabs, title_shift, unread};
    use crate::discord::Ping;
    use std::time::{Duration, Instant};

    #[test]
    fn only_a_pinned_island_stays_out_over_a_game_or_a_browser() {
        use super::{Presence::*, rests_as_strip};
        assert!(!rests_as_strip(Strip, true, false, false) && rests_as_strip(Strip, false, false, false));
        assert!(!rests_as_strip(Tucked, true, false, false) && rests_as_strip(Tucked, false, false, false));
        assert!(!rests_as_strip(Normal, false, false, false) && rests_as_strip(Normal, false, true, false));
    }

    #[test]
    fn a_ping_shows_over_a_browser_but_never_over_a_game() {
        use super::{Presence::*, rests_as_strip};
        assert!(!rests_as_strip(Tucked, false, false, true) && rests_as_strip(Strip, false, false, true));
        assert!(rests_as_strip(Normal, false, true, true));
    }

    #[test]
    fn a_long_title_slides_there_and_back() {
        let round = 2.0 * (90.0 / 45.0 + 0.6);
        let shifts = [0.0, 0.6, 1.6, 2.9, 4.2, round - 0.001].map(|seconds| title_shift(seconds, 90.0));
        for (shift, wanted) in shifts.into_iter().zip([0.0, 0.0, 45.0, 90.0, 45.0, 0.0]) {
            assert!((shift - wanted).abs() < 0.1, "{shift} is not {wanted}");
        }
    }

    #[test]
    fn the_progress_bar_stops_at_both_ends() {
        let spots = [0.0, PROGRESS_X, PROGRESS_X + PROGRESS_WIDTH / 2.0, 1000.0];
        assert_eq!(spots.map(progress_at), [0.0, 0.0, 0.5, 1.0]);
    }

    #[test]
    fn the_answer_is_typed_out_letter_by_letter() {
        let since = Instant::now().checked_sub(Duration::from_secs(1));
        let mut chat = Chat { answer: "ủ".repeat(1000), since, ..Default::default() };
        assert!((150..200).contains(&chat.said().chars().count()) && chat.is_talking());
        chat.since = None;
        assert!(chat.said() == chat.answer && !chat.is_talking());
    }

    #[test]
    fn the_chat_remembers_a_few_answers_for_a_while() {
        let mut chat = Chat::default();
        (0..7).for_each(|number| chat.remember(number.to_string()));
        assert!(chat.recall().iter().map(|(_, answer)| answer.as_str()).eq(["2", "3", "4", "5", "6"]));
        chat.answered_at = Instant::now().checked_sub(CHAT_MEMORY + Duration::from_secs(1));
        assert!(chat.recall().is_empty());
    }

    #[test]
    fn more_people_goes_round_everyone() {
        assert_eq!(people_shown(6, 0, 6), 0..6);
        assert_eq!(people_shown(12, 0, 6), 0..5);
        assert_eq!(people_shown(12, 5, 6), 5..10);
        assert_eq!(people_shown(12, 10, 6), 10..12);
        assert_eq!(people_shown(12, 12, 6), 0..5);
        assert_eq!((people_shown(5, 0, 5), people_shown(6, 0, 5)), (0..5, 0..4));
    }

    #[test]
    fn a_read_ping_stays_away_until_a_new_one_comes() {
        let first = Instant::now();
        let shows = |at, read| unread(Some(Ping::sample(at)), read).is_some();
        assert!(shows(first, None) && !shows(first, Some(first)));
        assert!(shows(first + Duration::from_secs(1), Some(first)));
    }

    #[test]
    fn ping_age_is_short() {
        assert_eq!([0, 59, 60, 3599, 3600, 86_399, 86_400].map(ago), ["now", "now", "1m", "59m", "1h", "23h", "1d"]);
    }

    #[test]
    fn scrolling_skips_the_loft_and_leaves_it_the_way_you_came() {
        let mut tab = Tab::Music;
        let down = [(); 5].map(|()| {
            tab = next_tab(&tabs(|_| true), tab, Tab::Music, -1.0);
            tab
        });
        assert!(down == [Tab::Discord, Tab::Claude, Tab::Shelf, Tab::Clips, Tab::Clips]);
        assert!(next_tab(&tabs(|_| true), Tab::Music, Tab::Shelf, 1.0) == Tab::Music);
        assert!(next_tab(&tabs(|tab| tab != Tab::Discord), Tab::Music, Tab::Music, -1.0) == Tab::Claude);
        assert!(tabs(|_| false) == [Tab::Music]);
        assert!([1.0, -1.0].iter().all(|notches| next_tab(&tabs(|_| true), Tab::Loft, Tab::Shelf, *notches) == Tab::Shelf));
    }

    #[test]
    fn clock_pads_seconds() {
        assert_eq!(clock(0.0), "0:00");
        assert_eq!(clock(65.9), "1:05");
        assert_eq!(clock(-3.0), "0:00");
    }
}
