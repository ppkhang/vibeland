use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use windows::Foundation::{PropertyValue, TimeSpan};
use windows::Media::MediaProperties::{MediaEncodingProfile, VideoEncodingQuality};
use windows::Media::Transcoding::MediaTranscoder;
use windows::Storage::StorageFile;
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Media::MediaFoundation::CODECAPI_AVEncH264CABACEnable;
use windows::core::{HSTRING, Result};
use windows_future::AsyncActionProgressHandler;

use crate::packer::{free_name, made_folder};

// What anyone may send on Discord without Nitro, since August 2026.
pub const DISCORD_LIMIT: u64 = 20_000_000;
// Encoders miss by a little.
const AIM: f64 = 0.94;
const VIDEOS: [&str; 7] = ["mp4", "mov", "m4v", "mkv", "avi", "wmv", "webm"];
// The least bits a second that still look decent, how tall that is, and how many pictures a second.
const STEPS: [(f64, u32, u32); 5] = [(6e6, 1080, 60), (2.5e6, 720, 60), (1.2e6, 720, 30), (0.7e6, 480, 30), (0.4e6, 360, 30)];
// Too long for any of them, so it only gets smaller.
const DECENT: (f64, u32, u32) = (2.5e6, 720, 30);
const MOST_BITS: f64 = 12e6;
const TRIES: usize = 4;
// One at a time, each one keeps the whole processor busy.
static TURN: Mutex<()> = Mutex::new(());

// Which part to keep, all of it when there is none, and if it keeps its sound.
#[derive(Clone, Copy)]
pub struct Cut {
    pub part: Option<(f64, f64)>,
    pub sound: bool,
}

#[derive(Debug, PartialEq)]
struct Plan {
    bits: u32,
    sound_bits: u32,
    short_side: u32,
    rate: u32,
}

pub fn is_video(file: &str) -> bool {
    let ending = Path::new(file).extension().and_then(|ending| ending.to_str()).unwrap_or_default();
    VIDEOS.iter().any(|video| ending.eq_ignore_ascii_case(video))
}

fn plan(seconds: f64, most_bytes: f64) -> Plan {
    let total = most_bytes * AIM * 8.0 / seconds.max(0.1);
    let sound = if total > 1.5e6 { 128_000.0 } else { 96_000.0 };
    let bits = (total - sound).min(MOST_BITS);
    let (bits, (_, short_side, rate)) = step_for(bits).map_or((DECENT.0, DECENT), |step| (bits, *step));
    Plan { bits: bits as u32, sound_bits: sound as u32, short_side, rate }
}

fn step_for(bits: f64) -> Option<&'static (f64, u32, u32)> {
    STEPS.iter().find(|(least, ..)| bits >= *least)
}

fn fitted(width: u32, height: u32, short_side: u32) -> (u32, u32) {
    let scale = (short_side as f64 / width.min(height).max(1) as f64).min(1.0);
    let even = |side: u32| ((side as f64 * scale / 2.0).round() as u32 * 2).max(2);
    (even(width), even(height))
}

// A copy of a video, or a part of it, under that many bytes. When it is too long for that, just a smaller one.
pub fn shrink_video(file: &str, name: &str, cut: Cut, most_bytes: u64, tell: impl Fn(u32) + Clone + Send + 'static) -> Option<PathBuf> {
    let _turn = TURN.lock().unwrap();
    let target = free_name(&made_folder()?, name, "mp4");
    let part = target.with_extension("part");
    // Busy pictures come out bigger than asked, so the next try asks for that much less.
    let mut squeeze = 1.0;
    let made = (0..TRIES).find_map(|_| {
        let is_meant_to_fit = transcode(file, &part, cut, most_bytes as f64, squeeze, tell.clone()).ok()?;
        let after = fs::metadata(&part).ok()?.len();
        squeeze *= (most_bytes as f64 / after as f64).min(1.0) * 0.95;
        (after <= most_bytes || !is_meant_to_fit).then_some(())
    });
    if made.and_then(|()| fs::rename(&part, &target).ok()).is_none() {
        let _ = fs::remove_file(&part);
        return None;
    }
    Some(target)
}

fn transcode(file: &str, part: &Path, cut: Cut, most_bytes: f64, squeeze: f64, tell: impl Fn(u32) + Send + 'static) -> Result<bool> {
    let source = StorageFile::GetFileFromPathAsync(&HSTRING::from(file))?.join()?;
    let about = source.Properties()?.GetVideoPropertiesAsync()?.join()?;
    let length = about.Duration()?.Duration as f64 / 1e7;
    let (from, to) = cut.part.map_or((0.0, length), |(from, to)| (from.max(0.0), to.min(length)));
    let seconds = to - from;
    let old = MediaEncodingProfile::CreateFromFileAsync(&source)?.join()?;
    let (width, height) = (old.Video()?.Width()?, old.Video()?.Height()?);
    if seconds <= 0.0 || width == 0 || height == 0 {
        return Err(E_FAIL.into());
    }
    let plan = plan(seconds, most_bytes);
    let bits = (plan.bits as f64 * squeeze) as u32;
    let short_side = step_for(bits as f64).map_or(plan.short_side, |step| step.1).min(width.min(height));
    // Past some point only a smaller picture helps.
    let short_side = if squeeze < 0.7 { (short_side as f64 * squeeze.sqrt()) as u32 } else { short_side };
    // Already the right way for phone videos stored sideways, they get turned on the way.
    let (width, height) = fitted(width, height, short_side);

    let profile = MediaEncodingProfile::CreateMp4(VideoEncodingQuality::HD720p)?;
    let video = profile.Video()?;
    video.SetWidth(width)?;
    video.SetHeight(height)?;
    video.SetBitrate(bits)?;
    // Off by default, and then busy pictures come out just as big however few bits are asked for.
    video.Properties()?.Insert(CODECAPI_AVEncH264CABACEnable, &PropertyValue::CreateUInt32(1)?)?;
    let speed = old.Video()?.FrameRate()?;
    let (top, bottom) = (speed.Numerator()?, speed.Denominator()?.max(1));
    let is_slower = top > 0 && top / bottom < plan.rate;
    video.FrameRate()?.SetNumerator(if is_slower { top } else { plan.rate })?;
    video.FrameRate()?.SetDenominator(if is_slower { bottom } else { 1 })?;
    match old.Audio() {
        Ok(_) if cut.sound => profile.Audio()?.SetBitrate(plan.sound_bits)?,
        _ => profile.SetAudio(None)?,
    }

    fs::write(part, []).map_err(windows::core::Error::from)?;
    let target = StorageFile::GetFileFromPathAsync(&HSTRING::from(part))?.join()?;
    let transcoder = MediaTranscoder::new()?;
    // The built-in chip takes pictures and never gives them back.
    transcoder.SetHardwareAccelerationEnabled(false)?;
    let time = |seconds: f64| TimeSpan { Duration: (seconds * 1e7) as i64 };
    transcoder.SetTrimStartTime(time(from))?;
    // Zero means up to the end.
    transcoder.SetTrimStopTime(time(if to < length { to } else { 0.0 }))?;
    let ready = transcoder.PrepareFileTranscodeAsync(&source, &target, &profile)?.join()?;
    if !ready.CanTranscode()? {
        return Err(E_FAIL.into());
    }
    let work = ready.TranscodeAsync()?;
    work.SetProgress(&AsyncActionProgressHandler::new(move |_, percent| {
        tell(*percent as u32);
        Ok(())
    }))?;
    work.join()?;
    Ok(plan.bits as f64 * seconds / 8.0 <= most_bytes)
}

// The smallest this much video can get and still look like something.
pub fn least_bytes(seconds: f64) -> f64 {
    (STEPS[STEPS.len() - 1].0 + 96_000.0) * seconds / 8.0 / AIM * 1.01
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

    #[test]
    fn longer_videos_get_smaller_pictures_until_they_no_longer_fit() {
        let picked = [10.0, 30.0, 50.0, 100.0, 170.0, 300.0, 900.0].map(|seconds| {
            let plan = plan(seconds, DISCORD_LIMIT as f64);
            let bytes = (plan.bits + plan.sound_bits) as f64 * seconds / 8.0;
            (plan.short_side, plan.rate, bytes < DISCORD_LIMIT as f64)
        });
        let wanted = [(1080, 60, true), (720, 60, true), (720, 60, true), (720, 30, true), (480, 30, true), (360, 30, true), (720, 30, false)];
        assert_eq!(picked, wanted);
        assert_eq!([fitted(1920, 1080, 720), fitted(1080, 1920, 720), fitted(640, 361, 720)], [(1280, 720), (720, 1280), (640, 362)]);
        assert!(is_video("a.MP4") && !is_video("a.png") && !is_video("mp4"));
    }

    // Patches that change every time, a lot to store but not impossible.
    pub fn film(file: &Path, (width, height): (u32, u32), seconds: i64, turned: u32, has_sound: bool) -> Result<()> {
        unsafe {
            let pair = |high: u32, low: u32| (high as u64) << 32 | low as u64;
            let picture = |kind: &windows::core::GUID| -> Result<IMFMediaType> {
                let about = MFCreateMediaType()?;
                about.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                about.SetGUID(&MF_MT_SUBTYPE, kind)?;
                about.SetUINT64(&MF_MT_FRAME_SIZE, pair(width, height))?;
                about.SetUINT64(&MF_MT_FRAME_RATE, pair(30, 1))?;
                about.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
                about.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                Ok(about)
            };
            let sound = |kind: &windows::core::GUID| -> Result<IMFMediaType> {
                let about = MFCreateMediaType()?;
                about.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                about.SetGUID(&MF_MT_SUBTYPE, kind)?;
                about.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                about.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48_000)?;
                about.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
                Ok(about)
            };
            let writer = MFCreateSinkWriterFromURL(&HSTRING::from(file), None, None)?;
            let small = picture(&MFVideoFormat_H264)?;
            small.SetUINT32(&MF_MT_AVG_BITRATE, 16_000_000)?;
            small.SetUINT32(&MF_MT_VIDEO_ROTATION, turned)?;
            let pictures = writer.AddStream(&small)?;
            let sounds = if has_sound {
                let small = sound(&MFAudioFormat_AAC)?;
                small.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 24_000)?;
                Some(writer.AddStream(&small)?)
            } else {
                None
            };
            writer.SetInputMediaType(pictures, &picture(&MFVideoFormat_RGB32)?, None)?;
            if let Some(sounds) = sounds {
                writer.SetInputMediaType(sounds, &sound(&MFAudioFormat_PCM)?, None)?;
            }
            writer.BeginWriting()?;
            let mut seed = 7u32;
            let mut send = |stream: u32, bytes: u32, time: i64, length: i64| -> Result<()> {
                let (buffer, sample) = (MFCreateMemoryBuffer(bytes)?, MFCreateSample()?);
                let mut start = std::ptr::null_mut();
                buffer.Lock(&mut start, None, None)?;
                for dots in std::slice::from_raw_parts_mut(start as *mut u32, bytes as usize / 4).chunks_mut(16) {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    dots.fill(seed >> 8);
                }
                buffer.Unlock()?;
                buffer.SetCurrentLength(bytes)?;
                sample.AddBuffer(&buffer)?;
                sample.SetSampleTime(time)?;
                sample.SetSampleDuration(length)?;
                writer.WriteSample(stream, &sample)
            };
            for turn in 0..seconds * 30 {
                send(pictures, width * height * 4, turn * 10_000_000 / 30, 10_000_000 / 30)?;
                if let Some(sounds) = sounds {
                    send(sounds, 1600 * 4, turn * 10_000_000 / 30, 10_000_000 / 30)?;
                }
            }
            writer.Finalize()
        }
    }

    #[test]
    fn the_smallest_size_still_fits() {
        for seconds in [0.5, 10.0, 600.0] {
            assert_eq!(plan(seconds, least_bytes(seconds)).short_side, 360);
        }
        assert_eq!(plan(10.0, 16e6).short_side, 1080);
    }

    #[test]
    fn a_busy_film_uses_the_room_it_gets() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_FULL).unwrap();
        }
        let source = std::env::temp_dir().join(format!("island busy film {}.mp4", std::process::id()));
        film(&source, (1280, 720), 3, 0, false).unwrap();
        let most = 2_000_000;
        let small = shrink_video(source.to_str().unwrap(), "island busy film", Cut { part: None, sound: true }, most, |_| ()).unwrap();
        let after = fs::metadata(&small).unwrap().len();
        fs::remove_file(small).unwrap();
        fs::remove_file(source).unwrap();
        assert!(after <= most && after > most * 3 / 4, "{after}");
    }

    #[test]
    fn a_video_fits_afterwards_and_stands_the_right_way_up() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_FULL).unwrap();
        }
        let source = std::env::temp_dir().join(format!("island film é {}.mp4", std::process::id()));
        let path = source.to_str().unwrap();
        for (turned, has_sound, kept) in [(0, true, None), (90, true, Some((1.0, 2.5))), (0, false, Some((0.0, 2.0)))] {
            film(&source, (640, 360), 4, turned, has_sound).unwrap();
            let before = fs::metadata(&source).unwrap().len();
            let most = before / 4;
            let small = shrink_video(path, "island test film", Cut { part: kept, sound: turned == 0 }, most, |_| ()).unwrap();
            let after = fs::metadata(&small).unwrap().len();
            let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(small.as_path())).unwrap().join().unwrap();
            let about = file.Properties().unwrap().GetVideoPropertiesAsync().unwrap().join().unwrap();
            let profile = MediaEncodingProfile::CreateFromFileAsync(&file).unwrap().join().unwrap();
            let size = (about.Width().unwrap(), about.Height().unwrap(), about.Orientation().unwrap().0);
            let seconds = about.Duration().unwrap().Duration as f64 / 1e7;
            println!("{turned}: {before} to {after}, {size:?}, {seconds:.2} s");
            assert!((seconds - kept.map_or(4.0, |(from, to)| to - from)).abs() < 0.2, "{seconds}");
            fs::remove_file(&small).unwrap();
            assert!(after <= most && fs::metadata(&source).unwrap().len() == before);
            assert_eq!(profile.Audio().is_ok(), has_sound && turned == 0);
            let stands = size.0 < size.1 || size.2 % 180 != 0;
            assert_eq!(stands, turned == 90, "{size:?}");
        }
        fs::write(&source, "not a video").unwrap();
        assert!(shrink_video(path, "island test film", Cut { part: None, sound: true }, 5, |_| ()).is_none());
        fs::remove_file(source).unwrap();
    }
}
