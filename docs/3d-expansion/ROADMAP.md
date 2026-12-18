# Ravatar 3D 확장 구현 로드맵, ADR 및 검증 게이트

이 문서는 [`ARCHITECTURE.md`](./ARCHITECTURE.md)와 [`VRM_GENERATION_SKILL.md`](./VRM_GENERATION_SKILL.md)의 설계를 실제 코드·에셋·스킬로 구현하기 위한 **Wave 단위 실행 계획**, **아키텍처 결정 기록(ADR)**, **크레이트 영향 매트릭스**, **리스크 완화 전략**, **검증 게이트**를 정의합니다.

---

## 1. 구현 웨이브 계획 (Wave 3D-0 .. Wave 3D-6)

각 웨이브는 독립적으로 빌드·테스트·병합 가능하며, 모든 웨이브 종료 시 기존 2.5D 검증 게이트가 통과해야 합니다.

| Wave | 목표 범위 | 핵심 산출물 | 완료 조건 (Exit Criteria) |
| --- | --- | --- | --- |
| **Wave 3D-0** | 스펙 확정, 테스트 VRM 픽스처 확보, `ravatar-vrm` 스캐폴드 | - CC0/MIT 공개 VRM 1.0 및 VRM 0.x 테스트 픽스처 각 1종 확보<br>- `crates/ravatar-vrm` 생성 (`#![forbid(unsafe_code)]`, `gltf` + `glam` + `serde`)<br>- VRM 1.0 파서 + VRM 0.x -> 1.0 정규화 레이어 + `.vrma` 파서 | 두 픽스처 모델 모두 경고/패닉 없이 `VrmModelData`로 정규화 파싱되는 단위 테스트 통과 |
| **Wave 3D-1** | 3D 시뮬레이션·물리·표정·LookAt 코어 (`ravatar-vrm`) | - 휴머노이드 본 계층 FK & 스킨 행렬 계산<br>- 자연스러운 팔 내림 기본 자세(Relaxed Idle) + 호흡<br>- 8종 Ravatar 표정 + 5-모음 비셈 + `{open, form}` 합성<br>- LookAt (`bone` / `expression` 모드)<br>- 4-substep Verlet SpringBone (구/캡슐 콜라이더) | 순수 CPU 수치 불변식 테스트 통과 (`NaN` 0건, 본 길이 오차 `< 1e-4`, 콜라이더 관통 해소, `dt` 안정성) |
| **Wave 3D-2** | 듀얼 백엔드 로더 & WebGPU MToon 렌더러 (`ravatar-model`, `ravatar-render`) | - `LoadedAvatar::Layered2D \| Vrm3D` (`.vrm`, `model3d.yaml`, `.zip` 지원)<br>- `Vrm3DRenderer`: `4x MSAA` + `Depth32Float`, Storage Buffer 모프+LBS 스키닝<br>- `mtoon.wgsl`, `mtoon_outline.wgsl`, `pbr_fallback.wgsl`, `wire3d.wgsl`<br>- `render_offscreen_vrm_rgba8` 구현 | 오프스크린 PNG 스냅샷에서 투명 배경 알파(검은 테 없음), MToon 2톤 음영, 외곽선, 3D 와이어프레임 확인 + 기존 2.5D `offscreen_render.rs` 무회귀 통과 |
| **Wave 3D-3** | 런타임 통합: Overlay, Tray, GPUI Panel, REST/gRPC, CLI (`ravatar-core`, `ravatar-app`, `proto`, `packages/go`) | - `AvatarSimulation` 통합 + 듀얼 `discover_characters`<br>- 가산적 REST 엔드포인트(`camera`, `lighting`, `vrm/expression`, `vrm/pose`) & `proto3` 확장<br>- `ravatar-app`: 3D 오빗/돌리/패닝 마우스 제어, 런타임 2D<->3D 전환<br>- GPUI `--ui-panel` 및 트레이 메뉴 동적 적응<br>- `--render-snapshot` 3D 카메라 플래그 추가 | `--headless` REST/gRPC 왕복 테스트(2D/3D 전환 포함) + Go SDK 테스트 + macOS 투명 3D 오버레이 실동작(클릭 통과·그림자 없음·전역 커서 시선 추적) 확인 |
| **Wave 3D-4** | CC0 인간형 VRM Base Mesh Kit & `skills/ravatar-vrm` Phase 1–2 (Texture + Parametric Morph) | - CC0 `anime_female_v1`, `anime_male_v1` 인간형 Base Mesh `.blend` + UV 가이드 + 셰이프 키 구축 (`chibi_mascot_v1`은 Wave 3D-5 이연)<br>- `skills/ravatar-vrm/` (`SKILL.md`, `vrm_pipeline.mjs`, `blender_assemble_vrm.py`, `qa_vrm.mjs`) 구현<br>- 사진 입력(Path A) 및 인간형 Ravatar 2.5D 패키지 입력(Path B) 도그푸딩 (`rs-homin` 등) | 변환된 인간형 3D 캐릭터가 `validate` + `qa_vrm.mjs` (`verdict: PASS`) 통과 및 Ravatar 데스크톱에서 실시간 표정·립싱크·SpringBone 구동 |
| **Wave 3D-5** | `skills/ravatar-vrm` Phase 3–4 (모듈러 라이브러리 + 마스코트 베이스 + 선택적 생성형 3D 파츠) | - 헤어/의상/액세서리 CC0 모듈 라이브러리 확충 + VLM 자동 매칭<br>- `chibi_mascot_v1` 비인간형 2등신 마스코트 베이스 추가 (`go-gopher` 등 대응)<br>- `optional: true` 파츠(`santa_hat`, `scarf`, `id_badge` 등) 자동 바인딩<br>- 선택적 Image-to-3D (로컬 DGX Spark Hunyuan3D/TRELLIS 또는 외부 API) + Blender 자동 리메시/웨이트 전이 훅 | 다양한 헤어/의상/탈착 액세서리 조합 및 마스코트 캐릭터 자동 생성·다각도 QA 통과 |
| **Wave 3D-6** | 생태계 확장 순차 구현 (`3D-6a` -> `3D-6b` -> `3D-6c` -> `3D-6d`) | - **Wave 3D-6a (WASM 3D 웹 뷰어)**: `crates/ravatar-web` 브라우저 드래그 앤 드롭 `.vrm` 뷰어 지원<br>- **Wave 3D-6b (네이티브 MCP 서버)**: `set_expression`, `play_gesture`, `speak_visemes`, `set_camera` 등 노출<br>- **Wave 3D-6c (VMC Protocol)**: UDP/OSC 트래킹 수신기<br>- **Wave 3D-6d (macOS Syphon)**: Metal GPU 텍스처 공유 옵션 | 각 하위 웨이브별 독립 검증: 웹 `.vrm` 뷰어 -> MCP 왕복 테스트 -> VMC OSC 패킷 주입 -> OBS Syphon 투명 송출 |

---

## 2. 아키텍처 결정 기록 (ADRs)

| ID | 결정 내용 | 선택 이유 | 대안 및 기각 사유 |
| --- | --- | --- | --- |
| **ADR-3D-01** | 순수 Rust `wgpu` + `gltf` + `glam` 자체 3D 파이프라인 구축 | Ravatar의 핵심 불변식(Zero WebView / 단일 네이티브 macOS 바이너리 / 투명 `NSWindow` + `PostMultiplied` 직접 제어)을 유지하고 바이너리 크기·메모리 점유를 최소화함. | Bevy 전체 엔진 임베딩(윈도우 루프/GPUI/`winit` 충돌, 바이너리 비대화), Three.js WebView(금지된 WebView 아키텍처), Unity 별도 런타임(순수 Rust 원칙 위배). |
| **ADR-3D-02** | 시뮬레이션(`AvatarSimulation`)과 렌더러(`AvatarRenderer`)에 Enum 디스패치(`Layered2D \| Vrm3D`) 사용 | 백엔드 종류가 2개(`Layered2D`, `Vrm3D`)로 명확히 닫혀 있어 동적 트레이트 객체(`Box<dyn ...>`)의 보일러플레이트·다운캐스팅 비용 없이 컴파일 타임 완전성 검사와 인라인 최적화가 가능함. | 무거운 `dyn AvatarBackend` 트레이트 추상화(2.5D와 3D의 고유 API 노출 시 다운캐스팅 복잡도 증가). |
| **ADR-3D-03** | VRM 1.0 정규 내부 모델 + VRM 0.x 로드 정규화(VRoid 비종속) | VRM 1.0(`VRMC_*`)이 표준 glTF 2.0 확장으로 좌표계(`+Z`), 캡슐 콜라이더, `MToon10`, `.vrma`가 명확함. 기존에 널리 퍼진 VRM 0.x 모델도 파서 단에서 정규화하면 코드베이스 전체가 단일 규격만 다루면 됨. | `.vroid` 지원이나 VRM 0.x 중심 설계(VRoid 종속성 및 구형 좌표계/모호한 SpringBone 호환 비용). |
| **ADR-3D-04** | Ravatar 3D 사이드카 `model3d.yaml` (`ravatar-3d/v1`) + 단독 `.vrm` 무설정 실행 동시 지원 | 외부에서 내려받은 `.vrm` 파일도 변환 없이 즉시 실행(Zero-Config)할 수 있어야 하며, 동시에 Ravatar 8종 표정·4개국어 메타·액세서리 토글·카메라 구도 등 확장 기능은 `.vrm` 파일을 훼손하지 않고 `model3d.yaml`로 유연하게 제공함. | `.vrm` 커스텀 확장만 강제(외부 `.vrm` 실행 시 매번 재패키징 필요). |
| **ADR-3D-05** | `4x MSAA` 오프스크린 타깃 + `Depth32Float` + 프리멀티플라이드 알파 리졸브 | 투명 데스크톱 오버레이에서 3D 툰 외곽선과 머리카락 실루엣의 계단 현상을 없애고 배경과 합성 시 검은 테두리(halo)를 방지하기 위함. | MSAA 미사용(가장자리 들쭉날쭉함), Non-premultiplied 블렌드(macOS `PostMultiplied`와 알파 왜곡). |
| **ADR-3D-06** | 스키닝 본 행렬 및 모프 델타에 GPU Storage Buffer 사용 | VRM 캐릭터의 본 개수(60~150+) 및 모프 타깃 개수가 Uniform Buffer 크기/정렬 제한을 쉽게 초과하므로 Storage Buffer가 안전함. *(참고: Wave 3D-6 WASM WebGL2 폴백 시에만 텍스처 패킹 폴백 검토)* | 고정 `mat4x4[64]` Uniform 배열(대형 모델 로드 실패). |
| **ADR-3D-07** | `skills/ravatar-vrm/`에 CC0 Base Mesh + 헤드리스 Blender(`bpy`) + VRM Add-on 채택 | Phase 1(텍스처)부터 Phase 4(리메시·웨이트 전이)까지 단일 결정적 툴체인(`blender --background`)으로 일관되게 처리 가능하며 `VRM Add-on for Blender`가 VRM 1.0 스펙 검증을 보장함. | VRoid Studio 자동화(공식 생성 API 부재), 순수 Image-to-3D 단독 사용(리깅/표정 품질 불안정). |
| **ADR-3D-08** | REST/gRPC/IPC의 가산적(Additive) 하위 호환 확장 | 기존 Go gRPC 클라이언트(`packages/go`), curl 스크립트, TTS 립싱크 워커가 수정 없이 그대로 동작하면서 3D 기능만 점진적으로 사용할 수 있게 함. | API v2 브레이킹 체인지(기존 클라이언트 및 테스트 일괄 파손). |

---

## 3. 크레이트·파일별 변경 영향 매트릭스

| 대상 크레이트 / 경로 | 변경 유형 | 신규 주요 의존성 / 라이선스 | 영향 요약 |
| --- | --- | --- | --- |
| `crates/ravatar-rig` | **변경 없음** | 없음 | 2.5D 엔진 100% 보존 |
| `crates/ravatar-vrm` | **신규 크레이트** | `gltf` (MIT/Apache-2.0), `glam` (MIT/Apache-2.0), `serde` / `serde_json` / `serde_yaml_ng`, `thiserror` | `#![forbid(unsafe_code)]`, VRM 1.0/0.x + `.vrma` 파싱, FK, SpringBone, LookAt, 표정/비셈, `VrmSimulation` |
| `crates/ravatar-model` | 확장 | `ravatar-vrm` (workspace) | `LoadedAvatar`, `.vrm` & `model3d.yaml` 디렉터리/ZIP 로더, 썸네일 추출 |
| `crates/ravatar-render` | 확장 | `ravatar-vrm`, `glam` | `AvatarRenderer` 파사드, `Vrm3DRenderer`, `mtoon.wgsl`, `mtoon_outline.wgsl`, `pbr_fallback.wgsl`, `wire3d.wgsl`, `4x MSAA` + `Depth32Float`, `render_offscreen_vrm_rgba8` |
| `crates/ravatar-core` | 확장 | `ravatar-vrm` | `AvatarKind`, `AvatarSimulation`, 듀얼 `discover_characters`, `RigCommand` & `RigSnapshot` 가산 필드, REST/gRPC 신규 라우트 |
| `proto/ravatar/v1/ravatar.proto` & `packages/go` | 가산 확장 | 없음 | `proto3` optional 필드 + `PatchCamera`, `PatchLighting`, `SetVrmExpression`, `SetVrmPose` + Go 재생성 |
| `crates/ravatar-app` | 확장 | 없음 (기존 `winit`/`wgpu`/`gpui-kit`/`tray-icon`) | 3D 오빗/패닝/돌리 입력, 2D<->3D 핫스위치, GPUI `--ui-panel` 적응형 3D 탭, CLI 3D 스냅샷 플래그 |
| `crates/ravatar-web` | 확장 (Wave 3D-6) | 없음 | 브라우저 `.vrm` 드래그 앤 드롭 미리보기 |
| `skills/ravatar-vrm/` | **신규 스킬** | Node `sharp`/`yaml`, Blender 4.x+ + `VRM Add-on for Blender` (GPLv3/MIT 에코시스템 외부 CLI 호출) | 사진 & 2.5D `.zip` -> VRM 1.0 생성·QA 파이프라인 |

> **라이선스 격리 주의**: Blender 및 `VRM Add-on for Blender`(GPL)는 Ravatar Rust 바이너리에 링크하지 않고 **`skills/ravatar-vrm/` 외부 CLI 서브프로세스(`blender --background`)로만 실행**하므로 Ravatar 본체의 `MIT OR Apache-2.0` 라이선스에 영향을 주지 않습니다.

---

## 4. 기술 리스크 및 완화 전략 (Risk Register)

| 리스크 | 영향도 | 완화 전략 |
| --- | --- | --- |
| **MToon 투명 머티리얼 정렬 및 윤곽선 깨짐** (특히 속눈썹/반투명 앞머리 겹침, 하드 노멀 엣지) | 높음 | `OPAQUE` -> `MASK` -> 카메라 거리 역순 `BLEND` 3패스 분리 렌더; 로드 시 동일 위치 정점의 스무스 평균 법선을 사전 계산해 윤곽선(outline) 갈라짐 방지. |
| **macOS 투명 오버레이에서 MSAA + 알파 경계 검은 테두리** | 높음 | 모든 3D 프래그먼트 셰이더에서 `rgb * alpha` 프리멀티플라이드 출력 강제, 4x MSAA 클리어 색 `Color::TRANSPARENT` 고정, 오프스크린 PNG 테스트에서 배경 경계 픽셀 자동 검사. |
| **외부 VRM 파일의 비표준 본/모프 구성 (VRM 0.x 오타·누락)** | 중간 | Wave 3D-0부터 다양한 공개 CC0 VRM 0.x/1.0 샘플로 파서 퍼징/회귀 테스트; 선택 본(`upperChest`, `leftEye`) 누락 시 `chest`/표정 LookAt으로 안전 폴백. |
| **Blender / VRM Add-on 버전 변화로 `bpy` 스크립트 깨짐** | 중간 | `blender_assemble_vrm.py` 시작 시 Blender 및 VRM Add-on 최소 버전을 명시 검사하고, VRM Add-on API 래퍼 모듈을 1곳에 격리해 유지보수 비용 최소화. |
| **비인간형 캐릭터(`go-gopher` 등 2등신 마스코트)의 인간형 Base Mesh 부적합** | 중간 | 아키타입을 인간형 2종 외에 **`chibi_mascot_v1`**까지 분리 설계하고, 형태 차이가 큰 소품/신체는 Phase 4 생성형 파츠 + 자동 리깅으로 처리. |
| **2.5D 기능 회귀 (기존 캐릭터 렌더링·API 깨짐)** | 높음 | `crates/ravatar-rig` 무수정 원칙 고수; 매 웨이브 CI에서 기존 `rig_parity`, `core_api_tests`, `grpc_api_tests`, `offscreen_render` 전부 통과 필수. |
| **WASM WebGL2 호환성 (Wave 3D-6)** | 낮음 | 데스크톱 WebGPU에서는 Storage Buffer를 표준으로 쓰되, Wave 3D-6 브라우저 타깃은 WebGPU 우선 지원 후 필요 시 WebGL2용 유니폼/텍스처 스키닝 폴백 검토. |

---

## 5. 웨이브별 검증 게이트 (Verification Gates)

### 공통 필수 게이트 (모든 코드 변경 웨이브마다 실행)

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cd packages/go && go test ./...
```

### 웨이브별 추가 검증

1. **Wave 3D-0 ~ 3D-1**: VRM 0.x/1.0 정규화 유닛 테스트 + SpringBone/FK 수치 불변식 테스트 (`ravatar-vrm`).
2. **Wave 3D-2**: `ravatar-render` 오프스크린 VRM 렌더 테스트(정면/측면/후면/투명 배경/와이어프레임) + 기존 2.5D `offscreen_render.rs` 시각/픽셀 무회귀 통과.
3. **Wave 3D-3**:
   - `--headless` 모드에서 2.5D 캐릭터와 `.vrm` 캐릭터 간 런타임 전환(`SwitchCharacter`), REST/gRPC 제어(`expression`, `camera`, `lighting`, `talk` + `visemes`, `parts`) 자동 통합 테스트.
   - macOS 데스크톱 수동/시각 체크: 투명 오버레이 그림자 없음(`setHasShadow(false)`), 클릭 통과 동작, 전역 커서 시선 추적, GPUI `--ui-panel` 2D<->3D 전환 시 UI 깨짐 없음.
4. **Wave 3D-4 ~ 3D-5**:
   - `skills/ravatar-vrm/scripts/vrm_pipeline.mjs validate` 통과 + `qa_vrm.mjs` (`V1`~`V6` 시트 + 헤드리스 API 스모크) `"verdict": "PASS"` 확인.
   - 실제 사진 1종 + 기존 Ravatar 패키지(`rs-homin` 등) 1종으로 E2E 3D 아바타 생성 및 라이브 실행 검증.
5. **Wave 3D-6**: WASM `.vrm` 로드 체크, VMC OSC 패킷 주입 테스트, MCP 도구 호출 왕복 테스트, OBS Syphon 출력 확인.
