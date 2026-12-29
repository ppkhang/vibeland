use windows::Win32::Foundation::FILETIME;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Threading::GetSystemTimes;
use windows::core::w;

const GIGABYTE: f32 = 1_073_741_824.0;
const FULL: f32 = 8.0;
const ROOMY: f32 = 10.0;
const BUSY: f32 = 0.9;
const CALM: f32 = 0.7;
const BUSY_CHECKS: u32 = 6;

#[derive(Default)]
pub struct Health {
    times: (u64, u64),
    busy_checks: u32,
    is_busy: bool,
    is_full: bool,
    free: f32,
}

impl Health {
    pub fn check(&mut self) {
        let before = self.times;
        self.times = processor_times().unwrap_or(before);
        let (idle, total) = (self.times.0.saturating_sub(before.0), self.times.1.saturating_sub(before.1));
        let load = if before.1 == 0 || total == 0 { 0.0 } else { 1.0 - idle as f32 / total as f32 };
        self.judge(load, free_space().unwrap_or(f32::MAX));
    }

    fn judge(&mut self, load: f32, free: f32) {
        self.free = free;
        self.is_full = free < if self.is_full { ROOMY } else { FULL };
        self.busy_checks = if load > BUSY { self.busy_checks + 1 } else { 0 };
        self.is_busy = self.busy_checks >= BUSY_CHECKS || self.is_busy && load > CALM;
    }

    pub fn trouble(&self) -> Option<String> {
        if self.is_full {
            Some(format!("Your C: drive only has {:.1} GB left", self.free))
        } else {
            self.is_busy.then(|| "Your PC has been working flat out".into())
        }
    }
}

fn processor_times() -> Option<(u64, u64)> {
    let [mut idle, mut kernel, mut user] = [FILETIME::default(); 3];
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
    let ticks = |time: FILETIME| (time.dwHighDateTime as u64) << 32 | time.dwLowDateTime as u64;
    // Windows counts idle time as kernel time too.
    Some((ticks(idle), ticks(kernel) + ticks(user)))
}

fn free_space() -> Option<f32> {
    let mut free = 0;
    unsafe { GetDiskFreeSpaceExW(w!("C:\\"), Some(&mut free), None, None) }.ok()?;
    Some(free as f32 / GIGABYTE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_lasting_trouble_counts_and_it_does_not_flicker() {
        let mut health = Health::default();
        (0..5).for_each(|_| health.judge(1.0, 50.0));
        assert_eq!(health.trouble(), None);
        health.judge(1.0, 50.0);
        assert!(health.trouble().unwrap().contains("flat out"));
        health.judge(0.8, 50.0);
        assert!(health.trouble().is_some());
        health.judge(0.3, 50.0);
        assert_eq!(health.trouble(), None);
        health.judge(0.1, 7.9);
        assert!(health.trouble().unwrap().contains("7.9 GB"));
        health.judge(0.1, 9.0);
        assert!(health.trouble().is_some());
        health.judge(0.1, 10.5);
        assert_eq!(health.trouble(), None);
    }

    #[test]
    fn reads_this_computer() {
        assert!(processor_times().unwrap().1 > 0 && free_space().unwrap() > 0.0);
    }
}
