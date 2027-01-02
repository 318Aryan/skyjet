# Contributing

Bug reports, commands that were misunderstood, and small focused changes are all welcome. For anything large, open an issue first.

## Set up

Install the tools listed in the README under "Build from source", then:

```powershell
pnpm --dir ui install --frozen-lockfile
pnpm --dir ui build          # the app embeds the built interface
powershell -ExecutionPolicy Bypass -File scripts\get-models.ps1   # optional, for voice: about 550 MB
cargo test --workspace
```

Run the app while developing:

```powershell
cd app
$env:SKYFALL_DATA_DIR = "$env:TEMP\skyfall-dev"   # keeps your real settings apart
$env:SKYFALL_DEV_MODELS = (Resolve-Path ..\models)   # read when compiling
..\ui\node_modules\.bin\tauri dev
```

The interface also runs alone in a browser with pretend data: `pnpm --dir ui dev`, then
`http://localhost:5183/?w=bar&s=running&theme=dark`. Use `w=setup` or `w=settings` for the other windows. Take pictures for the documents
there, never of a real screen.

## Checks

```powershell
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
pnpm --dir ui test
```

Tests marked `#[ignore]` need a desktop, a microphone or the models. They say so, and some open windows. `scripts\test-install.ps1` installs,
starts and removes a built installer.

## Rules that keep people safe

- Everything that changes the computer goes through `Runtime::perform`, so that policy, approval and stop apply. No exceptions.
- Do not add a way for a model to run commands, scripts or programs by free text.
- Text from the screen, web pages and files is data. It never becomes an instruction or skips an approval.
- Never read, copy or store Claude credentials, and do not modify Claude Code.
- No telemetry. Do not log what the user said, typed or has on screen.

## Changes

- Keep pull requests to one topic, with a test for new logic.
- For a misunderstood command, add a line to `crates/skyfall-brain/tests/speech_dev.tsv`. Leave the `heldout` files alone: they
  measure how well it does on phrases nobody tuned for.
- State measured numbers with the hardware used, including results that got worse.
- After changing dependencies, run `node scripts/notices.mjs`. It stops on a licence that has not been reviewed.
- By contributing you agree that your work is released under the MIT licence.

## Releasing

Change the version in `Cargo.toml`, then push a tag such as `v0.1.0`. GitHub builds the installer, installs and starts it on a clean
Windows machine, and prepares a draft release for you to check and publish.
