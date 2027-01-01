{
  description = "Ecumene: Political World Map";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
      each = f: nixpkgs.lib.genAttrs systems (s: f nixpkgs.legacyPackages.${s});
    in
    {
      packages = each (pkgs: rec {
        ecumene = pkgs.rustPlatform.buildRustPackage {
          pname = "ecumene";
          version = "0.1.0";
          src = pkgs.lib.fileset.toSource {
            root = ./.;
            fileset = pkgs.lib.fileset.unions [ ./Cargo.toml ./Cargo.lock ./crates ./assets ./data ./po ];
          };
          cargoLock.lockFile = ./Cargo.lock;
          buildType = "dist";
          cargoBuildFlags = [ "-p" "atlas-app" ];
          cargoTestFlags = [ "-p" "atlas-app" "-p" "atlas-core" ];
          nativeBuildInputs = with pkgs; [ pkg-config wrapGAppsHook4 gettext glib ];
          buildInputs = with pkgs; [ alsa-lib gtk4 libadwaita openssl ];
          ECUMENE_DATADIR = "${placeholder "out"}/share/ecumene";
          ECUMENE_LOCALEDIR = "${placeholder "out"}/share/locale";
          postInstall = ''
            id=io.github.yaroslavpanasiuk.Ecumene
            data=crates/atlas-app/data
            install -Dm644 assets/world.ecu assets/history.ecu assets/subdivisions.ecu -t $out/share/ecumene
            install -Dm644 $data/$id.desktop -t $out/share/applications
            install -Dm644 $data/$id.metainfo.xml -t $out/share/metainfo
            install -Dm644 $data/$id.svg -t $out/share/icons/hicolor/scalable/apps
            install -Dm644 $data/$id.gschema.xml -t $out/share/glib-2.0/schemas
            glib-compile-schemas --strict $out/share/glib-2.0/schemas
            for po in po/*.po; do
              [ -e "$po" ] || continue
              dir=$out/share/locale/$(basename "$po" .po)/LC_MESSAGES
              mkdir -p "$dir" && msgfmt "$po" -o "$dir/ecumene.mo"
            done
          '';
          # Without the compiled schema the program cannot start.
          doInstallCheck = true;
          installCheckPhase = ''
            schemas=$(find $out/share -name gschemas.compiled -printf '%h\n')
            gsettings --schemadir "$schemas" list-keys io.github.yaroslavpanasiuk.Ecumene
            test -s $out/share/ecumene/history.ecu
            test -s $out/share/ecumene/subdivisions.ecu
          '';
          meta = {
            description = "Political world map that works offline";
            license = pkgs.lib.licenses.gpl3Plus;
            mainProgram = "ecumene";
          };
        };
        default = ecumene;
      });

      devShells = each (pkgs: {
        default = pkgs.mkShell {
          nativeBuildInputs = with pkgs; [
            cargo rustc rustfmt clippy pkg-config gettext
            desktop-file-utils appstream glib wrapGAppsHook4
          ];
          buildInputs = with pkgs; [ alsa-lib gtk4 libadwaita openssl ];
        };
      });
    };
}
