use std::collections::VecDeque;
use std::ffi::c_void;
use std::fs;
use std::io;
use std::mem::ManuallyDrop;
use std::os::windows::fs::{FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, E_FAIL, ERROR_SUCCESS, HANDLE, HMODULE, HWND, LPARAM, LUID, RECT, WPARAM};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::DeleteObject;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_TEMPORARY, FILE_FLAG_DELETE_ON_CLOSE};
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW};
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::FOLDERID_Videos;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Error, GUID, HRESULT, HSTRING, Interface, Result, s, w};

use crate::catcher::known_folder;
use crate::settings;
use crate::shelf;

pub const RECORDER_NEWS: u32 = WM_APP + 10;
const SECOND: i64 = 10_000_000;
const FRAMES: i64 = 30;
const FRAME: i64 = SECOND / FRAMES;
const BITRATE: u32 = 8_000_000;
const SOUND_RATE: i64 = 48_000;
const SOUND_BYTES: i64 = 4;
const SOUND_POLL: Duration = Duration::from_millis(20);
// How long a source may stay quiet before its gap counts as silence.
const SOUND_LATE: i64 = SECOND / 10;
// Windows may still be starting, or changing to another microphone.
const MICROPHONE_WAIT: i64 = 5 * SECOND;
// Turns, not time, so waking up from sleep does not count.
const MOST_SILENT: u32 = 90;
// One that never answered at all, so the next one gets its turn.
const NEVER_ANSWERED: u32 = 45;
// No H.264 encoder takes a longer side.
const LONGEST_SIDE: u32 = 4096;
const AMD: u32 = 0x1002;
// Which encoder worked last time.
static WORKED: AtomicUsize = AtomicUsize::new(0);
// Times in a row Windows says that this screen can't be recorded at all, before it is believed.
const MOST_REFUSED: u32 = 10;
#[cfg(test)]
static SEEN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
// How many pictures an encoder may hold on to, each costs about 3 MB. Only one that needs it gets more.
const FEW_WAITING: u32 = 2;
const MOST_WAITING: u32 = 4;
const WANTS_MORE: u32 = 15;
// How often a picture is taken while nothing on the screen changes.
const CALM: i64 = SECOND / 10;
// Milliseconds.
const FIRST_LOOK: u32 = 200;
const DISPLAY_DRIVERS: &str = "SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}";
// Longer than this between two turns means the laptop slept.
const NAP: i64 = 5 * SECOND;
// How much goes into one file of the tape.
const REEL: i64 = 5 * SECOND;

pub enum News {
    Saved,
    NotSaved,
    RecordingLost,
    NoMicrophone,
    Broken,
    // Nothing in this PC makes videos, so trying again is no use.
    NoEncoder,
    Removed,
    NotRemoved,
}

pub static NEWS: Mutex<Vec<News>> = Mutex::new(Vec::new());

#[derive(Clone, Copy, PartialEq)]
enum Order {
    Keep(bool),
    Record(bool),
    Save,
}

pub struct Recorder {
    window: isize,
    pub keeps: bool,
    pub records: bool,
    hears: Arc<AtomicBool>,
    worker: Option<(Sender<Order>, JoinHandle<()>)>,
    // Done recording, but maybe still finishing a file.
    ending: Vec<JoinHandle<()>>,
}

impl Recorder {
    pub fn new(window: HWND, hears: bool) -> Self {
        Self { window: window.0 as isize, keeps: false, records: false, hears: Arc::new(hears.into()), worker: None, ending: Vec::new() }
    }

    pub fn keep(&mut self, on: bool) {
        self.keeps = on;
        self.tell(Order::Keep(on));
    }

    pub fn record(&mut self, on: bool) {
        self.records = on;
        self.tell(Order::Record(on));
    }

    pub fn save(&mut self) {
        self.tell(Order::Save);
    }

    pub fn hears(&self) -> bool {
        self.hears.load(Ordering::Relaxed)
    }

    pub fn use_microphone(&self, on: bool) {
        self.hears.store(on, Ordering::Relaxed);
    }

    // Finishes a file that is still being written.
    pub fn stop(&mut self) {
        (self.keeps, self.records) = (false, false);
        if let Some((orders, worker)) = self.worker.take() {
            drop(orders);
            self.ending.push(worker);
        }
        self.ending.drain(..).for_each(|worker| drop(worker.join()));
    }

    // Both at once, or the one still wanted would start it all over.
    pub fn give_up(&mut self) {
        (self.keeps, self.records) = (false, false);
        self.tell(Order::Record(false));
    }

    // Nothing runs until there is something to record, and everything ends with the last of it.
    fn tell(&mut self, order: Order) {
        if self.worker.as_ref().is_some_and(|(_, worker)| worker.is_finished()) {
            self.worker = None;
        }
        if self.worker.is_none() && (self.keeps || self.records) {
            let (orders, receiver) = channel();
            let (window, hears) = (self.window, self.hears.clone());
            let worker = thread::spawn(move || {
                if let Err(problem) = run(&receiver, window, hears) {
                    report(window, if problem.code() == MF_E_TOPO_CODEC_NOT_FOUND { News::NoEncoder } else { News::Broken });
                }
            });
            self.worker = Some((orders, worker));
        }
        if let Some((orders, _)) = &self.worker {
            let _ = orders.send(order);
        }
        if !self.keeps && !self.records {
            self.ending.retain(|worker| !worker.is_finished());
            self.ending.extend(self.worker.take().map(|(_, worker)| worker));
        }
    }
}

fn report(window: isize, news: News) {
    NEWS.lock().unwrap().push(news);
    let _ = unsafe { PostMessageW(Some(HWND(window as _)), RECORDER_NEWS, WPARAM(0), LPARAM(0)) };
}

pub fn remove(clip: String, window: HWND) {
    let window = window.0 as isize;
    thread::spawn(move || report(window, if shelf::recycle(&clip) { News::Removed } else { News::NotRemoved }));
}

pub fn folder() -> Option<PathBuf> {
    Some(known_folder(&FOLDERID_Videos)?.join(crate::cast::NAME))
}

pub fn clips() -> Vec<String> {
    let read = folder().and_then(|folder| fs::read_dir(folder).ok());
    let is_clip = |file: &PathBuf| file.extension().is_some_and(|ending| ending.eq_ignore_ascii_case("mp4"));
    let mut clips: Vec<_> = read
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| is_clip(&entry.path()))
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path().to_str()?.to_string())))
        .collect();
    clips.sort_by(|a, b| b.cmp(a));
    clips.into_iter().map(|(_, clip)| clip).collect()
}

#[derive(Clone)]
struct Piece {
    time: i64,
    is_sound: bool,
    is_key: bool,
    data: Data,
}

#[derive(Clone)]
enum Data {
    Held(Arc<[u8]>),
    Taped { reel: Arc<fs::File>, start: u64, length: usize },
}

impl Data {
    fn len(&self) -> usize {
        match self {
            Self::Held(bytes) => bytes.len(),
            Self::Taped { length, .. } => *length,
        }
    }

    fn read(&self, target: &mut [u8]) -> io::Result<()> {
        match self {
            Self::Held(bytes) => target.copy_from_slice(bytes),
            Self::Taped { reel, start, .. } => {
                let mut done = 0;
                while done < target.len() {
                    match reel.seek_read(&mut target[done..], start + done as u64)? {
                        0 => return Err(io::ErrorKind::UnexpectedEof.into()),
                        read => done += read,
                    }
                }
            }
        }
        Ok(())
    }
}

// Keeps the last seconds out of the app's own memory. Windows only writes these files to the disk when memory gets short,
// and removes each one when the last piece in it is let go, even after a crash.
#[derive(Default)]
struct Tape {
    reel: Option<Arc<fs::File>>,
    began: i64,
    length: u64,
}

impl Tape {
    fn keep(&mut self, piece: &mut Piece) {
        let Data::Held(bytes) = &piece.data else {
            return;
        };
        let time = now();
        if time - self.began >= REEL {
            (self.reel, self.began, self.length) = (new_reel(), time, 0);
        }
        // Without room on the disk it just stays in memory.
        let Some(reel) = self.reel.clone().filter(|reel| reel.seek_write(bytes, self.length).is_ok_and(|written| written == bytes.len())) else {
            return;
        };
        let (start, length) = (self.length, bytes.len());
        self.length += length as u64;
        piece.data = Data::Taped { reel, start, length };
    }
}

// One still in use can't be opened, and one left by a power cut is used again.
fn new_reel() -> Option<Arc<fs::File>> {
    let mut options = fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(true).share_mode(0);
    options.attributes(FILE_ATTRIBUTE_TEMPORARY.0).custom_flags(FILE_FLAG_DELETE_ON_CLOSE.0);
    let folder = std::env::temp_dir();
    (0..50).find_map(|count| options.open(folder.join(format!("{} last seconds {count}.tmp", crate::cast::NAME))).ok()).map(Arc::new)
}

#[derive(Clone, Default)]
struct Format {
    width: u32,
    height: u32,
    header: Vec<u8>,
}

// From the last whole picture at or before `start`, because a video can only begin with one.
fn pieces_since(kept: &VecDeque<Piece>, start: i64) -> Vec<Piece> {
    let keys = || kept.iter().filter(|piece| piece.is_key).map(|piece| piece.time);
    let Some(from) = keys().filter(|time| *time <= start).max().or_else(|| keys().min()) else {
        return Vec::new();
    };
    let mut pieces: Vec<_> = kept.iter().filter(|piece| piece.time >= from).cloned().collect();
    pieces.sort_by_key(|piece| (piece.time, piece.is_sound));
    pieces
}

// Everything a clip from `start` on would not have in it.
fn forget(kept: &mut VecDeque<Piece>, start: i64) {
    if let Some(from) = kept.iter().filter(|piece| piece.is_key && piece.time <= start).map(|piece| piece.time).max() {
        while kept.front().is_some_and(|piece| piece.time < from) {
            kept.pop_front();
        }
    }
}

fn run(orders: &Receiver<Order>, window: isize, hears: Arc<AtomicBool>) -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
    }
    let (sounds, heard) = channel();
    let listening = Arc::new(AtomicBool::new(true));
    let ears = {
        let listening = listening.clone();
        thread::spawn(move || listen(&sounds, &listening, &hears, window))
    };
    let mut writers = Vec::new();
    let filmed = film(orders, &heard, window, &mut writers);
    listening.store(false, Ordering::Relaxed);
    let _ = ears.join();
    for writer in writers {
        let _: std::result::Result<(), _> = writer.join();
    }
    let _ = unsafe { MFShutdown() };
    filmed
}

fn film(orders: &Receiver<Order>, heard: &Receiver<Piece>, window: isize, writers: &mut Vec<JoinHandle<()>>) -> Result<()> {
    // Or two of three pictures come late while a game keeps every core busy.
    let _ = unsafe { AvSetMmThreadCharacteristicsW(w!("Capture"), &mut 0) };
    let mut camera = Camera::open()?;
    let known = WORKED.load(Ordering::Relaxed);
    let mut encoder = Encoder::open(&camera, known).or_else(|problem| if known > 0 { Encoder::open(&camera, 0) } else { Err(problem) })?;
    let clock = Clock::new()?;
    let mut kept: VecDeque<Piece> = VecDeque::new();
    let mut tape = Tape::default();
    let mut live: Option<Sender<Piece>> = None;
    let mut waiting_to_record = false;
    let mut keeps = false;
    let mut fed_at = 0;
    let mut next = now();
    let mut last_turn = now();
    loop {
        // What came before a nap ends its own file, and the recording goes on in a new one.
        let before = std::mem::replace(&mut last_turn, now());
        if last_turn - before > NAP {
            kept.clear();
            waiting_to_record |= live.take().is_some();
        }
        loop {
            match orders.try_recv() {
                Ok(Order::Keep(on)) => keeps = on,
                Ok(Order::Record(on)) => {
                    waiting_to_record = on;
                    live = None;
                }
                Ok(Order::Save) => {
                    let pieces = pieces_since(&kept, now() - settings::now().clip_seconds * SECOND);
                    let (sender, receiver) = channel();
                    pieces.into_iter().for_each(|piece| drop(sender.send(piece)));
                    writers.push(write_away(encoder.format.clone(), receiver, window, News::NotSaved));
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }
        if !keeps && !waiting_to_record && live.is_none() {
            return Ok(());
        }
        let time = now();
        // A new encoder may want a few pictures before its first answer, and a calm screen alone gives too few.
        let is_due = encoder.has_room() && (camera.look()? || !encoder.works || time - fed_at >= CALM);
        // Another main screen has another size, so it gets a file of its own too.
        if camera.is_stale
            && let Ok(other) = Camera::open()
        {
            encoder = Encoder::open(&other, 0)?;
            camera = other;
            kept.clear();
            waiting_to_record |= live.take().is_some();
            continue;
        }
        if is_due {
            fed_at = time;
        }
        let mut fresh = encoder.work(&camera, is_due, time)?;
        camera.room = encoder.room;
        fresh.extend(heard.try_iter());
        for mut piece in fresh {
            tape.keep(&mut piece);
            if live.as_ref().is_some_and(|live| live.send(piece.clone()).is_err()) {
                live = None;
            }
            kept.push_back(piece);
        }
        if waiting_to_record {
            let pieces = pieces_since(&kept, time);
            if !pieces.is_empty() {
                let (sender, receiver) = channel();
                pieces.into_iter().for_each(|piece| drop(sender.send(piece)));
                writers.push(write_away(encoder.format.clone(), receiver, window, News::RecordingLost));
                live = Some(sender);
                waiting_to_record = false;
            }
        }
        // Little is kept while only recording.
        forget(&mut kept, if keeps { now() - settings::now().clip_seconds * SECOND } else { now() });
        writers.retain(|writer| !writer.is_finished());
        next = (next + FRAME).max(now() - FRAME);
        clock.wait_until(next);
    }
}

fn now() -> i64 {
    unsafe { MFGetSystemTime() }
}

struct Clock(HANDLE);

impl Clock {
    fn new() -> Result<Self> {
        let timer = unsafe { CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0) };
        timer.map(Self)
    }

    fn wait_until(&self, time: i64) {
        let left = time - now();
        if left > 0 && unsafe { SetWaitableTimer(self.0, &-left, 0, None, None, false) }.is_ok() {
            unsafe { WaitForSingleObject(self.0, 100) };
        }
    }
}

impl Drop for Clock {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

struct Camera {
    chip: DXGI_ADAPTER_DESC1,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    video: ID3D11VideoContext1,
    output: IDXGIOutput1,
    about: DXGI_OUTPUT_DESC,
    // It shows a screen that isn't the main one any more, or that was turned.
    is_stale: bool,
    refused: u32,
    was_open: bool,
    width: u32,
    height: u32,
    screen: Option<IDXGIOutputDuplication>,
    lens: Lens,
    // As much as the encoder has.
    room: u32,
    // What the encoder gets, again and again until something changes.
    newest: ID3D11Texture2D,
    has_looked: bool,
    retry_at: i64,
    shows_pointer: bool,
}

// Everything that depends on how big the screen is right now.
struct Lens {
    shown: ID3D11Texture2D,
    processor: ID3D11VideoProcessor,
    input: ID3D11VideoProcessorInputView,
    device: ID3D11Device,
    kinds: ID3D11VideoProcessorEnumerator,
    clip: (u32, u32),
    // Grows to one more than the encoder can hold on to, and the newest.
    pool: Vec<(ID3D11Texture2D, ID3D11VideoProcessorOutputView)>,
    next: usize,
}

pub fn open_chip(chip: &IDXGIAdapter1, extra: D3D11_CREATE_DEVICE_FLAG) -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let (mut device, mut context) = (None, None);
    let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT | extra;
    unsafe {
        D3D11CreateDevice(
            chip,
            D3D_DRIVER_TYPE_UNKNOWN,
            HMODULE::default(),
            flags,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
        let (device, context) = (device.ok_or(Error::from(E_FAIL))?, context.ok_or(Error::from(E_FAIL))?);
        let _ = device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
        Ok((device, context))
    }
}

fn main_screen() -> Result<(IDXGIAdapter1, IDXGIOutput, DXGI_OUTPUT_DESC)> {
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }?;
    let screens = (0..).map_while(|index| unsafe { factory.EnumAdapters1(index) }.ok()).flat_map(|chip| {
        let outputs: Vec<_> = (0..).map_while(|index| unsafe { chip.EnumOutputs(index) }.ok()).collect();
        outputs.into_iter().filter_map(move |output| Some((chip.clone(), unsafe { output.GetDesc() }.ok().map(|about| (output, about))?)))
    });
    // The main screen is the one that starts at 0, 0.
    let is_main = |about: &DXGI_OUTPUT_DESC| about.DesktopCoordinates.left == 0 && about.DesktopCoordinates.top == 0;
    screens.map(|(chip, (output, about))| (chip, output, about)).find(|(.., about)| is_main(about)).ok_or(E_FAIL.into())
}

fn is_same_screen(one: &DXGI_OUTPUT_DESC, other: &DXGI_OUTPUT_DESC) -> bool {
    one.DeviceName == other.DeviceName && one.Rotation == other.Rotation
}

fn is_on_its_side(turned: DXGI_MODE_ROTATION) -> bool {
    turned == DXGI_MODE_ROTATION_ROTATE90 || turned == DXGI_MODE_ROTATION_ROTATE270
}

// Small enough for an encoder, which also only takes even sizes.
fn clip_size((width, height): (u32, u32)) -> (u32, u32) {
    let longest = width.max(height).max(LONGEST_SIDE) as u64;
    let fitted = |side: u32| (side as u64 * LONGEST_SIDE as u64 / longest) as u32 & !1;
    (fitted(width), fitted(height))
}

impl Camera {
    fn open() -> Result<Self> {
        unsafe {
            let (adapter, output, about) = main_screen()?;
            let RECT { left, top, right, bottom } = about.DesktopCoordinates;
            // The driver's own helper threads take about 5 MB and have nothing to do here.
            let (device, context) = open_chip(&adapter, D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS)?;
            let video = context.cast()?;
            let seen = ((right - left) as u32, (bottom - top) as u32);
            let (width, height) = clip_size(seen);
            // Windows gives the picture the way the screen is built, not the way it stands.
            let built = if is_on_its_side(about.Rotation) { (seen.1, seen.0) } else { seen };
            let lens = Lens::new(&device, &video, built, about.Rotation, (width, height))?;
            let mut camera = Self {
                chip: adapter.GetDesc1()?,
                newest: lens.pool[0].0.clone(),
                video,
                device,
                context,
                output: output.cast()?,
                about,
                is_stale: false,
                refused: 0,
                was_open: false,
                width,
                height,
                screen: None,
                lens,
                room: FEW_WAITING,
                has_looked: false,
                retry_at: 0,
                shows_pointer: false,
            };
            // Black until the screen shows something, because Windows gives no picture while it is off.
            camera.develop()?;
            Ok(camera)
        }
    }

    // Works on every change once, and says if there was one.
    fn look(&mut self) -> Result<bool> {
        if self.screen.is_none() && now() >= self.retry_at {
            // Fails while Windows shows its lock screen or asks for permission.
            let opened = unsafe { self.output.DuplicateOutput(&self.device) };
            // Always, if Windows runs the island on another chip than the one of the screen. Better no clip than a black one.
            let is_refused = opened.as_ref().is_err_and(|problem| problem.code() == DXGI_ERROR_UNSUPPORTED);
            self.refused = if is_refused { self.refused + 1 } else { 0 };
            self.was_open |= opened.is_ok();
            if self.refused > MOST_REFUSED && !self.was_open {
                return Err(E_FAIL.into());
            }
            self.screen = opened.ok();
            self.is_stale = main_screen().is_ok_and(|(.., about)| !is_same_screen(&about, &self.about));
            self.has_looked = false;
            self.retry_at = now() + SECOND / 2;
            if self.screen.is_none() {
                unsafe { self.device.GetDeviceRemovedReason() }?;
            }
        }
        let Some(screen) = self.screen.clone() else {
            return Ok(false);
        };
        let (mut about, mut picture) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
        // Longer the first time, so a recording doesn't begin black.
        let patience = if self.has_looked { 0 } else { FIRST_LOOK };
        match unsafe { screen.AcquireNextFrame(patience, &mut about, &mut picture) } {
            Ok(()) => {
                if about.LastMouseUpdateTime != 0 {
                    self.shows_pointer = about.PointerPosition.Visible.as_bool();
                }
                // It comes whole even if only the pointer moved, but it is black until the screen drew something.
                self.has_looked |= about.LastPresentTime != 0;
                #[cfg(test)]
                SEEN.fetch_add((about.LastPresentTime != 0) as u32, Ordering::Relaxed);
                let taken = picture.filter(|_| self.has_looked).map_or(Ok(false), |picture| self.take(&picture.cast()?).map(|_| true));
                let _ = unsafe { screen.ReleaseFrame() };
                taken
            }
            Err(error) if error.code() == DXGI_ERROR_WAIT_TIMEOUT => Ok(false),
            Err(_) => {
                self.screen = None;
                Ok(false)
            }
        }
    }

    fn take(&mut self, picture: &ID3D11Texture2D) -> Result<()> {
        let (mut size, mut kept) = (D3D11_TEXTURE2D_DESC::default(), D3D11_TEXTURE2D_DESC::default());
        unsafe {
            picture.GetDesc(&mut size);
            self.lens.shown.GetDesc(&mut kept);
        }
        if (size.Width, size.Height) != (kept.Width, kept.Height) {
            self.lens = Lens::new(&self.device, &self.video, (size.Width, size.Height), self.about.Rotation, (self.width, self.height))?;
        }
        unsafe { self.context.CopyResource(&self.lens.shown, picture) };
        // shortcut: no pointer on a turned screen, it would lie on its side in the wrong place. Turn it too if anyone misses it.
        if self.shows_pointer && self.about.Rotation.0 <= DXGI_MODE_ROTATION_IDENTITY.0 {
            unsafe { draw_pointer(&self.lens.shown) }?;
        }
        self.develop()
    }

    // Turns it into what the encoder takes.
    fn develop(&mut self) -> Result<()> {
        if self.lens.next == self.lens.pool.len() {
            self.lens.pool.push(self.lens.film()?);
        }
        let (picture, view) = &self.lens.pool[self.lens.next];
        self.lens.next = (self.lens.next + 1) % (self.room as usize + 2);
        self.newest = picture.clone();
        unsafe {
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: ManuallyDrop::new(Some(self.lens.input.clone())),
                ..Default::default()
            };
            let drawn = self.video.VideoProcessorBlt(&self.lens.processor, view, 0, std::slice::from_ref(&stream));
            ManuallyDrop::drop(&mut stream.pInputSurface);
            drawn
        }
    }
}

fn texture(device: &ID3D11Device, (width, height): (u32, u32), format: DXGI_FORMAT, uses: D3D11_BIND_FLAG, extra: u32) -> Result<ID3D11Texture2D> {
    let about = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_RENDER_TARGET | uses).0 as u32,
        MiscFlags: extra,
        ..Default::default()
    };
    let mut texture = None;
    unsafe { device.CreateTexture2D(&about, None, Some(&mut texture)) }?;
    texture.ok_or(Error::from(E_FAIL))
}

impl Lens {
    // shortcut: a game that changes the screen's shape mid recording gets stretched, add bars if that ever happens.
    fn new(chip: &ID3D11Device, video: &ID3D11VideoContext1, screen: (u32, u32), turned: DXGI_MODE_ROTATION, clip: (u32, u32)) -> Result<Self> {
        let shown = texture(chip, screen, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_FLAG(0), D3D11_RESOURCE_MISC_GDI_COMPATIBLE.0 as u32)?;
        let rate = DXGI_RATIONAL { Numerator: FRAMES as u32, Denominator: 1 };
        let about = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: screen.0,
            InputHeight: screen.1,
            OutputFrameRate: rate,
            OutputWidth: clip.0,
            OutputHeight: clip.1,
            Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
        };
        unsafe {
            let device: ID3D11VideoDevice = chip.cast()?;
            let kinds = device.CreateVideoProcessorEnumerator(&about)?;
            let processor = device.CreateVideoProcessor(&kinds, 0)?;
            video.VideoProcessorSetStreamColorSpace1(&processor, 0, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709);
            video.VideoProcessorSetOutputColorSpace1(&processor, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709);
            video.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            // The same turns, but one counts from 0 and the other from 1.
            video.VideoProcessorSetStreamRotation(&processor, 0, turned.0 > 1, D3D11_VIDEO_PROCESSOR_ROTATION((turned.0 - 1).max(0)));
            let mut input = None;
            let about = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC { ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D, ..Default::default() };
            device.CreateVideoProcessorInputView(&shown, &kinds, &about, Some(&mut input))?;
            let input = input.ok_or(Error::from(E_FAIL))?;
            let mut lens = Self { shown, processor, input, device: chip.clone(), kinds, clip, pool: Vec::new(), next: 0 };
            lens.pool.push(lens.film()?);
            Ok(lens)
        }
    }

    fn film(&self) -> Result<(ID3D11Texture2D, ID3D11VideoProcessorOutputView)> {
        // Not every chip knows the first way, and not every encoder needs it.
        let made = |uses| texture(&self.device, self.clip, DXGI_FORMAT_NV12, uses, 0);
        let picture = made(D3D11_BIND_VIDEO_ENCODER).or_else(|_| made(D3D11_BIND_FLAG(0)))?;
        let about = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC { ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D, ..Default::default() };
        let mut view = None;
        unsafe { self.device.cast::<ID3D11VideoDevice>()?.CreateVideoProcessorOutputView(&picture, &self.kinds, &about, Some(&mut view)) }?;
        Ok((picture, view.ok_or(Error::from(E_FAIL))?))
    }
}

unsafe fn draw_pointer(picture: &ID3D11Texture2D) -> Result<()> {
    unsafe {
        let mut pointer = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
        if GetCursorInfo(&mut pointer).is_err() || pointer.flags != CURSOR_SHOWING {
            return Ok(());
        }
        let mut shape = ICONINFO::default();
        if GetIconInfo(pointer.hCursor.into(), &mut shape).is_err() {
            return Ok(());
        }
        let _ = (DeleteObject(shape.hbmMask.into()), DeleteObject(shape.hbmColor.into()));
        let (x, y) = (pointer.ptScreenPos.x - shape.xHotspot as i32, pointer.ptScreenPos.y - shape.yHotspot as i32);
        let surface: IDXGISurface1 = picture.cast()?;
        let canvas = surface.GetDC(false)?;
        let _ = DrawIconEx(canvas, x, y, pointer.hCursor.into(), 0, 0, 0, None, DI_NORMAL);
        surface.ReleaseDC(None)
    }
}

struct Encoder {
    transform: IMFTransform,
    events: IMFMediaEventGenerator,
    _manager: IMFDXGIDeviceManager,
    settings: Option<ICodecAPI>,
    // Where pictures go in and pieces come out.
    streams: (u32, u32),
    // Which one to try if this one never answers.
    next: usize,
    works: bool,
    room: u32,
    silent: u32,
    key_at: i64,
    format: Format,
    wanted: u32,
    waiting: u32,
}

fn pair(high: u32, low: u32) -> u64 {
    (high as u64) << 32 | low as u64
}

fn video_type(kind: &windows::core::GUID, width: u32, height: u32) -> Result<IMFMediaType> {
    unsafe {
        let about = MFCreateMediaType()?;
        about.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        about.SetGUID(&MF_MT_SUBTYPE, kind)?;
        about.SetUINT64(&MF_MT_FRAME_SIZE, pair(width, height))?;
        about.SetUINT64(&MF_MT_FRAME_RATE, pair(FRAMES as u32, 1))?;
        about.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
        about.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        // Without these, players guess the colors and the clip looks washed out.
        about.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        about.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        about.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
        about.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
        Ok(about)
    }
}

fn encoded_type(width: u32, height: u32) -> Result<IMFMediaType> {
    let about = video_type(&MFVideoFormat_H264, width, height)?;
    unsafe {
        about.SetUINT32(&MF_MT_AVG_BITRATE, BITRATE)?;
        about.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
    }
    Ok(about)
}

// Windows always picks the encoder of the newest AMD driver, and that one never answers on a chip with a driver of its own.
fn own_encoder(chip: &DXGI_ADAPTER_DESC1) -> Option<IMFTransform> {
    if chip.VendorId != AMD {
        return None;
    }
    const AMD_H264: GUID = GUID::from_u128(0xadc9bc80_0f41_46c6_ab75_d693d793597d);
    type GetClass = unsafe extern "system" fn(*const GUID, *const GUID, *mut *mut c_void) -> HRESULT;
    let name = format!("ven_{:04x}&dev_{:04x}", chip.VendorId, chip.DeviceId);
    let read = |index: u32, value, kind| {
        let place = HSTRING::from(format!("{DISPLAY_DRIVERS}\\{index:04}"));
        let (mut text, mut size) = ([0u16; 2048], 4096);
        let done = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, &place, value, kind, None, Some(text.as_mut_ptr().cast()), Some(&mut size)) };
        // Only the first of several texts.
        (done == ERROR_SUCCESS).then(|| String::from_utf16_lossy(text.split(|letter| *letter == 0).next().unwrap_or_default()))
    };
    let index = (0..16).find(|index| read(*index, w!("MatchingDeviceId"), RRF_RT_REG_SZ).is_some_and(|id| id.to_lowercase().contains(&name)))?;
    let driver = read(index, w!("UserModeDriverName"), RRF_RT_REG_MULTI_SZ)?;
    let file = Path::new(&driver).with_file_name("amdh264enc64.dll");
    unsafe {
        let library = LoadLibraryExW(&HSTRING::from(file.as_path()), None, LOAD_WITH_ALTERED_SEARCH_PATH).ok()?;
        let get_class = std::mem::transmute::<unsafe extern "system" fn() -> isize, GetClass>(GetProcAddress(library, s!("DllGetClassObject"))?);
        let mut maker = std::ptr::null_mut();
        get_class(&AMD_H264, &IClassFactory::IID, &mut maker).ok().ok()?;
        (!maker.is_null()).then(|| IClassFactory::from_raw(maker))?.CreateInstance(None).ok()
    }
}

// On the chip that shows the screen: nothing has to be copied, and the other one is free for a game.
fn listed_encoders(chip: &DXGI_ADAPTER_DESC1) -> Result<Vec<IMFActivate>> {
    unsafe {
        let mut wanted = None;
        MFCreateAttributes(&mut wanted, 1)?;
        let wanted = wanted.ok_or(Error::from(E_FAIL))?;
        let luid = std::slice::from_raw_parts((&raw const chip.AdapterLuid).cast::<u8>(), size_of::<LUID>());
        wanted.SetBlob(&MFT_ENUM_ADAPTER_LUID, luid)?;
        let makes = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: MFVideoFormat_H264 };
        let (mut found, mut count) = (std::ptr::null_mut::<Option<IMFActivate>>(), 0);
        let flags = MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER;
        MFTEnum2(MFT_CATEGORY_VIDEO_ENCODER, flags, None, Some(&makes), &wanted, &mut found, &mut count)?;
        let encoders = (0..count as usize).filter_map(|index| found.add(index).read()).collect();
        CoTaskMemFree(Some(found.cast()));
        Ok(encoders)
    }
}

impl Encoder {
    // The first one from there on that starts. Whether it also works shows later.
    fn open(camera: &Camera, from: usize) -> Result<Self> {
        let (own, listed) = (own_encoder(&camera.chip), listed_encoders(&camera.chip)?);
        let mut problem = Error::from(if own.is_none() && listed.is_empty() { MF_E_TOPO_CODEC_NOT_FOUND } else { E_FAIL });
        let all = own.into_iter().map(Ok).chain(listed.iter().map(|encoder| unsafe { encoder.ActivateObject() }));
        for (place, transform) in all.enumerate().skip(from) {
            match transform.and_then(|transform| Self::start(camera, transform, place + 1)) {
                Ok(encoder) => return Ok(encoder),
                Err(other) => problem = other,
            }
        }
        Err(problem)
    }

    fn start(camera: &Camera, transform: IMFTransform, next: usize) -> Result<Self> {
        let (width, height) = (camera.width, camera.height);
        unsafe {
            transform.GetAttributes()?.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
            // Without an answer they are just 0.
            let (mut input, mut output) = ([0], [0]);
            let streams = if transform.GetStreamIDs(&mut input, &mut output).is_ok() { (input[0], output[0]) } else { (0, 0) };
            let (mut token, mut manager) = (0, None);
            MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
            let manager = manager.ok_or(Error::from(E_FAIL))?;
            manager.ResetDevice(&camera.device, token)?;
            transform.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, manager.as_raw() as usize)?;
            let settings = transform.cast::<ICodecAPI>().ok();
            if let Some(settings) = &settings {
                // Not every encoder knows all of these, and its own defaults still work.
                let _ = settings.SetValue(&CODECAPI_AVEncCommonRateControlMode, &VARIANT::from(eAVEncCommonRateControlMode_CBR.0 as u32));
                let _ = settings.SetValue(&CODECAPI_AVEncCommonMeanBitRate, &VARIANT::from(BITRATE));
                let _ = settings.SetValue(&CODECAPI_AVEncMPVGOPSize, &VARIANT::from(FRAMES as u32));
                let _ = settings.SetValue(&CODECAPI_AVEncMPVDefaultBPictureCount, &VARIANT::from(0u32));
                // Or it may want more pictures before the first piece than there are.
                if camera.chip.VendorId != AMD {
                    let _ = settings.SetValue(&CODECAPI_AVLowLatencyMode, &VARIANT::from(true));
                }
            }
            transform.SetOutputType(streams.1, &encoded_type(width, height)?, 0)?;
            transform.SetInputType(streams.0, &video_type(&MFVideoFormat_NV12, width, height)?, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            let format = Format { width, height, header: Vec::new() };
            Ok(Self { events: transform.cast()?, transform, _manager: manager, settings, streams, next, works: false, room: FEW_WAITING, silent: 0, format, wanted: 0, waiting: 0, key_at: 0 })
        }
    }

    // Some take pictures and never give any back, so one that never did makes room for the next.
    fn work(&mut self, camera: &Camera, is_due: bool, time: i64) -> Result<Vec<Piece>> {
        let fed = if is_due { self.feed(&camera.newest, time) } else { Ok(()) };
        let made = fed.and_then(|()| self.pictures());
        // Still full after emptying it, so this one runs behind and would lose pictures.
        if self.waiting >= self.room && (self.works || self.silent >= WANTS_MORE) {
            self.room = MOST_WAITING;
        }
        if made.as_ref().is_ok_and(|made| !made.is_empty()) {
            if !self.works {
                self.works = true;
                WORKED.store(self.next.saturating_sub(1), Ordering::Relaxed);
            }
            self.silent = 0;
            return made;
        }
        self.silent += 1;
        if made.is_ok() && self.silent <= if self.works { MOST_SILENT } else { NEVER_ANSWERED } {
            return made;
        }
        if self.works {
            return Err(E_FAIL.into());
        }
        // With none left, the next try begins with the first one again.
        *self = Self::open(camera, self.next).inspect_err(|_| WORKED.store(0, Ordering::Relaxed))?;
        Ok(Vec::new())
    }

    fn has_room(&self) -> bool {
        self.wanted > 0 && self.waiting < self.room
    }

    fn feed(&mut self, picture: &ID3D11Texture2D, time: i64) -> Result<()> {
        // By time and not by count, or on a calm screen a clip would have to begin much earlier.
        if time - self.key_at >= SECOND {
            self.key_at = time;
            if let Some(settings) = &self.settings {
                let _ = unsafe { settings.SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &VARIANT::from(1u32)) };
            }
        }
        unsafe {
            let sample = MFCreateSample()?;
            let buffer = MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, picture, 0, false)?;
            buffer.SetCurrentLength(buffer.cast::<IMF2DBuffer>()?.GetContiguousLength()?)?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(time)?;
            sample.SetSampleDuration(FRAME)?;
            self.transform.ProcessInput(self.streams.0, &sample, 0)?;
        }
        self.wanted -= 1;
        self.waiting += 1;
        Ok(())
    }

    fn pictures(&mut self) -> Result<Vec<Piece>> {
        let mut pieces = Vec::new();
        while let Ok(event) = unsafe { self.events.GetEvent(MF_EVENT_FLAG_NO_WAIT) } {
            let kind = unsafe { event.GetType() }?;
            if kind == METransformNeedInput.0 as u32 {
                self.wanted += 1;
            } else if kind == METransformHaveOutput.0 as u32 {
                pieces.extend(self.picture()?);
            } else if kind == MEError.0 as u32 {
                return Err(E_FAIL.into());
            }
        }
        Ok(pieces)
    }

    fn picture(&mut self) -> Result<Option<Piece>> {
        unsafe {
            let mut made = [MFT_OUTPUT_DATA_BUFFER { dwStreamID: self.streams.1, ..Default::default() }];
            let mut status = 0;
            let result = self.transform.ProcessOutput(0, &mut made, &mut status);
            let [mut made] = made;
            let sample = ManuallyDrop::take(&mut made.pSample);
            ManuallyDrop::drop(&mut made.pEvents);
            match result {
                Err(error) if error.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    self.transform.SetOutputType(self.streams.1, &self.transform.GetOutputAvailableType(self.streams.1, 0)?, 0)?;
                    return Ok(None);
                }
                result => result?,
            }
            self.waiting = self.waiting.saturating_sub(1);
            let sample = sample.ok_or(Error::from(E_FAIL))?;
            if self.format.header.is_empty()
                && let Ok(about) = self.transform.GetOutputCurrentType(self.streams.1)
                && let Ok(size) = about.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER)
            {
                let mut header = vec![0; size as usize];
                about.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut header, None)?;
                self.format.header = header;
            }
            let buffer = sample.ConvertToContiguousBuffer()?;
            let (mut start, mut length) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut start, None, Some(&mut length))?;
            let data = Data::Held(Arc::from(std::slice::from_raw_parts(start, length as usize)));
            buffer.Unlock()?;
            let is_key = sample.GetUINT32(&MFSampleExtension_CleanPoint).is_ok_and(|key| key != 0);
            Ok(Some(Piece { time: sample.GetSampleTime()?, is_sound: false, is_key, data }))
        }
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        let _ = unsafe { self.transform.cast::<IMFShutdown>().and_then(|transform| transform.Shutdown()) };
    }
}

fn sound_format() -> WAVEFORMATEX {
    WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 2,
        nSamplesPerSec: SOUND_RATE as u32,
        nAvgBytesPerSec: (SOUND_RATE * SOUND_BYTES) as u32,
        nBlockAlign: SOUND_BYTES as u16,
        wBitsPerSample: 16,
        cbSize: 0,
    }
}

// One sound device as an unbroken line of samples, with silence wherever it had nothing to say.
#[derive(Default)]
struct Line {
    samples: VecDeque<i16>,
    end: i64,
}

impl Line {
    fn from(time: i64) -> Self {
        Self { samples: VecDeque::new(), end: time }
    }

    fn stay_quiet_until(&mut self, time: i64) {
        let missing = (time - self.end) * SOUND_RATE / SECOND;
        if missing > 0 {
            self.samples.extend(std::iter::repeat_n(0, missing as usize * 2));
            self.end += missing * SECOND / SOUND_RATE;
        }
    }

    fn hear(&mut self, time: i64, samples: &[i16]) {
        // Small differences are only the two clocks disagreeing.
        let slack = SECOND / 50;
        if time > self.end + slack {
            self.stay_quiet_until(time);
        }
        let late = if time < self.end - slack { (self.end - time) * SOUND_RATE / SECOND } else { 0 };
        let samples = samples.get(late as usize * 2..).unwrap_or_default();
        self.samples.extend(samples);
        self.end += samples.len() as i64 / 2 * SECOND / SOUND_RATE;
    }
}

struct Ear {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    device: String,
}

fn default_device(devices: &IMMDeviceEnumerator, side: EDataFlow) -> Result<(IMMDevice, String)> {
    unsafe {
        let device = devices.GetDefaultAudioEndpoint(side, eConsole)?;
        let name = device.GetId()?;
        let text = name.to_string().unwrap_or_default();
        CoTaskMemFree(Some(name.0.cast()));
        Ok((device, text))
    }
}

impl Ear {
    fn open(devices: &IMMDeviceEnumerator, side: EDataFlow) -> Result<Self> {
        unsafe {
            let (endpoint, device) = default_device(devices, side)?;
            let client: IAudioClient = endpoint.Activate(CLSCTX_ALL, None)?;
            let convert = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            let flags = if side == eRender { convert | AUDCLNT_STREAMFLAGS_LOOPBACK } else { convert };
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, SECOND / 2, 0, &sound_format(), None)?;
            let capture = client.GetService()?;
            client.Start()?;
            Ok(Self { client, capture, device })
        }
    }

    fn hear(&self, line: &mut Line) -> Result<()> {
        unsafe {
            while self.capture.GetNextPacketSize()? > 0 {
                let (mut start, mut frames, mut flags, mut time) = (std::ptr::null_mut(), 0, 0, 0);
                self.capture.GetBuffer(&mut start, &mut frames, &mut flags, None, Some(&mut time))?;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                    line.hear(time as i64, &vec![0; frames as usize * 2]);
                } else {
                    line.hear(time as i64, std::slice::from_raw_parts(start.cast(), frames as usize * 2));
                }
                self.capture.ReleaseBuffer(frames)?;
            }
        }
        Ok(())
    }
}

impl Drop for Ear {
    fn drop(&mut self) {
        let _ = unsafe { self.client.Stop() };
    }
}

fn mix(lines: &mut [Line]) -> Vec<i16> {
    let ready = lines.iter().map(|line| line.samples.len()).min().unwrap_or(0);
    let mut mixed = vec![0i16; ready];
    for line in lines {
        for (mixed, sample) in mixed.iter_mut().zip(line.samples.drain(..ready)) {
            *mixed = mixed.saturating_add(sample);
        }
    }
    mixed
}

fn listen(sounds: &Sender<Piece>, listening: &AtomicBool, hears: &AtomicBool, window: isize) {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let Ok(devices) = (unsafe { CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) }) else {
        return;
    };
    let mut time = now();
    // What the computer plays, then the microphone while it is on.
    let mut lines = vec![Line::from(time)];
    let mut ears = [None, None];
    let mut had_microphone = time;
    for turn in 0u32.. {
        if !listening.load(Ordering::Relaxed) {
            return;
        }
        if now() - time > NAP {
            time = now();
            had_microphone = time;
            lines.iter_mut().for_each(|line| *line = Line::from(time));
        }
        let wants_microphone = hears.load(Ordering::Relaxed);
        if wants_microphone && lines.len() == 1 {
            lines.push(Line::from(time));
            ears[1] = Ear::open(&devices, eCapture).ok();
            had_microphone = now();
        } else if !wants_microphone && lines.len() == 2 {
            lines.truncate(1);
            ears[1] = None;
        }
        for (index, line) in lines.iter_mut().enumerate() {
            let side = if index == 0 { eRender } else { eCapture };
            // Once a second, so plugging in headphones doesn't lose the sound.
            if turn % 50 == 0 {
                let current = default_device(&devices, side).map(|(_, name)| name).unwrap_or_default();
                if ears[index].as_ref().is_none_or(|ear: &Ear| ear.device != current) {
                    ears[index] = Ear::open(&devices, side).ok();
                }
            }
            if index == 1 && ears[1].is_some() {
                had_microphone = now();
            } else if index == 1 && now() - had_microphone > MICROPHONE_WAIT {
                hears.store(false, Ordering::Relaxed);
                report(window, News::NoMicrophone);
            }
            if ears[index].as_ref().is_some_and(|ear| ear.hear(line).is_err()) {
                ears[index] = None;
            }
            line.stay_quiet_until(now() - SOUND_LATE);
        }
        let mixed = mix(&mut lines);
        if !mixed.is_empty() {
            let length = mixed.len() as i64 / 2 * SECOND / SOUND_RATE;
            let data = Data::Held(mixed.iter().flat_map(|sample| sample.to_le_bytes()).collect());
            if sounds.send(Piece { time, is_sound: true, is_key: false, data }).is_err() {
                return;
            }
            time += length;
        }
        thread::sleep(SOUND_POLL);
    }
}

// Ends when nothing more can come, which for a saved clip is right after its last piece.
fn write_away(format: Format, pieces: Receiver<Piece>, window: isize, failure: News) -> JoinHandle<()> {
    thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let written = new_name().is_some_and(|file| write(&format, &pieces, &file).is_ok());
        report(window, if written { News::Saved } else { failure });
    })
}

fn new_name() -> Option<PathBuf> {
    let folder = folder()?;
    fs::create_dir_all(&folder).ok()?;
    let time = unsafe { GetLocalTime() };
    let name = format!("{}-{:02}-{:02} {:02}.{:02}.{:02}", time.wYear, time.wMonth, time.wDay, time.wHour, time.wMinute, time.wSecond);
    let names = (1..100).map(|count| if count == 1 { name.clone() } else { format!("{name} ({count})") });
    // Claims the name right away, so two clips in one second never share it.
    names.map(|name| folder.join(name + ".mp4")).find(|file| {
        !file.exists() && fs::OpenOptions::new().write(true).create_new(true).open(file.with_extension("part")).is_ok()
    })
}

fn write(format: &Format, pieces: &Receiver<Piece>, file: &Path) -> Result<()> {
    let part = file.with_extension("part");
    let written = write_part(format, pieces, &part).and_then(|()| fs::rename(&part, file).map_err(Error::from));
    if written.is_err() {
        let _ = fs::remove_file(&part);
    }
    written
}

fn write_part(format: &Format, pieces: &Receiver<Piece>, part: &Path) -> Result<()> {
    let first = pieces.recv().map_err(|_| Error::from(E_FAIL))?;
    unsafe {
        let mut settings = None;
        MFCreateAttributes(&mut settings, 2)?;
        let settings = settings.ok_or(Error::from(E_FAIL))?;
        settings.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
        settings.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
        let writer = MFCreateSinkWriterFromURL(&HSTRING::from(part), None, &settings)?;
        let video = encoded_type(format.width, format.height)?;
        if !format.header.is_empty() {
            video.SetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &format.header)?;
        }
        let pictures = writer.AddStream(&video)?;
        writer.SetInputMediaType(pictures, &video, None)?;
        let sound_type = |kind, bytes_a_second: i64| -> Result<IMFMediaType> {
            let about = MFCreateMediaType()?;
            about.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            about.SetGUID(&MF_MT_SUBTYPE, kind)?;
            about.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            about.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, SOUND_RATE as u32)?;
            about.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
            about.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes_a_second as u32)?;
            Ok(about)
        };
        let sounds = writer.AddStream(&sound_type(&MFAudioFormat_AAC, 24_000)?)?;
        let raw = sound_type(&MFAudioFormat_PCM, SOUND_RATE * SOUND_BYTES)?;
        raw.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, SOUND_BYTES as u32)?;
        writer.SetInputMediaType(sounds, &raw, None)?;
        writer.BeginWriting()?;
        let start = first.time;
        for piece in std::iter::once(first).chain(pieces.iter()).filter(|piece| piece.time >= start) {
            let buffer = MFCreateMemoryBuffer(piece.data.len() as u32)?;
            let mut target = std::ptr::null_mut();
            buffer.Lock(&mut target, None, None)?;
            let read = piece.data.read(std::slice::from_raw_parts_mut(target, piece.data.len()));
            buffer.Unlock()?;
            read?;
            buffer.SetCurrentLength(piece.data.len() as u32)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(piece.time - start)?;
            let length = if piece.is_sound { piece.data.len() as i64 / SOUND_BYTES * SECOND / SOUND_RATE } else { FRAME };
            sample.SetSampleDuration(length)?;
            sample.SetUINT32(&MFSampleExtension_CleanPoint, (piece.is_key || piece.is_sound).into())?;
            writer.WriteSample(if piece.is_sound { sounds } else { pictures }, &sample)?;
        }
        writer.Finalize()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(seconds: i64, is_sound: bool, is_key: bool) -> Piece {
        Piece { time: seconds * SECOND, is_sound, is_key, data: Data::Held(Arc::from([])) }
    }

    #[test]
    fn a_clip_starts_with_a_whole_picture() {
        let kept: VecDeque<_> = [(1, false, true), (2, false, false), (3, false, true), (5, false, false), (4, true, false), (6, false, true)]
            .map(|(time, is_sound, is_key)| piece(time, is_sound, is_key))
            .into();
        let times = |start: i64| pieces_since(&kept, start * SECOND).iter().map(|piece| piece.time / SECOND).collect::<Vec<_>>();
        assert_eq!(times(4), [3, 4, 5, 6]);
        assert_eq!(times(0), [1, 2, 3, 4, 5, 6]);
        assert!(pieces_since(&VecDeque::from([piece(1, true, false)]), 0).is_empty());
    }

    #[test]
    fn only_what_no_clip_needs_is_forgotten() {
        let mut kept: VecDeque<_> = [(1, true), (2, false), (3, true), (4, false), (6, true)].map(|(time, is_key)| piece(time, false, is_key)).into();
        forget(&mut kept, 0);
        assert_eq!(kept.len(), 5);
        forget(&mut kept, 5 * SECOND);
        assert_eq!(kept.iter().map(|piece| piece.time / SECOND).collect::<Vec<_>>(), [3, 4, 6]);
    }

    #[test]
    fn a_clip_being_saved_outlives_what_is_forgotten() {
        let bytes = |time: i64| vec![time as u8; 70_000 + time as usize];
        let mut tape = Tape::default();
        let mut kept: VecDeque<_> = (0..6)
            .map(|time| {
                let mut piece = Piece { data: Data::Held(bytes(time).into()), ..piece(time, false, true) };
                // A file for every two pieces.
                tape.began = if time % 2 == 0 { 0 } else { now() };
                tape.keep(&mut piece);
                assert!(matches!(piece.data, Data::Taped { .. }));
                piece
            })
            .collect();
        let saving = pieces_since(&kept, 0);
        forget(&mut kept, 5 * SECOND);
        drop(tape);
        assert_eq!((kept.len(), saving.len()), (1, 6));
        for (time, piece) in saving.iter().enumerate() {
            let mut read = vec![0; piece.data.len()];
            piece.data.read(&mut read).unwrap();
            assert!(read == bytes(time as i64));
        }
    }

    #[test]
    fn silence_fills_the_gaps_and_both_sources_line_up() {
        let mut game = Line::from(0);
        game.hear(SECOND, &[5; 960]);
        assert_eq!(game.samples.len() as i64, SOUND_RATE * 2 + 960);
        assert_eq!((game.samples[0], game.samples.back()), (0, Some(&5)));
        // Something that is already filled in is not heard twice.
        game.hear(0, &[7; 960]);
        assert!(!game.samples.contains(&7));
        let mut voice = Line::from(0);
        voice.stay_quiet_until(SECOND / 2);
        let mut lines = [game, voice];
        assert_eq!(mix(&mut lines).len() as i64, SOUND_RATE);
        lines[1].hear(SECOND / 2, &[i16::MAX; 96_000]);
        assert_eq!(mix(&mut lines).last(), Some(&i16::MAX));
    }

    #[test]
    fn big_screens_are_made_smaller_and_keep_their_shape() {
        let sizes = [(1920, 1080), (1367, 769), (3840, 2160), (5120, 1440), (7680, 4320), (1440, 5120)].map(clip_size);
        assert_eq!(sizes, [(1920, 1080), (1366, 768), (3840, 2160), (4096, 1152), (4096, 2304), (1152, 4096)]);
    }

    #[test]
    fn only_another_or_a_turned_screen_is_a_new_one() {
        let named = |letter: u16, turned| {
            let mut about = DXGI_OUTPUT_DESC { Rotation: turned, ..Default::default() };
            about.DeviceName[0] = letter;
            about
        };
        let usual = named(1, DXGI_MODE_ROTATION_IDENTITY);
        // A game with its own resolution is still the same one.
        let smaller = DXGI_OUTPUT_DESC { DesktopCoordinates: RECT { right: 800, bottom: 600, ..Default::default() }, ..usual };
        assert!(is_same_screen(&usual, &smaller));
        assert!(!is_same_screen(&usual, &named(2, DXGI_MODE_ROTATION_IDENTITY)));
        assert!(!is_same_screen(&usual, &named(1, DXGI_MODE_ROTATION_ROTATE90)));
    }

    // Starts with the one Windows picks, which never answers on some AMD chips, and has to end up with one that does.
    #[test]
    #[ignore = "uses the graphics chip"]
    fn a_silent_encoder_makes_room_for_the_next() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_FULL).unwrap();
        }
        let camera = Camera::open().unwrap();
        let listed = listed_encoders(&camera.chip).unwrap();
        println!("own {}, listed {}", own_encoder(&camera.chip).is_some(), listed.len());
        let picked = unsafe { listed[0].ActivateObject() }.unwrap();
        let mut encoder = Encoder::start(&camera, picked, 0).unwrap();
        let (start, mut made) = (now(), 0);
        while made < 10 && now() - start < 10 * SECOND {
            let is_due = encoder.has_room();
            made += encoder.work(&camera, is_due, now()).unwrap().len();
            thread::sleep(Duration::from_millis(33));
        }
        println!("{made} made after {:.1} s, changed encoder {}", (now() - start) as f64 / SECOND as f64, encoder.next > 0);
        assert!(made >= 10);
    }

    // Red at the top left of a screen that was turned to the right is at its bottom left as it was built.
    #[test]
    #[ignore = "uses the graphics chip"]
    fn a_turned_screen_is_the_right_way_up_in_a_clip() {
        let (chip, ..) = main_screen().unwrap();
        let (device, context) = open_chip(&chip, D3D11_CREATE_DEVICE_FLAG(0)).unwrap();
        let video: ID3D11VideoContext1 = context.cast().unwrap();
        let (width, height) = (640usize, 320usize);
        for (turned, bright) in [(DXGI_MODE_ROTATION_IDENTITY, (0, 0)), (DXGI_MODE_ROTATION_ROTATE90, (0, 1)), (DXGI_MODE_ROTATION_ROTATE180, (1, 1)), (DXGI_MODE_ROTATION_ROTATE270, (1, 0))] {
            let clip = if is_on_its_side(turned) { (height, width) } else { (width, height) };
            let lens = Lens::new(&device, &video, (width as u32, height as u32), turned, (clip.0 as u32, clip.1 as u32)).unwrap();
            let is_bright = |x: usize, y: usize| (x * 2 / width, y * 2 / height) == bright;
            let pixels: Vec<u32> = (0..width * height).map(|at| if is_bright(at % width, at / width) { u32::MAX } else { 0xFF00_0000 }).collect();
            unsafe {
                context.UpdateSubresource(&lens.shown, 0, None, pixels.as_ptr().cast(), width as u32 * 4, 0);
                let (picture, view) = &lens.pool[0];
                let mut stream = D3D11_VIDEO_PROCESSOR_STREAM { Enable: true.into(), pInputSurface: ManuallyDrop::new(Some(lens.input.clone())), ..Default::default() };
                video.VideoProcessorBlt(&lens.processor, view, 0, std::slice::from_ref(&stream)).unwrap();
                ManuallyDrop::drop(&mut stream.pInputSurface);
                let mut about = D3D11_TEXTURE2D_DESC::default();
                picture.GetDesc(&mut about);
                (about.Usage, about.BindFlags, about.CPUAccessFlags) = (D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32);
                let mut tray = None;
                device.CreateTexture2D(&about, None, Some(&mut tray)).unwrap();
                let tray = tray.unwrap();
                context.CopyResource(&tray, picture);
                let mut read = D3D11_MAPPED_SUBRESOURCE::default();
                context.Map(&tray, 0, D3D11_MAP_READ, 0, Some(&mut read)).unwrap();
                let seen = [(1, 1), (3, 1), (1, 3), (3, 3)].map(|(x, y)| *read.pData.cast::<u8>().add(clip.1 * y / 4 * read.RowPitch as usize + clip.0 * x / 4) > 128);
                context.Unmap(&tray, 0);
                assert_eq!(seen, [true, false, false, false], "{turned:?}");
            }
        }
    }

    // A made-up picture goes the whole way into a clip, never the real screen.
    #[test]
    #[ignore = "uses the graphics chip"]
    fn colors_survive_the_way_into_a_clip() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_FULL).unwrap();
        }
        let mut camera = Camera::open().unwrap();
        let (width, height) = (camera.width as usize, camera.height as usize);
        // Red on the left, blue on the right, grey underneath.
        let color = |at: usize| match (at / width >= height / 2, at % width >= width / 2) {
            (true, _) => 0xFF80_8080u32,
            (_, true) => 0xFF00_00FF,
            _ => 0xFFFF_0000,
        };
        let pixels: Vec<u32> = (0..width * height).map(color).collect();
        unsafe { camera.context.UpdateSubresource(&camera.lens.shown, 0, None, pixels.as_ptr().cast(), width as u32 * 4, 0) };
        let mut encoder = Encoder::open(&camera, 0).unwrap();
        let (sender, receiver) = channel();
        let mut made = 0;
        for _ in 0..90 {
            for piece in encoder.pictures().unwrap() {
                made += 1;
                sender.send(piece).unwrap();
            }
            if encoder.has_room() {
                camera.develop().unwrap();
                encoder.feed(&camera.newest, now()).unwrap();
            }
            thread::sleep(Duration::from_millis(16));
        }
        sender.send(Piece { time: now(), is_sound: true, is_key: true, data: Data::Held(vec![0; 19200].into()) }).unwrap();
        drop(sender);
        assert!(made > 60, "{made}");
        let clip = std::env::temp_dir().join(format!("island-colors-{}.mp4", std::process::id()));
        write(&encoder.format, &receiver, &clip).unwrap();
        let seen = decode_one(clip.to_str().unwrap(), width, height);
        fs::remove_file(&clip).unwrap();
        println!("red, blue, grey as brightness and two colors: {seen:?}");
        for (seen, wanted) in seen.into_iter().zip([[63, 102, 240], [32, 240, 118], [126, 128, 128]]) {
            assert!(seen.iter().zip(wanted).all(|(seen, wanted)| (seen - wanted).abs() < 6), "{seen:?} {wanted:?}");
        }
    }

    // Every picture is different, and they come as fast as the encoder takes them.
    #[test]
    #[ignore = "uses the graphics chip"]
    fn every_picture_arrives_whole_and_in_turn() {
        const COUNT: usize = 300;
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_FULL).unwrap();
        }
        let mut camera = Camera::open().unwrap();
        let (width, height) = (camera.width as usize, camera.height as usize);
        let shade = |turn: usize| (turn * 37 % 256) as u8;
        let mut encoder = Encoder::open(&camera, 0).unwrap();
        let (sender, receiver) = channel();
        let (mut fed, mut made) = (0, 0);
        let end = now() + 20 * SECOND;
        while fed < COUNT && now() < end {
            for piece in encoder.pictures().unwrap() {
                made += 1;
                sender.send(piece).unwrap();
            }
            if encoder.has_room() {
                let pixels = vec![shade(fed); width * height * 4];
                unsafe { camera.context.UpdateSubresource(&camera.lens.shown, 0, None, pixels.as_ptr().cast(), width as u32 * 4, 0) };
                camera.develop().unwrap();
                encoder.feed(&camera.newest, fed as i64 * FRAME).unwrap();
                fed += 1;
            }
        }
        sender.send(Piece { time: 0, is_sound: true, is_key: true, data: Data::Held(vec![0; 19200].into()) }).unwrap();
        drop(sender);
        let clip = std::env::temp_dir().join(format!("island-turns-{}.mp4", std::process::id()));
        write(&encoder.format, &receiver, &clip).unwrap();
        let seen = shades(clip.to_str().unwrap(), width, height);
        fs::remove_file(&clip).unwrap();
        println!("{made} made, {} read", seen.len());
        // Only more pictures would push the last ones out.
        assert!(seen.len() > COUNT - 10);
        for (turn, seen) in seen.into_iter().enumerate() {
            // Video keeps brightness between 16 and 235.
            let wanted = 16 + shade(turn) as i32 * 219 / 255;
            assert!(seen.iter().all(|seen| (*seen as i32 - wanted).abs() < 6), "{turn}: {seen:?}, not {wanted}");
        }
    }

    // The brightness near the top, the middle and the bottom of every picture.
    fn shades(clip: &str, width: usize, height: usize) -> Vec<[u8; 3]> {
        unsafe {
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(clip), None).unwrap();
            let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
            let about = MFCreateMediaType().unwrap();
            about.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).unwrap();
            about.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12).unwrap();
            reader.SetCurrentMediaType(stream, None, &about).unwrap();
            let mut seen = Vec::new();
            loop {
                let (mut flags, mut sample) = (0, None);
                reader.ReadSample(stream, 0, None, Some(&mut flags), None, Some(&mut sample)).unwrap();
                if let Some(sample) = sample {
                    let buffer = sample.ConvertToContiguousBuffer().unwrap();
                    let (mut start, mut length) = (std::ptr::null_mut(), 0);
                    buffer.Lock(&mut start, None, Some(&mut length)).unwrap();
                    let bytes = std::slice::from_raw_parts(start, length as usize);
                    seen.push([20, height / 2, height - 20].map(|y| bytes[y * width + width / 2]));
                    buffer.Unlock().unwrap();
                }
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    return seen;
                }
            }
        }
    }

    // The middles of the three areas in the tenth picture.
    fn decode_one(clip: &str, width: usize, height: usize) -> [[i32; 3]; 3] {
        unsafe {
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(clip), None).unwrap();
            let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
            let about = MFCreateMediaType().unwrap();
            about.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).unwrap();
            about.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12).unwrap();
            reader.SetCurrentMediaType(stream, None, &about).unwrap();
            let mut pictures = Vec::new();
            while pictures.len() < 10 {
                let (mut flags, mut sample) = (0, None);
                reader.ReadSample(stream, 0, None, Some(&mut flags), None, Some(&mut sample)).unwrap();
                pictures.extend(sample);
                assert!(flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 == 0);
            }
            let buffer = pictures[9].ConvertToContiguousBuffer().unwrap();
            let (mut start, mut length) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut start, None, Some(&mut length)).unwrap();
            let bytes = std::slice::from_raw_parts(start, length as usize);
            // Decoders round the height up to whole blocks.
            let rows = bytes.len() * 2 / 3 / width;
            [(width / 4, height / 4), (width * 3 / 4, height / 4), (width / 2, height * 3 / 4)].map(|(x, y)| {
                let color = (rows + y / 2) * width + x / 2 * 2;
                [bytes[y * width + x], bytes[color], bytes[color + 1]].map(i32::from)
            })
        }
    }

    // Fast for a second, then calm for four, the way a real screen goes.
    #[test]
    #[ignore = "uses the graphics chip"]
    fn uneven_pictures_keep_their_time() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_FULL).unwrap();
        }
        let mut camera = Camera::open().unwrap();
        let mut encoder = Encoder::open(&camera, 0).unwrap();
        let (start, mut fed, mut pieces) = (now(), Vec::new(), VecDeque::new());
        let mut slowest = 0;
        while now() - start < 6 * SECOND {
            let time = now();
            for piece in encoder.pictures().unwrap() {
                slowest = slowest.max(time - piece.time);
                pieces.push_back(piece);
            }
            let pause = if (time - start) / SECOND % 5 == 0 { FRAME } else { CALM };
            if encoder.has_room() && fed.last().is_none_or(|last| time - last >= pause) {
                camera.develop().unwrap();
                encoder.feed(&camera.newest, time).unwrap();
                fed.push(time);
            }
            thread::sleep(Duration::from_millis(2));
        }
        let keys: Vec<_> = pieces.iter().filter(|piece| piece.is_key).map(|piece| (piece.time - start) as f64 / SECOND as f64).collect();
        println!("fed {}, made {}, slowest {:.3} s, whole pictures at {keys:.2?}", fed.len(), pieces.len(), slowest as f64 / SECOND as f64);
        assert!(keys.windows(2).all(|pair| (0.9..1.3).contains(&(pair[1] - pair[0]))), "{keys:?}");
        assert!(slowest < SECOND / 2);
        let (sender, receiver) = channel();
        let first = pieces[0].time;
        let wanted: Vec<_> = pieces.iter().map(|piece| piece.time - first).collect();
        pieces.into_iter().for_each(|piece| sender.send(piece).unwrap());
        sender.send(Piece { time: first, is_sound: true, is_key: true, data: Data::Held(vec![0; 19200].into()) }).unwrap();
        drop(sender);
        let clip = std::env::temp_dir().join("island throws this away.mp4");
        write(&encoder.format, &receiver, &clip).unwrap();
        let reader = unsafe { MFCreateSourceReaderFromURL(&HSTRING::from(clip.as_path()), None) }.unwrap();
        let mut seen = Vec::new();
        loop {
            let (mut flags, mut time, mut sample) = (0, 0, None);
            unsafe { reader.ReadSample(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, 0, None, Some(&mut flags), Some(&mut time), Some(&mut sample)) }.unwrap();
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                break;
            }
            seen.extend(sample.map(|_| time));
        }
        drop(reader);
        let whole = crate::shrinker::Cut { part: None, sound: true };
        let small = crate::shrinker::shrink_video(clip.to_str().unwrap(), "island test clip", whole, 1_000_000, |_| ()).unwrap();
        let read = |file: &Path| read_back(file.to_str().unwrap()).unwrap()[0];
        println!("clip {:?}, smaller {:?}", read(&clip), read(&small));
        let lengths = [&clip, &small].map(|file| read(file).2);
        fs::remove_file(&clip).unwrap();
        fs::remove_file(&small).unwrap();
        assert!((lengths[0] - lengths[1]).abs() < 0.2, "{lengths:?}");
        let furthest = wanted.iter().zip(&seen).map(|(wanted, seen)| (wanted - seen).abs()).max().unwrap();
        println!("{} written, {} read, furthest off {:.4} s", wanted.len(), seen.len(), furthest as f64 / SECOND as f64);
        assert!(seen.len() == wanted.len() && furthest < SECOND / 200);
    }

    // Prints numbers only and never looks at the pictures.
    #[test]
    #[ignore = "records the real screen for some seconds"]
    fn records_the_last_seconds() {
        let before = clips();
        let mut recorder = Recorder::new(HWND::default(), false);
        recorder.keep(true);
        thread::sleep(Duration::from_secs(settings::now().clip_seconds as u64 - 6));
        recorder.record(true);
        let times = || unsafe {
            let mut times = [windows::Win32::Foundation::FILETIME::default(); 4];
            let [a, b, c, d] = &mut times;
            GetProcessTimes(GetCurrentProcess(), a, b, c, d).unwrap();
            [times[2], times[3]].map(|time| (time.dwHighDateTime as i64) << 32 | time.dwLowDateTime as i64).iter().sum::<i64>()
        };
        let used = times();
        thread::sleep(Duration::from_secs(5));
        println!("processor {:.1}% of one core", (times() - used) as f64 / (5 * SECOND) as f64 * 100.0);
        recorder.record(false);
        thread::sleep(Duration::from_secs(4));
        recorder.save();
        thread::sleep(Duration::from_secs(1));
        recorder.stop();
        let news = std::mem::take(&mut *NEWS.lock().unwrap());
        println!("news {}, all saved {}", news.len(), news.iter().all(|news| matches!(news, News::Saved)));
        let made: Vec<_> = clips().into_iter().filter(|clip| !before.contains(clip)).collect();
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL).unwrap() };
        let mut lengths = Vec::new();
        for clip in &made {
            let size = fs::metadata(clip).unwrap().len();
            let read = read_back(clip);
            fs::remove_file(clip).unwrap();
            let [pictures, sounds] = read.unwrap();
            println!("{size} bytes, pictures {pictures:?}, sounds {sounds:?}");
            assert!(pictures.3 && (pictures.2 - sounds.2).abs() < 0.3);
            // Fewer pictures on a calm screen, but never a long wait.
            assert!(pictures.1 < 0.25, "{pictures:?}");
            lengths.push(pictures.2);
        }
        lengths.sort_by(f64::total_cmp);
        println!("saw {} new pictures of the screen", SEEN.load(Ordering::Relaxed));
        assert_eq!(lengths.len(), 2);
        assert!(SEEN.load(Ordering::Relaxed) > 0, "it was all black");
        assert!((4.5..7.0).contains(&lengths[0]) && (-0.2..1.6).contains(&(lengths[1] - settings::now().clip_seconds as f64)), "{lengths:?}");
    }

    // For pictures and sound: how many, the longest gap, when they end, and if they start clean. Decodes everything.
    fn read_back(clip: &str) -> Result<[(u32, f64, f64, bool); 2]> {
        unsafe {
            let mut read = [(0, 0.0, 0.0, false); 2];
            for (index, (stream, kind, raw)) in [
                (MF_SOURCE_READER_FIRST_VIDEO_STREAM, MFMediaType_Video, MFVideoFormat_NV12),
                (MF_SOURCE_READER_FIRST_AUDIO_STREAM, MFMediaType_Audio, MFAudioFormat_PCM),
            ]
            .into_iter()
            .enumerate()
            {
                let reader = MFCreateSourceReaderFromURL(&HSTRING::from(clip), None)?;
                let stream = stream.0 as u32;
                reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
                reader.SetStreamSelection(stream, true)?;
                let about = MFCreateMediaType()?;
                about.SetGUID(&MF_MT_MAJOR_TYPE, &kind)?;
                about.SetGUID(&MF_MT_SUBTYPE, &raw)?;
                reader.SetCurrentMediaType(stream, None, &about)?;
                let (mut count, mut gap, mut last, mut starts_clean) = (0, 0i64, 0i64, false);
                loop {
                    let (mut flags, mut time, mut sample) = (0, 0, None);
                    reader.ReadSample(stream, 0, None, Some(&mut flags), Some(&mut time), Some(&mut sample))?;
                    if let Some(sample) = sample {
                        if count == 0 {
                            starts_clean = time < SECOND / 10;
                        }
                        count += 1;
                        gap = gap.max(time - last);
                        last = time + if index == 1 { sample.GetSampleDuration().unwrap_or(0) } else { 0 };
                    }
                    if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                        break;
                    }
                }
                read[index] = (count, gap as f64 / SECOND as f64, last as f64 / SECOND as f64, starts_clean);
            }
            Ok(read)
        }
    }
}
