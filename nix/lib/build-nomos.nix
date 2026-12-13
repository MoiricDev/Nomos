{ pkgs }:

let
  rustVersion = "1.100.1";

  fetchRustTarball = component: sha256:
    pkgs.fetchurl {
      url = "https://static.rust-lang.org/dist/${component}-${rustVersion}-x86_64-unknown-linux-gnu.tar.xz";
      inherit sha256;
    };

  tarballs = [
    {
      src = fetchRustTarball "rustc" "e8e8f0a79da23a7526aea34f2da59e96ea8f51e4ef5e5a3831f71f41e63a495e";
      subdir = "rustc";
    }
    {
      src = fetchRustTarball "cargo" "f0a81f7ea2e3238e85fadb3b9f5bc03111ed368697a04dd350567f6ed836d638";
      subdir = "cargo";
    }
    {
      src = fetchRustTarball "rust-std" "27c6ff8ce7d6a968dc98c74e0c214a92a1e7b61d7c2b027189040bc649a4bdc1";
      subdir = "rust-std-x86_64-unknown-linux-gnu";
    }
    {
      src = pkgs.fetchurl {
        url = "https://static.rust-lang.org/dist/rust-std-${rustVersion}-x86_64-unknown-linux-musl.tar.xz";
        sha256 = "077a34ee391534782ff4b33e7d47f9517f694b92ae7c60e2a8526cce043da8ad";
      };
      subdir = "rust-std-x86_64-unknown-linux-musl";
    }
  ];

  rustToolchain = pkgs.stdenv.mkDerivation {
    pname = "nomos-rust-toolchain";
    version = rustVersion;
    dontUnpack = true;
    nativeBuildInputs = [ pkgs.autoPatchelfHook ];
    buildInputs = [ pkgs.stdenv.cc.cc.lib pkgs.zlib ];
    installPhase = ''
      mkdir -p "$out"
      ${pkgs.lib.concatMapStringsSep "\n" (t: ''
        tar -xJf ${t.src} --strip-components=2 -C "$out" --wildcards '*/${t.subdir}/*'
      '') tarballs}
    '';
  };

  cargoVendorDir = pkgs.rustPlatform.importCargoLock {
    lockFile = ../../Cargo.lock;
  };

  cargoMeta = builtins.fromTOML (builtins.readFile ../../Cargo.toml);
  nomosVersion = cargoMeta.workspace.package.version;

  mkNomosBin = pname:
    pkgs.stdenv.mkDerivation {
      inherit pname;
      version = nomosVersion;
      src = ../..;

      nativeBuildInputs = [
        rustToolchain
        pkgs.pkg-config
      ];

      buildInputs = [
        pkgs.sqlite
      ];

      configurePhase = ''
        export HOME="$TMPDIR/home"
        export CARGO_HOME="$TMPDIR/cargo-home"
        mkdir -p "$HOME" "$CARGO_HOME"
        sed 's|directory = "cargo-vendor-dir"|directory = "${cargoVendorDir}"|g' \
          "${cargoVendorDir}/.cargo/config.toml" > "$CARGO_HOME/config.toml"
        export CC="${pkgs.stdenv.cc}/bin/cc"
        export RUSTC="${rustToolchain}/bin/rustc"
      '';

      buildPhase = ''
        cargo build --release --frozen --offline -p ${pname} --bin ${pname}
      '';

      installPhase = ''
        install -Dm755 "target/release/${pname}" "$out/bin/${pname}"
      '';

      meta.mainProgram = pname;
    };
in
{
  nomos-cell = mkNomosBin "nomos-cell";
  nomos-loom = mkNomosBin "nomos-loom";
  nomos-ctl = mkNomosBin "nomos-ctl";
  nomos-offload-worker = mkNomosBin "nomos-offload-worker";
}
