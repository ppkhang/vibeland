use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread;

use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Graphics::DirectX::Direct3D11::IDirect3DSurface;
use windows::Media::Editing::{MediaClip, MediaComposition, VideoFramePrecision};
use windows::Media::Playback::MediaPlayer;
use windows::Storage::StorageFile;
use windows::Storage::Streams::{Buffer, DataReader, InputStreamOptions};
use windows::Win32::Foundation::{E_FAIL, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, IDXGISurface};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::WinRT::Direct3D11::CreateDirect3D11SurfaceFromDXGISurface;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows::core::{Error, HSTRING, Interface, Result};

use crate::packer::free_name;
use crate::recorder::{self, open_chip};
use crate::shrinker::{Cut, shrink_video};

pub const FILM_NEWS: u32 = WM_APP + 11;

pub enum News {
    Ready(String, Film),
    Strip(String, Vec<Vec<u8>>),
    Frame(Vec<u32>, (i32, i32)),
    Ended,
    Percent(u32),
    // Which clip it was cut from, and the cut if it worked.
    Copied(String, Option<String>),
}

pub static NEWS: Mutex<Vec<News>> = Mutex::new(Vec::new());

fn report(window: isize, news: News) {
    let mut waiting = NEWS.lock().unwrap();
    // Only the latest frame matters.
    if matches!(news, News::Frame(..)) {
        waiting.retain(|news| !matches!(news, News::Frame(..)));
    }
    waiting.push(news);
    let _ = unsafe { PostMessageW(Some(HWND(window as _)), FILM_NEWS, WPARAM(0), LPARAM(0)) };
}

fn time(seconds: f64) -> TimeSpan {
    TimeSpan { Duration: (seconds * 1e7) as i64 }
}

// Plays a clip, with its pictures going to the island instead of a window.
pub struct Film(MediaPlayer);

impl Film {
    fn open(file: &str, size: (i32, i32), window: isize) -> Result<Self> {
        let screen = Screen::new(size)?;
        let player = MediaPlayer::new()?;
        // Or Windows would show it next to Spotify and give it the media keys.
        player.CommandManager()?.SetIsEnabled(false)?;
        player.SetIsVideoFrameServerEnabled(true)?;
        player.VideoFrameAvailable(&TypedEventHandler::new(move |player: windows::core::Ref<MediaPlayer>, _| {
            if let Some(frame) = player.as_ref().and_then(|player| screen.take(player).ok()) {
                report(window, News::Frame(frame, size));
            }
            Ok(())
        }))?;
        player.MediaEnded(&TypedEventHandler::new(move |_, _| {
            report(window, News::Ended);
            Ok(())
        }))?;
        player.SetFileSource(&StorageFile::GetFileFromPathAsync(&HSTRING::from(file))?.join()?)?;
        Ok(Self(player))
    }

    pub fn position(&self) -> f64 {
        let position = self.0.PlaybackSession().and_then(|session| session.Position());
        position.map_or(0.0, |position| position.Duration as f64 / 1e7)
    }

    pub fn seek(&self, seconds: f64) {
        let _ = self.0.PlaybackSession().and_then(|session| session.SetPosition(time(seconds)));
    }

    pub fn play(&self, on: bool) {
        let _ = if on { self.0.Play() } else { self.0.Pause() };
    }

    pub fn mute(&self, on: bool) {
        let _ = self.0.SetIsMuted(on);
    }
}

impl Drop for Film {
    fn drop(&mut self) {
        let _ = self.0.Close();
    }
}

// Where the player draws, and the copy of it the island can read.
struct Screen {
    context: ID3D11DeviceContext,
    texture: ID3D11Texture2D,
    tray: ID3D11Texture2D,
    surface: IDirect3DSurface,
    size: (i32, i32),
}

// Windows locks the device by itself, open_chip asks for that.
unsafe impl Send for Screen {}
unsafe impl Sync for Screen {}

impl Screen {
    fn new(size: (i32, i32)) -> Result<Self> {
        let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }?;
        let (device, context) = open_chip(&unsafe { factory.EnumAdapters1(0) }?, D3D11_CREATE_DEVICE_FLAG(0))?;
        let texture = |usage, binds: D3D11_BIND_FLAG, access: D3D11_CPU_ACCESS_FLAG| {
            let about = D3D11_TEXTURE2D_DESC {
                Width: size.0 as u32,
                Height: size.1 as u32,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: usage,
                BindFlags: binds.0 as u32,
                CPUAccessFlags: access.0 as u32,
                ..Default::default()
            };
            let mut texture = None;
            unsafe { device.CreateTexture2D(&about, None, Some(&mut texture)) }?;
            texture.ok_or(Error::from(E_FAIL))
        };
        let shown = texture(D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE, D3D11_CPU_ACCESS_FLAG(0))?;
        let tray = texture(D3D11_USAGE_STAGING, D3D11_BIND_FLAG(0), D3D11_CPU_ACCESS_READ)?;
        let surface = unsafe { CreateDirect3D11SurfaceFromDXGISurface(&shown.cast::<IDXGISurface>()?) }?.cast()?;
        Ok(Self { context, texture: shown, tray, surface, size })
    }

    fn take(&self, player: &MediaPlayer) -> Result<Vec<u32>> {
        player.CopyFrameToVideoSurface(&self.surface)?;
        let (width, height) = (self.size.0 as usize, self.size.1 as usize);
        let mut rows = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            self.context.CopyResource(&self.tray, &self.texture);
            self.context.Map(&self.tray, 0, D3D11_MAP_READ, 0, Some(&mut rows))?;
            let row = |at: usize| std::slice::from_raw_parts(rows.pData.byte_add(at * rows.RowPitch as usize).cast::<u32>(), width);
            let pixels = (0..height).flat_map(|at| row(at).iter().map(|pixel| pixel | 0xFF00_0000)).collect();
            self.context.Unmap(&self.tray, 0);
            Ok(pixels)
        }
    }
}

fn strip(file: &str, length: f64, count: usize, (width, height): (i32, i32)) -> Result<Vec<Vec<u8>>> {
    let film = MediaComposition::new()?;
    film.Clips()?.Append(&MediaClip::CreateFromFileAsync(&StorageFile::GetFileFromPathAsync(&HSTRING::from(file))?.join()?)?.join()?)?;
    let times: Vec<_> = (0..count).map(|at| time(length * (at as f64 + 0.5) / count as f64)).collect();
    let pictures = film.GetThumbnailsAsync(&windows_collections::IIterable::from(times), width, height, VideoFramePrecision::NearestKeyFrame)?.join()?;
    let read = |picture: windows::Graphics::Imaging::ImageStream| {
        let size = picture.Size()? as u32;
        let filled = picture.ReadAsync(&Buffer::Create(size)?, size, InputStreamOptions::None)?.join()?;
        let mut bytes = vec![0; filled.Length()? as usize];
        DataReader::FromBuffer(&filled)?.ReadBytes(&mut bytes)?;
        Ok(bytes)
    };
    pictures.into_iter().map(read).collect()
}

pub fn open(file: String, screen: (i32, i32), window: HWND) {
    let window = window.0 as isize;
    thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if let Ok(film) = Film::open(&file, screen, window) {
            report(window, News::Ready(file, film));
        }
    });
}

pub fn open_strip(file: String, length: f64, count: usize, cell: (i32, i32), window: HWND) {
    let window = window.0 as isize;
    thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if let Ok(pictures) = strip(&file, length, count, cell) {
            report(window, News::Strip(file, pictures));
        }
    });
}

pub fn copy(file: String, name: String, cut: Cut, most_bytes: u64, window: HWND) {
    let window = window.0 as isize;
    thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let made = shrink_video(&file, &name, cut, most_bytes, move |percent| report(window, News::Percent(percent)));
        let kept = made.map(|made| recorder::folder().and_then(|folder| move_to(&made, &folder)).unwrap_or(made));
        report(window, News::Copied(file, kept.and_then(|kept| kept.to_str().map(String::from))));
    });
}

// Next to the other clips, where it can be seen. The clips are often on another drive, where a rename can't go.
fn move_to(made: &Path, folder: &Path) -> Option<PathBuf> {
    let target = free_name(folder, made.file_stem()?.to_str()?, "mp4");
    if fs::copy(made, &target).is_err() {
        let _ = fs::remove_file(&target);
        return None;
    }
    let _ = fs::remove_file(made);
    Some(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shrinker::tests::film;
    use std::time::{Duration, Instant};
    use windows::Win32::Media::MediaFoundation::{MF_VERSION, MFSTARTUP_FULL, MFStartup};

    #[test]
    fn a_cut_moves_in_with_the_clips_and_replaces_none() {
        let folder = std::env::temp_dir().join(format!("island-cuts-{}", std::process::id()));
        let made = folder.join("made").join("a cut.mp4");
        fs::create_dir_all(made.parent().unwrap()).unwrap();
        fs::write(folder.join("a cut.mp4"), "first").unwrap();
        fs::write(&made, "second").unwrap();
        let kept = move_to(&made, &folder).unwrap();
        assert_eq!((kept.clone(), fs::read_to_string(&kept).unwrap()), (folder.join("a cut (2).mp4"), "second".into()));
        assert!(!made.exists() && fs::read_to_string(folder.join("a cut.mp4")).unwrap() == "first");
        assert!(move_to(&made, &folder).is_none() && fs::read_dir(&folder).unwrap().count() == 3);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore]
    fn times_a_full_size_copy() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_FULL).unwrap();
        }
        let source = std::env::temp_dir().join(format!("island big {}.mp4", std::process::id()));
        film(&source, (1920, 1080), 10, 0, true).unwrap();
        let size = std::fs::metadata(&source).unwrap().len();
        for (name, part, most) in [("cut", Some((2.0, 8.0)), size * 6 / 10), ("half", None, size / 2)] {
            let began = Instant::now();
            let made = shrink_video(source.to_str().unwrap(), "island big", Cut { part, sound: true }, most, |_| ()).unwrap();
            println!("{name}: {size} to {}, wanted {most}, {:?}", std::fs::metadata(&made).unwrap().len(), began.elapsed());
            std::fs::remove_file(made).unwrap();
        }
        std::fs::remove_file(source).unwrap();
    }

    #[test]
    fn plays_a_clip_and_finds_the_frame_that_was_asked_for() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_FULL).unwrap();
        }
        let source = std::env::temp_dir().join(format!("island player {}.mp4", std::process::id()));
        film(&source, (640, 360), 3, 0, true).unwrap();
        let path = source.to_str().unwrap();
        let pictures = strip(path, 3.0, 7, (75, 42)).unwrap();
        assert_eq!(pictures.len(), 7);
        assert!(pictures.iter().all(|picture| picture.len() > 100));

        NEWS.lock().unwrap().clear();
        let player = Film::open(path, (192, 108), 0).unwrap();
        player.mute(true);
        let wait = |wanted: &dyn Fn(&News) -> bool| {
            let began = Instant::now();
            while began.elapsed() < Duration::from_secs(8) {
                if std::mem::take(&mut *NEWS.lock().unwrap()).iter().any(wanted) {
                    return true;
                }
                thread::sleep(Duration::from_millis(10));
            }
            false
        };
        let is_frame = |news: &News| matches!(news, News::Frame(pixels, _) if pixels.len() == 192 * 108 && pixels.iter().any(|pixel| pixel & 0xFF_FFFF != 0));
        assert!(wait(&is_frame), "no first frame");
        player.seek(1.5);
        assert!(wait(&is_frame), "no frame after a seek");
        assert!((player.position() - 1.5).abs() < 0.1, "{}", player.position());
        player.play(true);
        assert!(wait(&|news| matches!(news, News::Ended)), "never ended");
        drop(player);
        std::fs::remove_file(source).unwrap();
    }
}
