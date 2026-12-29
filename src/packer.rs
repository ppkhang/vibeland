use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::canvas::{Rect, shrink_picture};
use crate::shrinker::{Cut, DISCORD_LIMIT, is_video, shrink_video};
use crate::catcher::{CATCHES, CAUGHT, Catch};
use crate::settings;
use crate::shelf;

pub const NO_CONSOLE: u32 = 0x0800_0000;
const KEPT_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const LONGEST_SIDE: f32 = 1920.0;

const ZIP: &str = r#"
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
$zip = [IO.Compression.ZipFile]::Open($env:ISLAND_ZIP, 'Create')
try {
    $used = @{}
    foreach ($path in [IO.File]::ReadAllLines($env:ISLAND_FILES)) {
        $item = Get-Item -LiteralPath $path -Force
        $name = $item.Name
        for ($copy = 2; $used[$name]; $copy++) { $name = "$($item.BaseName) ($copy)$($item.Extension)" }
        $used[$name] = $true
        if (-not $item.PSIsContainer) {
            [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $item.FullName, $env:ISLAND_FOLDER + $name)
            continue
        }
        $name = $env:ISLAND_FOLDER + $name
        [void]$zip.CreateEntry("$name/")
        foreach ($inner in Get-ChildItem -LiteralPath $item.FullName -Recurse -Force) {
            $inside = $name + $inner.FullName.Substring($item.FullName.TrimEnd('\').Length).Replace('\', '/')
            if ($inner.PSIsContainer) { [void]$zip.CreateEntry("$inside/") }
            else { [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $inner.FullName, $inside) }
        }
    }
} finally { $zip.Dispose() }
"#;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pocket {
    Hold,
    Zip,
    Shrink,
}

pub const POCKETS: [(Pocket, Rect, &str, &str); 3] = [
    (Pocket::Hold, Rect::new(14.0, 62.0, 164.0, 82.0), "\u{E7C3}", "Hold"),
    (Pocket::Zip, Rect::new(184.0, 62.0, 88.0, 82.0), "\u{E7B8}", "Zip"),
    (Pocket::Shrink, Rect::new(278.0, 62.0, 88.0, 82.0), "\u{E73F}", "Shrink"),
];

pub fn pocket_at(x: f32, y: f32) -> Pocket {
    POCKETS.iter().find(|(_, area, ..)| area.contains(x, y)).map_or(Pocket::Hold, |(pocket, ..)| *pocket)
}

pub fn count(files: usize) -> String {
    if files == 1 { "1 file".into() } else { format!("{files} files") }
}

pub fn start(window: HWND, pocket: Pocket, files: Vec<String>, on_shelf: Vec<String>) {
    let window = window.0 as isize;
    thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let (made, news) = made_folder()
            .map(|folder| {
                forget_old(&folder, &on_shelf);
                make(&folder, pocket, &files)
            })
            .unwrap_or_else(|| (files.clone(), "That didn't work, so I kept your files as they are".into()));
        CATCHES.lock().unwrap().push(Catch::Made(files, made, news));
        let _ = unsafe { PostMessageW(Some(HWND(window as _)), CAUGHT, WPARAM(0), LPARAM(0)) };
    });
}

fn make(folder: &Path, pocket: Pocket, files: &[String]) -> (Vec<String>, String) {
    if pocket == Pocket::Zip {
        return match zip(folder, files) {
            Some(file) => (vec![file], format!("Zipped {} into one", count(files.len()))),
            None => (files.to_vec(), "Couldn't zip those, so I kept them as they are".into()),
        };
    }
    let (mut before, mut after, mut shrunk) = (0, 0, 0);
    let results = files.iter().map(|file| match shrink(folder, file) {
        Some((small, from, to)) => {
            (before, after, shrunk) = (before + from, after + to, shrunk + 1);
            small
        }
        None => file.clone(),
    });
    let results = results.collect();
    let news = match shrunk {
        1 if is_video(&files[0]) && files.len() == 1 && after > DISCORD_LIMIT => {
            format!("Down to {}, too long to fit on Discord", size(after))
        }
        0 => "Nothing here to shrink, so I kept them as they are".into(),
        _ => format!("Shrunk from {} to {}", size(before), size(after)),
    };
    (results, news)
}

fn size(bytes: u64) -> String {
    match bytes as f64 / 1024.0 {
        kilobytes if kilobytes < 1000.0 => format!("{:.0} KB", kilobytes.max(1.0)),
        kilobytes => format!("{:.1} MB", kilobytes / 1024.0),
    }
}

pub fn made_folder() -> Option<PathBuf> {
    let folder = settings::file("made")?;
    fs::create_dir_all(&folder).ok()?;
    Some(folder)
}

pub fn forget_old(folder: &Path, on_shelf: &[String]) {
    for file in fs::read_dir(folder).into_iter().flatten().flatten() {
        let changed = file.metadata().and_then(|details| details.modified()).ok();
        let is_old = changed.is_some_and(|changed| changed.elapsed().unwrap_or_default() > KEPT_FOR);
        if is_old && !on_shelf.iter().any(|kept| Path::new(kept) == file.path()) {
            let _ = fs::remove_file(file.path());
        }
    }
}

pub fn free_name(folder: &Path, stem: &str, ending: &str) -> PathBuf {
    let names = (2..).map(|copy| format!("{stem} ({copy}).{ending}"));
    let mut names = std::iter::once(format!("{stem}.{ending}")).chain(names).map(|name| folder.join(name));
    names.find(|name| !name.exists()).unwrap()
}

pub fn stem(file: &str) -> &str {
    let path = Path::new(file);
    let name = if path.is_dir() { path.file_name() } else { path.file_stem() };
    name.and_then(|name| name.to_str()).unwrap_or("files")
}

fn zip(folder: &Path, files: &[String]) -> Option<String> {
    let name = if let [file] = files { stem(file).to_string() } else { count(files.len()) };
    let target = free_name(folder, &name, "zip");
    // Several files open up as one folder, a single one needs none.
    let inside = if files.len() > 1 { format!("{name}/") } else { String::new() };
    // Hundreds of names do not fit in a command, a list of them does.
    let list = target.with_extension("list");
    fs::write(&list, files.join("\n")).ok()?;
    let made = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", ZIP])
        .env("ISLAND_ZIP", &target)
        .env("ISLAND_FOLDER", inside)
        .env("ISLAND_FILES", &list)
        .creation_flags(NO_CONSOLE)
        .output();
    let _ = fs::remove_file(list);
    if made.is_ok_and(|made| made.status.success()) {
        return target.to_str().map(String::from);
    }
    let _ = fs::remove_file(target);
    None
}

fn shrink(folder: &Path, file: &str) -> Option<(String, u64, u64)> {
    let ending = Path::new(file).extension()?.to_str()?.to_lowercase();
    if !["png", "jpg", "jpeg", "bmp"].contains(&ending.as_str()) && !is_video(file) {
        return None;
    }
    let name = format!("{} small", stem(file));
    if is_video(file) {
        let before = fs::metadata(file).ok()?.len();
        // Half its size, or less when Discord wants less.
        let small = shrink_video(file, &name, Cut { part: None, sound: true }, DISCORD_LIMIT.min(before / 2), |_| ())?;
        return smaller(file, small);
    }
    let small = shrink_picture(Path::new(file), LONGEST_SIDE, |ending| free_name(folder, &name, ending))?;
    smaller(file, small)
}

fn smaller(file: &str, small: PathBuf) -> Option<(String, u64, u64)> {
    let (before, after) = (fs::metadata(file).ok()?.len(), fs::metadata(&small).ok()?.len());
    if after >= before {
        let _ = fs::remove_file(small);
        return None;
    }
    Some((shelf::path_text(&small)?, before, after))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{Picture, start_graphics};
    use windows::Win32::Media::MediaFoundation::{MF_VERSION, MFSTARTUP_FULL, MFStartup};

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("island-{name}-{}", std::process::id()));
        fs::create_dir_all(folder.join("made")).unwrap();
        folder
    }

    #[test]
    fn a_video_gets_smaller_and_a_broken_one_stays() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_FULL).unwrap();
        }
        let folder = folder("video");
        let files = ["film.mp4", "broken.mp4"].map(|name| folder.join(name).to_str().unwrap().to_string());
        crate::shrinker::tests::film(Path::new(&files[0]), (640, 360), 2, 0, true).unwrap();
        fs::write(&files[1], "not a video").unwrap();
        let before = fs::metadata(&files[0]).unwrap().len();
        let (made, news) = make(&folder, Pocket::Shrink, &files);
        assert!(news.starts_with("Shrunk from"), "{news}");
        assert!(made[0].ends_with("film small.mp4") && made[1] == files[1], "{made:?}");
        assert!(fs::metadata(&made[0]).unwrap().len() <= before / 2 && fs::metadata(&files[0]).unwrap().len() == before);
        fs::remove_file(&made[0]).unwrap();
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn zips_files_and_folders_with_any_name_and_keeps_the_originals() {
        let folder = folder("zip");
        for inner in ["a/thư mục", "b"] {
            fs::create_dir_all(folder.join(inner)).unwrap();
        }
        let write = |name: &str| {
            fs::write(folder.join(name), name.repeat(50)).unwrap();
            folder.join(name).to_str().unwrap().to_string()
        };
        let files = [write("một 'tệp' [1].txt"), write("a/same.txt"), write("b/same.txt")];
        write("a/thư mục/ảnh.txt");
        let all = [&files[..], &[folder.join("a").to_str().unwrap().to_string()]].concat();
        let (made, news) = make(&folder.join("made"), Pocket::Zip, &all);
        assert_eq!((made.len(), news.as_str()), (1, "Zipped 4 files into one"));
        assert!(made[0].ends_with("4 files.zip"));
        let bytes = fs::read(&made[0]).unwrap();
        let has = |name: &str| bytes.windows(name.len()).any(|part| part == name.as_bytes());
        for name in ["một 'tệp' [1].txt", "same.txt", "same (2).txt", "a/same.txt", "a/thư mục/ảnh.txt"] {
            assert!(has(&format!("4 files/{name}")), "{name}");
        }
        let (alone, _) = make(&folder.join("made"), Pocket::Zip, &all[3..]);
        let bytes = fs::read(&alone[0]).unwrap();
        assert!(alone[0].ends_with("a.zip") && bytes.windows(12).any(|part| part.starts_with(b"a/same.txt")));
        assert!(!bytes.windows(4).any(|part| part == b"file"));
        fs::remove_file(&alone[0]).unwrap();
        assert!(files.iter().all(|file| Path::new(file).exists()));
        let many = vec![files[1].clone(); 600];
        let (made, news) = make(&folder.join("made"), Pocket::Zip, &many);
        assert!(many.concat().len() > 32_767 && news == "Zipped 600 files into one");
        fs::remove_file(&made[0]).unwrap();
        let missing = [files[0].clone(), folder.join("gone.txt").to_str().unwrap().into()];
        assert_eq!(make(&folder.join("made"), Pocket::Zip, &missing).0, missing);
        assert_eq!(fs::read_dir(folder.join("made")).unwrap().count(), 1);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn shrinks_big_pictures_and_leaves_the_rest_alone() {
        start_graphics();
        let folder = folder("shrink");
        let noisy = |x: usize| (x as u32).wrapping_mul(2_654_435_761) >> 8;
        let picture = |name: &str, width: usize, height: usize, top: u32| {
            let pixels: Vec<u32> = (0..width * height).map(|x| top | noisy(x / 7) & if top == 0 { 0 } else { 0xFFFFFF }).collect();
            let mut pixels = pixels;
            pixels[0] = 0xFF00FF00;
            let file = folder.join(name);
            Picture::owning(pixels, width as i32, height as i32).save_png(&file).unwrap();
            file.to_str().unwrap().to_string()
        };
        let big = picture("big.png", 2400, 1200, 0xFF000000);
        let clear = picture("clear.png", 2400, 1200, 0);
        let text = folder.join("a.txt").to_str().unwrap().to_string();
        fs::write(&text, "hi").unwrap();
        let (made, news) = make(&folder.join("made"), Pocket::Shrink, &[big.clone(), text.clone()]);
        assert!(made[0].ends_with("big small.jpg") && made[1] == text && news.starts_with("Shrunk from"), "{made:?} {news}");
        let small = Picture::from_bytes(&fs::read(&made[0]).unwrap()).unwrap();
        assert_eq!(small.size(), (1920.0, 960.0));
        assert!(Path::new(&big).exists());
        let (made, _) = make(&folder.join("made"), Pocket::Shrink, &[clear]);
        assert!(made[0].ends_with(".png"));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_drop_outside_the_pockets_is_held() {
        assert_eq!([(20.0, 100.0), (200.0, 100.0), (300.0, 100.0), (200.0, 20.0)].map(|(x, y)| pocket_at(x, y)), [
            Pocket::Hold,
            Pocket::Zip,
            Pocket::Shrink,
            Pocket::Hold
        ]);
        assert_eq!([size(500), size(640 * 1024), size(8_600_000)], ["1 KB", "640 KB", "8.2 MB"]);
    }
}
