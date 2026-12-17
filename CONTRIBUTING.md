# Contributing to Breakpoint

Thanks for helping. Bug reports, ideas, docs fixes and code are all welcome.

## Reporting a bug

Open an issue with:

- your system (Windows 10/11 or macOS version, Intel or Apple silicon),
- the model provider and model, and the speech service if it's about voice,
- what you asked, what you expected and what happened,
- the log if you can: run Breakpoint from a terminal (`breakpoint`), or `npm run app` from source, and
  copy the lines around the problem.

**Never paste API keys, tokens or screenshots containing private information.** Logs don't contain keys,
but they can contain what you said and what was on screen; check before posting.

## Setting up

Follow [Building from source](README.md#building-from-source), then:

```sh
npm install
npm run app          # runs the app with hot reload
```

Front-end changes reload instantly; Rust changes rebuild and restart the app.

## Before you open a pull request

```sh
cd src-tauri && cargo test      # Rust tests
cd .. && npm run check          # Svelte/TypeScript typecheck
```

Both should pass with no errors or warnings. Also:

- Keep each pull request to one change, and describe how you tested it (which OS, which model).
- Test anything that clicks or types on a real screen with harmless tasks first.
- Never commit keys, personal paths or machine-specific settings. Machine-specific build settings belong in
  `src-tauri/.cargo/config.toml`, which git ignores.
- Match the existing style: `cargo fmt` for Rust, and the surrounding code for Svelte and TypeScript.

## Good first areas

- **macOS testing and fixes.** The macOS build hasn't been run on real hardware yet.
- **A numbered control list on macOS** using the Accessibility API, like `uia.rs` does on Windows.
- **Translations** of the interface.
- **New providers** or prices for the per-task cost display (`src-tauri/src/pricing.rs`).

## Licence

By contributing, you agree that your contributions are licensed under the [MIT licence](LICENSE).
