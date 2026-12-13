# Ravatar gRPC API

Ravatar는 REST API와 같은 아바타 제어 기능을 gRPC로도 제공합니다. 기본 주소는 `127.0.0.1:7781`입니다.

서비스 정의는 [`proto/ravartar/v1/ravartar.proto`](../proto/ravartar/v1/ravartar.proto)에 있습니다. Go 클라이언트는 [`packages/go`](../packages/go)에 있습니다.

## 실행

GUI 또는 `--headless`로 실행하면 REST API와 함께 gRPC 서버가 시작됩니다.

```sh
./target/release/ravartar --headless --api-bind 127.0.0.1:7780 --grpc-bind 127.0.0.1:7781
./target/release/ravartar --no-grpc
./target/release/ravartar --no-api --grpc-bind 127.0.0.1:7781
```

`--no-api`만 지정하면 gRPC도 함께 꺼집니다. gRPC만 쓰려면 `--grpc-bind`를 같이 지정하세요.

`config.json`의 `api.grpc_enabled`와 `api.grpc_bind_addr`로 기본 동작을 바꿀 수 있습니다.

```json
{
  "api": {
    "enabled": true,
    "bind_addr": "127.0.0.1:7780",
    "grpc_enabled": true,
    "grpc_bind_addr": "127.0.0.1:7781"
  }
}
```

## 인증

`RAVARTAR_API_TOKEN` 또는 `api.api_token`이 비어 있지 않으면 `Health`를 제외한 모든 RPC에 메타데이터 `authorization: Bearer <token>`이 필요합니다.

검증 오류는 gRPC 상태 코드로 돌아옵니다.

| 상태 | REST와 같은 경우 |
| --- | --- |
| `InvalidArgument` | `400` 검증 실패 |
| `Unauthenticated` | `401` 토큰 누락 또는 불일치 |
| `NotFound` | `404` 알 수 없는 캐릭터 또는 파츠 |
| `Internal` | `500` 내부 오류 |

원래 오류 코드(`invalid_expression`, `unknown_part` 등)는 트레일러 메타데이터 `x-ravartar-error-code`에 들어 있습니다.

## RPC

| RPC | REST |
| --- | --- |
| `Health` | `GET /api/v1/health` |
| `GetState` | `GET /api/v1/state` |
| `GetModel` | `GET /api/v1/model` |
| `ListCharacters` | `GET /api/v1/characters` |
| `SwitchCharacter` | `POST /api/v1/character` |
| `SetExpression` | `POST /api/v1/expression` |
| `PlayMotion` | `POST /api/v1/motion` |
| `PatchParams` | `PATCH /api/v1/params` |
| `ClearPins` | `DELETE /api/v1/params/pins` |
| `PatchSettings` | `PATCH /api/v1/settings` |
| `PatchToggles` | `PATCH /api/v1/toggles` |
| `SetPartVisible` | `PATCH /api/v1/parts/{id}` |
| `Talk` | `POST /api/v1/talk` |
| `PatchWindow` | `PATCH /api/v1/window` |
| `SetPointer` | `POST /api/v1/pointer` |
| `Reset` | `POST /api/v1/reset` |
| `WatchState` | 상태 스냅샷 스트림 |
| `StreamTalk` | 실시간 립싱크 프레임 스트림 |

`PatchParams`에서 파라미터를 해제하려면 `ParamUpdate.value`를 비워 두세요. `ClearPins`의 `keys`가 비어 있으면 모든 핀을 해제합니다.

`WatchState`는 현재 상태를 먼저 보내고, 이후 변경된 스냅샷을 보냅니다. `interval_ms`가 0이면 50ms 간격으로 확인합니다.

`StreamTalk`는 각 프레임의 `open`, `form`, `ttl_ms`를 `Talk`의 실시간 립싱크와 같은 규칙으로 적용하고, 스트림이 끝나면 마지막 상태를 반환합니다.
