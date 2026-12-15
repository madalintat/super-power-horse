//! Echo cancelling while talking: PipeWire's webrtc echo canceller sits
//! between the microphone and the speakers for as long as a spoken
//! conversation lasts, so the app's own voice is taken out of what the
//! microphone hears and only the person can cut in.
//!
//! It runs in a PipeWire process of its own, not as a module of the sound
//! server: there, under load, it got the whole server killed for using too
//! much realtime time. Here it can only take itself down, and it dies with us.
use std::process::Command;
use std::time::{Duration, Instant};

pub struct Echo {
    pid: i32,
    conf: std::path::PathBuf,
    /// The microphone with the app's voice taken out, to record from.
    pub source: String,
    /// The speakers, through the canceller, to play the voice into.
    pub sink: String,
}

fn pactl(args: &[&str]) -> Result<String, String> {
    let out = Command::new("pactl")
        .args(args)
        .output()
        .map_err(|e| format!("pactl could not run: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The canceller's PipeWire config: it records from `mic` and plays into
/// `speaker` only, never falling back to another device if they go.
fn conf(name: &str, mic: &str, speaker: &str) -> String {
    let q = |s: &str| serde_json::to_string(s).unwrap();
    format!(
        r#"context.spa-libs = {{ audio.convert.* = audioconvert/libspa-audioconvert support.* = support/libspa-support }}
context.modules = [
  {{ name = libpipewire-module-protocol-native }}
  {{ name = libpipewire-module-client-node }}
  {{ name = libpipewire-module-adapter }}
  {{ name = libpipewire-module-echo-cancel
    args = {{
      library.name = aec/libspa-aec-webrtc
      capture.props = {{ node.name = {cap} target.object = {mic} node.dont-fallback = true node.passive = true }}
      source.props = {{ node.name = {src} node.description = "Super Power Horse microphone" }}
      sink.props = {{ node.name = {sink} node.description = "Super Power Horse voice" }}
      playback.props = {{ node.name = {play} target.object = {speaker} node.dont-fallback = true node.passive = true }}
    }}
  }}
]
"#,
        cap = q(&format!("{name}_capture")),
        src = q(&format!("{name}_mic")),
        sink = q(&format!("{name}_speaker")),
        play = q(&format!("{name}_playback")),
        mic = q(mic),
        speaker = q(speaker),
    )
}

impl Echo {
    /// Starts the canceller on `mic` and `speaker` (the default ones when None).
    /// A named microphone with no named speakers is refused: a check's virtual
    /// microphone must never be paired with the real speakers.
    pub fn load(mic: Option<&str>, speaker: Option<&str>) -> Result<Echo, String> {
        if mic.is_some() && speaker.is_none() {
            return Err("A microphone was named, but no speakers.".into());
        }
        let mic = match mic {
            Some(m) => m.to_string(),
            None => pactl(&["get-default-source"])?,
        };
        let speaker = match speaker {
            Some(s) => s.to_string(),
            None => pactl(&["get-default-sink"])?,
        };
        let name = format!("horse_echo_{}", std::process::id());
        let conf_path = std::env::temp_dir().join(format!("{name}.conf"));
        std::fs::write(&conf_path, conf(&name, &mic, &speaker)).map_err(|e| e.to_string())?;
        // PDEATHSIG follows the thread that spawns it: this one lives as long as the canceller
        let (tx, rx) = std::sync::mpsc::channel();
        let path = conf_path.clone();
        std::thread::spawn(move || {
            let child = crate::router::spawn_tied(
                Command::new("pipewire")
                    .arg("-c")
                    .arg(&path)
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null()),
            );
            match child {
                Ok(mut c) => {
                    let _ = tx.send(Ok(c.id() as i32));
                    let _ = c.wait();
                }
                Err(e) => {
                    let _ = tx.send(Err(format!("The echo canceller could not start: {e}")));
                }
            }
        });
        let echo = Echo {
            pid: rx.recv().map_err(|e| e.to_string())??,
            conf: conf_path,
            source: format!("{name}_mic"),
            sink: format!("{name}_speaker"),
        };
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(3) {
            if pactl(&["list", "short", "sources"])?
                .lines()
                .any(|l| l.split('\t').nth(1) == Some(echo.source.as_str()))
            {
                return Ok(echo);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Err("The echo canceller did not start.".into())
    }
}

impl Drop for Echo {
    fn drop(&mut self) {
        unsafe { libc::kill(self.pid, libc::SIGTERM) };
        let _ = std::fs::remove_file(&self.conf);
    }
}

/// The default speakers are headphones: the microphone cannot hear the voice.
pub fn headphones() -> bool {
    let Ok(sink) = pactl(&["get-default-sink"]) else {
        return false;
    };
    let Ok(json) = pactl(&["-f", "json", "list", "sinks"]) else {
        return false;
    };
    on_headphones(&json, &sink)
}

fn on_headphones(json: &str, sink: &str) -> bool {
    let Ok(serde_json::Value::Array(sinks)) = serde_json::from_str(json) else {
        return false;
    };
    sinks.iter().filter(|s| s["name"] == sink).any(|s| {
        let port = s["active_port"].as_str().unwrap_or("").to_lowercase();
        let form = s["properties"]["device.form_factor"].as_str().unwrap_or("");
        port.contains("headphone")
            || port.contains("headset")
            || matches!(form, "headphone" | "headset")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headphones_are_known_by_their_port_or_their_form() {
        let json = r#"[
          {"name": "usb", "active_port": "analog-output-headphones", "properties": {}},
          {"name": "laptop", "active_port": "analog-output-speaker", "properties": {"device.form_factor": "internal"}},
          {"name": "bt", "active_port": null, "properties": {"device.form_factor": "headset"}}
        ]"#;
        assert!(on_headphones(json, "usb"));
        assert!(!on_headphones(json, "laptop"));
        assert!(on_headphones(json, "bt"));
        assert!(!on_headphones(json, "gone"));
        assert!(!on_headphones("not json", "usb"));
    }

    #[test]
    fn the_canceller_hears_and_plays_only_the_devices_it_is_given() {
        let c = conf(
            "horse_echo_7",
            "horse_check_1_mic",
            "horse_check_1_\"speaker",
        );
        assert!(c.contains(r#"capture.props = { node.name = "horse_echo_7_capture" target.object = "horse_check_1_mic" node.dont-fallback = true"#));
        assert!(c.contains(r#"playback.props = { node.name = "horse_echo_7_playback" target.object = "horse_check_1_\"speaker" node.dont-fallback = true"#));
        assert!(c.contains(r#"node.name = "horse_echo_7_mic""#));
        assert!(c.contains(r#"node.name = "horse_echo_7_speaker""#));
    }

    #[test]
    fn a_named_microphone_never_meets_the_real_speakers() {
        assert!(Echo::load(Some("horse_check_1_mic"), None).is_err());
    }
}
