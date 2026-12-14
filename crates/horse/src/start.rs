//! Starting the engine and the address, shared by `horse serve` and the app.
use horse_core::{config, engines, gateway::Gateway, machine, models, router::Engine};
use std::time::Duration;

pub struct Running {
    pub engine: Engine,
    pub gateway: Gateway,
    pub server: tiny_http::Server,
}

/// Claims the address first (so a second copy fails at once), then gets the
/// engine, starts it and waits until it answers.
pub fn start(
    cfg: &config::Config,
    on_progress: &mut dyn FnMut(u64, u64),
    on_note: &mut dyn FnMut(&str),
) -> Result<Running, String> {
    let m = machine::detect();
    let mut gateway = Gateway {
        port: cfg.gateway_port,
        key: cfg.key.clone(),
        aliases: Default::default(),
        ids: vec![],
        upstream: 0,
        upstream_key: String::new(),
    };
    let server = gateway.listen().map_err(|e| {
        format!(
            "Could not open the address on port {}: {e}. Is horse already running?",
            cfg.gateway_port
        )
    })?;
    let (list, notes) = models::import(cfg.preset.as_deref(), &cfg.models_dir, &|p| p.exists());
    for n in &notes {
        on_note(&format!("Skipped {n}"));
    }
    if list.is_empty() {
        return Err(format!(
            "No models found in {}. Put a GGUF model there and try again.",
            cfg.models_dir.display()
        ));
    }
    let bin = engines::ensure_llama(&m, on_progress)?;
    on_note("Starting the engine...");
    let mut engine = Engine::start(&bin, &list, &engines::data_root().join("run"))?;
    engine.wait_healthy(Duration::from_secs(60))?;
    gateway.aliases = config::merged_aliases(cfg, models::default_aliases(m.class, &list));
    gateway.ids = list.iter().map(|m| m.id.clone()).collect();
    gateway.upstream = engine.port;
    gateway.upstream_key = engine.key.clone();
    Ok(Running {
        engine,
        gateway,
        server,
    })
}
