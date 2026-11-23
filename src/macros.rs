//! The macros, their file, and what a key press sends: everything that doesn't need the game.

use std::collections::VecDeque;

/// How many macros there are, each with its own key in Controls.
pub const SLOTS: usize = 12;
/// How many messages a macro holds.
pub const LINES: usize = 5;
/// The longest chat line or command the game sends (`ChatScreen`'s limit).
pub const MAX_MESSAGE: usize = 256;
pub const MAX_NAME: usize = 32;
/// The longest wait between two messages of a macro.
pub const MAX_DELAY_MS: u32 = 60_000;

/// What a press does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Sends every message, in order, `delay_ms` apart.
    #[default]
    Send,
    /// Opens the chat with the first message typed, to finish and send yourself.
    Type,
    /// Sends the next message each press, back to the first after the last.
    Cycle,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Send, Mode::Type, Mode::Cycle];

    pub fn word(self) -> &'static str {
        match self {
            Mode::Send => "send",
            Mode::Type => "type",
            Mode::Cycle => "cycle",
        }
    }

    pub fn from_word(word: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.word() == word)
    }

    /// The next mode, for the editor's button.
    pub fn next(self) -> Mode {
        let i = Mode::ALL.iter().position(|m| *m == self).unwrap_or(0);
        Mode::ALL[(i + 1) % Mode::ALL.len()]
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Macro {
    pub name: String,
    pub mode: Mode,
    pub delay_ms: u32,
    /// Up to `LINES`; empty ones are skipped.
    pub lines: Vec<String>,
}

impl Macro {
    /// The messages it sends, empty lines left out. Trailing spaces are kept only for typing
    /// into the chat (`/msg Steve ` waits for the rest).
    pub fn messages(&self) -> Vec<&str> {
        self.lines
            .iter()
            .map(|l| if self.mode == Mode::Type { l.as_str() } else { l.trim_end() })
            .filter(|l| !l.trim().is_empty())
            .collect()
    }

    pub fn is_empty(&self) -> bool {
        self.messages().is_empty()
    }
}

/// A message as it may be sent: one line, no control characters or section signs, at most
/// `max`, no leading spaces (trailing ones are kept for typing into the chat).
pub fn clean(text: &str, max: usize) -> String {
    text.chars().filter(|c| !c.is_control() && *c != '\u{a7}').take(max).collect::<String>().trim_start().to_owned()
}

/// The file's text for `macros` (`config/macro_keys.txt`).
pub fn write(macros: &[Macro; SLOTS]) -> String {
    let mut out = String::from(
        "# Macro Keys: edit in game (the Macro Keys editor key, K by default), or here.\n\
         # Each [N] is a macro; mode is send, type or cycle; delay is in milliseconds.\n",
    );
    for (i, m) in macros.iter().enumerate() {
        if m.is_empty() && m.name.is_empty() {
            continue;
        }
        out.push_str(&format!("\n[{}]\nname = {}\nmode = {}\ndelay = {}\n", i + 1, m.name, m.mode.word(), m.delay_ms));
        for line in m.messages() {
            out.push_str(&format!("line = {line}\n"));
        }
    }
    out
}

/// The macros in the file's text. Anything it doesn't understand is skipped.
pub fn read(text: &str) -> [Macro; SLOTS] {
    let mut macros: [Macro; SLOTS] = Default::default();
    let mut at: Option<usize> = None;
    for line in text.lines() {
        let line = line.trim_start().trim_end_matches(['\r', '\n']);
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(n) = line.trim_end().strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            at = n.trim().parse::<usize>().ok().filter(|n| (1..=SLOTS).contains(n)).map(|n| n - 1);
            continue;
        }
        let (Some(i), Some((key, value))) = (at, line.split_once('=')) else { continue };
        // The value as written after `= `, trailing spaces kept for lines.
        let (key, value) = (key.trim(), value.strip_prefix(' ').unwrap_or(value));
        let m = &mut macros[i];
        match key {
            "name" => m.name = clean(value, MAX_NAME).trim_end().to_owned(),
            "mode" => m.mode = Mode::from_word(value.trim()).unwrap_or_default(),
            "delay" => m.delay_ms = value.trim().parse::<u32>().map_or(0, |d| d.min(MAX_DELAY_MS)),
            "line" if m.lines.len() < LINES => {
                let message = clean(value, MAX_MESSAGE);
                if !message.trim().is_empty() {
                    m.lines.push(message);
                }
            }
            _ => {}
        }
    }
    macros
}

/// What the game should do now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Do {
    Send(String),
    OpenChat(String),
}

/// Vanilla's chat spam guard (`ServerGamePacketListenerImpl`): each message adds 20, a tick
/// takes 1 away, and over 200 the player is kicked. Macros stay under `SPAM_LIMIT` and wait.
const SPAM_PER_MESSAGE: f64 = 20.0;
const SPAM_LIMIT: f64 = 160.0;
const TICK_MS: f64 = 50.0;
/// Messages waiting at most, so a held-down key can't pile up an endless queue.
const MAX_QUEUED: usize = 64;

/// Turns key presses into messages, at a pace the server accepts.
#[derive(Default)]
pub struct Runner {
    /// Messages to send, each once `now` reaches its time.
    queue: VecDeque<(u64, String)>,
    /// Each macro's next message in cycle mode.
    cycle: [usize; SLOTS],
    spam: f64,
    last: u64,
}

impl Runner {
    /// The macro in `slot` was pressed at `now` (ms).
    pub fn press(&mut self, slot: usize, m: &Macro, now: u64) -> Option<Do> {
        let messages = m.messages();
        if messages.is_empty() || slot >= SLOTS {
            return None;
        }
        match m.mode {
            Mode::Type => Some(Do::OpenChat(messages[0].to_owned())),
            Mode::Cycle => {
                let i = self.cycle[slot] % messages.len();
                self.cycle[slot] = (i + 1) % messages.len();
                self.enqueue(now, messages[i]);
                None
            }
            Mode::Send => {
                // After whatever is still waiting, so two presses never interleave.
                let start = self.queue.back().map_or(now, |(t, _)| (*t).max(now));
                for (i, msg) in messages.iter().enumerate() {
                    let at = if i == 0 && self.queue.is_empty() { now } else { start + u64::from(m.delay_ms) * (i as u64).max(1) };
                    self.enqueue(at, msg);
                }
                None
            }
        }
    }

    fn enqueue(&mut self, at: u64, msg: &str) {
        if self.queue.len() < MAX_QUEUED {
            self.queue.push_back((at, msg.to_owned()));
        }
    }

    /// The messages to send now: those due, as long as the spam guard allows.
    pub fn due(&mut self, now: u64) -> Vec<Do> {
        let elapsed = now.saturating_sub(self.last) as f64;
        self.last = now;
        self.spam = (self.spam - elapsed / TICK_MS).max(0.0);
        let mut out = Vec::new();
        while let Some((at, _)) = self.queue.front() {
            if *at > now || self.spam + SPAM_PER_MESSAGE > SPAM_LIMIT {
                break;
            }
            let (_, msg) = self.queue.pop_front().unwrap();
            self.spam += SPAM_PER_MESSAGE;
            out.push(Do::Send(msg));
        }
        out
    }

    /// Left the server: nothing waiting is sent anywhere else.
    pub fn clear(&mut self) {
        self.queue.clear();
        self.cycle = [0; SLOTS];
    }

    pub fn waiting(&self) -> usize {
        self.queue.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mac(mode: Mode, delay_ms: u32, lines: &[&str]) -> Macro {
        Macro { name: "m".into(), mode, delay_ms, lines: lines.iter().map(|s| s.to_string()).collect() }
    }

    #[test]
    fn the_file_round_trips() {
        let mut macros: [Macro; SLOTS] = Default::default();
        macros[0] = mac(Mode::Send, 500, &["/home", "/say hi"]);
        macros[4] = mac(Mode::Cycle, 0, &["/gamemode creative", "/gamemode survival"]);
        macros[11] = Macro { name: "Hello".into(), mode: Mode::Type, delay_ms: 0, lines: vec!["Hello ".into()] };
        let back = read(&write(&macros));
        assert_eq!(back[0], macros[0]);
        assert_eq!(back[4], macros[4]);
        assert_eq!(back[11].messages(), ["Hello "], "kept for typing");
        assert!(back[1].is_empty());
    }

    #[test]
    fn a_bad_file_is_read_as_far_as_it_makes_sense() {
        let text = "[0]\nline = no\n[13]\nline = no\n[2]\nmode = fly\ndelay = 999999999\nline = \x07/spawn\u{a7}c\n\
                    line = a\nline = b\nline = c\nline = d\nline = e\nline = f\nnonsense\n";
        let m = read(text);
        assert!(m.iter().enumerate().all(|(i, m)| i == 1 || m.is_empty()));
        assert_eq!(m[1].mode, Mode::Send);
        assert_eq!(m[1].delay_ms, MAX_DELAY_MS);
        assert_eq!(m[1].lines.len(), LINES);
        assert_eq!(m[1].lines[0], "/spawnc");
    }

    #[test]
    fn send_mode_spaces_messages_by_the_delay() {
        let mut r = Runner::default();
        assert_eq!(r.press(0, &mac(Mode::Send, 1000, &["a", " ", "b", "c"]), 0), None);
        assert_eq!(r.due(0), [Do::Send("a".into())]);
        assert!(r.due(999).is_empty());
        assert_eq!(r.due(1000), [Do::Send("b".into())]);
        assert_eq!(r.due(2000), [Do::Send("c".into())]);
        assert_eq!(r.waiting(), 0);
    }

    #[test]
    fn type_mode_opens_the_chat_and_cycle_mode_takes_turns() {
        let mut r = Runner::default();
        assert_eq!(r.press(1, &mac(Mode::Type, 0, &["/msg Steve ", "x"]), 0), Some(Do::OpenChat("/msg Steve ".into())));
        let c = mac(Mode::Cycle, 0, &["one", "two"]);
        let mut sent = Vec::new();
        for t in 0..3 {
            r.press(2, &c, t * 5000);
            sent.extend(r.due(t * 5000));
        }
        assert_eq!(sent, [Do::Send("one".into()), Do::Send("two".into()), Do::Send("one".into())]);
    }

    #[test]
    fn messages_wait_rather_than_trip_the_spam_kick() {
        let mut r = Runner::default();
        let many = mac(Mode::Send, 0, &["a", "b", "c", "d", "e"]);
        for _ in 0..4 {
            r.press(0, &many, 0);
        }
        // 20 messages at once: only as many as stay under the limit go now.
        let now = r.due(0).len();
        assert_eq!(now, (SPAM_LIMIT / SPAM_PER_MESSAGE) as usize);
        // The rest follow as the guard cools down, never over it.
        let mut total = now;
        let mut spam = 0.0f64;
        let mut t = 0;
        while r.waiting() > 0 {
            t += 50;
            let sent = r.due(t).len();
            spam = (spam - 1.0).max(0.0) + sent as f64 * SPAM_PER_MESSAGE;
            total += sent;
            assert!(t < 60_000);
        }
        assert_eq!(total, 20);
        assert!(spam <= 200.0);
    }

    #[test]
    fn leaving_drops_what_waits() {
        let mut r = Runner::default();
        r.press(0, &mac(Mode::Send, 5000, &["a", "b"]), 0);
        r.due(0);
        r.clear();
        assert!(r.due(10_000).is_empty());
    }
}
