//! Reads the sound in audio and video files, piece by piece, as 16 kHz mono.

use std::path::Path;
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};

use symphonia::core::codecs::audio::well_known::CODEC_ID_OPUS;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatReader, TrackType};
use symphonia::core::io::MediaSourceStream;

use crate::audio::SAMPLE_RATE;

/// Pieces that may wait to be used. Files can be hours long, so they are never read whole.
const WAITING: usize = 8;

pub enum Piece {
    Sound(Vec<f32>),
    /// The end of the file, with what was wrong if that came early.
    End(Option<String>),
}

pub struct Opened {
    /// How long it plays, if the file says so.
    pub seconds: Option<f64>,
    pub sound: Receiver<Piece>,
}

const DAMAGED: &str = "The file is damaged, so only part of it could be read.";

/// Opens a file and starts reading it. An error here says why it cannot be read at all.
pub fn open(path: &str) -> Result<Opened, String> {
    // On Windows a name like `CON` opens the console, and reading from it would wait forever.
    if path.contains('\0') || !std::fs::metadata(path).map(|m| m.is_file()).unwrap_or(false) {
        return Err("That is not a file that can be read.".into());
    }
    let path = path.to_string();
    let (opened_tx, opened_rx) = sync_channel(1);
    let (sound_tx, sound) = sync_channel(WAITING);
    // On a thread of its own, named like the one that survives a panic (see main.rs): a broken
    // file must not take the whole engine, and somebody's dictation, down with it.
    std::thread::Builder::new()
        .name("rpc".into())
        .spawn(move || match File::open(Path::new(&path)) {
            Ok((file, seconds)) => {
                let _ = opened_tx.send(Ok(seconds));
                file.read(&sound_tx);
            }
            Err(e) => {
                let _ = opened_tx.send(Err(e));
            }
        })
        .map_err(|e| format!("Could not start: {e}"))?;
    match opened_rx.recv() {
        Ok(result) => result.map(|seconds| Opened { seconds, sound }),
        Err(_) => Err("That file is damaged.".into()),
    }
}

/// The next piece. A reader that is gone without a word has stumbled over the file.
pub fn next(sound: &Receiver<Piece>) -> Piece {
    sound.recv().unwrap_or_else(|_| Piece::End(Some(DAMAGED.into())))
}

struct File {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track: u32,
}

impl File {
    fn open(path: &Path) -> Result<(File, Option<f64>), String> {
        let file = std::fs::File::open(path).map_err(|e| format!("Could not open that file: {e}"))?;
        let mut hint = Hint::new();
        if let Some(extension) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(extension);
        }
        let source = MediaSourceStream::new(Box::new(file), Default::default());
        let format = symphonia::default::get_probe()
            .probe(&hint, source, Default::default(), Default::default())
            .map_err(|_| "Sayso cannot read that kind of file. MP3, M4A, WAV, FLAC, OGG and MP4 work.".to_string())?;
        let track = format
            .default_track(TrackType::Audio)
            .ok_or("There is no sound in that file.")?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .ok_or("There is no sound in that file that Sayso can read.")?;
        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(params, &AudioDecoderOptions::default())
            .map_err(|_| {
                if params.codec == CODEC_ID_OPUS {
                    "Sayso cannot read Opus sound yet, which many voice messages use. Convert it to MP3 or M4A first."
                } else {
                    "Sayso cannot read the kind of sound in that file. Convert it to MP3 or M4A first."
                }
            })?;
        let seconds = match (track.time_base, track.duration, track.num_frames, params.sample_rate) {
            (Some(base), Some(duration), ..) => base.calc_duration(duration).map(|t| t.as_secs_f64()),
            (_, _, Some(frames), Some(rate)) if rate > 0 => Some(frames as f64 / rate as f64),
            _ => None,
        }
        .filter(|s| *s > 0.0);
        let track = track.id;
        Ok((File { format, decoder, track }, seconds))
    }

    fn read(mut self, to: &SyncSender<Piece>) {
        let mut resampler = Resampler::default();
        let mut interleaved: Vec<f32> = Vec::new();
        let mut damaged = false;
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) => break,
                Err(_) => {
                    damaged = true;
                    break;
                }
            };
            if packet.track_id != self.track {
                continue;
            }
            let decoded = match self.decoder.decode(&packet) {
                Ok(decoded) => decoded,
                // One bad piece does not spoil the rest.
                Err(Error::DecodeError(_) | Error::IoError(_)) => continue,
                Err(_) => {
                    damaged = true;
                    break;
                }
            };
            let (rate, channels) = (decoded.spec().rate(), decoded.spec().channels().count().max(1));
            decoded.copy_to_vec_interleaved(&mut interleaved);
            let mono: Vec<f32> = interleaved
                .chunks(channels)
                .map(|frame| {
                    let sample = frame.iter().sum::<f32>() / frame.len() as f32;
                    // Files that hold floating point numbers can hold any of them.
                    if sample.is_finite() {
                        sample.clamp(-1.0, 1.0)
                    } else {
                        0.0
                    }
                })
                .collect();
            for sound in resampler.convert(&mono, rate) {
                if to.send(Piece::Sound(sound)).is_err() {
                    return; // nobody is listening any more
                }
            }
        }
        if let Some(rest) = resampler.finish() {
            let _ = to.send(Piece::Sound(rest));
        }
        let _ = to.send(Piece::End(damaged.then(|| DAMAGED.into())));
    }
}

#[derive(Default)]
struct Resampler {
    current: Option<(u32, sherpa_onnx::LinearResampler)>,
}

impl Resampler {
    fn convert(&mut self, samples: &[f32], rate: u32) -> Vec<Vec<f32>> {
        let mut out = Vec::new();
        if self.current.as_ref().is_some_and(|(r, _)| *r != rate) {
            out.extend(self.finish());
        }
        if samples.is_empty() || rate == 0 {
            return out;
        }
        if rate == SAMPLE_RATE {
            out.push(samples.to_vec());
            return out;
        }
        if self.current.is_none() {
            self.current = sherpa_onnx::LinearResampler::create(rate as i32, SAMPLE_RATE as i32)
                .map(|resampler| (rate, resampler));
        }
        if let Some((_, resampler)) = &self.current {
            out.push(resampler.resample(samples, false));
        }
        out
    }

    fn finish(&mut self) -> Option<Vec<f32>> {
        let (_, resampler) = self.current.take()?;
        Some(resampler.resample(&[], true)).filter(|rest| !rest.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio;
    use crate::test_support::temp_dir;

    fn fixture(name: &str) -> String {
        format!("{}/tests/audio/{name}", env!("CARGO_MANIFEST_DIR"))
    }

    /// The sound, how long the file says it is, and what was wrong with it.
    type Read = (Vec<f32>, Option<f64>, Option<String>);

    fn read(path: &str) -> Result<Read, String> {
        let opened = open(path)?;
        let mut all = Vec::new();
        loop {
            match next(&opened.sound) {
                Piece::Sound(sound) => all.extend(sound),
                Piece::End(problem) => return Ok((all, opened.seconds, problem)),
            }
        }
    }

    /// How loud each tenth of a second is.
    fn shape(samples: &[f32]) -> Vec<f32> {
        samples.chunks(SAMPLE_RATE as usize / 10).map(audio::rms).collect()
    }

    /// How alike two recordings sound, from 0 to 1. Some formats add a few milliseconds of
    /// silence in front, so `a` may start up to 80 ms later.
    fn alike(a: &[f32], b: &[f32]) -> f32 {
        let dot = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f32>();
        let b = shape(b);
        (0..=8)
            .map(|step| {
                let a = shape(&a[step * SAMPLE_RATE as usize / 100..]);
                dot(&a, &b) / (dot(&a, &a) * dot(&b, &b)).sqrt()
            })
            .fold(0.0, f32::max)
    }

    #[test]
    fn every_kind_of_file_gives_the_same_sound() {
        let (original, seconds, problem) = read(&fixture("short/short-01.wav")).unwrap();
        assert_eq!(problem, None);
        assert!((seconds.unwrap() - original.len() as f64 / 16000.0).abs() < 0.01);
        let mut kinds = 0;
        for entry in std::fs::read_dir(fixture("formats")).unwrap() {
            let path = entry.unwrap().path();
            if path.file_stem().unwrap() == "opus" {
                continue;
            }
            let name = path.display();
            let (samples, seconds, problem) = read(&path.to_string_lossy()).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(problem, None, "{name}");
            let (len, right) = (samples.len() as f64 / 16000.0, original.len() as f64 / 16000.0);
            assert!((len - right).abs() < 0.15, "{name}: {len} s instead of {right}");
            assert!((seconds.unwrap_or(right) - right).abs() < 0.15, "{name}: {seconds:?}");
            let alike = alike(&samples, &original);
            assert!(alike > 0.95, "{name}: {alike}");
            kinds += 1;
        }
        assert!(kinds >= 8, "only {kinds}");
    }

    #[test]
    fn sound_that_cannot_be_read_says_why() {
        let error = |path: &str| read(path).err().unwrap_or_else(|| panic!("{path} was read"));
        assert!(error(&fixture("formats/opus.ogg")).contains("Opus"));
        assert!(error(&fixture("short/short-01.txt")).contains("cannot read that kind"));
        assert!(error(&fixture("short")).contains("not a file"));
        assert!(error("C:/does/not/exist.mp3").contains("not a file"));
        assert!(error("bad\0name").contains("not a file"));
        #[cfg(windows)]
        assert!(error("CON").contains("not a file"));
        let empty = temp_dir("decode").join("empty.wav");
        std::fs::write(&empty, "").unwrap();
        assert!(!error(&empty.to_string_lossy()).is_empty());
    }

    /// Files somebody sends you can be cut off or broken anywhere. That may lose the rest of
    /// the sound, but never hang or crash.
    #[test]
    fn broken_files_do_no_harm() {
        let dir = temp_dir("broken");
        for entry in std::fs::read_dir(fixture("formats")).unwrap() {
            let path = entry.unwrap().path();
            let whole = std::fs::read(&path).unwrap();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let target = dir.join(&name);
            let mut seed = 1u32;
            for round in 0..24 {
                let mut bytes = whole.clone();
                if round % 3 == 0 {
                    bytes.truncate(whole.len() * (round + 1) / 25);
                } else {
                    for _ in 0..=round {
                        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                        // The first bytes say what kind of file it is; the rest is more interesting.
                        let at = 16 + (seed >> 8) as usize % (whole.len() - 16);
                        bytes[at] = (seed >> 3) as u8;
                    }
                }
                std::fs::write(&target, &bytes).unwrap();
                if let Ok((samples, ..)) = read(&target.to_string_lossy()) {
                    assert!(
                        samples.len() < 16000 * 60,
                        "{name}, round {round}: {} samples",
                        samples.len()
                    );
                    assert!(samples.iter().all(|s| s.is_finite()), "{name}, round {round}");
                }
            }
        }
    }

    #[test]
    fn sound_that_nobody_wants_any_more_is_not_read() {
        let opened = open(&fixture("clips/clip-01.wav")).unwrap();
        drop(opened.sound); // the reader notices and goes away; nothing to wait for
    }
}
