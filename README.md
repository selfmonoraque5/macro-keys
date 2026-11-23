# Macro Keys

Keys that send your chat messages and commands, for [Horizon](https://github.com/horizon-rust/horizon).

- **12 macros**, each with up to **5 lines**: commands (`/home`) or chat messages.
- **Three modes** per macro:
  - **Send all**: every line in order, with a delay you choose between them.
  - **Type in chat**: opens the chat with line 1 typed, for you to finish and send (`/msg Steve `).
  - **One per press**: the next line each press, then back to the first.
- **An in-game editor**: press **K** (rebind it in Controls). Bind each macro's key in
  **Options > Controls > Macro Keys**; modifiers like Ctrl or Shift work too.
- **Safe pacing**: messages wait rather than trip the server's chat spam kick, and anything
  still waiting is dropped when you leave a server or the world changes (another server behind a proxy, or
  another dimension).

The macros are kept in `config/macro_keys.txt` in your game folder, which you can also edit by
hand.

![The editor](screenshots/editor.png)
![A macro](screenshots/macro.png)

## Install

1. Download the `macro_keys-….hmod` file from the [latest release](https://github.com/selfmonoraque5/macro-keys/releases/latest).
2. Put it in the `horizon-native-mods` folder of your game folder, not in `mods`. On Windows that is
   `%APPDATA%\horizon\horizon-native-mods`.
3. In the launcher, open the Mods page and click **Build**.
4. When it says **Up to date**, play.

## Network use

Macro Keys sends only what you put in your macros, as chat messages or commands to the server
you are playing on, when you press their keys. It contacts nothing else.

## Credits

Inspired by [CommandKeys](https://modrinth.com/mod/commandkeys) by TerminalMC (Apache-2.0).
Macro Keys is written anew for Horizon and contains none of its code; it is not affiliated with
CommandKeys.

## License

MIT, see [LICENSE](LICENSE).
