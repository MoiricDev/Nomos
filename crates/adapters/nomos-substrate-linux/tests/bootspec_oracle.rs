//! Verifier oracle tests for `nomos_substrate_linux::nix` (`org.nixos.bootspec.v1` and
//! atomic profile symlink swapping).

use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;

use nomos_core::nix::store_path::StorePathBasename;
use nomos_substrate::nix::{GenerationControl, GenerationError};
use nomos_substrate_linux::nix::{LinuxGenerationControl, parse_bootspec_v1};

const HASH_A: &str = "0123456789abcdfghijklmnpqrsvwxyz";
const HASH_B: &str = "zyxwvsrqpnmlkjihgfdcba9876543210";

struct TempRoot(PathBuf);

impl TempRoot {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "nomos-bootspec-oracle-{label}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp root");
        Self(dir)
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn parses_nixos_bootspec_v1_with_specialisations() {
    let toplevel = format!("/nix/store/{HASH_A}-nixos-system-blade-26.11");
    let raw = format!(
        r#"{{
  "org.nixos.bootspec.v1": {{
    "toplevel": "{toplevel}",
    "label": "NixOS 26.11 (Yarara)",
    "kernel": "/nix/store/{HASH_B}-linux-6.12/bzImage",
    "init": "{toplevel}/init",
    "system": "x86_64-linux"
  }},
  "org.nixos.specialisation.v1": {{
    "workstation": {{
      "org.nixos.bootspec.v1": {{
        "toplevel": "/nix/store/{HASH_B}-nixos-system-blade-workstation",
        "label": "Workstation"
      }}
    }},
    "minimal": {{
      "org.nixos.bootspec.v1": {{
        "toplevel": "/nix/store/{HASH_B}-nixos-system-blade-minimal",
        "label": "Minimal"
      }}
    }}
  }}
}}"#
    );

    let summary = parse_bootspec_v1(&raw).expect("valid bootspec.v1");
    assert_eq!(summary.toplevel.canonical_path(), toplevel);
    assert_eq!(summary.label, "NixOS 26.11 (Yarara)");
    assert_eq!(
        summary.specialisations,
        vec!["minimal".to_string(), "workstation".to_string()]
    );

    assert!(matches!(
        parse_bootspec_v1(r#"{"other": {}}"#),
        Err(GenerationError::Parse(_))
    ));
}

#[test]
fn atomic_profile_symlink_swap_and_observe_in_temp_root() {
    let root = TempRoot::new("swap");
    let toplevel_41 = StorePathBasename::new(&format!("{HASH_A}-nixos-system-gen41")).unwrap();
    let toplevel_42 = StorePathBasename::new(&format!("{HASH_B}-nixos-system-gen42")).unwrap();

    // Seed /run/{booted,current}-system and boot.json inside the store path.
    fs::create_dir_all(root.0.join("run")).unwrap();
    let store_41_dir = root.0.join("nix/store").join(toplevel_41.as_str());
    fs::create_dir_all(&store_41_dir).unwrap();
    fs::write(
        store_41_dir.join("boot.json"),
        format!(
            r#"{{"org.nixos.bootspec.v1":{{"toplevel":"{}","label":"Gen 41"}}}}"#,
            toplevel_41.canonical_path()
        ),
    )
    .unwrap();
    symlink(
        toplevel_41.canonical_path(),
        root.0.join("run/booted-system"),
    )
    .unwrap();
    symlink(
        toplevel_41.canonical_path(),
        root.0.join("run/current-system"),
    )
    .unwrap();

    let mut ctrl = LinuxGenerationControl::with_root(root.0.clone());
    ctrl.swap_profile_link("system", &toplevel_41, 41)
        .expect("initial profile swap");

    let obs1 = ctrl.observe_generation("system").expect("observe gen 41");
    assert_eq!(obs1.booted_system, Some(toplevel_41.clone()));
    assert_eq!(obs1.current_system, Some(toplevel_41));
    assert_eq!(obs1.active_generation, Some(41));
    assert_eq!(
        obs1.bootspec.as_ref().map(|b| b.label.as_str()),
        Some("Gen 41")
    );

    // Atomic swap to generation 42.
    ctrl.swap_profile_link("system", &toplevel_42, 42)
        .expect("swap to gen 42");
    let obs2 = ctrl.observe_generation("system").expect("observe gen 42");
    assert_eq!(obs2.active_generation, Some(42));
    assert_eq!(obs2.active_toplevel, Some(toplevel_42));
}
