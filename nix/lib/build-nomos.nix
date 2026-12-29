{ pkgs }:

let
  rustVersion = "1.101.0";

  fetchRustTarball = component: sha256:
    pkgs.fetchurl {
      url = "https://static.rust-lang.org/dist/${component}-${rustVersion}-x86_64-unknown-linux-gnu.tar.xz";
      inherit sha256;
    };

  tarballs = [
    {
      src = fetchRustTarball "rustc" "e4b015cbd2cc8abd44ab79e97f813e9f6053069ef1cb3093829d2f25e1a6baed";
      subdir = "rustc";
    }
    {
      src = fetchRustTarball "cargo" "3e345d27736d3fd84da125f6d9023c493bceaa3a8a6d5007cb3988a28fbca20e";
      subdir = "cargo";
    }
    {
      src = fetchRustTarball "rust-std" "6114df92459b012144a6cdefd7779549344a115cb145d55541a51cba7719b3b4";
      subdir = "rust-std-x86_64-unknown-linux-gnu";
    }
    {
      src = pkgs.fetchurl {
        url = "https://static.rust-lang.org/dist/rust-std-${rustVersion}-x86_64-unknown-linux-musl.tar.xz";
        sha256 = "51845309afbdfe1f5b4139f82c9843ad848ad3f909a54feb7ed5f5d28f60d368";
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
