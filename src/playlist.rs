use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use windows::Data::Json::JsonObject;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, h, w};

use crate::account::{Account, Outcome, challenge, odd_answer, parse, random_text, text};
use crate::settings;

const API: &str = "https://api.spotify.com/v1";
const SCOPES: &str =
    "user-read-currently-playing%20playlist-read-private%20playlist-modify-public%20playlist-modify-private";
const REGISTERED_PORT: u16 = 8000;
const SIGN_IN_TIME: Duration = Duration::from_secs(180);
const FRESH_TIME: Duration = Duration::from_secs(300);
const FIELDS: &str = "next,items(item(uri,name,artists(name)),track(uri,name,artists(name)))";

pub static RESULT: Mutex<Option<Outcome<String>>> = Mutex::new(None);
pub static FOUND: Mutex<Option<String>> = Mutex::new(None);
// When they were read, from which playlist, and the songs.
static SONGS: Mutex<Option<(Instant, &str, Vec<Song>)>> = Mutex::new(None);

fn account() -> Account {
    Account { name: "Spotify", client_id: &settings::now().spotify_id, token_url: "https://accounts.spotify.com/api/token" }
}

struct Song {
    uri: String,
    title: String,
    artist: String,
}

impl Song {
    fn read(song: &JsonObject) -> Option<Self> {
        let artist = song.GetNamedArray(h!("artists")).and_then(|artists| artists.GetObjectAt(0)).ok();
        let artist = artist.and_then(|artist| text(&artist, "name")).unwrap_or_default();
        Some(Self { uri: text(song, "uri")?, title: text(song, "name")?, artist })
    }

    fn is(&self, title: &str, artist: &str) -> bool {
        self.title == title && artist.contains(&self.artist)
    }
}

pub fn is_set_up() -> bool {
    !settings::now().spotify_id.is_empty() && !settings::now().playlist.is_empty()
}

pub fn has(title: &str, artist: &str) -> bool {
    let playlist = settings::now().playlist.as_str();
    let mut saved = SONGS.lock().unwrap();
    saved.take_if(|(_, of, _)| *of != playlist);
    let listed = |saved: &Option<(Instant, &str, Vec<Song>)>| {
        saved.as_ref().is_some_and(|(_, _, songs)| songs.iter().any(|song| song.is(title, artist)))
    };
    // shortcut: a song removed from the playlist keeps its tick until the next full read
    if !listed(&saved) && saved.as_ref().is_none_or(|(read, ..)| read.elapsed() > FRESH_TIME) {
        let token = account().refresh().ok().flatten();
        let songs = token.and_then(|token| songs(&find_playlist(playlist, &token).ok()?, &token).ok());
        if let Some(songs) = songs {
            *saved = Some((Instant::now(), playlist, songs));
        }
    }
    listed(&saved)
}

pub fn add(title: &str) -> Outcome<String> {
    let name = settings::now().playlist.as_str();
    let mut saved = SONGS.lock().unwrap();
    let token = match account().refresh()? {
        Some(token) => token,
        None => sign_in()?,
    };
    let playing = account().get(&format!("{API}/me/player/currently-playing"), &token)?;
    let song = parse(&playing)
        .ok()
        .and_then(|playing| playing.GetNamedObject(h!("item")).ok())
        .ok_or("Spotify isn't playing a song")?;
    let song = Song::read(&song).ok_or("Spotify doesn't know this song")?;
    if song.title != title {
        return Err("That isn't the song Spotify is playing".into());
    }

    let playlist = find_playlist(name, &token)?;
    let mut songs = songs(&playlist, &token)?;
    let known = songs.iter().any(|other| other.uri == song.uri || other.is(&song.title, &song.artist));
    if !known {
        let body = format!("{{\"uris\":[\"{}\"]}}", song.uri);
        account().post(&format!("{API}/playlists/{playlist}/items"), &token, &body)?;
        songs.push(song);
    }
    *saved = Some((Instant::now(), name, songs));
    Ok(format!("{} {}", if known { "Already in" } else { "Added to" }, name))
}

fn songs(playlist: &str, token: &str) -> Outcome<Vec<Song>> {
    let mut songs = Vec::new();
    let mut page = Some(format!("{API}/playlists/{playlist}/items?limit=50&fields={FIELDS}"));
    while let Some(url) = page {
        let body = parse(&account().get(&url, token)?)?;
        songs.extend(songs_in(&body)?);
        page = text(&body, "next");
    }
    Ok(songs)
}

fn songs_in(page: &JsonObject) -> Outcome<Vec<Song>> {
    let items = page.GetNamedArray(h!("items")).map_err(|_| odd_answer())?;
    let song = |index| {
        let entry = items.GetObjectAt(index).ok()?;
        let song = entry.GetNamedObject(h!("item")).or_else(|_| entry.GetNamedObject(h!("track"))).ok()?;
        Song::read(&song)
    };
    Ok((0..items.Size().map_err(|_| odd_answer())?).filter_map(song).collect())
}

fn find_playlist(name: &str, token: &str) -> Outcome<String> {
    let mut page = Some(format!("{API}/me/playlists?limit=50"));
    while let Some(url) = page {
        let lists = parse(&account().get(&url, token)?)?;
        let items = lists.GetNamedArray(h!("items")).map_err(|_| odd_answer())?;
        let found = (0..items.Size().map_err(|_| odd_answer())?)
            .filter_map(|index| items.GetObjectAt(index).ok())
            .find(|list| text(list, "name").is_some_and(|other| other.trim().eq_ignore_ascii_case(name)));
        if let Some(id) = found.and_then(|list| text(&list, "id")) {
            return Ok(id);
        }
        page = text(&lists, "next");
    }
    Err(format!("No playlist called {name}"))
}

fn sign_in() -> Outcome<String> {
    let listener = TcpListener::bind(("127.0.0.1", REGISTERED_PORT))
        .or_else(|_| TcpListener::bind(("127.0.0.1", 0)))
        .map_err(|_| "Couldn't start the Spotify sign-in")?;
    let port = listener.local_addr().map_err(|_| "Couldn't start the Spotify sign-in")?.port();
    let (verifier, state) = (random_text()?, random_text()?);
    let challenge = challenge(&verifier)?;
    let back = format!("http%3A%2F%2F127.0.0.1%3A{port}%2Fcallback");
    let client_id = account().client_id;
    let page = format!(
        "https://accounts.spotify.com/authorize?response_type=code&client_id={client_id}&scope={SCOPES}\
         &code_challenge_method=S256&code_challenge={challenge}&state={state}&redirect_uri={back}"
    );
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(page), None, None, SW_SHOWNORMAL) };

    account().exchange(&wait_for_code(&listener, &state)?, &verifier, &back)
}

fn wait_for_code(listener: &TcpListener, state: &str) -> Outcome<String> {
    let _ = listener.set_nonblocking(true);
    let started = Instant::now();
    while started.elapsed() < SIGN_IN_TIME {
        let Ok((mut stream, _)) = listener.accept() else {
            thread::sleep(Duration::from_millis(100));
            continue;
        };
        let answer = read_answer(&mut stream, state);
        let message = if matches!(answer, Some(Ok(_))) { "Signed in. You can close this tab." } else { "Not signed in." };
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{message}",
            message.len()
        );
        if let Some(answer) = answer {
            return answer;
        }
    }
    Err("Spotify sign-in timed out".into())
}

fn read_answer(stream: &mut TcpStream, state: &str) -> Option<Outcome<String>> {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut request = [0; 4096];
    let length = stream.read(&mut request).ok()?;
    code_in(&String::from_utf8_lossy(&request[..length]), state)
}

fn code_in(request: &str, state: &str) -> Option<Outcome<String>> {
    let query = request.strip_prefix("GET /callback?")?.split(' ').next()?;
    let value = |name: &str| {
        query.split('&').find_map(|pair| pair.split_once('=').filter(|(key, _)| *key == name)).map(|(_, value)| value)
    };
    if value("state") != Some(state) {
        return None;
    }
    Some(value("code").map(String::from).ok_or("Spotify sign-in was cancelled".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_songs_by_title_and_artist() {
        let page = r#"{"items":[
            {"item":{"uri":"spotify:track:1","name":"Idol","artists":[{"name":"YOASOBI"},{"name":"Someone"}]}},
            {"item":null,"track":{"uri":"spotify:track:2","name":"Blue","artists":[{"name":"Band"}]}},
            {"item":null}]}"#;
        let songs = songs_in(&parse(page).unwrap()).unwrap();
        assert_eq!(songs.len(), 2);
        assert!(songs[0].is("Idol", "YOASOBI, Someone") && songs[1].is("Blue", "Band"));
        assert!(!songs[0].is("Idol", "Another") && !songs[0].is("Idol - Live", "YOASOBI"));
    }

    #[test]
    fn takes_the_code_only_from_our_own_sign_in() {
        assert_eq!(code_in("GET /callback?code=abc&state=me HTTP/1.1", "me"), Some(Ok("abc".into())));
        assert!(matches!(code_in("GET /callback?error=access_denied&state=me HTTP/1.1", "me"), Some(Err(_))));
        assert_eq!(code_in("GET /callback?code=abc&state=other HTTP/1.1", "me"), None);
        assert_eq!(code_in("GET /favicon.ico HTTP/1.1", "me"), None);
    }
}
