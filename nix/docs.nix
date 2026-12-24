{
  perSystem = {
    config,
    pkgs,
    ...
  }: {
    packages.docs = pkgs.stdenvNoCC.mkDerivation {
      name = "foli-lint-docs";
      src = pkgs.lib.fileset.toSource {
        root = ../.;
        fileset = pkgs.lib.fileset.unions [../docs ../zensical.toml];
      };
      nativeBuildInputs = [pkgs.zensical];
      buildPhase = "zensical build --strict";
      installPhase = "cp -r site $out";
    };
    checks.docs = config.packages.docs;
  };
}
