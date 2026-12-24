{
  perSystem = {
    config,
    pkgs,
    stable,
    nightly,
    ...
  }: {
    devShells.default = pkgs.mkShell {
      packages = [stable config.packages.default pkgs.zensical];
      FOLI_LINT_SYSROOT = nightly;
    };
    devShells.driver = pkgs.mkShell {
      packages = [nightly];
    };
  };
}
