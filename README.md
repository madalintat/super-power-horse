# Super Power Horse

**Every kind of AI, running on your own computer.**

Talk, read pictures, turn recordings into words, read text aloud, draw pictures. All of it local, all of it offline, on the laptop you already have. No account, no cloud, no telemetry.

Super Power Horse reads your machine, fetches the right engine for it, finds the models you already have, and gives every app on your computer one address to use them. You never pick a quantization, a backend or a context size unless you go looking.

![The look: your computer at work, drawn in pen, line by line](docs/design/dropdown.png)

<sub>The design direction. The real dropdown, running, is below.</sub>

---

## What works today

Slices 1 to 5 and 7 of 9, and the model half of slice 6: the engine, the local address, the dropdown, Draw, recordings into words, Read aloud, Talk, your models in it, and the full app with every sheet.

<img src="docs/design/screens/dropdown-card.png" width="344" align="right" alt="The dropdown after a real answer from a local model: the question, the answer, the pen trace, and the horse standing still">

**The dropdown.** Run `horse` and the horse appears in your bar (on Omarchy it sits in the bar itself, as a widget). Click it, or run `horse toggle` from a hotkey, and a sheet drops under the bar. Type, press Enter, and the answer is written onto the sheet while the horse gallops in the bar and on the page. When it is done the horse stands still and the answer leaves its own pen trace. Esc or a click anywhere else puts the sheet away; the answer keeps coming while it is hidden.

The screenshot is the real thing: a 15B model on a 4 GB laptop card, taken by the end-to-end check.

Answers come formatted: bold, lists, headings and code, built as text so nothing a model writes can run on the page. Under each answer is the name of the model that wrote it. **New** starts a fresh conversation.

Ask a question before the engine is ready and it waits for it, it never fails. Quit, from the tray, the bar or `horse quit`, stops the engine too.

<br clear="right">

<img src="docs/design/screens/dropdown-models.png" width="344" align="right" alt="The Models board: what fills the graphics card memory now with Unload for each, then one line per job with the model doing it, whether it is in memory, asleep or loading, and its size">

<img src="docs/design/screens/dropdown-draw-pair.png" width="760" alt="Draw, for real on a 4 GB laptop: the sailing boat half hatched in pen at step 4 of 8, then the finished picture">

**Draw.** Choose Draw, describe a picture (or say it into the microphone), press Enter. The drawing engine (the official [stable-diffusion.cpp](https://github.com/leejet/stable-diffusion.cpp) build, fetched and checked the first time) draws it on your graphics card, and while it does, the sheet hatches the engine's own frames in pen, row by row, darker where the picture is darker; you watch the moon and the mast come up out of the lines. Then the picture itself, saved in `~/Pictures/Super Power Horse`, with Open and Again. A 768 x 768 picture takes about 40 seconds on a 4 GB laptop card; talk models step off the card while it draws, and the drawing engine leaves after five quiet minutes. From a script: `horse draw a red fox asleep in the snow`.

**Recordings into words.** Drop a recording or a video on the panel, or paste where it is (a path or a `file://` address) and press Enter: it is seen to be a recording by its name, and the footer says "Writing down talk.mp4". Its words come back as plain text, piece by piece: long recordings are cut in their quiet moments so no word is split, and each piece goes to the speech model (Cohere Transcribe) on your own card. A 72 second video takes about 4 seconds. From a script: `horse listen talk.mp4`, which prints the words.

**Read aloud.** Every answer has a small **Read aloud** under it; press it to hear that answer, press it again (or Stop) to stop. Nothing you type is read aloud unless you ask. From a script: `horse speak Good morning` says the words out loud, and `horse speak -o hello.wav Good morning` writes them into a sound file instead (it never replaces a file that is already there). The voice is Kokoro unless you choose another, made by the same llama.cpp engine, on the processor so the graphics card stays free; the first time, it fetches Kokoro (270 MB) into `~/models/voices` and checks it. The voice is kept running once something is first said, and each sentence streams into the speakers as it is made; it stops after five quiet minutes. Long text is said sentence by sentence while the next is being made.

<img src="docs/design/screens/dropdown-talk-live.png" width="560" alt="Talk, for real: a spoken question written down, its answer on the sheet and said out loud, and the microphone open again for the next turn">

**Talk.** The box has one microphone, for Ask and for Draw. Press it (or Ctrl+Space) and speak. Thin pen lines in the box move with your voice; finish your question and about half a second later your words are written down. Two small models listen on the processor: [Silero VAD](https://github.com/snakers4/silero-vad) tells speech from a fan or a television, and [Smart Turn v3](https://github.com/pipecat-ai/smart-turn) tells a finished question from a pause mid-thought, so "I was wondering if you could tell me... what the capital of Spain is" is heard whole (an unfinished pause still ends the turn after 3 s). They are fetched the first time you talk (11 MB, from pinned commits, checked, carrying on where they stopped, with the progress in the footer); until they are there, 1.2 s of quiet ends the turn as before. In Ask they are the question: the answer is written onto the sheet and said out loud at the same time, sentence by sentence as it comes, without the formatting marks, code or links, and the lines move with the voice. In Draw they are the picture, and it draws. Press the microphone again or Enter to end sooner, Esc or Stop to throw it away; press it while an answer is being said and the voice stops and it listens. While the answer is said it already listens, so you can simply talk over it: the voice stops (0.15 to 0.4 s after you start) and your new question is answered. PipeWire's echo canceller (webrtc), run for the conversation in a PipeWire process of its own and gone after, keeps the app's own voice out of what the microphone hears; without it, talking over the answer works only with headphones. What the canceller still lets through at the start of an answer can sound like speech, so over the voice only clear, fairly loud speech counts: speak up, or press the microphone. A spoken conversation is hands-free, like a call: when the answer has been said it listens again by itself, until nothing is said for 8 seconds, or you type, press Esc, Stop or New. Questions you type are answered in words only. On a 4 GB laptop with a 1.7B talk model the first sound comes about 3.5 to 5 seconds after you stop talking; the wait that tells it you are done is now 0.48 to 0.52 s of that, against 1.2 s before. When a model that hears and answers aloud is chosen (LFM3-Omni 2B, say), Talk sends your question to it as sound, through the engine's `/v1/realtime`, and its own voice answers: the first sound comes about 1.6 to 1.9 s after you stop talking. Your words are still written down for the sheet, Stop, Esc, hiding the panel and talking over it cut it off the same way.

**One conversation.** Asking, drawing and talking are one conversation on one sheet. A picture drawn is part of it: ask about it by name or by how it looks ("what do you think about this picture?", "describe it", "what colours did you use?") and the question goes with the picture to the model chosen for Reads pictures (if there is none, or the picture's sheet was deleted, Ask's model answers from the words). A question asked while a picture is drawn, typed or spoken, is never dropped: the footer says "I'll answer when the picture is done" and it is answered then (the speech is written down on the processor at once; the answer waits because a 4 GB card holds one heavy model at a time). The box guesses what you mean: "draw me a horse", "paint…" or "make a picture of…" in Ask draws ("draw conclusions" or "sketch out a plan" does not), "read this aloud" reads, and in Draw words ending in a question mark are asked. Typed, a small label says the guess before Enter and Alt+Enter or a click flips it; spoken, it just does it and says what it did ("Drawing: a horse"), and listens on while it draws. Spoken answers are short and plain, made to be heard. A turn needs 160 ms in a row that the speech model is sure is speech (one word such as "Yes." gives 350 ms or more; a hum, a fan, a tone or chords never do), words speech models make up from noise ("[BLANK_AUDIO]", a phrase over and over) are never asked, nor "Thank you." or "you" unless they were clearly said, and a turn heard right after the answer that the speech model was unsure of is let go with "Didn't catch that". Each answer says which model wrote it.

**The conversation.** Every question and answer of the conversation, and the pictures drawn in it, stay on the sheet, newest at the bottom; scroll up to read and it leaves you there, with **Newest** to jump back. **New** clears it.

**Your models.** Press **Models** and every model on the computer is listed: its size, the context it runs with, whether it reads pictures or hears speech, what it is used for (Ask, Quick, Careful, Pictures), and whether it is on the graphics card right now. Loading is shown live, percent by percent, and the horse gallops while it happens. Open a model to load it, unload it, or make it the one Ask uses; the choice counts at once and is remembered.

**What it is doing, always.** The footer says what the machine is doing right now, in plain words: "Loading minicpm5 · 42%", "Unloading qwen3.6", "Voice starting", "Downloading drawing engine 310/650 MB · 2 min", or "Ready" with what is in memory. At the top of Models, **Now** shows how full the graphics card's memory is (or the computer's, without a card) and which models fill it, each with Unload, every download with Stop, the voice and the drawing engine; a failure says why in full. The full app shows the same on This computer, with the memory used and free, and says the line under its name on every screen; the Omarchy bar's tooltip says it too. It all comes from the engine's own stream of model states as they change: nothing is polled while nothing happens.

<img src="docs/design/screens/states-live-ready.png" width="560" alt="The Models board for real, after a question: the graphics card memory 2.8 of 4.0 GB used, the model that answered in it with Unload, and each job with its model, in memory or not loaded, and its size">

**The Models board.** Under Now, Models is one line per job, in plain words: answers what you type, answers when you talk, quick, careful, reads pictures, writes down speech, reads aloud, and hears and answers aloud (Talk uses it when chosen, and other apps through the address). Each line names the model doing it, what that model is doing right now (in memory, asleep, loading 42%, not loaded) and its size, all eight on one card with no scrolling. The job being done right now is lit (in use: answering, listening, reading aloud). A job with nothing to do it says so on its own line, with the one button that gets it. Pressing a line (or Enter; the arrows move between jobs, Esc closes) opens the models on disk that can do that job, with their size, where each runs (the graphics card or the processor) and whether it fits in the memory free right now; picking one counts at once and is remembered. What a model can do is read from the engine and from its files, so a voice is never offered to answer questions and a picture model never to read aloud. For reading aloud, each voice lists its speakers (Kokoro's 54, Pocket TTS's 27, ZONOS3's 27), **Hear it** plays a short sample, and voices you tried elsewhere on the computer are offered with their size, copied into `~/models/voices` with one press (the originals stay, nothing is replaced).

**Getting more.** **Open in the full app** at the top of Models goes to This computer, where **Get more** shows what is popular on Hugging Face, or finds what you type, and says for each how it fits this computer: fast on your card, slower from memory, or too big. Download picks the right size by itself, shows progress, can be stopped, checks every file against the fingerprint Hugging Face publishes, and adds the model to the engine when it is done. It never replaces a file that is already there.

**Sheets and the full app.** Every answer, picture, recording's words and words said in the dropdown is kept as a sheet: a folder in `~/.local/share/super-power-horse/sheets` with its words, its picture (a copy; the one in Pictures stays yours) and the seed of its pen trace. A conversation is one sheet until **New**. A recording itself is never kept, only its words. **All sheets** in the dropdown, or `horse open`, opens the full app: the stack of sheets on the left, newest first, the open sheet in the middle, and its facts on the right (when, which model, how long it took). Delete asks once, then removes the folder for good. **This computer** is where models are managed: the graphics card, memory and processor, what is in memory now, the same board of jobs, every model on disk with its size, what it can do, which jobs use it and a pen bar of how much of it fits on the card, and Get more. **Remove from list** takes a model out of the list and the engine without touching its files; it can be put back. Sheets never leave the computer.

**First run.** With no model to talk to yet, the dropdown says what this computer can do and offers the models it found in other folders (`~/Downloads`, LM Studio's, llama.cpp's, Hugging Face's), to use as they are. **Get the starter pack** shows its size and time before anything is fetched: on a 4 GB card that is MiniCPM 5, Qwen 3.6 35B-A3B, LFM3 1.7B, Cohere Transcribe nano, FLUX 3 Klein and Kokoro, 34 GB. **Just talk for now** gets only LFM3 1.7B (1.7 GB). Each licence is listed in plain words under the buttons. Downloads carry on from where they stopped, are checked against their published fingerprints, never replace a file already there, and Stop stops them. The models come from the catalog shipped with the app, `crates/horse-core/catalog.json`.

<br clear="right">

**The command line**, for scripts and for every other app:

```console
$ horse machine
Graphics card: NVIDIA RTX A1000 Laptop GPU, 4 GB
Graphics card: Intel graphics, shares the computer's memory
Memory: 31 GB
Class: gpu4
Used by other apps on the card: 2.2 GB

$ horse models
quick         lfm3-1.7b
see           qwen3.6-35b-a3b-fast
talk          minicpm5-15b-a2.5b
talk-careful  qwen3.6-35b-a3b-fast

$ horse serve
Downloading the engine: 647 of 647 MB
Starting the engine...
Ready at http://127.0.0.1:4321/v1 (key: horse key)
```

That is a 15B model answering at about 39 words a second on a 4 GB laptop graphics card.

## Install

Linux on x86-64. An NVIDIA or AMD graphics card makes it fast; without one it runs on the processor. The bar and the dropdown need a desktop with layer-shell: Hyprland, Sway, KDE and most wlroots desktops do. GNOME gets its own fallback later.

**Arch and Omarchy.** The package is built from the tagged release on GitHub:

```sh
git clone https://github.com/madalintat/super-power-horse
cd super-power-horse/packaging/arch
makepkg -si
```

That installs `horse`, its launcher entry and icon, and the Omarchy bar widget in `/usr/share/super-power-horse/omarchy`. To put the horse in the Omarchy bar:

```sh
mkdir -p ~/.config/omarchy/plugins
ln -s /usr/share/super-power-horse/omarchy/superpowerhorse.horse ~/.config/omarchy/plugins/
omarchy plugin enable superpowerhorse.horse --section right
```

To start it with the desktop on Omarchy, add `o.launch_on_start("horse")` to `~/.config/hypr/autostart.lua`.

**Other Linux: the AppImage.** Download `Super Power Horse_<version>_amd64.AppImage` from the releases page, then:

```sh
chmod +x Super*Horse*.AppImage
./Super*Horse*.AppImage            # the horse in your bar
./Super*Horse*.AppImage serve      # or just the address
```

It needs FUSE to open itself; without it, add `--appimage-extract-and-run`.

**From source.** You need [Rust](https://rustup.rs), WebKitGTK 4.1 and gtk-layer-shell (`sudo pacman -S webkit2gtk-4.1 gtk-layer-shell` on Arch):

```sh
git clone https://github.com/madalintat/super-power-horse
cd super-power-horse
cargo build --release
install -Dm755 target/release/horse ~/.local/bin/horse
horse --version
```

**The first run.** Nothing big comes with the program. The first time it starts, horse downloads the official [llama.cpp](https://github.com/ggml-org/llama.cpp) engine for your machine into `~/.local/share/super-power-horse/engines` (about 650 MB for an NVIDIA card with its CUDA libraries, much less for Vulkan or the processor) and checks it against the fingerprint GitHub publishes. Then it shows what it found: models already on the computer are used as they are, and nothing else is fetched until you say so. **Get the starter pack** is 34 GB on a 4 GB card (talk, pictures, speech and a voice); **Just talk for now** is 1.7 GB. The drawing engine comes the first time you draw, and Kokoro (270 MB) the first time something is read aloud. Every download is checked, carries on where it stopped, and never replaces a file you have. After that it all runs offline: nothing you type, say or draw leaves the computer.

Your existing llama.cpp setup is used as it is: if you have `~/.config/llama/models.ini`, your models and their settings are picked up, never changed.

## Commands

| Command | What it does |
|---|---|
| `horse` | The horse in your bar, with the dropdown |
| `horse toggle` | Opens or closes the dropdown (bind it to a key) |
| `horse open` | Opens the full app: every sheet, and This computer |
| `horse machine` | What this computer has, in plain words |
| `horse models` | The models here and the names you can call them by |
| `horse key` | The key other apps need |
| `horse connect` | The address, the key and copy-paste setup for Claude Code style tools, opencode, Zed and any OpenAI app; `horse connect zed` shows just one |
| `horse serve` | Runs everything at `http://127.0.0.1:4321/v1` until Ctrl-C |
| `horse draw ...` | Draws a picture of what you describe into Pictures, and prints where |
| `horse listen F` | Writes down the words spoken in a recording or video, of any length |
| `horse speak ...` | Says the words out loud; `-o F` writes them into the sound file F instead |
| `horse quit` | Stops the running horse and its engine |
| `horse --version` | Which version this is |

## Use it from any app

Anything that speaks the OpenAI API works. Point it at the address and give it the key.

```sh
curl http://127.0.0.1:4321/v1/chat/completions \
  -H "Authorization: Bearer $(horse key)" \
  -H "Content-Type: application/json" \
  -d '{"model": "talk", "messages": [{"role": "user", "content": "Why is the sky orange at sunset?"}]}'
```

```python
from openai import OpenAI

horse = OpenAI(base_url="http://127.0.0.1:4321/v1", api_key="<output of horse key>")
reply = horse.chat.completions.create(model="talk", messages=[{"role": "user", "content": "Hi"}])
```

Tools made for Anthropic's API work too: the address also answers `/v1/messages`, with streaming, pictures and tools. `horse connect claude` prints the lines to paste:

```sh
export ANTHROPIC_BASE_URL=http://127.0.0.1:4321
export ANTHROPIC_AUTH_TOKEN=<output of horse key>
export ANTHROPIC_MODEL=talk
```

Claude model names a tool sends on its own are answered by `talk`. `/v1/audio/speech` reads text aloud into a WAV with the chosen voice, streamed as it is made when you send `"stream_format": "audio"`. The names `talk-spoken`, `listen` and `voice-to-voice` follow the roles you choose.

Ask for a model by what it is for, not by its file name:

| Name | Picks | On a 4 GB card today |
|---|---|---|
| `talk` | The everyday model | MiniCPM 5 15B-A2.5B |
| `talk-careful` | Slower, more careful | Qwen 3.6 35B-A3B |
| `see` | Reads pictures | Qwen 3.6 35B-A3B |
| `quick` | Short answers, instantly | LFM3 1.7B |

Leave `model` out and you get `talk`. When a better model lands on your machine, the name stays the same and your apps keep working. Real model ids work too.

## How it works

```
 your apps ──▶ horse gateway ──▶ llama.cpp engine ──▶ your models
 (any OpenAI    127.0.0.1:4321     official build,      ~/models
  client)       key, names,        its own secret key,
                streaming          one talk model on the card,
                                   the speech model beside it on the processor
```

- **Machine.** Reads the graphics cards from the kernel and `nvidia-smi`, the memory, and what other programs already hold on the card. Sorts the computer into a class (`gpu4`, `gpu8`, `gpu12plus`, `cpu8`, `cpu16plus`).
- **Engine.** Picks the official llama.cpp build for that class (CUDA 13 or 12 by driver version, else Vulkan, else CPU), verifies it, and runs it as a child process. Flash attention, an 8-bit KV cache and automatic layer placement are on by default. Idle models unload after 10 minutes.
- **Gateway.** One address on loopback with a key. Friendly names resolve to models; answers stream through word by word.

## Promises

- **Local.** Everything listens on `127.0.0.1` only. Nothing leaves the computer except downloads you start.
- **Locked.** The address needs your key. The engine behind it has its own secret, so nothing on the machine can go around it.
- **Verified.** Engines are checked against GitHub's published sha256 before they run, models against Hugging Face's. A damaged download is deleted, and a file you already have is never replaced.
- **Tidy.** Stop horse, and the engine stops with it, even if horse is killed outright.
- **Yours.** Your existing llama.cpp setup is read, never changed.

## Where it is going

| | Slice | |
|---|---|---|
| ✓ | 1. Core and the local address | Talk, from the command line and any app |
| ✓ | 2. The dropdown | A panel under your top bar: one box for Ask and Draw, with one microphone |
| ✓ | 3. Draw | Pictures with stable-diffusion.cpp, hatched in as they form |
| ✓ | 4. Listen | Recordings and the microphone into words |
| | 5. The full app | Every conversation, picture and recording as a sheet |
| ½ | 6. First run | Verified model downloads, sized for the machine: done. Starter packs: next |
| ✓ | 7. Speak | Text read aloud |
| ½ | 8. Connect | Anthropic-style API and `horse connect` setup: done. The Connect page in the full app: with slice 5 |
| ½ | 9. Packages | Arch package and AppImage: done. KDE, Sway and GNOME checks: next |

Mac, Windows and video come after.

## The look

One sheet of white paper. Black ink for words. One colour in the whole app, ballpoint blue, and it only ever means the machine at work. Progress is the drawing itself: a picture is hatched in line by line while you watch, and every answer leaves its own pen trace, so no two sheets look alike.

The presence is a small horse drawn in the same pen line. It stands still when the computer rests and gallops in place when it works.

The full design is in [`docs/specs`](docs/specs/2026-12-14-super-power-horse-design.md), and the mockups are in [`docs/design`](docs/design).

## Develop

```sh
cargo test --workspace                          # 323 tests, no network, no GPU needed
HORSE_EARS_DIR=~/.local/share/super-power-horse/ears cargo test -p horse-core ears::   # also on the real speech models, read only: hum, fans, a tone and chords are never a turn, one word is
(cd ui/test && npm install && npm test)         # the dropdown and full app pages, 140 tests in a real browser
(cd ui/test && SHOTS_TO_DOCS=1 npm test)        # the same, refreshing the screenshots in docs/design/screens (else they go to ui/test/shots)
tools/check-desktop.sh target/debug/horse /tmp/shots     # the panel, in an invisible sway
tools/check-end-to-end.sh target/debug/horse /tmp/shots  # a real question, start to Quit
tools/check-states.sh target/debug/horse /tmp/shots      # the footer, Running now and the bar line from Loading to Ready to unloaded, for real
tools/check-models.sh target/debug/horse /tmp/shots load:lfm3-1.7b   # load a real model, live
tools/check-models.sh target/debug/horse /tmp/shots get:<repo> <id>  # a real download, then the restart
tools/check-draw.sh target/debug/horse /tmp/shots "a lighthouse at dusk"  # a real picture, step by step
tools/check-listen.sh target/debug/horse    # a minute of speech (made with piper) back into words
tools/check-listen-panel.sh target/debug/horse /tmp/shots speech.wav lighthouse  # the same, from the panel
tools/check-speak.sh target/debug/horse     # spoken words heard back by Listen, never out loud
tools/check-connect.sh target/debug/horse   # /v1/messages for real, plain, streamed and through the anthropic SDK
tools/check-mic.sh target/debug/horse /tmp/shots speech.wav lighthouse  # the microphone written down, on a virtual microphone, never the room
tools/check-talk.sh target/debug/horse /tmp/shots   # three spoken turns hands-free (one with a pause mid-sentence), answered aloud into a stand-in player, heard back, then the quiet end
CHECK_BARGE=1 tools/check-talk.sh target/debug/horse /tmp/shots   # a virtual person talks over the answer in a virtual room: the voice stops, the new question is answered
CHECK_PICTURE=1 tools/check-talk.sh target/debug/horse /tmp/shots   # draw by voice, ask about the picture while it draws, answered with it by the model that reads pictures; then noise, asked nothing
CHECK_V2V=~/.cache/sph-voice-spike/LFM3-Omni-2B-GGUF tools/check-talk.sh target/debug/horse /tmp/shots   # the same turns, voice to voice
tools/check-choose.sh target/debug/horse /tmp/shots # the same with each voice chosen, and another model writing down speech
tools/check-package.sh                      # builds the Arch package and the AppImage, runs each headless
cargo test -p horse-core -- --ignored           # also downloads and checks the real engine
cargo clippy --workspace --all-targets -- -D warnings
```

```
crates/horse-core   machine, models, engines, router, gateway, config, live, hub, draw
crates/horse        the horse app and command: tray, panel, engine thread, shelf, pictures
ui/dropdown         the dropdown page: plain HTML, CSS and JS, Rethink Sans bundled
assets/horse        the horse, traced from Muybridge's 1878 photographs
desktop/omarchy     the horse as an Omarchy bar widget
docs/specs          what it is and why
docs/plans          how each slice is built
```

Super Power Horse stands on [llama.cpp](https://github.com/ggml-org/llama.cpp) and [stable-diffusion.cpp](https://github.com/leejet/stable-diffusion.cpp).

## Licence

MIT, see [LICENSE](LICENSE). The models it downloads keep their own licences, listed in plain words before anything is fetched.

Talk's listening models and the library that runs them: [Silero VAD](https://huggingface.co/onnx-community/silero-vad) (MIT), [Smart Turn v3.2](https://huggingface.co/pipecat-ai/smart-turn-v3) (BSD 2-Clause), and [ONNX Runtime](https://github.com/microsoft/onnxruntime), built in through the [ort](https://github.com/pykeio/ort) crate (both MIT). LFM3-Omni, a model that hears and answers aloud, is under the LFM Open License 1.0; the app never fetches it.
