use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::windows::io::AsRawHandle;
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use windows::Data::Json::JsonObject;
use windows::Foundation::Uri;
use windows::Storage::Streams::DataReader;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Pipes::PeekNamedPipe;
use windows::Web::Http::HttpClient;
use windows::core::h;

use crate::emoji::PICTURE;
use crate::settings;
use crate::account::{Account, Outcome, challenge, odd_answer, parse, random_text, text};

fn account() -> Account {
    Account { name: "Discord", client_id: &settings::now().discord_id, token_url: "https://discord.com/api/oauth2/token" }
}

const REDIRECT: &str = "http%3A%2F%2F127.0.0.1%3A8000%2Fcallback";
const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
const CLOSE: u32 = 2;
const PING: u32 = 3;
const PONG: u32 = 4;
const LARGEST_FRAME: usize = 1 << 20;
const ANSWER_TIME: Duration = Duration::from_secs(10);
const GREETING_TIME: Duration = Duration::from_secs(30);
const SIGN_IN_TIME: Duration = Duration::from_secs(180);
const SHOWN_CHECK: Duration = Duration::from_millis(100);
const HIDDEN_CHECK: Duration = Duration::from_secs(2);
const RETRY: Duration = Duration::from_secs(30);
const LONGEST_PING: usize = 200;
pub const EMOJI_ADDRESS: &str = "https://cdn.discordapp.com/emojis/";
const CALL_EVENTS: [&str; 5] =
    ["VOICE_STATE_CREATE", "VOICE_STATE_UPDATE", "VOICE_STATE_DELETE", "SPEAKING_START", "SPEAKING_STOP"];

#[derive(Clone, Copy, PartialEq)]
pub enum Request {
    Show,
    Hide,
    Mute,
    Deafen,
    Leave,
    MutePerson(u64),
    PersonVolume(u64, u32),
    Pings,
    // The id or the tab was changed.
    Renew,
}

#[derive(Clone, PartialEq)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub picture: Option<String>,
    pub muted: bool,
    pub silenced: bool,
    pub talking: bool,
    pub volume: f32,
    pub is_me: bool,
}

#[derive(Clone, PartialEq)]
pub struct Call {
    pub id: String,
    pub name: String,
    pub people: Vec<Person>,
    pub limit: f64,
}

impl Call {
    // shortcut: a channel without a limit counts as full at 5 people, make it a setting if that is off.
    pub fn is_full(&self) -> bool {
        self.people.len() >= if self.limit > 0.0 { self.limit as usize } else { 5 }
    }

    fn read(channel: &JsonObject) -> Option<Self> {
        let states = channel.GetNamedArray(h!("voice_states")).ok()?;
        let people = (0..states.Size().ok()?)
            .filter_map(|index| states.GetObjectAt(index).ok())
            .filter_map(|state| {
                let user = state.GetNamedObject(h!("user")).ok()?;
                let is = |name| {
                    let details = state.GetNamedObject(h!("voice_state"));
                    details.and_then(|details| details.GetNamedBoolean(name)).unwrap_or(false)
                };
                let id = text(&user, "id")?;
                Some(Person {
                    picture: text(&user, "avatar").and_then(|picture| picture_url(&id, &picture)),
                    id,
                    name: text(&state, "nick").or_else(|| text(&user, "username"))?,
                    muted: is(h!("mute")) || is(h!("self_mute")) || is(h!("deaf")) || is(h!("self_deaf")),
                    silenced: state.GetNamedBoolean(h!("mute")).unwrap_or(false),
                    talking: false,
                    volume: state.GetNamedNumber(h!("volume")).unwrap_or(100.0) as f32,
                    is_me: false,
                })
            })
            .collect();
        Some(Self { id: text(channel, "id")?, name: text(channel, "name").unwrap_or_default(), people, limit: channel.GetNamedNumber(h!("user_limit")).unwrap_or(0.0) })
    }
}

fn picture_url(person: &str, picture: &str) -> Option<String> {
    let plain = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
    (plain(person) && plain(picture))
        .then(|| format!("https://cdn.discordapp.com/avatars/{person}/{picture}.png?size=128"))
}

pub fn download(url: &str) -> windows::core::Result<Vec<u8>> {
    let picture = HttpClient::new()?.GetBufferAsync(&Uri::CreateUri(&url.into())?)?.join()?;
    let mut bytes = vec![0; picture.Length()? as usize];
    DataReader::FromBuffer(&picture)?.ReadBytes(&mut bytes)?;
    Ok(bytes)
}

#[derive(Clone, PartialEq)]
pub struct Ping {
    channel: String,
    message: String,
    pub link: Option<String>,
    pub from: String,
    pub picture: Option<String>,
    pub place: String,
    pub text: String,
    pub emojis: Vec<String>,
    pub at: Instant,
}

impl Ping {
    fn read(notification: &JsonObject) -> Option<Self> {
        let line = |name| {
            let words = text(notification, name)?.replace(PICTURE, "");
            Some(words.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|line| !line.is_empty())
        };
        let title = line("title")?;
        let (from, place) = match title.split_once(" (#") {
            Some((from, place)) => (from, format!("#{}", place.split([',', ')']).next().unwrap_or_default())),
            None => (title.as_str(), String::new()),
        };
        let message = notification.GetNamedObject(h!("message")).ok();
        let [id, content] = ["id", "content"].map(|name| text(message.as_ref()?, name)).map(Option::unwrap_or_default);
        let picture = message.as_ref().and_then(|message| {
            let author = message.GetNamedObject(h!("author")).ok()?;
            picture_url(&self::text(&author, "id")?, &self::text(&author, "avatar")?)
        });
        let (text, emojis) = with_pictures(&line("body").unwrap_or("Sent something".into()), &content);
        Some(Self {
            channel: self::text(notification, "channel_id").unwrap_or_default(),
            message: id,
            link: None,
            from: from.into(),
            picture,
            place,
            text: text.chars().take(LONGEST_PING).collect(),
            emojis,
            at: Instant::now(),
        })
    }

    #[cfg(test)]
    pub fn sample(at: Instant) -> Self {
        let none = String::new;
        Self { channel: none(), message: none(), link: None, from: none(), picture: None, place: none(), text: none(), emojis: Vec::new(), at }
    }
}

// Without the message it still opens the right channel.
fn message_link(server: Option<&str>, channel: &str, message: &str) -> Option<String> {
    let is_id = |id: &str| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit());
    let server = server.unwrap_or("@me");
    let message = if is_id(message) { format!("/{message}") } else { String::new() };
    ((server == "@me" || is_id(server)) && is_id(channel))
        .then(|| format!("discord://-/channels/{server}/{channel}{message}"))
}

fn custom_emoji(text: &str) -> Option<(&str, &str, usize)> {
    let end = text.find('>')?;
    let inside = text.get(1..end).filter(|_| text.starts_with('<'))?;
    let (name, id) = inside.strip_prefix('a').unwrap_or(inside).strip_prefix(':')?.split_once(':')?;
    let is_id = !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit());
    (is_id && !name.is_empty()).then_some((name, id, end + 1))
}

fn with_pictures(body: &str, content: &str) -> (String, Vec<String>) {
    let known: Vec<_> = content.match_indices('<').filter_map(|(at, _)| custom_emoji(&content[at..])).collect();
    let (mut text, mut emojis, mut rest) = (String::new(), Vec::new(), body);
    while let Some(letter) = rest.chars().next() {
        let raw = custom_emoji(rest).map(|(_, id, length)| (id, length));
        let named = || {
            let after = rest.strip_prefix(':')?;
            let is_next = |name: &str| after.strip_prefix(name).is_some_and(|after| after.starts_with(':'));
            known.iter().find(|(name, ..)| is_next(name)).map(|(name, id, _)| (*id, name.len() + 2))
        };
        if let Some((id, length)) = raw.or_else(named) {
            text.push(PICTURE);
            emojis.push(format!("{EMOJI_ADDRESS}{id}.png?size=32"));
            rest = &rest[length..];
        } else {
            text.push(letter);
            rest = &rest[letter.len_utf8()..];
        }
    }
    (text, emojis)
}

fn place_name(channel: &JsonObject, server: Option<String>) -> Option<String> {
    let name = text(channel, "name").filter(|name| !name.is_empty());
    match (channel.GetNamedNumber(h!("type")).ok()? as u32, server) {
        (1, _) => Some("Direct message".into()),
        (3, _) => Some(name.unwrap_or("Group chat".into())),
        (_, Some(server)) => Some(format!("{server} · #{}", name?)),
        _ => Some(format!("#{}", name?)),
    }
}

#[derive(Clone, Default, PartialEq)]
pub struct Voice {
    pub ready: bool,
    pub muted: bool,
    pub deafened: bool,
    // How the mic was before the deafen button here muted it too. None when Discord did the deafening and remembers it itself.
    was_muted: Option<bool>,
    pub note: String,
    pub call: Option<Call>,
    pub shares_pings: bool,
    pub ping: Option<Ping>,
}

impl Voice {
    fn saying(note: impl Into<String>) -> Self {
        Self { note: note.into(), ..Default::default() }
    }

    // Muted or not, where it has to be said, and deafened or not.
    fn after(&self, request: Request) -> (Option<bool>, bool) {
        match request {
            Request::Deafen if self.deafened => (self.was_muted, false),
            Request::Deafen => (Some(true), true),
            _ => (Some(!self.muted && !self.deafened), false),
        }
    }
}

pub static VOICE: Mutex<Option<Voice>> = Mutex::new(None);

pub fn is_set_up() -> bool {
    !settings::now().discord_id.is_empty() && !settings::now().hides("Discord")
}

pub fn run(requests: Receiver<Request>, notify: impl Fn()) {
    let show = |voice: Voice| {
        *VOICE.lock().unwrap() = Some(voice);
        notify();
    };
    let mut connection: Option<Connection> = None;
    let mut shown = false;
    loop {
        let request = if connection.is_some() {
            match requests.recv_timeout(if shown { SHOWN_CHECK } else { HIDDEN_CHECK }) {
                Ok(request) => Some(request),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else if is_set_up() && account().is_saved() {
            match requests.recv_timeout(RETRY) {
                Ok(request) => Some(request),
                Err(RecvTimeoutError::Timeout) => {
                    if let Ok(opened) = Connection::open(false, false) {
                        show(opened.voice.clone());
                        connection = Some(opened);
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match requests.recv() {
                Ok(request) => Some(request),
                Err(_) => return,
            }
        };
        match request {
            Some(Request::Show) => shown = true,
            Some(Request::Hide) => shown = false,
            Some(Request::Pings | Request::Renew) => connection = None,
            _ => {}
        }
        if !is_set_up() {
            continue;
        }

        let outcome = match (&mut connection, request) {
            (Some(connection), None | Some(Request::Show | Request::Hide)) => connection.catch_up(),
            (Some(connection), Some(request)) => connection.change(request),
            (None, None | Some(Request::Hide | Request::Renew)) => continue,
            (None, Some(Request::Show)) if !account().is_saved() => {
                show(Voice::saying("Press a button to connect"));
                continue;
            }
            (None, Some(request)) => {
                show(Voice::saying("Connecting to Discord…"));
                let opened = Connection::open(request != Request::Show, request == Request::Pings).and_then(|mut opened| {
                    if !matches!(request, Request::Show | Request::Pings) {
                        opened.change(request)?;
                    }
                    connection = Some(opened);
                    Ok(())
                });
                for missed in requests.try_iter() {
                    match missed {
                        Request::Show => shown = true,
                        Request::Hide => shown = false,
                        Request::Renew => connection = None,
                        _ => {}
                    }
                }
                opened
            }
        };
        match (outcome, &mut connection) {
            (Ok(()), Some(connection)) => {
                if std::mem::take(&mut connection.changed) {
                    show(connection.voice.clone());
                }
            }
            (Ok(()), None) => {}
            (Err(problem), _) => {
                connection = None;
                show(Voice::saying(problem));
            }
        }
    }
}

struct Connection {
    pipe: File,
    asked: u32,
    me: Option<String>,
    voice: Voice,
    talking: Vec<String>,
    call_moved: bool,
    ping_unplaced: bool,
    changed: bool,
}

impl Connection {
    fn open(may_sign_in: bool, with_pings: bool) -> Outcome<Self> {
        let pipe = (0..10)
            .find_map(|number| {
                OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\discord-ipc-{number}")).ok()
            })
            .ok_or("Discord isn't open")?;
        let mut connection = Self {
            pipe,
            asked: 0,
            me: None,
            voice: Voice::default(),
            talking: Vec::new(),
            call_moved: false,
            ping_unplaced: false,
            changed: false,
        };
        connection.write(HANDSHAKE, &format!("{{\"v\":1,\"client_id\":\"{}\"}}", account().client_id))?;
        connection.wait_for(GREETING_TIME, |message| text(message, "evt").as_deref() == Some("READY"))?;

        let saved = if with_pings { None } else { account().refresh()? };
        let token = match saved {
            Some(token) => token,
            None if may_sign_in => connection.sign_in(with_pings)?,
            None => return Err("Press a button to connect".into()),
        };
        let signed_in =
            connection.ask("AUTHENTICATE", &format!("{{\"access_token\":\"{token}\"}}"), None, ANSWER_TIME)?;
        connection.me = signed_in.GetNamedObject(h!("user")).ok().and_then(|user| text(&user, "id"));
        connection.ask("SUBSCRIBE", "{}", Some("VOICE_SETTINGS_UPDATE"), ANSWER_TIME)?;
        let settings = connection.ask("GET_VOICE_SETTINGS", "{}", None, ANSWER_TIME)?;
        connection.voice.shares_pings =
            connection.ask("SUBSCRIBE", "{}", Some("NOTIFICATION_CREATE"), ANSWER_TIME).is_ok();
        if with_pings && !connection.voice.shares_pings {
            return Err("Discord won't share your pings".into());
        }
        connection.voice.ready = true;
        connection.changed = true;
        connection.hear(&settings);
        let _ = connection.ask("SUBSCRIBE", "{}", Some("VOICE_CHANNEL_SELECT"), ANSWER_TIME);
        connection.read_call();
        Ok(connection)
    }

    fn sign_in(&mut self, with_pings: bool) -> Outcome<String> {
        let pings = if with_pings { ",\"rpc.notifications.read\"" } else { "" };
        let verifier = random_text()?;
        let args = format!(
            "{{\"client_id\":\"{}\",\"scopes\":[\"rpc\",\"rpc.voice.read\",\"rpc.voice.write\"{pings}],\
             \"code_challenge\":\"{}\",\"code_challenge_method\":\"S256\"}}",
            account().client_id,
            challenge(&verifier)?
        );
        let answer = self.ask("AUTHORIZE", &args, None, SIGN_IN_TIME)?;
        account().exchange(&text(&answer, "code").ok_or_else(odd_answer)?, &verifier, REDIRECT)
    }

    fn change(&mut self, request: Request) -> Outcome<()> {
        self.catch_up()?;
        if request == Request::Leave {
            self.ask("SELECT_VOICE_CHANNEL", "{\"channel_id\":null}", None, ANSWER_TIME)?;
            self.read_call();
            return Ok(());
        }
        if let Request::PersonVolume(id, volume) = request {
            let args = format!("{{\"user_id\":\"{id}\",\"volume\":{volume}}}");
            self.ask("SET_USER_VOICE_SETTINGS", &args, None, ANSWER_TIME)?;
            let people = self.voice.call.iter_mut().flat_map(|call| &mut call.people);
            people.filter(|person| person.id == id.to_string()).for_each(|person| person.volume = volume as f32);
            self.changed = true;
            return Ok(());
        }
        if let Request::MutePerson(id) = request
            && self.me != Some(id.to_string())
        {
            return self.silence(&id.to_string());
        }
        let (mute, deaf) = self.voice.after(request);
        let was_muted = self.voice.muted;
        let mute = mute.map(|mute| format!("\"mute\":{mute},")).unwrap_or_default();
        let settings = self.ask("SET_VOICE_SETTINGS", &format!("{{{mute}\"deaf\":{deaf}}}"), None, ANSWER_TIME)?;
        self.hear(&settings);
        self.voice.was_muted = deaf.then_some(was_muted);
        Ok(())
    }

    fn silence(&mut self, id: &str) -> Outcome<()> {
        let mut people = self.voice.call.iter().flat_map(|call| &call.people);
        let Some(mute) = people.find(|person| person.id == id).map(|person| !person.silenced) else {
            return Ok(());
        };
        let args = format!("{{\"user_id\":\"{id}\",\"mute\":{mute}}}");
        self.ask("SET_USER_VOICE_SETTINGS", &args, None, ANSWER_TIME)?;
        for person in self.voice.call.iter_mut().flat_map(|call| &mut call.people).filter(|person| person.id == id) {
            person.silenced = mute;
        }
        self.changed = true;
        Ok(())
    }

    fn catch_up(&mut self) -> Outcome<()> {
        while self.has_message()? {
            self.read()?;
        }
        if std::mem::take(&mut self.call_moved) {
            self.read_call();
        }
        if std::mem::take(&mut self.ping_unplaced) {
            self.place_ping();
        }
        Ok(())
    }

    fn place_ping(&mut self) {
        let Some(id) = self.voice.ping.as_ref().map(|ping| ping.channel.clone()) else { return };
        let Ok(channel) = self.ask("GET_CHANNEL", &format!("{{\"channel_id\":\"{id}\"}}"), None, ANSWER_TIME) else {
            return;
        };
        let server = text(&channel, "guild_id").filter(|server| !server.is_empty());
        if let Some(ping) = self.voice.ping.as_mut().filter(|ping| ping.channel == id) {
            ping.link = message_link(server.as_deref(), &ping.channel, &ping.message);
            self.changed = true;
        }
        let server = server.and_then(|server| {
            let args = format!("{{\"guild_id\":\"{server}\"}}");
            text(&self.ask("GET_GUILD", &args, None, ANSWER_TIME).ok()?, "name")
        });
        if let Some(place) = place_name(&channel, server)
            && let Some(ping) = self.voice.ping.as_mut().filter(|ping| ping.channel == id)
        {
            ping.place = place;
            self.changed = true;
        }
    }

    fn read_call(&mut self) {
        let channel = self.ask("GET_SELECTED_VOICE_CHANNEL", "{}", None, ANSWER_TIME);
        let call = channel.ok().and_then(|channel| Call::read(&channel));
        let id = |call: &Option<Call>| call.as_ref().map(|call| call.id.clone());
        let (left, joined) = (id(&self.voice.call), id(&call));
        if left != joined {
            self.talking.clear();
            for (command, channel) in [("UNSUBSCRIBE", left), ("SUBSCRIBE", joined)] {
                let Some(channel) = channel else { continue };
                for event in CALL_EVENTS {
                    let _ = self.ask(command, &format!("{{\"channel_id\":\"{channel}\"}}"), Some(event), ANSWER_TIME);
                }
            }
        }
        self.show_call(call);
    }

    fn show_call(&mut self, mut call: Option<Call>) {
        // Discord can send the same people in another order, such as after a volume change.
        if let (Some(call), Some(known)) = (&mut call, &self.voice.call) {
            let place = |person: &Person| known.people.iter().position(|other| other.id == person.id);
            call.people.sort_by_key(|person| place(person).unwrap_or(usize::MAX));
        }
        for person in call.iter_mut().flat_map(|call| &mut call.people) {
            person.talking = self.talking.contains(&person.id);
            person.is_me = self.me.as_ref() == Some(&person.id);
        }
        self.changed |= call != self.voice.call;
        self.voice.call = call;
    }

    fn hear_event(&mut self, event: &str, data: &JsonObject) {
        match event {
            "VOICE_SETTINGS_UPDATE" => self.hear(data),
            "NOTIFICATION_CREATE" => {
                if let Some(ping) = Ping::read(data) {
                    self.voice.ping = Some(ping);
                    self.ping_unplaced = true;
                    self.changed = true;
                }
            }
            "VOICE_CHANNEL_SELECT" | "VOICE_STATE_CREATE" | "VOICE_STATE_UPDATE" | "VOICE_STATE_DELETE" => {
                self.call_moved = true;
            }
            "SPEAKING_START" | "SPEAKING_STOP" => {
                let Some(person) = text(data, "user_id") else { return };
                self.talking.retain(|talking| *talking != person);
                if event == "SPEAKING_START" {
                    self.talking.push(person);
                }
                self.show_call(self.voice.call.clone());
            }
            _ => {}
        }
    }

    fn ask(&mut self, command: &str, args: &str, event: Option<&str>, time: Duration) -> Outcome<JsonObject> {
        self.asked += 1;
        let nonce = self.asked.to_string();
        let event = event.map(|event| format!(",\"evt\":\"{event}\"")).unwrap_or_default();
        self.write(FRAME, &format!("{{\"nonce\":\"{nonce}\",\"cmd\":\"{command}\",\"args\":{args}{event}}}"))?;
        let answer = self.wait_for(time, |message| text(message, "nonce").as_deref() == Some(&nonce))?;
        let data = answer.GetNamedObject(h!("data")).or_else(|_| JsonObject::new()).map_err(|_| odd_answer())?;
        if text(&answer, "evt").as_deref() == Some("ERROR") {
            return Err(text(&data, "message").unwrap_or_else(odd_answer));
        }
        Ok(data)
    }

    fn wait_for(&mut self, time: Duration, wanted: impl Fn(&JsonObject) -> bool) -> Outcome<JsonObject> {
        let started = Instant::now();
        while started.elapsed() < time {
            if !self.has_message()? {
                thread::sleep(Duration::from_millis(20));
            } else if let Some(message) = self.read()?.filter(&wanted) {
                return Ok(message);
            }
        }
        Err("Discord didn't answer".into())
    }

    fn hear(&mut self, settings: &JsonObject) {
        let before = self.voice.clone();
        if let Ok(muted) = settings.GetNamedBoolean(h!("mute")) {
            self.voice.muted = muted;
        }
        if let Ok(deafened) = settings.GetNamedBoolean(h!("deaf")) {
            self.voice.deafened = deafened;
        }
        if before.deafened && !self.voice.deafened {
            self.voice.was_muted = None;
        }
        self.changed |= self.voice != before;
    }

    fn has_message(&self) -> Outcome<bool> {
        let mut waiting = 0;
        unsafe { PeekNamedPipe(HANDLE(self.pipe.as_raw_handle()), None, 0, None, Some(&mut waiting), None) }
            .map_err(|_| "Discord closed")?;
        Ok(waiting > 0)
    }

    fn write(&mut self, kind: u32, body: &str) -> Outcome<()> {
        self.pipe.write_all(&frame(kind, body)).map_err(|_| "Discord closed".into())
    }

    fn read(&mut self) -> Outcome<Option<JsonObject>> {
        let mut header = [0; 8];
        self.pipe.read_exact(&mut header).map_err(|_| "Discord closed")?;
        let [kind, length] = [0, 4].map(|at| u32::from_le_bytes([0, 1, 2, 3].map(|byte| header[at + byte])));
        if length as usize > LARGEST_FRAME {
            return Err(odd_answer());
        }
        let mut body = vec![0; length as usize];
        self.pipe.read_exact(&mut body).map_err(|_| "Discord closed")?;
        let body = String::from_utf8_lossy(&body);
        match kind {
            PING => self.write(PONG, &body).map(|_| None),
            CLOSE => {
                let reason = parse(&body).ok().and_then(|reason| text(&reason, "message"));
                Err(reason.unwrap_or("Discord closed".into()))
            }
            _ => {
                let message = parse(&body)?;
                if text(&message, "cmd").as_deref() == Some("DISPATCH")
                    && let Some(event) = text(&message, "evt")
                    && let Ok(data) = message.GetNamedObject(h!("data"))
                {
                    self.hear_event(&event, &data);
                }
                Ok(Some(message))
            }
        }
    }
}

fn frame(kind: u32, body: &str) -> Vec<u8> {
    [&kind.to_le_bytes(), &(body.len() as u32).to_le_bytes(), body.as_bytes()].concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_carry_their_kind_and_length() {
        assert_eq!(frame(FRAME, "{}"), [1, 0, 0, 0, 2, 0, 0, 0, b'{', b'}']);
    }

    #[test]
    fn reads_who_is_in_the_call() {
        let channel = r#"{"id":"7","name":"Lounge","voice_states":[
            {"nick":"Mai","mute":true,"volume":65,"voice_state":{"self_mute":true},"user":{"id":"1","username":"mai_x","avatar":"a_9f"}},
            {"nick":null,"voice_state":{"self_mute":false},"user":{"id":"2","username":"bao","avatar":null}}]}"#;
        let call = Call::read(&parse(channel).unwrap()).unwrap();
        let people: Vec<_> = call.people.iter().map(|person| (person.name.as_str(), person.muted)).collect();
        assert_eq!((call.name.as_str(), people), ("Lounge", vec![("Mai", true), ("bao", false)]));
        let picture = "https://cdn.discordapp.com/avatars/1/a_9f.png?size=128";
        assert_eq!(call.people[0].picture.as_deref(), Some(picture));
        assert_eq!(call.people[1].picture, None);
        assert_eq!((call.people[0].volume, call.people[1].volume), (65.0, 100.0));
        assert!(call.people[0].silenced && !call.people[1].silenced);
        assert_eq!(picture_url("1", "../x"), None);
        assert!(Call::read(&parse("{}").unwrap()).is_none());
    }

    #[test]
    fn a_ping_says_who_and_what_on_one_line() {
        let read = |body: &str| Ping::read(&parse(body).unwrap()).map(|ping| (ping.from, ping.text));
        let place = |body: &str| Ping::read(&parse(body).unwrap()).unwrap().place;
        assert_eq!(place(r#"{"title":"Mai (#general, Text Channels)","body":"hi"}"#), "#general");
        let ping = r#"{"channel_id":"5","title":"Mai (#general)","body":"are you\n  coming?"}"#;
        assert_eq!(read(ping), Some(("Mai".into(), "are you coming?".into())));
        assert_eq!(read(r#"{"title":"Mai","body":""}"#), Some(("Mai".into(), "Sent something".into())));
        assert_eq!(read("{}"), None);
    }

    #[test]
    fn a_ping_brings_the_senders_picture() {
        let picture = |author: &str| Ping::read(&parse(&format!(r#"{{"title":"Mai","body":"hi","message":{{"author":{author}}}}}"#)).unwrap()).unwrap().picture;
        assert_eq!(picture(r#"{"id":"7","avatar":"a1"}"#), picture_url("7", "a1"));
        assert_eq!((picture(r#"{"id":"7","avatar":null}"#), picture(r#"{"id":"../7","avatar":"a1"}"#)), (None, None));
    }

    #[test]
    fn a_ping_leads_to_its_message() {
        let ping = Ping::read(&parse(r#"{"channel_id":"5","title":"Mai","body":"hi","message":{"id":"7"}}"#).unwrap()).unwrap();
        assert_eq!((ping.channel.as_str(), ping.message.as_str(), ping.link), ("5", "7", None));
        assert_eq!(message_link(Some("9"), "5", "7").as_deref(), Some("discord://-/channels/9/5/7"));
        assert_eq!(message_link(None, "5", "7").as_deref(), Some("discord://-/channels/@me/5/7"));
        assert_eq!(message_link(None, "5", "").as_deref(), Some("discord://-/channels/@me/5"));
        assert_eq!((message_link(None, "", "7"), message_link(Some("9/../1"), "5", "7")), (None, None));
    }

    #[test]
    fn a_ping_says_where_it_came_from() {
        let place = |channel: &str, server: Option<&str>| place_name(&parse(channel).unwrap(), server.map(String::from));
        let named = |kind: u32| format!(r#"{{"name":"general","type":{kind}}}"#);
        assert_eq!(place(&named(0), Some("Rock")).as_deref(), Some("Rock · #general"));
        assert_eq!(place(&named(0), None).as_deref(), Some("#general"));
        assert_eq!(place(r#"{"name":"","type":1}"#, None).as_deref(), Some("Direct message"));
        assert_eq!(place(r#"{"name":null,"type":3}"#, None).as_deref(), Some("Group chat"));
        assert_eq!(place("{}", None), None);
    }

    #[test]
    fn custom_emojis_become_pictures() {
        let url = |id: u32| format!("{EMOJI_ADDRESS}{id}.png?size=32");
        let content = "yo <:cat:12> <a:dance:34> <@56> a < b";
        let expected = ("yo \u{FFFC} \u{FFFC} @Mai a < b".to_string(), vec![url(12), url(34)]);
        assert_eq!(with_pictures("yo :cat: :dance: @Mai a < b", content), expected);
        assert_eq!(with_pictures("yo <:cat:12> <a:dance:34> @Mai a < b", ""), expected);
        assert_eq!(with_pictures("at 10:30 :dog: <:x:../y> 😂", ""), ("at 10:30 :dog: <:x:../y> 😂".into(), vec![]));
    }

    #[test]
    fn buttons_toggle_like_discord_does() {
        let voice = |muted, deafened| Voice { muted, deafened, ..Default::default() };
        assert_eq!(voice(false, false).after(Request::Mute), (Some(true), false));
        assert_eq!(voice(true, false).after(Request::Mute), (Some(false), false));
        assert_eq!(voice(true, true).after(Request::Mute), (Some(false), false));
        assert_eq!(voice(false, false).after(Request::Deafen), (Some(true), true));
        assert_eq!(voice(true, false).after(Request::Deafen), (Some(true), true));
        // The mic goes back to how it was.
        assert_eq!(voice(true, true).after(Request::Deafen), (None, false));
        for was_muted in [Some(true), Some(false)] {
            let deafened = Voice { was_muted, ..voice(true, true) };
            assert_eq!(deafened.after(Request::Deafen), (was_muted, false));
        }
    }

    #[test]
    fn people_keep_their_places_when_discord_shuffles_them() {
        let call = |ids: &[&str]| {
            let states: Vec<_> = ids.iter().map(|id| format!(r#"{{"nick":"{id}","user":{{"id":"{id}"}}}}"#)).collect();
            Call::read(&parse(&format!(r#"{{"id":"7","voice_states":[{}]}}"#, states.join(","))).unwrap())
        };
        let mut connection = Connection {
            pipe: File::open("NUL").unwrap(),
            asked: 0,
            me: None,
            voice: Voice::default(),
            talking: Vec::new(),
            call_moved: false,
            ping_unplaced: false,
            changed: false,
        };
        let mut order = |ids: &[&str]| -> String {
            connection.show_call(call(ids));
            connection.voice.call.iter().flat_map(|call| &call.people).map(|person| person.id.as_str()).collect()
        };
        assert_eq!(order(&["1", "2", "3"]), "123");
        assert_eq!(order(&["2", "3", "1"]), "123");
        assert_eq!(order(&["4", "3", "1"]), "134");
    }
}
