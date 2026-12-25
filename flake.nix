{
  description = "Ecumene: Political World Map";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
      each = f: nixpkgs.lib.genAttrs systems (s: f nixpkgs.legacyPackages.${s});
    in
    {
      devShells = each (pkgs: {
        default = pkgs.mkShell {
          nativeBuildInputs = with pkgs; [
            cargo rustc rustfmt clippy pkg-config gettext
            desktop-file-utils appstream glib wrapGAppsHook4
          ];
          buildInputs = with pkgs; [ gtk4 libadwaita ];
        };
      });
    };
}
