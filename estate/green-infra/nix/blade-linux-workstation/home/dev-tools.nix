# Developer toolchain environment & Cargo/sccache configuration
{ config, pkgs, ... }:
let
  homeDir = config.home.homeDirectory;
in
{
  # Curated utility packages available in the Nix profile alongside Fedora RPMs
  home.packages = with pkgs; [
    jq
    ripgrep
    fd
    duperemove
  ];

  # Rust/sccache session environment (mirrors ~/.config/environment.d/10-rust-build.conf)
  home.file.".config/environment.d/10-rust-build.conf".text = ''
    SCCACHE_DIR=/data/sccache
    SCCACHE_CACHE_SIZE=32G
    SCCACHE_IDLE_TIMEOUT=600
    MALLOC_ARENA_MAX=2
    MALLOC_TRIM_THRESHOLD_=131072
  '';

  # Shared Cargo build layout on /data with sccache + wild-ld (8 jobs leaves 4 threads for UI)
  home.file.".cargo/config.toml".text = ''
    [build]
    target-dir = "/data/cargo-target"
    jobs = 8
    incremental = false
    rustc-wrapper = "${homeDir}/.local/bin/sccache-wrap"

    [env]
    SCCACHE_DIR = "/data/sccache"
    SCCACHE_CACHE_SIZE = "32G"
    SCCACHE_IDLE_TIMEOUT = "600"

    [target.x86_64-unknown-linux-gnu]
    rustflags = [
      "-C", "linker-features=-lld",
      "-C", "link-arg=-B${homeDir}/.local/libexec/wild-ld",
      "-C", "link-arg=-fno-use-linker-plugin",
    ]

    [profile.dev]
    debug = 0
    strip = "debuginfo"

    [profile.dev.build-override]
    debug = 0

    [profile.test]
    debug = 0
    strip = "debuginfo"

    [profile.bench]
    debug = 0
  '';
}
