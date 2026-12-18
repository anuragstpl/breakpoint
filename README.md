<p align="center">
  <img src="public/logo.svg" width="96" alt="Breakpoint logo">
</p>

<h1 align="center">Breakpoint</h1>

<p align="center">
  <b>Control your whole computer by voice or text, with any AI model.</b><br>
  Windows, macOS and Linux · Rust + Tauri 2 + Svelte 5 · MIT licence
</p>

<p align="center">
  <a href="https://github.com/anuragstpl/breakpoint/releases/latest">Download</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#features">Features</a> ·
  <a href="#building-from-source">Build from source</a> ·
  <a href="CONTRIBUTING.md">Contribute</a>
</p>

---

Say what you want — *"open YouTube in Edge and search for lo-fi music"*, *"sort my Downloads folder by date"*,
*"reply to the last email from Sam saying I'll be late"* — and Breakpoint looks at the screen, reads the
controls on it, and clicks, types and scrolls until it's done. You can watch it work, talk over it to steer
it, or take the mouse back at any moment.

It lives in a small floating bar that folds into an animated ball when idle: green while it listens, amber
while it works, red when the microphone is muted.

<p align="center">
  <img src="docs/screenshots/bar-working.png" width="470" alt="The Breakpoint bar while it works: typing into YouTube, with the task's running cost">
  <br>
  <img src="docs/screenshots/bar-answer.png" width="640" alt="The Breakpoint bar showing its answer">
</p>

Breakpoint is an independent open-source project, written from scratch in Rust. It was inspired by
[OpenSky](https://github.com/Abhishek764/opensky), the open take on OpenAI's "Skydive" computer-use demo. It
is not affiliated with OpenAI, Anthropic or any model provider.

> [!WARNING]
> Breakpoint controls your real mouse and keyboard. Start with harmless tasks, keep **review before
> sensitive actions** on (the default), and remember you can stop it at any time with **Esc Esc**.

## Screenshots

**Pick how the idle ball looks.** Every style is green while listening, reacts to your voice, turns amber
while working and red when muted.

![Six ball styles: living globe, waveform ring, living eye, status rings, liquid drop and pixel buddy](docs/screenshots/ball-styles.png)

| Any model, by key or account | Voice: cloud or fully local Whisper |
| --- | --- |
| ![Model settings with 14 providers](docs/screenshots/settings-model.png) | ![Voice settings with wake word and local Whisper](docs/screenshots/settings-voice.png) |
| **Appearance** | **Instant commands and phone calls** |
| ![Appearance settings](docs/screenshots/settings-appearance.png) | ![Commands settings](docs/screenshots/settings-commands.png) |

## Contents

- [Screenshots](#screenshots)
- [Download](#download)
- [Quick start](#quick-start)
- [Features](#features)
- [Choosing a model](#choosing-a-model)
- [Voice](#voice)
- [Using it](#using-it)
- [Phone calls](#phone-calls)
- [Phone app (Android and iPhone)](#phone-app-android-and-iphone)
- [Safety and privacy](#safety-and-privacy)
- [Configuration](#configuration)
- [Building from source](#building-from-source)
- [Project layout](#project-layout)
- [Known limits](#known-limits)
- [Contributing](#contributing) · [Licence](#licence) · [Credits](#credits)

## Download

Get the latest version from the [Releases page](https://github.com/anuragstpl/breakpoint/releases/latest).

| System | File | Notes |
| --- | --- | --- |
| Windows 10/11 (64-bit) | `Breakpoint_x.y.z_x64-setup.exe` | Recommended. Installs for the current user, no admin needed. |
| Windows (managed PCs) | `Breakpoint_x.y.z_x64_en-US.msi` | For IT deployment. |
| macOS, Apple silicon (M1–M4) | `Breakpoint_x.y.z_aarch64.dmg` | macOS 11 or later. |
| macOS, Intel | `Breakpoint_x.y.z_x64.dmg` | macOS 11 or later. |
| Linux, Debian / Ubuntu / Mint | `Breakpoint_x.y.z_amd64.deb` | `sudo apt install ./Breakpoint_*.deb` |
| Linux, Fedora / openSUSE | `Breakpoint-x.y.z-1.x86_64.rpm` | `sudo dnf install ./Breakpoint-*.rpm` |
| Linux, any distribution | `Breakpoint_x.y.z_amd64.AppImage` | `chmod +x Breakpoint_*.AppImage`, then run it. |
| Android 8 or later | `Breakpoint_x.y.z_android.apk` | The [phone app](#phone-app-android-and-iphone). Allow installing from your browser or file manager. |
| iPhone (iOS 15 or later) | `Breakpoint_x.y.z_ios_unsigned.ipa` | Unsigned: install with AltStore or Sideloadly (see [below](#on-iphone)). |

**The builds are not code-signed yet**, so your system will warn you the first time:

- **Windows:** SmartScreen says *"Windows protected your PC"*. Click **More info → Run anyway**.
- **macOS:** the app *"can't be opened because the developer cannot be verified"*. Right-click
  Breakpoint in Applications and choose **Open**, then **Open** again. If macOS says the app is damaged, run
  `xattr -cr /Applications/Breakpoint.app` in Terminal.

Windows needs the Microsoft Edge WebView2 runtime, which is built into Windows 11 and installed
automatically on Windows 10 if missing.

**Linux** packages are built for 64-bit x86 on Ubuntu 24.04, so they need that release or a distribution
of similar age (Debian 13, Fedora 40, Linux Mint 22 or newer). Breakpoint works best in an **X11 session** ("Ubuntu on Xorg" at the login screen). Wayland
doesn't let apps move the mouse or press keys for you, so there it can see the screen but can't act.

## Quick start

1. **Install and open Breakpoint.** The Settings window opens on first launch. Afterwards, find it in the
   system tray (Windows and Linux) or menu bar (macOS).
2. **Pick a model** in **Settings → Model**: choose a provider, paste an API key (or sign in with an
   account), then click **Test connection**. See [Choosing a model](#choosing-a-model).
3. **On macOS**, grant **Accessibility**, **Screen Recording** and **Microphone** in
   *System Settings → Privacy & Security*. **On Linux**, log in to an X11 session (see [Download](#download)).
4. **Give it a task.** Press **Alt+Shift+Space** and type, or just say *"Breakpoint, open the calculator and
   work out 15% of 240"*.

Voice needs a speech-to-text service; the free on-device option works with no key at all. See [Voice](#voice).

## Features

**Works with any model**
- OpenAI, Anthropic (Claude), Google Gemini, OpenRouter, DeepSeek, xAI, Groq, Mistral, Together, Fireworks,
  GitHub Models, Ollama, LM Studio, or any OpenAI-compatible server.
- **Use an account instead of a key:** ChatGPT (via the Codex CLI), Gemini CLI, OpenCode, GitHub
  (`gh auth`), and OpenRouter browser sign-in.
- API keys are stored in the operating system's keychain (Windows Credential Manager, macOS Keychain, or
  the Secret Service keyring on Linux, such as GNOME Keyring or KWallet), never in files.

**Sees and acts quickly**
- Streams the model's answer and runs each action as soon as it's written.
- Waits for the screen to settle, then takes a fresh screenshot, with an optional coordinate grid.
- **Reads the controls on screen** (Windows UI Automation), so the model presses buttons by number rather
  than guessing pixels. Password fields are never read.
- **Instant commands** skip the model entirely: *"open Spotify"*, *"go to youtube.com"*, *"volume up"*,
  *"screenshot"*, *"again"*, *"a little more"*.

**Voice**
- Always listening with an optional wake word (*"Breakpoint, …"*), or only after you press the hotkey.
- Speech to text on your own computer with Whisper (free, offline), or via Groq, OpenAI, Speechify or any
  OpenAI-compatible server.
- Custom vocabulary (names to spell right) and spoken shortcuts (*"my email"* → your address).
- Replies can be read aloud.

**Phone calls**
- *"Call Mom"*, *"dial 98765 43210"*, *"give Sam a call"*: Breakpoint asks for your OK, then places the call
  through your own phone (Phone Link on Windows, iPhone via FaceTime on macOS; on Linux only if an installed
  app handles `tel:` links). You talk through the
  computer's microphone and speakers.
- Keep a contacts list in Settings, or import one from a `.vcf` export. Names not in the list are looked up
  in Phone Link.

**You stay in control**
- Sending, paying, deleting and similar actions pause for your **Allow / Deny / Deny with a note**.
  You can also review every single action.
- **Esc Esc** stops it. Move the mouse to take over; it waits until you let go. Slam the pointer into a
  screen corner as an emergency stop.
- Speak or type while it works to steer it.

**A modern interface**
- A compact floating bar you can drag anywhere, showing what it heard, each step, the answer and
  **what the task cost**.
- Folds into an animated ball when idle, in six styles: living globe, waveform ring, living eye, status
  rings, liquid drop and pixel buddy.
- An on-screen overlay where the agent can point, circle, box, underline and caption things.
- A settings app with light and dark themes, accent colours and caption styles. Runs from the tray or menu
  bar and can start at login.

## Choosing a model

The model needs to **read images** (screenshots) and **call tools**. Good choices:

| Provider | Model | Why |
| --- | --- | --- |
| Anthropic | `claude-sonnet-5-5` | Best balance of reliability and cost for multi-step tasks. |
| Anthropic | `claude-haiku-5-5` | Very cheap and fast; fine for simple tasks. |
| OpenAI | a current GPT model with vision | Strong all-rounder. |
| Google | a current Gemini model | Fast, generous free tier. |
| OpenRouter | any vision model | One key for many providers; shows the exact cost per task. |
| DeepSeek | `deepseek-flash` | Low cost. Its other models can't see images. |
| Ollama / LM Studio | a vision model such as `qwen3-vl` | Free and private, but needs a strong GPU: on a laptop CPU each step can take minutes. |

The bar shows what each task cost when the provider's prices are known (Anthropic, or OpenRouter's own
figure); other providers show the tokens used.

> A Claude.ai or ChatGPT *chat* subscription is not the same as API access. For Claude, use an Anthropic API
> key or OpenRouter. For ChatGPT, sign in through the Codex CLI.

### Signing in with an account

| Account | What you need |
| --- | --- |
| ChatGPT | `npm i -g @openai/codex`, then `codex login` |
| Gemini | `npm i -g @google/gemini-cli`, then run `gemini` once to sign in |
| OpenCode | install OpenCode and run `opencode auth login` |
| GitHub Models | `gh auth login` |
| OpenRouter | click **Sign in with OpenRouter** in Settings |

The Model page shows whether each tool is installed and signed in, with buttons for both.

## Voice

Choose a speech-to-text service in **Settings → Voice**:

| Service | Cost | Notes |
| --- | --- | --- |
| **On-device Whisper** | Free | Private and offline. Download a model (Tiny to Large Turbo) from Settings. Fast on a modern desktop; can take several seconds on a busy laptop. |
| **Groq** | Free tier | Very fast. The free tier allows a limited number of requests per day. |
| **OpenAI** | Paid | Reliable, many languages. |
| **Speechify** | Paid | Live dictation with vocabulary and shortcuts. |
| **Automatic** | — | Uses a cloud key if you have one, otherwise on-device Whisper. |

**Wake word.** With *Wake word* on, Breakpoint only acts on sentences that start with "Breakpoint"
(also "Hi/Hey/OK Breakpoint"). Saying "Breakpoint" on its own and pausing also works: the next sentence is
the request. For two minutes after a task, follow-ups such as *"now search for Hindi songs"* work without
the wake word. Turn it on if the microphone hears conversation in the room; otherwise every sentence is
sent to the speech service and can use up a free quota.

## Using it

| Action | How |
| --- | --- |
| Open the bar and type | **Alt+Shift+Space** (changeable), or click the bar/ball |
| Talk | Just speak (always-on), or press the hotkey first (*When to listen → After the shortcut*) |
| Stop | **Esc** twice, the Stop button, or say "stop" |
| Take over | Move the mouse. Breakpoint pauses until you let go |
| Emergency stop | Push the pointer hard into a screen corner |
| Mute the microphone | The mic button on the bar, or the tray menu |
| Minimise to a ball | The **–** button. Click the ball to bring the bar back |
| Run from a terminal | `breakpoint --run "open notepad and write a shopping list"` |

## Phone calls

Breakpoint places calls through your phone, so they use your number and your phone plan.

1. **Windows:** open **Phone Link** (Start → Phone Link) and pair your Android phone or iPhone. Allow calls
   when it asks. **macOS:** sign in to the same Apple ID on your iPhone and Mac, keep Wi-Fi and Bluetooth on,
   and on the iPhone turn on *Settings → Phone → Calls on Other Devices*.
2. In Breakpoint, open **Settings → Commands → Phone calls** and add contacts, one per line
   (`Mom = +91 98765 43210`), or **Import contacts (.vcf)** exported from your phone, Google Contacts or iCloud.
3. Say *"Breakpoint, call Mom"*. Breakpoint shows **Call Mom (+91 98765 43210)**; say "yes" or click
   **Allow**, and Phone Link dials.

**Linux** has no standard way to call through a phone. Breakpoint opens the number as a `tel:` link, which
works only if an installed app, such as a softphone, handles those links.

Every call needs your approval, including calls the agent makes during a task ("call the restaurant on
this page"). Numbers can also be spoken: *"dial nine eight double seven …"*.

## Phone app (Android and iPhone)

The Breakpoint phone app does two jobs:

1. **A remote for your computer.** Pair it once, then say or type requests from anywhere on your Wi-Fi.
   You see each step as it happens, answer the *Allow?* questions, mute the computer's microphone and press
   Stop.
2. **An assistant on the phone itself.** It uses your own model key (Anthropic, OpenAI, Gemini, DeepSeek,
   Groq, OpenRouter, a server on your network…), like the desktop app.

### Pairing with your computer

1. On the computer, open **Settings → Phone app** and turn on **Let my phone control this computer**. A QR
   code appears. On Windows, allow Breakpoint on **private networks** if the firewall asks.
2. On the phone, tap **My computer → Pair** (or **Settings → Scan pairing code**) and scan it. Both need
   to be on the same Wi-Fi.

The connection is encrypted with TLS. The phone pins the computer's certificate fingerprint, which comes
from the QR code, so another device on the network can't pretend to be your computer. Every connection
also needs the pairing token from the code. **Forget paired phones** on the computer makes a new code and
disconnects every phone. Requests sent to the computer use the computer's own model and speech settings.

### On Android

Breakpoint can see and use the screen through Android's **accessibility service**, the same mechanism screen
readers use. With it on, *"Send 'on my way' to Mom on WhatsApp"*, *"turn on the hotspot"* or *"set an alarm
for 6:30"* work by reading the controls on screen and tapping, typing and scrolling. It works from the list
of controls, not screenshots, so any model works and steps are cheap.

- Turn it on in **Settings → Phone control → Turn on**, then switch on **Breakpoint** under *Downloaded
  apps*. Android 13 and later block this for apps installed outside the Play Store until you allow it:
  **App info → ⋮ → Allow restricted settings**, then try again.
- It acts only while doing something you asked. It never types passwords or one-time codes, and it asks
  before sending, paying, deleting, posting or calling.

### On iPhone

iOS doesn't let any app control other apps, so on an iPhone Breakpoint works through **links**: calls, texts,
e-mail, maps, web pages, WhatsApp and your **Shortcuts** (*"run my Good night shortcut"*). For anything else,
make a Shortcut and ask Breakpoint to run it. The iPhone is a full remote for your computer.

The iPhone build isn't signed, because publishing to the App Store needs a paid Apple developer account.
To install it, use [AltStore](https://altstore.io) or [Sideloadly](https://sideloadly.io), which sign the
`.ipa` with your own Apple ID. With a free Apple ID the app has to be refreshed every 7 days.

### Voice on the phone

Tap the microphone, speak, and tap it again. Requests to the computer are transcribed by the computer's
speech settings. Requests to the phone use a Groq (free) or OpenAI key from **Settings → Voice**. Your
keyboard's own microphone button works everywhere too.

## Safety and privacy

- **What leaves your computer:** screenshots, the list of on-screen controls and your request go to the
  model provider you chose, and audio goes to the speech service you chose. Nothing is sent to the
  Breakpoint authors; there is no telemetry.
- **Fully local option:** Ollama or LM Studio plus on-device Whisper keeps everything on your machine.
- **Keys** live in the OS keychain. Settings and history live in your user profile (see below).
- **Sensitive actions** (send, buy, pay, delete, post, …) pause for your approval by default.
- **Prompt-injection guard:** text on screen, in web pages or in documents is treated as data, never as
  instructions to the agent.
- **Breakpoint hides its own windows** from its screenshots, and from screen recordings unless you turn on
  *Show in screen capture*.

AI models make mistakes. Watch what it does, especially in email, banking, shopping or anything you can't
undo. The software is provided as-is, without warranty (see [LICENSE](LICENSE)).

## Configuration

Settings are in **Settings** in the app. They're stored in:

- Windows: `%APPDATA%\Breakpoint\config.json`
- macOS: `~/Library/Application Support/Breakpoint/config.json`
- Linux: `~/.config/Breakpoint/config.json`

Whisper models are stored in `%LOCALAPPDATA%\Breakpoint\models` (Windows),
`~/Library/Application Support/Breakpoint/models` (macOS) or `~/.local/share/Breakpoint/models` (Linux).

Environment variables override the file: `BREAKPOINT_HOME` (another settings folder), `BREAKPOINT_PROVIDER`,
`BREAKPOINT_MODEL`, `BREAKPOINT_BASE_URL` and `BREAKPOINT_API_KEY`. Providers also read their usual
variables, such as `ANTHROPIC_API_KEY`, `OPENAI_API_KEY` and `DEEPSEEK_API_KEY`.

## Building from source

**You need:** [Rust](https://rustup.rs) (stable), [Node.js](https://nodejs.org) 20 or later, and the tools
to compile whisper.cpp (CMake and libclang):

- **Windows:** Visual Studio 2022 or later with the *Desktop development with C++* workload (includes
  CMake), and LLVM: `winget install LLVM.LLVM`. If CMake or libclang aren't found, create
  `src-tauri/.cargo/config.toml` (ignored by git) with your paths:
  ```toml
  [env]
  LIBCLANG_PATH = "C:/Program Files/LLVM/bin"
  CMAKE = "C:/Program Files/Microsoft Visual Studio/.../CMake/bin/cmake.exe"
  ```
- **macOS:** `xcode-select --install` and `brew install cmake`. Whisper uses Metal on Apple silicon.
- **Linux (Debian/Ubuntu):**
  ```sh
  sudo apt install libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev patchelf \
    libxdo-dev libasound2-dev libdbus-1-dev libssl-dev libx11-dev libxcb1-dev libxrandr-dev libxtst-dev \
    libpipewire-0.3-dev libwayland-dev libegl-dev libgbm-dev libclang-dev clang cmake
  ```
  For other distributions, see Tauri's [Linux prerequisites](https://v2.tauri.app/start/prerequisites/#linux)
  and add the audio, input and screenshot libraries above.

```sh
git clone https://github.com/anuragstpl/breakpoint.git
cd breakpoint
npm install
npm run app       # development build with hot reload
npm run bundle    # installers: NSIS + MSI on Windows, .app + .dmg on macOS, .deb + .rpm + AppImage on Linux
```

Installers are written to `src-tauri/target/release/bundle/`. Windows builds include the Visual C++ runtime
(see `.cargo/config.toml`), so they run on PCs without the redistributable.

**Checks:** `cargo test` in `src-tauri` runs the Rust tests; `npm run check` typechecks the front end.

**Phone app:** the code is in [`mobile/`](mobile). It's a separate Tauri 2 app that reuses the desktop's
model clients and ball animations. Install its packages and the desktop's (`npm install` in both folders),
then:

```sh
cd mobile
npx tauri android build --apk        # needs Android Studio's SDK and NDK, and JDK 17
npx tauri ios build                  # macOS with Xcode and an Apple developer team
cd src-tauri && cargo test           # Rust tests, including the pinned connection
```

The Android project, including the accessibility service, lives in `mobile/src-tauri/gen/android`. Release
APKs are signed when `mobile/src-tauri/gen/android/keystore.properties` points to a keystore (git ignores it).

**Automated builds:** [`.github/workflows/build.yml`](.github/workflows/build.yml) builds Windows, both
macOS versions, Linux, Android and an unsigned iPhone app on GitHub. Run it from the **Actions** tab, or push a tag such as `v0.2.0` to build and attach
the installers to a GitHub release.

## Project layout

```
src/                     Svelte front end
  bar/                   floating bar, ball styles (bar/balls/), activity feed
  overlay/               on-screen pointer, shapes and captions
  settings/              settings app
  lib/                   IPC with the backend, theme
src-tauri/src/           Rust backend
  agent.rs               the agent loop: prompt, streaming, review, screenshot pruning
  llm/                   providers: openai.rs, anthropic.rs, codex.rs, cli.rs, reply.rs, oauth.rs
  tools.rs               tool schemas and execution, screen-settle detection
  screen.rs              capture, resize, grid
  input.rs               mouse and keyboard
  uia.rs                 Windows UI Automation (numbered controls)
  apps.rs                installed-app index and launching
  voice.rs, stt*.rs      microphone, voice detection, speech to text, speech output
  monitor.rs             Esc-Esc, takeover, corner failsafe
  commands.rs            instant commands
  safety.rs              review rules
  pricing.rs             per-task cost
  remote.rs              the phone remote: pinned-TLS WebSocket server and pairing QR code
  engine.rs, api.rs      routing, state and the commands the UI calls
mobile/                  the phone app (Tauri 2, Android and iPhone)
  src/                   phone UI (Svelte)
  src-tauri/src/         agent.rs (phone assistant), remote.rs (link to the computer), device.rs, store.rs
  src-tauri/gen/android/ Android project; BreakpointService.kt is the accessibility service
```

## Known limits

- **macOS is untested on real hardware.** It builds from the same code; the numbered control list is
  Windows-only, so on a Mac the model works from screenshots alone. Reports and fixes are very welcome.
- **Linux is untested on real hardware** too. It builds in CI; it needs an X11 session to act (Wayland
  blocks simulated input), and like macOS it works from screenshots alone. Spoken replies use `spd-say` or
  `espeak-ng` if one is installed.
- **On-device Whisper runs on the CPU on Windows and Linux**: about a second per command on a fast, idle PC, but many
  seconds on a busy or power-limited laptop. A Groq or Speechify key is faster there.
- **Local models are slow without a GPU.** A small vision model on a laptop CPU can take minutes per step.
- **The phone app is new and not yet tested on real phones.** Both builds compile in CI; the Android app has
  only been opened on an emulator, and the iPhone app hasn't been run yet. Screen control on Android works with apps that expose their controls to
  accessibility; some games and custom-drawn apps don't.
- **Unsigned builds** trigger SmartScreen and Gatekeeper warnings (see [Download](#download)).

## Contributing

Bug reports, ideas and pull requests are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) to get started,
and please report security problems privately as described in [SECURITY.md](SECURITY.md).

## Licence

[MIT](LICENSE). You can use, change and share Breakpoint freely, including commercially, as long as the
licence notice stays with it.

## Credits

- [Tauri](https://tauri.app), [Svelte](https://svelte.dev) and the Rust ecosystem.
- [whisper.cpp](https://github.com/ggml-org/whisper.cpp) via [whisper-rs](https://github.com/tazz4843/whisper-rs)
  for on-device speech to text.
- Continent outlines for the globe ball from [Natural Earth](https://www.naturalearthdata.com) (public domain).
