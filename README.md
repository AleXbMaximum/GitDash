<div align="center">
  <img src="Icon/icon_1024_macos.png" alt="" width="96" height="96">
  <h1>GitDash</h1>
  <p>See which repositories need a pull, have commits to push, or contain unfinished work.</p>
  <p>
    <a href="https://github.com/AleXbMaximum/GitDash/releases/download/v2.0.0/GitDash-2.0.0-macos-arm64.dmg"><strong>Download for Mac</strong></a>
    &nbsp; · &nbsp;
    <a href="https://github.com/AleXbMaximum/GitDash/releases/download/v2.0.0/GitDash-2.0.0-windows-x64-setup.exe"><strong>Download for Windows</strong></a>
    &nbsp; · &nbsp;
    <a href="docs/guide.md">User guide</a>
    &nbsp; · &nbsp;
    <a href="docs/guide.md#command-line-guide">CLI reference</a>
  </p>
</div>

![Nine sample repositories grouped by account, with branch names, incoming commits, local edits and a stash](docs/screenshots/list.png)

GitDash scans folders of local Git repositories and brings their status into one window. Filter a workspace, review a diff, then pull or push the repositories you selected. The SwiftUI app for macOS, Tauri app for Windows and standalone CLI share a Rust engine.

**For noncommercial use only.** GitDash is source-available. If you share a version or offer its functionality over a network, you must publish its complete corresponding source under the [same license](LICENSE). This includes forks and modified builds.

## Download

Install [Git](https://git-scm.com/downloads) first. Both installers include the GitDash engine. You can browse local changes without a GitHub account.

| Platform | GitDash 2.0.0 | Installation |
| --- | --- | --- |
| macOS 27 or later, Apple silicon | [Download .dmg](https://github.com/AleXbMaximum/GitDash/releases/download/v2.0.0/GitDash-2.0.0-macos-arm64.dmg) | Open the disk image and drag GitDash to Applications. |
| Windows x64 | [Download .exe](https://github.com/AleXbMaximum/GitDash/releases/download/v2.0.0/GitDash-2.0.0-windows-x64-setup.exe) | Run the per-user installer. The interface uses [Microsoft Edge WebView2](https://developer.microsoft.com/en-us/microsoft-edge/webview2/). |

**Before opening** — The Mac app has an ad hoc signature and has not been notarized by Apple. The Windows installer is unsigned. Gatekeeper or SmartScreen may warn or block installation. Compare the file's SHA-256 with [SHA256SUMS.txt](https://github.com/AleXbMaximum/GitDash/releases/download/v2.0.0/SHA256SUMS.txt) and review [Apple's guidance](https://support.apple.com/en-us/102445) if macOS displays an alert.

<details>
<summary>Check a download's SHA-256</summary>

Run the command from the download folder and compare the entire hash with the corresponding line in the checksum file.

**macOS Terminal**

```sh
shasum -a 256 GitDash-2.0.0-macos-arm64.dmg
```

**Windows PowerShell**

```powershell
Get-FileHash .\GitDash-2.0.0-windows-x64-setup.exe -Algorithm SHA256
```

</details>

[Release notes and all downloads](https://github.com/AleXbMaximum/GitDash/releases)

## Your first scan

1. Open GitDash and add a folder containing repositories. GitDash starts with `~/Code`. Use **Rescan** after adding a new checkout.
2. Choose **Edits** to find unfinished work. Open **Details** to review staged, unstaged and new files. Switch to **Graph** to inspect commits across branches.
3. Select the repositories you want to update. **Fetch** refreshes remote information. Check the counts beside **Pull**, **Push** and **Sync** before acting.

![Reviewing staged and unstaged changes in a sample repository, including a TypeScript diff](docs/screenshots/changes.png)

## How batch sync works

| Current branch | What Sync does by default |
| --- | --- |
| Behind its upstream | Fast-forwards a clean checkout. |
| Ahead of its upstream | Pushes an eligible branch after confirmation. |
| Both ahead and behind | Stops for your decision. Resolve one repository at a time. |
| Uncommitted changes | Fetches and leaves the working tree alone. |

Batch operations never force-push, merge or rebase. Pinned repositories can stay visible outside a status filter without joining the batch. [Read about remote operations and Auto stash](docs/guide.md#remote-operations-and-safety).

## Organize a larger workspace

Group by account or folder, pin frequently used repositories, and save workspaces. Switch between List and Cards without losing selections. The List, Details and Cards screenshots show the macOS app with sample repositories.

![The same nine repositories in Cards view, with separate groups for two teams](docs/screenshots/cards.png)

<details>
<summary>See GitDash on Windows</summary>

![GitDash on Windows showing nine sample repositories and their batch action counts](docs/screenshots/windows.png)

</details>

- **Find a repository** with ⌘F on macOS or Ctrl+F on Windows. Search by path, remote or branch. [All keyboard shortcuts](docs/guide.md#keyboard-shortcuts)
- **Work in context** with stashes, worktrees, a terminal and optional coding agents. Agent providers require separate setup. [Terminal and agents](docs/guide.md#terminal-and-agents)
- **Connect a remote** using your SSH setup or GitDash's HTTPS sign-in. GitDash keeps HTTPS credentials separately from your terminal. GitHub browser sign-in requires a configured OAuth client ID. [Authentication](docs/guide.md#authentication)

Local file watching and periodic remote checks are enabled by default. Windows supports reviewing diffs and staging changes. The working-file editor is read-only on Windows, and Discard and recovery-backed Undo are unavailable there. [Known limitations](docs/guide.md#known-limitations)

## Command line

Use the bundled engine or build the standalone `gitdash` CLI. These examples read repository status without changing any checkout.

```sh
gitdash --root ~/Code --json
gitdash --probe --repo ~/Code/example --json
```

On macOS the bundled executable is `/Applications/GitDash.app/Contents/MacOS/gitdash-engine`. On Windows, `gitdash-engine.exe` sits next to `GitDash.exe`. The installer leaves your shell's PATH unchanged.

## Build from source

Install Rust 1.93 or newer, Node.js 24 and Git. Run `npm ci --prefix app` from the repository root. Choose the command for your platform.

| Platform | Additional tools | Builder command |
| --- | --- | --- |
| macOS on Apple silicon | Xcode with the macOS 27 SDK, XcodeGen | `./builder.command package` |
| Windows x64 | MSVC C++ build tools, Windows SDK, CMake, NASM and WebView2 | `.\builder.bat package` |

The package commands use only this checkout and its toolchain. Find the resulting installers in `tools/builder/out/installers/`.

## License

Copyright © 2026 AleXbMaximum. The [GitDash Noncommercial Share-Alike License 1.0](LICENSE) prohibits commercial use, including paid client work and internal use in a for-profit business. You can study and modify GitDash for private noncommercial use. Sharing a version requires public source, the same license and a clear record of changes. These conditions apply to GitDash itself. Your own repositories stay private unless you choose to share them.

[Contributing and tests](CONTRIBUTING.md) · [Architecture](ARCHITECTURE.md) · [Security reports](SECURITY.md) · [Third-party notices](THIRD_PARTY_NOTICES.txt)
