//! Speech models that run in the cloud, through OpenRouter, with the same API key as Rewrite.
//!
//! Choosing one of these is the only way audio leaves the computer. The recording is sent as
//! a WAV file, and OpenRouter's reply says what the request cost, which `spending.rs` adds up.

use std::time::Duration;

use serde::Serialize;
use serde_json::{json, Value};

use crate::audio::SAMPLE_RATE;

const TRANSCRIBE_URL: &str = "https://openrouter.ai/api/v1/audio/transcriptions";
const KEY_URL: &str = "https://openrouter.ai/api/v1/key";

/// Recordings longer than this are sent in pieces, cut where it is quietest. Providers give up
/// on a request after 60 seconds of work, and a shorter upload also fails less often.
const MAX_CHUNK_SECONDS: usize = 120;
/// How far back from the limit to look for a quiet place to cut.
const CUT_WINDOW_SECONDS: usize = 20;
/// The most dictionary words passed on as hints (the strictest provider takes 100).
const MAX_KEYTERMS: usize = 100;

pub struct CloudModel {
    /// OpenRouter's model id. It always contains a `/`, which no local model id does.
    pub id: &'static str,
    pub name: &'static str,
    pub maker: &'static str,
    pub description: &'static str,
    /// Word error rate in percent, from the Artificial Analysis speech-to-text leaderboard
    /// (AA-WER v2.2, December 2026). Lower is better.
    pub error_rate: f64,
    /// Roughly what an hour of speech costs, in US dollars. What is actually charged comes
    /// back with every reply.
    pub dollars_per_hour: f64,
    pub recommended: bool,
}

/// Only models near the top of the leaderboard, in order of accuracy.
pub const CATALOG: &[CloudModel] = &[
    CloudModel {
        id: "microsoft/mai-transcribe-2.5",
        name: "MAI-Transcribe 2.5",
        maker: "Microsoft",
        description: "The most accurate model on OpenRouter, and one of the cheapest. 60 languages, detected automatically, including speech that mixes them.",
        error_rate: 1.95,
        dollars_per_hour: 0.10,
        recommended: true,
    },
    CloudModel {
        id: "mistralai/voxtral-small-transcribe-3-0",
        name: "Voxtral Small Transcribe 3",
        maker: "Mistral",
        description: "Mistral's flagship transcription model. Very accurate, and good with specialist vocabulary from your dictionary.",
        error_rate: 2.09,
        dollars_per_hour: 0.24,
        recommended: false,
    },
    CloudModel {
        id: "elevenlabs/scribe-v2",
        name: "Scribe v2",
        maker: "ElevenLabs",
        description: "Very accurate in more than 90 languages, the widest choice here.",
        error_rate: 2.18,
        dollars_per_hour: 0.22,
        recommended: false,
    },
    CloudModel {
        id: "mistralai/voxtral-mini-transcribe-3-0",
        name: "Voxtral Mini Transcribe 3",
        maker: "Mistral",
        description: "Nearly as accurate as Voxtral Small, for a little less.",
        error_rate: 2.22,
        dollars_per_hour: 0.21,
        recommended: false,
    },
    CloudModel {
        id: "x-ai/grok-stt-2.0",
        name: "Grok STT 2.0",
        maker: "xAI",
        description: "Accurate and among the cheapest, with fast replies.",
        error_rate: 2.29,
        dollars_per_hour: 0.10,
        recommended: false,
    },
    CloudModel {
        id: "google/gemini-3.5-transcribe",
        name: "Gemini 3.5 Transcribe",
        maker: "Google",
        description: "Google's transcription model, built on Gemini. Charged by the amount of audio and text, so the price per hour varies a little.",
        error_rate: 2.60,
        dollars_per_hour: 0.30,
        recommended: false,
    },
    CloudModel {
        id: "openai/gpt-transcribe",
        name: "GPT Transcribe",
        maker: "OpenAI",
        description: "OpenAI's most accurate transcription model.",
        error_rate: 3.31,
        dollars_per_hour: 0.27,
        recommended: false,
    },
];

pub fn find(id: &str) -> Option<&'static CloudModel> {
    CATALOG.iter().find(|m| m.id == id)
}

/// Languages the user may pick for a cloud model. All of them also detect the language.
pub const LANGUAGES: &[&str] = &[
    "en", "es", "pt", "fr", "de", "it", "nl", "pl", "ru", "uk", "tr", "ar", "hi", "zh", "ja", "ko", "sv", "da", "no",
    "fi", "cs", "el", "he", "id", "vi", "th", "ro", "hu", "ca",
];

/// What one transcription cost.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Usage {
    /// US dollars, as OpenRouter reported them.
    pub cost: f64,
    /// Seconds of audio sent.
    pub seconds: f64,
    pub requests: u32,
}

impl Usage {
    pub fn add(&mut self, other: Usage) {
        self.cost += other.cost;
        self.seconds += other.seconds;
        self.requests += other.requests;
    }
}

fn agent(seconds: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(seconds)))
        .user_agent(concat!("sayso/", env!("CARGO_PKG_VERSION")))
        .https_only(true)
        .build()
        .into()
}

/// 16 kHz mono audio as a 16-bit WAV file.
pub fn wav(samples: &[f32]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // size of the format block
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes()); // bytes per second
    out.extend_from_slice(&2u16.to_le_bytes()); // bytes per sample
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        let s = if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 };
        out.extend_from_slice(&((s * i16::MAX as f32) as i16).to_le_bytes());
    }
    out
}

pub fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n =
            (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Where to cut audio of any length into pieces no longer than `max` samples: in the quietest
/// tenth of a second within the last `window` samples before each limit, so no word is split.
pub fn cut_points(samples: &[f32], max: usize, window: usize) -> Vec<usize> {
    let frame = SAMPLE_RATE as usize / 10;
    let mut cuts = Vec::new();
    let mut start = 0;
    while samples.len() - start > max {
        let end = start + max;
        let from = end.saturating_sub(window).max(start + frame);
        let loudness = |at: usize| samples[at..at + frame].iter().map(|s| s * s).sum::<f32>();
        let quietest = (from..end - frame)
            .step_by(frame / 2)
            .min_by(|&a, &b| loudness(a).total_cmp(&loudness(b)))
            .map(|at| at + frame / 2)
            .unwrap_or(end);
        cuts.push(quietest);
        start = quietest;
    }
    cuts
}

/// The request for one piece of audio.
pub fn request_body(model: &str, samples: &[f32], language: &str, keyterms: &[String]) -> Value {
    let mut body = json!({
        "model": model,
        "input_audio": { "data": base64(&wav(samples)), "format": "wav" },
    });
    if language != "auto" && !language.is_empty() {
        body["language"] = json!(language);
    }
    if !keyterms.is_empty() {
        body["keyterms"] = json!(keyterms);
    }
    body
}

/// Words from the dictionary, as hints for the model: what each replacement turns into.
pub fn keyterms(replacements: &[crate::settings::Replacement]) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    for r in replacements {
        let term = r.to.trim();
        // A whole phrase or a line break is a snippet, not a word to listen for.
        if term.is_empty() || term.len() > 50 || term.contains('\n') || terms.iter().any(|t| t == term) {
            continue;
        }
        terms.push(term.to_string());
        if terms.len() == MAX_KEYTERMS {
            break;
        }
    }
    terms
}

/// Reads the text and the cost from a reply.
pub fn parse_reply(reply: &Value, seconds: f64) -> Result<(String, Usage), String> {
    if let Some(message) = reply["error"]["message"].as_str() {
        return Err(format!("OpenRouter reported an error: {message}"));
    }
    let text = reply["text"]
        .as_str()
        .ok_or("OpenRouter sent a reply without a transcript.")?;
    let usage = &reply["usage"];
    Ok((
        text.trim().to_string(),
        Usage {
            cost: usage["cost"].as_f64().unwrap_or(0.0),
            seconds: usage["seconds"].as_f64().unwrap_or(seconds),
            requests: 1,
        },
    ))
}

pub fn describe_status(code: u16, body: &Value, model: &str) -> String {
    match code {
        401 => "OpenRouter rejected the API key. Check it under Rewrite.".into(),
        402 => "Your OpenRouter account is out of credit.".into(),
        404 => format!("OpenRouter no longer offers {model}. Pick another speech model."),
        413 => "The recording was too large for OpenRouter.".into(),
        429 => "OpenRouter is rate-limiting requests. Try again in a moment.".into(),
        _ => match body["error"]["message"].as_str() {
            Some(message) => format!("OpenRouter answered with an error ({code}): {message}"),
            None => format!("OpenRouter answered with HTTP {code}."),
        },
    }
}

fn transcribe_piece(
    key: &str,
    model: &str,
    samples: &[f32],
    language: &str,
    keyterms: &[String],
) -> Result<(String, Usage), String> {
    let seconds = samples.len() as f64 / SAMPLE_RATE as f64;
    let response = agent(120)
        .post(TRANSCRIBE_URL)
        .config()
        .http_status_as_error(false)
        .build()
        .header("Authorization", format!("Bearer {key}"))
        .header("HTTP-Referer", "https://github.com/gustavorubim/sayso")
        .header("X-Title", "Sayso")
        .send_json(request_body(model, samples, language, keyterms));
    match response {
        Ok(mut r) => {
            let status = r.status().as_u16();
            let body: Value = r.body_mut().read_json().unwrap_or(Value::Null);
            if status >= 400 {
                return Err(describe_status(status, &body, model));
            }
            parse_reply(&body, seconds)
        }
        Err(e) => Err(format!("Could not reach OpenRouter. Check your connection. ({e})")),
    }
}

/// Transcribes 16 kHz mono audio of any length with a cloud model. `usage` receives the cost
/// of every piece sent, also when a later piece fails, because those were charged.
pub fn transcribe(
    key: &str,
    model: &str,
    samples: &[f32],
    language: &str,
    keyterms: &[String],
    usage: &mut Usage,
) -> Result<String, String> {
    let rate = SAMPLE_RATE as usize;
    let mut pieces = Vec::new();
    let mut start = 0;
    let cuts = cut_points(samples, MAX_CHUNK_SECONDS * rate, CUT_WINDOW_SECONDS * rate);
    for end in cuts.into_iter().chain([samples.len()]) {
        let piece = &samples[start..end];
        start = end;
        // Less than a tenth of a second holds no word.
        if piece.len() < rate / 10 {
            continue;
        }
        let (text, cost) = transcribe_piece(key, model, piece, language, keyterms)?;
        usage.add(cost);
        if !text.is_empty() {
            pieces.push(text);
        }
    }
    Ok(pieces.join(" "))
}

/// What the OpenRouter account behind the key has spent, in US dollars, across every app
/// that uses it. Days, weeks (from Monday) and months are in UTC.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AccountUsage {
    pub daily: f64,
    pub weekly: f64,
    pub monthly: f64,
    pub total: f64,
    /// What is left of the key's spending limit, if it has one.
    pub limit_remaining: Option<f64>,
}

pub fn parse_account(reply: &Value) -> Result<AccountUsage, String> {
    let data = &reply["data"];
    if !data.is_object() {
        return Err("OpenRouter sent an unexpected reply about the account.".into());
    }
    let dollars = |field: &str| data[field].as_f64().unwrap_or(0.0);
    Ok(AccountUsage {
        daily: dollars("usage_daily"),
        weekly: dollars("usage_weekly"),
        monthly: dollars("usage_monthly"),
        total: dollars("usage"),
        limit_remaining: data["limit_remaining"].as_f64(),
    })
}

pub fn account_usage(key: &str) -> Result<AccountUsage, String> {
    let response = agent(20)
        .get(KEY_URL)
        .config()
        .http_status_as_error(false)
        .build()
        .header("Authorization", format!("Bearer {key}"))
        .call();
    match response {
        Ok(mut r) => {
            let status = r.status().as_u16();
            let body: Value = r.body_mut().read_json().unwrap_or(Value::Null);
            if status >= 400 {
                return Err(describe_status(status, &body, "that model"));
            }
            parse_account(&body)
        }
        Err(e) => Err(format!("Could not reach OpenRouter. Check your connection. ({e})")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalog_is_sound() {
        let mut ids = std::collections::HashSet::new();
        for m in CATALOG {
            assert!(ids.insert(m.id), "{} listed twice", m.id);
            assert!(m.id.contains('/'), "{}: cloud ids are OpenRouter ids", m.id);
            assert!(
                crate::models::find(m.id).is_none(),
                "{} clashes with a local model",
                m.id
            );
            assert!(m.description.len() >= 30 && m.description.ends_with('.'), "{}", m.id);
            assert!(
                m.error_rate > 0.0 && m.error_rate < 4.0,
                "{}: only top models belong here",
                m.id
            );
            assert!(m.dollars_per_hour > 0.0 && m.dollars_per_hour < 1.0, "{}", m.id);
        }
        assert_eq!(CATALOG.iter().filter(|m| m.recommended).count(), 1);
        assert!(
            CATALOG.windows(2).all(|w| w[0].error_rate <= w[1].error_rate),
            "keep the list in order of accuracy"
        );
    }

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(&[0xff, 0xfe, 0x00]), "//4A");
    }

    #[test]
    fn wav_has_a_proper_header_and_clamps_the_samples() {
        let file = wav(&[0.0, 1.0, -1.0, 2.0, f32::NAN]);
        assert_eq!(&file[0..4], b"RIFF");
        assert_eq!(&file[8..16], b"WAVEfmt ");
        assert_eq!(u32::from_le_bytes(file[24..28].try_into().unwrap()), SAMPLE_RATE);
        assert_eq!(u32::from_le_bytes(file[40..44].try_into().unwrap()), 10);
        assert_eq!(file.len(), 44 + 10);
        let sample = |i: usize| i16::from_le_bytes(file[44 + 2 * i..46 + 2 * i].try_into().unwrap());
        assert_eq!([sample(0), sample(1), sample(3), sample(4)], [0, i16::MAX, i16::MAX, 0]);
        assert_eq!(sample(2), -i16::MAX);
    }

    #[test]
    fn short_audio_is_sent_whole() {
        let rate = SAMPLE_RATE as usize;
        assert!(cut_points(&vec![0.1; 30 * rate], 120 * rate, 20 * rate).is_empty());
        assert!(cut_points(&vec![0.1; 120 * rate], 120 * rate, 20 * rate).is_empty());
    }

    #[test]
    fn long_audio_is_cut_in_the_quiet_and_every_piece_fits() {
        let rate = SAMPLE_RATE as usize;
        let max = 120 * rate;
        // Speech everywhere except a pause at 110 s and another at 215 s.
        let mut samples = vec![0.3f32; 300 * rate];
        for pause in [110, 215] {
            samples[pause * rate..pause * rate + rate / 2].fill(0.0);
        }
        let cuts = cut_points(&samples, max, 20 * rate);
        assert_eq!(cuts.len(), 2, "{cuts:?}");
        assert!(
            (110 * rate..110 * rate + rate / 2).contains(&cuts[0]),
            "{}",
            cuts[0] as f32 / rate as f32
        );
        assert!(
            (215 * rate..215 * rate + rate / 2).contains(&cuts[1]),
            "{}",
            cuts[1] as f32 / rate as f32
        );
        let mut start = 0;
        for end in cuts.into_iter().chain([samples.len()]) {
            assert!(end - start <= max && end > start);
            start = end;
        }
    }

    #[test]
    fn audio_with_no_pause_is_still_cut_within_the_limit() {
        let rate = SAMPLE_RATE as usize;
        let samples = vec![0.3f32; 500 * rate];
        let mut start = 0;
        for end in cut_points(&samples, 120 * rate, 20 * rate)
            .into_iter()
            .chain([samples.len()])
        {
            assert!(end > start && end - start <= 120 * rate);
            start = end;
        }
    }

    #[test]
    fn the_request_carries_the_audio_and_only_the_hints_that_apply() {
        let body = request_body("openai/gpt-transcribe", &[0.0; 1600], "auto", &[]);
        assert_eq!(body["model"], "openai/gpt-transcribe");
        assert_eq!(body["input_audio"]["format"], "wav");
        assert!(body["input_audio"]["data"].as_str().unwrap().starts_with("UklGR")); // "RIFF"
        assert!(body.get("language").is_none() && body.get("keyterms").is_none());

        let body = request_body("x/y", &[0.0; 1600], "pt", &["Sayso".into()]);
        assert_eq!(body["language"], "pt");
        assert_eq!(body["keyterms"], json!(["Sayso"]));
    }

    #[test]
    fn dictionary_words_become_hints_without_repeats_or_snippets() {
        use crate::settings::Replacement;
        let r = |from: &str, to: &str| Replacement {
            from: from.into(),
            to: to.into(),
        };
        let list = [
            r("say so", "Sayso"),
            r("sayso", "Sayso"),
            r("sig", "Best regards,\nGustavo"),
            r("x", "  "),
            r("k8s", "Kubernetes"),
        ];
        assert_eq!(keyterms(&list), ["Sayso", "Kubernetes"]);
        let many: Vec<Replacement> = (0..300).map(|i| r("a", &format!("word{i}"))).collect();
        assert_eq!(keyterms(&many).len(), MAX_KEYTERMS);
    }

    #[test]
    fn replies_give_the_text_and_what_it_cost() {
        let reply = json!({"text": " Hello there. ", "usage": {"seconds": 9.2, "cost": 0.000508}});
        let (text, usage) = parse_reply(&reply, 9.0).unwrap();
        assert_eq!(text, "Hello there.");
        assert_eq!(
            usage,
            Usage {
                cost: 0.000508,
                seconds: 9.2,
                requests: 1
            }
        );

        // Without a usage block, the length sent stands in and nothing is counted as spent.
        let (_, usage) = parse_reply(&json!({"text": "Hi"}), 2.5).unwrap();
        assert_eq!(
            usage,
            Usage {
                cost: 0.0,
                seconds: 2.5,
                requests: 1
            }
        );

        assert!(parse_reply(&json!({"error": {"message": "boom"}}), 1.0)
            .unwrap_err()
            .contains("boom"));
        assert!(parse_reply(&json!({"nothing": 1}), 1.0).is_err());
    }

    #[test]
    fn failures_are_explained() {
        assert!(describe_status(401, &Value::Null, "m").contains("API key"));
        assert!(describe_status(402, &Value::Null, "m").contains("credit"));
        assert!(describe_status(404, &Value::Null, "a/b").contains("a/b"));
        assert!(describe_status(500, &json!({"error": {"message": "upstream"}}), "m").contains("upstream"));
        assert!(describe_status(503, &Value::Null, "m").contains("503"));
    }

    #[test]
    fn account_spending_is_read_from_the_key_reply() {
        let reply = json!({"data": {"usage": 12.5, "usage_daily": 0.25, "usage_weekly": 1.5, "usage_monthly": 4.0, "limit_remaining": null}});
        assert_eq!(
            parse_account(&reply).unwrap(),
            AccountUsage {
                daily: 0.25,
                weekly: 1.5,
                monthly: 4.0,
                total: 12.5,
                limit_remaining: None
            }
        );
        assert!(parse_account(&json!({"error": "x"})).is_err());
    }

    /// Sends a real recording to every cloud model. Costs about a cent in total.
    /// `OPENROUTER_API_KEY=… cargo test cloud::tests::real -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_transcriptions_come_back_with_their_cost() {
        let key = std::env::var("OPENROUTER_API_KEY").expect("set OPENROUTER_API_KEY");
        let clip = &crate::audio_tests::recordings("clips")[0];
        for m in CATALOG {
            let mut usage = Usage::default();
            let started = std::time::Instant::now();
            let result = transcribe(&key, m.id, &clip.samples, "en", &["Sayso".into()], &mut usage);
            eprintln!(
                "{:40} {:>5.1} s  ${:.6} for {:.1} s of audio  {:?}",
                m.id,
                started.elapsed().as_secs_f32(),
                usage.cost,
                usage.seconds,
                result
            );
            assert!(!result.unwrap().is_empty(), "{}: empty transcript", m.id);
            assert!(usage.cost > 0.0, "{}: no cost reported", m.id);
        }
    }
}
