# Ravatar 3D 확장 아키텍처 명세 (Dual-Backend: 2.5D + Full-3D VRM)

이 문서는 Ravatar를 기존 **Live2D 스타일 2.5D 분리 레이어 아바타**(Nano Banana 3 레이어)와 **풀 3D VRM 아바타**를 동시에 지원하는 **듀얼 백엔드 데스크톱 아바타 엔진**으로 확장하는 기술 명세입니다.

---

## 1. 듀얼 백엔드 워크스페이스 아키텍처 (Workspace & Crate Graph)

기존 크레이트 계층(`ravatar-rig` <- `ravatar-model` <- `ravatar-render` / `ravatar-core` <- `ravatar-app` / `ravatar-web`)을 깨뜨리지 않고, 순수 3D VRM 시뮬레이션 크레이트 **`crates/ravatar-vrm`**을 수평 추가한 뒤 `ravatar-model` · `ravatar-render` · `ravatar-core`에서 Enum 디스패치로 양쪽 백엔드를 통합합니다.

```mermaid
flowchart LR
    subgraph PureSim["순수 시뮬레이션 (#![forbid(unsafe_code)], No I/O, No GPU)"]
        Rig2D["crates/ravatar-rig (기존 2.5D)"]
        Vrm3D["crates/ravatar-vrm (신규 3D VRM)"]
    end

    subgraph ModelLayer["패키지 로더 (#![forbid(unsafe_code)])"]
        Model["crates/ravatar-model: LoadedAvatar (Layered2D | Vrm3D)"]
    end

    subgraph RenderLayer["WebGPU 렌더러 (#![forbid(unsafe_code)])"]
        Render["crates/ravatar-render: AvatarRenderer (Layered2D | Vrm3D)"]
    end

    subgraph CoreLayer["런타임·상태·API (#![forbid(unsafe_code)])"]
        Core["crates/ravatar-core: AvatarSimulation + Config + REST/gRPC"]
    end

    subgraph AppLayer["플랫폼 런타임"]
        App["crates/ravatar-app (winit + Tray + GPUI --ui-panel + objc2)"]
        Web["crates/ravatar-web (WASM Viewer: .zip + .vrm)"]
    end

    Rig2D --> Model
    Vrm3D --> Model
    Rig2D --> Render
    Vrm3D --> Render
    Model --> Render
    Rig2D --> Core
    Vrm3D --> Core
    Model --> Core
    Core --> App
    Render --> App
    Model --> Web
    Render --> Web
    Rig2D --> Web
    Vrm3D --> Web
```

### 1.1 크레이트별 경계 및 불변식

| 크레이트 | `#![forbid(unsafe_code)]` | 핵심 책임 |
| --- | --- | --- |
| `crates/ravatar-rig` | 유지 | **수정 없음.** 2.5D 14-파라미터 보간, 4-substep 스프링, 삼각형 그리드 디포머(`RigSimulation`). |
| `crates/ravatar-vrm` *(신규)* | **적용** | I/O·GPU 비의존 순수 3D 코어. glTF 2.0 + VRM 1.0(`VRMC_vrm`, `VRMC_springBone`, `VRMC_materials_mtoon`, `VRMC_node_constraint`) 및 VRM 0.x 정규화 파서, `.vrma`(`VRMC_vrm_animation`) 클립 파서, 휴머노이드 본 계층 FK, 4-substep Verlet SpringBone 물리(구/캡슐 콜라이더), LookAt(본/표정), 표정/비셈 블렌딩, 3D 카메라 수학, `VrmSimulation`. |
| `crates/ravatar-model` | 유지 | 기존 `LoadedPackage` 보존 + `LoadedVrmPackage` 추가. 통합 열거형 `LoadedAvatar::Layered2D(LoadedPackage)` / `LoadedAvatar::Vrm3D(LoadedVrmPackage)` 제공. 디렉터리, `.zip`, 단독 `.vrm`, `model3d.yaml` 패키지 지원. |
| `crates/ravatar-render` | 유지 | 기존 `part.wgsl`/`wire.wgsl`/`bg.wgsl`를 `Layered2DRenderer`로 보존하고 `Vrm3DRenderer`(`mtoon.wgsl`, `mtoon_outline.wgsl`, `pbr_fallback.wgsl`, `wire3d.wgsl`, 공유 `bg.wgsl`) 추가. `AvatarRenderer` 파사드가 활성 타입에 따라 디스패치. |
| `crates/ravatar-core` | 유지 | `AvatarKind`, `AvatarSimulation`(`Layered2D(RigSimulation)` \| `Vrm3D(VrmSimulation)`), 듀얼 캐릭터 탐색(`discover_characters`), 가산적(additive) REST/gRPC 스키마 및 `RigCommand` 확장. |
| `crates/ravatar-app` | `objc2`만 격리 | 단일 투명 오버레이 창에서 2.5D/3D 동적 전환, 3D 마우스 오빗/돌리/패닝, GPUI `--ui-panel`의 `avatar_kind`별 적응형 패널, 메뉴 바 트레이, `--render-snapshot` 3D 카메라 플래그 지원. |
| `crates/ravatar-web` | 유지 | 향후 Wave 3D-6에서 브라우저 드래그 앤 드롭으로 2.5D `.zip`과 `.vrm` 모두 미리보기 지원. |

> **향후 다중 캐릭터(2D+3D 동시 화면 배치) 확장 여지**: 현재 설계는 단일 활성 `AvatarSimulation`을 기준으로 하지만, `AvatarRenderer`와 `AvatarSimulation`이 창 핸들과 분리되어 있으므로 향후 `SceneSlot` 벡터(다중 오버레이 창 또는 단일 대형 투명 캔버스 내 복수 뷰포트 합성)로 확장할 수 있습니다.

---

## 2. 3D 아바타 포맷 & Ravatar 확장 스펙 (Zero VRoid Lock-in)

VRoid Studio 전용 포맷(`.vroid`, `.vroidcustomitem`)이나 VRoid SDK에 종속되지 않고, 개방형 **VRM 1.0 (`.vrm` = glTF 2.0 `.glb` + `VRMC_*` 익스텐션)**을 기본 표준으로 사용합니다.

### 2.1 자동 인식 입력 포맷 (Character Discovery)

`discover_characters`와 `resolve_character_dir`, `--character <PATH>`는 아래 4가지 형태를 자동 판별합니다.

| 형태 | 식별 조건 | `AvatarKind` | 비고 |
| --- | --- | --- | --- |
| 2.5D 디렉터리 / `.zip` | 루트(또는 단일 상위 폴더)에 `model.yaml` (`schema: "ravatar-character/v1"`) 존재 | `Layered2D` | 기존 모든 캐릭터(`go-gopher`, `rs-homin` 등) 100% 호환 |
| 단독 `.vrm` 파일 | 확장자 `.vrm` (glTF binary 매직 헤더 `glTF` + `VRM` 또는 `VRMC_vrm` 익스텐션) | `Vrm3D` | 사이드카 없이도 기본 카메라 프레이밍(`bust`), 자동 휴식 포즈, 8종 기본 표정 매핑으로 즉시 실행 |
| Ravatar 3D 패키지 디렉터리 | `model3d.yaml` (`schema: "ravatar-3d/v1"`) + 참조 `.vrm` 파일 존재 | `Vrm3D` | 다국어 메타, 커스텀 표정 레시피, 토글 가능 메쉬 파츠, `.vrma` 모션, 기본 조명/카메라 포함 |
| Ravatar 3D `.zip` 패키지 | 내부에 `model3d.yaml` + `.vrm` (또는 단일 `.vrm`) 포함 | `Vrm3D` | ZIP 엔트리 개수·크기·경로 순회 검증(`MAX_ZIP_ENTRIES`, `is_safe_relative_path`) 동일 적용 |

### 2.2 VRM 0.x -> VRM 1.0 내부 정규화 레이어

생태계에 존재하는 VRM 0.x 파일도 Ravatar에서 바로 열 수 있도록, `crates/ravatar-vrm` 파서 입구에서 **단일 VRM 1.0 정규 내부 구조체(`VrmModelData`)**로 변환합니다.

| 항목 | VRM 0.x (`extensions.VRM`) | VRM 1.0 (`extensions.VRMC_vrm`) | Ravatar 정규화 규칙 |
| --- | --- | --- | --- |
| **전방 축 (Forward)** | `-Z` 전방 | `+Z` 전방 (glTF 오른손 좌표계) | VRM 0.x 로드 시 루트 본/노드에 Y축 180° 변환 적용해 내부 모델을 `+Z` 전방으로 통일 |
| **표정 프리셋** | `blendShapeMaster.blendShapeGroups`: `Joy`, `Angry`, `Sorrow`, `Fun`, `Blink`, `Blink_L`, `Blink_R`, `A/I/U/E/O`, `LookUp/Down/Left/Right` | `expressions.preset`: `happy`, `angry`, `sad`, `relaxed`, `surprised`, `blink`, `blinkLeft`, `blinkRight`, `aa/ih/ou/ee/oh`, `lookUp/Down/Left/Right` | VRM 0.x 이름을 VRM 1.0 키로 매핑 (`Sorrow` -> `sad`, `Fun` -> `relaxed`, `A..O` -> `aa..oh`) |
| **휴머노이드 본** | `humanoid.humanBones[].bone` (camelCase/Snake 혼합) | `humanoid.humanBones.<role>.node` (필수/선택 표준 55본) | VRM 1.0 `HumanBone` 열거형으로 정규화; 0.x `upperChest` 미지정 시 `chest` 상위로 폴백 |
| **SpringBone** | `secondaryAnimation.boneGroups[]` (그룹 단위 `stiffiness`, `dragForce`, `hitRadius`, 구체 콜라이더) | `VRMC_springBone` (조인트별 파라미터 + 구체/캡슐 콜라이더 + 콜라이더 그룹) | 0.x 그룹 속성을 각 조인트에 펼치고 `stiffiness` 오타 키 호환 처리 |
| **MToon 머티리얼** | `materialProperties[]` (`_Color`, `_ShadeColor`, `_MainTex`, `_ShadeTexture`, `_RimColor`, `_OutlineWidth` 등) | `VRMC_materials_mtoon` (`shadeColorFactor`, `shadingShiftFactor`, `shadingToonyFactor`, `parametricRim*`, `outlineWidthMode` 등) | 0.x `shader` 이름(`VRM/MToon`) 감지 시 `MToon10` 파라미터 및 텍스처 슬롯으로 변환, `emissive` 스케일 정규화 |

### 2.3 Ravatar 3D 패키지 사이드카: `model3d.yaml` (`schema: "ravatar-3d/v1"`)

VRoid 규격에 없는 Ravatar 전용 UX(4개국어 UI 소개, 8종 감정 레시피, 볼 홍조, 액세서리 온/오프, 데스크톱 오버레이 기본 구도)를 표현하기 위한 확장 스키마입니다. 필요 시 동일한 메타 블록을 `.vrm` 파일의 루트 glTF `extras.ravatar`에도 내장할 수 있으며, `model3d.yaml`이 있으면 사이드카가 우선합니다.

```yaml
schema: ravatar-3d/v1
vrm: avatar.vrm
thumbnail: thumbnail.png

meta:
  name:
    ko: RS-호민 밥
    en: RS-Homin Bob
    ja: RS-ホミン・ボブ
    zh: RS-Homin Bob
  intro:
    ko: 풀 3D VRM으로 변환된 RS-호민 아바타
    en: Full-3D VRM avatar built from Ravatar character package
  generatedBy: ravatar-vrm/v1
  sourceKind: ravatar_2d_zip # photo | illustration | ravatar_2d_zip | external_vrm
  baseMesh: ravatar-cc0-anime-v1

camera:
  framing: bust              # face | bust | waist | full
  fovDeg: 28.0
  yawDeg: 0.0
  pitchDeg: 4.0
  distance: 1.35
  targetOffset: [0.0, 0.05, 0.0]

lighting:
  keyAzimuthDeg: 35.0
  keyElevationDeg: 28.0
  keyColor: [1.0, 0.98, 0.95]
  keyIntensity: 1.0
  ambientIntensity: 0.45
  outlineWidthScale: 1.0

blush:
  enabled: true
  color: "#ff6b80"
  intensity: 0.55
  uvRect: [0.28, 0.54, 0.44, 0.14] # head_skin UV 상의 양 볼 영역(선택)

# Ravatar 8종 표정 -> VRM 1.0 expression weights + 본/홍조 확장 매핑
expressions:
  tsun:
    weights: { angry: 0.35, sad: 0.15 }
    headDeltaDeg: [10.0, -4.0, -5.0] # yaw, pitch, roll
    cheekBlush: 0.5
  shy:
    weights: { relaxed: 0.45 }
    headDeltaDeg: [4.0, -8.0, 5.0]
    cheekBlush: 1.0
  wink:
    weights: { blinkLeft: 1.0, happy: 0.45 }
    headDeltaDeg: [0.0, 0.0, 6.0]
  sleepy:
    weights: { blink: 0.65, relaxed: 0.4 }
    headDeltaDeg: [0.0, -5.0, -8.0]

# GPUI Control Panel -> Parts 탭에서 토글 가능한 메쉬/노드 그룹
parts:
  - id: hair_front
    role: front_hair
    label: { ko: 앞머리, en: Front Hair }
    nodes: [Hair_Front]
    optional: false
  - id: hair_back
    role: back_hair
    label: { ko: 뒷머리, en: Back Hair }
    nodes: [Hair_Back, Hair_Tail]
    optional: false
  - id: outfit_main
    role: body
    label: { ko: 기본 의상, en: Outfit }
    nodes: [Body_Outfit]
    optional: false
  - id: santa_hat
    role: accessory_head
    label: { ko: 산타 모자, en: Santa Hat }
    nodes: [Acc_SantaHat]
    optional: true          # true이면 초기 비활성(unequipped) 상태로 시작

motions:
  - id: wave
    label: { ko: 손 흔들기, en: Wave }
    src: motions/wave.vrma
    loop: false
```

---

## 3. 순수 Rust `wgpu` 3D 렌더링 파이프라인 (`crates/ravatar-render`)

### 3.1 투명 데스크톱 오버레이와 MSAA 정합성

3D 메쉬는 2.5D 크롭 이미지보다 외곽선 계단 현상(aliasing)이 두드러지기 쉬우며, 투명 배경(`wgpu::Color::TRANSPARENT`) 위에서 프리멀티플라이드 알파가 틀어지면 캐릭터 테두리에 검은 테(dark halo)가 생깁니다.

- **오프스크린 `4x MSAA` + `Depth32Float` 타깃**:
  - 컬러 어태치먼트: 4x MSAA `Rgba8Unorm`(또는 서피스 포맷과 동일한 non-sRGB 포맷)을 `wgpu::Color::TRANSPARENT`로 클리어하고, 최종 스왑체인 서피스(또는 `--render-snapshot` 리드백 텍스처)로 **resolve**합니다.
  - 깊이 어태치먼트: `wgpu::TextureFormat::Depth32Float`, `CompareFunction::LessEqual` (오브젝트 가시성 및 앞/뒷머리 정확한 차폐 보장).
- **서피스 합성**: macOS에서 기존과 동일하게 `CompositeAlphaMode::PostMultiplied` (`PreMultiplied` 폴백), `NSWindow::setHasShadow(false)`, `setOpaque(false)`를 사용합니다.
- **배경 모드(`bg.wgsl`)**: `bg != Transparent` (`dark`, `studio`, `green`)일 때 깊이 쓰기를 끈 상태로 전체 화면 배경 쿼드를 먼저 그린 뒤 3D 아바타 패스를 합성합니다.

### 3.2 GPU 버텍스 스키닝 & 모프 타깃 파이프라인

glTF / VRM 캐릭터는 60~150개 이상의 본과 20~60개의 모프 타깃(블렌드셰이프)을 가질 수 있어 고정 크기 유니폼 배열(`mat4x4` 64개 제한 등)을 쓰면 대형 모델이 잘립니다. 따라서 **Storage Buffer(`var<storage, read>`)** 기반으로 설계합니다.

```rust
#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct VrmVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv0: [f32; 2],
    pub joints_0: [u32; 4],   // u8/u16 glTF JOINTS_0을 업로드 시 u32로 정규화
    pub weights_0: [f32; 4], // 정규화된 스키닝 가중치
}
```

- **모프 타깃 평가**:
  - 프리미티브별 모프 타깃 델타(`delta_pos: vec3<f32>`, `delta_norm: vec3<f32>`)를 평탄화된 Storage Buffer에 정적 업로드합니다.
  - 매 프레임 활성 모프 가중치 배열(`morph_weights: array<f32>`)만 갱신하고, 버텍스 셰이더에서 `base + sum(weight[k] * delta[k])`를 먼저 계산합니다.
- **Linear Blend Skinning (LBS)**:
  - `ravatar-vrm`이 CPU에서 계산한 스킨별 본 행렬(`global_transform[joint] * inverse_bind_matrix[joint]`)을 Storage Buffer에 업로드합니다.
  - 모프가 적용된 위치/법선에 `skin_matrix`를 곱해 월드 공간으로 변환합니다(법선은 역전치 3×3 행렬 사용).

### 3.3 MToon 1.0 WGSL 셰이더 (`mtoon.wgsl`) & 윤곽선 패스 (`mtoon_outline.wgsl`)

VRM 1.0의 애니메이션 툰 셰이딩 품질을 네이티브로 재현하기 위해 3종의 WGSL 파이프라인을 둡니다.

1. **`mtoon.wgsl` (주 셰이딩 패스)**:
   - **Lit / Shade 2톤 램프**:
     - `ndotl = dot(normal_world, light_dir)`
     - `shading = smoothstep(shift - feather, shift + feather, ndotl)` (`shadingShiftFactor`, `shadingToonyFactor` 기반; `shadingShiftTexture` 지원)
     - `color = mix(shade_color * shade_tex, lit_color * base_tex, shading)`
   - **GI Equalization & Ambient**: `giEqualizationFactor`로 디렉셔널 라이트 대비 환경광 균일도 조절.
   - **Parametric Rim & MatCap**: 뷰 벡터와 법선 내적으로 프레넬 림 라이트(`parametricRimColor`, `FresnelPower`, `Lift`, `rimMultiplyTexture`) 및 뷰 공간 법선 UV 기반 `matcapTexture` 가산.
   - **Emissive & UV Animation**: `emissiveFactor * emissiveStrength * emissiveTexture` 가산, `uvAnimationScrollX/Y` 및 `Rotation` 시간 누적.
   - **Ravatar Cheek Blush Overlay**: `face` 재질에 대해 `blush > 0.0`일 때 `uvRect` 영역 가우시안 감쇠로 볼 홍조를 부드럽게 합성(기존 2.5D `part.wgsl`의 홍조 감성 유지).
   - **프리멀티플라이드 알파 출력**: `vec4<f32>(final_rgb * alpha, alpha)` 반환 (`OPAQUE`는 `alpha = 1.0`, `MASK`는 `alpha < alphaCutoff` discard, `BLEND`는 카메라 거리 기준 뒤->앞 정렬 후 `One / OneMinusSrcAlpha` 블렌딩).
2. **`mtoon_outline.wgsl` (윤곽선 패스)**:
   - `outlineWidthMode`가 `worldCoordinates` 또는 `screenCoordinates`인 머티리얼에 대해 **앞면 컬링(`Face::Front`, inverted hull)**으로 2차 드로우.
   - 버텍스 셰이더에서 스키닝 후 법선 방향으로 `outlineWidth`만큼 팽창(이음새 갈라짐 방지를 위해 로드 시 동일 위치 버텍스의 스무스 평균 법선 precompute).
3. **`pbr_fallback.wgsl` & `wire3d.wgsl`**:
   - MToon 익스텐션이 없는 일반 glTF/unlit 머티리얼은 간략화된 PBR/Unlit 셰이더(`pbr_fallback.wgsl`)로 폴백.
   - `wire == true`일 때 `wire3d.wgsl`로 삼각형 엣지 와이어프레임(및 선택적 본/SpringBone 콜라이더 기즈모) 오버레이.
   - `layers == true`일 때 3D에서는 메쉬 그룹(`Parts`)별 중심점으로부터 바깥쪽으로 부드럽게 분리 전개(Exploded 3D View)하여 파츠 구조를 직관적으로 검사.

---

## 4. 통합 시뮬레이션, 물리 & 제어 매핑 (`crates/ravatar-vrm` & `crates/ravatar-core`)

### 4.1 기존 2.5D 파라미터·표정·모션의 3D 통합 매핑

기존 Ravatar 제어 API와 GPUI 패널이 2.5D와 3D에서 **같은 의미로 작동**하도록 `VrmSimulation`이 다음 매핑 레이어를 제공합니다.

| Ravatar 2.5D 개념 | 3D VRM 대응 제어 |
| --- | --- |
| **Head / Body Angle** (`ax`, `ay`, `az`, `bx`, `bz`) | `neck` (35%) + `head` (65%) Yaw/Pitch/Roll 회전, `spine`/`chest` 몸통 기울기 및 비틀기. |
| **Eye Gaze** (`ebx`, `eby`) | `VRMC_vrm.lookAt`: `type == "bone"`이면 `leftEye`/`rightEye` 본 회전(수평/수직 `rangeMap` 클램핑), `type == "expression"`이면 `lookLeft/Right/Up/Down` 가중치 구동. |
| **Blink & Brows** (`eyeL`, `eyeR`, `browY`, `browA`) | `eyeL`/`eyeR` (`1.0` = 열림, `0.0` = 감김) -> `blinkLeft = clamp(1.0 - eyeL, 0, 1)`, `blinkRight = clamp(1.0 - eyeR, 0, 1)`. 눈썹/와이드 아이(`> 1.0`)는 `surprised` 및 커스텀 눈썹 블렌드셰이프로 보조 매핑. |
| **Mouth & Lip-Sync** (`mOpen`, `mForm`, `live_talk`, `visemes`) | `POST /api/v1/talk`의 기존 `{ open, form }`만 들어오면 `form`에 따라 `aa`(중립), `oh`/`ou`(둥근 입), `ih`/`ee`(가로 미소 입) 가중치를 자동 합성. 신규 `visemes: { aa, ih, ou, ee, oh }` 필드가 주어지면 해당 5개 VRM 비셈을 직접 적용. |
| **Cheek Blush** (`cheek`) | `model3d.yaml`에 정의된 볼 홍조 머티리얼/블렌드셰이프 또는 `mtoon.wgsl` 절차적 볼 홍조 유니폼 구동. |
| **8종 Expressions** (`normal`..`sleepy`) | `happy`, `angry`, `sad`, `relaxed`, `surprised`, `blinkLeft`는 VRM 1.0 표준 프리셋으로 직접 매핑하고, `tsun`/`shy`/`wink`/`sleepy`는 기본 내장 레시피 + `model3d.yaml`의 `expressions` 오버라이드로 정교화. |
| **5종 Motions** (`nod`, `tilt`, `talk`, `breeze`, `hop`) | 절차적 휴머노이드 커브(`nod`->고개 끄덕임, `tilt`->고개 갸웃, `hop`->`hips` 점프 바운스+무릎/팔 반응, `breeze`->SpringBone 바람 외력 펄스, `talk`->절차적 음소 순환). |
| **기본 휴식 자세 (Relaxed Idle)** | VRM 로드 직후 표준 T-포즈(팔 수평)로 굳어 있지 않도록 `leftUpperArm`/`rightUpperArm` Z축 하강(~70°), 팔꿈치·손가락 자연 굴곡, 3.6초 주기 호흡(`chest`/`spine` + 어깨 미세 상하), 미세 무게중심 흔들림을 기본 레이어로 상시 적용. |

### 4.2 4-Substep Verlet SpringBone 물리 엔진

기존 `ravatar-rig`의 4-substep 안정화 패턴을 3D 체인 물리에 적용합니다.

1. **초기화**: 각 `VRMC_springBone` 체인의 조인트마다 초기 본 길이(`bone_length`), 로컬 방향, `stiffness`, `dragForce`, `gravityDir`, `gravityPower`, `hitRadius` 추출.
2. **프레임 스텝 (`dt` 클램프 + 4 서브스텝)**:
   - 부모 본의 현재 월드 위치/회전을 기준으로 `inertia`(복원력), `gravity`(중력), **Ravatar `settings.wind` + `breeze` 돌풍 벡터**를 합산.
   - Verlet 적분: `next_tail = curr_tail + (curr_tail - prev_tail) * (1 - drag) + force * dt_sub^2`.
   - 본 길이 제약(Distance constraint) 복원.
   - 체인이 참조하는 모든 **Sphere / Capsule 콜라이더**와 `hitRadius` 합산 거리로 밀어내기(Penetration resolution) -> 머리카락이나 치마가 얼굴·가슴·팔을 뚫지 않도록 보장.
   - 최종 `curr_tail` 방향에 맞춰 각 조인트 본의 로컬 쿼터니언 회전 갱신.
3. **사용자 설정 연동**: `settings.physics`와 `settings.hair` 배율이 SpringBone 강성/진폭에 비례 반영되고, `auto.physics == false`일 때는 즉시 휴식 포즈로 감쇠.

### 4.3 3D LookAt & 전역 커서 추적

기존 `platform::macos`의 `NSEvent::mouseLocation()` 전역 커서 폴링은 그대로 재사용합니다.
- 2.5D에서는 창 내부 `(hc.x, hc.y)` 대비 정규화 오프셋 `(nx, ny)`를 썼다면, 3D에서는 활성 카메라의 투영 역행렬로 아바타 정면 약 `1.5m` 앞 가상 평면의 3D 월드 목표점 `look_target_world`를 계산합니다.
- `look_target_world`를 기준으로 머리·목 본이 자연스럽게 따라가고(수평 ±25°, 수직 ±18° 내외), 눈 본/표정이 선행 시선 이동을 수행합니다.

---

## 5. UI, API, CLI 및 외부 프로토콜 확장

### 5.1 REST API (`docs/API.md` 가산적 확장)

기존 14개 엔드포인트와 JSON 키는 **100% 하위 호환**을 유지합니다. 2D 캐릭터가 활성 상태일 때는 신규 3D 전용 필드를 생략(`skip_serializing_if`)하여 기존 응답 형태가 변하지 않습니다.

| 메서드 & 경로 | 변경 구분 | 요청 / 응답 요약 |
| --- | --- | --- |
| `GET /api/v1/health` | 가산 필드 | 기존 응답 + `"avatar_kind": "layered_2d" \| "vrm_3d"` |
| `GET /api/v1/state` | 가산 필드 | 기존 `RigSnapshot` + `"avatar_kind"`, 3D일 때 선택적 `"camera3d"`, `"lighting"`, `"visemes"`, `"vrm_expressions"`, `"active_vrma"` |
| `GET /api/v1/model` | 가산 필드 | `"avatar_kind"` + 3D일 때 `"vrm_meta"`(VRM 버전, 저자, 라이선스), `"vrm_expression_names"`, `"vrma_motions"`, `"parts"` |
| `GET /api/v1/characters` | 가산 필드 | 각 항목에 `"avatar_kind"` 및 `"format"`(`dir` \| `zip` \| `vrm` \| `vrm_pkg`) 표시 |
| `POST /api/v1/talk` | 가산 필드 | 기존 `{ talking }` / `{ open, form, ttl_ms }` 완전 유지 + 선택적 `"visemes": { "aa": 0.8, "ih": 0.0, "ou": 0.2, "ee": 0.0, "oh": 0.1 }` 지원 |
| `PATCH /api/v1/camera` | **신규 (3D)** | `{ "framing": "bust" \| "face" \| "waist" \| "full", "yaw_deg": 15.0, "pitch_deg": 5.0, "distance": 1.35, "fov_deg": 28.0, "target_offset": [0, 0.05, 0], "reset": false }` (2D 활성 시 `400 Bad Request` 또는 명시적 에러 코드 반환) |
| `PATCH /api/v1/lighting` | **신규 (3D)** | `{ "key_azimuth_deg", "key_elevation_deg", "key_intensity", "ambient_intensity", "outline_width_scale" }` |
| `POST /api/v1/vrm/expression` | **신규 (3D)** | 임의의 VRM 블렌드셰이프/표정 가중치 직접 제어 `{ "weights": { "happy": 0.8, "surprised": 0.2 }, "pin": true }` |
| `POST /api/v1/vrm/pose` | **신규 (3D)** | `.vrma` 모션 재생 `{ "motion": "wave", "loop": false }` 또는 본 회전 오버라이드 |

### 5.2 gRPC (`proto/ravatar/v1/ravatar.proto`) & Go 클라이언트

- `HealthResponse`, `State`, `Model`, `Character`, `TalkRequest`, `TalkFrame`에 `proto3` 번호를 추가(기존 필드 번호 불변)하여 구형 Go/gRPC 클라이언트가 깨지지 않도록 유지합니다.
- 신규 RPC 추가: `PatchCamera`, `PatchLighting`, `SetVrmExpression`, `SetVrmPose`, `StreamVisemes` (또는 기존 `StreamTalk`의 `TalkFrame`에 optional visemes 필드 추가).

### 5.3 네이티브 GPUI Control Panel (`--ui-panel`) & 마우스 인터랙션

IPC 메시지(`HostToPanel` / `PanelToHost`)에 `avatar_kind`와 3D 제어 메시지를 추가합니다.

- **Control Panel UI 적응**:
  - `Controls -> Pose & Mood`: 기존 8종 표정 + 5종 모션 버튼은 2.5D/3D 공통으로 상단 유지; 3D일 때 **3D Framing 바(`Face` / `Bust` / `Waist` / `Full` / `Reset Cam`)**, 커스텀 VRM 표정/`.vrma` 모션 칩 추가.
  - `Controls -> Parameters`: 공통 머리/시선/눈/입/물리 슬라이더 + 3D일 때 5-모음 비셈 및 카메라 Yaw/Pitch/Distance/Outline/Light 슬라이더 섹션 노출.
  - `Controls -> Parts`: 2.5D에서는 `PartSpec` 레이어를, 3D에서는 `model3d.yaml`의 `parts[]`(또는 자동 추출된 메쉬 노드 목록) 체크리스트를 동일 UX로 토글.
  - `Settings -> Character`: `.vrm` 파일과 `model3d.yaml` 패키지를 2.5D 캐릭터와 한 목록에 표시(`2.5D` / `3D VRM` 배지 구분)하고 원클릭 전환.
- **투명 오버레이 직접 마우스 조작 (3D 모드)**:
  - **좌클릭**: 기존과 동일하게 `hop` + 1.3초 리액션 표정.
  - **좌드래그** (`window_drag_mode == "window"` 기본): 데스크톱 위 오버레이 창 위치 이동 (`drag_window()`).
  - **우드래그** (또는 `window_drag_mode == "orbit"` 시 좌드래그): **3D 카메라 오빗** (캐릭터 주위를 360° 회전하며 측면/후면 확인).
  - **Option + 드래그**: 카메라 타깃 패닝 (`pan_x`, `pan_y`).
  - **마우스 휠**: 카메라 거리(Dolly/Zoom) 조절.
  - **더블 클릭**: 3D 카메라 프레이밍 초기화.

### 5.4 CLI (`clap`) 확장

```text
ravatar --character <PATH_OR_SLUG>   # 2D dir/.zip, 단독 .vrm, 3D dir/.zip 모두 허용
ravatar --render-snapshot out.png \
  --snapshot-framing bust \          # (3D) face | bust | waist | full
  --snapshot-yaw 35 \                # (3D) 카메라 수평 회전 각도 (deg)
  --snapshot-pitch -5 \              # (3D) 카메라 수직 각도 (deg)
  --snapshot-distance 1.35 \         # (3D) 카메라 거리 (m)
  --snapshot-visemes '{"aa":0.8}'    # (3D) 비셈 직접 지정 스냅샷
```

### 5.5 향후 외부 연동 아키텍처 (Wave 3D-6: VMC / MCP / Syphon)

`homin-obsidian` 조사(`버튜버 전체과정 설명.md`, `버튜버 + AI 에이전트.md`)에서 도출된 3대 외부 연동을 `ravatar-core` / `ravatar-app` 경계에 플러그인 형태로 추가할 수 있습니다.

1. **VMC Protocol (UDP/OSC) 수신기**:
   - `--vmc-listen 127.0.0.1:39539` 옵션으로 `/VMC/Ext/Bone/Pos`, `/VMC/Ext/Blend/Val`, `/VMC/Ext/Root/Pos` OSC 패킷을 수신해 `VrmSimulation`에 직접 인가 -> iPhone ARKit(iFacialMocap/VTube Studio VMC 브리지)이나 웹캠 MediaPipe 모션 캡처와 즉시 연결.
2. **내장 MCP Server (`--mcp-stdio` 또는 Streamable HTTP)**:
   - `ravatar-core`의 `CommandEnvelope`를 직접 감싸서 `set_character_emotion`, `play_character_gesture`, `speak_visemes`, `set_camera_framing`, `switch_character` MCP 도구를 노출 -> Claude Code / Hermes / GoClaw 에이전트가 Ravatar를 직접 호출.
3. **macOS Syphon GPU 텍스처 공유**:
   - OBS Studio에서 창 캡처 대신 알파 채널 손실 없이 60fps 투명 비디오 피드를 받을 수 있도록 macOS Metal `MTLTexture` 기반 Syphon 서버 옵션 제공(Windows의 Spout2에 대응).
