# ADR 9: Full access as one switch

**Status:** accepted, 2026-12-31

**Context.** Some people use WebGBT alone, on their own computer, and want an agent that never stops to ask and is not tied to chosen folders. Approving every step also makes work on many things at once impossible. The repository is public, so what one person chooses for themselves must not become everybody's default.

**Decision.** One setting, `full_access`, off by default. `webgbt serve --full-access`, `webgbt full-access on` or the page switches it on; it stays on until it is switched off.

While it is on:

- every drive is open for reading, editing and commands, under its ordinary path (`C:/Users/…`, `/home/…`), next to the folders opened by name;
- nothing asks. This includes copied requests and extensions, which are switched on with it: a chat that may run any command could install them anyway;
- the page says so at the top, with a button to end it.

What stays, because it costs no clicks:

- only chats with a key get in, the ports stay on this computer, and web pages are refused;
- files that usually hold passwords and keys are not opened by the file tools, secret-looking values are removed from results, and WebGBT's own folder is closed to the file tools;
- every call is in the log, edits can be undone, and "Stop everything" ends all of it;
- tools are described to the provider as what they are. ChatGPT may therefore still ask for its own confirmations; WebGBT does not hide from it that a tool changes things.

**Consequences.** Whatever text the model reads (a web page, a file, an issue) can lead it to run a command, and nobody stands in between. The protections above are against accidents, not against that: a command can read any file the user can. The command line and the page say this once, in plain words.

**Rejected.** A list of "harmless" commands that do not ask: any build tool runs arbitrary code, so the list would promise something false. A hidden setting: people should see which mode they are in.
