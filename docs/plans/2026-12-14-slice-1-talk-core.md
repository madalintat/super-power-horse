# Slice 1: talk core and gateway, implementation plan


**Goal:** A `horse serve` command that reads the machine, gets a verified official llama.cpp build, imports the models already on disk, runs them, and serves one local address (OpenAI style chat with friendly aliases) that any app can use.

**Architecture:** A Cargo workspace with a UI-free library `horse-core` (machine, models, engines, router process, gateway) and a thin `horse` binary that is a command line for now and becomes the Tauri app in slice 2. The pure parts (fit maths, GGUF reading, model scan) are ported from LlamaRanch with their tests; the rest is new. Everything that talks to the outside world (nvidia-smi, vulkaninfo, GitHub, llama-server) sits behind a function that takes text or a path, so tests run on fixtures.

**Tech Stack:** Rust 2021 (cargo at `~/.cargo/bin/cargo`), serde/serde_json, ureq 2 (HTTP client), tiny_http 0.12 (gateway server), sha2, flate2 + tar (release archives), getrandom 0.3 (key), dirs 5, ctrlc 3 (stop on Ctrl-C).

**Spec:** `docs/specs/2026-12-14-super-power-horse-design.md` (sections 3, 5.1 to 5.7, 9 slice 1, 13).

## Global Constraints

- Every server binds to `127.0.0.1` only. No `0.0.0.0`, no "expose to network" option.
- No network traffic except downloads the user started; this slice downloads only the engine, and only when `horse serve` finds none.
- Engine downloads are verified against the sha256 digest GitHub publishes for the release asset; a mismatch deletes the file and fails.
- Pinned llama.cpp build: `b13171`. Never auto-update.
- Gateway default port `4321`; engine on a free port chosen at start. Never use 8080 (the owner's existing `llama-server` service).
- The existing `llama-server` user service and `~/.config/llama/models.ini` are read, never changed, in this slice.
- Engines are child processes of `horse`, stopped when `horse` exits (including Ctrl-C). No systemd units.
- Defaults the user never sees: `--flash-attn on --cache-type-k q8_0 --cache-type-v q8_0 --jinja --fit on`, idle unload after 600 s (`--sleep-idle-seconds 600`).
- App data lives in `dirs::data_dir()/super-power-horse/` (engines in `engines/<build>-<variant>/`), config in `dirs::config_dir()/super-power-horse/config.json`.
- Plain words in every message a person reads (spec section 6, LPS-100): "Downloading the engine, 37 MB", not "fetching artifact".

## Review Focus

- The gateway key is missing or wrong: answer 401 with a plain JSON error, never proxy. (Test in Task 6.)
- A client asks for a model name that is neither an alias nor an imported id: 404 with the list of names that work, never forward to the engine. (Task 6.)
- The engine dies mid-run or never becomes healthy: `horse serve` says so in one line with the last lines of the engine log and exits non-zero, instead of hanging. (Task 5.)
- `models.ini` points at files that no longer exist: those entries are skipped with a note, the rest still import. (Task 3.)
- A streamed answer (`"stream": true`) arrives token by token through the gateway, not buffered to the end. (Task 6.)

---

### Task 1: Workspace and the ported pure modules

**Files:**
- Create: `Cargo.toml` (workspace, members `crates/horse-core`, `crates/horse`)
- Create: `crates/horse-core/Cargo.toml`, `crates/horse-core/src/lib.rs`
- Create by copying from `~/projects/LlamaRanch/src-tauri/src/`: `crates/horse-core/src/{gguf.rs,fit.rs,hardware.rs,scanner.rs}`
- Create: `crates/horse/Cargo.toml`, `crates/horse/src/main.rs` (prints usage)

**Interfaces:**
- Produces (unchanged from LlamaRanch): `gguf::read_info(&Path) -> Option<GgufInfo>`, `fit::{estimate_bytes, classify, recommend, Verdict, ModelMem, Recommendation}`, `hardware::{Hardware, GpuKind, detect, total_ram_bytes}`, `scanner::{Model, scan(&Path) -> Vec<Model>}`.

- [ ] **Step 1:** Copy the four files with their `#[cfg(test)]` modules. Remove every `tauri`, `crate::config`, `crate::commands` reference; `scanner.rs` keeps `serde::Serialize`.
- [ ] **Step 2:** Run `~/.cargo/bin/cargo test -p horse-core`. Expected: all ported tests pass (hardware 11, fit 12, gguf 3, scanner 2), zero warnings with `cargo clippy -p horse-core -- -D warnings`.
- [ ] **Step 3:** Commit `Port the fit, GGUF, hardware and scan modules from LlamaRanch`.

### Task 2: Machine (cards, class, memory already taken)

**Files:**
- Create: `crates/horse-core/src/machine.rs`, fixtures in `crates/horse-core/tests/fixtures/{vulkaninfo-a1000.txt,nvidia-smi-apps.csv,nvidia-smi-gpu.csv}` captured from this laptop
- Modify: `crates/horse-core/src/lib.rs`

**Interfaces:**
- Consumes: `hardware::{Hardware, GpuKind, total_ram_bytes}`.
- Produces:
  - `pub struct Card { pub vendor: Vendor, pub name: String, pub vram: u64, pub vulkan_index: Option<u32> }`, `pub enum Vendor { Nvidia, Amd, Intel, Other }`
  - `pub struct Machine { pub hw: Hardware, pub cards: Vec<Card>, pub nvidia_driver: Option<String>, pub class: MachineClass }`
  - `pub enum MachineClass { Gpu4, Gpu8, Gpu12Plus, Cpu8, Cpu16Plus }` with `as_str()` returning `"gpu4"` etc.
  - `pub fn parse_vulkan_summary(text: &str) -> Vec<Card>` (skips `PHYSICAL_DEVICE_TYPE_CPU` devices such as llvmpipe)
  - `pub fn parse_nvidia_gpu(csv: &str) -> Option<(String, u64, String)>` (name, vram bytes, driver) from `nvidia-smi --query-gpu=name,memory.total,driver_version --format=csv,noheader`
  - `pub fn parse_foreign_vram(csv: &str, own_pids: &[u32]) -> u64` from `--query-compute-apps=pid,used_memory --format=csv,noheader`, summing MiB of pids not in `own_pids`
  - `pub fn class_for(cards: &[Card], total_ram: u64) -> MachineClass`
  - `pub fn detect() -> Machine` (runs the two tools, tolerates either missing)

- [ ] **Step 1: Write the failing tests** in `machine.rs`:

```rust
#[test] fn vulkan_summary_lists_both_cards_and_skips_cpu() {
    let c = parse_vulkan_summary(include_str!("../tests/fixtures/vulkaninfo-a1000.txt"));
    assert!(c.iter().any(|c| c.vendor == Vendor::Nvidia && c.vulkan_index == Some(1)));
    assert!(c.iter().any(|c| c.vendor == Vendor::Intel));
    assert!(c.iter().all(|c| !c.name.contains("llvmpipe")));
}
#[test] fn nvidia_gpu_line_parses() {
    assert_eq!(parse_nvidia_gpu("NVIDIA RTX A1000 Laptop GPU, 4096 MiB, 620.85.02\n"),
        Some(("NVIDIA RTX A1000 Laptop GPU".into(), 4096 * 1024 * 1024, "620.85.02".into())));
}
#[test] fn foreign_vram_ignores_own_pids() {
    assert_eq!(parse_foreign_vram("934599, 2246 MiB\n42, 100 MiB\n", &[42]), 2246 * 1024 * 1024);
}
#[test] fn this_laptop_is_gpu4() { /* one Nvidia card of 4096 MiB, 31 GiB RAM */ assert_eq!(class_for(&cards_4gb(), 31 << 30), MachineClass::Gpu4); }
#[test] fn no_card_and_8gb_is_cpu8() { assert_eq!(class_for(&[], 8 << 30), MachineClass::Cpu8); }
#[test] fn no_card_and_32gb_is_cpu16plus() { assert_eq!(class_for(&[], 32 << 30), MachineClass::Cpu16Plus); }
```

- [ ] **Step 2:** Run `~/.cargo/bin/cargo test -p horse-core machine`. Expected: FAIL, `parse_vulkan_summary` not found.
- [ ] **Step 3: Implement.** Class rule, on the largest discrete card (Nvidia or Amd) vram: under 6 GiB is `Gpu4`, under 11 GiB `Gpu8`, else `Gpu12Plus`; with no discrete card, RAM under 15 GiB is `Cpu8`, else `Cpu16Plus`. Intel integrated cards do not count as discrete in this slice.
- [ ] **Step 4:** Run the tests. Expected: PASS.
- [ ] **Step 5:** Commit `Read the machine: cards, class, memory others use`.

### Task 3: Models (import from models.ini and ~/models, aliases)

**Files:**
- Create: `crates/horse-core/src/models.rs`, `crates/horse-core/tests/fixtures/models.ini` (copy of the owner's file)

**Interfaces:**
- Consumes: `scanner::scan`, `machine::MachineClass`.
- Produces:
  - `pub struct LocalModel { pub id: String, pub path: PathBuf, pub mmproj: Option<PathBuf>, pub ctx: Option<u32>, pub extra: Vec<(String, String)> }` (`extra` keeps other preset keys such as `chat-template-kwargs` verbatim)
  - `pub fn parse_preset(text: &str) -> Vec<LocalModel>` (skips `[*]` and sections without `model`)
  - `pub fn import(preset: Option<&Path>, models_dir: &Path, exists: &dyn Fn(&Path) -> bool) -> (Vec<LocalModel>, Vec<String>)`: preset entries first, then scanned files no preset entry uses (id = scanner's id); the second value lists skipped entries in plain words ("qwen-old: file is gone")
  - `pub fn default_aliases(class: MachineClass, models: &[LocalModel]) -> BTreeMap<String, String>`: alias to model id

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn preset_reads_models_and_keeps_extras() {
    let m = parse_preset(include_str!("../tests/fixtures/models.ini"));
    let q = m.iter().find(|m| m.id == "qwen3.6-35b-a3b-fast").unwrap();
    assert!(q.extra.iter().any(|(k, _)| k == "chat-template-kwargs"));
    assert!(m.iter().any(|m| m.id == "gemma-4-26b-a4b" && m.mmproj.is_some()));
    assert!(m.iter().all(|m| m.id != "*"));
}
#[test] fn missing_files_are_skipped_with_a_note() {
    let (m, notes) = import(Some(fixture("models.ini")), Path::new("/nonexistent"), &|p| !p.to_string_lossy().contains("Nanbeige"));
    assert!(m.iter().all(|m| m.id != "nanbeige-3b"));
    assert!(notes.iter().any(|n| n.starts_with("nanbeige-3b:")));
}
#[test] fn gpu4_aliases_pick_the_measured_defaults() {
    let a = default_aliases(MachineClass::Gpu4, &parse_preset(include_str!("../tests/fixtures/models.ini")));
    assert_eq!(a["talk"], "minicpm5-15b-a2.5b");
    assert_eq!(a["talk-careful"], "qwen3.6-35b-a3b-fast");
    assert_eq!(a["see"], "qwen3.6-35b-a3b-fast");
    assert_eq!(a["quick"], "lfm3-1.7b");
}
#[test] fn aliases_fall_back_to_what_exists() { /* only lfm3 present: talk, quick and talk-careful all map to lfm3-1.7b; no see */ }
```

- [ ] **Step 2:** Run `~/.cargo/bin/cargo test -p horse-core models`. Expected: FAIL.
- [ ] **Step 3: Implement.** `default_aliases` walks a preference list per alias for `Gpu4` (talk: `minicpm5-15b-a2.5b`, `lfm3-1.7b`; talk-careful: `qwen3.6-35b-a3b-fast`, `qwen3.6-35b-a3b`, `gemma-4-26b-a4b`; see: the same list, only models with an mmproj; quick: `lfm3-1.7b`, `nanbeige-3b`). Any alias with no preferred match falls back to the smallest model by file size (see: only to a model with an mmproj, else absent). Other classes use the same lists in this slice; the catalog replaces this in slice 6 (`shortcut:` comment saying so). The transcription model (`cohere-transcribe*`) is never a talk alias.
- [ ] **Step 4:** Run the tests. Expected: PASS.
- [ ] **Step 5:** Commit `Import local models and pick friendly aliases`.

### Task 4: Engines (pick, download, verify, unpack the official build)

**Files:**
- Create: `crates/horse-core/src/engines.rs`

**Interfaces:**
- Consumes: `machine::{Machine, Vendor}`.
- Produces:
  - `pub const LLAMA_BUILD: &str = "b13171";`
  - `pub enum Variant { Cuda12, Cuda13, Vulkan, Rocm, Cpu }`
  - `pub fn variant_for(m: &Machine) -> Variant`
  - `pub fn asset_names(build: &str, v: Variant) -> Vec<String>` (CUDA variants return the llama archive and the matching `cudart-` archive)
  - `pub fn sha256_hex(path: &Path) -> io::Result<String>`
  - `pub fn verify(path: &Path, digest: &str) -> Result<(), String>` (`digest` is GitHub's `"sha256:<hex>"`; on mismatch deletes the file and returns `"The download was damaged and was deleted. Try again."`)
  - `pub fn ensure_llama(m: &Machine, on_progress: &mut dyn FnMut(u64, u64)) -> Result<PathBuf, String>`: returns the path to `llama-server`; downloads only if `engines/<build>-<variant>/` lacks it

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn nvidia_driver_620_gets_cuda13() { assert_eq!(variant_for(&nvidia("620.85.02")), Variant::Cuda13); }
#[test] fn nvidia_driver_570_gets_cuda12() { assert_eq!(variant_for(&nvidia("570.10")), Variant::Cuda12); }
#[test] fn old_nvidia_driver_gets_vulkan() { assert_eq!(variant_for(&nvidia("535.1")), Variant::Vulkan); }
#[test] fn amd_card_gets_vulkan() { assert_eq!(variant_for(&amd()), Variant::Vulkan); }
#[test] fn no_card_gets_cpu() { assert_eq!(variant_for(&cpu_only()), Variant::Cpu); }
#[test] fn cuda13_assets_include_cudart() {
    assert_eq!(asset_names("b13171", Variant::Cuda13), vec![
        "llama-b13171-bin-ubuntu-cuda-13.5-x64.tar.gz".to_string(),
        "cudart-llama-b13171-bin-ubuntu-cuda-13.5-x64.tar.gz".to_string()]);
}
#[test] fn vulkan_asset_name() { assert_eq!(asset_names("b13171", Variant::Vulkan), vec!["llama-b13171-bin-ubuntu-vulkan-x64.tar.gz".to_string()]); }
#[test] fn damaged_download_is_deleted() {
    let f = tmp_file(b"not the engine");
    assert!(verify(&f, "sha256:00").is_err());
    assert!(!f.exists());
}
#[test] fn good_download_passes() { let f = tmp_file(b"abc"); assert!(verify(&f, "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad").is_ok()); }
```

- [ ] **Step 2:** Run `~/.cargo/bin/cargo test -p horse-core engines`. Expected: FAIL.
- [ ] **Step 3: Implement.** Driver rule: major version >= 580 is `Cuda13`, >= 570 `Cuda12`, else `Vulkan`. ROCm is not chosen automatically in this slice (Vulkan covers AMD). `ensure_llama` reads `https://api.github.com/repos/ggml-org/llama.cpp/releases/tags/{LLAMA_BUILD}`, takes each asset's `browser_download_url` and `digest`, downloads to `<dir>.part`, verifies, unpacks with flate2 + tar into the engine dir, and finds `llama-server` anywhere under it. Partial dirs are removed on failure. The request sends `User-Agent: super-power-horse` and nothing else about the user.
- [ ] **Step 4:** Run the tests. Expected: PASS.
- [ ] **Step 5: Live check** (this laptop): `~/.cargo/bin/cargo test -p horse-core engines -- --ignored live_download` with an `#[ignore] fn live_download()` that calls `ensure_llama` into a temp data dir. Expected: `llama-server` exists, `--version` prints `b13171`.
- [ ] **Step 6:** Commit `Get the official llama.cpp build for this machine, verified`.

### Task 5: The engine process (preset, args, start, health, stop)

**Files:**
- Create: `crates/horse-core/src/router.rs`

**Interfaces:**
- Consumes: `models::LocalModel`, `engines::ensure_llama` (only from `horse serve`).
- Produces:
  - `pub fn render_preset(models: &[LocalModel]) -> String` (format of `~/.config/llama/models.ini`: `version = 1`, one `[id]` section each with `model`, optional `mmproj`, `c`, then `extra` lines in order)
  - `pub fn router_args(preset: &Path, port: u16) -> Vec<String>` (the Global Constraints defaults, `--models-max 1`, `--host 127.0.0.1`)
  - `pub fn free_port() -> u16` (bind `127.0.0.1:0`, read the port, drop)
  - `pub struct Engine { child: Child, pub port: u16, log: PathBuf }` with `pub fn start(bin: &Path, models: &[LocalModel], dir: &Path) -> Result<Engine, String>`, `pub fn wait_healthy(&mut self, timeout: Duration) -> Result<(), String>`, and `Drop` that kills and waits the child

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn preset_round_trips_through_parse() {
    let m = models::parse_preset(include_str!("../tests/fixtures/models.ini"));
    assert_eq!(models::parse_preset(&render_preset(&m)), m);
}
#[test] fn args_bind_loopback_and_carry_defaults() {
    let a = router_args(Path::new("/p.ini"), 5000).join(" ");
    for want in ["--host 127.0.0.1", "--port 5000", "--models-max 1", "--flash-attn on", "--cache-type-k q8_0", "--jinja", "--fit on", "--sleep-idle-seconds 600"] { assert!(a.contains(want), "{want}"); }
    assert!(!a.contains("0.0.0.0"));
}
#[test] fn engine_that_exits_early_reports_its_log() {
    // bin = /bin/sh script that prints "boom" and exits 1
    let mut e = Engine::start(&fake_bin("echo boom; exit 1"), &[], &tmpdir()).unwrap();
    let err = e.wait_healthy(Duration::from_secs(5)).unwrap_err();
    assert!(err.contains("stopped") && err.contains("boom"));
}
#[test] fn dropping_the_engine_stops_the_process() { /* start fake "sleep 60", record pid, drop, assert /proc/<pid> is gone within 2 s */ }
```

- [ ] **Step 2:** Run `~/.cargo/bin/cargo test -p horse-core router`. Expected: FAIL.
- [ ] **Step 3: Implement.** `start` writes the preset to `dir/models.ini`, spawns with stdout and stderr to `dir/engine.log`. `wait_healthy` polls `GET http://127.0.0.1:{port}/health` every 250 ms; if the child has exited, it returns `"The engine stopped before it was ready. Last lines of its log:\n"` plus the last 10 log lines; on timeout, the same with "did not start in time".
- [ ] **Step 4:** Run the tests. Expected: PASS.
- [ ] **Step 5:** Commit `Run the engine as a child process and know when it is ready`.

### Task 6: Gateway (one address, aliases, key)

**Files:**
- Create: `crates/horse-core/src/gateway.rs`

**Interfaces:**
- Consumes: aliases map from `models::default_aliases`, ids of `LocalModel`, engine port from `router::Engine`.
- Produces:
  - `pub struct Gateway { pub port: u16, pub key: String, pub aliases: BTreeMap<String, String>, pub ids: Vec<String>, pub upstream: u16 }`
  - `pub fn new_key() -> String` (`"horse-"` + 32 hex chars from getrandom)
  - `pub fn resolve(&self, model: Option<&str>) -> Result<String, String>`: `None` or `""` gives `aliases["talk"]`; an alias gives its id; a known id gives itself; else `Err` listing aliases then ids
  - `pub fn serve(self) -> std::io::Result<()>` (blocking; tiny_http on `127.0.0.1:{port}`, a thread per request)
  - Routes: `GET /health` (no key), `GET /v1/models` (aliases and ids, OpenAI list shape, `owned_by: "super-power-horse"`), `POST /v1/chat/completions` (rewrite `model` with `resolve`, forward to `http://127.0.0.1:{upstream}/v1/chat/completions`, copy status, `Content-Type` and body as a stream)

- [ ] **Step 1: Write the failing tests** (an upstream fake is a tiny_http server on a free port that records the body it got and replies with three SSE chunks, 300 ms apart, when `stream` is true):

```rust
#[test] fn missing_key_is_refused() { let (g, _) = start_pair(); assert_eq!(post(&g, None, CHAT).status, 401); }
#[test] fn wrong_key_is_refused() { let (g, _) = start_pair(); assert_eq!(post(&g, Some("nope"), CHAT).status, 401); }
#[test] fn alias_is_rewritten_to_the_model_id() {
    let (g, up) = start_pair();
    post(&g, Some(&g.key), r#"{"model":"talk","messages":[]}"#);
    assert_eq!(up.last_body()["model"], "minicpm5-15b-a2.5b");
}
#[test] fn unknown_model_is_404_and_lists_names() {
    let (g, up) = start_pair();
    let r = post(&g, Some(&g.key), r#"{"model":"gpt-9","messages":[]}"#);
    assert_eq!(r.status, 404); assert!(r.body.contains("talk")); assert_eq!(up.calls(), 0);
}
#[test] fn models_list_has_aliases_and_ids() { /* GET /v1/models with key contains "talk" and "lfm3-1.7b" */ }
#[test] fn stream_arrives_before_the_answer_ends() {
    // first chunk read from the gateway well before the upstream's last chunk is sent (< 500 ms after request)
}
#[test] fn health_needs_no_key() { /* GET /health is 200 without a key */ }
```

- [ ] **Step 2:** Run `~/.cargo/bin/cargo test -p horse-core gateway`. Expected: FAIL.
- [ ] **Step 3: Implement.** Key check: `Authorization: Bearer <key>` or `x-api-key: <key>`, constant-time compare. Error bodies are OpenAI shaped: `{"error":{"message":"...","type":"invalid_request_error"}}`, messages in plain words ("This address needs the key shown by `horse key`."). Streaming: hand the ureq response reader to `tiny_http::Response::new` with `None` length so it is sent chunked.
- [ ] **Step 4:** Run the tests. Expected: PASS.
- [ ] **Step 5:** Commit `Serve one local address with friendly model names and a key`.

### Task 7: The `horse` command and the run on this laptop

**Files:**
- Create: `crates/horse-core/src/config.rs`
- Modify: `crates/horse/src/main.rs`

**Interfaces:**
- Consumes: everything above.
- Produces:
  - `config::Config { gateway_port: u16 /* 4321 */, key: String, aliases: Option<BTreeMap<String,String>> /* user overrides */, models_dir: PathBuf /* ~/models */, preset: Option<PathBuf> /* ~/.config/llama/models.ini when it exists */ }`, `config::load_or_create() -> Config` (creates the key on first run, file mode 0600)
  - Commands: `horse machine`, `horse models`, `horse key`, `horse serve`

- [ ] **Step 1: Write the failing tests** in `config.rs`: first load creates a file with a `horse-` key and mode 0600; a second load returns the same key; user alias overrides win over `default_aliases` (`merged_aliases(&cfg, defaults)`).
- [ ] **Step 2:** Run `~/.cargo/bin/cargo test -p horse-core config`. Expected: FAIL.
- [ ] **Step 3: Implement** `config.rs`, then `main.rs` with plain output. `horse machine` prints e.g. `Graphics card: NVIDIA RTX A1000 Laptop GPU, 4 GB` / `Memory: 31 GB` / `Class: gpu4` / `Used by other apps on the card: 2.2 GB`. `horse models` prints each alias with its model, then the other models, then skipped notes. `horse serve` runs `ensure_llama` (progress as `Downloading the engine: 12 of 37 MB`), starts the engine, waits up to 60 s for health, starts the gateway, prints `Ready at http://127.0.0.1:4321/v1 (key: horse key)`, and stops the engine on Ctrl-C (ctrlc handled by installing a signal handler via `std::sync::mpsc` and the `ctrlc` crate) before exiting.
- [ ] **Step 4:** Run `~/.cargo/bin/cargo test --workspace` and `~/.cargo/bin/cargo clippy --workspace -- -D warnings`. Expected: all pass, no warnings.
- [ ] **Step 5: Run it on this laptop.** `~/.cargo/bin/cargo run -p horse -- serve` in the background, then:

```bash
K=$(~/.cargo/bin/cargo run -q -p horse -- key)
curl -s http://127.0.0.1:4321/v1/chat/completions -H "Authorization: Bearer $K" -H 'Content-Type: application/json' \
  -d '{"model":"quick","messages":[{"role":"user","content":"Say hi in three words."}]}'
```

Expected: a JSON answer with non-empty `choices[0].message.content`; `ss -ltnp` shows `horse` and its `llama-server` only on `127.0.0.1`; after Ctrl-C, no `llama-server` child of `horse` remains (`pgrep -P <horse pid>` is empty); the owner's service on 8080 is still active (`systemctl --user is-active llama-server`).
- [ ] **Step 6:** Commit `Add the horse command: machine, models, key, serve`.

## Not in this slice

Anthropic-style `/v1/messages`, audio, pictures, speech, the scheduler beyond one engine with `--models-max 1` (the foreign memory figure from Task 2 is printed but not yet used to plan), the catalog and downloads of models, the UI. Each lands in the slice the spec names.
