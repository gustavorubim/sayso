//! The model catalog. Every entry is a set of ONNX files in a Hugging Face
//! repository that the sherpa-onnx runtime can load.
//!
//! To add a model: add a `ModelDef` here, with exact file names and sizes from
//! the repository's "Files" tab, and pick the matching `Kind`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::Serialize;

pub const HF_BASE: &str = "https://huggingface.co";

/// Voice-activity model used to split long recordings into utterances.
pub const VAD_REPO: &str = "csukuangfj/vad";
pub const VAD_FILE: &str = "silero_vad.onnx";
pub const VAD_SIZE: u64 = 1_807_522;
pub const VAD_REVISION: &str = "fba88cd2e921609e7675c3aaf51e0b9b295da4bc";
pub const VAD_SHA256: &str = "a35ebf52fd3ce5f1469b2a36158dba761bc47b973ea3382b3186ca15b1f5af28";

#[derive(Clone, Copy)]
pub enum Kind {
    Whisper {
        encoder: &'static str,
        decoder: &'static str,
        tokens: &'static str,
    },
    /// NVIDIA NeMo transducer (Parakeet TDT).
    Transducer {
        encoder: &'static str,
        decoder: &'static str,
        joiner: &'static str,
        tokens: &'static str,
    },
    Moonshine {
        preprocessor: &'static str,
        encoder: &'static str,
        uncached_decoder: &'static str,
        cached_decoder: &'static str,
        tokens: &'static str,
    },
    SenseVoice {
        model: &'static str,
        tokens: &'static str,
    },
    Canary {
        encoder: &'static str,
        decoder: &'static str,
        tokens: &'static str,
    },
    /// Qwen3-ASR: an audio encoder feeding a language-model decoder. `tokenizer` is a folder.
    Qwen3 {
        conv_frontend: &'static str,
        encoder: &'static str,
        decoder: &'static str,
        tokenizer: &'static str,
    },
    /// Cohere Transcribe. The encoder's weights sit in a `.data` file next to it.
    Cohere {
        encoder: &'static str,
        decoder: &'static str,
        tokens: &'static str,
    },
}

pub struct ModelDef {
    pub id: &'static str,
    pub name: &'static str,
    pub family: &'static str,
    /// Repository the files are downloaded from.
    pub repo: &'static str,
    /// The exact commit of that repository. Pinning it means a later change upstream, wanted
    /// or not, cannot alter what the app downloads.
    pub revision: &'static str,
    /// The original model card.
    pub source: &'static str,
    pub description: &'static str,
    pub languages: &'static str,
    /// Language codes the user may pick. Empty means the model decides by itself.
    pub language_choices: &'static [&'static str],
    /// Whether `auto` (detect the language) is allowed.
    pub auto_language: bool,
    /// File name, size in bytes, and SHA-256 of each file. Downloads are checked against these.
    pub files: &'static [(&'static str, u64, &'static str)],
    pub kind: Kind,
    pub recommended: bool,
}

/// Languages offered for Whisper. `auto` is added by the UI.
const WHISPER_LANGS: &[&str] = &[
    "en", "es", "pt", "fr", "de", "it", "nl", "pl", "ru", "uk", "tr", "ar", "hi", "zh", "ja", "ko", "sv", "da", "no",
    "fi", "cs", "el", "he", "id", "vi", "th", "ro", "hu", "ca",
];

pub const CATALOG: &[ModelDef] = &[
    ModelDef {
        id: "parakeet-tdt-0.6b-ultra",
        name: "Parakeet Ultra",
        family: "Parakeet",
        revision: "402e1190ce85b9793118ee223db21fb0d12f52db",
        repo: "csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-ultra-int8",
        source: "moondream/parakeet-ultra",
        description: "The best all-round choice. Parakeet v3 trained further by Moondream: very fast on a CPU, with automatic punctuation, and more accurate than the original in our tests.",
        languages: "25 European languages, detected automatically",
        language_choices: &[],
        auto_language: true,
        files: &[
            ("encoder.int8.onnx", 652_282_345, "b43072e1b721f18a3df03fcfeb763ff7c4debdf29843598a3aba2f703e2780a3"),
            ("decoder.int8.onnx", 11_845_274, "1fab98fe6c12aded87d2da66272cc9e148d0a0044ce3850a12fe56302ec4a922"),
            ("joiner.int8.onnx", 6_355_277, "8a71aaccfdba3d451775507a889afd2257d2e754463fd81095a8c8f290f924c2"),
            ("tokens.txt", 93_939, "d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d"),
        ],
        kind: Kind::Transducer {
            encoder: "encoder.int8.onnx",
            decoder: "decoder.int8.onnx",
            joiner: "joiner.int8.onnx",
            tokens: "tokens.txt",
        },
        recommended: true,
    },
    ModelDef {
        id: "whisper-large-v3-turbo",
        name: "Whisper Large v3 Turbo",
        family: "Whisper",
        revision: "2ca6ff69fc878651b770880507669577ac41c2ff",
        repo: "csukuangfj/sherpa-onnx-whisper-turbo",
        source: "openai/whisper-large-v3-turbo",
        description: "OpenAI's best speed-to-accuracy trade-off. Strong in about 100 languages, handles accents and noise well.",
        languages: "About 100 languages",
        language_choices: WHISPER_LANGS,
        auto_language: true,
        files: &[
            ("turbo-encoder.int8.onnx", 674_716_297, "b02dcdf54f348741e93fe732b67d933c8dcb6735655f710640143081db38878b"),
            ("turbo-decoder.int8.onnx", 361_080_764, "20accd02388482eb3a46bd615631adfdc85e1eb2c7db9ea3f02a40ffe6b81547"),
            ("turbo-tokens.txt", 816_730, "b34b360dbb493e781e479794586d661700670d65564001f23024971d1f2fa126"),
        ],
        kind: Kind::Whisper {
            encoder: "turbo-encoder.int8.onnx",
            decoder: "turbo-decoder.int8.onnx",
            tokens: "turbo-tokens.txt",
        },
        recommended: false,
    },
    ModelDef {
        id: "parakeet-tdt-0.6b-v3",
        name: "Parakeet TDT 0.6B v3",
        family: "Parakeet",
        revision: "ed5d745623472f97cfc2e6c2916ee248798fc5a8",
        repo: "csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8",
        source: "nvidia/parakeet-tdt-0.6b-v3",
        description: "NVIDIA's original Parakeet v3. Parakeet Ultra is the same model trained further and made fewer errors in our tests; keep this one if you already have it.",
        languages: "25 European languages, detected automatically",
        language_choices: &[],
        auto_language: true,
        files: &[
            ("encoder.int8.onnx", 652_282_294, "1afbe69c1ffdabee94755f42e4daf1d93549131a3da11356bda84fcef0f2c479"),
            ("decoder.int8.onnx", 11_845_274, "0222a86147299d4dee90edf95b6d13827edb42ad8b7c9cf0b2582f030937c0b5"),
            ("joiner.int8.onnx", 6_355_277, "cbd02f3696e9944970111fb439d9c3fd365a80374565f13f2b9c7007d253fc98"),
            ("tokens.txt", 93_939, "d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d"),
        ],
        kind: Kind::Transducer {
            encoder: "encoder.int8.onnx",
            decoder: "decoder.int8.onnx",
            joiner: "joiner.int8.onnx",
            tokens: "tokens.txt",
        },
        recommended: false,
    },
    ModelDef {
        id: "distil-whisper-large-v3.5",
        name: "Distil-Whisper Large v3.5",
        family: "Whisper",
        revision: "2933155a51e982b9ebd9ca3b7fb80fc78162fa64",
        repo: "csukuangfj/sherpa-onnx-whisper-distil-large-v3.5",
        source: "distil-whisper/distil-large-v3.5",
        description: "A distilled Whisper Large: close to its accuracy in English with a much smaller, faster decoder.",
        languages: "English",
        language_choices: &[],
        auto_language: false,
        files: &[
            ("distil-large-v3.5-encoder.int8.onnx", 668_147_593, "c30727100ba2dfbe64f2309a2ec44a5049b005d8a6c0acce49952f635083cbdb"),
            ("distil-large-v3.5-decoder.int8.onnx", 314_871_757, "7cef98c7b5491ba52a520fd61da957a62e6e64c702c6c8aeac8cdfb146cbdb6a"),
            ("distil-large-v3.5-tokens.txt", 816_730, "b34b360dbb493e781e479794586d661700670d65564001f23024971d1f2fa126"),
        ],
        kind: Kind::Whisper {
            encoder: "distil-large-v3.5-encoder.int8.onnx",
            decoder: "distil-large-v3.5-decoder.int8.onnx",
            tokens: "distil-large-v3.5-tokens.txt",
        },
        recommended: false,
    },
    ModelDef {
        id: "whisper-small",
        name: "Whisper Small",
        family: "Whisper",
        revision: "8f3c18b358db4d1f2fc1eae49d75cd20989e4309",
        repo: "csukuangfj/sherpa-onnx-whisper-small",
        source: "openai/whisper-small",
        description: "A lighter multilingual Whisper for older laptops. Good accuracy, modest memory use.",
        languages: "About 100 languages",
        language_choices: WHISPER_LANGS,
        auto_language: true,
        files: &[
            ("small-encoder.int8.onnx", 112_442_483, "4cbe7b22fa9026b843b60a68640c747de05bafb1a11b57edc0e66c232d9f33a9"),
            ("small-decoder.int8.onnx", 262_226_114, "acad50b5c782696e91b55914cc5ab4f756f1532f76e22aa6fc615f39fb69a8ee"),
            ("small-tokens.txt", 816_730, "b34b360dbb493e781e479794586d661700670d65564001f23024971d1f2fa126"),
        ],
        kind: Kind::Whisper {
            encoder: "small-encoder.int8.onnx",
            decoder: "small-decoder.int8.onnx",
            tokens: "small-tokens.txt",
        },
        recommended: false,
    },
    ModelDef {
        id: "qwen3-asr-0.6b",
        name: "Qwen3-ASR 0.6B",
        family: "Qwen",
        revision: "68818b2313fe77bd06f6a7c5068ff3ef59d02b8a",
        repo: "csukuangfj2/sherpa-onnx-qwen3-asr-0.6B-int8-2026-03-25",
        source: "Qwen/Qwen3-ASR-0.6B",
        description: "Alibaba's speech model built on a language model. Covers the most languages after Whisper and handles mixed-language speech; slower than Parakeet.",
        languages: "30 languages and 22 Chinese dialects, detected automatically",
        language_choices: &[],
        auto_language: true,
        files: &[
            ("conv_frontend.onnx", 44_148_281, "d22dc4423e0940e49884e903d2ea2f7e5567c14fc1aed97e4e26d6b8f208ef9e"),
            ("encoder.int8.onnx", 182_491_662, "60748d3e6744a57c9c91e1b17424a6c2990567e8adceb0783940c03ed98fa9d9"),
            ("decoder.int8.onnx", 755_914_231, "4f6885be5959ae26af3089d38ee7972c5fafbeeb1cf8d5e76eab6d8b61ca5771"),
            ("tokenizer/merges.txt", 1_671_853, "8831e4f1a044471340f7c0a83d7bd71306a5b867e95fd870f74d0c5308a904d5"),
            ("tokenizer/tokenizer_config.json", 12_487, "4942d005604266809309cabc9f4e9cb89ce855d59b14681fdc0e1cc62ea26c4c"),
            ("tokenizer/vocab.json", 2_776_833, "ca10d7e9fb3ed18575dd1e277a2579c16d108e32f27439684afa0e10b1440910"),
        ],
        kind: Kind::Qwen3 {
            conv_frontend: "conv_frontend.onnx",
            encoder: "encoder.int8.onnx",
            decoder: "decoder.int8.onnx",
            tokenizer: "tokenizer",
        },
        recommended: false,
    },
    ModelDef {
        id: "cohere-transcribe",
        name: "Cohere Transcribe",
        family: "Cohere",
        revision: "156a470cf08eefe706a0004f3c52d9ee567ca7a0",
        repo: "csukuangfj2/sherpa-onnx-cohere-transcribe-14-lang-int8-2026-04-01",
        source: "CohereLabs/cohere-transcribe-03-2026",
        description: "The most accurate model here in our tests, about a third fewer errors than the next best. A large download, and it uses several gigabytes of memory.",
        languages: "14 languages",
        language_choices: &["en", "fr", "de", "it", "es", "pt", "el", "nl", "pl", "zh", "ja", "ko", "vi", "ar"],
        auto_language: false,
        files: &[
            ("encoder.int8.onnx", 3_090_822, "cf704f8cfa90e3f0a76f9ffc05998bdf00ba9ae983192c14a85a3a5eb008b367"),
            ("encoder.int8.onnx.data", 2_731_503_072, "bcf1b7148c8518ae52df1ad2d2fc2b4e89261ea23e6c874eef1d9f55bcbaa4a3"),
            ("decoder.int8.onnx", 153_250_705, "8372ca6c8ff4db8b916ca3592f5c757a715e691b9edec751ba19b29fc854baf9"),
            ("tokens.txt", 207_437, "013ede043ae2480e3a9205cc34550d9686100cc682bacc90f702facdfbb93035"),
        ],
        kind: Kind::Cohere {
            encoder: "encoder.int8.onnx",
            decoder: "decoder.int8.onnx",
            tokens: "tokens.txt",
        },
        recommended: false,
    },
    ModelDef {
        id: "canary-180m-flash",
        name: "Canary 180M Flash",
        family: "Canary",
        revision: "9077164e0d3dd1d5353743e89ceaa1d3a770838c",
        repo: "csukuangfj/sherpa-onnx-nemo-canary-180m-flash-en-es-de-fr-int8",
        source: "nvidia/canary-180m-flash",
        description: "NVIDIA's compact encoder-decoder. The smallest download, and the second most accurate model in our tests. Four languages.",
        languages: "English, Spanish, German, French",
        language_choices: &["en", "es", "de", "fr"],
        auto_language: false,
        files: &[
            ("encoder.int8.onnx", 132_678_643, "7a75b4e2a5857a6dcc0819503bbe3fad66943db4a3ccf21d3f27c633667d303f"),
            ("decoder.int8.onnx", 74_437_848, "e41a2ab9c0c2fe81a1e8ade5a45fb02a74bc4db7d1f91b89a54a25e2cf79cba2"),
            ("tokens.txt", 53_555, "2dae6fc7815f9640645e0c765522b278ee0cef49b482d91f6913e334628d3e77"),
        ],
        kind: Kind::Canary { encoder: "encoder.int8.onnx", decoder: "decoder.int8.onnx", tokens: "tokens.txt" },
        recommended: false,
    },
    ModelDef {
        id: "sensevoice-small",
        name: "SenseVoice Small",
        family: "SenseVoice",
        revision: "2365baeacb507f821a0c8120fcee3d484dba7a07",
        repo: "csukuangfj/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17",
        source: "FunAudioLLM/SenseVoiceSmall",
        description: "Alibaba's non-autoregressive model. Extremely fast, and the strongest choice here for East Asian languages.",
        languages: "Chinese, Cantonese, English, Japanese, Korean",
        language_choices: &["zh", "yue", "en", "ja", "ko"],
        auto_language: true,
        files: &[("model.int8.onnx", 239_233_841, "c71f0ce00bec95b07744e116345e33d8cbbe08cef896382cf907bf4b51a2cd51"), ("tokens.txt", 315_894, "f449eb28dc567533d7fa59be34e2abca8784f771850c78a47fb731a31429a1dc")],
        kind: Kind::SenseVoice { model: "model.int8.onnx", tokens: "tokens.txt" },
        recommended: false,
    },
    ModelDef {
        id: "moonshine-base",
        name: "Moonshine Base",
        family: "Moonshine",
        revision: "052b0798ad1bf046a140fdd4efcd9426530fa3f5",
        repo: "csukuangfj/sherpa-onnx-moonshine-base-en-int8",
        source: "UsefulSensors/moonshine-base",
        description: "Built for live dictation on small devices. Near-instant on short phrases, low memory use.",
        languages: "English",
        language_choices: &[],
        auto_language: false,
        files: &[
            ("preprocess.onnx", 14_077_290, "ffa630d395c5ccf76f5d4954be5b882df76aaf6491519ec01fd82ea7a3819fb2"),
            ("encode.int8.onnx", 50_311_494, "7e38770f776f2e5583a53b052936005df2ba5c833d7e09c2a5fd796b94bf73e2"),
            ("uncached_decode.int8.onnx", 122_120_451, "c01f4b35093bcac20d352d23a75a539e772964579f9d024a90e5e6f09cae9987"),
            ("cached_decode.int8.onnx", 99_983_837, "2db74e51cedf64a8b1be3c8192e0bb5e4923af0e90bd9e87f8e8771873f8ea03"),
            ("tokens.txt", 436_688, "1165c2aeb9f72f457a83be2d459a09054f27490acd9b41bd43794dfd25e296ea"),
        ],
        kind: Kind::Moonshine {
            preprocessor: "preprocess.onnx",
            encoder: "encode.int8.onnx",
            uncached_decoder: "uncached_decode.int8.onnx",
            cached_decoder: "cached_decode.int8.onnx",
            tokens: "tokens.txt",
        },
        recommended: false,
    },
];

pub fn find(id: &str) -> Option<&'static ModelDef> {
    CATALOG.iter().find(|m| m.id == id)
}

impl ModelDef {
    pub fn size_bytes(&self) -> u64 {
        self.files.iter().map(|f| f.1).sum()
    }

    pub fn dir(&self, models_dir: &Path) -> PathBuf {
        models_dir.join(self.id)
    }

    pub fn is_installed(&self, models_dir: &Path) -> bool {
        let dir = self.dir(models_dir);
        self.files.iter().all(|(name, _, _)| dir.join(name).is_file())
    }

    pub fn file_url(&self, file: &str) -> String {
        format!("{HF_BASE}/{}/resolve/{}/{file}", self.repo, self.revision)
    }

    /// The language to run with, given the user's preference.
    pub fn resolve_language(&self, wanted: &str) -> String {
        if wanted != "auto" && self.language_choices.contains(&wanted) {
            return wanted.to_string();
        }
        if self.auto_language {
            return "auto".to_string();
        }
        self.language_choices.first().copied().unwrap_or("en").to_string()
    }
}

pub fn vad_path(models_dir: &Path) -> PathBuf {
    models_dir.join("_vad").join(VAD_FILE)
}

#[derive(Serialize)]
pub struct ModelInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub family: &'static str,
    pub repo: &'static str,
    pub source: &'static str,
    pub description: &'static str,
    pub languages: &'static str,
    pub language_choices: &'static [&'static str],
    pub auto_language: bool,
    pub size_bytes: u64,
    pub recommended: bool,
    /// For a cloud model: whether an OpenRouter key is there to use it with.
    pub installed: bool,
    pub downloading: bool,
    /// Runs in the cloud, through OpenRouter, instead of on this computer.
    pub cloud: bool,
    /// Cloud models only: who made it, its word error rate in percent, and roughly what an
    /// hour of speech costs in US dollars.
    pub maker: Option<&'static str>,
    pub error_rate: Option<f64>,
    pub dollars_per_hour: Option<f64>,
}

pub fn list(models_dir: &Path, downloading: &HashSet<String>) -> Vec<ModelInfo> {
    CATALOG
        .iter()
        .map(|m| ModelInfo {
            id: m.id,
            name: m.name,
            family: m.family,
            repo: m.repo,
            source: m.source,
            description: m.description,
            languages: m.languages,
            language_choices: m.language_choices,
            auto_language: m.auto_language,
            size_bytes: m.size_bytes(),
            recommended: m.recommended,
            installed: m.is_installed(models_dir),
            downloading: downloading.contains(m.id),
            cloud: false,
            maker: None,
            error_rate: None,
            dollars_per_hour: None,
        })
        .collect()
}

/// The cloud models, which can be used once there is an OpenRouter key.
pub fn cloud_list(has_key: bool) -> Vec<ModelInfo> {
    crate::cloud::CATALOG
        .iter()
        .map(|m| ModelInfo {
            id: m.id,
            name: m.name,
            family: m.maker,
            repo: "",
            source: m.id,
            description: m.description,
            languages: "Many languages, detected automatically",
            language_choices: crate::cloud::LANGUAGES,
            auto_language: true,
            size_bytes: 0,
            recommended: m.recommended,
            installed: has_key,
            downloading: false,
            cloud: true,
            maker: Some(m.maker),
            error_rate: Some(m.error_rate),
            dollars_per_hour: Some(m.dollars_per_hour),
        })
        .collect()
}

/// The local model to use when a cloud model cannot be reached: the first one downloaded,
/// in the order of the catalog, which puts the best first.
pub fn first_installed(models_dir: &Path) -> Option<&'static ModelDef> {
    CATALOG.iter().find(|m| m.is_installed(models_dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_files_listed() {
        let mut seen = HashSet::new();
        for m in CATALOG {
            assert!(seen.insert(m.id), "duplicate id {}", m.id);
            assert!(!m.files.is_empty());
            assert!(m.size_bytes() > 1_000_000);
            assert_eq!(m.revision.len(), 40, "{}: revision must be a full commit hash", m.id);
            for (name, _, sha256) in m.files {
                assert_eq!(sha256.len(), 64, "{}: bad checksum for {name}", m.id);
            }
        }
    }

    #[test]
    fn kind_files_are_in_the_download_list() {
        for m in CATALOG {
            let needed: Vec<&str> = match m.kind {
                Kind::Whisper {
                    encoder,
                    decoder,
                    tokens,
                } => vec![encoder, decoder, tokens],
                Kind::Transducer {
                    encoder,
                    decoder,
                    joiner,
                    tokens,
                } => vec![encoder, decoder, joiner, tokens],
                Kind::Moonshine {
                    preprocessor,
                    encoder,
                    uncached_decoder,
                    cached_decoder,
                    tokens,
                } => {
                    vec![preprocessor, encoder, uncached_decoder, cached_decoder, tokens]
                }
                Kind::SenseVoice { model, tokens } => vec![model, tokens],
                Kind::Canary {
                    encoder,
                    decoder,
                    tokens,
                } => vec![encoder, decoder, tokens],
                Kind::Qwen3 {
                    conv_frontend,
                    encoder,
                    decoder,
                    ..
                } => vec![conv_frontend, encoder, decoder],
                Kind::Cohere {
                    encoder,
                    decoder,
                    tokens,
                } => vec![encoder, decoder, tokens],
            };
            for f in needed {
                assert!(
                    m.files.iter().any(|(name, _, _)| *name == f),
                    "{}: {f} is not downloaded",
                    m.id
                );
            }
        }
    }

    #[test]
    fn language_resolution() {
        let whisper = find("whisper-small").unwrap();
        assert_eq!(whisper.resolve_language("pt"), "pt");
        assert_eq!(whisper.resolve_language("auto"), "auto");
        let canary = find("canary-180m-flash").unwrap();
        assert_eq!(canary.resolve_language("auto"), "en");
        assert_eq!(canary.resolve_language("de"), "de");
        assert_eq!(canary.resolve_language("ja"), "en");
        let moonshine = find("moonshine-base").unwrap();
        assert_eq!(moonshine.resolve_language("fr"), "en");
    }

    #[test]
    fn every_download_is_pinned_and_over_https() {
        for m in CATALOG {
            for (name, size, _) in m.files {
                let url = m.file_url(name);
                assert!(url.starts_with("https://huggingface.co/"), "{url}");
                assert!(
                    url.contains(&format!("/resolve/{}/", m.revision)),
                    "{url} is not pinned to a revision"
                );
                assert!(!url.contains("/resolve/main/"), "{url} follows a moving branch");
                assert!(*size > 0, "{}: {name} has no size", m.id);
            }
            assert!(m.revision.chars().all(|c| c.is_ascii_hexdigit()), "{}", m.id);
        }
        assert_eq!(VAD_REVISION.len(), 40);
        assert_eq!(VAD_SHA256.len(), 64);
    }

    #[test]
    fn checksums_are_lowercase_hex_and_file_names_are_safe() {
        for m in CATALOG {
            let mut names = HashSet::new();
            for (name, _, sha256) in m.files {
                assert!(
                    sha256.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')),
                    "{}: {name}",
                    m.id
                );
                assert!(names.insert(*name), "{}: {name} listed twice", m.id);
                // A file name becomes a path inside the model's folder; it must stay there.
                assert!(!name.contains("..") && !name.starts_with('/') && !name.contains('\\') && !name.contains(':'));
            }
            assert!(
                m.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.'),
                "{}",
                m.id
            );
        }
    }

    #[test]
    fn exactly_one_model_is_recommended_and_it_leads_the_list() {
        assert_eq!(CATALOG.iter().filter(|m| m.recommended).count(), 1);
        assert!(
            CATALOG[0].recommended,
            "the recommended model should be the first choice in the dropdown"
        );
    }

    #[test]
    fn every_model_resolves_any_language_request_to_something_it_supports() {
        for m in CATALOG {
            for wanted in ["auto", "en", "pt", "zh", "xx", ""] {
                let got = m.resolve_language(wanted);
                let ok = (got == "auto" && m.auto_language) || m.language_choices.contains(&got.as_str())
                    // English-only models have no choices at all.
                    || (m.language_choices.is_empty() && got == "en");
                assert!(ok, "{}: asked for {wanted:?}, got {got:?}", m.id);
            }
            if m.language_choices.contains(&"en") {
                assert_eq!(m.resolve_language("en"), "en", "{}", m.id);
            }
        }
    }

    #[test]
    fn descriptions_are_written_for_people() {
        for m in CATALOG {
            assert!(
                m.description.len() >= 40 && m.description.ends_with('.'),
                "{}: {}",
                m.id,
                m.description
            );
            assert!(
                !m.name.is_empty() && !m.languages.is_empty() && m.source.contains('/'),
                "{}",
                m.id
            );
        }
    }

    #[test]
    fn installed_means_every_file_is_present() {
        let dir = crate::test_support::temp_dir("models");
        let model = find("canary-180m-flash").unwrap();
        assert!(!model.is_installed(&dir));
        std::fs::create_dir_all(model.dir(&dir)).unwrap();
        for (i, (name, _, _)) in model.files.iter().enumerate() {
            assert!(!model.is_installed(&dir), "installed with only {i} files");
            std::fs::write(model.dir(&dir).join(name), b"x").unwrap();
        }
        assert!(model.is_installed(&dir));
        // A half-finished download does not count.
        std::fs::remove_file(model.dir(&dir).join(model.files[0].0)).unwrap();
        std::fs::write(model.dir(&dir).join(format!("{}.part", model.files[0].0)), b"x").unwrap();
        assert!(!model.is_installed(&dir));
    }

    #[test]
    fn cloud_models_need_a_key_and_say_what_they_cost() {
        let without = cloud_list(false);
        assert!(!without.is_empty() && without.iter().all(|m| m.cloud && !m.installed && m.size_bytes == 0));
        assert!(cloud_list(true)
            .iter()
            .all(|m| m.installed && m.dollars_per_hour.is_some() && m.error_rate.is_some()));
        let dir = crate::test_support::temp_dir("models");
        assert!(list(&dir, &HashSet::new()).iter().all(|m| !m.cloud));
    }

    #[test]
    fn the_fallback_is_the_best_model_on_disk() {
        let dir = crate::test_support::temp_dir("models");
        assert!(first_installed(&dir).is_none());
        for id in ["whisper-small", "canary-180m-flash"] {
            let model = find(id).unwrap();
            std::fs::create_dir_all(model.dir(&dir)).unwrap();
            for (name, _, _) in model.files {
                std::fs::write(model.dir(&dir).join(name), b"x").unwrap();
            }
        }
        let first = CATALOG.iter().position(|m| m.id == "whisper-small").unwrap();
        let second = CATALOG.iter().position(|m| m.id == "canary-180m-flash").unwrap();
        assert_eq!(first_installed(&dir).unwrap().id, CATALOG[first.min(second)].id);
    }

    #[test]
    fn the_list_reports_downloads_in_progress() {
        let dir = crate::test_support::temp_dir("models");
        let downloading: HashSet<String> = ["whisper-small".to_string()].into();
        let listed = list(&dir, &downloading);
        assert_eq!(
            listed
                .iter()
                .filter(|m| m.downloading)
                .map(|m| m.id)
                .collect::<Vec<_>>(),
            ["whisper-small"]
        );
        assert!(find("no-such-model").is_none());
    }
}
