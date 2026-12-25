{
  perSystem = {
    pkgs,
    stable,
    nightly,
    ...
  }: let
    platform = rust:
      pkgs.makeRustPlatform {
        cargo = rust;
        rustc = rust;
      };
    source = root:
      pkgs.lib.fileset.toSource {
        inherit root;
        fileset = pkgs.lib.fileset.unions [
          (root + "/Cargo.toml")
          (root + "/Cargo.lock")
          (root + "/src")
        ];
      };
    version = manifest: (pkgs.lib.importTOML manifest).package.version;
    driver = (platform nightly).buildRustPackage {
      pname = "foli-lint-driver";
      version = version ../driver/Cargo.toml;
      src = source ../driver;
      cargoLock.lockFile = ../driver/Cargo.lock;
    };
    launcher = (platform stable).buildRustPackage {
      pname = "cargo-foli-lint";
      version = version ../Cargo.toml;
      src = source ../.;
      cargoLock.lockFile = ../Cargo.lock;
      nativeBuildInputs = [pkgs.makeWrapper];
      postInstall = ''
        wrapProgram "$out/bin/cargo-foli-lint" \
          --set FOLI_LINT_SYSROOT ${nightly} \
          --set FOLI_LINT_DRIVER ${driver}/bin/foli-lint-driver
      '';
      meta.mainProgram = "cargo-foli-lint";
    };
    lint = package:
      package.overrideAttrs {
        name = "${package.pname}-lint";
        buildPhase = ''
          cargo fmt --check
          cargo clippy --locked --all-targets -- --deny warnings
        '';
        doCheck = false;
        installPhase = "touch $out";
      };
  in {
    packages.default = launcher;
    checks.launcher-lint = lint launcher;
    checks.driver-lint = lint driver;
  };
}
