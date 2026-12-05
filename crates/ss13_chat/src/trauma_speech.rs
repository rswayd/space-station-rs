//! What brain traumas do to speech (tg `/datum/brain_trauma` `handle_speech` and
//! `handle_hearing`): the game keeps [`TraumaSpeech`] on a body from its brain's traumas; the say
//! path rewrites what the body says ([`TraumaSpeech::speak`]) and, per hearer, what it hears
//! ([`TraumaSpeech::hear`]).

use std::ops::Range;

use bevy::prelude::*;
use ss13_shared::chat::{ChatMessage, ChatSegment, Span};

use crate::common_words::COMMON_WORDS;

/// The speech side of a body's brain traumas.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct TraumaSpeech {
    /// `/datum/brain_trauma/mild/expressive_aphasia`.
    pub expressive_aphasia: bool,
    /// `/datum/brain_trauma/hypnosis`: the phrase, highlighted where heard.
    pub hypnophrase: Option<String>,
    /// `/datum/brain_trauma/severe/hypnotic_trigger`: each phrase heard is masked.
    pub triggers: Vec<String>,
    /// `/datum/brain_trauma/mild/mind_echo`.
    pub echo: Option<MindEcho>,
}

/// `/datum/brain_trauma/mild/mind_echo` `hear_dejavu`, `speak_dejavu`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MindEcho {
    pub heard: Vec<String>,
    pub spoken: Vec<String>,
}

/// What a hypnotic trigger is heard as (`span_hypnophrase("*********")`).
pub const TRIGGER_MASK: &str = "*********";

fn pick_index(len: usize, roll: &mut impl FnMut() -> f32) -> usize {
    ((roll() / 100.0 * len as f32) as usize).min(len.saturating_sub(1))
}

/// The `dejavu` bookkeeping of `handle_speech`/`handle_hearing`: from 5 remembered lines, 25%
/// one of them (taken out) comes back instead; else the line is remembered (past 15, half the
/// time in place of the oldest).
fn echo(memory: &mut Vec<String>, line: &str, roll: &mut impl FnMut() -> f32) -> Option<String> {
    if memory.len() >= 5 && roll() < 25.0 {
        let i = pick_index(memory.len(), roll);
        return Some(memory.remove(i));
    }
    if memory.len() >= 15 {
        if roll() < 50.0 {
            memory.remove(0);
            memory.push(line.to_owned());
        }
    } else {
        memory.push(line.to_owned());
    }
    None
}

impl TraumaSpeech {
    /// Nothing to do: the game removes the component.
    pub fn is_empty(&self) -> bool {
        !self.expressive_aphasia
            && self.hypnophrase.is_none()
            && self.triggers.is_empty()
            && self.echo.is_none()
    }

    /// `handle_speech` of the traumas (`COMSIG_MOB_SAY`): what the body says of `message`.
    pub fn speak(&mut self, message: String, mut roll: impl FnMut() -> f32) -> String {
        let mut message = message;
        if let Some(echo_state) = &mut self.echo
            && let Some(old) = echo(&mut echo_state.spoken, &message, &mut roll)
        {
            message = old;
        }
        if self.expressive_aphasia {
            message = expressive_aphasia(&message, &mut roll);
        }
        message
    }

    /// `handle_hearing` of the traumas: the hearer's own copy of `message`, whose heard words
    /// are the segment `text`; `None` when it hears it as everyone does. Not called for the
    /// body's own speech.
    pub fn hear(
        &mut self,
        message: &ChatMessage,
        text: &str,
        mut roll: impl FnMut() -> f32,
    ) -> Option<ChatMessage> {
        let index = message.segments.iter().position(|s| s.text == text)?;
        let mut heard = text.to_owned();
        let mut changed = false;
        if let Some(echo_state) = &mut self.echo
            && let Some(old) = echo(&mut echo_state.heard, text, &mut roll)
        {
            heard = old;
            changed = true;
        }
        // (range, masked).
        let mut marks: Vec<(Range<usize>, bool)> = Vec::new();
        for trigger in &self.triggers {
            marks.extend(find_phrase(&heard, trigger).into_iter().map(|r| (r, true)));
        }
        if let Some(phrase) = &self.hypnophrase {
            for range in find_phrase(&heard, phrase) {
                if !marks
                    .iter()
                    .any(|(r, _)| r.start < range.end && range.start < r.end)
                {
                    marks.push((range, false));
                }
            }
        }
        if marks.is_empty() && !changed {
            return None;
        }
        marks.sort_by_key(|(r, _)| r.start);
        let original = &message.segments[index];
        let mut pieces = Vec::new();
        let mut from = 0;
        for (range, masked) in marks {
            if range.start < from {
                continue;
            }
            if from < range.start {
                pieces.push(
                    ChatSegment::new(original.span, &heard[from..range.start])
                        .with_also(original.also),
                );
            }
            let shown = if masked {
                TRIGGER_MASK
            } else {
                &heard[range.clone()]
            };
            pieces.push(ChatSegment::new(Span::Hypnophrase, shown));
            from = range.end;
        }
        if from < heard.len() || pieces.is_empty() {
            pieces.push(ChatSegment::new(original.span, &heard[from..]).with_also(original.also));
        }
        let mut copy = message.clone();
        let tail = copy.segments.split_off(index + 1);
        copy.segments.truncate(index);
        copy.segments.extend(pieces);
        copy.segments.extend(tail);
        Some(copy)
    }
}

fn word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The byte ranges of `phrase` in `text`, ignoring case, as a whole word (tg's
/// `regex("(\\b[REGEX_QUOTE(phrase)]\\b)", "ig")`).
pub fn find_phrase(text: &str, phrase: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let (Some(first), Some(last)) = (phrase.chars().next(), phrase.chars().last()) else {
        return found;
    };
    let mut prev: Option<char> = None;
    let mut at = 0;
    while at < text.len() {
        let boundary_before = !word_char(first) || prev.is_none_or(|p| !word_char(p));
        if boundary_before && let Some(len) = match_ci(&text[at..], phrase) {
            let next = text[at + len..].chars().next();
            if !word_char(last) || next.is_none_or(|n| !word_char(n)) {
                found.push(at..at + len);
                prev = text[..at + len].chars().last();
                at += len;
                continue;
            }
        }
        let c = text[at..].chars().next().unwrap_or(' ');
        prev = Some(c);
        at += c.len_utf8();
    }
    found
}

/// The byte length of `word` at the start of `text`, compared ignoring case.
fn match_ci(text: &str, word: &str) -> Option<usize> {
    let mut chars = text.char_indices();
    for w in word.chars() {
        let (_, c) = chars.next()?;
        if !c.to_lowercase().eq(w.to_lowercase()) {
            return None;
        }
    }
    Some(chars.next().map_or(text.len(), |(i, _)| i))
}

/// `/datum/brain_trauma/mild/expressive_aphasia/handle_speech`: words not among the most common
/// (English) ones lose half their letters, shuffled; in a message of more than two words such a
/// word may instead end it with "uh" or "erm" (30%).
pub fn expressive_aphasia(message: &str, roll: &mut impl FnMut() -> f32) -> String {
    let words: Vec<&str> = message.split(' ').collect();
    let mut said: Vec<String> = Vec::with_capacity(words.len());
    for word in &words {
        let (word, suffix) = match word.char_indices().last() {
            Some((i, c)) if matches!(c, '.' | ',' | ';' | '!' | ':' | '?') => {
                (&word[..i], &word[i..])
            }
            _ => (*word, ""),
        };
        if COMMON_WORDS
            .binary_search(&word.to_lowercase().as_str())
            .is_ok()
        {
            said.push(format!("{word}{suffix}"));
            continue;
        }
        if roll() < 30.0 && words.len() > 2 {
            said.push(if roll() < 50.0 { "uh" } else { "erm" }.to_owned());
            break;
        }
        let mut chars: Vec<char> = word.chars().collect();
        // DM `round(len * 0.5, 1)`: halves round up.
        chars.truncate((chars.len() as f32 * 0.5).round() as usize);
        for i in (1..chars.len()).rev() {
            let j = pick_index(i + 1, roll);
            chars.swap(i, j);
        }
        said.push(format!("{}{suffix}", chars.into_iter().collect::<String>()));
    }
    said.join(" ").trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rolls(values: &[f32]) -> impl FnMut() -> f32 + '_ {
        let mut i = 0;
        move || {
            let v = values[i % values.len()];
            i += 1;
            v
        }
    }

    #[test]
    fn common_words_survive_expressive_aphasia() {
        let mut roll = rolls(&[99.0]);
        assert_eq!(
            expressive_aphasia("I can see you.", &mut roll),
            "I can see you."
        );
        // An uncommon word loses half its letters (rounded up).
        let said = expressive_aphasia("go supermatter", &mut roll);
        let (go, rest) = said.split_once(' ').unwrap();
        assert_eq!(go, "go");
        assert_eq!(rest.chars().count(), 6);
        // In a longer message it may end the message instead.
        let mut roll = rolls(&[10.0, 10.0]);
        assert_eq!(
            expressive_aphasia("go to supermatter now", &mut roll),
            "go to uh"
        );
    }

    #[test]
    fn phrases_are_found_as_whole_words_ignoring_case() {
        assert_eq!(
            find_phrase("Слава Нанотрейзен!", "нанотрейзен"),
            vec![11..33]
        );
        assert!(find_phrase("Nanotrasens", "nanotrasen").is_empty());
        assert_eq!(find_phrase("a b a", "a"), vec![0..1, 4..5]);
    }

    #[test]
    fn a_trigger_is_masked_and_the_hypnophrase_highlighted() {
        let mut speech = TraumaSpeech {
            hypnophrase: Some("obey".into()),
            triggers: vec!["banana".into()],
            ..default()
        };
        let message = ChatMessage {
            channel: ss13_shared::chat::ChatChannel::Local,
            segments: vec![
                ChatSegment::new(Span::Name, "Bob"),
                ChatSegment::new(Span::Say, "obey the banana"),
            ],
        };
        let heard = speech
            .hear(&message, "obey the banana", || 0.0)
            .expect("rewritten");
        let texts: Vec<(&str, Span)> = heard
            .segments
            .iter()
            .map(|s| (s.text.as_str(), s.span))
            .collect();
        assert_eq!(
            texts,
            vec![
                ("Bob", Span::Name),
                ("obey", Span::Hypnophrase),
                (" the ", Span::Say),
                (TRIGGER_MASK, Span::Hypnophrase),
            ]
        );
        assert!(speech.hear(&message, "nothing here", || 0.0).is_none());
    }

    #[test]
    fn the_mind_echoes_old_lines() {
        let mut speech = TraumaSpeech {
            echo: Some(MindEcho::default()),
            ..default()
        };
        for i in 0..5 {
            assert_eq!(
                speech.speak(format!("line {i}"), || 99.0),
                format!("line {i}")
            );
        }
        // From five lines, a quarter of the time an old one comes back instead.
        let said = speech.speak("new".into(), || 0.0);
        assert_eq!(said, "line 0");
        assert_eq!(speech.echo.as_ref().unwrap().spoken.len(), 4);
    }
}
