# Ravatar REST API 사용 가이드

Ravatar는 로컬호스트(`127.0.0.1:7780` 기본)에서 동작하는 HTTP/JSON REST API를 제공합니다. 같은 기능은 gRPC(`127.0.0.1:7781` 기본)로도 제공되며, 자세한 내용은 [`GRPC.md`](GRPC.md)를 참고하세요.
외부 스크립트, TTS 립싱크 파이프라인, LLM 에이전트, Stream Deck 등에서 아바타의 표정·모션·시선·입 벌림·오버레이 창 상태를 실시간으로 조회하고 제어할 수 있습니다.

> **참고**: Ravatar는 Nano Banana 3 분리 레이어(`model.yaml` + 크롭 WebP) 기반의 자체 WebGPU Live2D 스타일 리그이며, Live2D Inc. 또는 Cubism `.moc3` SDK와 무관합니다.

---

## 1. 서버 실행 및 연결 설정

### CLI 실행 옵션

```sh
# GUI 오버레이 + 트레이 + REST API 함께 실행 (기본 127.0.0.1:7780)
./target/release/ravatar

# 다른 포트/주소에 바인딩
./target/release/ravatar --api-bind 127.0.0.1:17780

# GUI·트레이 없이 시뮬레이션 + REST API만 실행 (자동화/TTS 워커/CI용)
./target/release/ravatar --headless --api-bind 127.0.0.1:7780

# 브라우저 앱(localhost 웹 대시보드 등)에서 호출할 수 있도록 CORS 허용
./target/release/ravatar --api-cors

# REST API 서버 비활성화 (GUI 단독 실행)
./target/release/ravatar --no-api
```

### `config.json` 설정

macOS에서는 기본 설정 파일이 `~/Library/Application Support/dev.homin.ravatar/config.json`에 저장됩니다.

```json
{
  "character_dir": "assets/characters/go-gopher",
  "language": "ko",
  "api": {
    "enabled": true,
    "bind_addr": "127.0.0.1:7780",
    "cors_enabled": false,
    "api_token": null
  }
}
```

- CLI 플래그 `--api-bind`, `--no-api`, `--api-cors`가 `config.json` 설정보다 우선합니다.
- GUI 실행 중이라면 메뉴 바 트레이의 **REST API URL 복사** 또는 컨트롤 패널 하단 **URL 복사** 버튼으로 현재 바인딩된 주소를 클립보드에 복사할 수 있습니다.

---

## 2. 인증(Bearer Token) 및 CORS

### 선택적 Bearer 인증

기본값은 인증 비활성 상태(루프백 전용)입니다. 다음 중 하나가 비어 있지 않은 문자열로 설정되면 **`GET /api/v1/health`를 제외한 모든 엔드포인트**에 `Authorization: Bearer <token>` 헤더가 필요합니다.

1. 환경 변수 `RAVATAR_API_TOKEN` (최우선)
2. `config.json`의 `api.api_token`

```sh
RAVATAR_API_TOKEN="my-secret-token" ./target/release/ravatar

curl -s http://127.0.0.1:7780/api/v1/state \
  -H "Authorization: Bearer my-secret-token" | jq
```

토큰이 없거나 일치하지 않으면 `401 Unauthorized`가 반환됩니다.

### CORS

기본적으로 CORS 헤더는 비활성화되어 있습니다. 브라우저 기반 컨트롤러에서 직접 호출하려면 `--api-cors` 플래그를 주거나 `config.json`에서 `"cors_enabled": true`로 설정하세요.

---

## 3. 공통 요청/응답 규칙 및 에러 코드

- **요청 헤더**: JSON 본문을 받는 `POST` / `PATCH` 요청은 `Content-Type: application/json`이 필요합니다.
- **엄격한 스키마 검증**: 정의되지 않은 키를 보내거나(`deny_unknown_fields`), `NaN`/`Infinity`, 범위를 벗어난 숫자, 존재하지 않는 열거형 이름을 보내면 즉시 `400 Bad Request`를 반환합니다.
- **빈 JSON 본문 주의**: 선택 필드만 있는 `POST /api/v1/reset` 등도 JSON 파서를 거치므로 최소 `{}`를 전달해야 합니다.

### 공통 에러 응답 형식

```json
{
  "error": {
    "code": "invalid_expression",
    "message": "unknown expression: happy"
  }
}
```

| HTTP 상태 | `error.code` | 발생 원인 |
| --- | --- | --- |
| `400` | `invalid_json` | JSON 문법 오류, 타입 불일치, 허용되지 않은 필드(`unknown field`), `Content-Type` 누락 |
| `400` | `non_finite_float` | `NaN` 또는 `Infinity` 입력 |
| `400` | `out_of_range` | 허용 범위 밖의 숫자 (`params`, `settings`, `ttl_ms`, `open`, `form`, `width`, `height`, `zoom`, `nx`, `ny`) |
| `400` | `invalid_expression` | 알 수 없는 표정 이름 |
| `400` | `invalid_duration` | `duration_ms`가 `0`인 경우 |
| `400` | `invalid_motion` | 알 수 없는 모션 이름 |
| `400` | `invalid_mode` | 알 수 없는 모드 이름 (`follow`, `idle`, `manual` 외) |
| `400` | `invalid_param` | 알 수 없는 파라미터 이름 |
| `400` | `invalid_bg` | 알 수 없는 배경 모드 (`transparent`, `clear`, `dark`, `studio`, `green` 외) |
| `400` | `invalid_talk_request` | `talking`과 `open`을 둘 다 생략하거나 둘 다 동시에 전달한 경우 |
| `400` | `invalid_pointer` | `clear: true`, `(nx, ny)`, `(x, y)` 중 아무것도 유효하지 않은 경우 |
| `401` | `unauthorized` | Bearer 토큰 누락 또는 불일치 |
| `404` | `unknown_part` | `PATCH /api/v1/parts/{id}`에 존재하지 않는 파츠 ID 지정 |
| `500` | `internal_error` | 시뮬레이션 루프 종료 또는 내부 락 오류 |

---

## 4. 엔드포인트 요약

| Method & Path | 용도 | 인증 필요 |
| --- | --- | --- |
| [`GET /api/v1/health`](#get-apiv1health) | 서버 생존 여부 및 캐릭터/버전 확인 | 아니오 |
| [`GET /api/v1/state`](#get-apiv1state) | 현재 파라미터·핀·표정·모션·창·FPS 전체 스냅샷 조회 | 예 (토큰 설정 시) |
| [`GET /api/v1/model`](#get-apiv1model) | 정적 캐릭터 메타데이터, 랜드마크, 파츠 목록 조회 | 예 |
| `GET /api/v1/characters` | 발견된 캐릭터(폴더 및 `.zip` 패키지) 목록과 현재 활성 slug 조회 | 예 |
| `POST /api/v1/character` | `{ "character": "<slug, 폴더 경로 또는 .zip 경로>" }`로 활성 캐릭터 전환 | 예 |
| [`POST /api/v1/expression`](#post-apiv1expression) | 기본 표정 변경 또는 일시적 리액션 표정 실행 | 예 |
| [`POST /api/v1/motion`](#post-apiv1motion) | 원샷 모션(`nod`/`tilt`/`breeze`/`hop`) 또는 `talk` 토글 | 예 |
| [`PATCH /api/v1/params`](#patch-apiv1params) | 14개 파라미터 값 설정·핀 고정·핀 해제·모드 전환 | 예 |
| [`DELETE /api/v1/params/pins`](#delete-apiv1paramspins) | 전체 또는 일부 파라미터 핀 고정 해제 | 예 |
| [`PATCH /api/v1/settings`](#patch-apiv1settings) | 호흡·물리·머리카락·바람 강도 조절 | 예 |
| [`PATCH /api/v1/toggles`](#patch-apiv1toggles) | 모드, 자동 행동, 와이어프레임, 분해뷰, 배경, 전역 커서 토글 | 예 |
| [`PATCH /api/v1/parts/{id}`](#patch-apiv1partsid) | 개별 파츠 레이어 표시/숨김 전환 | 예 |
| [`POST /api/v1/talk`](#post-apiv1talk) | 절차적 말하기 토글 또는 실시간 TTS 립싱크 스트리밍 | 예 |
| [`PATCH /api/v1/window`](#patch-apiv1window) | 투명 오버레이, 클릭 통과, 항상 위, 창 위치/크기, 줌/팬 제어 | 예 |
| [`POST /api/v1/pointer`](#post-apiv1pointer) | 가상 시선/커서 좌표 주입 및 해제 | 예 |
| [`POST /api/v1/reset`](#post-apiv1reset) | 카메라 뷰 및/또는 파라미터·핀·표정·파츠 초기화 | 예 |

---

## 5. 엔드포인트 상세 레퍼런스

### `GET /api/v1/health`

서버 동작 여부, 버전, 로드된 캐릭터 슬러그, `--headless` 여부를 반환합니다. Bearer 토큰이 활성화되어 있어도 인증 없이 호출할 수 있습니다.

```sh
curl -s http://127.0.0.1:7780/api/v1/health | jq
```

```json
{
  "status": "ok",
  "version": "0.1.0",
  "character": "go-gopher",
  "headless": false
}
```

---

### `GET /api/v1/state`

시뮬레이션의 실시간 상태 스냅샷(`RigSnapshot`)을 반환합니다.

```sh
curl -s http://127.0.0.1:7780/api/v1/state | jq
```

```json
{
  "character": "go-gopher",
  "language": "ko",
  "mode": "follow",
  "expr": "normal",
  "react_expr": null,
  "active_motion": null,
  "talking": false,
  "live_talk_open": 0.0,
  "params": {
    "ax": 0.0, "ay": 0.0, "az": 0.0,
    "bx": 0.0, "bz": 0.0,
    "eyeL": 1.0, "eyeR": 1.0,
    "ebx": 0.0, "eby": 0.0,
    "browY": 0.0, "browA": 0.0,
    "mOpen": 0.0, "mForm": 0.15, "cheek": 0.0
  },
  "pins": {},
  "settings": {
    "breath": 1.0,
    "physics": 1.0,
    "hair": 1.0,
    "wind": 0.0
  },
  "auto": {
    "blink": true,
    "breath": true,
    "idle": true,
    "physics": true
  },
  "wire": false,
  "layers": false,
  "explode": 0.0,
  "bg": "transparent",
  "window": {
    "transparent_overlay": true,
    "click_through": false,
    "always_on_top": true,
    "visible": true,
    "global_cursor": true,
    "ignore_keyboard": false,
    "ignore_mouse_follow": false,
    "control_panel_open": false,
    "window_drag_mode": "window",
    "x": 1176,
    "y": 336,
    "width": 520,
    "height": 680,
    "zoom": 1.0,
    "pan_x": 0.0,
    "pan_y": 0.0
  },
  "pointer": null,
  "parts": [
    {
      "id": "back_hair",
      "role": "back_hair",
      "z": 10.0,
      "visible": true,
      "crop": { "x": 523.0, "y": 228.0, "w": 711.0, "h": 732.0 }
    }
  ],
  "fps": 60.0
}
```

---

### `GET /api/v1/model`

현재 로드된 캐릭터의 정적 스펙(`schema`, 캔버스 크기 `width`/`height`, `meta`, `landmarks`, `tuning`, `z` 오름차순 `parts`)을 반환합니다.

```sh
curl -s http://127.0.0.1:7780/api/v1/model | jq '.parts | map({id, role, z})'
```

---

### `POST /api/v1/expression`

기본 표정을 변경하거나, `duration_ms`를 지정해 일시적인 리액션 표정(`react_expr`)을 재생합니다.

- **요청 필드**
  - `name` (`string`, 필수): `"normal"`, `"smile"`, `"tsun"`, `"shy"`, `"wink"`, `"surprised"`, `"angry"`, `"sleepy"`
  - `duration_ms` (`integer | null`, 선택): `> 0` 밀리초. 지정하면 기본 표정(`expr`)은 유지한 채 해당 시간 동안만 `react_expr`로 덮어씁니다. 생략 또는 `null`이면 `expr`을 영구 변경합니다(수동 모드였던 경우 `follow`로 전환).

```sh
# 기본 표정을 미소로 변경
curl -s -X POST http://127.0.0.1:7780/api/v1/expression \
  -H "Content-Type: application/json" \
  -d '{"name": "smile"}' | jq

# 1.3초 동안만 윙크 리액션 후 원래 표정으로 복귀
curl -s -X POST http://127.0.0.1:7780/api/v1/expression \
  -H "Content-Type: application/json" \
  -d '{"name": "wink", "duration_ms": 1300}' | jq
```

```json
{
  "expr": "smile",
  "react_expr": "wink"
}
```

---

### `POST /api/v1/motion`

원샷 모션 커브를 재생하거나 `talk` 모션을 토글합니다.

- **요청 필드**
  - `name` (`string`, 필수):
    - `"nod"` (1.5초 끄덕이기)
    - `"tilt"` (2.4초 고개 갸우뚱)
    - `"breeze"` (5.5초 산들바람 + 머리카락 돌풍)
    - `"hop"` (1.1초 폴짝 + 수직 스프링 충격)
    - `"talk"` (연속 절차적 말하기 토글)

```sh
curl -s -X POST http://127.0.0.1:7780/api/v1/motion \
  -H "Content-Type: application/json" \
  -d '{"name": "nod"}' | jq
```

```json
{
  "motion": "nod",
  "talking": false
}
```

---

### `PATCH /api/v1/params`

14개 리깅 파라미터를 직접 지정하거나 핀 고정/해제합니다.

- **요청 필드**
  - `params` (`object`, 선택, 기본 `{}`): `{ "<key>": number | null }`. 값에 `null`을 전달하면 해당 키의 핀과 수동 값을 해제합니다.
  - `pin` (`boolean | null`, 선택):
    - `true`: 해당 파라미터를 `pins`에 고정해 표정·커서 추적·자동 시선이 덮어쓰지 못하게 합니다.
    - `false`: 핀을 해제합니다(`mode: "manual"`이 아니라면 다음 프레임부터 자동/표정 목표값으로 복귀).
    - 생략(`null`): `mode`가 `"manual"`이 아니면 자동 핀 고정, `"manual"`이면 핀 없이 수동 값으로만 기록.
  - `mode` (`string | null`, 선택): `"follow"`, `"idle"`, `"manual"`

#### 지원 파라미터 14종

| 키 | 범위 | 기본값 | 설명 |
| --- | --- | --- | --- |
| `ax` | `-1.0 ..= 1.0` | `0.0` | 얼굴 좌우 회전 |
| `ay` | `-1.0 ..= 1.0` | `0.0` | 얼굴 상하 끄덕임 |
| `az` | `-15.0 ..= 15.0` | `0.0` | 얼굴 기울기 (도) |
| `bx` | `-1.0 ..= 1.0` | `0.0` | 몸통 좌우 기울임 |
| `bz` | `-1.0 ..= 1.0` | `0.0` | 몸통 비틀림 |
| `eyeL` | `0.0 ..= 1.2` | `1.0` | 왼쪽 눈 개폐 (`>1.0`은 놀란 큰 눈) |
| `eyeR` | `0.0 ..= 1.2` | `1.0` | 오른쪽 눈 개폐 |
| `ebx` | `-1.0 ..= 1.0` | `0.0` | 동공 시선 X |
| `eby` | `-1.0 ..= 1.0` | `0.0` | 동공 시선 Y |
| `browY` | `-1.0 ..= 1.0` | `0.0` | 눈썹 높이 |
| `browA` | `-1.0 ..= 1.0` | `0.0` | 눈썹 각도/표정 |
| `mOpen` | `0.0 ..= 1.0` | `0.0` | 입 벌림 정도 |
| `mForm` | `-1.0 ..= 1.0` | `0.15` | 입꼬리 모양 (`-` 찡그림, `+` 미소) |
| `cheek` | `0.0 ..= 1.0` | `0.0` | 볼 홍조 강도 |

> **참고**: `eyeL` 또는 `eyeR`이 핀 고정되어 있거나 `mode`가 `"manual"`인 동안에는 자동 눈 깜빡임(`auto.blink`)이 일시 정지됩니다.

```sh
# 특정 파라미터만 핀 고정
curl -s -X PATCH http://127.0.0.1:7780/api/v1/params \
  -H "Content-Type: application/json" \
  -d '{"params": {"ax": 0.4, "cheek": 0.75}, "pin": true}' | jq

# ax 핀 해제 + 수동 모드로 입 벌림 제어
curl -s -X PATCH http://127.0.0.1:7780/api/v1/params \
  -H "Content-Type: application/json" \
  -d '{"params": {"ax": null, "mOpen": 0.6}, "mode": "manual"}' | jq
```

---

### `DELETE /api/v1/params/pins`

고정된 파라미터 핀을 모두 해제하거나, `keys` 쿼리로 특정 키만 해제합니다.

```sh
# ax, ay 핀만 해제
curl -s -X DELETE "http://127.0.0.1:7780/api/v1/params/pins?keys=ax,ay" | jq

# 모든 핀 해제
curl -s -X DELETE http://127.0.0.1:7780/api/v1/params/pins | jq
```

```json
{
  "pins": {}
}
```

---

### `PATCH /api/v1/settings`

즉시 반영되는 물리·호흡·바람 강도를 설정합니다. 네 필드 모두 선택 사항이며 범위는 **`0.0 ..= 2.0`**입니다.

| 필드 | 기본값 | 설명 |
| --- | --- | --- |
| `breath` | `1.0` | 호흡 진폭 배율 |
| `physics` | `1.0` | 스프링 물리 반동 강도 |
| `hair` | `1.0` | 머리카락 흔들림 진폭 |
| `wind` | `0.0` | 상시 바람 세기 |

```sh
curl -s -X PATCH http://127.0.0.1:7780/api/v1/settings \
  -H "Content-Type: application/json" \
  -d '{"wind": 1.1, "hair": 1.5}' | jq
```

---

### `PATCH /api/v1/toggles`

동작 모드, 자동 애니메이션, 디버그 뷰, 배경 모드를 한 번에 토글합니다.

- **요청 필드 (모두 선택)**
  - `mode`: `"follow"` | `"idle"` | `"manual"`
  - `blink`, `breath`, `physics`, `idle`: `boolean`
  - `wire`: `boolean` (메시 와이어프레임 표시)
  - `layers`: `boolean` (대각선 레이어 분해 뷰)
  - `bg`: `"transparent"` (별칭 `"clear"`), `"dark"`, `"studio"`, `"green"`
  - `global_cursor`: `boolean` (OS 전역 커서 추적)

```sh
curl -s -X PATCH http://127.0.0.1:7780/api/v1/toggles \
  -H "Content-Type: application/json" \
  -d '{"mode": "follow", "blink": true, "wire": false, "bg": "transparent"}' | jq
```

---

### `PATCH /api/v1/parts/{id}`

개별 파츠 레이어의 표시(장착) 여부를 전환합니다. `model.yaml`에서 `optional: true`(기본값 `false`)로 지정된 파츠는 초기 상태에서 숨겨져(`visible: false`) 있으며, 사용자가 선택해 `{"visible": true}`로 전환했을 때만 표시됩니다. 존재하지 않는 ID를 지정하면 `404 Not Found` (`unknown_part`)를 반환합니다.

`go-gopher` 기본 파츠 ID (z 순서):
`body`, `scarf`, `head_base`, `eye_white`, `iris`, `eyes_closed`, `mouth_open`, `mouth_closed`, `nose`, `santa_hat`

```sh
curl -s -X PATCH http://127.0.0.1:7780/api/v1/parts/santa_hat \
  -H "Content-Type: application/json" \
  -d '{"visible": false}' | jq
```

```json
{
  "id": "santa_hat",
  "visible": false
}
```

---

### `POST /api/v1/talk`

두 가지 말하기 방식을 지원합니다. **`talking`과 `open` 중 정확히 하나만** 전달해야 합니다.

1. **절차적 말하기 모드**: `{ "talking": true | false }`
   - 랜덤 말하기 리듬으로 입·고개·눈썹을 움직입니다. (`talking: false`는 활성 `live_talk`도 함께 중단합니다.)
2. **실시간 TTS 립싱크 스트리밍**: `{ "open": 0.0..=1.0, "form"?: -1.0..=1.0, "ttl_ms"?: 1..=30000 }`
   - `ttl_ms`(기본 `200`ms) 동안 `mOpen`(및 선택적 `mForm`)을 즉시 구동합니다.
   - 지정한 `ttl_ms` 내에 다음 패킷이 오지 않으면 `live_talk_open`이 자동으로 `0.0`으로 초기화되어 오디오 스트림이 중단·크래시되어도 입이 열린 채 멈추지 않습니다.

```sh
# 실시간 음성 진폭에 맞춰 입 벌리기 (180ms 후 자동 닫힘)
curl -s -X POST http://127.0.0.1:7780/api/v1/talk \
  -H "Content-Type: application/json" \
  -d '{"open": 0.65, "form": 0.2, "ttl_ms": 180}' | jq
```

```json
{
  "talking": false,
  "live_talk_open": 0.65
}
```

---

### `PATCH /api/v1/window`

투명 오버레이 플래그, 창 위치/크기, 보조 컨트롤 패널, 카메라 줌/팬을 제어합니다.

- **요청 필드 (모두 선택)**
  - `transparent_overlay` (`boolean`): `true` 설정 시 macOS 창 그림자 제거·투명화, 배경(`bg`)도 자동으로 `"transparent"`로 전환
  - `click_through` (`boolean`): `true` 설정 시 마우스 클릭·드래그가 뒤 창으로 통과
  - `always_on_top` (`boolean`): 항상 위 레벨 전환
  - `visible` (`boolean`): 아바타 창 표시/숨김
  - `global_cursor` (`boolean`): 화면 전체 커서 추적 여부
  - `ignore_keyboard` (`boolean`): 키보드 단축키 입력 무시 여부
  - `ignore_mouse_follow` (`boolean`): 마우스 포인터 따라가기(전역·창 내부) 무시 여부
  - `control_panel_open` (`boolean`): GPUI 컨트롤 패널 창 열기/닫기
  - `x`, `y` (`integer`): 논리 픽셀 기준 창 좌상단 위치
  - `width`, `height` (`integer`, `160 ..= 4096`): 논리 픽셀 기준 창 크기
  - `zoom` (`number`, `0.6 ..= 3.0`): 카메라 확대/축소
  - `pan_x`, `pan_y` (`number`): 뷰포트 내 캐릭터 오프셋

```sh
curl -s -X PATCH http://127.0.0.1:7780/api/v1/window \
  -H "Content-Type: application/json" \
  -d '{"transparent_overlay": true, "click_through": true, "always_on_top": true, "width": 520, "height": 680}' | jq
```

---

### `POST /api/v1/pointer`

가상 포인터/시선 좌표를 주입하거나 해제합니다.

- **요청 필드** (우선순위: `clear` > `nx/ny` > `x/y`)
  - `clear` (`boolean`, 기본 `false`): `true`이면 API 포인터 오버라이드를 해제하고 OS 커서 추적으로 복귀
  - `nx`, `ny` (`number`, 각 `-1.0 ..= 1.0`): 정규화 시선 좌표
  - `x`, `y` (`number`): 아바타 창 내 논리 픽셀 좌표

> **참고**: API로 좌표를 주입하면 `POST /api/v1/pointer`로 `{"clear": true}`를 보내거나 `POST /api/v1/reset`(`params: true`)을 호출하기 전까지 `global_cursor` 폴링이 해당 시선을 덮어쓰지 않습니다.

```sh
# 오른쪽 위를 바라보게 하기
curl -s -X POST http://127.0.0.1:7780/api/v1/pointer \
  -H "Content-Type: application/json" \
  -d '{"nx": 0.6, "ny": 0.35}' | jq

# OS 커서 추적으로 복귀
curl -s -X POST http://127.0.0.1:7780/api/v1/pointer \
  -H "Content-Type: application/json" \
  -d '{"clear": true}' | jq
```

---

### `POST /api/v1/reset`

카메라 뷰와 파라미터/핀/표정/파츠 표시 상태를 초기화하고 전체 `RigSnapshot`을 반환합니다.

- **요청 필드**
  - `view` (`boolean`, 기본 `true`): `zoom=1.0`, `pan_x=0`, `pan_y=0` 초기화
  - `params` (`boolean`, 기본 `true`): 핀, 수동값, 설정(`S0`), 표정(`normal`), 모션, API 포인터 오버라이드, 모든 파츠 표시 초기화

```sh
# 전체 초기화 (빈 JSON 객체 `{}` 필수)
curl -s -X POST http://127.0.0.1:7780/api/v1/reset \
  -H "Content-Type: application/json" \
  -d '{}' | jq
```

---

## 6. 실전 연동 레시피

### Python: 실시간 TTS 오디오 립싱크 스트리밍

음성 재생 루프에서 ~30ms 간격으로 RMS 음량(`0.0..1.0`)을 계산해 `/api/v1/talk`로 전송하는 예시입니다.

```python
import json
import math
import time
import urllib.request

BASE = "http://127.0.0.1:7780"
TOKEN = None  # RAVATAR_API_TOKEN 사용 시 문자열 설정


def api(method: str, path: str, body: dict | None = None) -> dict:
    data = None if body is None else json.dumps(body).encode()
    headers = {"Content-Type": "application/json"} if data else {}
    if TOKEN:
        headers["Authorization"] = f"Bearer {TOKEN}"
    req = urllib.request.Request(f"{BASE}{path}", data=data, headers=headers, method=method)
    with urllib.request.urlopen(req, timeout=1.0) as resp:
        return json.loads(resp.read())


# 말 시작: 부드러운 미소 + 끄덕임
api("POST", "/api/v1/expression", {"name": "smile"})
api("POST", "/api/v1/motion", {"name": "nod"})

# 2초간 음절 발화 시뮬레이션 (실제 구현에서는 오디오 프레임 RMS 전달)
for step in range(60):
    amp = 0.45 + 0.45 * abs(math.sin(step * 0.45))
    form = 0.25 * math.sin(step * 0.2)
    api("POST", "/api/v1/talk", {"open": round(amp, 3), "form": round(form, 3), "ttl_ms": 150})
    time.sleep(0.033)

# 전송을 멈추면 150ms 뒤 입이 자동으로 닫힘
time.sleep(0.25)
print("live_talk_open =", api("GET", "/api/v1/state")["live_talk_open"])
```

### 셸 스크립트: 클릭 통과 토글 (Stream Deck / Raycast / 단축키용)

```sh
#!/usr/bin/env bash
set -euo pipefail

BASE="http://127.0.0.1:7780"
CUR=$(curl -s "$BASE/api/v1/state" | python3 -c 'import json,sys; print("false" if json.load(sys.stdin)["window"]["click_through"] else "true")')
curl -s -X PATCH "$BASE/api/v1/window" \
  -H "Content-Type: application/json" \
  -d "{\"click_through\": $CUR}" | python3 -m json.tool
```

### JavaScript / Node.js (`--api-cors` 활성화 시 브라우저에서도 동일)

```js
const BASE = 'http://127.0.0.1:7780';

async function react(expr, motion) {
  await fetch(`${BASE}/api/v1/expression`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ name: expr, duration_ms: 1500 }),
  });
  await fetch(`${BASE}/api/v1/motion`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ name: motion }),
  });
}

await react('surprised', 'hop');
```
