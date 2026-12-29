use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{HBITMAP, HPALETTE};
use windows::Win32::Graphics::GdiPlus::{
    GdipCreateBitmapFromHBITMAP, GdipDisposeImage, GdipSaveImageToFile, Ok as SAVED,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SNAPSHOT};
use windows::Win32::UI::Shell::{FOLDERID_Pictures, FOLDERID_Screenshots, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows::core::{GUID, HSTRING, PCWSTR, Result, w};

use crate::claude::pasted;
use crate::settings;

pub const CAUGHT: u32 = WM_APP + 9;
pub const MOST_NOTES: usize = 8;
const BITMAP: u32 = 2;
const UNICODE_TEXT: u32 = 13;
const LONGEST_NOTE: usize = 20_000;
const ONE_SNIP: Duration = Duration::from_secs(1);
const SNIPS_KEPT: usize = 20;
const PNG: GUID = GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e);

pub enum Catch {
    Picture(String),
    Note(String),
    // What went in, what came out and what to say about it.
    Made(Vec<String>, Vec<String>, String),
}

pub static CATCHES: Mutex<Vec<Catch>> = Mutex::new(Vec::new());
static SEEN: Mutex<SystemTime> = Mutex::new(UNIX_EPOCH);

pub fn start(window: HWND) -> Result<()> {
    *SEEN.lock().unwrap() = SystemTime::now();
    unsafe { AddClipboardFormatListener(window) }
}

pub fn clipboard_changed(window: HWND) {
    let printed = unsafe { GetAsyncKeyState(VK_SNAPSHOT.0.into()) } != 0;
    let is_text = has(UNICODE_TEXT);
    if !is_text && !has(BITMAP) {
        return;
    }
    let (window, copy) = (window.0 as isize, unsafe { GetClipboardSequenceNumber() });
    thread::spawn(move || {
        let caught: Vec<Catch> = match is_text {
            true => copied_text().into_iter().map(Catch::Note).collect(),
            false => pictures(printed, copy).into_iter().map(Catch::Picture).collect(),
        };
        if !caught.is_empty() {
            CATCHES.lock().unwrap().extend(caught);
            let _ = unsafe { PostMessageW(Some(HWND(window as _)), CAUGHT, WPARAM(0), LPARAM(0)) };
        }
    });
}

fn has(format: u32) -> bool {
    unsafe { IsClipboardFormatAvailable(format) }.is_ok()
}

// Password managers mark what they copy with these, so it never becomes a note.
fn is_private() -> bool {
    let format = |name: PCWSTR| unsafe { RegisterClipboardFormatW(name) };
    let hidden = [w!("ExcludeClipboardContentFromMonitorProcessing"), w!("Clipboard Viewer Ignore")];
    hidden.into_iter().any(|name| has(format(name))) || {
        let history = format(w!("CanIncludeInClipboardHistory"));
        has(history) && read_number(history) != Some(1)
    }
}

fn read_number(format: u32) -> Option<u32> {
    unsafe {
        OpenClipboard(None).ok()?;
        let number = GetClipboardData(format).ok().and_then(|data| {
            let start = GlobalLock(HGLOBAL(data.0)) as *const u32;
            let number = (!start.is_null()).then(|| start.read_unaligned());
            let _ = GlobalUnlock(HGLOBAL(data.0));
            number
        });
        let _ = CloseClipboard();
        number
    }
}

fn copied_text() -> Option<String> {
    if is_private() {
        return None;
    }
    let text = (0..5).find_map(|attempt| {
        thread::sleep(Duration::from_millis(40 * attempt));
        Some(pasted()).filter(|text| !text.is_empty())
    })?;
    let fits = text.len() <= LONGEST_NOTE && !is_private();
    Some(String::from_utf16_lossy(&text)).filter(|text| fits && !text.trim().is_empty())
}

pub fn copy(window: HWND, text: &str) -> Result<()> {
    let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        OpenClipboard(Some(window))?;
        let copied = (|| {
            EmptyClipboard()?;
            let memory = GlobalAlloc(GMEM_MOVEABLE, size_of_val(&text[..]))?;
            std::ptr::copy_nonoverlapping(text.as_ptr(), GlobalLock(memory).cast(), text.len());
            let _ = GlobalUnlock(memory);
            SetClipboardData(UNICODE_TEXT, Some(HANDLE(memory.0))).map(drop)
        })();
        let _ = CloseClipboard();
        copied
    }
}

pub fn add_note(notes: &mut Vec<String>, note: String) {
    notes.retain(|kept| *kept != note);
    notes.insert(0, note);
    notes.truncate(MOST_NOTES);
}

fn snips_folder() -> Option<PathBuf> {
    settings::file("snips")
}

fn screenshots_folder() -> Option<PathBuf> {
    known_folder(&FOLDERID_Screenshots)
}

pub fn known_folder(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let path = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let folder = path.to_string().ok();
        CoTaskMemFree(Some(path.0.cast()));
        folder.map(PathBuf::from)
    }
}

// shortcut: a screenshot dropped by hand counts as caught too, remember which ones were if that ever matters.
pub fn is_catch(file: &str) -> bool {
    let folder = Path::new(file).parent();
    [snips_folder(), screenshots_folder()].iter().flatten().any(|caught| folder == Some(caught))
}

fn pictures(printed: bool, copy: u32) -> Vec<String> {
    for wait in [300, 1000, 1500] {
        thread::sleep(Duration::from_millis(wait));
        let mut seen = SEEN.lock().unwrap();
        let snips = temporary_snips().map(|folder| new_snips(&folder, *seen)).unwrap_or_default();
        let shots = screenshots_folder().map(|folder| new_shots(&folder, *seen)).unwrap_or_default();
        if let Some(newest) = snips.iter().chain(&shots).map(|(_, time)| *time).max() {
            *seen = newest;
            let snips = snips.into_iter().filter_map(|(snip, _)| {
                let kept = new_name()?;
                fs::copy(snip, &kept).ok().map(|_| kept)
            });
            let caught = snips.chain(shots.into_iter().map(|(shot, _)| shot));
            return caught.filter_map(|file| file.to_str().map(String::from)).collect();
        }
    }
    let is_same = unsafe { GetClipboardSequenceNumber() } == copy;
    let kept = if printed && is_same { new_name().filter(|file| save_copied_picture(file).is_some()) } else { None };
    kept.and_then(|file| file.to_str().map(String::from)).into_iter().collect()
}

fn temporary_snips() -> Option<PathBuf> {
    let programs = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Packages");
    Some(programs.join(r"MicrosoftWindows.Client.CBS_cw5n1h2txyewy\TempState\ScreenClip"))
}

fn is(file: &Path, ending: &str) -> bool {
    file.extension().is_some_and(|kind| kind.eq_ignore_ascii_case(ending))
}

// Windows writes the full picture and a .json within milliseconds, in either order, then a small preview.
fn new_snips(folder: &Path, since: SystemTime) -> Vec<(PathBuf, SystemTime)> {
    let mut files: Vec<_> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|file| Some((file.path(), file.metadata().ok()?.modified().ok()?)))
        .collect();
    files.sort_by_key(|(_, time)| *time);
    let ready = files.iter().filter(|(file, time)| is(file, "json") && *time > since);
    ready
        .filter_map(|(_, made)| {
            let picture = files.iter().find(|(file, time)| is(file, "png") && *time + ONE_SNIP > *made)?;
            Some((picture.0.clone(), *made))
        })
        .collect()
}

fn new_shots(folder: &Path, since: SystemTime) -> Vec<(PathBuf, SystemTime)> {
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    files
        .filter_map(|file| Some((file.path(), file.metadata().ok()?.created().ok()?)))
        .filter(|(file, time)| *time > since && ["png", "jpg", "jpeg"].iter().any(|ending| is(file, ending)))
        .collect()
}

fn new_name() -> Option<PathBuf> {
    let folder = snips_folder()?;
    fs::create_dir_all(&folder).ok()?;
    forget_old_snips(&folder, SNIPS_KEPT - 1);
    Some(folder.join(dated("Snip")))
}

// Photos from the loft are yours to keep, so they go with your own pictures and stay if Island is removed.
pub fn new_photo() -> Option<PathBuf> {
    let folder = known_folder(&FOLDERID_Pictures)?.join("Island");
    fs::create_dir_all(&folder).ok()?;
    Some(folder.join(dated("Loft")))
}

fn dated(kind: &str) -> String {
    let now = unsafe { GetLocalTime() };
    let time = format!("{:02}-{:02}-{:02}", now.wHour, now.wMinute, now.wSecond);
    format!("{kind} {time} {}-{:02}-{:02}.png", now.wYear, now.wMonth, now.wDay)
}

fn forget_old_snips(folder: &Path, kept: usize) {
    let mut snips: Vec<_> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|file| file.file_name().to_string_lossy().starts_with("Snip ") && is(&file.path(), "png"))
        .filter_map(|file| Some((file.metadata().ok()?.modified().ok()?, file.path())))
        .collect();
    snips.sort();
    let extra = snips.len().saturating_sub(kept);
    snips.into_iter().take(extra).for_each(|(_, file)| drop(fs::remove_file(file)));
}

fn save_copied_picture(file: &Path) -> Option<()> {
    unsafe {
        OpenClipboard(None).ok()?;
        let mut picture = std::ptr::null_mut();
        if let Ok(data) = GetClipboardData(BITMAP) {
            GdipCreateBitmapFromHBITMAP(HBITMAP(data.0), HPALETTE::default(), &mut picture);
        }
        let _ = CloseClipboard();
        if picture.is_null() {
            return None;
        }
        let saved = GdipSaveImageToFile(picture.cast(), &HSTRING::from(file), &PNG, std::ptr::null());
        GdipDisposeImage(picture.cast());
        (saved == SAVED).then_some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_the_full_snip_and_not_its_preview() {
        let folder = std::env::temp_dir().join(format!("island-snips-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let start = SystemTime::now() - Duration::from_secs(60);
        let write = |name: &str, after: u64| {
            let file = fs::File::create(folder.join(name)).unwrap();
            file.set_modified(start + Duration::from_millis(after)).unwrap();
        };
        write("old.png", 0);
        write("old.json", 10);
        write("old-preview.png", 100);
        write("new.png", 5000);
        write("new.json", 5000);
        write("new-preview.png", 5090);
        let found = |since: u64| -> Vec<_> {
            let snips = new_snips(&folder, start + Duration::from_millis(since));
            snips.into_iter().map(|(file, _)| file.file_name().unwrap().to_str().unwrap().to_string()).collect()
        };
        assert_eq!(found(50), ["new.png"]);
        assert_eq!(found(5), ["old.png", "new.png"]);
        assert!(found(6000).is_empty());
        write("late.json", 9000);
        write("late.png", 9001);
        write("late-preview.png", 9080);
        assert_eq!(found(6000), ["late.png"]);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn only_her_own_oldest_snips_are_cleaned_up() {
        let folder = std::env::temp_dir().join(format!("island-kept-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        for (age, name) in ["Snip 1.png", "Snip 2.png", "mine.png", "Snip 3.txt", "Snip 4.png"].iter().enumerate() {
            let file = fs::File::create(folder.join(name)).unwrap();
            file.set_modified(UNIX_EPOCH + Duration::from_secs(1000 + age as u64)).unwrap();
        }
        forget_old_snips(&folder, 1);
        let left = |name: &str| folder.join(name).exists();
        assert!(!left("Snip 1.png") && !left("Snip 2.png"));
        assert!(left("mine.png") && left("Snip 3.txt") && left("Snip 4.png"));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn copying_the_same_text_again_moves_it_to_the_front() {
        let mut notes = Vec::new();
        (0..10).for_each(|note| add_note(&mut notes, note.to_string()));
        assert_eq!((notes.len(), notes[0].as_str()), (MOST_NOTES, "9"));
        add_note(&mut notes, "5".into());
        assert_eq!((notes.len(), &notes[..2]), (MOST_NOTES, &["5".to_string(), "9".to_string()][..]));
    }

    #[test]
    #[ignore = "reads the real snips on this computer"]
    fn lists_the_real_snips() {
        for (file, _) in new_snips(&temporary_snips().unwrap(), UNIX_EPOCH) {
            let bytes = fs::read(&file).unwrap();
            let side = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
            println!("snip {} x {}", side(16), side(20));
        }
        println!("screenshots {}", new_shots(&screenshots_folder().unwrap(), UNIX_EPOCH).len());
    }
}
