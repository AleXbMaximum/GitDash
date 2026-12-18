# Contributing to GitDash

A useful bug report includes the GitDash version, OS, Git version, expected result and the smallest steps that reproduce the problem. Replace real repository names, paths and remotes with examples. Use a [private report](SECURITY.md) for security issues.

Contribute only work you have the right to share under the [GitDash Noncommercial Share-Alike License](LICENSE). By submitting a contribution for inclusion, you offer it under those terms. Keep third-party notices intact.

## Development

Start with [the toolchain for your platform](README.md#build-from-source). For focused work, choose the smallest relevant check. The optional full local suite below includes a Mac app build on macOS. Run setup only when needed.

```sh
cd app
npm ci
npm run engine
npm run check:all
```

The suite runs the Rust engine and workspace tests, interface tests, architecture and surface checks, Windows type checks and a whitespace check. On macOS it also tests the Swift package and builds the Debug app. To cross-check Windows from a Mac, install the target with `rustup target add x86_64-pc-windows-msvc`. The Windows installer workflow exercises the native linker and runs a silent install on a disposable Windows runner.

For the standalone CLI, run `cargo test --locked` and `cargo build --release --locked` from `core/`. Its release binary has no runtime crate dependencies.

## A focused change

- Read the [architecture guide](ARCHITECTURE.md) and the guide for the layer you are changing. Keep shared behavior in Rust. Both desktop apps use the same operation gate.
- Use disposable repositories for tests. Keep fast-forward-only batch updates, explicit confirmation of single-repository history changes, and the ban on force-pushing in batches.
- Update both desktop interfaces and `shared/client/surfaces.json` for new controls. For a wire change, use `npm run bindings` in `app/` to prepare the generated output for delivery.
- Describe which checks ran, on which platforms, and what remains unverified. Include a screenshot for visual changes when available.

After the Mac checks, `./builder.command screenshots` uses a Debug app, synthetic repositories and isolated settings to capture the three views in the README. This optional task needs screen capture permission. It prints the output directory and leaves your own repositories alone.

## Packaging

Use the [package commands](README.md#build-from-source) for a standalone checkout. The additional development commands in the launchers use a separate shared Builder and are optional. Keep the Rust manifests, Tauri configuration, Node manifest, lockfiles and Mac marketing version in sync. Update third-party notices when dependencies change.

Prefer native packaging on the Windows PC. The Windows workflow is manual only. It uploads the installer and checks installation on a disposable runner. Check the final job result before using the artifact. Release uploads are separate. Verify both installers and their SHA-256 values before updating download links.
