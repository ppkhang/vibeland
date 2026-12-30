// settings.txt, one "name = value" a line. What is not in it keeps its default.
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, RwLock};

use windows::Win32::UI::Shell::FOLDERID_LocalAppData;

use crate::agent::Agent;
use crate::cast;
use crate::catcher::known_folder;

static NOW: RwLock<Option<&'static Settings>> = RwLock::new(None);

// What the open island looks like without glass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Look {
    Dark,
    Light,
    Windows,
}

#[derive(Debug, PartialEq)]
pub struct Settings {
    pub spotify_id: String,
    pub playlist: String,
    pub discord_id: String,
    // Empty is Explorer.
    pub file_manager: String,
    // A program that covers the desktop and shows the wallpaper itself, if there is one.
    pub desktop_app: String,
    pub clip_seconds: i64,
    pub keeps_last: bool,
    pub microphone: bool,
    pub catches_copies: bool,
    pub catches_downloads: bool,
    pub glass: bool,
    pub look: Look,
    pub hidden_tabs: Vec<String>,
    pub agent: Agent,
    pub agent_command: String,
    pub buddy: bool,
    pub updates: bool,
}

pub fn now() -> &'static Settings {
    let read = *NOW.read().unwrap();
    read.unwrap_or_else(|| load(&file("settings.txt").and_then(|file| std::fs::read_to_string(file).ok()).unwrap_or_default()))
}

// shortcut: the settings before this stay in memory, a few hundred bytes a change. Count references if they ever change by themselves.
fn load(text: &str) -> &'static Settings {
    let settings = Box::leak(Box::new(Settings::read(&[cast::SETTINGS, text])));
    *NOW.write().unwrap() = Some(settings);
    settings
}

pub fn change(name: &str, value: &str) -> std::io::Result<()> {
    let file = file("settings.txt").ok_or(ErrorKind::NotFound)?;
    let old = match std::fs::read_to_string(&file) {
        Err(problem) if problem.kind() != ErrorKind::NotFound => return Err(problem),
        read => read.unwrap_or_default(),
    };
    let new = with(&old, name, value);
    // Never half a file, whatever happens while it is written.
    let fresh = file.with_extension("new");
    std::fs::write(&fresh, &new)?;
    std::fs::rename(&fresh, &file)?;
    load(&new);
    Ok(())
}

// The same text with one setting changed.
fn with(text: &str, name: &str, value: &str) -> String {
    let is_it = |line: &str| line.trim_start_matches('\u{feff}').split_once('=').is_some_and(|(own, _)| own.trim().eq_ignore_ascii_case(name));
    let mut lines: Vec<&str> = text.lines().filter(|line| !is_it(line)).collect();
    let line = format!("{name} = {value}");
    lines.insert(text.lines().position(is_it).unwrap_or(lines.len()), &line);
    lines.join("\r\n") + "\r\n"
}

// Goes into web addresses and messages as it is.
pub fn is_id(value: &str) -> bool {
    value.chars().all(|letter| letter.is_ascii_alphanumeric())
}

impl Settings {
    // Later texts win.
    fn read(texts: &[&str]) -> Self {
        let mut settings = Self {
            spotify_id: String::new(),
            playlist: String::new(),
            discord_id: String::new(),
            file_manager: String::new(),
            desktop_app: String::new(),
            clip_seconds: 10,
            keeps_last: false,
            microphone: false,
            catches_copies: false,
            catches_downloads: false,
            glass: true,
            look: Look::Windows,
            hidden_tabs: Vec::new(),
            agent: Agent::Claude,
            agent_command: String::new(),
            buddy: true,
            updates: true,
        };
        // Notepad may put a mark in front of the first line.
        let lines = texts.iter().flat_map(|text| text.trim_start_matches('\u{feff}').lines());
        for (name, value) in lines.filter_map(|line| line.split_once('=')) {
            let value = value.trim();
            let id = || if is_id(value) { value.to_string() } else { String::new() };
            let is_on = |usual: bool| match value.to_lowercase().as_str() {
                "on" => true,
                "off" => false,
                _ => usual,
            };
            match name.trim().to_lowercase().as_str() {
                "spotify id" => settings.spotify_id = id(),
                "playlist" => settings.playlist = value.into(),
                "discord id" => settings.discord_id = id(),
                "file manager" => {
                    settings.file_manager = value.replace("%LOCALAPPDATA%", &std::env::var("LOCALAPPDATA").unwrap_or_default());
                }
                "desktop app" => settings.desktop_app = value.to_lowercase(),
                "clip seconds" => {
                    settings.clip_seconds = value.parse().ok().filter(|seconds| [10, 20, 30].contains(seconds)).unwrap_or(settings.clip_seconds);
                }
                "keep last seconds" => settings.keeps_last = is_on(settings.keeps_last),
                "microphone" => settings.microphone = is_on(settings.microphone),
                "keep what i copy" => settings.catches_copies = is_on(settings.catches_copies),
                "keep downloads" => settings.catches_downloads = is_on(settings.catches_downloads),
                "glass" => settings.glass = is_on(settings.glass),
                "look" => {
                    settings.look = match value.to_lowercase().as_str() {
                        "dark" => Look::Dark,
                        "light" => Look::Light,
                        "windows" => Look::Windows,
                        _ => settings.look,
                    }
                }
                "agent" => settings.agent = Agent::ALL.into_iter().find(|agent| agent.key().eq_ignore_ascii_case(value)).unwrap_or(settings.agent),
                "agent command" => settings.agent_command = value.into(),
                "buddy" => settings.buddy = is_on(settings.buddy),
                "update by itself" => settings.updates = is_on(settings.updates),
                "hidden tabs" => settings.hidden_tabs = value.split(',').map(|tab| tab.trim().to_lowercase()).filter(|tab| !tab.is_empty()).collect(),
                _ => {}
            }
        }
        settings
    }

    pub fn hides(&self, tab: &str) -> bool {
        self.hidden_tabs.iter().any(|hidden| hidden.eq_ignore_ascii_case(tab))
    }
}

// Everything the island writes down for itself is in here. Found once, so it can't change halfway.
static FOLDER: LazyLock<Option<PathBuf>> = LazyLock::new(|| {
    let exe = std::env::current_exe().ok()?;
    let own = known_folder(&FOLDERID_LocalAppData).filter(|_| cast::HAS_OWN_FOLDER && !cfg!(test)).map(|local| local.join(cast::NAME));
    let folder = folder(exe.parent()?, own);
    // When this fails, saving says so.
    let _ = std::fs::create_dir_all(&folder);
    Some(folder)
});

// A settings.txt next to the exe keeps everything there, to carry it around or to try something out.
fn folder(program: &Path, own: Option<PathBuf>) -> PathBuf {
    own.filter(|_| !program.join("settings.txt").exists()).unwrap_or(program.into())
}

pub fn file(name: &str) -> Option<PathBuf> {
    Some(FOLDER.as_ref()?.join(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_wins_and_bad_lines_change_nothing() {
        let own = "Spotify id = abc123\nplaylist = Mine\nclip seconds = 20\nglass = off";
        let read = Settings::read(&[own, "\u{feff}playlist = Rock = Roll\r\nclip seconds = 45\r\nnonsense\r\ncolour = red\r\nglass = maybe\r\nlook = pink"]);
        assert_eq!((read.spotify_id.as_str(), read.playlist.as_str(), read.clip_seconds), ("abc123", "Rock = Roll", 20));
        assert!(!read.glass && read.look == Look::Windows);
        assert_eq!(Settings::read(&[own, "CLIP SECONDS=30\nplaylist ="]).clip_seconds, 30);
        assert_eq!(Settings::read(&[own, "playlist ="]).playlist, "");
        let read = Settings::read(&["agent = Command\nagent command = a --b=\"c d\"\nbuddy = off", "agent = hal"]);
        assert_eq!((read.agent, read.agent_command.as_str(), read.buddy), (Agent::Other, "a --b=\"c d\"", false));
        assert!(!Settings::read(&[""]).microphone && Settings::read(&["Microphone = ON", "microphone = maybe"]).microphone);
        assert_eq!(Settings::read(&[cast::SETTINGS]).microphone, cfg!(feature = "cast"));
        assert!(Settings::read(&[""]).updates && !Settings::read(&["Update by itself = off"]).updates);
    }

    #[test]
    fn a_settings_file_next_to_the_program_keeps_everything_there() {
        let program = std::env::temp_dir().join(format!("island-folder-{}", std::process::id()));
        std::fs::create_dir_all(&program).unwrap();
        let own = Some(PathBuf::from("own"));
        assert_eq!((folder(&program, own.clone()), folder(&program, None)), ("own".into(), program.clone()));
        std::fs::write(program.join("settings.txt"), "").unwrap();
        assert_eq!(folder(&program, own), program);
        std::fs::remove_dir_all(&program).unwrap();
    }

    #[test]
    fn an_id_that_could_break_a_web_address_is_dropped() {
        assert_eq!(Settings::read(&["Spotify id = abc&scope=all"]).spotify_id, "");
        assert_eq!(Settings::read(&["Discord id = 12\"34"]).discord_id, "");
    }

    #[test]
    fn changing_one_setting_leaves_the_rest_of_the_file_alone() {
        let text = "\u{feff}GLASS = on\r\n# mine\r\nplaylist = Rock = Roll\r\nglass=on\r\n";
        assert_eq!(with(text, "glass", "off"), "glass = off\r\n# mine\r\nplaylist = Rock = Roll\r\n");
        assert_eq!(with(text, "playlist", "Pop"), "\u{feff}GLASS = on\r\n# mine\r\nplaylist = Pop\r\nglass=on\r\n");
        assert_eq!(with("", "look", "light"), "look = light\r\n");
        let read = Settings::read(&[&with("look = light", "hidden tabs", "Clips, discord")]);
        assert!(read.look == Look::Light && read.hides("Clips") && read.hides("Discord") && !read.hides("Music"));
    }
}
