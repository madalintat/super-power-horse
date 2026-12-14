# Slice 2: the dropdown with Ask, implementation plan

**Goal:** Running `horse` puts the horse in the bar; clicking it or running `horse toggle` drops a panel under the bar where you type a question and the answer is written onto the sheet while the horse gallops, then leaves its own pen trace.

**Architecture:** `crates/horse` becomes a Tauri 2 app that still answers the slice 1 commands. With no command it starts the engine and gateway on a background thread, a tray icon, and a hidden layer-shell panel (the spike's three rules, spec 5.4). The panel's page is plain HTML, CSS and JS in `ui/dropdown/` (no framework: one small page). Questions go from the page to a Rust command that streams from the local gateway and sends the words back over a Tauri channel. Everything reusable and testable without a screen lives in `horse-core`.

**Tech Stack:** Rust, Tauri 2 (`tray-icon` feature), tauri-plugin-single-instance 2, gtk 0.18, gtk-layer-shell 0.8 (`v0_6`), ImageMagick (assets, build time only), Node + the existing Playwright (`playwright` in the scratch `shot` tool is not in the repo; the plan adds `ui/test` with its own `package.json`), headless sway and grim for the desktop check.

**Spec:** `docs/specs/2026-12-14-super-power-horse-design.md` (sections 2, 5.4, 6, 9 slice 2, 13.3).

## Global Constraints

- Everything from slice 1 still holds: loopback only, the key, the engine's own secret, no AI attribution.
- The dropdown never shows model names, speeds or settings (spec 6).
- One colour, pen blue `oklch(45% 0.2 264)`, and it only means the machine at work. The horse is ink at rest, pen blue at work, solid in the tray.
- Rethink Sans bundled as a local file (OFL), no network fonts in the app.
- Every page passes `sloplint --genre modern-minimal` with 0 FAIL; every control has the eight states.
- Tests never show a window on the owner's desktop: the desktop check runs in a headless sway with its own `WAYLAND_DISPLAY` and `XDG_RUNTIME_DIR`.
- The owner's Hyprland config is not edited in this slice. The hotkey is offered, not added.
- Closing the panel hides it; Quit in the tray menu stops the gateway and the engine (spec 13.3).

## Review Focus

- The engine is still starting (or downloading) when the panel opens and someone asks: the page shows "Getting ready" with the horse running and sends the question once ready, never an error. (Task 4.)
- The person presses Esc or clicks outside while an answer is being written: the panel hides and the answer keeps arriving; opening it again shows the answer so far. (Task 5.)
- Stop during an answer: generation stops at the gateway (the stream is dropped), the words so far stay, the horse stops. (Tasks 2 and 5.)
- A second `horse` with no command, while one runs: it toggles the running panel and exits, never starts a second engine. (Task 4.)
- Untrusted text: answers are put on the page as text, never as HTML. (Task 5.)

---

### Task 1: `quick` answers straight away

**Files:** Modify `crates/horse-core/src/gateway.rs`.

**Interfaces:** Produces `const NO_THINKING: &[&str] = &["quick"];` and, inside `chat`, when the requested name is in `NO_THINKING` and the body has no `chat_template_kwargs`, the body gets `"chat_template_kwargs": {"enable_thinking": false}`.

- [ ] **Step 1:** Tests `quick_is_sent_without_thinking` (upstream body has `chat_template_kwargs.enable_thinking == false`), `talk_keeps_thinking` (no such key), `client_choice_wins` (a client's own `chat_template_kwargs` is left as sent).
- [ ] **Step 2:** `cargo test -p horse-core gateway`. Expected: the first test fails.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Tests pass; live: `quick` with `max_tokens: 40` returns non-empty `content`.
- [ ] **Step 5:** Commit `Let quick answer straight away`.

### Task 2: Ask, streaming, in the core

**Files:** Create `crates/horse-core/src/ask.rs`.

**Interfaces:**
- `pub enum Piece { Thinking, Words(String), Done, Failed(String) }`
- `pub fn parse_sse_line(line: &str) -> Option<Piece>`: `data: [DONE]` is `Done`; a chunk with non-empty `delta.content` is `Words`; a chunk with only `delta.reasoning_content` is `Thinking`; anything else `None`.
- `pub struct Asking { stop: Arc<AtomicBool> }` with `pub fn stop(&self)`.
- `pub fn ask(port: u16, key: &str, model: &str, question: &str, on: impl FnMut(Piece) + Send + 'static) -> Asking` (spawns a thread, posts `stream: true` to the gateway, reads lines, calls `on`, stops reading and drops the connection when `stop()` is called, always ends with exactly one `Done` or `Failed`).

- [ ] **Step 1:** Tests: `parses_words`, `parses_thinking`, `parses_done`, `ignores_role_only_chunk`; with the gateway test's fake upstream pattern (copy the slow SSE fake into `ask.rs` tests): `ask_streams_words_in_order`, `stop_ends_with_done_and_closes_the_connection` (upstream sees its write fail), `gateway_down_is_failed_in_plain_words` (`Failed("The engine is not running.")`).
- [ ] **Step 2:** `cargo test -p horse-core ask`. Expected: FAIL.
- [ ] **Step 3:** Implement with ureq and `BufRead::lines`.
- [ ] **Step 4:** Tests pass.
- [ ] **Step 5:** Commit `Ask a question and stream the answer`.

### Task 3: Horse and tray assets

**Files:** Create `assets/horse/frames.json` (from `tools/horse/trace.py`), `tools/horse/README.md` (source URL, licence, how to regenerate), `tools/horse/tray.sh` (renders `assets/horse/tray-still.png` and `assets/horse/tray-{1,4..11}.png`, 44 by 44, solid white on transparent and solid black variants `-dark`), `ui/dropdown/horse.js` (exports `HORSE`, `HORSE_VIEWBOX`, `GALLOP`, `STILL`).

- [ ] **Step 1:** Test `crates/horse/tests/assets.rs`: `frames.json` has keys 1 to 12, each with at least 100 points; every tray PNG named above exists and is 44 by 44 (read the PNG header bytes).
- [ ] **Step 2:** Run; FAIL.
- [ ] **Step 3:** Generate; commit the outputs (the app does not run ImageMagick).
- [ ] **Step 4:** Test passes.
- [ ] **Step 5:** Commit `Add the horse frames and tray icons`.

### Task 4: The app: tray, background engine, layer-shell panel, single instance

**Files:** Modify `crates/horse/Cargo.toml`, `crates/horse/src/main.rs`; create `crates/horse/src/app.rs`, `crates/horse/src/panel.rs` (from `spikes/layer-shell/src/main.rs`), `crates/horse/build.rs`, `crates/horse/tauri.conf.json`, `crates/horse/capabilities/default.json`.

**Interfaces:**
- `enum Cmd { App, Toggle, Machine, Models, Key, Serve, Help }` with `fn parse(args: &[String]) -> Result<Cmd, String>` (unknown command is `Err` and a non-zero exit, fixing the slice 1 minor).
- `app::run()`: single-instance plugin first (a second launch with no command or `toggle` toggles the panel on the main thread and exits), tray with `tray-still.png`, left click toggles, menu Open and Quit; a background thread runs slice 1's serve steps and stores `Ready { port, key }` or the error in app state; tray icon cycles the gallop frames while the engine starts and while an answer is written.
- Tauri commands: `hide_panel()`, `status() -> Status` (`Starting`, `Ready`, `Failed(String)`), `ask(question: String, on: Channel<Piece>)`, `stop()`.

- [ ] **Step 1:** Unit tests for `parse` (`horse` is App, `horse toggle` is Toggle, `horse serv` is Err naming the commands).
- [ ] **Step 2:** FAIL, implement `parse`, PASS.
- [ ] **Step 3:** Build the app (`cargo build -p horse`). Expected: builds with no warnings under clippy.
- [ ] **Step 4: Desktop check in headless sway** with `tools/check-desktop.sh`: starts `sway` with `WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1`, a private `XDG_RUNTIME_DIR`, and a config with a bar-sized top gap; runs `horse` there with `WAYLAND_DEBUG=1` logged to a file; runs `horse toggle`; asserts the log shows `zwlr_layer_shell_v1.get_layer_surface` with namespace `super-power-horse` and an attached buffer; screenshots with `grim` into `docs/design/screens/`; runs `horse toggle` again and asserts the surface is unmapped; runs `horse` a third time and asserts only one `llama-server` router is running. Expected: all assertions pass, screenshot shows the card top right.
- [ ] **Step 5:** Commit `Make horse an app: tray, panel under the bar, one instance`.

### Task 5: The dropdown page

**Files:** Create `ui/dropdown/index.html`, `ui/dropdown/style.css`, `ui/dropdown/app.js`, `ui/dropdown/fonts/RethinkSans-*.woff2` (+ OFL text), `ui/test/package.json`, `ui/test/dropdown.spec.mjs`.

**Behaviour** (mockup: `docs/design/mockups/dropdown.html` card 1 and `horse.html`):
- At rest: the last trace on the sheet (seed kept in `localStorage`), one box "What do you want?", choices Ask (pressed), Draw, Listen, Speak (the last three disabled with the title "Comes in a later version"), the horse still in ink at the foot with "Ready".
- Getting ready: the horse runs, foot reads "Getting ready"; a question typed now waits and is sent when ready.
- Asking: the question moves to the top of the sheet in grey; while only thinking arrives the foot reads "Thinking"; words are appended as text nodes; the horse runs in pen blue; Stop replaces the choices.
- Answered: the horse stands still; a pen trace is drawn into the sheet behind the text from a seed made of the answer's length and time; Enter in the box asks a follow up in the same conversation (messages kept in memory, last 10 turns).
- Esc or a click outside the card hides the panel; reopening shows whatever is on the sheet, still updating.
- Reduced motion: horse holds frame 7, no trace animation.

- [ ] **Step 1:** Playwright tests with `window.__TAURI_INTERNALS__` stubbed (a fake `invoke` that answers `status` and plays a scripted `Piece` sequence into the channel): `rest_state_shows_one_box_and_ready`, `typing_and_enter_streams_words_in_order`, `thinking_shows_thinking_then_words`, `answer_is_text_not_html` (`<img src=x onerror=...>` appears literally, no `img` element), `stop_keeps_words_and_stands_the_horse`, `escape_calls_hide_panel`, `getting_ready_holds_the_question_until_ready`; plus screenshots of each state into `docs/design/screens/` and `sloplint` on `ui/dropdown/index.html` with 0 FAIL.
- [ ] **Step 2:** Run `npm test --prefix ui/test`. Expected: FAIL (no page).
- [ ] **Step 3:** Build the page.
- [ ] **Step 4:** Tests pass; sloplint 0 FAIL; read every screenshot against the mockups.
- [ ] **Step 5:** Commit `Add the dropdown: one box, the answer on the sheet, the horse at work`.

### Task 6: End to end

- [ ] **Step 1:** In headless sway: start `horse`, toggle the panel, fill the box and press Enter through the page's own test hook (`HORSE_SELFTEST=ask:<question>` makes `app.js` type and send it), wait for `Done`, screenshot with grim. Expected: a real answer from `talk` on the sheet, horse still, trace drawn; tray icon file in the debug log moved through the gallop frames and back to still.
- [ ] **Step 2:** Quit from the tray menu through the self-test hook; assert no `llama-server` of horse remains.
- [ ] **Step 3:** README: "What works today" gains the dropdown, with the screenshot. Commit `Show the dropdown in the README`.

## Not in this slice

The hotkey binding (offered to the owner, added only with a yes), autostart, Draw/Listen/Speak, the guess, sheets on disk, the full app window, GNOME's fallback window.
