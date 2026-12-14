//! `horse`: run every kind of AI on this computer. Slice 1 is the command line.
use horse_core::{config, engines, gateway::Gateway, machine, models, router::Engine};
use std::io::Write;
use std::process::ExitCode;
use std::sync::mpsc;
use std::time::Duration;

const GIB: f64 = (1u64 << 30) as f64;

fn gb(bytes: u64) -> String {
    let g = bytes as f64 / GIB;
    if g >= 10.0 || g.fract() < 0.05 {
        format!("{g:.0} GB")
    } else {
        format!("{g:.1} GB")
    }
}

fn show_machine() {
    let m = machine::detect();
    for c in &m.cards {
        if c.vram > 0 {
            println!("Graphics card: {}, {}", c.name, gb(c.vram));
        } else {
            println!("Graphics card: {}, shares the computer's memory", c.name);
        }
    }
    if m.cards.is_empty() {
        println!("Graphics card: none found, models run on the processor");
    }
    println!("Memory: {}", gb(m.hw.total_ram));
    println!("Class: {}", m.class.as_str());
    let used = machine::foreign_vram(&[]);
    if used > 0 {
        println!("Used by other apps on the card: {}", gb(used));
    }
}

fn load_models(cfg: &config::Config) -> (Vec<models::LocalModel>, Vec<String>) {
    models::import(cfg.preset.as_deref(), &cfg.models_dir, &|p| p.exists())
}

fn show_models(cfg: &config::Config) {
    let (list, notes) = load_models(cfg);
    let aliases =
        config::merged_aliases(cfg, models::default_aliases(machine::detect().class, &list));
    for (alias, id) in &aliases {
        println!("{alias:<13} {id}");
    }
    let others: Vec<&str> = list
        .iter()
        .map(|m| m.id.as_str())
        .filter(|id| !aliases.values().any(|a| a == id))
        .collect();
    if !others.is_empty() {
        println!("\nAlso here: {}", others.join(", "));
    }
    for n in notes {
        println!("Skipped {n}");
    }
}

fn serve(cfg: config::Config) -> Result<(), String> {
    let m = machine::detect();
    let (list, notes) = load_models(&cfg);
    for n in &notes {
        println!("Skipped {n}");
    }
    if list.is_empty() {
        return Err(format!(
            "No models found in {}. Put a GGUF model there and try again.",
            cfg.models_dir.display()
        ));
    }
    let mut gw = Gateway {
        port: cfg.gateway_port,
        key: cfg.key.clone(),
        aliases: Default::default(),
        ids: vec![],
        upstream: 0,
        upstream_key: String::new(),
    };
    let server = gw.listen().map_err(|e| {
        format!(
            "Could not open the address on port {}: {e}. Is horse already running?",
            cfg.gateway_port
        )
    })?;
    let mut downloading = false;
    let bin = engines::ensure_llama(&m, &mut |done, total| {
        downloading = true;
        print!(
            "\rDownloading the engine: {} of {} MB",
            done >> 20,
            total >> 20
        );
        let _ = std::io::stdout().flush();
    })?;
    if downloading {
        println!();
    }
    let mut engine = Engine::start(&bin, &list, &engines::data_root().join("run"))?;
    println!("Starting the engine...");
    engine.wait_healthy(Duration::from_secs(60))?;

    gw.aliases = config::merged_aliases(&cfg, models::default_aliases(m.class, &list));
    gw.ids = list.iter().map(|m| m.id.clone()).collect();
    gw.upstream = engine.port;
    gw.upstream_key = engine.key.clone();
    let (tx, rx) = mpsc::channel::<Result<(), String>>();
    std::thread::spawn(move || gw.serve_on(server));
    ctrlc::set_handler(move || {
        let _ = tx.send(Ok(()));
    })
    .map_err(|e| e.to_string())?;
    println!(
        "Ready at http://127.0.0.1:{}/v1 (key: horse key)",
        cfg.gateway_port
    );

    loop {
        match rx.recv_timeout(Duration::from_secs(1)) {
            Ok(r) => {
                println!("\nStopping the engine.");
                return r; // engine is dropped here, which stops it
            }
            Err(mpsc::RecvTimeoutError::Timeout) => engine.check()?,
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}

fn main() -> ExitCode {
    let cmd = std::env::args().nth(1).unwrap_or_default();
    let result = match cmd.as_str() {
        "machine" => {
            show_machine();
            Ok(())
        }
        "models" | "key" | "serve" => match config::load_or_create() {
            Err(e) => Err(e),
            Ok(cfg) => match cmd.as_str() {
                "models" => {
                    show_models(&cfg);
                    Ok(())
                }
                "key" => {
                    println!("{}", cfg.key);
                    Ok(())
                }
                _ => serve(cfg),
            },
        },
        _ => {
            println!("Usage: horse <command>\n\n  machine   what this computer has\n  models    the models here and their names\n  key       the key other apps need\n  serve     run the models at http://127.0.0.1:4321/v1");
            Ok(())
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
