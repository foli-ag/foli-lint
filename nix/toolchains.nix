{inputs, ...}: {
  perSystem = {pkgs, ...}: let
    rust = inputs.rust-overlay.lib.mkRustBin {} pkgs;
  in {
    _module.args.stable = rust.stable."1.100.1".minimal.override {
      extensions = ["clippy" "rustfmt"];
    };
    _module.args.nightly = rust.fromRustupToolchainFile ../driver/rust-toolchain.toml;
  };
}
