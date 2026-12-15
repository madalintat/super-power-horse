//! `horse`: every kind of AI on this computer, from the bar or the command line.
mod app;
mod cmd;
mod connect;
mod listening;
mod now;
mod panel;
mod pictures;
mod sheets;
mod shelf;
mod speaking;
mod start;

use cmd::Cmd;
use horse_core::{config, engines, listen, machine, models, speak};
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
    println!("Memory: {}", gb(m.ram));
    println!("Class: {}", m.class.as_str());
    let used = machine::foreign_vram(&[]);
    if used > 0 {
        println!("Used by other apps on the card: {}", gb(used));
    }
}

fn show_models(cfg: &config::Config) {
    let (list, notes) = models::import(cfg.preset.as_deref(), &cfg.models_dir, &|p| p.exists());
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
    let mut downloading = false;
    let mut progress = |done: u64, total: u64| {
        downloading = true;
        print!(
            "\rDownloading the engine: {} of {} MB",
            done >> 20,
            total >> 20
        );
        let _ = std::io::stdout().flush();
    };
    let mut note = |n: &str| println!("{n}");
    let start::Running {
        mut engine,
        gateway,
        server,
        ..
    } = start::start(
        &cfg,
        &horse_core::engines::data_root().join("run"),
        &mut progress,
        &mut note,
    )?;
    let port = gateway.port;
    std::thread::spawn(move || gateway.serve_on(server));
    let (tx, rx) = mpsc::channel::<()>();
    ctrlc::set_handler(move || {
        let _ = tx.send(());
    })
    .map_err(|e| e.to_string())?;
    println!("Ready at http://127.0.0.1:{port}/v1 (key: horse key)");
    loop {
        match rx.recv_timeout(Duration::from_secs(1)) {
            Err(mpsc::RecvTimeoutError::Timeout) => engine.check()?,
            _ => {
                println!("\nStopping the engine.");
                return Ok(()); // the engine is dropped here, which stops it
            }
        }
    }
}

/// `horse listen <file>`: through the running app's address when it can
/// listen, else through an engine of our own that stops when we are done.
fn listen(file: &std::path::Path) -> Result<(), String> {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    let cfg = config::load_or_create()?;
    // our own engine's files, apart from a running app's
    let run = listen::Scratch::new()?;
    let mut own = None;
    let port = if listen::can_listen(cfg.gateway_port, &cfg.key) {
        cfg.gateway_port
    } else {
        // any free port: the usual one may belong to an older horse that cannot listen
        let cfg = config::Config {
            gateway_port: 0,
            ..cfg.clone()
        };
        let mut shown = u64::MAX;
        let mut progress = |done: u64, total: u64| {
            if done >> 20 != shown {
                shown = done >> 20;
                eprint!("\rDownloading the engine: {shown} of {} MB", total >> 20);
            }
        };
        let start::Running {
            engine,
            gateway,
            server,
        } = start::start(&cfg, run.path(), &mut progress, &mut |n| eprintln!("{n}"))?;
        let port = server.server_addr().to_ip().map_or(0, |a| a.port());
        std::thread::spawn(move || gateway.serve_on(server));
        own = Some(engine); // dropped at the end, which stops it
        port
    };
    let stop = Arc::new(AtomicBool::new(false));
    let s2 = stop.clone();
    let _ = ctrlc::set_handler(move || s2.store(true, Ordering::SeqCst));
    let words = listen::listen(
        file,
        port,
        &cfg.key,
        "listen",
        &mut |i, n| eprintln!("Listening, piece {i} of {n}..."),
        &stop,
    )?;
    println!("{words}");
    drop(own);
    Ok(())
}

/// `horse speak`: the engine and the voice run here on the processor, no app needed.
fn speak(text: &str, out: Option<&std::path::Path>) -> Result<(), String> {
    let cfg = config::load_or_create()?;
    let mut shown = u64::MAX;
    let mut progress = |done: u64, total: u64| {
        if done >> 20 != shown {
            shown = done >> 20;
            eprint!("\rGetting the voice ready, {shown} of {} MB", total >> 20);
        }
    };
    let server = engines::ensure_llama(&machine::detect(), &mut progress)?;
    let voice = horse_core::voices::to_use(
        &cfg.models_dir,
        cfg.voice.as_deref(),
        cfg.speaker.as_deref(),
        &mut progress,
    )?;
    if shown != u64::MAX {
        eprintln!();
    }
    let tts = server.with_file_name("llama-tts");
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let s2 = stop.clone();
    // Ctrl-C ends the engine or the player too, and no half-made file is left
    let _ = ctrlc::set_handler(move || s2.store(true, std::sync::atomic::Ordering::SeqCst));
    match out {
        Some(file) => speak::synthesize_until(&tts, &voice, text, file, &stop),
        None => {
            let resident = horse_core::voices::resident(&server, &voice).ok();
            let at = resident.as_ref().map(|r| (r.port, r.key.clone()));
            speak::speak(&tts, &voice, at, text, &speak::player(), &stop)
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().collect();
    let result = cmd::parse(&args).and_then(|c| {
        if matches!(
            c,
            Cmd::Help | Cmd::Version | Cmd::Machine | Cmd::Models | Cmd::Key | Cmd::Connect(_)
        ) {
            // print-only commands end quietly when the reader goes (`horse models | head`);
            // serve and the app keep ignoring it, so a client hanging up never kills them
            unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL) };
        }
        match c {
            Cmd::App => app::run(false),
            Cmd::Toggle => app::run(true),
            Cmd::Open => app::open(),
            Cmd::Quit => app::quit_running(),
            Cmd::Help => println!("{}", cmd::USAGE),
            Cmd::Version => println!("horse {}", env!("CARGO_PKG_VERSION")),
            Cmd::Machine => show_machine(),
            Cmd::Models => show_models(&config::load_or_create()?),
            Cmd::Key => println!("{}", config::load_or_create()?.key),
            Cmd::Connect(tool) => {
                let cfg = config::load_or_create()?;
                print!(
                    "{}",
                    connect::setup(tool.as_deref(), cfg.gateway_port, &cfg.key)?
                );
            }
            Cmd::Serve => serve(config::load_or_create()?)?,
            Cmd::Listen(file) => listen(&file)?,
            Cmd::Speak { text, out } => speak(&text, out.as_deref())?,
            Cmd::Draw(prompt) => match pictures::draw_from_command_line(&prompt) {
                0 => {}
                _ => return Err(String::new()),
            },
        }
        Ok(())
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            if !e.is_empty() {
                eprintln!("{e}"); // empty: the command already said why
            }
            ExitCode::FAILURE
        }
    }
}
