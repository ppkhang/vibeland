use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
    GlobalSystemMediaTransportControlsSessionPlaybackInfo as PlaybackInfo,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::{Buffer, DataReader, InputStreamOptions};
use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTimeAsFileTime};
use windows::core::{Error, Result};

use crate::activity;
use crate::cast::{PLAYER, Part};

#[derive(Clone, Copy, PartialEq)]
pub enum Command {
    Open,
    Show(crate::Tab),
    Seek(f64),
    Shuffle,
    Previous,
    Toggle,
    Next,
    Add,
    Mute,
    Deafen,
    Leave,
    Person(usize),
    MorePeople,
    Pings,
    ToPing,
    File(usize),
    RemoveFile(usize),
    RenameFile(usize),
    Home,
    MoreFiles,
    Clip(usize),
    RemoveClip(usize),
    EditClip(usize),
    // The newer or the older one.
    OtherClip(bool),
    RemoveOpen,
    PlayCut,
    MuteCut,
    CopyCut,
    MoreClips,
    Record,
    Microphone,
    LastSeconds,
    StopKeeping,
    Ask,
    Zip,
    Bandage,
    Notes,
    Note(usize),
    RemoveNote(usize),
    ClosePage,
    Settings,
    Cast(Part),
}

const CHECK_TIME: Duration = Duration::from_millis(500);
const CALM_CHECK: Duration = Duration::from_secs(2);
const MANAGER_TIME: Duration = Duration::from_secs(600);
const ART_TIME: Duration = Duration::from_secs(3);
const DRIFT: f64 = 0.7;
const TICKS_PER_SECOND: f64 = 10_000_000.0;

#[derive(Clone, Default, PartialEq)]
pub struct Snapshot {
    pub time: String,
    // What Windows calls the program that plays it.
    pub app: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub shuffled: Option<bool>,
    pub can_seek: bool,
    pub position: f64,
    pub length: f64,
    pub read_at: Option<Instant>,
    pub art: Option<Arc<Vec<u8>>>,
}

impl Snapshot {
    pub fn position_now(&self) -> f64 {
        let passed = match self.read_at {
            Some(read_at) if self.playing => read_at.elapsed().as_secs_f64(),
            _ => 0.0,
        };
        (self.position + passed).min(self.length)
    }

    pub fn is_elsewhere(&self) -> bool {
        !self.app.is_empty() && !self.app.to_lowercase().contains("spotify")
    }

    fn looks_like(&self, other: &Self) -> bool {
        (self.position_now() - other.position_now()).abs() < DRIFT
            && *self == Self { position: self.position, read_at: self.read_at, ..other.clone() }
    }
}

pub static CURRENT: Mutex<Option<Snapshot>> = Mutex::new(None);

// While the song is nowhere to be seen. Any command wakes the watcher up again.
pub static IS_CALM: AtomicBool = AtomicBool::new(false);

pub fn watch(commands: Receiver<Command>, notify: impl Fn()) {
    let mut shown: Option<Snapshot> = None;
    let mut app = String::new();
    let mut art_until = Instant::now();
    loop {
        // shortcut: looks for the session afresh every time, because one that is kept can stop updating
        let mut media = player(&app).and_then(|session| read(&session, shown.as_ref(), &mut art_until)).unwrap_or_default();
        let now = unsafe { GetLocalTime() };
        media.time = format!("{:02}:{:02}", now.wHour, now.wMinute);
        app.clone_from(&media.app);
        if !shown.as_ref().is_some_and(|shown| media.looks_like(shown)) {
            shown = Some(media.clone());
            *CURRENT.lock().unwrap() = Some(media);
            notify();
        }
        // Covers come in late, so a new song still gets all its looks.
        let is_calm = IS_CALM.load(Ordering::Relaxed) && Instant::now() >= art_until;
        match commands.recv_timeout(if is_calm { CALM_CHECK } else { CHECK_TIME }) {
            Ok(command) => {
                if !send(command, &app).unwrap_or(false) {
                    shown = None;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

// Whether the program at this path is the one Windows calls by that name.
// shortcut: goes by the names, so a few players get no volume, ask Windows for the name of the program when one is missed.
pub fn is_player(path: &str, app: &str) -> bool {
    let (path, app) = (path.to_lowercase(), app.to_lowercase());
    let Some(program) = path.rsplit('\\').next().and_then(|file| file.strip_suffix(".exe")) else {
        return false;
    };
    let app = if activity::is_firefox(&app) { "firefox" } else { app.as_str() };
    program.len() > 2 && app.split(|letter: char| !letter.is_alphanumeric()).any(|part| part.starts_with(program))
}

// Windows never forgets a manager and keeps sending news to it, so everyone shares this one.
pub fn sessions() -> Result<Vec<Session>> {
    static MANAGER: Mutex<Option<(Instant, Manager)>> = Mutex::new(None);
    let mut kept = MANAGER.lock().unwrap();
    if kept.as_ref().is_none_or(|(since, _)| since.elapsed() > MANAGER_TIME) {
        *kept = Some((Instant::now(), Manager::RequestAsync()?.join()?));
    }
    let sessions = kept.as_ref().ok_or_else(Error::empty)?.1.GetSessions();
    if sessions.is_err() {
        *kept = None;
    }
    Ok(sessions?.into_iter().collect())
}

fn player(shown: &str) -> Result<Session> {
    let mut sessions = sessions()?;
    let about = |session: &Session| {
        let is_playing = session.GetPlaybackInfo().and_then(|playback| playback.PlaybackStatus()).is_ok_and(|status| status == Status::Playing);
        (session.SourceAppUserModelId().map(|app| app.to_string()).unwrap_or_default(), is_playing)
    };
    let place = pick(&sessions.iter().map(about).collect::<Vec<_>>(), PLAYER, shown);
    place.map(|place| sessions.swap_remove(place)).ok_or_else(Error::empty)
}

// What plays goes first, and then whoever is on the island already.
fn pick(players: &[(String, bool)], wanted: &str, shown: &str) -> Option<usize> {
    let is_wanted = |place: &usize| players[*place].0.to_lowercase().contains(wanted);
    (0..players.len()).filter(is_wanted).min_by_key(|place| (!players[*place].1, players[*place].0 != shown))
}

fn read(session: &Session, shown: Option<&Snapshot>, art_until: &mut Instant) -> Result<Snapshot> {
    let properties = session.TryGetMediaPropertiesAsync()?.join()?;
    let (title, artist) = (properties.Title()?.to_string(), properties.Artist()?.to_string());
    let same = shown.filter(|shown| shown.title == title && shown.artist == artist);
    if same.is_none() {
        *art_until = Instant::now() + ART_TIME;
    }
    let mut art = same.and_then(|shown| shown.art.clone());
    if Instant::now() < *art_until {
        art = read_art(&properties).ok().map(Arc::new).or(art);
    }

    let playback = session.GetPlaybackInfo()?;
    let playing = playback.PlaybackStatus()? == Status::Playing;
    let timeline = session.GetTimelineProperties()?;
    let updated = timeline.LastUpdatedTime()?.UniversalTime;
    let now = unsafe { GetSystemTimeAsFileTime() };
    let now = (now.dwHighDateTime as i64) << 32 | now.dwLowDateTime as i64;
    let age = if playing && updated > 0 { (now - updated).max(0) } else { 0 };
    Ok(Snapshot {
        time: String::new(),
        app: session.SourceAppUserModelId()?.to_string(),
        title,
        artist,
        playing,
        shuffled: shuffled(&playback),
        can_seek: playback.Controls().and_then(|controls| controls.IsPlaybackPositionEnabled()).unwrap_or(false),
        position: (timeline.Position()?.Duration + age) as f64 / TICKS_PER_SECOND,
        length: timeline.EndTime()?.Duration as f64 / TICKS_PER_SECOND,
        read_at: Some(Instant::now()),
        art,
    })
}

fn shuffled(playback: &PlaybackInfo) -> Option<bool> {
    let can_change = playback.Controls().and_then(|controls| controls.IsShuffleEnabled()).unwrap_or(false);
    can_change.then(|| playback.IsShuffleActive().and_then(|active| active.Value()).unwrap_or(false))
}

fn send(command: Command, app: &str) -> Result<bool> {
    let session = player(app)?;
    match command {
        Command::Seek(seconds) => session.TryChangePlaybackPositionAsync((seconds * TICKS_PER_SECOND) as i64)?,
        Command::Shuffle => {
            let on = shuffled(&session.GetPlaybackInfo()?).unwrap_or(false);
            session.TryChangeShuffleActiveAsync(!on)?
        }
        Command::Previous => session.TrySkipPreviousAsync()?,
        Command::Toggle => session.TryTogglePlayPauseAsync()?,
        Command::Next => session.TrySkipNextAsync()?,
        _ => return Ok(true),
    }
    .join()
}

fn read_art(properties: &Properties) -> Result<Vec<u8>> {
    let stream = properties.Thumbnail()?.OpenReadAsync()?.join()?;
    let size = stream.Size()? as u32;
    let buffer = Buffer::Create(size)?;
    let filled = stream.ReadAsync(&buffer, size, InputStreamOptions::None)?.join()?;
    let mut bytes = vec![0; filled.Length()? as usize];
    DataReader::FromBuffer(&filled)?.ReadBytes(&mut bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_plays_goes_first_and_then_what_is_shown() {
        let players = |playing: [bool; 3]| ["Chrome", "Spotify.exe", "MSEdge"].map(String::from).into_iter().zip(playing).collect::<Vec<_>>();
        assert_eq!(pick(&players([false, false, true]), "", "Chrome"), Some(2));
        assert_eq!(pick(&players([true, false, true]), "", "MSEdge"), Some(2));
        assert_eq!(pick(&players([false; 3]), "", "Spotify.exe"), Some(1));
        assert_eq!(pick(&players([false; 3]), "", ""), Some(0));
        assert_eq!(pick(&players([true, false, true]), "spotify", "Chrome"), Some(1));
        assert_eq!(pick(&players([true; 3])[..1], "spotify", ""), None);
    }

    #[test]
    fn a_player_is_known_by_its_name() {
        for (program, app) in [
            ("Spotify.exe", "Spotify.exe"),
            ("Spotify.exe", "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"),
            ("chrome.exe", "Chrome"),
            ("msedge.exe", "MSEdge"),
            ("AppleMusic.exe", "AppleInc.AppleMusicWin_nzyj5cx40ttqa!App"),
            ("firefox.exe", "308046B0AF4A39CB"),
        ] {
            assert!(is_player(&format!("C:\\Apps\\{program}"), app), "{program}");
        }
        assert!(!is_player("C:\\Spotify\\other.exe", "Spotify.exe") && !is_player("C:\\Apps\\NotSpotify.exe", "Spotify.exe"));
        assert!(!is_player("", "Spotify.exe") && !is_player("C:\\Apps\\chrome.exe", ""));
    }

    #[test]
    fn only_spotify_gets_the_spotify_things() {
        let from = |app: &str| Snapshot { app: app.into(), ..Default::default() };
        assert!(from("Chrome").is_elsewhere() && !from("Spotify.exe").is_elsewhere() && !from("").is_elsewhere());
    }

    #[test]
    fn position_stops_at_the_end_and_while_paused() {
        let read_at = Instant::now().checked_sub(Duration::from_secs(10));
        let mut media = Snapshot { position: 5.0, length: 60.0, read_at, ..Default::default() };
        assert_eq!(media.position_now(), 5.0);
        media.playing = true;
        assert!((media.position_now() - 15.0).abs() < 0.5);
        media.length = 12.0;
        assert_eq!(media.position_now(), 12.0);
    }

    #[test]
    fn only_real_changes_are_shown() {
        let read_at = Instant::now().checked_sub(Duration::from_secs(10));
        let shown = Snapshot { position: 5.0, length: 60.0, playing: true, read_at, ..Default::default() };
        let now = |position| Snapshot { position, read_at: Some(Instant::now()), ..shown.clone() };
        assert!(now(15.1).looks_like(&shown));
        assert!(!now(30.0).looks_like(&shown));
        assert!(!Snapshot { title: "New".into(), ..now(15.1) }.looks_like(&shown));
        assert!(!Snapshot { playing: false, ..now(15.1) }.looks_like(&shown));
    }
}
