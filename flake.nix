{
  description = "Lead many sessions of coding agents on one computer";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    # Each tool takes the shared inputs of this flake, and the two tools take
    # each other. The empty follows cuts the older release that each tool pins
    # of itself.
    spec-driven-docs = {
      url = "github:gubasso/spec-driven-docs/v0.20.2";
      inputs = {
        nixpkgs.follows = "nixpkgs";
        rust-overlay.follows = "rust-overlay";
        release-kit.follows = "release-kit";
        spec-driven-docs.follows = "";
      };
    };
    release-kit = {
      url = "github:gubasso/release-kit/v0.12.7";
      inputs = {
        nixpkgs.follows = "nixpkgs";
        rust-overlay.follows = "rust-overlay";
        spec-driven-docs.follows = "spec-driven-docs";
        release-kit.follows = "";
      };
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
      forSystems =
        names: f:
        lib.genAttrs names (
          system:
          f (
            import nixpkgs {
              inherit system;
              overlays = [ rust-overlay.overlays.default ];
            }
          )
        );
      forEachSystem = forSystems systems;
    in
    {
      packages = forEachSystem (pkgs: {
        default = pkgs.callPackage ./nix/package.nix { };
      });

      checks = forEachSystem (pkgs: {
        package = pkgs.callPackage ./nix/package.nix { };
      });

      # The hooks need `rk` and `sdd`, and both tools ship a package for x86_64
      # only.
      devShells = forSystems [ "x86_64-linux" ] (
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
              # The version and the components come from the file that cargo and
              # the editors read too.
              (pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml)
              pkgs.cargo-deny
              pkgs.cargo-mutants
              pkgs.cargo-nextest
              # The session bus of the tests with a notification.
              pkgs.dbus
              pkgs.just
              pkgs.lychee
              pkgs.nixfmt
              # The runtime of the markdownlint hook.
              pkgs.nodejs
              pkgs.statix
              release-kit.packages.${system}.default
              spec-driven-docs.packages.${system}.default
            ];
          };
        }
      );

      formatter = forEachSystem (pkgs: pkgs.nixfmt);
    };
}
