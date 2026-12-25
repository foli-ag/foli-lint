{
  perSystem = {
    config,
    pkgs,
    stable,
    ...
  }: {
    checks.rules = pkgs.stdenv.mkDerivation {
      name = "foli-lint-rules";
      src = pkgs.lib.cleanSourceWith {
        src = ../tests/rules;
        filter = path: _: baseNameOf path != "target";
      };
      cargoDeps = pkgs.rustPlatform.importCargoLock {lockFile = ../tests/rules/Cargo.lock;};
      nativeBuildInputs = [stable config.packages.default pkgs.rustPlatform.cargoSetupHook pkgs.jq];
      buildPhase = "bash check.sh --locked";
      installPhase = "touch $out";
    };
    checks.notes-api = pkgs.stdenv.mkDerivation {
      name = "foli-lint-notes-api";
      src = pkgs.lib.cleanSourceWith {
        src = ../examples/notes-api;
        filter = path: _: baseNameOf path != "target";
      };
      cargoDeps = pkgs.rustPlatform.importCargoLock {lockFile = ../examples/notes-api/Cargo.lock;};
      nativeBuildInputs = [stable config.packages.default pkgs.rustPlatform.cargoSetupHook];
      buildPhase = ''
        cargo test --locked
        cargo foli-lint -- --locked
      '';
      installPhase = "touch $out";
    };
  };
}
