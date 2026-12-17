{
  description = "CLI tool and GTK window for WLmouse gaming mice. Configure DPI, polling rate, LOD, and other settings without the browser-based web app.";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = {
    self,
    nixpkgs,
    rust-overlay,
  }: let
    systems = ["x86_64-linux" "aarch64-linux"];
    forAllSystems = nixpkgs.lib.genAttrs systems;
    pkgsFor = system:
      import nixpkgs {
        inherit system;
        overlays = [(import rust-overlay)];
      };
    cargoToml = builtins.fromTOML (builtins.readFile ./Cargo.toml);
  in {
    packages = forAllSystems (system: let
      pkgs = pkgsFor system;
      fs = nixpkgs.lib.fileset;
      mkWlMouse = {gui}:
        pkgs.rustPlatform.buildRustPackage {
          pname =
            if gui
            then "wl-mouse"
            else "wl-mouse-cli";
          version = cargoToml.package.version;

          src = fs.toSource {
            root = ./.;
            fileset = fs.unions [
              ./Cargo.toml
              ./Cargo.lock
              ./src
              ./data
              ./udev
            ];
          };

          cargoLock = {
            lockFile = ./Cargo.lock;
          };

          buildNoDefaultFeatures = !gui;

          nativeBuildInputs = [pkgs.pkg-config] ++ nixpkgs.lib.optional gui pkgs.wrapGAppsHook4;
          buildInputs = [pkgs.udev] ++ nixpkgs.lib.optionals gui [pkgs.gtk4 pkgs.libadwaita];

          postInstall =
            ''
              install -Dm644 udev/70-wl-mouse.rules $out/lib/udev/rules.d/70-wl-mouse.rules
            ''
            + nixpkgs.lib.optionalString gui ''
              install -Dm644 data/wl-mouse.desktop $out/share/applications/wl-mouse.desktop
            '';

          meta = with nixpkgs.lib; {
            description = "Configure WLmouse gaming mice (DPI, polling rate, LOD, buttons, macros, lighting) from the command line or a GTK window.";
            homepage = "https://heliopolis.live/creations/wl-mouse";
            license = licenses.agpl3Plus;
            platforms = platforms.linux;
            mainProgram = "wl-mouse";
            maintainers = [];
          };
        };
    in {
      wl-mouse = mkWlMouse {gui = true;};
      wl-mouse-cli = mkWlMouse {gui = false;};
      default = self.packages.${system}.wl-mouse;
    });

    checks = forAllSystems (system: {
      default = self.packages.${system}.wl-mouse;
      cli = self.packages.${system}.wl-mouse-cli;
    });

    nixosModules.default = {
      config,
      lib,
      pkgs,
      ...
    }: let
      cfg = config.programs.wl-mouse;
    in {
      options.programs.wl-mouse = {
        enable = lib.mkEnableOption "wl-mouse and its udev rule for WLmouse devices";
        package = lib.mkOption {
          type = lib.types.package;
          default = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
          defaultText = lib.literalExpression "wl-mouse.packages.\${pkgs.stdenv.hostPlatform.system}.default";
          description = "The wl-mouse package to install.";
        };
      };

      config = lib.mkIf cfg.enable {
        environment.systemPackages = [cfg.package];
        services.udev.packages = [cfg.package];
      };
    };

    devShells = forAllSystems (system: let
      pkgs = pkgsFor system;

      rustToolchain = pkgs.rust-bin.stable."1.96.0".default.override {
        extensions = ["rust-src" "rust-analyzer"];
      };
    in {
      default = pkgs.mkShell {
        inputsFrom = [self.packages.${system}.wl-mouse];
        nativeBuildInputs = [rustToolchain];

        shellHook = ''
          export PKG_CONFIG_PATH="${pkgs.udev.dev}/lib/pkgconfig:$PKG_CONFIG_PATH"
        '';
      };
    });
  };
}
