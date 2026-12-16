//! Cleans up raw transcripts before they are delivered.

use std::sync::LazyLock;

use regex::{Captures, Regex};

use crate::settings::Settings;

pub fn process(raw: &str, s: &Settings) -> String {
    let mut text = raw.trim().to_string();
    if text.is_empty() {
        return text;
    }

    if s.remove_fillers {
        text = remove_fillers(&text, &s.language);
    }

    if s.voice_commands {
        text = line_breaks(&text);
    }

    for r in &s.replacements {
        text = replace_words(&text, r.from.trim(), &r.to);
    }

    static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[ \t]{2,}").unwrap());
    text = SPACES.replace_all(&text, " ").into_owned();
    if text.trim().is_empty() {
        return String::new();
    }
    // Drop stray spaces at the ends, but keep a line break the speaker asked for: ending a
    // dictation with "new line" should leave the cursor on a new line.
    let text = text.trim_matches([' ', '\t']);

    let mut out = text.to_string();
    if s.trailing_space && !out.ends_with('\n') {
        out.push(' ');
    }
    out
}

/// Drops "um", "uh", "erm" and the like.
///
/// "Um" is also an ordinary word: "a" in Portuguese, "around" in German. It is dropped only
/// where the text is English. The others are words nowhere.
fn remove_fillers(text: &str, language: &str) -> String {
    static FILLER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\b(?:u+h+m*|u+m+|e+r+m+|h+m+)\b(?:[,.]?\s*)").unwrap());
    let english = match language {
        "auto" | "" => looks_english(text),
        code => code == "en",
    };
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    // Set when a sentence lost its first word: "Um, we should go." still starts with a capital.
    let mut capital = false;
    let mut keep = |piece: &str, capital: &mut bool| {
        let mut letters = piece.chars();
        match letters.next() {
            Some(first) if std::mem::take(capital) => {
                out.extend(first.to_uppercase());
                out.push_str(letters.as_str());
            }
            _ => out.push_str(piece),
        }
        let so_far = out.trim_end();
        so_far.is_empty() || so_far.ends_with(['.', '!', '?'])
    };
    for found in FILLER.find_iter(text) {
        let sound = found.as_str().trim_end_matches(|c: char| !c.is_alphabetic());
        // "HM Treasury", "UM" for a university: initials, not hesitation.
        let initials = sound.chars().all(char::is_uppercase);
        if initials || (sound.eq_ignore_ascii_case("um") && !english) {
            continue;
        }
        let starts_sentence = keep(&text[from..found.start()], &mut capital);
        capital |= starts_sentence && sound.starts_with(char::is_uppercase);
        from = found.end();
    }
    keep(&text[from..], &mut capital);
    out
}

/// Whether `text` is English rather than a language where "um" is a word, judging by the small
/// words every sentence is full of. Text without any counts as English only if "um" is set
/// apart the way a hesitation is.
fn looks_english(text: &str) -> bool {
    const ENGLISH: &[&str] = &[
        "the", "and", "is", "are", "was", "were", "to", "of", "i", "you", "it", "that", "this", "we", "they", "he",
        "she", "in", "on", "at", "for", "with", "have", "has", "be", "been", "but", "not", "my", "your", "our", "so",
        "can", "could", "would", "should", "will", "think", "just", "like", "i'm", "it's", "don't", "let's", "what",
        "from", "there", "then", "about", "if", "or", "me", "okay", "yeah", "yes",
    ];
    const OTHERS: &[&str] = &[
        // Portuguese
        "eu", "ele", "ela", "que", "não", "uma", "é", "e", "o", "os", "as", "do", "da", "dos", "das", "de", "em", "no",
        "na", "nos", "nas", "para", "por", "com", "mais", "tem", "tenho", "foi", "são", "está", "ao", "seu", "sua",
        "você", "nós", "isso", "este", "esta", "mas", "se", "ser", // German
        "der", "die", "das", "den", "dem", "ein", "eine", "einen", "und", "ist", "ich", "du", "er", "sie", "wir",
        "ihr", "es", "zu", "zum", "zur", "mit", "auf", "für", "von", "nicht", "auch", "uns", "uhr", "bis", "im", "am",
        "geht", "wird", "war", "sind", "noch", "nach", "bei",
    ];
    let (mut english, mut others) = (0, 0);
    for word in text.split(|c: char| !c.is_alphanumeric() && c != '\'') {
        let word = word.to_lowercase();
        english += ENGLISH.contains(&word.as_str()) as usize;
        others += OTHERS.contains(&word.as_str()) as usize;
    }
    static SET_APART: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(?:^|[,.!?]\s*)um(?:[,.!?]|$)").unwrap());
    match (english, others) {
        (0, 0) => SET_APART.is_match(text),
        _ => english > others,
    }
}

/// Turns the spoken "new line" and "new paragraph" into line breaks.
///
/// People also use the words themselves: "we launched a new line of products". Somebody giving
/// the command pauses around it, which the speech model writes as punctuation. So it counts
/// only next to punctuation, or at the start or end, and never as part of "a new line".
fn line_breaks(text: &str) -> String {
    static COMMAND: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?P<before>[,.;:!?\u{2026}]?)\s*\b(?:new (?P<paragraph>paragraph)|new ?line)\b(?P<after>[,.;:!?\u{2026}]?)\s*")
            .unwrap()
    });
    // Words that make "new line" a thing rather than a command.
    static ORDINARY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)\b(?:an?|the|this|that|each|every|any|no|one|another|per|my|your|his|her|its|our|their|whole|brand|entirely|completely|totally|is|with|of)$",
        )
        .unwrap()
    });
    let mut last_end = 0;
    COMMAND
        .replace_all(text, |found: &Captures| {
            let whole = found.get(0).unwrap();
            let before = !found["before"].is_empty() || whole.start() == last_end;
            let after = !found["after"].is_empty() || whole.end() == text.len();
            let ordinary = !before && ORDINARY.is_match(&text[..whole.start()]);
            if ordinary || !(before || after) {
                return whole.as_str().to_string();
            }
            last_end = whole.end();
            // A comma or full stop around the command only marks the pause.
            let mark = match &found["before"] {
                "," | "." => "",
                mark => mark,
            };
            let line = if found.name("paragraph").is_some() {
                "\n\n"
            } else {
                "\n"
            };
            format!("{mark}{line}")
        })
        .into_owned()
}

/// Whether a letter belongs to a script written without spaces between words.
fn without_spaces(c: char) -> bool {
    matches!(c as u32,
        0x0E00..=0x0EFF      // Thai, Lao
        | 0x1000..=0x109F    // Myanmar
        | 0x1780..=0x17FF    // Khmer
        | 0x3040..=0x30FF    // Hiragana, Katakana
        | 0x3400..=0x9FFF    // Chinese characters
        | 0xF900..=0xFAFF
        | 0x20000..=0x3FFFF)
}

/// Replaces `from`, ignoring capitalization, wherever it stands as a whole word.
fn replace_words(text: &str, from: &str, to: &str) -> String {
    static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\w$").unwrap());
    if from.is_empty() {
        return text.to_string();
    }
    let Ok(wanted) = Regex::new(&format!("(?i){}", regex::escape(from))) else {
        return text.to_string();
    };
    // Whether the word goes on past its edge. Not `\b`: that finds no edge at all beside the
    // signs in "C++" or ".net", nor between two Japanese words.
    let goes_on = |edge: Option<char>, neighbour: Option<char>| {
        !edge.is_some_and(without_spaces)
            && neighbour.is_some_and(|c| !without_spaces(c) && WORD.is_match(c.encode_utf8(&mut [0; 4])))
    };
    let mut out = String::with_capacity(text.len());
    let (mut kept, mut at) = (0, 0);
    while let Some(found) = wanted.find_at(text, at) {
        let (word, before, after) = (found.as_str(), &text[..found.start()], &text[found.end()..]);
        let inside = goes_on(word.chars().next(), before.chars().next_back())
            || goes_on(word.chars().next_back(), after.chars().next());
        if inside {
            at = found.start() + word.chars().next().map_or(1, char::len_utf8);
            continue;
        }
        out.push_str(&text[kept..found.start()]);
        out.push_str(to);
        (kept, at) = (found.end(), found.end());
    }
    out.push_str(&text[kept..]);
    out
}

pub fn word_count(text: &str) -> usize {
    text.split_whitespace().count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Replacement;

    fn base() -> Settings {
        Settings {
            trailing_space: false,
            voice_commands: false,
            remove_fillers: false,
            ..Settings::default()
        }
    }

    #[test]
    fn trims_and_adds_trailing_space() {
        let s = Settings {
            trailing_space: true,
            ..base()
        };
        assert_eq!(process("  Hello there. ", &s), "Hello there. ");
    }

    #[test]
    fn removes_fillers() {
        let s = Settings {
            remove_fillers: true,
            ..base()
        };
        assert_eq!(process("Um, I think, uh, we should go.", &s), "I think, we should go.");
        // Words that merely contain filler letters stay.
        assert_eq!(process("The umbrella hummed.", &s), "The umbrella hummed.");
    }

    #[test]
    fn voice_commands_insert_breaks() {
        let s = Settings {
            voice_commands: true,
            ..base()
        };
        assert_eq!(
            process("First point. New line. Second point.", &s),
            "First point\nSecond point."
        );
        assert_eq!(process("Intro, new paragraph, body", &s), "Intro\n\nbody");
    }

    #[test]
    fn replacements_match_whole_words_ignoring_case() {
        let s = Settings {
            replacements: vec![
                Replacement {
                    from: "my email".into(),
                    to: "me@example.com".into(),
                },
                Replacement {
                    from: "cat".into(),
                    to: "$1 dog".into(),
                },
            ],
            ..base()
        };
        assert_eq!(
            process("Send it to My Email please", &s),
            "Send it to me@example.com please"
        );
        assert_eq!(process("cat concatenate", &s), "$1 dog concatenate");
    }

    #[test]
    fn empty_stays_empty() {
        let s = Settings {
            trailing_space: true,
            remove_fillers: true,
            ..base()
        };
        assert_eq!(process("   ", &s), "");
        assert_eq!(process("Um.", &s), "");
    }

    #[test]
    fn counts_words() {
        assert_eq!(word_count("one two\nthree "), 3);
    }

    #[test]
    fn everything_together_in_a_fixed_order() {
        let s = Settings {
            remove_fillers: true,
            voice_commands: true,
            trailing_space: true,
            replacements: vec![Replacement {
                from: "acme".into(),
                to: "ACME Corp".into(),
            }],
            ..Settings::default()
        };
        assert_eq!(
            process("  Um, tell acme we agree. New paragraph. Uh, send it today.  ", &s),
            "Tell ACME Corp we agree\n\nSend it today. "
        );
    }

    #[test]
    fn a_trailing_space_is_not_added_after_a_line_break() {
        let s = Settings {
            voice_commands: true,
            trailing_space: true,
            ..base()
        };
        // Ending with "new line" leaves the cursor on a new line, with no space after it.
        assert_eq!(process("first line new line", &s), "first line\n");
        assert_eq!(process("done. New paragraph.", &s), "done\n\n");
        // Starting with one works too.
        assert_eq!(process("new line second point", &s), "\nsecond point ");
    }

    #[test]
    fn replacements_handle_punctuation_and_other_scripts() {
        let s = Settings {
            replacements: vec![
                Replacement {
                    from: "c plus plus".into(),
                    to: "C++".into(),
                },
                Replacement {
                    from: "são paulo".into(),
                    to: "São Paulo".into(),
                },
                Replacement {
                    from: "  ".into(),
                    to: "ignored".into(),
                },
                Replacement {
                    from: "bye".into(),
                    to: String::new(),
                },
            ],
            ..base()
        };
        assert_eq!(
            process("I write C Plus Plus in são paulo, bye", &s),
            "I write C++ in São Paulo,"
        );
    }

    #[test]
    fn text_without_anything_to_change_is_left_alone() {
        let s = base();
        for text in ["Hello, world.", "Ünïcödé stays.", "数字 123", "a single\ttab stays"] {
            assert_eq!(process(text, &s), text);
        }
    }

    #[test]
    fn voice_commands_can_be_switched_off() {
        let s = base();
        assert_eq!(process("add a new line here", &s), "add a new line here");
    }

    #[test]
    fn spaces_and_tabs_are_collapsed_but_line_breaks_survive() {
        let s = Settings {
            voice_commands: true,
            ..base()
        };
        assert_eq!(process("one   two\t\tthree, new line four", &s), "one two three\nfour");
    }

    #[test]
    fn new_line_inside_a_sentence_is_just_words() {
        let s = Settings {
            voice_commands: true,
            ..base()
        };
        for text in [
            "We launched a new line of products today.",
            "The newline character is missing.",
            "They opened a new line.",
            "This is our brand new line, and it sells well.",
            "Every new paragraph needs a point.",
            "They introduced new line extensions.",
        ] {
            assert_eq!(process(text, &s), text);
        }
        // With a pause on one side it is a command.
        assert_eq!(
            process("Dear John, new line how are you?", &s),
            "Dear John\nhow are you?"
        );
        assert_eq!(process("How are you new line. Fine.", &s), "How are you\nFine.");
        assert_eq!(process("Are you there? New line. Hello.", &s), "Are you there?\nHello.");
        assert_eq!(process("One. New line. New line. Two.", &s), "One\n\nTwo.");
    }

    #[test]
    fn um_is_kept_where_it_is_a_word() {
        let with = |language: &str, text: &str| {
            let s = Settings {
                remove_fillers: true,
                language: language.into(),
                ..base()
            };
            process(text, &s)
        };
        for text in [
            "Eu tenho um carro e um cachorro.",
            "Wir treffen uns um drei Uhr.",
            "Um carro azul.",
        ] {
            assert_eq!(with("auto", text), text);
        }
        assert_eq!(with("pt", "Um, dois, três."), "Um, dois, três.");
        assert_eq!(with("pt", "Eu, uh, tenho um carro."), "Eu, tenho um carro.");
        assert_eq!(
            with("auto", "so um I was thinking we could um meet"),
            "so I was thinking we could meet"
        );
        assert_eq!(with("en", "um carro"), "carro");
        assert_eq!(
            with("auto", "He works for HM Treasury, hmm, I think."),
            "He works for HM Treasury, I think."
        );
    }

    #[test]
    fn a_sentence_keeps_its_capital_when_it_began_with_a_filler() {
        let s = Settings {
            remove_fillers: true,
            ..base()
        };
        assert_eq!(
            process("Um, we should go. Uh, élan matters.", &s),
            "We should go. Élan matters."
        );
        assert_eq!(process("Um, uh, we should go.", &s), "We should go.");
    }

    #[test]
    fn replacements_find_words_with_signs_and_words_without_spaces() {
        let replace = |from: &str, to: &str, text: &str| {
            let s = Settings {
                replacements: vec![Replacement {
                    from: from.into(),
                    to: to.into(),
                }],
                ..base()
            };
            process(text, &s)
        };
        assert_eq!(
            replace("C++", "C plus plus", "I write c++ every day, C++."),
            "I write C plus plus every day, C plus plus."
        );
        assert_eq!(replace(".net", ".NET", "We use .net here."), "We use .NET here.");
        assert_eq!(
            replace(".net", ".NET", "See example.net or .network."),
            "See example.net or .network."
        );
        assert_eq!(
            replace("東京", "Tokyo", "私は東京に住んでいます"),
            "私はTokyoに住んでいます"
        );
        assert_eq!(replace("abc", "ABC", "私はabcに"), "私はABCに");
        assert_eq!(replace("cat", "dog", "Cat, concat cats cat"), "dog, concat cats dog");
    }
}
