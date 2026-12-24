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
    driver = (platform nightly).buildRustPackage {
      pname = "foli-lint-driver";
      version = "0.1.0";
      src = source ../driver;
      cargoLock.lockFile = ../driver/Cargo.lock;
    };
    launcher = (platform stable).buildRustPackage {
      pname = "cargo-foli-lint";
      version = "0.1.0";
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
  in {
    packages.default = launcher;
  };
}
