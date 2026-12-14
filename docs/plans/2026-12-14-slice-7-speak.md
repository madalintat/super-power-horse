# Slice 7: Speak (core and command line)

**Goal:** `horse speak "some words"` says them out loud, fully offline; `horse speak -o out.wav "words"` writes a WAV instead. The panel comes later.

**Spec:** `docs/specs/2026-12-14-super-power-horse-design.md` (sections 5.3, 5.7, 9.7: the slice starts with a spike to pick the voice).

## Spike (2026-12-14, this laptop: i7-12700H, 20 threads, all on the processor)

Text: "The weather in the mountains changed quickly this afternoon. We packed our bags and walked back down before the rain began." Times are wall clock for the whole program run, model loading included, best of three. "First sentence" is the time to make the first sentence alone, which is the time to first sound when sentences are made one after another.

| Engine + voice | Licence (engine / voice) | First sentence | Both sentences | Audio | Real-time factor |
|---|---|---|---|---|---|
| llama.cpp b13265 `llama-tts` + Kokoro-82M (ggml-org GGUF, 270 MB) | MIT / Apache-2.0 | 2.6 s | 4.2 s | 7.5 s | 0.56 |
| llama.cpp b13265 `llama-tts` + tiny-voca (ggml-org GGUF, 26 MB) | MIT / Apache-2.0 | 0.3 s | 0.36 s | 5.9 s | 0.06 |
| Piper 2023.11.14-2 prebuilt + en_US-lessac-medium (63 MB) | MIT, but the tarball bundles espeak-ng (GPL-3.0) / MIT | 0.34 s | 0.5 s | 6.7 s | 0.07 |
| OHF-Voice/piper1-gpl | GPL-3.0, Python wheels only, no prebuilt program | not measured | | | |

All three measured voices came back word for word through `horse listen` (the Cohere speech model), also on a harder text with a price, a date, a time and the name Siobhan (each got the name a little wrong in the transcript except Piper; the numbers were right for all).

Facts:
- The llama.cpp build the app already fetches and checks (b13265, GitHub sha256 digest) has `llama-tts`, which now speaks through libmtmd: Kokoro, tiny-voca, Soprano, Phonon, Qwen3-TTS, VoxCPM2 and more (`docs/multimodal/tts.md` at that tag). OuteTTS is no longer the path.
- `llama-tts -m Kokoro-82M-F32.gguf -mm mmproj-Kokoro-82M-F16.gguf -p TEXT -o out.wav --device none -ngl 0` writes a 24 kHz mono WAV. Kokoro splits text over 510 phonemes itself. Default voice `af_heart` (American English).
- rhasspy/piper is archived; its release assets have no GitHub digest, so we would have to pin our own hash, and the archive ships espeak-ng (GPL-3.0) inside it. Its successor piper1-gpl is GPL-3.0 and ships only Python wheels.

## Pick: llama.cpp `llama-tts` with Kokoro-82M

- No new engine: the llama.cpp build we already download and verify does it. Nothing new to trust, nothing GPL.
- Kokoro-82M is Apache-2.0 and is the best-sounding small English voice of the three by wide reputation; tiny-voca is 4.5 M parameters and new. Kokoro is slower (real-time factor 0.56 here), so long text is spoken sentence by sentence: the first plays after about 2.6 s while the next is made.
- Runs on the processor (`--device none -ngl 0`, and the NVIDIA card hidden), so it never takes room on the nearly full graphics card.
- If a slow machine turns out slower than real time with Kokoro, tiny-voca is the drop-in fallback (same engine, same command, 10x faster).

## Built

- `horse-core/src/speak.rs`: the pinned Kokoro files with their sha256 from Hugging Face, `ensure_voice` (into `~/models/voices/Kokoro-82M-GGUF/` through `hub::download_from`: checked, never replaces a file), `sentences`, `synthesize`, `speak` (makes sentence n+1 while `pw-play` plays sentence n).
- `scanner`: `~/models/voices/` is Speak's, not talk models.
- `horse speak [-o FILE] words...`; `-o` never replaces an existing file.
- `tools/check-speak.sh`: writes a WAV with `-o` and hears it back with `horse listen`. It never plays sound in the room.

## Proved (2026-12-14)

`tools/check-speak.sh target/debug/horse` passed: the first run fetched and checked the voice; `horse speak -o` of the two sentences takes 3.6 s with the voice already here, and nothing runs on the graphics card meanwhile. Heard back by `horse listen`, word for word: "The weather in the mountains changed quickly this afternoon. We packed our bags and walked back down before the rain began." Out loud (into a stand-in player), the two sentences came as two files, in order.
