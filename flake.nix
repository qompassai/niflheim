# niflheim — reproducible Rust environment via Nix flake.
#
# The flake is the environment of record (Owner standard, 2026-12-09).
# It does not replace Cargo's files: Cargo.toml still declares the crate,
# Cargo.lock still pins the dependency graph, and rust-toolchain.toml is
# still the toolchain of record — fenix serves exactly that file, so the
# pin lives in one place and the flake cannot drift from it.
#
# Scope today: the host (x86_64-linux) development environment and its
# gates. Android and Windows cross builds keep their .cargo/config.toml
# linker wiring (see docs/book/src/flake.md for the per-surface ruling);
# the shell provides the MinGW cross compiler that config names.
{
  description = "niflheim — a descent RPG that teaches deep Rust";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/7a0f122f5090cf4c2ade2a13a0e229d4e19ba71f";
    fenix = {
      url = "github:nix-community/fenix/d30cd5c9c2d376fbecb7cabf999270b62b51dda3";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { self, nixpkgs, fenix }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};

      toolchain = fenix.packages.${system}.fromToolchainFile {
        file = ./rust-toolchain.toml;
        sha256 = "sha256-zm3dyIY2T414ZRR3EhLOvptzG6gta4WZUcawzMUWtqI=";
      };

      mingwCc = pkgs.pkgsCross.mingwW64.stdenv.cc;

      devShell = pkgs.mkShell {
        nativeBuildInputs = with pkgs; [
          pkg-config
          clang
          lld
          mdbook
          mingwCc
          toolchain
        ];
        buildInputs = with pkgs; [
          alsa-lib
          fontconfig
          freetype
          libxkbcommon
          udev
          vulkan-loader
          wayland
          libx11
          libxcursor
          libxi
          libxrandr
        ];
        LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath (with pkgs; [
          libxkbcommon
          vulkan-loader
          wayland
        ]);
      };
    in
    {
      devShells.${system}.default = devShell;

      checks.${system}.devShell = devShell;
    };
}
