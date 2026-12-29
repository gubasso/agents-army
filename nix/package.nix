{
  lib,
  rustPlatform,
  rustc,
  versionCheckHook,
}:

let
  inherit (lib.importTOML ../Cargo.toml) package;
  inherit (lib.versions) majorMinor;
in
# No other check builds with the lowest Rust that Cargo.toml names, so this one uses
# exactly that version.
assert lib.assertMsg (majorMinor package.rust-version == majorMinor rustc.version) ''
  Cargo.toml has `rust-version = "${package.rust-version}"`, and the nixpkgs of flake.lock has Rust ${rustc.version}.
  Write `rust-version = "${majorMinor rustc.version}"` into Cargo.toml.
'';
rustPlatform.buildRustPackage {
  pname = package.name;
  inherit (package) version;

  # Only what the build reads, so a change of the docs or the tests builds nothing.
  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../Cargo.lock
      ../Cargo.toml
      ../assets
      ../src
    ];
  };
  cargoLock.lockFile = ../Cargo.lock;

  # The commit stage runs the unit tests, so the package runs none.
  doCheck = false;

  # The program must start and name its version.
  doInstallCheck = true;
  nativeInstallCheckInputs = [ versionCheckHook ];
  versionCheckProgramArg = "--version";

  meta = {
    inherit (package) description;
    homepage = package.repository;
    license = lib.licenses.mit;
    mainProgram = package.name;
    platforms = [
      "x86_64-linux"
      "aarch64-linux"
    ];
  };
}
