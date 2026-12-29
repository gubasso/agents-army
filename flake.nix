{
  description = "Lead many sessions of coding agents on one computer";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    # The empty follows cuts the older release that each tool pins for its own
    # development.
    spec-driven-docs = {
      url = "github:gubasso/spec-driven-docs/v0.20.2";
      inputs.nixpkgs.follows = "nixpkgs";
      inputs.spec-driven-docs.follows = "";
    };
    release-kit = {
      url = "github:gubasso/release-kit/v0.12.7";
      inputs.nixpkgs.follows = "nixpkgs";
      inputs.release-kit.follows = "";
    };
  };

  outputs =
    {
      nixpkgs,
      rust-overlay,
      spec-driven-docs,
      release-kit,
      ...
    }:
    let
      inherit (nixpkgs) lib;
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forEachSystem =
        f:
        lib.genAttrs systems (
          system:
          f (
            import nixpkgs {
              inherit system;
              overlays = [ rust-overlay.overlays.default ];
            }
          )
        );
    in
    {
      packages = forEachSystem (pkgs: {
        default = pkgs.callPackage ./nix/package.nix { };
      });

      checks = forEachSystem (pkgs: {
        package = pkgs.callPackage ./nix/package.nix { };
      });

      devShells = forEachSystem (
        pkgs:
        let
          inherit (pkgs.stdenv.hostPlatform) system;
        in
        {
          default = pkgs.mkShell {
            packages = [
              # The shells of the tests of the completion. The bash that a
              # devshell has by default cannot complete.
              pkgs.bashInteractive
              pkgs.fish
              pkgs.zsh
              # The version, the components, and the targets come from the file
              # that cargo and the editors read too.
              (pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml)
              pkgs.cargo-deny
              pkgs.cargo-dist
              pkgs.cargo-mutants
              pkgs.cargo-nextest
              # The session bus of the tests with a notification.
              pkgs.dbus
              pkgs.just
              pkgs.lychee
              pkgs.nixfmt
              # The runtime of the markdownlint hook.
              pkgs.nodejs
              pkgs.release-plz
              pkgs.statix
            ]
            # Both tools ship a package for x86_64 only.
            ++ lib.optionals (system == "x86_64-linux") [
              release-kit.packages.${system}.default
              spec-driven-docs.packages.${system}.default
            ];
          };
        }
      );

      formatter = forEachSystem (pkgs: pkgs.nixfmt);
    };
}
