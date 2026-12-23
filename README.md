<img src="packaging/macos/app-icon.svg" alt="Gaksi" width="96" height="96" />

# Gaksi

The name comes from **gaksi** (각시), the traditional Korean mask and doll.

macOS-first **Live2D-style transparent desktop avatar** built on **Nano Banana 3 separated layers**, featuring a borderless transparent desktop overlay, menu bar tray, native control panel, and local REST/gRPC remote control.

> **Note**: Gaksi uses a custom 2D triangle-grid WebGPU rig over separated layer images. It is **not** affiliated with Live2D Inc. and does not use the Live2D Cubism SDK or `.moc3` files.

## Install (Homebrew)

Homebrew 6+ requires [tap trust](https://docs.brew.sh/Tap-Trust) before evaluating Ruby casks in a third-party tap. One-line install (trusts only this cask) is recommended:

```sh
brew install --cask suapapa/tools/gaksi
```

This installs `/Applications/Gaksi.app` (with the default `go-gopher` character bundled) and links the `gaksi` CLI binary into your Homebrew `bin` directory.

Update to the latest release:

```sh
brew upgrade --cask suapapa/tools/gaksi
```

## Creating Custom Character (Agent Skill)

Gaksi provides the [`gaksi-character`](skills/gaksi-character/SKILL.md) agent skill to turn a character idea or illustration into a ready-to-run Gaksi character package (`model.yaml` + `parts/*.webp`) using Nano Banana 3 (Google Gemini API).

Install the skill for your AI coding agent:

```sh
npx skills add suapapa/gaksi --skill gaksi-character
```

1. Set `GEMINI_API_KEY` and follow the setup steps in [`skills/gaksi-character/SKILL.md`](skills/gaksi-character/SKILL.md).
2. Ask your agent to generate a character package into `assets/characters/<slug>/` (or your custom characters directory, either as a folder or as a `.gaksi` archive of the character folder).
3. Load it from **Settings (`Cmd+,`) → Character**, the menu bar tray, or:
   ```sh
   gaksi --character /path/to/<slug>   # or /path/to/<slug>.gaksi
   ```

![Example custom characters created with the gaksi-character skill](docs/images/custom-characters.webp)

*Examples of custom characters you can create with `gaksi-character`.*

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

## Remote Control

External scripts, TTS lip-sync pipelines, Stream Deck, and AI agents can inspect state and drive expressions, motions, gaze, mouth openness, and overlay window flags locally.

Set `GAKSI_API_TOKEN` (or configure `api.api_token` in **Settings → API Servers**) to require `Authorization: Bearer <token>` on all endpoints/RPCs except health checks.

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

The same avatar controls—plus streaming `WatchState` and `StreamTalk` RPCs—are exposed over gRPC via [`proto/gaksi/v1/gaksi.proto`](proto/gaksi/v1/gaksi.proto). See [`docs/GRPC.md`](docs/GRPC.md) for RPC details and [`packages/go`](packages/go) for the official Go client.

### Control with Gokdu

[Gokdu](https://github.com/suapapa/gokdu) is a companion Go CLI and library that choreographs Gaksi's expressions, gestures, and lip-sync along a script or audio timeline over gRPC (`127.0.0.1:7781`). The name comes from **kkokdugaksi** (꼭두각시): Gaksi is the figure on stage, and Gokdu is the hand that pulls the strings.

- **Timeline choreography & TTS**: Play scripts, cue sheets, or `.srt` + `.wav` recordings while automatically driving timed expressions, motions, and lip-sync.
- **High-level Go package (`pkg/gaksi`)**: Control expressions, reactions, motions, gaze, zoom, and lip-sync streams from Go without dealing with raw protobuf messages.

```sh
gokdu health
gokdu speak --text "안녕하세요 오늘은 새로운 기능을 소개할게요"
```

See the [Gokdu repository](https://github.com/suapapa/gokdu) for installation, `.env` setup, cue sheet syntax, and Go library examples.
