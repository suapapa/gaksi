<img src="packaging/macos/app-icon.svg" alt="Ravatar" width="96" height="96" />

# Ravatar

macOS-first **Live2D-style transparent desktop avatar** built on **Nano Banana 3 separated layers**, featuring a borderless transparent desktop overlay, menu bar tray, native control panel, and local REST/gRPC remote control.

> **Note**: Ravatar uses a custom 2D triangle-grid WebGPU rig over separated layer images. It is **not** affiliated with Live2D Inc. and does not use the Live2D Cubism SDK or `.moc3` files.

## Install (Homebrew)

Homebrew 6+ requires [tap trust](https://docs.brew.sh/Tap-Trust) before evaluating Ruby casks in a third-party tap. One-line install (trusts only this cask) is recommended:

```sh
brew install --cask suapapa/tools/ravatar
```

Or tap and trust explicitly:

```sh
brew tap suapapa/tools
brew trust --cask suapapa/tools/ravatar
brew install --cask ravatar
```

This installs `/Applications/Ravatar.app` (with the default `go-gopher` character bundled) and links the `ravatar` CLI binary into your Homebrew `bin` directory.

Update to the latest release:

```sh
brew upgrade --cask ravatar
```

## Avatar Interactions & Shortcuts

- **Left Click**: Hop impulse + temporary reaction expression
- **Left Drag** (or `Option + Drag`): Move overlay window across desktop
- **Right Drag**: Pan character inside viewport
- **Mouse Wheel**: Zoom (`0.6×` – `3.0×`)
- **Double Click**: Reset camera view
- `w`: Toggle wireframe mesh overlay
- `e`: Toggle exploded layer breakdown
- `Space`: Play `hop` motion
- `Cmd+,`: Open / focus Control & Settings Panel
- `Cmd+Shift+T`: Toggle Click-Through mode (also available from the menu bar tray)

Most startup options (character selection, overlay transparency, click-through, API bind addresses, and bearer token) can be configured interactively in **Settings (`Cmd+,`)** or the menu bar tray.

## Creating Custom Character (Agent Skill)

Ravatar provides the [`ravatar-character`](skills/ravatar-character/SKILL.md) agent skill to turn a character idea or illustration into a ready-to-run Ravatar character package (`model.yaml` + `parts/*.webp`) using Nano Banana 3 (Google Gemini API).

Install the skill for your AI coding agent:

```sh
npx skills add suapapa/ravatar --skill ravatar-character
```

1. Set `GEMINI_API_KEY` and follow the setup steps in [`skills/ravatar-character/SKILL.md`](skills/ravatar-character/SKILL.md).
2. Ask your agent to generate a character package into `assets/characters/<slug>/` (or your custom characters directory).
3. Load it from **Settings (`Cmd+,`) → Character**, the menu bar tray, or:
   ```sh
   ravatar --character /path/to/<slug>
   ```

## Remote Control

External scripts, TTS lip-sync pipelines, Stream Deck, and AI agents can inspect state and drive expressions, motions, gaze, mouth openness, and overlay window flags locally.

Set `RAVATAR_API_TOKEN` (or configure `api.api_token` in **Settings → API Servers**) to require `Authorization: Bearer <token>` on all endpoints/RPCs except health checks.

### REST API

Default address: `http://127.0.0.1:7780`

```sh
# Check health & full state
curl -s http://127.0.0.1:7780/api/v1/health | jq
curl -s http://127.0.0.1:7780/api/v1/state | jq

# Trigger expression or motion
curl -s -X POST http://127.0.0.1:7780/api/v1/expression -H 'Content-Type: application/json' -d '{"name":"wink","duration_ms":1300}'
curl -s -X POST http://127.0.0.1:7780/api/v1/motion -H 'Content-Type: application/json' -d '{"name":"nod"}'

# Stream live TTS mouth openness (auto-decays back to 0 after ttl_ms)
curl -s -X POST http://127.0.0.1:7780/api/v1/talk -H 'Content-Type: application/json' -d '{"open":0.75,"form":0.2,"ttl_ms":180}'

# Toggle click-through or transparent overlay
curl -s -X PATCH http://127.0.0.1:7780/api/v1/window -H 'Content-Type: application/json' -d '{"click_through":true,"transparent_overlay":true}'
```

See [`docs/API.md`](docs/API.md) for the full endpoint reference, validation rules, and integration examples.

### gRPC API

Default address: `127.0.0.1:7781`

The same avatar controls—plus streaming `WatchState` and `StreamTalk` RPCs—are exposed over gRPC via [`proto/ravatar/v1/ravatar.proto`](proto/ravatar/v1/ravatar.proto). See [`docs/GRPC.md`](docs/GRPC.md) for RPC details and [`packages/go`](packages/go) for the official Go client.
