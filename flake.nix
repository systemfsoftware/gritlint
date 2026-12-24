{
  description = "gritlint — GritQL rule packs over the config files of a repository";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    crane.url = "github:ipetkov/crane/v0.24.0";
    pnpm-release-management = {
      url = "github:systemfsoftware/pnpm-release-management/3bd806e15cc3a07519102614c4e90a144c3c400e";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    tool-sandbox = {
      url = "github:systemfsoftware/tool-sandbox";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { self, nixpkgs, rust-overlay, crane, pnpm-release-management, tool-sandbox }:
    let
      lib = nixpkgs.lib;
      systems = [ "x86_64-linux" "aarch64-linux" ];
      forEachSystem = fn:
        lib.genAttrs (systems ++ [ "x86_64-windows" ]) (system:
          if builtins.elem system systems
          then fn (import nixpkgs { inherit system; overlays = [ (import rust-overlay) ]; })
          else throw "gritlint's flake builds on ${lib.concatStringsSep ", " systems}; ${system} is not one of them");

      # The Rust toolchain is rust-toolchain.toml, so a flake build and
      # `nix develop` compile with what CI compiles with.
      rust = pkgs: pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;
      craneFor = pkgs: (crane.mkLib pkgs).overrideToolchain rust;

      workspacePackage = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).workspace.package;
      gritlintVersion = workspacePackage.version;

      # `rust-version = "1.90"` names the 1.90.0 toolchain.
      msrv =
        let parts = lib.splitString "." workspacePackage.rust-version;
        in lib.concatStringsSep "." (parts ++ lib.optional (builtins.length parts == 2) "0");

      # The pnpm workspace is the launcher package alone; nothing else reaches
      # the tarball build.
      workspaceSrc = lib.fileset.toSource {
        root = ./.;
        fileset = lib.fileset.unions [
          ./package.json
          ./pnpm-workspace.yaml
          ./pnpm-lock.yaml
          ./npm/gritlint
        ];
      };

      # gritlint scans its working directory, so it refuses /, $HOME and unsafe paths on both
      # paths instead of standing down into an empty directory and passing vacuously.
      sandbox = { name = "gritlint"; cwdAccess = "ro"; cwdRequired = true; };

      gritlintFor = pkgs:
        let
          gritlint-unwrapped = pkgs.callPackage ./nix/gritlint.nix {
            craneLib = craneFor pkgs;
            version = gritlintVersion;
          };
          gritlint-binaries = import ./nix/gritlint-static.nix {
            inherit lib pkgs crane;
            pkgsFor = system: import nixpkgs {
              localSystem = pkgs.stdenv.buildPlatform.system;
              crossSystem = system;
              overlays = [ (import rust-overlay) ];
            };
            nativePkgsFor = system: nixpkgs.legacyPackages.${system};
            toolchainFile = ./rust-toolchain.toml;
            release = gritlint-unwrapped;
          };
          own = {
            inherit gritlint-unwrapped gritlint-binaries;
            gritlint = tool-sandbox.lib.wrapSandboxed pkgs (sandbox // { binary = "${gritlint-unwrapped}/bin/gritlint"; });
          };
          workspace = pnpm-release-management.lib.mkPnpmWorkspacePackages {
            inherit pkgs;
            src = workspaceSrc;
            pname = "gritlint";
            members = [ "@systemfsoftware/gritlint" ];
            files."npm/gritlint/bin" = gritlint-binaries;
          };
          # The library names a member's tarball after the package, which here
          # is `gritlint`: merged as it comes, it would replace the sandboxed CLI.
          release = {
            inherit (workspace) workspace-tarballs pnpm-store;
            gritlint-tarball = workspace.gritlint;
          };
          shadowed = lib.attrNames (builtins.intersectAttrs own release);
        in
        if shadowed == [ ]
        then own // release
        else throw "flake.nix: release outputs ${lib.concatStringsSep ", " shadowed} shadow gritlint's own packages";
    in
    {
      packages = forEachSystem gritlintFor;

      checks = forEachSystem (pkgs:
        let
          system = pkgs.stdenv.hostPlatform.system;
          exported = self.packages.${system};
          gate = {
            # `nix flake check` evaluates packages without building them; a check builds it.
            gritlint = exported.gritlint;
            # `packages.<system>.gritlint-unwrapped` is the compiled CLI itself, not a wrapper.
            gritlint-unwrapped-is-plain = pkgs.runCommand "gritlint-unwrapped-is-plain" { } ''
              bin=${exported.gritlint-unwrapped}/bin/gritlint
              if [ "$(head -c4 "$bin")" != $'\x7fELF' ]; then
                echo "packages.${system}.gritlint-unwrapped: bin/gritlint is not the compiled binary" >&2
                exit 1
              fi
              [ "$("$bin" --version)" = "gritlint ${gritlintVersion}" ]
              touch $out
            '';
            # mutants.yml's mode, shard and resume decisions, from fixture JSON and a scratch git history.
            gritlint-mutants-plan = pkgs.runCommand "gritlint-mutants-plan" {
              nativeBuildInputs = [ pkgs.git pkgs.jq ];
            } ''
              bash ${./scripts/tools}/mutants-plan.test.sh
              touch $out
            '';
            # A consumer's offline install of the npm tarball (R22, R23).
            gritlint-tarball-journey = pkgs.callPackage ./nix/gritlint-tarball-journey.nix {
              tarball = exported.gritlint-tarball;
            };
            # ci.yml's `changeset-intent` decision, over a scratch git history.
            gritlint-intent-gate = pkgs.runCommand "gritlint-intent-gate" { nativeBuildInputs = [ pkgs.git ]; } ''
              bash ${./scripts/tools}/intent-gate.test.sh
              touch $out
            '';
          }
          // import ./nix/gritlint-checks.nix {
            inherit (pkgs) lib runCommand python3;
            craneLib = craneFor pkgs;
            # Language support does not vary by architecture, so one system checks the MSRV.
            craneLibMsrv =
              if system == "x86_64-linux"
              then (crane.mkLib pkgs).overrideToolchain (p: p.rust-bin.stable.${msrv}.minimal)
              else null;
            gritlint = exported.gritlint-unwrapped;
            sandboxed = exported.gritlint;
          }
          // tool-sandbox.lib.mkSandboxChecks pkgs sandbox;
        in
        gate
        // lib.optionalAttrs (system == "x86_64-linux") {
          gritlint-bench = pkgs.callPackage ./nix/gritlint-bench.nix {
            craneLib = craneFor pkgs;
            gritlint = exported.gritlint-unwrapped;
            after = lib.attrValues gate;
          };
        });

      # Besides the Rust toolchain, the caller contract of
      # pnpm-release-management's reusable workflows: they run their release
      # tools inside this shell, which must provide node, pnpm, the `sandbox`
      # and the store it installs from.
      devShells = forEachSystem (pkgs: {
        default = pkgs.mkShell {
          packages = [
            (rust pkgs)
            pkgs.cargo-deny
            pkgs.cargo-nextest
            pkgs.nodejs_26
            pkgs.pnpm_12
            pnpm-release-management.packages.${pkgs.stdenv.hostPlatform.system}.sandbox
          ];
          SANDBOX_PNPM_STORE = self.packages.${pkgs.stdenv.hostPlatform.system}.pnpm-store;
        };
      });
    };
}
