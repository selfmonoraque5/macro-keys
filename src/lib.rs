//! Macro Keys on Horizon's mod API: twelve keys, each sending its own chat messages or
//! commands, set up in an in-game editor. Inspired by CommandKeys (TerminalMC); written anew.
use mod_api::{
    self, ClientHost, ClientLevelUnloadEvent, ClientPlayerLoggingOutEvent, ClientTickPostEvent, ConfigPath, Flow, Hooks,
    KeyConflictContext, KeyRegistration, Registrar, RegistrationContext, ScreenCharTypedPreEvent,
    ScreenKeyPressedPreEvent, ScreenMouseButtonPressedPreEvent, ScreenMouseButtonReleasedPreEvent,
    ScreenMouseDraggedPreEvent, ScreenRenderPostEvent,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard};

mod editor;
pub mod macros;

use editor::{Ask, Editor};
use macros::{Do, Macro, Runner, SLOTS};

pub const ID: &str = "macro_keys";
/// The macros' file, in the game's `config/` folder.
const FILE: &str = "macro_keys.txt";
const EDITOR_KEY: &str = "editor";

/// GLFW modifier bits, for the key names the editor shows.
const SHIFT: u32 = 1;
const CONTROL: u32 = 2;
const ALT: u32 = 4;

#[derive(Default)]
struct State {
    macros: Option<[Macro; SLOTS]>,
    runner: Runner,
    editor: Option<Editor>,
}

fn state() -> MutexGuard<'static, State> {
    static STATE: LazyLock<Mutex<State>> = LazyLock::new(Mutex::default);
    STATE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The editor's Done was pressed: the screen closes on the next tick, where the host may change it.
static CLOSE: AtomicBool = AtomicBool::new(false);

fn slot_key(i: usize) -> String {
    format!("macro_{}", i + 1)
}

/// The macros, read from their file the first time.
fn macros<'a>(host: &dyn ClientHost, s: &'a mut State) -> &'a mut [Macro; SLOTS] {
    s.macros.get_or_insert_with(|| {
        let text = ConfigPath::new(FILE).ok().and_then(|p| host.config_files().read(&p).ok()).unwrap_or_default();
        macros::read(&String::from_utf8_lossy(&text))
    })
}

fn save(host: &dyn ClientHost, macros: &[Macro; SLOTS]) {
    let written = ConfigPath::new(FILE).map_err(|e| format!("{e:?}")).and_then(|p| {
        host.config_files().write(&p, macros::write(macros).as_bytes()).map_err(|e| format!("{e:?}"))
    });
    if let Err(e) = written {
        eprintln!("[macro_keys] couldn't keep the macros: {e}");
    }
}

/// Each macro's key as Controls has it, modifiers first.
fn keys(host: &dyn ClientHost) -> [String; SLOTS] {
    std::array::from_fn(|i| {
        let Some((key, mods)) = host.mod_key(ID, &slot_key(i)) else { return editor::key_name("") };
        let mut name = String::new();
        if key != "key.keyboard.unknown" {
            for (bit, word) in [(CONTROL, "Ctrl+"), (SHIFT, "Shift+"), (ALT, "Alt+")] {
                if mods.bits & bit != 0 {
                    name.push_str(word);
                }
            }
        }
        name + &editor::key_name(&key)
    })
}

fn ours(host: &dyn ClientHost) -> bool {
    host.mod_screen() == Some(ID)
}

fn screen_size(rect: [f32; 4]) -> [f32; 2] {
    [rect[2].max(1.0), rect[3].max(1.0)]
}

#[derive(Default)]
struct MacroKeys;

#[mod_api::horizon_mod]
impl Hooks for MacroKeys {
    /// Twelve macro keys (none bound at first) and the editor's key, under Macro Keys in Controls.
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        for i in 0..SLOTS {
            let id = slot_key(i);
            let k = KeyRegistration::new(&id, "key.keyboard.unknown").context(KeyConflictContext::InGame);
            r.register_key_mapping(k.label(&format!("{ID}.key.{id}")));
        }
        let k = KeyRegistration::new(EDITOR_KEY, "key.keyboard.k").context(KeyConflictContext::InGame);
        r.register_key_mapping(k.label(&format!("{ID}.key.{EDITOR_KEY}")));
    }

    /// Each tick: the keys pressed since the last, and the messages now due.
    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        if !host.on(ID) {
            return;
        }
        if CLOSE.swap(false, Ordering::Relaxed) {
            host.mod_screen_close(ID);
        }
        let mut s = state();
        let now = host.millis();
        if host.consume_click(ID, EDITOR_KEY) && host.mod_screen_open(ID) {
            let list = macros(&*host, &mut s).clone();
            // Laid out for the screen's size when it is first drawn.
            s.editor = Some(Editor::new(&list, &keys(&*host), [0.0, 0.0]));
            return;
        }
        let mut todo = Vec::new();
        for i in 0..SLOTS {
            while host.consume_click(ID, &slot_key(i)) {
                let m = macros(&*host, &mut s)[i].clone();
                todo.extend(s.runner.press(i, &m, now));
            }
        }
        todo.extend(s.runner.due(now));
        drop(s);
        for d in todo {
            let sent = match &d {
                Do::Send(msg) => host.send_chat(msg),
                Do::OpenChat(text) => host.open_chat(text),
            };
            if let Err(e) = sent {
                eprintln!("[macro_keys] {e}");
            }
        }
    }

    /// Nothing waiting is sent to the next server.
    fn client_player_logging_out(&self, _: &mut dyn ClientHost, _: &mut ClientPlayerLoggingOutEvent) {
        state().runner.clear();
    }

    /// Nor to another world: a proxy moving the player to another backend unloads the level
    /// without logging out (a dimension change also does, and stops a macro there too).
    fn client_level_unload(&self, _: &mut dyn ClientHost, _: &mut ClientLevelUnloadEvent<'_>) {
        state().runner.clear();
    }

    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        if !ours(host) {
            return;
        }
        let mut s = state();
        let keys = keys(host);
        let size = screen_size(event.screen.rect);
        let State { macros: list, editor, .. } = &mut *s;
        let (Some(list), Some(editor)) = (list.as_mut(), editor.as_mut()) else { return };
        editor.resize(size, list, &keys);
        editor.draw(&mut *event.draw, host, event.screen.mouse, &keys);
    }

    fn screen_mouse_button_pressed_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
        if !ours(host) {
            return Flow::Continue;
        }
        let keys = keys(host);
        let mut s = state();
        let State { macros: list, editor, .. } = &mut *s;
        let (Some(list), Some(editor)) = (list.as_mut(), editor.as_mut()) else { return Flow::Continue };
        let (handled, ask) = editor.press(host, event.screen.mouse, event.button, event.modifiers, list, &keys);
        act(host, ask, list);
        if handled { Flow::Cancel } else { Flow::Continue }
    }

    fn screen_mouse_button_released_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseButtonReleasedPreEvent<'_>) -> Flow {
        if !ours(host) {
            return Flow::Continue;
        }
        let handled = state().editor.as_mut().is_some_and(|e| e.release(event.button));
        if handled { Flow::Cancel } else { Flow::Continue }
    }

    fn screen_mouse_dragged_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseDraggedPreEvent<'_>) -> Flow {
        if !ours(host) {
            return Flow::Continue;
        }
        let handled = state().editor.as_mut().is_some_and(|e| e.drag(host, event.screen.mouse, event.button));
        if handled { Flow::Cancel } else { Flow::Continue }
    }

    fn screen_key_pressed_pre(&self, host: &dyn ClientHost, event: &mut ScreenKeyPressedPreEvent<'_>) -> Flow {
        if !ours(host) {
            return Flow::Continue;
        }
        let keys = keys(host);
        let mut s = state();
        let State { macros: list, editor, .. } = &mut *s;
        let (Some(list), Some(editor)) = (list.as_mut(), editor.as_mut()) else { return Flow::Continue };
        let (handled, ask) = editor.key(host, event.key, event.modifiers, list, &keys);
        act(host, ask, list);
        // Escape on the list closes the screen as usual: the macros were kept on each page left.
        if handled { Flow::Cancel } else { Flow::Continue }
    }

    fn screen_char_typed_pre(&self, host: &dyn ClientHost, event: &mut ScreenCharTypedPreEvent<'_>) -> Flow {
        if !ours(host) {
            return Flow::Continue;
        }
        let handled = state().editor.as_mut().is_some_and(|e| e.char(host, event.c));
        if handled { Flow::Cancel } else { Flow::Continue }
    }
}

/// Carries out what the editor asked for.
fn act(host: &dyn ClientHost, ask: Ask, list: &[Macro; SLOTS]) {
    match ask {
        Ask::Nothing => {}
        Ask::Save => save(host, list),
        Ask::Close => {
            save(host, list);
            CLOSE.store(true, Ordering::Relaxed);
        }
    }
}
