# Ravatar 3D 확장 설계 및 로드맵 (Full-3D VRM + 2.5D Dual-Backend)

**Ravatar**의 기존 **Live2D 스타일 2.5D 분리 레이어 아바타**(Nano Banana 3 레이어, `model.yaml` + 크롭 WebP)를 **100% 보존하면서**, **VRM 1.0 기반 풀 3D 아바타**를 네이티브 WebGPU 데스크톱 오버레이 위에서 함께 표현·제어하고, **사진 1장 또는 기존 Ravatar 캐릭터 `.zip`/디렉터리에서 VRM Base Mesh 기반 3D 아바타를 자동 생성하는 에이전트 스킬(`skills/ravatar-vrm/`)**을 추가하기 위한 독립 설계 문서 모음입니다.

> **문서 격리 원칙**: 이 디렉터리(`docs/3d-expansion/`)의 문서는 아직 구현 전 단계의 3D 확장 설계·계획서입니다. 기존 [`DESIGN.md`](../../DESIGN.md), [`AGENTS.md`](../../AGENTS.md), [`docs/API.md`](../API.md), [`docs/GRPC.md`](../GRPC.md), [`rust/MAP.md`](../../rust/MAP.md) 및 `crates/*` 코드는 수정하지 않고, 기존 2.5D 규격과 섞이지 않도록 분리 작성되었습니다.

---

## 1. 개요 및 목표 (Vision & Goals)

1. **듀얼 백엔드 무손실 공존 (Dual-Backend Coexistence)**
   - 기존 `ravatar-rig` / `ravatar-render`의 2.5D 분리 레이어 파이프라인(`model.yaml` + `parts/*.webp` + `.zip`)을 시각적·동작적 회귀(regression) 없이 그대로 유지합니다.
   - 동일한 Ravatar 런타임(macOS 투명 오버레이 창, `NSWindow::setHasShadow(false)`, 클릭 통과, 전역 마우스 추적, 메뉴 바 트레이, GPUI `--ui-panel` 제어창, 로컬 REST/gRPC API, CLI `--character` / `--render-snapshot`)으로 **2.5D 캐릭터와 3D VRM 캐릭터를 모두 로드·전환·제어**합니다.
2. **VRoid 비종속 개방형 3D 표준 (Open VRM 1.0 First, Zero VRoid Lock-in)**
   - `.vroid` / `.vroidcustomitem` 등 VRoid Studio 전용 포맷이나 VRoid GUI 자동화에 의존하지 않습니다.
   - 산업 표준 **glTF 2.0 + VRM 1.0 (`VRMC_vrm`, `VRMC_springBone`, `VRMC_materials_mtoon`, `VRMC_node_constraint`, `VRMC_vrm_animation`)**을 정규 내부 모델로 채택하고, **VRM 0.x** 파일도 로드 시 정규화 레이어를 통해 호환 지원합니다.
   - Ravatar 고유 기능(카메라 프레이밍, 커스텀 표정 레시피, 파츠 토글, 2D-유사 볼 홍조 오버레이, `.vrma` 모션 바인딩)은 Ravatar 전용 사이드카 스키마 **`model3d.yaml` (`ravatar-3d/v1`)** 및 선택적 glTF `extras.ravatar`로 자유롭게 확장합니다.
3. **자동 VRM 아바타 생성 에이전트 스킬 (`skills/ravatar-vrm/`)**
   - **단일 사진 / 일러스트** 또는 **기존 Ravatar 2.5D 캐릭터 패키지(`.zip` 또는 디렉터리)**를 입력받아 **CC0/MIT 오픈소스 VRM Base Mesh** 기반의 완성형 3D 아바타(`.vrm` + `model3d.yaml` + `thumbnail.png`)를 생성합니다.
   - 생성 결과물은 Ravatar의 네이티브 오프스크린 WebGPU(`--render-snapshot`) 및 헤드리스 REST/gRPC API QA를 통과해야 출고됩니다.

---

## 2. `homin-obsidian` 사전 조사 요약 (Research Synthesis)

사용자 지식 베이스(`homin-obsidian`)의 버튜버·VRM·AI 에이전트 관련 사전 조사 노트를 바탕으로 핵심 결론을 정리했습니다.

| 출처 노트 (원본) | 핵심 조사 내용 | Ravatar 3D 확장 설계에 반영한 결정 |
| --- | --- | --- |
| `VRM 생성 자동화.md` | **방식 A(VRoid 템플릿)**는 생성 API가 없고 `.vrm` 재편집이 불가함. **방식 B(순수 Image-to-3D)**는 메시·리깅·표정 후처리 난이도가 매우 높음. **방식 C(VRM Base Mesh + AI 커스터마이징)**가 자동화·애니메이션 안정성·대량 생성에 가장 적합하며, 4단계 PoC(Texture -> Parametric -> Modular -> Generative)로 점진 구축 권장. | **방식 C 채택 + VRoid 비종속 CC0 Base Mesh Kit 구축.** Phase 1(텍스처 전이) -> Phase 2(파라메트릭 모프 피팅) -> Phase 3(모듈형 헤어/의상/액세서리) -> Phase 4(선택적 생성형 3D 파츠)로 스킬 로드맵 구성. 2D 레이어 에셋이 이미 있을 때 3D 변환 효율이 극대화되는 점을 Path B(`--from-ravatar`)에 직결. |
| `버튜버 전체과정 설명.md` | VRM(glTF 2.0)의 표준 휴머노이드 본·표정 블렌드셰이프·SpringBone·MToon 툰 셰이더 구조. iPhone ARKit 52 블렌드셰이프 / MediaPipe 웹캠 트래킹을 **VMC Protocol(UDP/OSC)**로 송수신하고, 투명 GPU 텍스처 공유(Windows Spout2)로 OBS에 무손실 송출하는 전체 파이프라인. | Ravatar 내부 제어 외에 향후 **VMC Protocol(UDP/OSC) 수신기**와 macOS 대응 무손실 GPU 공유(**Syphon**) 연동 경로를 로드맵에 포함. |
| `버튜버 + AI 에이전트.md` | LLM 에이전트가 **MCP Tool**(`set_expression`, `play_gesture`, `trigger_scene_event`)로 3D 런타임을 제어하고, 스트리밍 TTS(Qwen3-TTS 등) -> 음소(`A/I/U/E/O`) 비셈 립싱크 -> VRM 표정 블렌드셰이프로 연결하는 제로 레이턴시 액추에이터 구조. | 기존 `POST /api/v1/talk`의 `{ open, form }` 호환성을 유지하면서 5-모음 비셈(`aa/ih/ou/ee/oh`) 직접 입력과 `StreamTalk` gRPC 스트리밍, 향후 **네이티브 MCP 서버 브리지**를 아키텍처에 반영. |
| `NanoBanana3 + Live2D.md` | Nano Banana 3 분리 레이어 기반 Live2D 스타일 2D 아바타와 오픈소스 대안(Inochi2D 등) 검토 기록. | Ravatar의 기존 2.5D 엔진(`ravatar-rig` + `model.yaml`)을 대체하지 않고 **2.5D/3D 듀얼 백엔드**로 공존시키며, 기존 2.5D 패키지를 3D VRM 생성의 최고 품질 입력 소스로 재활용. |

---

## 3. 핵심 설계 원칙 (Core Design Principles)

1. **기존 2.5D 경로 무회귀 (Zero Regression on 2.5D)**:
   - `crates/ravatar-rig`의 2.5D 변형 수학, 4-substep 스프링, `part.wgsl` 홍채 마스킹(`eye_white` alpha + luma)과 볼 홍조는 수정하지 않으며 기존 단위·오프스크린 테스트가 그대로 통과해야 합니다.
2. **순수 Rust 네이티브 런타임 (Zero WebView / Zero External Engine)**:
   - Unity/Unreal/Three.js WebView를 임베딩하지 않습니다. `crates/ravatar-vrm` (`#![forbid(unsafe_code)]`) + `wgpu` WGSL MToon 셰이더 + `gltf` + `glam`으로 경량 macOS 네이티브 바이너리를 유지합니다.
3. **단방향 비순환 크레이트 의존성 (`#![forbid(unsafe_code)]`)**:
   - `ravatar-rig` 및 신규 `ravatar-vrm`은 상호 독립이며 I/O·GPU 의존성이 없습니다.
   - `ravatar-model`, `ravatar-render`, `ravatar-core`, `ravatar-web`은 모두 `#![forbid(unsafe_code)]`를 유지하고 OS FFI(`objc2`)는 `ravatar-app`에만 격리합니다.
4. **통합 제어 표면 (Unified Control Surface)**:
   - 외부 클라이언트(REST/gRPC/Go SDK/트레이/GPUI 패널)는 2.5D/3D 구분 없이 `normal`~`sleepy` 8종 표정, `nod`/`tilt`/`talk`/`breeze`/`hop` 5종 모션, 시선 추적(`SetPointer` / 전역 커서), `talk` 립싱크를 동일하게 호출합니다.
   - 3D 카메라 오빗·프레이밍, 조명, 커스텀 VRM 표정/포즈는 가산적(additive) 필드·엔드포인트로 제공되어 기존 API 계약을 깨지 않습니다.
5. **생성 파이프라인의 역할 분리 (Division of Labor in Asset Generation)**:
   - AI(Gemini Nano Banana 3 / VLM)는 *스타일 정규화, 3면도(turnaround) 생성, UV 텍스처 페인팅, 파츠 분류*만 담당합니다.
   - 결정적 스크립트(Node/Python) + **헤드리스 Blender (`blender --background --python`) + VRM Add-on for Blender**가 *랜드마크 -> 모프 피팅, 리깅/웨이트 전이, SpringBone 바인딩, `.vrm` 익스포트, 스키마 검증, 네이티브 WebGPU QA*를 담당합니다.

---

## 4. 문서 구성 (Document Index)

| 문서 | 다루는 내용 |
| --- | --- |
| [`ARCHITECTURE.md`](./ARCHITECTURE.md) | 듀얼 백엔드 크레이트 구조, VRM 1.0/0.x + `model3d.yaml` 포맷 스펙, `wgpu` 3D MToon/MSAA/투명 오버레이 파이프라인, `ravatar-vrm` 시뮬레이션·SpringBone·LookAt·표정 매핑, UI/REST/gRPC/CLI 확장 설계 |
| [`VRM_GENERATION_SKILL.md`](./VRM_GENERATION_SKILL.md) | `skills/ravatar-vrm/` 에이전트 스킬 설계, 사진 입력 vs Ravatar 2.5D `.zip` 입력 이중 파이프라인, CC0 VRM Base Mesh Kit 규격, 4단계 생성 전략(Texture -> Parametric -> Modular -> Generative), 자동 검증 및 WebGPU QA |
| [`ROADMAP.md`](./ROADMAP.md) | Wave 3D-0 ~ 3D-6 단계별 구현 계획, 아키텍처 결정 기록(`ADR-3D-01`..`08`), 크레이트·의존성 영향 매트릭스, 기술 리스크 완화 전략, 웨이브별 검증 게이트 |

---

## 5. 확정된 구현 결정 (Locked Implementation Decisions)

Wave 3D-0 구현 착수 시점(2026-12-18)에 다음 4가지 결정 사항이 확정되었습니다.

1. **인간형 우선 구현**: `anime_female_v1` / `anime_male_v1` 인간형 아키타입을 Wave 3D-4 우선 구현하고, `go-gopher` 등 비인간형 마스코트(`chibi_mascot_v1`)는 Wave 3D-5로 이연합니다.
2. **헤드리스 Blender 단일 조립 파이프라인**: 로컬에 설치된 Blender(`/opt/homebrew/bin/blender`, Blender 5.x) + `VRM Add-on for Blender` 기반의 `blender --background --python` 파이프라인을 Phase 1부터 표준 조립기로 확정합니다.
3. **단일 오버레이 창 2.5D <-> 3D 전환**: 하나의 투명 오버레이 창에서 단일 활성 아바타를 2.5D와 3D 사이에서 전환·표현하는 모델로 확정합니다(동시 다중 화면 배치는 현재 범위 제외).
4. **Wave 3D-6 순차 우선순위**: 한 번에 병행 구현하지 않고 다음 순서로 독립 단계별 구현합니다.
   - `Wave 3D-6a`: **WASM 3D 웹 뷰어** (`crates/ravatar-web`)
   - `Wave 3D-6b`: **네이티브 MCP 서버**
   - `Wave 3D-6c`: **VMC Protocol** (UDP/OSC)
   - `Wave 3D-6d`: **macOS Syphon** (GPU 텍스처 공유)
