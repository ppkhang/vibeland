use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::{HWND, LPARAM, POINTL, PROPERTYKEY, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::{MOVE_FILE_FLAGS, MoveFileExW};
use windows::Win32::System::Com::*;
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, SW_SHOWNORMAL, WM_APP};
use windows::core::{GUID, HSTRING, PCWSTR, Ref, Result, implement};

use crate::catcher::is_catch;

pub const SHELF_DRAG: u32 = WM_APP + 7;
pub const SHELF_CHANGED: u32 = WM_APP + 8;
pub const LEFT: usize = 0;
pub const ENTERED: usize = 1;
pub const DROPPED: usize = 2;
// A file from the shelf is on its way out.
pub const TAKEN_OUT: usize = 3;
const MOST_CAUGHT: usize = 3;
const STALE_AFTER: u64 = 3 * 24 * 60 * 60;
const DUSTY_AFTER: u64 = 24 * 60 * 60;
const FRESH_TIME: u64 = 10;
const DOWNLOAD_STAYS: u64 = 24 * 60 * 60;
const DOWNLOADED: &str = "downloaded";

pub static NEW_FILES: Mutex<Vec<String>> = Mutex::new(Vec::new());

thread_local! {
    static TAKING: Cell<bool> = const { Cell::new(false) };
    // The file being dragged from the shelf, until it is dropped on the island itself.
    static LIFTED: RefCell<Option<String>> = const { RefCell::new(None) };
}

pub struct Icon {
    pub pixels: Vec<u32>,
    pub width: i32,
    pub height: i32,
    pub length: Option<f64>,
}

pub struct Shelf {
    list: PathBuf,
    pub files: Vec<String>,
    held_since: HashMap<String, u64>,
    dusted: HashMap<String, u64>,
    // Came by themselves and leave by themselves.
    downloads: HashSet<String>,
}

impl Shelf {
    pub fn open(list: PathBuf) -> Self {
        let mut shelf = Self { list, files: Vec::new(), held_since: HashMap::new(), dusted: HashMap::new(), downloads: HashSet::new() };
        for line in fs::read_to_string(&shelf.list).unwrap_or_default().lines() {
            let mut parts = line.split('\t');
            let (file, since) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
            if parts.next() == Some(DOWNLOADED) {
                shelf.downloads.insert(file.into());
            }
            shelf.held_since.insert(file.into(), since.parse().unwrap_or_else(|_| now()));
            shelf.files.push(file.into());
        }
        shelf
    }

    pub fn add(&mut self, files: Vec<String>) {
        for file in files {
            self.downloads.remove(&file);
            if !self.files.contains(&file) {
                self.held_since.insert(file.clone(), now());
                self.files.push(file);
            }
        }
        self.save();
    }

    pub fn download(&mut self, file: String) {
        if !self.files.contains(&file) {
            self.add(vec![file.clone()]);
            self.downloads.insert(file);
            self.save();
        }
    }

    pub fn remove(&mut self, file: &str) {
        self.downloads.remove(file);
        self.files.retain(|kept| kept != file);
        self.save();
    }

    pub fn rename(&mut self, file: &str, stem: &str) -> Result<String> {
        let renamed = Path::new(file).with_file_name(format!("{stem}.zip"));
        let renamed = path_text(&renamed).unwrap_or_default();
        // Unlike fs::rename, this never replaces a file that already has the name.
        unsafe { MoveFileExW(&HSTRING::from(file), &HSTRING::from(&renamed), MOVE_FILE_FLAGS(0)) }?;
        for kept in self.files.iter_mut().filter(|kept| *kept == file) {
            kept.clone_from(&renamed);
        }
        for times in [&mut self.held_since, &mut self.dusted] {
            if let Some(time) = times.remove(file) {
                times.insert(renamed.clone(), time);
            }
        }
        self.downloads.remove(file);
        self.save();
        Ok(renamed)
    }

    // Keeps only her newest catches, so screenshots never crowd out files that were put here by hand.
    pub fn catch(&mut self, file: String) {
        self.add(vec![file]);
        let caught: Vec<_> = self.files.iter().filter(|file| is_catch(file)).cloned().collect();
        caught.iter().rev().skip(MOST_CAUGHT).for_each(|old| self.remove(old));
    }

    fn age(&self, file: &str) -> u64 {
        self.held_since.get(file).map_or(0, |since| now().saturating_sub(*since))
    }

    pub fn is_fresh(&self, file: &str) -> bool {
        self.age(file) < FRESH_TIME
    }

    pub fn is_dusty(&self, file: &str) -> bool {
        let is_clean = self.dusted.get(file).is_some_and(|at| now().saturating_sub(*at) < DUSTY_AFTER);
        self.age(file) > DUSTY_AFTER && !is_clean
    }

    pub fn dust(&mut self, file: String) {
        self.dusted.insert(file, now());
    }

    pub fn has_stale(&self) -> bool {
        let oldest = self.files.iter().filter_map(|file| self.held_since.get(file)).min();
        oldest.is_some_and(|since| now().saturating_sub(*since) > STALE_AFTER)
    }

    pub fn forget_missing(&mut self) {
        let before = self.files.len();
        let is_old = |file: &String| self.downloads.contains(file) && self.age(file) > DOWNLOAD_STAYS;
        let left: Vec<_> = self.files.iter().filter(|file| !is_old(file) && !is_gone(Path::new(file))).cloned().collect();
        self.files = left;
        self.downloads.retain(|file| self.files.contains(file));
        if self.files.len() != before {
            self.save();
        }
    }

    fn save(&self) {
        let line = |file: &String| {
            let since = self.held_since.get(file).copied().unwrap_or_else(now);
            if self.downloads.contains(file) { format!("{file}\t{since}\t{DOWNLOADED}") } else { format!("{file}\t{since}") }
        };
        let _ = fs::write(&self.list, self.files.iter().map(line).collect::<Vec<_>>().join("\n"));
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs())
}

fn is_gone(file: &Path) -> bool {
    let drive_is_there = file.ancestors().last().is_some_and(Path::exists);
    drive_is_there && !file.exists()
}

pub fn path_text(file: &Path) -> Option<String> {
    file.to_str().map(String::from)
}

pub fn name(file: &str) -> &str {
    Path::new(file).file_name().and_then(|name| name.to_str()).unwrap_or(file)
}

pub fn is_zip(file: &str) -> bool {
    Path::new(file).extension().is_some_and(|ending| ending.eq_ignore_ascii_case("zip"))
}

// What was typed, as a name Windows accepts, without the ".zip".
pub fn clean_name(typed: &str) -> String {
    let typed: String = typed.chars().filter(|letter| !letter.is_control() && !"\\/:*?\"<>|\u{FFFD}".contains(*letter)).collect();
    let typed = typed.trim();
    let stem = if typed.to_ascii_lowercase().ends_with(".zip") { &typed[..typed.len() - 4] } else { typed };
    stem.trim_end_matches(['.', ' ']).into()
}

pub fn icon(file: &str, size: i32) -> Option<Icon> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(file), None).ok()?;
        let bitmap = item.GetImage(SIZE { cx: size, cy: size }, SIIGBF_RESIZETOFIT).ok()?;
        let mut shape = BITMAP::default();
        GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some((&raw mut shape).cast()));
        let (width, height) = (shape.bmWidth, shape.bmHeight);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u32; (width * height) as usize];
        let screen = GetDC(None);
        let rows = GetDIBits(
            screen,
            bitmap,
            0,
            height as u32,
            Some(pixels.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, screen);
        let _ = DeleteObject(bitmap.into());
        if pixels.iter().all(|pixel| pixel >> 24 == 0) {
            pixels.iter_mut().for_each(|pixel| *pixel |= 0xFF000000);
        }
        (rows > 0).then(|| Icon { pixels, width, height, length: video_length(file) })
    }
}

// In seconds, for a video.
fn video_length(file: &str) -> Option<f64> {
    if !file.to_ascii_lowercase().ends_with(".mp4") {
        return None;
    }
    let duration = PROPERTYKEY { fmtid: GUID::from_u128(0x64440490_4c8b_11d1_8b70_080036b11a03), pid: 3 };
    let item: IShellItem2 = unsafe { SHCreateItemFromParsingName(&HSTRING::from(file), None) }.ok()?;
    unsafe { item.GetUInt64(&duration) }.ok().map(|ticks| ticks as f64 / 1e7)
}

// Says if it went somewhere else. Only a file from the shelf can also be dropped on the island.
pub fn drag_out(window: HWND, file: &str, from_shelf: bool) -> bool {
    TAKING.set(!from_shelf);
    LIFTED.set(from_shelf.then(|| file.into()));
    let dropped = unsafe {
        SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(file), None)
            .and_then(|item| item.BindToHandler::<_, IDataObject>(None, &BHID_DataObject))
            .and_then(|data| {
                SHDoDragDrop(Some(window), &data, None, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK)
            })
    };
    TAKING.set(false);
    let is_back = LIFTED.take().is_none() && from_shelf;
    !is_back && dropped.is_ok_and(|effect| effect != DROPEFFECT_NONE)
}

// Opens it the way a double click in Explorer does, away from the island in case Windows asks something first.
pub fn open_file(file: String) {
    thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let file = HSTRING::from(file);
        let mut about = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            // Without this the thread can end before a store app such as Photos has the file.
            fMask: SEE_MASK_NOASYNC,
            lpFile: PCWSTR(file.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        let _ = ShellExecuteExW(&mut about);
    });
}

// Only ever to the Recycle Bin. For something too big for it, Windows asks first.
pub fn recycle(file: &str) -> bool {
    let from: Vec<u16> = file.encode_utf16().chain([0, 0]).collect();
    let mut order = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING | FOF_SILENT | FOF_NOERRORUI).0 as u16,
        ..Default::default()
    };
    unsafe { SHFileOperationW(&mut order) == 0 && !order.fAnyOperationsAborted.as_bool() }
}

fn text_data(text: &str) -> Result<IDataObject> {
    let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        let data: IDataObject = SHCreateDataObject(None, None, None)?;
        let memory = GlobalAlloc(GMEM_MOVEABLE, size_of_val(&text[..]))?;
        std::ptr::copy_nonoverlapping(text.as_ptr(), GlobalLock(memory).cast(), text.len());
        let _ = GlobalUnlock(memory);
        let medium = STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: memory }, ..Default::default() };
        data.SetData(&TEXT, &medium, true)?;
        Ok(data)
    }
}

pub fn copy_file(file: &str) -> bool {
    let copied = unsafe {
        SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(file), None)
            .and_then(|item| item.BindToHandler::<_, IDataObject>(None, &BHID_DataObject))
            .and_then(|data| OleSetClipboard(&data))
            // So it can still be pasted when the island is gone.
            .and_then(|()| OleFlushClipboard())
    };
    copied.is_ok()
}

// Says if something took the text.
pub fn drag_text(window: HWND, text: &str) -> bool {
    TAKING.set(true);
    let dropped = text_data(text).and_then(|data| unsafe { SHDoDragDrop(Some(window), &data, None, DROPEFFECT_COPY) });
    TAKING.set(false);
    dropped.is_ok_and(|effect| effect != DROPEFFECT_NONE)
}

pub fn accept_files(window: HWND) -> Result<()> {
    let target: IDropTarget = DropTarget { window, wanted: Cell::new(false) }.into();
    unsafe { RegisterDragDrop(window, &target) }
}

const FILES: FORMATETC = FORMATETC {
    cfFormat: CF_HDROP.0,
    ptd: std::ptr::null_mut(),
    dwAspect: DVASPECT_CONTENT.0,
    lindex: -1,
    tymed: TYMED_HGLOBAL.0 as u32,
};

const TEXT: FORMATETC = FORMATETC { cfFormat: CF_UNICODETEXT.0, ..FILES };

#[implement(IDropTarget)]
struct DropTarget {
    window: HWND,
    wanted: Cell<bool>,
}

impl DropTarget {
    fn tell(&self, what: usize, point: &POINTL) {
        let spot = LPARAM((point.y as isize) << 32 | point.x as u32 as isize);
        let _ = unsafe { PostMessageW(Some(self.window), SHELF_DRAG, WPARAM(what), spot) };
    }

    // The shelf never owns the file, so a drop must not report a move: the source would delete it.
    fn answer(&self, effect: *mut DROPEFFECT) {
        let allowed = unsafe { *effect };
        let answers = [DROPEFFECT_COPY, DROPEFFECT_LINK];
        let answer = answers.into_iter().find(|answer| self.wanted.get() && allowed.contains(*answer));
        unsafe { *effect = answer.unwrap_or(DROPEFFECT_NONE) };
    }
}

impl IDropTarget_Impl for DropTarget_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, point: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let has_files = data.as_ref().is_some_and(|data| unsafe { data.QueryGetData(&FILES) }.0 == 0);
        self.wanted.set(has_files && !TAKING.get());
        self.answer(effect);
        if self.wanted.get() {
            self.tell(ENTERED, point);
        }
        Ok(())
    }

    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.answer(effect);
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        if self.wanted.take() {
            self.tell(if LIFTED.with_borrow(Option::is_some) { TAKEN_OUT } else { LEFT }, &POINTL::default());
        }
        Ok(())
    }

    fn Drop(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, point: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.answer(effect);
        let refused = unsafe { *effect } == DROPEFFECT_NONE;
        if self.wanted.take() {
            if let Some(data) = data.as_ref().filter(|_| !refused) {
                let files = LIFTED.take().map_or_else(|| dropped_files(data), |file| Ok(vec![file]))?;
                NEW_FILES.lock().unwrap().extend(files);
            }
            self.tell(DROPPED, point);
        }
        Ok(())
    }
}

fn dropped_files(data: &IDataObject) -> Result<Vec<String>> {
    unsafe {
        let mut medium = data.GetData(&FILES)?;
        let drop = HDROP(medium.u.hGlobal.0);
        let files = (0..DragQueryFileW(drop, u32::MAX, None))
            .map(|index| {
                let mut file = vec![0; DragQueryFileW(drop, index, None) as usize + 1];
                let length = DragQueryFileW(drop, index, Some(&mut file));
                String::from_utf16_lossy(&file[..length as usize])
            })
            .collect();
        ReleaseStgMedium(&mut medium);
        Ok(files)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    #[test]
    fn files_stay_until_they_are_taken_or_gone() {
        let folder = std::env::temp_dir().join(format!("island-shelf-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let file = |name: &str| folder.join(name).to_str().unwrap().to_string();
        for name in ["một.txt", "two.txt"] {
            fs::write(file(name), "x").unwrap();
        }
        let mut shelf = Shelf::open(folder.join("list"));
        shelf.add(vec![file("một.txt"), file("two.txt"), file("một.txt"), r"\\?\Volume{none}\kept.txt".into()]);
        assert_eq!(shelf.files.len(), 3);
        shelf.remove(&file("two.txt"));
        assert!(Path::new(&file("two.txt")).exists());
        fs::remove_file(file("một.txt")).unwrap();
        shelf.forget_missing();
        assert_eq!(Shelf::open(folder.join("list")).files, [r"\\?\Volume{none}\kept.txt"]);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_zip_gets_a_new_name_but_never_replaces_a_file() {
        let folder = std::env::temp_dir().join(format!("island-names-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let file = |name: &str| folder.join(name).to_str().unwrap().to_string();
        fs::write(file("2 files.zip"), "mine").unwrap();
        fs::write(file("taken.zip"), "other").unwrap();
        let mut shelf = Shelf::open(folder.join("list"));
        shelf.add(vec![file("2 files.zip")]);
        assert!(shelf.rename(&file("2 files.zip"), "taken").is_err());
        assert_eq!((shelf.files.clone(), fs::read_to_string(file("taken.zip")).unwrap()), (vec![file("2 files.zip")], "other".into()));
        assert_eq!(shelf.rename(&file("2 files.zip"), "ảnh v1.2").unwrap(), file("ảnh v1.2.zip"));
        assert_eq!(shelf.rename(&file("ảnh v1.2.zip"), "Ảnh v1.2").unwrap(), file("Ảnh v1.2.zip"));
        assert_eq!(Shelf::open(folder.join("list")).files, [file("Ảnh v1.2.zip")]);
        assert_eq!(fs::read_to_string(file("Ảnh v1.2.zip")).unwrap(), "mine");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn typed_names_are_made_safe() {
        assert_eq!(clean_name(" trip: day 1/2?.ZIP "), "trip day 12");
        assert_eq!(["..\\..", " . ", ".zip"].map(clean_name), [""; 3]);
    }

    #[test]
    fn old_files_are_noticed_and_old_lists_still_open() {
        let list = std::env::temp_dir().join(format!("island-ages-{}", std::process::id()));
        fs::write(&list, "C:\\a.txt\nC:\\b.txt").unwrap();
        let shelf = Shelf::open(list.clone());
        assert_eq!((shelf.files.len(), shelf.has_stale()), (2, false));
        fs::write(&list, format!("C:\\a.txt\t{}", now() - STALE_AFTER - 60)).unwrap();
        let shelf = Shelf::open(list.clone());
        assert_eq!((shelf.files.as_slice(), shelf.has_stale()), ([r"C:\a.txt".to_string()].as_slice(), true));
        fs::remove_file(list).unwrap();
    }

    #[test]
    fn downloads_leave_after_a_day_unless_they_were_put_here() {
        let list = std::env::temp_dir().join(format!("island-days-{}", std::process::id()));
        let file = |name: &str| format!(r"\\?\Volume{{none}}\{name}");
        let old = now() - DOWNLOAD_STAYS - 60;
        let line = |name: &str, more: &str| format!("{}\t{old}{more}", file(name));
        fs::write(&list, [line("mine", ""), line("old", "\tdownloaded"), line("kept", "\tdownloaded")].join("\n")).unwrap();
        let mut shelf = Shelf::open(list.clone());
        shelf.add(vec![file("kept")]);
        shelf.download(file("mine"));
        shelf.download(file("new"));
        shelf.forget_missing();
        let mut shelf = Shelf::open(list.clone());
        assert_eq!(shelf.files, ["mine", "kept", "new"].map(file));
        shelf.held_since.values_mut().for_each(|since| *since = old);
        shelf.forget_missing();
        assert_eq!(Shelf::open(list.clone()).files, ["mine", "kept"].map(file));
        fs::remove_file(list).unwrap();
    }

    #[test]
    #[ignore = "leaves a file in the Recycle Bin"]
    fn a_file_goes_to_the_recycle_bin() {
        let file = std::env::temp_dir().join("island throws this away é.txt");
        fs::write(&file, "x").unwrap();
        let open = fs::OpenOptions::new().read(true).share_mode(1).open(&file).unwrap();
        assert!(!recycle(file.to_str().unwrap()) && file.exists());
        drop(open);
        assert!(recycle(file.to_str().unwrap()) && !file.exists());
        assert!(!recycle(file.to_str().unwrap()));
    }

    #[test]
    #[ignore = "shows a console window for a moment"]
    fn opens_a_file_with_its_app() {
        let file = std::env::temp_dir().join("island opens this.cmd");
        let proof = file.with_extension("txt");
        fs::write(&file, "@echo opened> \"%~dpn0.txt\"").unwrap();
        open_file(file.to_str().unwrap().into());
        let is_opened = (0..50).any(|_| {
            thread::sleep(std::time::Duration::from_millis(100));
            proof.exists()
        });
        let _ = (fs::remove_file(file), fs::remove_file(proof));
        assert!(is_opened);
    }

    #[test]
    fn a_dragged_note_carries_its_text() {
        unsafe { OleInitialize(None).unwrap() };
        let data = text_data("chào bạn\nline two").unwrap();
        assert!(unsafe { data.QueryGetData(&FILES) }.0 != 0);
        let mut medium = unsafe { data.GetData(&TEXT) }.unwrap();
        let text = unsafe { PCWSTR(GlobalLock(medium.u.hGlobal).cast()).to_string() }.unwrap();
        unsafe { ReleaseStgMedium(&mut medium) };
        assert_eq!(text, "chào bạn\nline two");
    }

    // With no button held Windows drops at once, so the window has to be under the pointer.
    #[test]
    #[ignore = "puts a window under the pointer for a moment"]
    fn a_file_from_the_shelf_can_be_dropped_on_the_island() {
        use windows::Win32::Foundation::POINT;
        use windows::Win32::UI::WindowsAndMessaging::*;
        use windows::core::w;
        unsafe { OleInitialize(None).unwrap() };
        let file = std::env::temp_dir().join("island drag test.txt");
        fs::write(&file, "x").unwrap();
        let text = file.to_str().unwrap();
        let mut point = POINT::default();
        unsafe { GetCursorPos(&mut point).unwrap() };
        let style = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        let window = unsafe { CreateWindowExW(style, w!("STATIC"), None, WS_POPUP | WINDOW_STYLE(0x100), point.x - 200, point.y - 200, 400, 400, None, None, None, None) }.unwrap();
        unsafe { SetLayeredWindowAttributes(window, Default::default(), 1, LWA_ALPHA).unwrap() };
        let _ = unsafe { ShowWindow(window, SW_SHOWNOACTIVATE) };
        accept_files(window).unwrap();
        let is_under = || {
            let mut point = POINT::default();
            unsafe { GetCursorPos(&mut point).unwrap() };
            unsafe { WindowFromPoint(point) == window }
        };
        assert!(is_under(), "something else is under the pointer");
        assert!(!drag_out(window, text, true));
        assert_eq!(std::mem::take(&mut *NEW_FILES.lock().unwrap()), [text]);
        let mut message = MSG::default();
        let mut told = Vec::new();
        while unsafe { PeekMessageW(&mut message, Some(window), SHELF_DRAG, SHELF_DRAG, PM_REMOVE) }.as_bool() {
            told.push(message.wParam.0);
        }
        assert_eq!(told.last(), Some(&DROPPED));
        assert!(is_under(), "something else is under the pointer");
        assert!(!drag_out(window, text, false));
        assert!(NEW_FILES.lock().unwrap().is_empty());
        let _ = unsafe { DestroyWindow(window) };
        assert!(file.exists());
        fs::remove_file(file).unwrap();
    }

    #[test]
    fn reads_the_files_and_picture_of_a_drag() {
        unsafe { OleInitialize(None).unwrap() };
        let file = std::env::current_dir().unwrap().join("Cargo.toml").to_str().unwrap().to_string();
        let item: IShellItem = unsafe { SHCreateItemFromParsingName(&HSTRING::from(&file), None) }.unwrap();
        let data: IDataObject = unsafe { item.BindToHandler(None, &BHID_DataObject) }.unwrap();
        assert_eq!(unsafe { data.QueryGetData(&FILES) }.0, 0);
        assert_eq!(dropped_files(&data).unwrap(), [file.clone()]);
        let target: IDropTarget = DropTarget { window: HWND::default(), wanted: Cell::new(false) }.into();
        let drop_with = |allowed: DROPEFFECT| unsafe {
            let (keys, point, mut effect) = (MODIFIERKEYS_FLAGS(0), POINTL::default(), allowed);
            target.DragEnter(&data, keys, point, &mut effect).unwrap();
            effect = allowed;
            target.Drop(&data, keys, point, &mut effect).unwrap();
            (effect, std::mem::take(&mut *NEW_FILES.lock().unwrap()))
        };
        assert_eq!(drop_with(DROPEFFECT_COPY | DROPEFFECT_MOVE), (DROPEFFECT_COPY, vec![file.clone()]));
        assert_eq!(drop_with(DROPEFFECT_MOVE), (DROPEFFECT_NONE, vec![]));
        // Its own file comes back the way the shelf knows it, and counts as not taken.
        LIFTED.set(Some("as on the shelf".into()));
        assert_eq!(drop_with(DROPEFFECT_COPY), (DROPEFFECT_COPY, vec!["as on the shelf".into()]));
        assert!(LIFTED.take().is_none());
        TAKING.set(true);
        assert_eq!(drop_with(DROPEFFECT_COPY), (DROPEFFECT_NONE, vec![]));
        assert_eq!(name(&file), "Cargo.toml");
        let icon = icon(&file, 40).unwrap();
        assert!(icon.width > 0 && icon.pixels.iter().any(|pixel| pixel >> 24 > 200));
    }
}
