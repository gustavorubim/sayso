//! Microphone capture. Produces 16 kHz mono `f32` samples.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SizedSample};

use crate::rpc;

pub const SAMPLE_RATE: u32 = 16_000;
/// Hard stop so a forgotten toggle cannot fill memory.
const MAX_SECONDS: u64 = 15 * 60;
/// Audio that is written down while it comes in is not buffered, so a long call is fine.
const MAX_LIVE_SECONDS: u64 = 4 * 60 * 60;

/// What to record.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// A microphone by name, or the system default.
    Microphone(Option<String>),
    /// Whatever the computer is playing through its default output (speakers or headphones).
    SystemAudio,
}

/// An open input stream, its sample buffer, and its sample rate.
type Capture = (cpal::Stream, Arc<Mutex<Vec<f32>>>, u32);

pub struct Recorder {
    stop: Arc<AtomicBool>,
    handle: JoinHandle<Result<Recording, String>>,
    /// The chosen microphone, if it was not there and the default one is used instead.
    pub missing: Option<String>,
}

pub struct Recording {
    /// 16 kHz mono. Empty when the audio was handed over while recording.
    pub samples: Vec<f32>,
    /// Why it ended, unless it was stopped from outside.
    pub ended: Option<String>,
}

impl Recorder {
    /// A finished recording, for tests.
    #[cfg(test)]
    pub fn fake(samples: Vec<f32>, ended: Option<String>) -> Self {
        Self {
            stop: Arc::default(),
            handle: std::thread::spawn(|| Ok(Recording { samples, ended })),
            missing: None,
        }
    }

    /// Set once the recording is being stopped.
    pub fn stopping(&self) -> Arc<AtomicBool> {
        self.stop.clone()
    }

    /// Stops capture. The recording can be collected later with `finish`.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    /// Stops capture and returns the recording.
    pub fn finish(self) -> Result<Recording, String> {
        self.stop();
        self.handle.join().map_err(|_| "The audio thread crashed".to_string())?
    }
}

/// What people call this device, and what it is stored as in the settings. `None` for the many
/// ways Linux has of naming the same device once more.
fn name_of(device: &cpal::Device) -> Option<String> {
    let description = device.description().ok()?;
    if cfg!(target_os = "linux") {
        linux_name(description.driver().unwrap_or_default(), description.name())
    } else {
        Some(description.name().to_string())
    }
}

/// ALSA lists each device a dozen times: `hw:`, `front:`, `dsnoop:` and so on. Sayso has always
/// shown the general ones by their short name, and each card once.
fn linux_name(id: &str, description: &str) -> Option<String> {
    if ["default", "pipewire", "pulse", "jack", "oss"].contains(&id) {
        return Some(id.to_string());
    }
    id.starts_with("plughw:").then(|| description.to_string())
}

/// Whether a device is the one stored as `wanted`. Up to version 0.9, Linux cards were stored
/// without the part after the comma: `HDA Intel PCH` for `HDA Intel PCH, ALC257 Analog`.
fn is_called(name: &str, wanted: &str) -> bool {
    name == wanted || (cfg!(target_os = "linux") && name.split(", ").next() == Some(wanted))
}

pub fn input_devices() -> Vec<String> {
    let host = cpal::default_host();
    let mut names: Vec<String> = match host.input_devices() {
        Ok(devices) => devices.filter_map(|d| name_of(&d)).collect(),
        Err(_) => Vec::new(),
    };
    let mut seen = std::collections::HashSet::new();
    names.retain(|name| seen.insert(name.clone()));
    names
}

/// The microphone called `name`, or the default one. Also returns `name` if it is not there.
fn pick_device(name: Option<&str>) -> Result<(cpal::Device, Option<String>), String> {
    let host = cpal::default_host();
    if let Some(name) = name {
        if let Ok(mut devices) = host.input_devices() {
            if let Some(d) = devices.find(|d| name_of(d).is_some_and(|n| is_called(&n, name))) {
                return Ok((d, None));
            }
        }
        eprintln!("input device '{name}' not found, using the default");
    }
    let device = host
        .default_input_device()
        .ok_or("No microphone found. Plug one in or check your sound settings.")?;
    Ok((device, name.map(str::to_string)))
}

/// The device and format for recording what the computer plays.
#[cfg(any(windows, target_os = "macos"))]
fn system_audio() -> Result<(cpal::Device, cpal::SupportedStreamConfig), String> {
    // Opening an *output* device for input gives a copy of what it plays. macOS can do this
    // since version 14.6.
    let device = cpal::default_host()
        .default_output_device()
        .ok_or("No sound output device found.")?;
    #[cfg(target_os = "macos")]
    if !macos_can_record_output(&macos_version()) {
        return Err("Writing down what the Mac plays needs macOS 14.6 or newer.".into());
    }
    // For a headset that is one device for both directions, it would be its microphone.
    if cfg!(target_os = "macos") && device.supports_input() {
        return Err(
            "Your sound output is also a microphone, so Sayso cannot tell the two apart. Choose another output in \
             System Settings, such as the built-in speakers or a headphone socket."
                .into(),
        );
    }
    let config = device
        .default_output_config()
        .map_err(|e| format!("Could not read the sound output format: {e}"))?;
    Ok((device, config))
}

#[cfg(target_os = "macos")]
fn macos_version() -> String {
    std::process::Command::new("/usr/bin/sw_vers")
        .arg("-productVersion")
        .output()
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .unwrap_or_default()
}

#[cfg(any(target_os = "macos", test))]
fn macos_can_record_output(version: &str) -> bool {
    let mut parts = version.trim().split('.').map(|part| part.parse().unwrap_or(0));
    let mut next = || parts.next().unwrap_or(0);
    (next(), next()) >= (14, 6)
}

#[cfg(not(any(windows, target_os = "macos")))]
fn system_audio() -> Result<(cpal::Device, cpal::SupportedStreamConfig), String> {
    // PulseAudio and PipeWire expose each output as an input called "Monitor of …".
    let host = cpal::default_host();
    let is_monitor = |d: &cpal::Device| {
        d.description()
            .is_ok_and(|d| d.name().to_lowercase().contains("monitor"))
    };
    let monitor = host
        .input_devices()
        .ok()
        .and_then(|mut devices| devices.find(is_monitor));
    let device = monitor.ok_or(
        "Capturing computer audio is not available here. On Linux it needs an input device called \"Monitor\".",
    )?;
    let config = device
        .default_input_config()
        .map_err(|e| format!("Could not open the monitor device: {e}"))?;
    Ok((device, config))
}

/// The silence to add to sound that has fallen behind the clock. Windows delivers nothing at all
/// while nothing plays: without this, the last words before a pause would wait for the next
/// sound to be written, and times would be wrong. Also how much to leave out, because the
/// computer was asleep: the microphone has heard nothing then either.
fn missing_silence(elapsed: Duration, received: usize, rate: u32) -> (usize, usize) {
    let expected = (elapsed.as_secs_f64() * rate as f64) as usize;
    let behind = expected.saturating_sub(received);
    // Sound that is only a little late still arrives.
    let late = rate as usize * 3 / 10;
    if behind > rate as usize * 5 {
        (0, behind)
    } else if behind > late {
        (behind - late / 2, 0)
    } else {
        (0, 0)
    }
}

fn build_stream<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    buffer: Arc<Mutex<Vec<f32>>>,
    lost: Arc<AtomicBool>,
) -> Result<cpal::Stream, cpal::Error>
where
    T: SizedSample + Send + 'static,
    f32: FromSample<T>,
{
    let channels = config.channels.max(1) as usize;
    let mut reported = false;
    device.build_input_stream(
        config,
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            let mut buf = buffer.lock().unwrap();
            for frame in data.chunks(channels) {
                let sum: f32 = frame.iter().map(|s| f32::from_sample(*s)).sum();
                buf.push(sum / frame.len() as f32);
            }
        },
        move |err: cpal::Error| {
            use cpal::ErrorKind::{DeviceChanged, DeviceNotAvailable, StreamInvalidated, Xrun};
            // The default device is another one now, and the stream has moved along; or the
            // computer was too busy for a moment.
            if matches!(err.kind(), DeviceChanged | Xrun) {
                return;
            }
            // Once per recording is enough: some drivers repeat an error many times a second.
            if !std::mem::replace(&mut reported, true) {
                eprintln!("audio stream error: {err}");
            }
            if matches!(err.kind(), DeviceNotAvailable | StreamInvalidated) {
                lost.store(true, Ordering::SeqCst);
            }
        },
        None,
    )
}

/// Who else gets the sound while it is recorded: 16 kHz audio, every 50 ms. The channels close
/// when the recording ends.
#[derive(Default)]
pub struct Listeners {
    /// Gets everything, to the last sample. The recording itself then keeps nothing.
    pub live: Option<mpsc::Sender<Vec<f32>>>,
    /// Gets a copy, for showing words early. Nothing depends on it.
    pub preview: Option<mpsc::Sender<Vec<f32>>>,
    /// This is not a dictation, so the indicator must not move with it.
    pub in_background: bool,
}

/// The sound that came in since the last call. With `forget` it is handed over, so that memory
/// stays flat however long this runs; otherwise the recording keeps it, and this is a copy.
fn take_fresh(recording: &mut Vec<f32>, copied: &mut usize, forget: bool) -> Vec<f32> {
    if forget {
        return std::mem::take(recording);
    }
    let fresh = recording[*copied..].to_vec();
    *copied = recording.len();
    fresh
}

/// Starts recording. Returns once the device is actually capturing. If it ends by itself, because it got too long or the
/// device went away, `on_end` is called; it must not wait for the recording.
pub fn start(
    source: Source,
    Listeners {
        live,
        preview,
        in_background,
    }: Listeners,
    on_end: impl FnOnce() + Send + 'static,
) -> Result<Recorder, String> {
    let stop = Arc::new(AtomicBool::new(false));
    let lost = Arc::new(AtomicBool::new(false));
    let (ready_tx, ready_rx) = mpsc::channel::<Result<Option<String>, String>>();

    let stop_flag = stop.clone();
    let handle = std::thread::spawn(move || -> Result<Recording, String> {
        // The stream is created, used and dropped on this thread: it is not `Send` everywhere.
        let mut missing = None;
        let mut setup = || -> Result<Capture, String> {
            let (device, supported) = match &source {
                Source::Microphone(name) => {
                    let (device, not_found) = pick_device(name.as_deref())?;
                    missing = not_found;
                    let supported = device
                        .default_input_config()
                        .map_err(|e| format!("Could not open the microphone: {e}"))?;
                    (device, supported)
                }
                Source::SystemAudio => system_audio()?,
            };
            let format = supported.sample_format();
            let config: cpal::StreamConfig = supported.into();
            let rate = config.sample_rate;
            let buffer = Arc::new(Mutex::new(Vec::<f32>::with_capacity(rate as usize * 30)));
            let stream = match format {
                cpal::SampleFormat::F32 => build_stream::<f32>(&device, config, buffer.clone(), lost.clone()),
                cpal::SampleFormat::F64 => build_stream::<f64>(&device, config, buffer.clone(), lost.clone()),
                cpal::SampleFormat::I8 => build_stream::<i8>(&device, config, buffer.clone(), lost.clone()),
                cpal::SampleFormat::I16 => build_stream::<i16>(&device, config, buffer.clone(), lost.clone()),
                cpal::SampleFormat::I24 => build_stream::<cpal::I24>(&device, config, buffer.clone(), lost.clone()),
                cpal::SampleFormat::I32 => build_stream::<i32>(&device, config, buffer.clone(), lost.clone()),
                cpal::SampleFormat::U8 => build_stream::<u8>(&device, config, buffer.clone(), lost.clone()),
                cpal::SampleFormat::U16 => build_stream::<u16>(&device, config, buffer.clone(), lost.clone()),
                cpal::SampleFormat::U32 => build_stream::<u32>(&device, config, buffer.clone(), lost.clone()),
                other => return Err(format!("Unsupported microphone sample format: {other:?}")),
            }
            .map_err(|e| format!("Could not open the microphone: {e}"))?;
            stream
                .play()
                .map_err(|e| format!("Could not start the microphone: {e}"))?;
            Ok((stream, buffer, rate))
        };

        let (stream, buffer, rate) = match setup() {
            Ok(v) => {
                let _ = ready_tx.send(Ok(missing));
                v
            }
            Err(e) => {
                let _ = ready_tx.send(Err(e.clone()));
                return Err(e);
            }
        };

        let started = Instant::now();
        let window = (rate as usize / 20).max(1); // 50 ms
                                                  // Streaming resampler for live chunks: it carries filter state from one chunk to the next.
        let streamer = if (live.is_some() || preview.is_some()) && rate != SAMPLE_RATE {
            sherpa_onnx::LinearResampler::create(rate as i32, SAMPLE_RATE as i32)
        } else {
            None
        };
        let mut copied = 0;
        let mut received = 0;
        let mut send_fresh = |last: bool| {
            if live.is_none() && preview.is_none() {
                return;
            }
            let mut fresh = take_fresh(&mut buffer.lock().unwrap(), &mut copied, live.is_some());
            received += fresh.len();
            if source == Source::SystemAudio {
                let (silence, asleep) = missing_silence(started.elapsed(), received, rate);
                received += silence + asleep;
                // It was quiet before what has just come in.
                fresh.splice(0..0, std::iter::repeat_n(0.0, silence));
            }
            if fresh.is_empty() && !last {
                return;
            }
            let chunk = match &streamer {
                Some(r) => r.resample(&fresh, last),
                None => linear_resample(&fresh, rate, SAMPLE_RATE),
            };
            if let Some(tx) = &preview {
                let _ = tx.send(chunk.clone());
            }
            if let Some(tx) = &live {
                let _ = tx.send(chunk);
            }
        };
        let limit = if live.is_some() { MAX_LIVE_SECONDS } else { MAX_SECONDS };
        let ended = loop {
            if stop_flag.load(Ordering::SeqCst) {
                break None;
            }
            if lost.load(Ordering::SeqCst) {
                let device = match source {
                    Source::Microphone(_) => "The microphone",
                    Source::SystemAudio => "The sound output",
                };
                break Some(format!("{device} was disconnected, so the recording stopped."));
            }
            if started.elapsed().as_secs() >= limit {
                let longest = match limit / 60 {
                    minutes if minutes < 60 => format!("{minutes} minutes"),
                    minutes => format!("{} hours", minutes / 60),
                };
                break Some(format!("The recording stopped after {longest}, the longest it can be."));
            }
            std::thread::sleep(Duration::from_millis(50));
            let level = {
                let buf = buffer.lock().unwrap();
                let tail = &buf[buf.len().saturating_sub(window)..];
                rms(tail)
            };
            if !in_background {
                rpc::emit("level", level);
            }
            send_fresh(false);
        };
        if ended.is_some() {
            on_end();
        }
        drop(stream);
        send_fresh(true);

        let samples = std::mem::take(&mut *buffer.lock().unwrap());
        Ok(Recording {
            samples: resample(&samples, rate),
            ended,
        })
    });

    match ready_rx.recv_timeout(Duration::from_secs(8)) {
        Ok(Ok(missing)) => Ok(Recorder { stop, handle, missing }),
        Ok(Err(e)) => Err(e),
        Err(_) => {
            stop.store(true, Ordering::SeqCst);
            Err("The microphone did not respond.".to_string())
        }
    }
}

pub fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

pub fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0f32, |m, s| m.max(s.abs()))
}

/// How well a few seconds of speech at 16 kHz came through: `silent`, `quiet`, `loud` (so loud that
/// it is distorted) or `good`.
pub fn judge(samples: &[f32]) -> &'static str {
    // The loudest twentieth of a second at each moment, so that a click does not count as speech.
    let mut levels: Vec<f32> = samples.chunks(SAMPLE_RATE as usize / 20).map(rms).collect();
    levels.sort_by(f32::total_cmp);
    // People do not speak all the time: look at the loudest fifth.
    let speech = levels.get(levels.len() * 4 / 5).copied().unwrap_or(0.0);
    let clipped = samples.iter().filter(|s| s.abs() >= 0.99).count();
    if peak(samples) < 0.004 {
        "silent"
    } else if clipped * 200 > samples.len() {
        "loud"
    } else if speech < 0.006 {
        "quiet"
    } else {
        "good"
    }
}

/// Converts mono audio at `rate` Hz to 16 kHz.
pub fn resample(samples: &[f32], rate: u32) -> Vec<f32> {
    if rate == SAMPLE_RATE || samples.is_empty() {
        return samples.to_vec();
    }
    match sherpa_onnx::LinearResampler::create(rate as i32, SAMPLE_RATE as i32) {
        Some(r) => r.resample(samples, true),
        None => linear_resample(samples, rate, SAMPLE_RATE),
    }
}

/// Fallback resampler: plain linear interpolation.
pub fn linear_resample(samples: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || samples.is_empty() {
        return samples.to_vec();
    }
    let ratio = from as f64 / to as f64;
    let out_len = (samples.len() as f64 / ratio).floor() as usize;
    (0..out_len)
        .map(|i| {
            let pos = i as f64 * ratio;
            let idx = pos.floor() as usize;
            let frac = (pos - idx as f64) as f32;
            let a = samples[idx];
            let b = samples[(idx + 1).min(samples.len() - 1)];
            a + (b - a) * frac
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_fills_the_gaps_when_nothing_plays() {
        let after = |ms: u64, received: usize| missing_silence(Duration::from_millis(ms), received, 48_000).0;
        assert_eq!(after(1000, 48_000), 0);
        assert_eq!(after(1000, 40_000), 0, "a little late is not missing");
        assert_eq!(after(1000, 60_000), 0);
        // However long nothing plays, the sound stays close behind the clock.
        let mut received = 0;
        for tick in 1..2000 {
            received += after(tick * 50, received);
            let behind = tick as f64 * 0.05 - received as f64 / 48_000.0;
            assert!((-0.001..=0.301).contains(&behind), "{behind} s behind after {tick}");
        }
        // Hours of sleep are not hours of silence, which would not fit into memory.
        let night = Duration::from_secs(8 * 3600);
        assert_eq!(missing_silence(night, 48_000, 48_000), (0, 48_000 * (8 * 3600 - 1)));
    }

    #[test]
    fn old_macs_are_told_apart() {
        for (version, can) in [
            ("14.6.1\n", true),
            ("15.0", true),
            ("26", true),
            ("14.5", false),
            ("13.7.8", false),
            ("", false),
        ] {
            assert_eq!(macos_can_record_output(version), can, "{version}");
        }
    }

    /// See build.rs. If this fails, Sayso does not start on macOS before 14.2.
    #[cfg(target_os = "macos")]
    #[test]
    fn functions_only_new_macs_have_are_optional() {
        let out = std::process::Command::new("nm")
            .arg("-m")
            .arg(std::env::current_exe().unwrap())
            .output()
            .unwrap();
        let symbols = String::from_utf8_lossy(&out.stdout);
        let tap: Vec<&str> = symbols
            .lines()
            .filter(|l| l.contains("AudioHardwareCreateProcessTap"))
            .collect();
        assert!(!tap.is_empty() && tap.iter().all(|l| l.contains("weak")), "{tap:?}");
    }

    #[test]
    fn linux_microphones_keep_their_names() {
        let card = "HDA Intel PCH, ALC257 Analog";
        assert_eq!(linux_name("pulse", "PulseAudio Sound Server").unwrap(), "pulse");
        assert_eq!(linux_name("plughw:CARD=PCH,DEV=0", card).unwrap(), card);
        for again in [
            "hw:CARD=PCH,DEV=0",
            "front:CARD=PCH,DEV=0",
            "sysdefault:CARD=PCH",
            "null",
        ] {
            assert_eq!(linux_name(again, card), None);
        }
        assert!(is_called("USB Microphone", "USB Microphone"));
        assert!(!is_called("USB Microphone", "USB"));
        assert_eq!(is_called(card, "HDA Intel PCH"), cfg!(target_os = "linux"));
    }

    /// Both sides of a call at once, on the real devices. Nothing is kept or written down.
    #[test]
    #[ignore = "needs a microphone and speakers: cargo test real_devices -- --ignored --nocapture"]
    fn real_devices_record_side_by_side() {
        let microphones = input_devices();
        let name = name_of(&cpal::default_host().default_input_device().unwrap()).unwrap();
        assert!(microphones.contains(&name), "the default one is not in the list");
        let open = |source| {
            let (live, sound) = mpsc::channel();
            let listeners = Listeners {
                live: Some(live),
                in_background: true,
                ..Listeners::default()
            };
            let before = Instant::now();
            let recorder = start(source, listeners, || {}).unwrap();
            assert_eq!(recorder.missing, None);
            eprintln!("opened in {} ms", before.elapsed().as_millis());
            (recorder, sound)
        };
        // By its name, as when somebody has chosen one.
        let (you, your_sound) = open(Source::Microphone(Some(name)));
        let (others, their_sound) = open(Source::SystemAudio);
        std::thread::sleep(Duration::from_secs(5));
        you.stop();
        others.stop();
        for (recorder, sound) in [(you, your_sound), (others, their_sound)] {
            assert_eq!(recorder.finish().unwrap().ended, None);
            let seconds = sound.iter().map(|s| s.len()).sum::<usize>() as f64 / SAMPLE_RATE as f64;
            eprintln!("{seconds:.2} s of sound");
            assert!((4.4..6.5).contains(&seconds));
        }
    }

    #[test]
    fn listening_along_takes_nothing_away_from_the_recording() {
        let (mut recording, mut copied) = (Vec::new(), 0);
        let mut heard = Vec::new();
        for i in 0..10 {
            recording.extend(vec![i as f32; i * 3]);
            heard.extend(take_fresh(&mut recording, &mut copied, false));
            assert!(take_fresh(&mut recording, &mut copied, false).is_empty());
        }
        assert_eq!(recording.len(), 135);
        assert_eq!(heard, recording);
        // Text that is written meanwhile gets everything once, and the recording keeps nothing.
        let (mut recording, mut copied) = (vec![1.0, 2.0], 0);
        assert_eq!(take_fresh(&mut recording, &mut copied, true), [1.0, 2.0]);
        recording.push(3.0);
        assert_eq!(take_fresh(&mut recording, &mut copied, true), [3.0]);
        assert!(recording.is_empty());
    }

    #[test]
    fn the_microphone_test_tells_good_from_bad() {
        // A second of quiet, then a second of a 200 Hz tone, twice.
        let speech = |loudness: f32| -> Vec<f32> {
            (0..4 * SAMPLE_RATE)
                .map(|i| {
                    let speaking = i / SAMPLE_RATE % 2 == 1;
                    let wave = (i as f32 * 200.0 * std::f32::consts::TAU / SAMPLE_RATE as f32).sin();
                    (wave * if speaking { loudness } else { 0.001 }).clamp(-1.0, 1.0)
                })
                .collect()
        };
        assert_eq!(judge(&[]), "silent");
        assert_eq!(judge(&speech(0.0)), "silent");
        assert_eq!(judge(&speech(0.005)), "quiet");
        assert_eq!(judge(&speech(0.05)), "good");
        assert_eq!(judge(&speech(0.8)), "good");
        assert_eq!(judge(&speech(4.0)), "loud");
        // A knock on the desk is not speech.
        let mut knock = speech(0.0);
        knock[8000..8100].fill(0.9);
        assert_eq!(judge(&knock), "quiet");
    }

    #[test]
    fn rms_and_peak() {
        assert_eq!(rms(&[]), 0.0);
        assert!((rms(&[0.5, -0.5, 0.5, -0.5]) - 0.5).abs() < 1e-6);
        assert_eq!(peak(&[0.1, -0.8, 0.3]), 0.8);
    }

    #[test]
    fn linear_resample_halves_length() {
        let input: Vec<f32> = (0..3200).map(|i| i as f32).collect();
        let out = linear_resample(&input, 32_000, 16_000);
        assert_eq!(out.len(), 1600);
        assert_eq!(out[10], 20.0);
    }

    #[test]
    fn resampling_keeps_the_duration() {
        let one_second: Vec<f32> = (0..48_000).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
        for (from, to) in [(48_000, 16_000), (44_100, 16_000), (8_000, 16_000), (22_050, 16_000)] {
            let input = &one_second[..from as usize];
            let out = linear_resample(input, from, to);
            let expected = to as f64;
            assert!(
                (out.len() as f64 - expected).abs() <= 2.0,
                "{from}->{to}: {} samples",
                out.len()
            );
            assert!(peak(&out) <= 0.5 + 1e-3, "resampling must not make the signal louder");
        }
    }

    #[test]
    fn resampling_keeps_the_pitch() {
        // A 440 Hz tone at 48 kHz must still be 440 Hz at 16 kHz: count the upward zero crossings.
        let tone: Vec<f32> = (0..48_000)
            .map(|i| (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 48_000.0).sin())
            .collect();
        for out in [linear_resample(&tone, 48_000, 16_000), resample(&tone, 48_000)] {
            let crossings = out.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
            assert!(
                (438..=442).contains(&crossings),
                "expected about 440 cycles, counted {crossings}"
            );
        }
    }

    #[test]
    fn audio_already_at_16_khz_is_untouched() {
        let samples = vec![0.1, -0.2, 0.3];
        assert_eq!(resample(&samples, SAMPLE_RATE), samples);
        assert_eq!(linear_resample(&samples, 16_000, 16_000), samples);
        assert!(resample(&[], 48_000).is_empty());
    }

    #[test]
    fn level_of_silence_and_of_full_scale() {
        assert_eq!(rms(&[0.0; 100]), 0.0);
        assert_eq!(peak(&[]), 0.0);
        assert!((rms(&[1.0, -1.0, 1.0, -1.0]) - 1.0).abs() < 1e-6);
    }
}
