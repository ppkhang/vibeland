use std::ptr::null;

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume,
    MMDeviceEnumerator, eMultimedia, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::{Interface, PWSTR, Result};

use crate::media::is_player;

pub const DISCORD: &str = "discord.exe";

pub struct AppVolume {
    sessions: Vec<ISimpleAudioVolume>,
}

impl AppVolume {
    pub fn find(program: &str) -> Option<Self> {
        Self::of(|path| is_program(path, program))
    }

    pub fn of_player(app: &str) -> Option<Self> {
        Self::of(|path| is_player(path, app))
    }

    fn of(is_it: impl Fn(&str) -> bool) -> Option<Self> {
        let sessions = sessions_of(is_it).ok()?;
        (!sessions.is_empty()).then_some(Self { sessions })
    }

    pub fn level(&self) -> f32 {
        let session = &self.sessions[0];
        unsafe {
            if session.GetMute().is_ok_and(|muted| muted.as_bool()) {
                return 0.0;
            }
            session.GetMasterVolume().unwrap_or(0.0)
        }
    }

    pub fn peak(&self) -> Option<f32> {
        self.sessions
            .iter()
            .filter_map(|session| session.cast::<IAudioMeterInformation>().ok())
            .filter_map(|meter| unsafe { meter.GetPeakValue().ok() })
            .reduce(f32::max)
    }

    pub fn set(&self, level: f32) {
        for session in &self.sessions {
            unsafe {
                let _ = session.SetMasterVolume(level.clamp(0.0, 1.0), null());
                let _ = session.SetMute(false, null());
            }
        }
    }
}

fn sessions_of(is_it: impl Fn(&str) -> bool) -> Result<Vec<ISimpleAudioVolume>> {
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
        let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
        let list = manager.GetSessionEnumerator()?;
        let mut found = Vec::new();
        for index in 0..list.GetCount()? {
            let session: IAudioSessionControl2 = list.GetSession(index)?.cast()?;
            if session.GetProcessId().is_ok_and(|id| is_it(&process_path(id))) {
                found.push(session.cast()?);
            }
        }
        Ok(found)
    }
}

pub fn process_path(id: u32) -> String {
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id) else {
            return String::new();
        };
        let mut path = [0; 1024];
        let mut length = path.len() as u32;
        let read = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut length,
        );
        let _ = CloseHandle(process);
        match read {
            Ok(()) => String::from_utf16_lossy(&path[..length as usize]),
            Err(_) => String::new(),
        }
    }
}

fn is_program(path: &str, program: &str) -> bool {
    path.to_lowercase().strip_suffix(program).is_some_and(|folder| folder.ends_with('\\'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_only_the_wanted_program() {
        assert!(is_program("C:\\Users\\a\\AppData\\Local\\Discord\\app-1.0\\Discord.exe", DISCORD));
        assert!(!is_program("C:\\Discord\\other.exe", DISCORD));
        assert!(!is_program("C:\\Apps\\NotDiscord.exe", DISCORD));
        assert!(!is_program("", DISCORD));
    }
}
