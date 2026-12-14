//! The horse frames and tray icons are generated once and committed.
use std::path::PathBuf;

fn assets() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/horse")
}

#[test]
fn frames_json_has_twelve_traced_frames() {
    let text = std::fs::read_to_string(assets().join("frames.json")).unwrap();
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    for k in 1..=12 {
        let pts = v[k.to_string()]["pts"]
            .as_array()
            .unwrap_or_else(|| panic!("frame {k} missing"));
        assert!(pts.len() >= 100, "frame {k} has {} points", pts.len());
    }
}

#[test]
fn tray_icons_exist_at_44_pixels() {
    let mut names = vec!["still".to_string()];
    names.extend(["1", "4", "5", "6", "7", "8", "9", "10", "11"].map(String::from));
    for n in names {
        for variant in ["", "-dark"] {
            let p = assets().join(format!("tray-{n}{variant}.png"));
            let b = std::fs::read(&p).unwrap_or_else(|_| panic!("{} missing", p.display()));
            assert_eq!(&b[1..4], b"PNG");
            let w = u32::from_be_bytes(b[16..20].try_into().unwrap());
            let h = u32::from_be_bytes(b[20..24].try_into().unwrap());
            assert_eq!((w, h), (44, 44), "{}", p.display());
        }
    }
}
