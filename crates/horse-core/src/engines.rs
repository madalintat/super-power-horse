//! The official llama.cpp build for this machine: which one, where it comes
//! from, and proof it arrived intact (GitHub's published sha256 digest).
use crate::machine::{Machine, Vendor};
use sha2::{Digest, Sha256};
use std::io;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const LLAMA_BUILD: &str = "b13171";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    Cuda12,
    Cuda13,
    Vulkan,
    Rocm,
    Cpu,
}

impl Variant {
    pub fn as_str(self) -> &'static str {
        match self {
            Variant::Cuda12 => "cuda-12.8",
            Variant::Cuda13 => "cuda-13.5",
            Variant::Vulkan => "vulkan",
            Variant::Rocm => "rocm-10.0",
            Variant::Cpu => "cpu",
        }
    }
}

/// CUDA when an NVIDIA driver new enough is present (13.x needs 580+, 12.8
/// needs 570+), else Vulkan for any discrete card, else the CPU build.
/// ROCm is never picked automatically yet: Vulkan covers AMD cards.
pub fn variant_for(m: &Machine) -> Variant {
    let has = |v: Vendor| m.cards.iter().any(|c| c.vendor == v);
    let major = m
        .nvidia_driver
        .as_deref()
        .and_then(|d| d.split('.').next()?.parse::<u32>().ok());
    match major {
        Some(d) if has(Vendor::Nvidia) && d >= 580 => Variant::Cuda13,
        Some(d) if has(Vendor::Nvidia) && d >= 570 => Variant::Cuda12,
        _ if has(Vendor::Nvidia) || has(Vendor::Amd) => Variant::Vulkan,
        _ => Variant::Cpu,
    }
}

pub fn asset_names(build: &str, v: Variant) -> Vec<String> {
    match v {
        Variant::Cpu => vec![format!("llama-{build}-bin-ubuntu-x64.tar.gz")],
        Variant::Cuda12 | Variant::Cuda13 => vec![
            format!("llama-{build}-bin-ubuntu-{}-x64.tar.gz", v.as_str()),
            format!("cudart-llama-{build}-bin-ubuntu-{}-x64.tar.gz", v.as_str()),
        ],
        _ => vec![format!(
            "llama-{build}-bin-ubuntu-{}-x64.tar.gz",
            v.as_str()
        )],
    }
}

pub fn sha256_hex(path: &Path) -> io::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    io::copy(&mut f, &mut h)?;
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Checks a download against GitHub's `sha256:<hex>` digest; a mismatch deletes it.
pub fn verify(path: &Path, digest: &str) -> Result<(), String> {
    let want = digest
        .strip_prefix("sha256:")
        .unwrap_or(digest)
        .to_lowercase();
    match sha256_hex(path) {
        Ok(got) if got == want => Ok(()),
        _ => {
            let _ = std::fs::remove_file(path);
            Err("The download was damaged and was deleted. Try again.".into())
        }
    }
}

/// Where the app keeps its data: `<data dir>/super-power-horse`.
pub fn data_root() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("super-power-horse")
}

fn find_file(dir: &Path, name: &str) -> Option<PathBuf> {
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        if p.is_dir() {
            if let Some(f) = find_file(&p, name) {
                return Some(f);
            }
        } else if p.file_name().is_some_and(|n| n == name) {
            return Some(p);
        }
    }
    None
}

/// Unpacks a .tar.gz into `dest`, dropping each entry's top folder so the
/// engine and its CUDA runtime land side by side.
fn unpack(archive: &Path, dest: &Path) -> io::Result<()> {
    let mut t = tar::Archive::new(flate2::read::GzDecoder::new(std::fs::File::open(archive)?));
    for entry in t.entries()? {
        let mut e = entry?;
        let path = e.path()?.into_owned();
        let mut comps = path.components();
        if path.components().count() > 1 {
            comps.next();
        }
        let rel = comps.as_path();
        if rel.as_os_str().is_empty()
            || rel
                .components()
                .any(|c| !matches!(c, std::path::Component::Normal(_)))
        {
            continue; // never write outside dest
        }
        let out = dest.join(rel);
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)?;
        }
        e.unpack(&out)?;
    }
    Ok(())
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(60))
        .user_agent("super-power-horse")
        .build()
}

fn download(
    url: &str,
    to: &Path,
    done: &mut u64,
    total: u64,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Result<(), String> {
    let fail = |e: String| format!("Could not download the engine: {e}");
    let resp = agent().get(url).call().map_err(|e| fail(e.to_string()))?;
    let mut r = resp.into_reader();
    let mut f = std::fs::File::create(to).map_err(|e| fail(e.to_string()))?;
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = r.read(&mut buf).map_err(|e| fail(e.to_string()))?;
        if n == 0 {
            return Ok(());
        }
        f.write_all(&buf[..n]).map_err(|e| fail(e.to_string()))?;
        *done += n as u64;
        on_progress(*done, total);
    }
}

/// Path to `llama-server` under `<root>/engines/<build>-<variant>/`, downloading
/// and verifying the official build first when it is not there yet.
pub fn ensure_llama_in(
    m: &Machine,
    root: &Path,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Result<PathBuf, String> {
    let v = variant_for(m);
    let dir = root
        .join("engines")
        .join(format!("{LLAMA_BUILD}-{}", v.as_str()));
    if let Some(bin) = find_file(&dir, "llama-server") {
        return Ok(bin);
    }
    let part = dir.with_extension("part");
    let _ = std::fs::remove_dir_all(&part);
    std::fs::create_dir_all(&part).map_err(|e| e.to_string())?;
    let result = (|| {
        let url =
            format!("https://api.github.com/repos/ggml-org/llama.cpp/releases/tags/{LLAMA_BUILD}");
        let release: serde_json::Value = agent()
            .get(&url)
            .call()
            .map_err(|e| format!("Could not reach GitHub for the engine: {e}"))?
            .into_json()
            .map_err(|e| e.to_string())?;
        let assets = release["assets"].as_array().cloned().unwrap_or_default();
        let wanted: Vec<(String, String, u64)> = asset_names(LLAMA_BUILD, v)
            .iter()
            .map(|name| {
                let a = assets
                    .iter()
                    .find(|a| a["name"] == name.as_str())
                    .ok_or(format!(
                        "The engine file {name} is missing from the release."
                    ))?;
                let digest = a["digest"].as_str().ok_or(format!(
                    "The release has no checksum for {name}, so it was not downloaded."
                ))?;
                Ok((
                    a["browser_download_url"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                    digest.to_string(),
                    a["size"].as_u64().unwrap_or(0),
                ))
            })
            .collect::<Result<_, String>>()?;
        let total = wanted.iter().map(|w| w.2).sum();
        let mut done = 0;
        for (i, (url, digest, _)) in wanted.iter().enumerate() {
            let file = part.join(format!("asset-{i}.tar.gz"));
            download(url, &file, &mut done, total, on_progress)?;
            verify(&file, digest)?;
            unpack(&file, &part).map_err(|e| format!("Could not unpack the engine: {e}"))?;
            let _ = std::fs::remove_file(&file);
        }
        std::fs::rename(&part, &dir).map_err(|e| e.to_string())?;
        find_file(&dir, "llama-server")
            .ok_or_else(|| "The engine download has no llama-server in it.".to_string())
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&part);
    }
    result
}

pub fn ensure_llama(m: &Machine, on_progress: &mut dyn FnMut(u64, u64)) -> Result<PathBuf, String> {
    ensure_llama_in(m, &data_root(), on_progress)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardware::{GpuKind, Hardware};
    use crate::machine::{Card, MachineClass};

    fn machine(cards: Vec<Card>, driver: Option<&str>) -> Machine {
        Machine {
            hw: Hardware {
                total_ram: 31 << 30,
                gpu: GpuKind::Cpu,
            },
            cards,
            nvidia_driver: driver.map(String::from),
            class: MachineClass::Gpu4,
        }
    }
    fn card(vendor: Vendor) -> Card {
        Card {
            vendor,
            name: "x".into(),
            vram: 4 << 30,
        }
    }
    fn nvidia(driver: &str) -> Machine {
        machine(
            vec![card(Vendor::Nvidia), card(Vendor::Intel)],
            Some(driver),
        )
    }
    fn tmp_file(bytes: &[u8]) -> (tempfile::TempDir, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("f.tar.gz");
        std::fs::write(&p, bytes).unwrap();
        (d, p)
    }

    #[test]
    fn nvidia_driver_620_gets_cuda13() {
        assert_eq!(variant_for(&nvidia("620.85.02")), Variant::Cuda13);
    }
    #[test]
    fn nvidia_driver_570_gets_cuda12() {
        assert_eq!(variant_for(&nvidia("570.10")), Variant::Cuda12);
    }
    #[test]
    fn old_nvidia_driver_gets_vulkan() {
        assert_eq!(variant_for(&nvidia("535.1")), Variant::Vulkan);
    }
    #[test]
    fn nvidia_card_without_driver_gets_vulkan() {
        assert_eq!(
            variant_for(&machine(vec![card(Vendor::Nvidia)], None)),
            Variant::Vulkan
        );
    }
    #[test]
    fn amd_card_gets_vulkan() {
        assert_eq!(
            variant_for(&machine(vec![card(Vendor::Amd)], None)),
            Variant::Vulkan
        );
    }
    #[test]
    fn no_card_gets_cpu() {
        assert_eq!(variant_for(&machine(vec![], None)), Variant::Cpu);
    }
    #[test]
    fn cuda13_assets_include_cudart() {
        assert_eq!(
            asset_names("b13171", Variant::Cuda13),
            vec![
                "llama-b13171-bin-ubuntu-cuda-13.5-x64.tar.gz".to_string(),
                "cudart-llama-b13171-bin-ubuntu-cuda-13.5-x64.tar.gz".to_string()
            ]
        );
    }
    #[test]
    fn vulkan_and_cpu_asset_names() {
        assert_eq!(
            asset_names("b13171", Variant::Vulkan),
            vec!["llama-b13171-bin-ubuntu-vulkan-x64.tar.gz".to_string()]
        );
        assert_eq!(
            asset_names("b13171", Variant::Cpu),
            vec!["llama-b13171-bin-ubuntu-x64.tar.gz".to_string()]
        );
    }
    #[test]
    fn damaged_download_is_deleted() {
        let (_d, f) = tmp_file(b"not the engine");
        assert_eq!(
            verify(&f, "sha256:00").unwrap_err(),
            "The download was damaged and was deleted. Try again."
        );
        assert!(!f.exists());
    }
    #[test]
    fn good_download_passes() {
        let (_d, f) = tmp_file(b"abc");
        assert!(verify(
            &f,
            "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        )
        .is_ok());
        assert!(f.exists());
    }

    #[test]
    #[ignore]
    fn live_download() {
        let d = tempfile::tempdir().unwrap();
        let bin = ensure_llama_in(&crate::machine::detect(), d.path(), &mut |_, _| {}).unwrap();
        let out = std::process::Command::new(&bin)
            .arg("--version")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stderr).to_string()
            + &String::from_utf8_lossy(&out.stdout);
        assert!(text.contains("13171"), "{text}");
    }
}
