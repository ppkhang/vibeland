// The settings: a window of its own, with the topics on the left and what they hold on the right.
use std::sync::Once;

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_SHIFT};
use windows::core::{PCWSTR, w};

use crate::agent::Agent;
use crate::settings::Look;
use crate::update::State;
use crate::*;

const TOPICS: [(Topic, &str, &str); 6] = [
    (Topic::Ask, "Ask", "Ask"),
    (Topic::Look, "Look", "Look"),
    (Topic::Tabs, "Tabs", "Tabs on the island"),
    (Topic::Clips, "Clips", "Clips"),
    (Topic::Shelf, "Shelf", "Shelf"),
    (Topic::Accounts, "Accounts", "Spotify and Discord"),
];
// With room for the shadow around what is seen.
const SIZE: (f32, f32) = (578.0, 432.0);
const BODY: Rect = Rect::new(24.0, 20.0, 530.0, 384.0);
const CORNER: f32 = 18.0;
const LEFT: f32 = BODY.x + 154.0;
const RIGHT: f32 = BODY.x + 514.0;
const PAD: f32 = 14.0;
const TOP: f32 = BODY.y + 44.0;
const ROW: f32 = 42.0;
const LIST_ROW: f32 = 34.0;
const SWITCH: (f32, f32) = (36.0, 20.0);
const GROUND: (u32, u32) = (0x19191C, 0xF3F3F5);
const CLASS: PCWSTR = w!("IslandSettings");
const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_POPUP.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0);
const TAB_KEY: u16 = 9;
const LONGEST_FIELD: usize = 200;
const LONGEST_COMMAND: usize = 2000;
// More blur than the island, because there is more to read.
const SOFT: f32 = 7.0;
const LOOK_TIMER: usize = 1;
const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const COLORS: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Topic {
    #[default]
    Ask,
    Look,
    Tabs,
    Clips,
    Shelf,
    Accounts,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Field {
    Playlist,
    Spotify,
    Discord,
    Command,
}

impl Field {
    fn about(self) -> (&'static str, &'static str, &'static str) {
        let now = settings::now();
        match self {
            Field::Playlist => ("Playlist name", "playlist", &now.playlist),
            Field::Spotify => ("Spotify id", "Spotify id", &now.spotify_id),
            Field::Discord => ("Discord id", "Discord id", &now.discord_id),
            Field::Command => ("", "agent command", &now.agent_command),
        }
    }

    fn is_id(self) -> bool {
        matches!(self, Field::Spotify | Field::Discord)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Choice {
    Close,
    Topic(Topic),
    Glass,
    Look(Look),
    Start,
    Updates,
    Restart,
    Tab(Tab),
    Agent(Agent),
    Install(Agent),
    Buddy,
    Guide,
    KeepLast,
    Microphone,
    Seconds(i64),
    Copies,
    Downloads,
    Fill(Field),
    // The page where the id comes from.
    Find(Field),
}

#[derive(Default)]
pub struct Options {
    // Only while it is open.
    window: Option<(HWND, Canvas)>,
    glass: Option<LiveGlass>,
    looked_at: Option<Instant>,
    changed_at: Option<Instant>,
    topic: Topic,
    filling: Option<(Field, Vec<u16>)>,
    pub trouble: Option<&'static str>,
    // What the mouse is on or Tab went to.
    lit: Option<Choice>,
    pressed: Option<Choice>,
    // Dark letters: the light look, or glass over something bright.
    pub is_light: bool,
    starts: bool,
    // Which of them are on this computer.
    installed: Vec<Agent>,
}

enum Kind {
    Topic,
    // Behind this many rows.
    Card(usize),
    Switch(bool),
    // Behind a few choices next to each other.
    Group,
    Pick(bool),
    Words(&'static str),
    // One of several, with a dot when it is the one.
    One(bool, &'static str),
    Field(Field),
    Button,
    Link,
}

struct Item {
    area: Rect,
    text: String,
    // Smaller, below the text.
    more: &'static str,
    kind: Kind,
    choice: Option<Choice>,
}

impl Item {
    fn new(area: Rect, text: &str, kind: Kind, choice: Option<Choice>) -> Self {
        Self { area, text: text.into(), more: "", kind, choice }
    }

    fn about(self, more: &'static str) -> Self {
        Self { more, ..self }
    }
}

fn card(top: f32, rows: usize) -> Item {
    Item::new(Rect::new(LEFT, top, RIGHT - LEFT, ROW * rows as f32), "", Kind::Card(rows), None)
}

fn row(top: f32, number: usize) -> Rect {
    Rect::new(LEFT, top + ROW * number as f32, RIGHT - LEFT, ROW)
}

// The right end of a row.
fn end(row: Rect, wide: f32, tall: f32) -> Rect {
    Rect::new(row.x + row.w - PAD - wide, row.y + (row.h - tall) / 2.0, wide, tall)
}

fn switch(area: Rect, text: &str, is_on: bool, choice: Choice) -> Item {
    Item::new(area, text, Kind::Switch(is_on), Some(choice))
}

fn picks(area: Rect, choices: &[(&str, f32, bool, Choice)]) -> Vec<Item> {
    let group = end(area, choices.iter().map(|(_, wide, ..)| wide).sum(), 28.0);
    let mut x = group.x;
    let mut items = vec![Item::new(group, "", Kind::Group, None)];
    for (text, wide, is_on, choice) in choices {
        items.push(Item::new(Rect { x, w: *wide, ..group }, text, Kind::Pick(*is_on), Some(*choice)));
        x += wide;
    }
    items
}

// Tab goes round everything that can be pressed.
fn next_choice(choices: &[Choice], now: Option<Choice>, is_back: bool) -> Option<Choice> {
    let place = now.and_then(|now| choices.iter().position(|choice| *choice == now));
    let next = match place {
        Some(place) if is_back => (place + choices.len() - 1) % choices.len(),
        Some(place) => (place + 1) % choices.len(),
        None if is_back => choices.len().checked_sub(1)?,
        None => 0,
    };
    choices.get(next).copied()
}

extern "system" fn options_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let point = || ((lparam.0 & 0xFFFF) as i16 as f32, (lparam.0 >> 16 & 0xFFFF) as i16 as f32);
    match message {
        // The empty part at the top moves the window.
        WM_NCHITTEST => {
            let mut spot = POINT { x: point().0 as i32, y: point().1 as i32 };
            let _ = unsafe { ScreenToClient(window, &mut spot) };
            let mut is_bar = false;
            with_app(|app| is_bar = app.is_options_bar((spot.x as f32, spot.y as f32)));
            return LRESULT(if is_bar { HTCAPTION } else { HTCLIENT } as isize);
        }
        WM_MOUSEMOVE => {
            with_app(|app| {
                let lit = app.option_at(point());
                if lit != app.options.lit {
                    app.options.lit = lit;
                    app.redraw_options();
                }
            });
            notice_leaving(window);
        }
        WM_MOUSELEAVE => {
            with_app(|app| {
                app.options.lit = None;
                app.redraw_options();
            });
        }
        WM_LBUTTONDOWN => {
            with_app(|app| {
                app.save_field();
                app.options.pressed = app.option_at(point());
            });
        }
        WM_LBUTTONUP => {
            with_app(|app| {
                let pressed = app.options.pressed.take();
                if let Some(choice) = app.option_at(point()).filter(|choice| pressed == Some(*choice)) {
                    app.choose(choice);
                }
            });
        }
        WM_CHAR => {
            with_app(|app| app.type_option(wparam.0 as u16));
        }
        WM_TIMER => {
            with_app(App::look_behind_options);
        }
        WM_MOVE => {
            with_app(|app| {
                // The timer looks again. A look for every step would make it stutter.
                app.options.changed_at = app.options.changed_at.map(|_| Instant::now());
            });
        }
        // Something may have been installed in the meantime.
        WM_SETFOCUS => {
            with_app(|app| {
                app.check_computer();
                app.redraw_options();
            });
        }
        WM_KILLFOCUS => {
            with_app(App::save_field);
        }
        WM_DPICHANGED => {
            let area = unsafe { *(lparam.0 as *const RECT) };
            with_app(|app| {
                if let Ok(canvas) = Canvas::new(SIZE.0, SIZE.1, (wparam.0 & 0xFFFF) as f32 / 96.0) {
                    app.options.window = Some((window, canvas));
                    app.set_options_glass();
                }
            });
            let _ = unsafe { SetWindowPos(window, None, area.left, area.top, area.right - area.left, area.bottom - area.top, SWP_NOZORDER | SWP_NOACTIVATE) };
            with_app(|app| app.redraw_options());
        }
        WM_CLOSE => {
            with_app(App::close_options);
        }
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    LRESULT(0)
}

impl App {
    fn options_shown(&self) -> Vec<Item> {
        let (now, topic) = (settings::now(), self.options.topic);
        let mut items: Vec<Item> = TOPICS.into_iter().enumerate().map(|(place, (topic, name, _))| {
            Item::new(Rect::new(BODY.x + 10.0, BODY.y + 12.0 + LIST_ROW * place as f32, 130.0, LIST_ROW), name, Kind::Topic, Some(Choice::Topic(topic)))
        }).collect();
        items.push(Item::new(Rect::new(RIGHT - 26.0, BODY.y + 10.0, 26.0, 26.0), "\u{E8BB}", Kind::Link, Some(Choice::Close)));
        match topic {
            Topic::Look => {
                let is_ready = update::state() == State::Ready;
                let rows = 2 + update::is_possible() as usize + is_ready as usize;
                items.extend([card(TOP, rows), Item::new(row(TOP, 0), "Background", Kind::Words(""), None)]);
                let look = |text, wide, look| (text, wide, !now.glass && now.look == look, Choice::Look(look));
                let glass = ("Glass", 54.0, now.glass, Choice::Glass);
                items.extend(picks(row(TOP, 0), &[glass, look("Dark", 48.0, Look::Dark), look("Light", 50.0, Look::Light), look("Like Windows", 94.0, Look::Windows)]));
                items.push(switch(row(TOP, 1), "Start with Windows", self.options.starts, Choice::Start));
                if update::is_possible() {
                    let more = if update::state() == State::Stuck { "Couldn't, is the folder it's in read-only?" } else { concat!("This is version ", env!("CARGO_PKG_VERSION")) };
                    items.push(switch(row(TOP, 2), "Update by itself", now.updates, Choice::Updates).about(more));
                }
                if is_ready {
                    items.push(Item::new(row(TOP, 3), "A new version is ready", Kind::Words(""), None).about("It's used from the next start"));
                    items.push(Item::new(end(row(TOP, 3), 70.0, 26.0), "Restart", Kind::Button, Some(Choice::Restart)));
                }
            }
            Topic::Tabs => {
                items.push(card(TOP, TABS.len()));
                items.extend(TABS.into_iter().enumerate().map(|(place, tab)| {
                    let needs_id = tab == Tab::Discord && now.discord_id.is_empty();
                    switch(row(TOP, place), tab.name(), is_shown(tab), Choice::Tab(tab)).about(if needs_id { "Needs your Discord id first" } else { "" })
                }));
            }
            Topic::Ask => {
                let is_on = is_shown(Tab::Claude);
                items.push(card(TOP, if is_on { 1 + Agent::ALL.len() } else { 1 }));
                items.push(switch(row(TOP, 0), "Show the Ask tab", is_on, Choice::Tab(Tab::Claude)).about("Quick questions to your own AI, with a little buddy"));
                if !is_on {
                    return items;
                }
                for (place, agent) in Agent::ALL.into_iter().enumerate() {
                    let area = row(TOP, 1 + place);
                    if agent == Agent::Other {
                        items.push(Item::new(area, "Something else", Kind::One(now.agent == agent, ""), Some(Choice::Agent(agent))));
                        items.push(Item::new(end(area, 184.0, 28.0), "", Kind::Field(Field::Command), Some(Choice::Fill(Field::Command))));
                        continue;
                    }
                    let is_here = self.options.installed.contains(&agent);
                    items.push(Item::new(area, agent.name(), Kind::One(now.agent == agent, if is_here { "Ready" } else { "" }), Some(Choice::Agent(agent))));
                    if !is_here {
                        items.push(Item::new(end(area, 46.0, 28.0), "Get it", Kind::Link, Some(Choice::Install(agent))));
                    }
                }
                let next = TOP + ROW * (1 + Agent::ALL.len()) as f32 + 16.0;
                items.extend([card(next, 2), switch(row(next, 0), "Show the buddy", now.buddy, Choice::Buddy)]);
                items.push(Item::new(row(next, 1), "Change the buddy", Kind::Words(""), None).about("Opens BUDDY.md, a guide to show your AI"));
                items.push(Item::new(end(row(next, 1), 56.0, 26.0), "Open", Kind::Button, Some(Choice::Guide)));
            }
            Topic::Clips => {
                let keeps = format!("Keep the last {} seconds", now.clip_seconds);
                items.push(card(TOP, 4));
                items.push(switch(row(TOP, 0), &keeps, self.wants_last && is_shown(Tab::Clips), Choice::KeepLast).about("So you can save what just happened"));
                items.push(Item::new(row(TOP, 1), "Clip length", Kind::Words(""), None));
                let long = |text, seconds| (text, 52.0, now.clip_seconds == seconds, Choice::Seconds(seconds));
                items.extend(picks(row(TOP, 1), &[long("10 s", 10), long("20 s", 20), long("30 s", 30)]));
                items.push(switch(row(TOP, 2), "Use my microphone", self.recorder.hears(), Choice::Microphone).about("Your voice is in your clips too"));
                let key = if self.recorder.keeps && !self.has_save_key { "Alt+F10, but another app has it" } else { "Alt+F10" };
                items.push(Item::new(row(TOP, 3), "Save a clip", Kind::Words(key), None));
            }
            Topic::Shelf => {
                let is_on = now.catches_copies && is_shown(Tab::Shelf);
                items.extend([card(TOP, 2), switch(row(TOP, 0), "Keep what I copy", is_on, Choice::Copies).about("Copied text turns into sticky notes")]);
                let is_on = now.catches_downloads && is_shown(Tab::Shelf);
                items.push(switch(row(TOP, 1), "Show new downloads", is_on, Choice::Downloads).about("They stay on the shelf for a day"));
            }
            Topic::Accounts => {
                items.push(card(TOP, 3));
                for (place, field) in [Field::Playlist, Field::Spotify, Field::Discord].into_iter().enumerate() {
                    let area = row(TOP, place);
                    let more = ["Where the plus puts songs", "For the plus on songs", "For the Discord tab"][place];
                    items.push(Item::new(area, field.about().0, Kind::Words(""), None).about(more));
                    let box_area = Rect { x: area.x + 164.0, w: 146.0, ..end(area, 0.0, 28.0) };
                    items.push(Item::new(box_area, "", Kind::Field(field), Some(Choice::Fill(field))));
                    if field.is_id() {
                        items.push(Item::new(end(area, 28.0, 28.0), "\u{E8A7}", Kind::Link, Some(Choice::Find(field))));
                    }
                }
            }
        }
        items
    }

    fn option_at(&self, (x, y): (f32, f32)) -> Option<Choice> {
        let scale = self.options.window.as_ref()?.1.scale();
        // The later ones lie on top.
        self.options_shown().into_iter().rev().filter(|item| item.area.contains(x / scale, y / scale)).find_map(|item| item.choice)
    }

    fn is_options_bar(&self, (x, y): (f32, f32)) -> bool {
        self.options.window.as_ref().is_some_and(|(_, canvas)| y / canvas.scale() < TOP) && self.option_at((x, y)).is_none()
    }

    fn option_hint(&self) -> &'static str {
        match self.options.lit {
            Some(Choice::Fill(Field::Command)) => "Gets the question as text and answers in text",
            Some(Choice::Find(_)) => "Make one there, redirect to http://127.0.0.1:8000/callback",
            Some(Choice::Restart) if !self.notes.is_empty() => "Sticky notes on the shelf don't survive a restart",
            _ if self.options.filling.is_some() => "Enter to save it, Esc to leave it",
            _ => "",
        }
    }

    fn draw_options(&self) {
        let Some((_, canvas)) = &self.options.window else {
            return;
        };
        // Plain until it has seen what is behind it.
        let (is_light, glass) = (self.options.is_light, self.options.glass.as_ref().filter(|_| self.options.changed_at.is_some()));
        let pick = |(dark, light): (u32, u32)| if is_light { light } else { dark };
        let ink = |strength: f32| fade(pick((WHITE, DARK)), strength);
        let on_lit = fade(pick((DARK, WHITE)), 1.0);
        canvas.clear(0);
        for grow in (1..=20).step_by(2).map(|grow| grow as f32) {
            let shadow = Rect::new(BODY.x - grow, BODY.y - grow + 4.0, BODY.w + 2.0 * grow, BODY.h + 2.0 * grow);
            canvas.fill(shadow, CORNER + grow, fade(0, 0.025));
        }
        if let Some(glass) = glass {
            canvas.picture(&glass.picture, BODY, CORNER, 1.0);
        } else {
            canvas.fill(BODY, CORNER, fade(mix_color(pick(GROUND), pick((WHITE, DARK)), 0.12), 1.0));
            canvas.fill(Rect::new(BODY.x + 1.0, BODY.y + 1.0, BODY.w - 2.0, BODY.h - 2.0), CORNER - 1.0, fade(pick(GROUND), 1.0));
        }
        let title = TOPICS.into_iter().find(|(topic, ..)| *topic == self.options.topic).map_or("", |(.., title)| title);
        canvas.text(title, BOLD, 13.0, ink(0.9), Rect::new(LEFT + 2.0, BODY.y + 12.0, RIGHT - LEFT - 40.0, 22.0), Align::Left);
        let below = Rect::new(LEFT + 2.0, BODY.y + BODY.h - 28.0, RIGHT - LEFT, 20.0);
        match self.options.trouble {
            Some(trouble) => canvas.text(trouble, TEXT, 12.0, fade(pick(RED_TEXT), 1.0), below, Align::Left),
            None => canvas.text(self.option_hint(), TEXT, 12.0, ink(0.7), below, Align::Left),
        };
        for Item { area, text, more, kind, choice } in self.options_shown() {
            let is_lit = choice.is_some() && self.options.lit == choice;
            let mut line = Rect { x: area.x + PAD, w: area.w - 2.0 * PAD, ..area };
            if is_lit && area.w == RIGHT - LEFT {
                canvas.fill(Rect::new(area.x + 3.0, area.y + 3.0, area.w - 6.0, area.h - 6.0), 9.0, ink(0.06));
            }
            if matches!(kind, Kind::One(..)) {
                (line.x, line.w) = (line.x + 28.0, line.w - 28.0);
            }
            if matches!(kind, Kind::Switch(_) | Kind::Words(_) | Kind::One(..)) {
                let name = if more.is_empty() { line } else { Rect::new(line.x, area.y + 4.0, line.w, 19.0) };
                canvas.text(&text, TEXT, 14.0, ink(1.0), name, Align::Left);
                canvas.text(more, TEXT, 12.0, ink(0.65), Rect::new(line.x, area.y + 21.0, line.w, 17.0), Align::Left);
            }
            match kind {
                Kind::Topic => {
                    let is_open = choice == Some(Choice::Topic(self.options.topic));
                    if is_open || is_lit {
                        canvas.fill(Rect::new(area.x, area.y + 1.0, area.w, area.h - 2.0), 11.0, ink(if is_open { 0.1 } else { 0.05 }));
                    }
                    canvas.text(&text, if is_open { BOLD } else { TEXT }, 14.0, ink(if is_open || is_lit { 1.0 } else { 0.8 }), line, Align::Left);
                }
                Kind::Card(rows) => {
                    canvas.fill(area, 12.0, if is_light { fade(WHITE, if glass.is_some() { 0.35 } else { 1.0 }) } else { ink(0.05) });
                    for number in 1..rows {
                        canvas.fill(Rect::new(area.x + PAD, area.y + ROW * number as f32, area.w - 2.0 * PAD, 1.0), 0.0, ink(0.07));
                    }
                }
                Kind::Switch(is_on) => {
                    let pill = end(area, SWITCH.0, SWITCH.1);
                    canvas.fill(pill, SWITCH.1 / 2.0, ink(if is_on { 0.94 } else { 0.2 }));
                    let knob = Rect::new(pill.x + if is_on { SWITCH.0 - 17.0 } else { 3.0 }, pill.y + 3.0, 14.0, 14.0);
                    canvas.fill(knob, 7.0, if is_on { on_lit } else { ink(0.75) });
                }
                Kind::Group => canvas.fill(area, 14.0, ink(0.09)),
                Kind::Pick(is_on) => {
                    if is_on || is_lit {
                        canvas.fill(area, 14.0, ink(if is_on { 0.94 } else { 0.08 }));
                    }
                    canvas.text(&text, if is_on { BOLD } else { TEXT }, 13.0, if is_on { on_lit } else { ink(0.85) }, area, Align::Center);
                }
                Kind::Words(value) => drop(canvas.text(value, TEXT, 13.0, ink(0.7), line, Align::Right)),
                Kind::One(is_on, value) => {
                    let ring = Rect::new(area.x + PAD, area.y + area.h / 2.0 - 8.0, 16.0, 16.0);
                    canvas.fill(ring, 8.0, ink(if is_on { 0.94 } else { 0.25 }));
                    if is_on {
                        canvas.fill(Rect::new(ring.x + 5.0, ring.y + 5.0, 6.0, 6.0), 3.0, on_lit);
                    }
                    canvas.text(value, TEXT, 13.0, ink(0.7), line, Align::Right);
                }
                Kind::Button => {
                    canvas.fill(area, area.h / 2.0, ink(if is_lit { 0.18 } else { 0.1 }));
                    canvas.text(&text, TEXT, 13.0, ink(1.0), area, Align::Center);
                }
                Kind::Link => {
                    let is_icon = text.chars().count() == 1;
                    if is_lit {
                        canvas.fill(area, area.h / 2.0, ink(0.1));
                    }
                    canvas.text(&text, if is_icon { ICONS } else { TEXT }, if choice == Some(Choice::Close) { 9.5 } else { 13.0 }, ink(if is_lit { 1.0 } else { 0.7 }), area, Align::Center);
                }
                Kind::Field(field) => {
                    let typed = self.options.filling.as_ref().filter(|(filled, _)| *filled == field).map(|(_, typed)| String::from_utf16_lossy(typed));
                    canvas.fill(area, 10.0, ink(if typed.is_some() { 0.2 } else if is_lit { 0.14 } else { 0.08 }));
                    let line = Rect { x: area.x + 9.0, w: area.w - 18.0, ..area };
                    let saved = field.about().2;
                    match typed {
                        Some(typed) => {
                            let (shown, width) = tail_of(canvas, &typed, 13.0, line.w - 4.0);
                            canvas.text(shown, TEXT, 13.0, ink(1.0), line, Align::Left);
                            canvas.fill(Rect::new(line.x + width + 1.0, line.y + 6.0, 1.5, line.h - 12.0), 0.0, ink(1.0));
                        }
                        None if saved.is_empty() => {
                            let empty = match field {
                                Field::Playlist => "Type its name",
                                Field::Command => "ollama run llama3.2",
                                _ => "Paste it here",
                            };
                            canvas.text(empty, TEXT, 13.0, ink(0.6), line, Align::Left);
                        }
                        None => drop(canvas.text(saved, TEXT, 13.0, ink(1.0), line, Align::Left)),
                    }
                }
            }
        }
    }

    pub fn open_options(&mut self) {
        self.check_computer();
        self.options.trouble = None;
        if self.options.window.is_none() {
            self.options.window = self.new_options().ok();
            self.set_options_glass();
        }
        self.redraw_options();
        if let Some((window, _)) = self.options.window {
            unsafe {
                let _ = ShowWindow(window, if IsIconic(window).as_bool() { SW_RESTORE } else { SW_SHOW });
                let _ = SetForegroundWindow(window);
            }
        }
    }

    fn new_options(&self) -> Result<(HWND, Canvas)> {
        unsafe {
            let module = GetModuleHandleW(None)?;
            static CLASS_MADE: Once = Once::new();
            CLASS_MADE.call_once(|| {
                let [plain, colorful] = cast::APP_ICONS;
                RegisterClassExW(&WNDCLASSEXW {
                    cbSize: size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(options_proc),
                    hInstance: module.into(),
                    hIcon: icon(colorful, SM_CXICON).unwrap_or_default(),
                    hIconSm: icon(plain, SM_CXSMICON).unwrap_or_default(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: CLASS,
                    ..Default::default()
                });
            });
            let dpi = GetDpiForSystem();
            let canvas = Canvas::new(SIZE.0, SIZE.1, dpi as f32 / 96.0)?;
            let (wide, tall) = (canvas.width(), canvas.height());
            let (x, y) = ((GetSystemMetrics(SM_CXSCREEN) - wide) / 2, (GetSystemMetrics(SM_CYSCREEN) - tall) / 2);
            let title = HSTRING::from(format!("{} settings", cast::NAME));
            let window = CreateWindowExW(WS_EX_LAYERED | WS_EX_APPWINDOW, CLASS, &title, STYLE, x, y, wide, tall, None, None, Some(module.into()), None)?;
            Ok((window, canvas))
        }
    }

    fn close_options(&mut self) {
        self.save_field();
        if let Some((window, _)) = self.options.window.take() {
            self.options.glass = None;
            let _ = unsafe { DestroyWindow(window) };
        }
    }

    // On or off, whichever the settings say.
    fn set_options_glass(&mut self) {
        self.options.glass = None;
        let Some((window, canvas)) = self.options.window.as_ref().filter(|_| settings::now().glass) else {
            return;
        };
        let size = |length: f32| (length * canvas.scale()).round() as i32;
        self.options.glass = LiveGlass::new(size(BODY.w), size(BODY.h)).ok().filter(|glass| glass.see_through(&mut [*window, self.window]));
        unsafe { SetTimer(Some(*window), LOOK_TIMER, 2 * GLASS_INTERVAL_MS, None) };
        (self.options.looked_at, self.options.changed_at) = (None, None);
        self.look_behind_options();
    }

    fn look_behind_options(&mut self) {
        if self.is_hidden() || self.is_strip() {
            return;
        }
        let Options { window: Some((window, canvas)), glass: Some(glass), is_light, looked_at, changed_at, .. } = &mut self.options else {
            return;
        };
        let is_still = changed_at.is_some_and(|at| at.elapsed() > STILL_AFTER) && looked_at.is_some_and(|at| at.elapsed() < STILL_CHECK);
        if is_still || unsafe { IsIconic(*window) }.as_bool() {
            return;
        }
        *looked_at = Some(Instant::now());
        let (mut area, scale) = (RECT::default(), canvas.scale());
        let _ = unsafe { GetWindowRect(*window, &mut area) };
        let spot = (area.left + (BODY.x * scale).round() as i32, area.top + (BODY.y * scale).round() as i32);
        if !glass.look_behind(&mut [*window, self.window], spot, (SOFT * scale) as usize) {
            return;
        }
        *changed_at = *looked_at;
        *is_light = glass.brightness() > if *is_light { DIM } else { BRIGHT };
        glass.paint(&Pane { body: Rect::new(0.0, 0.0, BODY.w, BODY.h), corner: CORNER, flare: 0.0, scale }, live_tone(false, *is_light));
        self.redraw_options();
    }

    pub fn redraw_options(&self) {
        if let Some((window, canvas)) = self.options.window.as_ref().filter(|(window, _)| !unsafe { IsIconic(*window) }.as_bool()) {
            let mut area = RECT::default();
            let _ = unsafe { GetWindowRect(*window, &mut area) };
            self.draw_options();
            canvas.present(*window, POINT { x: area.left, y: area.top });
        }
    }

    fn check_computer(&mut self) {
        self.options.starts = starts_with_windows();
        self.options.installed = Agent::ALL.into_iter().filter(|agent| agent.find().is_some()).collect();
    }

    fn type_option(&mut self, letter: u16) {
        if self.options.filling.is_some() && letter != TAB_KEY {
            self.type_field(letter);
            return;
        }
        match letter {
            TAB_KEY => {
                self.save_field();
                let choices: Vec<_> = self.options_shown().into_iter().filter_map(|item| item.choice).collect();
                let is_back = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                self.options.lit = next_choice(&choices, self.options.lit, is_back);
                self.redraw_options();
            }
            ENTER | SPACE => self.options.lit.into_iter().for_each(|choice| self.choose(choice)),
            ESCAPE => self.close_options(),
            _ => {}
        }
    }

    // Nothing changes when it can't be written down, so the page always shows what is true.
    fn change(&mut self, name: &str, value: &str) -> bool {
        let is_saved = settings::change(name, value).is_ok();
        self.options.trouble = (!is_saved).then_some("Couldn't save that, is the folder read-only?");
        is_saved
    }

    pub fn choose(&mut self, choice: Choice) {
        let now = settings::now();
        let on = |is_on: bool| if is_on { "on" } else { "off" };
        self.options.trouble = None;
        match choice {
            Choice::Close => self.close_options(),
            Choice::Topic(topic) => self.options.topic = topic,
            Choice::Glass => {
                if !now.glass && self.change("glass", "on") {
                    self.look_changed();
                }
            }
            Choice::Look(look) => {
                let name = match look {
                    Look::Dark => "dark",
                    Look::Light => "light",
                    Look::Windows => "windows",
                };
                if self.change("look", name) && self.change("glass", "off") {
                    self.look_changed();
                }
            }
            Choice::Start => {
                if !start_with_windows(!self.options.starts) {
                    self.options.trouble = Some("Windows wouldn't let me change that");
                }
                self.options.starts = starts_with_windows();
            }
            Choice::Updates => drop(self.change("update by itself", on(!now.updates))),
            Choice::Restart => {
                let is_saving = self.packing > 0 || self.editor.as_ref().is_some_and(|editor| editor.percent.is_some());
                if self.recorder.records || is_saving {
                    self.options.trouble = Some(if is_saving { "Still saving a file, try again in a moment" } else { "Stop the recording first" });
                } else {
                    update::start_again();
                    // Later, because closing needs the app for itself.
                    let _ = unsafe { PostMessageW(Some(self.window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
                }
            }
            Choice::Tab(tab) => self.toggle_tab(tab),
            Choice::Agent(agent) => {
                if agent != now.agent && self.change("agent", agent.key()) {
                    self.agent_changed();
                }
                if agent == Agent::Other && now.agent_command.is_empty() {
                    self.choose(Choice::Fill(Field::Command));
                }
            }
            Choice::Install(agent) => agent.install_page().into_iter().for_each(open_link),
            Choice::Buddy => drop(self.change("buddy", on(!now.buddy))),
            Choice::Guide => match cast::write_guide() {
                // The folder with the file picked out, .md often has no program.
                Ok(guide) => show_file(&guide),
                Err(_) => self.options.trouble = Some("Couldn't save that, is the folder read-only?"),
            },
            Choice::KeepLast => {
                let is_on = self.wants_last && is_shown(Tab::Clips);
                if !is_shown(Tab::Clips) {
                    self.toggle_tab(Tab::Clips);
                }
                self.want_last(!is_on);
            }
            Choice::Microphone => {
                self.want_microphone(!self.recorder.hears());
                self.draw();
            }
            Choice::Seconds(seconds) => drop(self.change("clip seconds", &seconds.to_string())),
            Choice::Copies | Choice::Downloads => {
                let (name, is_on) = if choice == Choice::Copies { ("keep what I copy", now.catches_copies) } else { ("keep downloads", now.catches_downloads) };
                let is_on = is_on && is_shown(Tab::Shelf);
                if !is_shown(Tab::Shelf) {
                    self.toggle_tab(Tab::Shelf);
                }
                self.change(name, on(!is_on));
            }
            Choice::Fill(field) => {
                self.options.filling = Some((field, field.about().2.encode_utf16().collect()));
            }
            Choice::Find(Field::Discord) => open_link("https://discord.com/developers/applications"),
            Choice::Find(_) => open_link("https://developer.spotify.com/dashboard"),
        }
        self.redraw_options();
    }

    fn toggle_tab(&mut self, tab: Tab) {
        let is_off = !is_shown(tab);
        if !is_off && tabs(is_shown).len() == 1 {
            self.options.trouble = Some("One tab has to stay");
            return;
        }
        let mut hidden = settings::now().hidden_tabs.clone();
        hidden.retain(|name| !name.eq_ignore_ascii_case(tab.name()));
        if !is_off {
            hidden.push(tab.name().to_lowercase());
        }
        if !self.change("hidden tabs", &hidden.join(", ")) {
            return;
        }
        match tab {
            Tab::Discord => {
                let _ = self.requests.send(Request::Renew);
                if is_off && !is_shown(tab) {
                    self.options.topic = Topic::Accounts;
                }
            }
            // Nothing is recorded without the tab that shows it.
            Tab::Clips => {
                if !is_off && self.recorder.records {
                    self.record(false);
                }
                self.update_keeping();
            }
            Tab::Shelf => self.check_health(),
            _ => {}
        }
        self.leave_hidden_tab();
    }

    // The island may be on the tab that just went away.
    fn leave_hidden_tab(&mut self) {
        let shown = tabs(is_shown);
        if self.tab != Tab::Loft && !shown.contains(&self.tab) {
            if self.expanded {
                self.turn_to(shown[0]);
            } else {
                self.tab = shown[0];
            }
        }
        self.retarget();
    }

    fn type_field(&mut self, letter: u16) {
        let Some((field, text)) = &mut self.options.filling else {
            return;
        };
        match letter {
            ESCAPE | ENTER => {
                if letter == ESCAPE {
                    self.options.filling = None;
                }
                self.save_field();
            }
            _ => {
                // Nobody pastes an id into the middle of another one.
                if letter == PASTE && field.is_id() {
                    text.clear();
                }
                edit(text, letter, if *field == Field::Command { LONGEST_COMMAND } else { LONGEST_FIELD });
            }
        }
        self.redraw_options();
    }

    fn save_field(&mut self) {
        let Some((field, typed)) = self.options.filling.take() else {
            return;
        };
        let typed = String::from_utf16_lossy(&typed);
        let (value, (_, name, saved)) = (typed.trim(), field.about());
        self.options.trouble = None;
        self.redraw_options();
        if value == saved {
            return;
        }
        if field.is_id() && !settings::is_id(value) {
            self.options.trouble = Some("That doesn't look like an id");
            return;
        }
        if !self.change(name, value) {
            return;
        }
        if field == Field::Command {
            self.agent_changed();
            if !value.is_empty() {
                self.change("agent", Agent::Other.key());
            }
        } else if field == Field::Discord {
            self.voice = Voice::default();
            let _ = self.requests.send(Request::Renew);
            self.leave_hidden_tab();
        } else {
            if self.adding != Adding::Busy {
                self.adding = Adding::Ready;
            }
            self.check_playlist();
        }
    }

    // Puts on what was chosen, also while the island is open.
    fn look_changed(&mut self) {
        self.set_options_glass();
        self.see_look();
        if settings::now().glass {
            if self.live_glass.is_none() {
                self.live_glass = LiveGlass::new(self.canvas.width(), self.canvas.height()).ok();
            }
            self.clear = Spring::default();
            self.start_glass();
        } else {
            self.stop_glass();
        }
        self.retarget();
    }

    pub fn see_look(&mut self) {
        let now = settings::now();
        if self.options.glass.is_some() {
            return;
        }
        self.options.is_light = !now.glass && (now.look == Look::Light || now.look == Look::Windows && windows_is_light());
        self.redraw_options();
    }
}

// The smallest picture in the file that is big enough. Each has 16 bytes about it: how wide first, how long and where at the end.
fn icon(file: &[u8], size: SYSTEM_METRICS_INDEX) -> Option<HICON> {
    let size = unsafe { GetSystemMetrics(size) };
    let number = |about: &[u8], at: usize| u32::from_le_bytes([about[at], about[at + 1], about[at + 2], about[at + 3]]) as usize;
    let count = *file.get(4)? as usize;
    let pictures = file.get(6..6 + 16 * count)?.chunks(16);
    // 256 doesn't fit in a byte, so it says 0.
    let wide = |about: &&[u8]| if about[0] == 0 { 256 } else { about[0] as i32 };
    let about = pictures.min_by_key(|about| (wide(about) < size, (wide(about) - size).abs()))?;
    let (long, start) = (number(about, 8), number(about, 12));
    unsafe { CreateIconFromResourceEx(file.get(start..start + long)?, true, 0x30000, size, size, LR_DEFAULTCOLOR) }.ok()
}

fn show_file(file: &Path) {
    let picked = HSTRING::from(format!("/select,\"{}\"", file.display()));
    unsafe { ShellExecuteW(None, w!("open"), w!("explorer.exe"), &picked, None, SW_SHOWNORMAL) };
}

fn windows_is_light() -> bool {
    let (mut light, mut size) = (0u32, 4u32);
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, COLORS, w!("AppsUseLightTheme"), RRF_RT_REG_DWORD, None, Some((&raw mut light).cast()), Some(&mut size)) };
    read == ERROR_SUCCESS && light == 1
}

fn run_command() -> Option<Vec<u16>> {
    let exe = std::env::current_exe().ok()?;
    Some(format!("\"{}\"", exe.to_str()?).encode_utf16().chain([0]).collect())
}

// shortcut: Task Manager can still hold it back, read StartupApproved too if people get confused by that.
fn starts_with_windows() -> bool {
    let mut value = [0u16; 1024];
    let mut size = size_of_val(&value) as u32;
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, &HSTRING::from(cast::NAME), RRF_RT_REG_SZ, None, Some(value.as_mut_ptr().cast()), Some(&mut size)) };
    // An older copy somewhere else does not count.
    read == ERROR_SUCCESS && run_command().is_some_and(|command| value.starts_with(&command))
}

fn start_with_windows(on: bool) -> bool {
    let name = HSTRING::from(cast::NAME);
    let Some(command) = run_command() else {
        return false;
    };
    let done = unsafe {
        match on {
            true => RegSetKeyValueW(HKEY_CURRENT_USER, RUN, &name, REG_SZ.0, Some(command.as_ptr().cast()), size_of_val(&command[..]) as u32),
            false => RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, &name),
        }
    };
    done == ERROR_SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_has_its_icon() {
        for file in cast::APP_ICONS {
            assert!(icon(file, SM_CXICON).is_some() && icon(file, SM_CXSMICON).is_some());
        }
        assert!(icon(b"no icon", SM_CXICON).is_none());
    }

    #[test]
    fn tab_goes_round_both_ways() {
        let choices = [Choice::Glass, Choice::Start, Choice::Buddy];
        assert!(next_choice(&choices, None, false) == Some(Choice::Glass) && next_choice(&choices, None, true) == Some(Choice::Buddy));
        assert!(next_choice(&choices, Some(Choice::Buddy), false) == Some(Choice::Glass));
        assert!(next_choice(&choices, Some(Choice::Glass), true) == Some(Choice::Buddy));
        assert!(next_choice(&[], None, true).is_none());
    }
}
