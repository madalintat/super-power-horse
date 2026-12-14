# Super Power Horse

**Every kind of AI, running on your own computer.**

Talk, read pictures, turn recordings into words, read text aloud, draw pictures. All of it local, all of it offline, on the laptop you already have. No account, no cloud, no telemetry.

Super Power Horse reads your machine, fetches the right engine for it, finds the models you already have, and gives every app on your computer one address to use them. You never pick a quantization, a backend or a context size unless you go looking.

![The look: your computer at work, drawn in pen, line by line](docs/design/dropdown.png)

<sub>The design direction. The real dropdown, running, is below.</sub>

---

## What works today

Slices 1 and 2 of 9: the engine, the local address, and the dropdown.

<img src="docs/design/screens/dropdown-card.png" width="344" align="right" alt="The dropdown after a real answer from a local model: the question, the answer, the pen trace, and the horse standing still">

**The dropdown.** Run `horse` and the horse appears in your bar. Click it, or run `horse toggle` from a hotkey, and a sheet drops under the bar. Type, press Enter, and the answer is written onto the sheet while the horse gallops in the bar and on the page. When it is done the horse stands still and the answer leaves its own pen trace. Esc or a click anywhere else puts the sheet away; the answer keeps coming while it is hidden.

The screenshot is the real thing: a 15B model on a 4 GB laptop card, taken by the end-to-end check.

Ask a question before the engine is ready and it waits for it, it never fails. Quit from the tray stops the engine too.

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

## Quick start

You need Linux on x86-64, [Rust](https://rustup.rs), and some GGUF models in `~/models`. An NVIDIA or AMD graphics card makes it fast; without one it runs on the processor.

The app also needs WebKitGTK 4.1 and gtk-layer-shell (`sudo pacman -S webkit2gtk-4.1 gtk-layer-shell` on Arch), and a desktop that has layer-shell: Hyprland, Sway, KDE and most wlroots desktops do. GNOME gets its own fallback in a later slice.

```sh
git clone https://github.com/madalintat/super-power-horse
cd super-power-horse
cargo build --release
./target/release/horse          # the horse in your bar
./target/release/horse serve    # or just the address, no window
```

On first run `horse serve` downloads the official [llama.cpp](https://github.com/ggml-org/llama.cpp) build for your machine (CUDA, Vulkan or CPU), checks it against the fingerprint GitHub publishes, and starts it. If you already use llama.cpp's router with `~/.config/llama/models.ini`, your models and their settings are picked up as they are. Nothing is downloaded twice.

| Command | What it does |
|---|---|
| `horse` | The horse in your bar, with the dropdown |
| `horse toggle` | Opens or closes the dropdown (bind it to a key) |
| `horse machine` | What this computer has, in plain words |
| `horse models` | The models here and the names you can call them by |
| `horse key` | The key other apps need |
| `horse serve` | Runs everything at `http://127.0.0.1:4321/v1` until Ctrl-C |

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
                streaming          one model on the card
```

- **Machine.** Reads the graphics cards from the kernel and `nvidia-smi`, the memory, and what other programs already hold on the card. Sorts the computer into a class (`gpu4`, `gpu8`, `gpu12plus`, `cpu8`, `cpu16plus`).
- **Engine.** Picks the official llama.cpp build for that class (CUDA 13 or 12 by driver version, else Vulkan, else CPU), verifies it, and runs it as a child process. Flash attention, an 8-bit KV cache and automatic layer placement are on by default. Idle models unload after 10 minutes.
- **Gateway.** One address on loopback with a key. Friendly names resolve to models; answers stream through word by word.

## Promises

- **Local.** Everything listens on `127.0.0.1` only. Nothing leaves the computer except downloads you start.
- **Locked.** The address needs your key. The engine behind it has its own secret, so nothing on the machine can go around it.
- **Verified.** Engines are checked against GitHub's published sha256 before they run. A damaged download is deleted.
- **Tidy.** Stop horse, and the engine stops with it, even if horse is killed outright.
- **Yours.** Your existing llama.cpp setup is read, never changed.

## Where it is going

| | Slice | |
|---|---|---|
| ✓ | 1. Core and the local address | Talk, from the command line and any app |
| ✓ | 2. The dropdown | A panel under your top bar: one box, Ask today; Draw, Listen and Speak as their slices land |
| | 3. Draw | Pictures with stable-diffusion.cpp, hatched in as they form |
| | 4. Listen | Recordings and the microphone into words |
| | 5. The full app | Every conversation, picture and recording as a sheet |
| | 6. First run | Starter packs per machine, verified model downloads |
| | 7. Speak | Text read aloud |
| | 8. Connect | Anthropic-style API and one-click setup for coding agents and editors |
| | 9. Packages | AUR, AppImage, KDE, Sway and GNOME |

Mac, Windows and video come after.

## The look

One sheet of white paper. Black ink for words. One colour in the whole app, ballpoint blue, and it only ever means the machine at work. Progress is the drawing itself: a picture is hatched in line by line while you watch, and every answer leaves its own pen trace, so no two sheets look alike.

The presence is a small horse drawn in the same pen line. It stands still when the computer rests and gallops in place when it works.

The full design is in [`docs/specs`](docs/specs/2026-12-14-super-power-horse-design.md), and the mockups are in [`docs/design`](docs/design).

## Develop

```sh
cargo test --workspace                          # 95 tests, no network, no GPU needed
(cd ui/test && npm install && npm test)         # the dropdown page, in a real browser
tools/check-desktop.sh target/debug/horse /tmp/shots     # the panel, in an invisible sway
tools/check-end-to-end.sh target/debug/horse /tmp/shots  # a real question, start to Quit
cargo test -p horse-core -- --ignored           # also downloads and checks the real engine
cargo clippy --workspace --all-targets -- -D warnings
```

```
crates/horse-core   machine, models, engines, router, gateway, config
crates/horse        the horse app and command: tray, panel, engine thread
ui/dropdown         the dropdown page: plain HTML, CSS and JS, Rethink Sans bundled
assets/horse        the horse, traced from Muybridge's 1878 photographs
docs/specs          what it is and why
docs/plans          how each slice is built
spikes/             throwaway experiments
```

Super Power Horse stands on [llama.cpp](https://github.com/ggml-org/llama.cpp) and, from slice 3, [stable-diffusion.cpp](https://github.com/leejet/stable-diffusion.cpp).
