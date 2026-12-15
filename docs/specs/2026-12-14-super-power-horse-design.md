# Super Power Horse: every kind of AI, running on your own computer

Name: Super Power Horse (chosen by the owner, 2026-12-14). Short form in text: Horse. Command: `horse`. Crates: `horse-core`, `horse`. The look keeps its own name, Plotter (section 6).

Status: design, for approval. Mockups: `docs/design/mockups/dropdown.html` and `docs/design/mockups/app.html` (screenshots beside them).

## 1. Intent

One app that lets anyone run every kind of AI model on their own computer: talk, read pictures, turn recordings into words, read text aloud, draw and edit pictures, and later video. Everything runs locally and offline. It is to local AI what llama.app is to chat, but for every model type and for people who do not know what a model, a quant or VRAM is.

Why it matters: a normal laptop can already do all of this privately (proven on this laptop on 2026-12-14: chat at 39 words a second, a 2-minute recording transcribed in 2 seconds, a 1024 by 768 picture in 80 seconds, on a 4 GB graphics card). Nobody has made that feel effortless. The existing apps lose people on jargon, hidden downloads and too many options (research notes, section 11).

The owner's words for the bar: really cool, intuitive, clean like the Surogate website and Superworkspace, unique, never AI slop.

## 2. Goals, non-goals, anti-goals

Goals
- Anyone can install it, press one button, and within minutes talk, draw, listen and speak, all offline.
- The app reads the machine and picks the right engine build and models for it. The user never chooses a quant, a backend or a context size unless they go looking.
- Two surfaces: a dropdown from the top bar for quick things, and a full app window for everything deeper.
- One local address that other apps and agents can use (OpenAI-style and Anthropic-style), so Pi, Hermes, opencode, Zed, Claude Code style tools run on local models with one click.
- A look of its own (Plotter, section 6) that people remember.

Non-goals (version 1)
- Our own agent. Agent tools already exist; we connect them, we do not compete with them.
- Our own inference engine. We build on llama.cpp and stable-diffusion.cpp and ship their official builds.
- Video generation, Mac and Windows builds, fine-tuning our own models. All planned later (section 9); the design keeps room for them.
- Accounts, cloud sync, telemetry. None, ever, without the user turning it on.

Anti-goals (it fails even if it works)
- It looks like a generic AI app: purple or orange glow, glass cards, sparkles, a serif-plus-Inter default, coloured italic words in headings.
- The dropdown makes you read: model names, speeds, settings or meters before you have done anything.
- A download or a model swap happens silently, or a job stalls with no visible progress.
- It breaks the desktop: steals focus, vanishes on its own (the Superhorse failure), or leaves engines running and eating memory after it is closed.

## 3. Constraints

- Linux first, built on Omarchy (Hyprland) and tested there; must also run on KDE and Sway; GNOME gets a fallback (section 5.4). Mac and Windows later, so nothing in the core may assume Linux beyond a clearly separated platform module.
- Reference machine: i7-12700H, 31 GB memory, RTX A1000 with 4 GB, Intel Iris Xe. The app must be good here, and still useful on a machine with no graphics card and 8 GB.
- One heavy model on the graphics card at a time on small cards. The app schedules, it never lets two jobs fight over 4 GB.
- Privacy: every server binds to 127.0.0.1 only. No network traffic except downloads the user started (engines, models) and an update check the user can turn off.
- Model and engine downloads are verified: models by the sha256 Hugging Face publishes for the file, engines by the sha256 digest GitHub publishes for each release asset.
- Licences: each model shows its licence before download. FLUX 3 Klein is under the FLUX Kommunity licence; the starter pack must say so in plain words and offer an alternative if it is not fine for commercial use.
- This laptop already runs a `llama-server` service on port 8080 with models in `~/models`. The app must not fight it: it uses its own port, and on first run offers to import the models already in `~/models` instead of downloading them again.

## 4. Approaches considered

A. Tauri app (Rust core, web UI), dropdown made a Wayland layer-shell panel. Picked.
- Light, cross-platform, and the web UI is what lets us hit the look exactly.
- Spike on 2026-12-14 proved the hard part on Hyprland: the panel anchors under the bar, takes the keyboard, closes on a click outside or Esc, and toggles on relaunch (section 5.4 lists the three traps it hit).
- Risk: the layer-shell trick moves Tauri's web view into our own GTK window through `default_vbox()`, which leans on Tauri internals. Pin the Tauri version and keep a test for it.

B. Native Qt Quick app, like Omarchy's own apps. Best Linux citizen, but the look in QML is much harder, and Mac and Windows would feel second class.

C. Local web app plus a small tray helper. Simplest, but it lives in a browser tab and never feels like an app.

## 5. How it is built

### 5.1 Parts

```
horse (one binary, Tauri)
  core/            Rust, no UI
    machine        reads the hardware
    engines        downloads, verifies and runs llama.cpp and stable-diffusion.cpp builds
    models         the catalog, downloads, imports, removal
    scheduler      one queue for jobs, owns the graphics card budget
    gateway        the one local address (OpenAI and Anthropic style)
    sheets         history: every conversation, picture and recording
    guess          picks Ask, Draw, Listen or Speak from what was typed or dropped
  platform/linux   layer-shell panel, tray, hotkey, notifications
  ui/              the web UI: dropdown and full app, one codebase, two entry pages
```

### 5.2 Machine

On start and on demand, `machine` reports: graphics cards (vendor, name, memory, which Vulkan device index), CPU features, total and free memory, free disk where models live. Sources on Linux: `nvidia-smi` when present, `vulkaninfo --summary`, `/proc/meminfo`, `/sys/class/drm`, `statvfs`. It maps the result to a machine class (for example `gpu4`, `gpu8`, `gpu12plus`, `cpu8`, `cpu16plus`, `apple16` later) used by the catalog.

### 5.3 Engines

- llama.cpp: the official release build for the machine (CUDA when an NVIDIA card and driver are present, else Vulkan, else CPU; ROCm and SYCL when detected), from `github.com/ggml-org/llama.cpp/releases`, verified by the asset digest, unpacked under the app's data folder. Gives `llama-server` (router mode for talk, see, listen) and `llama-tts` (speak). The app pins a known-good build number and offers updates; it never auto-updates mid-job.
- stable-diffusion.cpp: its official release build (Vulkan or CUDA, same choice), giving `sd-server` for draw and edit.
- Engines run as child processes owned by the app, on free ports on 127.0.0.1, started on first need and stopped after an idle time (default 10 minutes) or when the app quits. No systemd units; the existing `llama-server` service on this laptop is left alone.
- Defaults the user never sees: flash attention on, KV cache q8_0, jinja templates on, mixture-of-experts layers offloaded to the CPU when the model does not fit, `--offload-to-cpu --diffusion-fa` for pictures. `llama-fit-params` places each model across card and memory at first load and the result is cached per model and machine.

### 5.4 The dropdown on Linux

What the spike proved, as rules:
1. Tauri's window is realized before `setup` runs and cannot become a layer surface. Create our own GTK window, initialise layer-shell on it before it is shown, and move Tauri's web view (`default_vbox()`) into it.
2. Hyprland moves keyboard focus with the pointer, so closing on focus loss closes at random. Instead: while open, the panel covers the output as a transparent overlay layer with exclusive keyboard; the card is drawn top right under the bar; a click outside the card or Esc closes it.
3. Second-launch and other cross-thread signals must hop to the main thread (`run_on_main_thread`) before touching GTK.

Opening it: a click on the tray icon (StatusNotifierItem), a hotkey the app registers through the desktop where it can (on Hyprland the first-run screen offers to add a binding to `~/.config/hypr/bindings.lua`, backing the file up first), or running `horse toggle`. On GNOME, which has no layer-shell, the same card opens as a small undecorated window near the top right, and the hotkey is the main way in.

### 5.5 Scheduler

One queue. Each job declares what it needs (model, estimated memory on the card and in RAM). The scheduler loads and unloads models to fit, runs one card-heavy job at a time on cards under 8 GB, lets light jobs run beside it when they fit (transcription on the CPU while a picture draws), and reports position, progress and time left to the UI. A job can be stopped at any time. Talk keeps its model warm between questions; idle models unload after the idle time.

### 5.6 Gateway

One address, `http://127.0.0.1:<port>` (default 4321, changeable), with a random key the user can copy:
- OpenAI style: `/v1/models`, `/v1/chat/completions` (with pictures), `/v1/audio/transcriptions`, `/v1/audio/speech`, `/v1/images/generations`, `/v1/images/edits`, `/v1/embeddings`.
- Anthropic style: `/v1/messages`, so tools that use `ANTHROPIC_BASE_URL` work.
- Model names in the gateway are friendly aliases (`talk`, `talk-careful`, `see`, `listen`, `speak`, `draw`) as well as real names, so a tool configured once keeps working when the app swaps the model behind an alias.
- The full app's Connect page shows the address and key, and one-click setup snippets for Pi, Hermes, opencode, Zed and Claude Code style tools. Off by default for other apps; on with one switch.

### 5.7 Models and the catalog

A catalog file shipped with the app (and updatable from the project's repo when the user allows) lists curated models, each with: what it does in plain words, its files and sha256, sizes, licence, and per machine class whether it is recommended and the speed we measured. Starter packs per machine class: for `gpu4` (this laptop) Talk = MiniCPM 5, Talk careful and See = Qwen 3.6 35B-A3B (thinking off by default), Quick = LFM3 1.7B, Listen = Cohere Transcribe 2.0 nano, Draw = FLUX 3 Klein Q4 with its text model and VAE, Speak = to be chosen in its slice. Downloads are resumable, show size and time first, and can be cancelled. The engine room can remove any model and says how much space it frees. Advanced users can add any GGUF by path or Hugging Face link.

### 5.8 Sheets

Every conversation, picture and recording is a sheet: a folder under the app's data folder with a small JSON record, the files it made, and its trace seed. An index in SQLite lists them for the stack. Sheets are never sent anywhere. Delete is real deletion.

### 5.9 Guess

Picks Ask, Draw, Listen or Speak from input. Rules first, cheap and predictable: a dropped audio file is Listen, a dropped picture with words is Ask about it, a picture with "make it" style words is Edit; text that reads as a description of a scene is Draw; a question or instruction is Ask; "read this aloud" or a pasted long text with the Speak key is Speak. The guess is always shown, and Tab changes it. Later the quick model can break ties; never silently.

In the dropdown today only two choices are shown, Ask and Draw, with one microphone for both. Listen is guessed: a dropped file, or a pasted path or `file://` address ending in an audio or video name, is written down, shown as "Writing down talk.mp4". Speak is no longer a choice: each answer has Read aloud, and a conversation started by voice answers aloud.

## 6. The look: Plotter

The idea, one sentence: your computer does the work, so you see the work, drawn in pen, line by line.

- The sheet is the only surface: white paper on a light cool desk. Black ink for words. One colour in the whole app, ballpoint blue (`oklch(45% 0.2 264)`), and it only ever means the machine at work: the pen, its traces, the hatching, the fit bars.
- The presence: a small black pen dot. It rests when idle, moves only when the computer is working, and is also the tray icon.
- Progress is the drawing. A picture is hatched in line by line from the engine's preview frames (when the engine gives none, from the step count); the sheet full means done. An answer leaves a trace drawn from its own run (a flow field seeded by the run), so every sheet looks different and the stack of sheets is the history.
- Type: Rethink Sans, one family, bundled (OFL), tabular figures. No second face, no serif, no mono except for code.
- Rules carried from Surogate, Superworkspace, hallmark, impeccable and the plain prose spec (LPS-100): no glow, no gradients, no glass, no eyebrows or tracked capitals, no middle-dot strings, no coloured or italic words inside headings, sentence case, plain words. Every colour and font through tokens. Eight states on every control. Motion only where something changed or the machine is working, reduced motion respected.
- Words: the dropdown never shows model names, speeds or settings. The full app shows them on the right side of a sheet and on This computer, always in plain words ("39 words a second", "spills into memory, slower").
- The horse. The presence is a horse traced from Muybridge's 1878 photographs of Sallie Gardner at a gallop (public domain, plate from Wikimedia Commons), rider removed, outline smoothed into the app's pen line, no fill. At rest it holds still mid-stride (frame 6) in black ink, like the photograph. When the machine works it runs in pen blue through nine frames of the real gait (frames 1 and 4 to 11; frames 2 and 3, where the legs fold together, trace as blobs and are left out), about 12 frames a second; with reduced motion it holds one frame. In the bar it is a solid silhouette in the bar's own colour, because an outline turns to scribble at 16 to 22 pixels. Small details, never more than one on a screen: while a picture is drawn, a faint hoofprint is pressed into the left margin for every tenth of the way. Nothing else in the app is horse-themed: no horse puns in buttons, no stable or rider metaphors in names, no brown palette. Mockup: `docs/design/mockups/horse.html`.
- Checks: every UI change runs hallmark's `sloplint` (0 FAIL) and a screenshot review against the mockups.

Screens (see mockups): dropdown at rest (last trace, one box with its microphone, two quiet choices: Ask and Draw), working (hatching, time left, Stop), done (the result, Open, Again, Change it); full app with the stack of sheets, the sheet, the facts, and This computer (hardware in big numbers, each model with a pen fit bar, speed here, a plain suggestion).

## 7. First run

1. "This computer can talk, draw, listen and speak." Read from the machine, in plain words, with how fast each will be here.
2. If models are found in `~/models` (or other known folders), offer to use them, no download.
3. One button gets the starter pack, size and time shown first; a smaller "just talk for now" choice beside it. Licences listed under the button in plain words.
4. Engines and models download with visible, cancellable progress; the first picture is offered when Draw is ready.
5. Offer the hotkey and the Connect switch, both optional.

## 8. Testing

- Rust core: unit tests for machine parsing (fixtures of real `nvidia-smi`, `vulkaninfo`, `/proc/meminfo` output), catalog selection per machine class, scheduler fitting, guess rules, download verification (a corrupted file is refused).
- Gateway: integration tests against small fake engines (scripted HTTP servers) for every endpoint and alias, plus a smoke test against the real engines on this laptop.
- UI: Playwright screenshots of every state of both surfaces at the real sizes, `sloplint` at 0 FAIL, keyboard paths (open, type, Tab, Enter, Esc).
- Desktop: a scripted check on Hyprland that the panel maps as a layer surface under the bar, toggles, and closes on Esc, without injecting keystrokes into the user's desktop (the spike's method: `hyprctl layers`, Wayland debug logs, self-test hooks).

## 9. Build order

Each slice ends working and usable on its own.

1. Core and gateway for talk: machine, engines (use the existing llama.cpp download path), models import from `~/models`, scheduler, gateway with chat and aliases. Usable from the command line and by other apps.
2. The dropdown with Ask: the layer-shell panel from the spike made real, tray icon, hotkey, the sheet, the pen dot, answers with traces.
3. Draw: sd-server, hatching progress, done state, saving to sheets and `~/Pictures`.
4. Listen: drop a file or record from the microphone, long recordings split on silences, words on the sheet.
5. The full app: stack of sheets, the sheet view, facts, This computer with fit bars and measured speeds.
6. First run and downloads: hardware classes, the catalog, starter packs, licences, verified resumable downloads.
7. Speak: choose the voice model with a short spike (`llama-tts` with a ggml-org voice model such as VoxCPM2 or OuteTTS), then Speak in both surfaces, with words that move with the voice.
8. Connect: the Anthropic-style endpoint, the key, setup snippets for Pi, Hermes, opencode, Zed and Claude Code style tools.
9. Packaging and reach: AUR package and AppImage, KDE and Sway checks, the GNOME fallback.

Later: video (stable-diffusion.cpp video models, once a 4 GB card can do it in reasonable time), Mac and Windows, our own tuned model packs per machine class.

## 10. Risks

- The `default_vbox()` move depends on Tauri internals: pin the version, test it in CI on a headless Wayland compositor.
- Small cards: a picture and a careful talk model cannot both be on 4 GB; the scheduler and honest wait times are what keep this from feeling broken.
- stable-diffusion.cpp's server may not expose preview frames; then hatching follows step count until we add previews (TAESD) ourselves.
- Licences of image models change often; the catalog carries them and the app shows them.
- Model and engine release churn: pinned versions, verified downloads, updates only when the user says yes.

## 11. Research notes behind the choices

- Local AI apps lose users on jargon, hidden downloads, unclear model names and silent hardware failures (LM Studio, Ollama, Jan, Draw Things); the ones that "just work" win (Msty, DiffusionBee).
- Effortless tools use one input that guesses and shows its guess with a one-key override (Raycast, ChatGPT launcher, Dia), start people with things to tap (Image Playground), and show real progress with a preview for waits over ten seconds (NN/g, TAESD).
- The look came from the owner's picks on a moodboard: HAL, Her, Dia, Tunic, Matt DesLauriers' Meridian, the Beogram 4000, Studio Dumbar, Cosmos. Their shared qualities (a presence, a ritual, art drawn by code, every run unique) are kept; their colours are not.

## 12. Decided by the owner, and left to the builder

Decided: for anyone, on almost any hardware; two surfaces (dropdown and full app); Tauri, approach A; no own agent, connect existing ones; the Plotter look; built slowly, slice by slice.

Left to the builder: the UI framework inside the web view (my call: Svelte 5 with Vite, small and fast, no component kit), crate choices, file layout inside the parts above, the default port and idle time, the exact flow-field and hatching algorithms within the look's rules.

Open, to settle later with the owner: the name; the Speak model (slice 7); when Mac and Windows start.

## 13. Answers to the builder check

1. **Fresh codebase, growing from LlamaRanch.** `~/projects/LlamaRanch` (the owner's own Tauri app) already has tested Rust for `hardware.rs`, `gguf.rs`, `fit.rs`, `quant.rs`, `scanner.rs`, `gateway.rs` and `server.rs` (about 6,300 lines, over 100 tests). Slice 1 ports those modules into `core/`, keeping their tests, and drops what Horse does not need (its wizard, SearXNG, eval, telemetry). The layer-shell spike's code is in `spikes/layer-shell/` in this repo; slice 2 starts from it.
2. **How the measured numbers were made.** Talk, see and listen: `~/.local/bin/llama serve` (the llama.app build of llama.cpp, router mode, presets in `~/.config/llama/models.ini`), Listen through its `/v1/audio/transcriptions` with `cohere-transcribe-2.0-nano` Q8_0 plus its mmproj; that model takes at most about 35 s of audio per request, so long recordings are cut into pieces (today by time with ffmpeg; slice 4 cuts on silences with ffmpeg's `silencedetect`, owned by `core/engines`). Draw: stable-diffusion.cpp release master-1243-999f489, Vulkan build, `sd-cli` with `--diffusion-model flux3-image-klein-Q4_K.gguf --llm Qwen3VL-4B-Instruct-Q4_K_M.gguf --vae flux2-vae.safetensors --cfg-scale 1.0 --steps 16 --sampling-method euler --offload-to-cpu --diffusion-fa`, on the NVIDIA card (Vulkan device 1). Nothing came from Python or a patched build. Horse itself downloads the official ggml-org release builds; llama.app's binary is only what produced today's numbers.
3. **Process model (builder's call, stated here).** One resident process. It starts at login through an XDG autostart entry (`~/.config/autostart/super-power-horse.desktop`, which the first run offers to add; not a systemd unit), lives in the tray, and keeps the gateway up while it runs. Closing the full window hides it; Quit in the tray menu stops the gateway and every engine. Engines inside the running app still stop after the idle time.
4. **The existing `llama-server` service (builder's call, the owner can override).** On first run, when the app finds that service, it says so plainly and offers one choice: "Let Horse take over" stops and disables the service (`systemctl --user disable --now llama-server`), imports its models from `models.ini`, and can be undone from This computer; "Keep it" leaves it running and the scheduler treats whatever it has loaded on the card as taken (read from `nvidia-smi` per process).
5. **Catalog content (builder's call).** Horse's own repo holds the catalog. Recommended packs per machine class are written in slice 6 from rules (model size against card and memory size, with `fit.rs`'s estimates) and checked on this laptop for `gpu4` and with the card hidden (`CUDA_VISIBLE_DEVICES=` and no Vulkan GPU) for `cpu16plus`. Speeds are never shipped as promises: the app measures each model on the user's machine with a short `llama-bench` run (or one timed picture) after its first load and shows that. Catalog updates are fetched from the repo's tagged release and checked against a minisign signature whose public key ships in the app. The open-licence alternative to FLUX 3 Klein is chosen in slice 6 from the catalog's licence field (FLUX.2 Klein 4B or another Apache-2.0 model, whichever passes on `gpu4`).
6. **sloplint.** hallmark (`github.com/Nutlope/hallmark`) is vendored as a pinned git submodule in `tools/hallmark`; `make check` runs its `sloplint.mjs` on the UI's built pages.
