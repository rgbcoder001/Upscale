# Upscale

Desktop app that batch-upscales anime and CG animation to 4K and encodes to AV1. It replaces
`reference/upscale.ps1`. See [CONTRIBUTING.md](CONTRIBUTING.md) to work on it. [CHANGELOG.md](CHANGELOG.md) has every release's notes in one place, and [docs/research/](docs/research/) the tests behind the upscaler choices.

## Layout

- `core/`: Rust engine (`upscale_core` lib + `upscale-cli` binary). No Tauri dependency.
- `app/`: Tauri 2 shell (`app/src-tauri`) and React + TypeScript UI (`app/src`).
- `resources/scripts/`: `upscale.vpy` and `analyze.py`, bundled with the app. `analyze.py` adds `--tape` (tape-master detection for AutoPick); `upscale.vpy` adds the optional `fps` and `seconds` arguments.
- `reference/`: the PowerShell version. Read-only.

## Prerequisites (Windows)

- Rust stable via rustup, with the MSVC toolchain and the Visual Studio Build Tools ("Desktop development with C++").
- Node 22 and pnpm 9 (`corepack enable`, or `corepack pnpm@9.15.9 …`).
- WebView2 (preinstalled on Windows 11).

## Prerequisites (macOS, Apple Silicon)

Anime (Topaz) and Anime AV1 only; the vs-mlrt profile is Windows-only.

- `brew install rustup node pnpm ffmpeg svt-av1 mkvtoolnix` (plus `handbrake` for 4K sources).
- VapourSynth R79 in a venv: `python3.12 -m venv ~/upscale-venv`, activate it, then
  `pip install vapoursynth==79 "vapoursynth-bestsource<22" vapoursynth-vivtc vapoursynth-descale vapoursynth-mvtools vapoursynth-akarin`.
- Topaz Video AI 7.x in `/Applications`, signed in once.
- On macOS the app and CLI always use these tools from PATH (as with `--system-tools`); the private
  tools folder's downloads are Windows builds.

## Prerequisites (Linux, x86_64)

Anime (Topaz), CG and Anime AV1 only; the vs-mlrt profile is Windows-only.

- To build: Rust stable via rustup, Node 22, pnpm 9 and WebKitGTK (Arch/CachyOS: `sudo pacman -S --needed base-devel webkit2gtk-4.1 librsvg patchelf`).
- Upscale downloads its own FFmpeg, MKVToolNix, Python, VapourSynth and HandBrakeCLI into its tools folder, as on Windows. Only MakeMKV (ripping) comes from your distribution: `makemkv` from the AUR.
- HandBrake (4K sources) is its official build, which needs a recent system (glibc 2.44 and `libvpx.so.12`, as on an up-to-date Arch or CachyOS). Where it can't start, Upscale uses your distribution's `HandBrakeCLI` instead. Arch's 1.12.0-1 package drops Dolby Vision: such films come out as HDR10, with a warning, and their originals are kept.

### Topaz on Linux

Topaz has no Linux version, so Upscale runs the command-line ffmpeg of the Windows build of Topaz Video AI 7.1.5 under Wine. Set it up once in Settings → Topaz Video AI, with your own Topaz licence, or from a terminal:

```sh
resources/linux/setup-topaz.sh             # download, install, then open Topaz to sign in
resources/linux/setup-topaz.sh --sign-in   # sign in again later
```

It needs no root, checks both downloads against fixed SHA-256 hashes, and puts everything in `~/.local/share/com.upscale.app/topaz`. The Wine build is a third-party one, from [topaz-video-linux](https://github.com/HyperRamzey/topaz-video-linux).

- **Signing in matters.** Without it Topaz still runs but watermarks every frame, so Upscale stops with an error instead.
- **Speed:** Topaz runs on the graphics card through DirectML, not its faster TensorRT engine, which needs a CUDA check this Wine doesn't pass for 7.1.5. Expect a fraction of the Windows speed.
- `UPSCALE_WINE` picks another Wine, and `TopazPath` another prefix (the folder with Topaz's `ffmpeg.exe`).

## Ripping discs

Upscale can rip Blu-rays and DVDs with [MakeMKV](https://www.makemkv.com/), which it doesn't include. Ripping has only been run with a real drive on macOS so far.

1. In Settings → Ripping, install MakeMKV and add your library folders. Each folder has a name and is marked as Movies or Shows. A free [TMDB](https://www.themoviedb.org/) API Read Access Token adds name suggestions; without one, you type names by hand.
2. Insert a disc. The Rip sheet opens with the titles worth ripping already ticked, and you can change any of them.
3. Choose the name, languages and profile, then start the rip. Titles rip one at a time, and each is encoded as soon as it's ripped. Finished files go into the library folder, named in the style already used there.

A raw rip is deleted after its encode passes the checks. If the check fails, the rip is kept.

## Commands

After cloning, set the commit identity and enable the push guard (once per clone; see
[CONTRIBUTING.md](CONTRIBUTING.md)):

```sh
git config user.email "11512795+rgbcoder001@users.noreply.github.com"
git config core.hooksPath .githooks
```

```sh
cd app && pnpm install
pnpm tauri dev                 # run the app
pnpm lint && pnpm test         # frontend checks
cargo fmt --all --check        # from the repo root
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p upscale-core --bin upscale-cli -- --help
```

## CLI

```sh
upscale-cli tools [--update] [--tools-dir DIR]        # status, self-tests; --update installs/upgrades
upscale-cli plan  <file-or-folder> [--profile cg]     # same report as upscale.ps1 -Plan (profiles: anime-topaz (default), anime, anime-av1, cg, live)
upscale-cli run   <file-or-folder> [--test-clip]      # JSON-line events on stdout, log on stderr
upscale-cli speed [1080p-video]                       # times Proteus, AV1 and both, and suggests an AV1 preset
upscale-cli testset add FILE...                       # keeps short clips of your own videos to measure Proteus with
upscale-cli testset run [--filter TVAI_UP]...         # halves each clip, upscales it back and scores each setting
```

`tools`, `plan` and `run` take `--set Key=Value` for any script setting, and `plan`/`run` take `--out DIR`.
`run` also takes `--temp DIR` for chunks and temporary audio (default `<out>\.work`).
While `run` works, type `pause`, `resume`, `stop` (after the current file), `continue` or
`cancel` on its stdin; Ctrl-C cancels. Machine tests (GPU, Topaz) run with
`cargo test -p upscale-core --test machine -- --ignored`, and whole encodes with
`cargo test --release -p upscale-core --test encode -- --ignored` (CI runs those on Linux and Windows).

## Tools

The app keeps every tool in a private folder (Settings → Tools folder, default
`%APPDATA%\com.upscale.app\tools`): Python 3.12 (python-build-standalone) with VapourSynth R83
and its plugins, vs-mlrt (with a Python and VapourSynth R79 of its own, the newest its plugins work with), BtbN FFmpeg, MKVToolNix portable, HandBrakeCLI and 7-Zip's `7zr.exe`.
dovi_tool and hdr10plus_tool are added the first time a film with Dolby Vision or HDR10+ is upscaled.
They are downloaded on first use (about 4–5 GB, mostly vs-mlrt) and every file is checked
against its SHA-256, with pip `--require-hashes` for the wheels. Nothing is installed system-wide.
Each Upscale release installs exact, tested versions (`core/src/tools/pins.rs`), so every
computer on the same release has the same tools; new tool versions come with Upscale updates.
MakeMKV is the exception and stays current. `--system-tools` (CLI) or
Settings → "Use system tools" switches back to PATH, winget and your own Python. On Linux the
folder is `~/.local/share/com.upscale.app/tools`, without vs-mlrt and 7-Zip.

## Installer

```sh
cd app && pnpm bundle        # Windows
cd app && pnpm bundle:mac    # macOS: target/release/bundle/dmg/Upscale_<version>_aarch64.dmg (unsigned)
cd app && pnpm bundle:linux  # Linux: target/release/bundle/appimage/Upscale_<version>_amd64.AppImage
```

This builds the release CLI and the app, and writes `target\release\bundle\nsis\Upscale_<version>_x64-setup.exe`.
It's a per-user install (no admin) with `upscale-cli.exe` and the scripts next to the app.

**Signing** (not set up): the installer is unsigned, so Windows SmartScreen warns on first run.
To sign, set `bundle.windows.certificateThumbprint` (a certificate in the Windows store) or
`bundle.windows.signCommand` (e.g. Azure Trusted Signing) in `app/src-tauri/tauri.conf.json`.

**Updates** (from v0.1.1): the app checks the latest GitHub release at start-up
(`plugins.updater` in `tauri.conf.json`) and offers "Install and restart". Settings → App updates
checks on demand. Updates are signed with the updater key (`~/.tauri/upscale.key`, kept off the
repo; GitHub secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`), and the
app installs only files signed with it. The queue and settings are kept (they live in
`%APPDATA%\com.upscale.app`). Local `pnpm bundle` builds stay unsigned; only tag builds make update
files.

## Releasing

Releases happen only when you push a version tag; ordinary commits never build installers.

1. Set the new version in `Cargo.toml` (workspace), `app/src-tauri/tauri.conf.json` and
   `app/package.json`. On a minor or major bump, also update the `upscale-core` version in
   `app/src-tauri/Cargo.toml`.
2. Write `.github/release-notes/v<version>.md` (shown on GitHub and in the app's update banner),
   then rebuild `CHANGELOG.md`, which collects every release's notes, newest first:
   `UPDATE_CHANGELOG=1 cargo test -p upscale-core --test changelog`. The test fails in CI when
   the changelog is out of date.
3. Commit, push `main`, then tag and push the tag:

   ```sh
   git tag -a v0.2.0 -m "Upscale v0.2.0" && git push origin v0.2.0
   ```

CI builds the installers, signs the update files, and publishes the release with `latest.json`.
Running apps see it on their next start.
