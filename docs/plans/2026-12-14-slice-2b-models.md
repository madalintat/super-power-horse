# Slice 2b: models in the panel, implementation plan

**Goal:** From the panel, see every model on this computer, what each is used for, and what is on the card right now, live; choose which one answers; load and unload; find and download more that fit this machine; and see under every answer which model wrote it.

**Why:** the owner tried slice 2 and asked for exactly this ("check models, select them, download them, do stuff to them, know what model is used for what, loading status real time"). It replaces the spec's rule that the dropdown never shows model names (spec 6): the owner overrode it on 2026-12-14.

**Architecture:** llama.cpp's router already reports each model's state (`GET /models`), streams changes with loading progress (`GET /models/sse`), and loads and unloads on request (`POST /models/load|unload`). A new core module `live.rs` wraps those. The gateway's routes (aliases, ids, upstream) move behind one shared lock so choosing a model takes effect at once and an engine restart can repoint it. Downloads are ours: `hub.rs` searches Hugging Face for GGUF models, picks the file that fits, downloads to `~/models` with progress, and checks the SHA-256 Hugging Face publishes. The router reads its model list only at start, so after a download the engine thread restarts the engine.

## Global constraints

- Everything from slice 2 holds: loopback only, the key, untrusted text as text, one pen blue meaning work, the eight control states, sloplint 0 FAIL, nothing on the owner's desktop during tests.
- Network: Hugging Face only, only when the person opens "Get more" or presses Download; no token, nothing personal sent.
- Nothing deletes a model file in this slice.

## Router facts (probed 2026-12-14 against b13171)

- `GET /models` → `{"data":[{"id","status":{"value":"unloaded|loading|loaded"},"architecture":{"input_modalities":["text","image","audio"]},"context_length"}]}`
- `GET /models/sse` → `data: {"model":ID,"event":"status_change","data":{"status":"loading","progress":{"value":0.0..1.0}}}` and `{"status":"loaded"}` / `{"status":"unloaded","exit_code":0}`; also `event:"model_status"`.
- `POST /models/load` and `/models/unload` with `{"model":ID}` → `{"success":true}`.

## Tasks

1. **live.rs:** `State {Unloaded, Loading(f32), Loaded}`, `list(port,key)`, `parse_event(line)`, `watch(port,key,on)` with stop, `load`, `unload`. Tests on the probed lines and a fake router.
2. **Shared routes:** `Gateway.routes: Arc<RwLock<Routes>>`; `config::save` for aliases; choosing a model is live and survives restarts.
3. **hub.rs:** `search(query, machine)` → candidates with the Q4_K_M (or best fitting) file, size, and a fit verdict (`Fast` on the card, `Slower` in memory, `TooBig`); `download(repo, file, dir, on_progress)` to `.part`, SHA-256 checked, renamed. Tests with a fake hub.
4. **App:** commands `models`, `watch_models`, `load`, `unload`, `use_for`, `search`, `download`; `ask` returns the model id that answers; the engine thread restarts the engine after a download.
5. **Panel:** a Models view (list, live state, roles, actions) and a Get more view (search, fit, download progress); the answer's footer names the model. Playwright tests and screenshots; sloplint.
6. **End to end:** headless: open Models, see live loading, switch the Ask model, ask, see the name under the answer.
