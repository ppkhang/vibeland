use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status;
use windows::Media::MediaPlaybackType;
use windows::Win32::Foundation::{ERROR_SUCCESS, HWND};
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::core::{HSTRING, PWSTR, Result, w};

use crate::media::sessions;
use crate::screen::{front_is_fullscreen, program_path};
use windows::Win32::UI::WindowsAndMessaging::*;

const VIDEO_APPS: [&str; 10] =
    ["brave", "chrome", "msedge", "firefox", "opera", "vivaldi", "zen", "arc", "browser", "discord"];

const LONGEST_SILENCE: Duration = Duration::from_secs(600);
const BEDTIME_ENDS: f32 = 5.0;
const CHAT_END: u64 = 1 << 16;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Activity {
    pub watching: bool,
    pub gaming: bool,
    pub coding: bool,
    pub late: bool,
}

pub static NOW: Mutex<Activity> = Mutex::new(Activity { watching: false, gaming: false, coding: false, late: false });

pub fn check() {
    let programs = open_programs();
    let games = known_games();
    let gaming = programs.iter().any(|program| games.contains(program));
    let watching = has_second_discord(&programs) || discord_fills_the_screen() || plays_video().unwrap_or(false);
    *NOW.lock().unwrap() = Activity { watching, gaming, coding: claude_is_working(), late: hour() < BEDTIME_ENDS };
}

fn open_programs() -> Vec<String> {
    let below = |window: &HWND| unsafe { GetWindow(*window, GW_HWNDNEXT) }.ok();
    std::iter::successors(unsafe { GetTopWindow(None) }.ok(), below)
        .filter(|window| unsafe {
            IsWindowVisible(*window).as_bool()
                && GetWindow(*window, GW_OWNER).is_err()
                && GetWindowTextLengthW(*window) > 0
        })
        .map(|window| (program_path(window).to_lowercase(), unsafe { IsIconic(window) }.as_bool()))
        .filter(|(program, minimized)| !minimized || runs_minimized(program))
        .map(|(program, _)| program)
        .collect()
}

fn runs_minimized(program: &str) -> bool {
    crate::cast::PLAYS_MINIMIZED.iter().any(|game| program.ends_with(game))
}

fn discord_fills_the_screen() -> bool {
    front_is_fullscreen() && program_path(unsafe { GetForegroundWindow() }).to_lowercase().ends_with("\\discord.exe")
}

// The time on the clock in hours, so half past six is 6.5.
pub fn hour() -> f32 {
    let now = unsafe { GetLocalTime() };
    now.wHour as f32 + now.wMinute as f32 / 60.0
}

// Between two real looks, which only happen while the island is open.
#[cfg(feature = "cast")]
pub fn update_late() {
    NOW.lock().unwrap().late = hour() < BEDTIME_ENDS;
}

#[cfg(feature = "cast")]
pub fn today() -> (u16, u16, u16) {
    let now = unsafe { GetLocalTime() };
    (now.wYear, now.wMonth, now.wDay)
}

// shortcut: Discord never says that a stream is being watched, so only one popped out or fullscreen counts.
fn has_second_discord(programs: &[String]) -> bool {
    programs.iter().filter(|program| program.ends_with("\\discord.exe")).count() > 1
}

fn plays_video() -> Result<bool> {
    for session in sessions()? {
        let playback = session.GetPlaybackInfo()?;
        let is_video = playback.PlaybackType().and_then(|kind| kind.Value()) == Ok(MediaPlaybackType::Video);
        let app = session.SourceAppUserModelId()?.to_string();
        if playback.PlaybackStatus()? == Status::Playing && shows_video(&app, is_video) {
            return Ok(true);
        }
    }
    Ok(false)
}

// Browsers report every video as music, so whatever plays in one counts.
fn shows_video(app: &str, is_video: bool) -> bool {
    let app = app.to_lowercase();
    !app.contains("spotify") && (is_video || VIDEO_APPS.iter().any(|known| app.contains(known)) || is_firefox(&app))
}

pub fn is_firefox(app: &str) -> bool {
    app.len() == 16 && app.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn claude_is_working() -> bool {
    let chats = std::env::home_dir().map(|home| home.join(".claude").join("projects"));
    let folders = chats.and_then(|chats| fs::read_dir(chats).ok()).into_iter().flatten().flatten();
    let files = folders.filter_map(|folder| fs::read_dir(folder.path()).ok()).flatten().flatten();
    files
        .filter(|file| file.path().extension().is_some_and(|kind| kind == "jsonl"))
        .filter(|file| {
            let changed = file.metadata().and_then(|details| details.modified()).ok();
            changed.is_some_and(|changed| changed.elapsed().unwrap_or_default() < LONGEST_SILENCE)
        })
        .any(|file| chat_end(&file.path()).is_ok_and(|end| is_unfinished(&end)))
}

fn chat_end(chat: &Path) -> std::io::Result<String> {
    let mut file = File::open(chat)?;
    let length = file.metadata()?.len();
    file.seek(SeekFrom::Start(length.saturating_sub(CHAT_END)))?;
    let mut end = Vec::new();
    file.read_to_end(&mut end)?;
    Ok(String::from_utf8_lossy(&end).into_owned())
}

fn is_unfinished(chat: &str) -> bool {
    let is_message = |line: &&str| line.contains(r#""type":"assistant""#) || line.contains(r#""type":"user""#);
    let last = chat.lines().rev().find(is_message);
    let ends = [r#""stop_reason":"end_turn""#, r#""stop_reason":"stop_sequence""#, "[Request interrupted by user"];
    !chat.is_empty() && last.is_none_or(|last| !ends.iter().any(|end| last.contains(end)))
}

fn known_games() -> Vec<String> {
    let mut games = Vec::new();
    unsafe {
        let mut list = HKEY::default();
        let place = w!("System\\GameConfigStore\\Children");
        if RegOpenKeyExW(HKEY_CURRENT_USER, place, None, KEY_READ, &mut list) != ERROR_SUCCESS {
            return games;
        }
        for index in 0.. {
            let mut name = [0; 256];
            let mut length = name.len() as u32;
            let start = Some(PWSTR(name.as_mut_ptr()));
            if RegEnumKeyExW(list, index, start, &mut length, None, None, None, None) != ERROR_SUCCESS {
                break;
            }
            let game = HSTRING::from_wide(&name[..length as usize]);
            let mut path = [0u16; 1024];
            let mut size = size_of_val(&path) as u32;
            let into = Some(path.as_mut_ptr().cast());
            let value = w!("MatchedExeFullPath");
            if RegGetValueW(list, &game, value, RRF_RT_REG_SZ, None, into, Some(&mut size)) == ERROR_SUCCESS {
                let length = (size as usize / 2).saturating_sub(1);
                games.push(String::from_utf16_lossy(&path[..length]).to_lowercase());
            }
        }
        let _ = RegCloseKey(list);
    }
    games
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(feature = "cast")]
    fn only_limbus_counts_while_minimized() {
        assert!(runs_minimized("d:\\steamlibrary\\limbus company\\limbuscompany.exe"));
        assert!(!runs_minimized("c:\\roblox\\robloxplayerbeta.exe"));
    }

    #[test]
    fn browser_and_video_players_count_as_watching() {
        for app in ["Brave", "Chrome", "MSEdge", "308046B0AF4A39CB", "com.squirrel.Discord.Discord"] {
            assert!(shows_video(app, false), "{app}");
        }
        assert!(shows_video("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic", true));
        assert!(!shows_video("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic", false));
        assert!(!shows_video("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", true));
    }

    #[test]
    fn claude_works_until_the_turn_ends() {
        let step = r#"{"type":"assistant","message":{"stop_reason":"tool_use"}}"#;
        let done = r#"{"type":"assistant","message":{"stop_reason":"end_turn"}}"#;
        let question = r#"{"type":"user","message":{"content":"hi \"type\":\"assistant\""}}"#;
        let stopped = r#"{"type":"user","message":{"content":[{"type":"text","text":"[Request interrupted by user]"}]}}"#;
        let extra = r#"{"type":"custom-title"}"#;
        assert!(is_unfinished(&[done, question, extra].join("\n")));
        assert!(is_unfinished(&[question, step, extra].join("\n")));
        assert!(!is_unfinished(&[step, done, extra].join("\n")));
        assert!(!is_unfinished(&[step, stopped].join("\n")));
        assert!(!is_unfinished(""));
    }

    #[test]
    fn a_popped_out_discord_window_counts_as_watching() {
        let discord = "c:\\discord\\discord.exe".to_string();
        assert!(!has_second_discord(&[discord.clone(), "c:\\other.exe".into()]));
        assert!(has_second_discord(&[discord.clone(), discord]));
    }

    #[test]
    fn looks_around_this_computer() {
        let start = std::time::Instant::now();
        check();
        println!("found {:?} in {:?}", *NOW.lock().unwrap(), start.elapsed());
        let games = known_games();
        println!("games {}, open {:?}", games.len(), open_programs().iter().filter(|open| games.contains(open)).collect::<Vec<_>>());
        for session in sessions().unwrap() {
            let playback = session.GetPlaybackInfo().unwrap();
            let kind = playback.PlaybackType().and_then(|kind| kind.Value());
            println!("session {} {:?} {:?}", session.SourceAppUserModelId().unwrap(), kind, playback.PlaybackStatus());
        }
        println!("discord windows {}", open_programs().iter().filter(|open| open.ends_with("\\discord.exe")).count());
    }
}
