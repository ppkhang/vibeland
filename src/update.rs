// Swaps in newer releases. Only a build that was told where they are does this, so nobody's own version gets replaced.
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use windows::Foundation::Uri;
use windows::Security::Cryptography::Core::{HashAlgorithmNames, HashAlgorithmProvider};
use windows::Security::Cryptography::CryptographicBuffer;
use windows::Web::Http::Filters::{HttpBaseProtocolFilter, HttpCacheReadBehavior};
use windows::Web::Http::HttpClient;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::core::{Array, h};

use crate::account::{Outcome, odd_answer, parse, text};

// The address of the latest release on GitHub, given while building, see guides/build.md.
const FROM: Option<&str> = option_env!("VIBELAND_UPDATES");
const VERSION: &str = env!("CARGO_PKG_VERSION");
const PROGRAM_NAME: &str = "Vibeland.exe";
// By then the version that runs has shown that it works, so the one before it can go.
const FIRST_LOOK: Duration = Duration::from_secs(60);
const NEXT_LOOK: Duration = Duration::from_secs(24 * 60 * 60);
const AFTER_TROUBLE: Duration = Duration::from_secs(60 * 60);
const LARGEST: f64 = 50e6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Current,
    // In place, and used from the next start.
    Ready,
    // Nothing can be written where the program is.
    Stuck,
}

static STATE: Mutex<State> = Mutex::new(State::Current);
static LOOKS_AT: Mutex<Option<Instant>> = Mutex::new(None);
// Asked once, before the file gets another name.
static PROGRAM: LazyLock<Option<PathBuf>> = LazyLock::new(|| std::env::current_exe().ok());
static STARTS_AGAIN: AtomicBool = AtomicBool::new(false);

#[derive(Debug, PartialEq)]
struct Release {
    address: String,
    hash: String,
}

pub fn is_possible() -> bool {
    FROM.is_some()
}

pub fn state() -> State {
    *STATE.lock().unwrap()
}

// Called every few seconds, looks once a day.
pub fn look() {
    let (Some(from), Some(program)) = (FROM, PROGRAM.as_ref()) else {
        return;
    };
    let mut looks_at = LOOKS_AT.lock().unwrap();
    let now = Instant::now();
    if *looks_at.get_or_insert(now + FIRST_LOOK) > now {
        return;
    }
    *looks_at = Some(now + NEXT_LOOK);
    thread::spawn(move || match update(from, program, VERSION) {
        Ok(state) => *STATE.lock().unwrap() = state,
        Err(_) => *LOOKS_AT.lock().unwrap() = Some(Instant::now() + AFTER_TROUBLE),
    });
}

fn update(from: &str, program: &Path, version: &str) -> Outcome<State> {
    let _ = fs::remove_file(beside(program, "old"));
    let Some(release) = newer(&String::from_utf8_lossy(&fetch(from)?), version)? else {
        return Ok(State::Current);
    };
    let is_it = |bytes: &[u8]| hash(bytes).is_ok_and(|hash| hash == release.hash);
    // Already swapped in, and not started since.
    if fs::read(program).is_ok_and(|bytes| is_it(&bytes)) {
        return Ok(State::Ready);
    }
    let bytes = fetch(&release.address)?;
    if !is_it(&bytes) {
        return Err(odd_answer());
    }
    Ok(if swap(program, &bytes).is_ok() { State::Ready } else { State::Stuck })
}

fn beside(program: &Path, name: &str) -> PathBuf {
    program.with_extension(format!("exe.{name}"))
}

// Windows lets a running program be renamed, but not overwritten.
fn swap(program: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let (new, old) = (beside(program, "new"), beside(program, "old"));
    let write = || {
        let mut file = File::create(&new)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        // The one that runs may be the old one already, then this one is free.
        if old.exists() {
            return fs::rename(&new, program);
        }
        fs::rename(program, &old)?;
        fs::rename(&new, program).inspect_err(|_| {
            let _ = fs::rename(&old, program);
        })
    };
    write().inspect_err(|_| {
        let _ = fs::remove_file(&new);
    })
}

fn newer(body: &str, version: &str) -> Outcome<Option<Release>> {
    let release = parse(body)?;
    let tag = text(&release, "tag_name").ok_or_else(odd_answer)?;
    let (latest, now) = (numbers(&tag).ok_or_else(odd_answer)?, numbers(version).ok_or_else(odd_answer)?);
    if latest <= now {
        return Ok(None);
    }
    let files = release.GetNamedArray(h!("assets")).map_err(|_| odd_answer())?;
    let file = files.into_iter().filter_map(|file| file.GetObject().ok()).find(|file| text(file, "name").as_deref() == Some(PROGRAM_NAME));
    let file = file.filter(|file| file.GetNamedNumber(h!("size")).is_ok_and(|size| size <= LARGEST)).ok_or_else(odd_answer)?;
    let hash = text(&file, "digest").and_then(|digest| Some(digest.strip_prefix("sha256:")?.to_lowercase()));
    let address = text(&file, "browser_download_url");
    let (address, hash) = address.zip(hash).ok_or_else(odd_answer)?;
    Ok(Some(Release { address, hash }))
}

fn numbers(version: &str) -> Option<[u32; 3]> {
    let numbers: Option<Vec<u32>> = version.trim_start_matches('v').split('.').map(|number| number.parse().ok()).collect();
    numbers?.try_into().ok()
}

fn fetch(address: &str) -> Outcome<Vec<u8>> {
    let run = || -> windows::core::Result<Vec<u8>> {
        let filter = HttpBaseProtocolFilter::new()?;
        filter.SetAllowUI(false)?;
        filter.CacheControl()?.SetReadBehavior(HttpCacheReadBehavior::NoCache)?;
        let client = HttpClient::Create(&filter)?;
        client.DefaultRequestHeaders()?.TryAppendWithoutValidation(h!("User-Agent"), h!("Vibeland"))?;
        let response = client.GetAsync(&Uri::CreateUri(&address.into())?)?.join()?.EnsureSuccessStatusCode()?;
        let mut bytes = Array::new();
        CryptographicBuffer::CopyToByteArray(&response.Content()?.ReadAsBufferAsync()?.join()?, &mut bytes)?;
        Ok(bytes.to_vec())
    };
    run().map_err(|_| "Couldn't reach GitHub".into())
}

fn hash(bytes: &[u8]) -> windows::core::Result<String> {
    let hash = HashAlgorithmProvider::OpenAlgorithm(&HashAlgorithmNames::Sha256()?)?.HashData(&CryptographicBuffer::CreateFromByteArray(bytes)?)?;
    Ok(CryptographicBuffer::EncodeToHexString(&hash)?.to_string())
}

pub fn start_again() {
    STARTS_AGAIN.store(true, Ordering::Relaxed);
}

// The very last thing before the end. A second copy closes itself while the first still holds `instance`.
pub fn end(instance: HANDLE) {
    if let Some(program) = PROGRAM.as_ref().filter(|_| STARTS_AGAIN.load(Ordering::Relaxed)) {
        let _ = unsafe { CloseHandle(instance) };
        let _ = Command::new(program).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, digest: &str) -> String {
        format!(r#"{{"tag_name":"{tag}","assets":[{{"name":"notes.txt","size":1}},{{"name":"Vibeland.exe","size":9,{digest}"browser_download_url":"https://a/b"}}]}}"#)
    }

    #[test]
    fn only_a_newer_release_with_its_hash_counts() {
        let digest = r#""digest":"sha256:AB12","#;
        let found = Release { address: "https://a/b".into(), hash: "ab12".into() };
        assert_eq!(newer(&release("v0.1.10", digest), "0.1.9"), Ok(Some(found)));
        assert_eq!(newer(&release("v0.1.9", digest), "0.1.9"), Ok(None));
        assert_eq!(newer(&release("v0.1.9", digest), "0.1.10"), Ok(None));
        for body in [release("v9.0.0", ""), release("v9.0.0", r#""digest":null,"#), release("nightly", digest), release("v9.0", digest), "<html>".into()] {
            assert!(newer(&body, "0.1.9").is_err(), "{body}");
        }
        assert!(newer(&release("v9.0.0", digest).replace("\"size\":9", "\"size\":60000000"), "0.1.9").is_err());
        assert!(newer(&release("v9.0.0", digest).replace("Vibeland.exe", "Setup.exe"), "0.1.9").is_err());
        assert!(numbers(VERSION).is_some());
    }

    #[test]
    fn the_hash_matches_the_published_example() {
        assert_eq!(hash(b"abc").unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn a_swap_keeps_the_old_one_and_a_failed_one_changes_nothing() {
        let folder = std::env::temp_dir().join(format!("island-update-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let program = folder.join("My island.exe");
        let read = |name: &str| fs::read_to_string(folder.join(name)).unwrap_or_default();
        fs::write(&program, "one").unwrap();
        swap(&program, b"two").unwrap();
        assert_eq!([read("My island.exe"), read("My island.exe.old"), read("My island.exe.new")], ["two", "one", ""]);
        // The one that runs is still the first.
        swap(&program, b"three").unwrap();
        assert_eq!([read("My island.exe"), read("My island.exe.old")], ["three", "one"]);
        fs::remove_file(folder.join("My island.exe.old")).unwrap();
        fs::create_dir(folder.join("My island.exe.new")).unwrap();
        assert!(swap(&program, b"four").is_err());
        assert_eq!([read("My island.exe"), read("My island.exe.old")], ["three", ""]);
        fs::remove_dir_all(&folder).unwrap();
    }
}
