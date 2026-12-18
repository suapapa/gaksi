# Ravatar VRM 생성 에이전트 스킬 설계 (`skills/ravatar-vrm/`)

이 문서는 **단일 사진 / 일러스트** 또는 **기존 Ravatar 2.5D 캐릭터 `.zip` / 디렉터리**를 입력으로 받아, **VRoid Studio 비종속 오픈소스 VRM Base Mesh 기반의 VRM 1.0 3D 아바타 패키지**(`avatar.vrm` + `model3d.yaml` + `thumbnail.png`)를 자동 생성·검증하는 새로운 에이전트 스킬 **`skills/ravatar-vrm/`**의 설계 명세입니다.

---

## 1. 스킬 개요 및 설계 철학

- **스킬 위치**: `skills/ravatar-vrm/` (`.agents/skills.json`의 `skills` 경로를 통해 기존 `skills/ravatar-character/`와 나란히 자동 발견).
- **방법론 선택 (`VRM 생성 자동화.md` 기반)**:
  - *방식 A(VRoid Studio)*: 생성 API 미지원, `.vrm` 역편집 불가, VRoid 포맷 종속 -> **배제**.
  - *방식 B(순수 Image-to-3D)*: 매 생성마다 토폴로지·리깅·표정 블렌드셰이프·SpringBone이 깨져 런타임 안정성 낮음 -> **보조 파츠(Phase 4)에만 제한 활용**.
  - *방식 C(**CC0 VRM Base Mesh + AI 커스터마이징**)*: 이미 완성된 휴머노이드 본·블렌드셰이프·UV·SpringBone 구조를 재사용하고 외형(텍스처·체형/얼굴 비율·헤어/의상 모듈)만 생성/조립 -> **핵심 아키텍처로 채택**.
- **역할 분리 (Division of Labor)**:
  - **AI (Nano Banana 3 / Gemini Vision API)**: 스타일 정규화, 3면도(정면/측면/후면) 생성, UV 가이드에 맞춘 피부/눈/의상 텍스처 페인팅, 헤어/의상 스타일 분류.
  - **결정적 스크립트 + 헤드리스 Blender (`blender --background --python`) + VRM Add-on for Blender**: Ravatar 2D `model.yaml` 랜드마크 추출, 색보정/UV 워핑, 파라메트릭 모프 베이킹, 모듈러 파츠 결합, SpringBone/콜라이더 설정, VRM 1.0 익스포트, 스키마 감사, 네이티브 Ravatar WebGPU QA.

---

## 2. 이중 입력 파이프라인 (Dual Input Paths)

두 입력 경로는 공통 중간 산출물인 **`character_spec.json` + 정규화 3면도 + 추출 텍스처 시트**로 수렴한 뒤, 동일한 Blender VRM 조립 엔진을 통과합니다.

```mermaid
flowchart TD
    InPhoto["입력 A: 사진 / 일러스트 (--input photo.png)"] --> Norm["Nano Banana 3 스타일 정규화 + 3면도 (front/side/back)"]
    InRavatar["입력 B: Ravatar 2.5D 패키지 (--from-ravatar slug.zip | dir)"] --> Unpack["model.yaml + master.png + parts/*.webp 언팩"]

    Unpack --> DirectExt["결정적 직접 추출 (랜드마크 비율, iris.webp, head_base, body, optional 파츠)"]
    Unpack --> BackSynth["master.png + back_hair/body 기반 측면/후면 보완 시트 생성"]

    Norm --> Spec["통합 character_spec.json (아키타입, 팔레트, 모프 비율, 헤어/의상 태그, 다국어 메타)"]
    DirectExt --> Spec
    BackSynth --> Spec

    Spec --> Phase12["Blender 헤드리스 조립: UV 텍스처 전이 + 파라메트릭 모프 베이킹"]
    Phase12 --> Phase34["모듈러 헤어/의상/액세서리 결합 (+ 선택적 Phase 4 생성형 파츠)"]
    Phase34 --> Export["VRM 1.0 익스포트 (avatar.vrm) + model3d.yaml + thumbnail.png"]
    Export --> QA["결정적 VRM 검증 + ravatar --render-snapshot WebGPU 다각도 QA"]
```

### 2.1 Path A: 단일 사진 / 일러스트 입력 (`--input <image>`)

1. **정규화 및 3면도 생성**:
   - `master.png`가 이미 깔끔한 정면 전신/상반신 일러스트가 아니면 Nano Banana 3로 중립 조명·T-포즈/A-포즈에 가까운 정면·측면·후면(`turnaround.png`) 기준 시트를 생성합니다.
   - 실사 사진 입력 시, 선택한 Base Mesh 아키타입(예: 애니메풍 또는 스타일라이즈드 휴머노이드)에 맞춘 일관된 일러스트 스타일 변환 옵션을 제공합니다.
2. **비전 구조 분석 (`character_spec.json`)**:
   - 얼굴 비율, 피부/머리/홍채/입술/의상 대표 hex 색상, 앞머리·뒷머리 분류, 의상 유형(후드/재킷/원피스 등), 액세서리(안경/모자/스카프), 4개국어(`ko/en/ja/zh`) 이름·소개를 JSON으로 추출합니다.

### 2.2 Path B: 기존 Ravatar 2.5D `.zip` / 디렉터리 입력 (`--from-ravatar <slug.zip|dir>`)

기존 [`skills/ravatar-character`](../../skills/ravatar-character/SKILL.md)로 만든 2.5D 패키지는 이미 부위별 투명 레이어와 정밀 랜드마크를 보유하고 있으므로 **Path A 대비 압도적으로 높은 정합성과 일관성**으로 3D화할 수 있습니다.

| Ravatar 2.5D 에셋 소스 | 3D VRM 변환에서의 활용 방식 |
| --- | --- |
| `model.yaml` -> `meta.name`, `meta.intro` | 4개국어(`ko/en/ja/zh`) 이름·소개를 `model3d.yaml`로 **손실 없이 그대로 이관**. |
| `model.yaml` -> `landmarks` (`head`, `face.rx/ry`, `eyeL/R`, `browL/R`, `mouth`, `body`) | 눈 크기/간격, 턱 폭, 얼굴 종횡비, 머리/몸통 비율을 자동 계산해 Base Mesh의 **파라메트릭 모프 가중치로 직접 매핑**. |
| `parts/iris.webp` | 이미 분리된 홍채·동공·하이라이트 RGBA 텍스처를 Base Mesh의 **`uv_eye_iris` 텍스처 중앙 영역에 직접 베이킹**(원본 눈매/색감 100% 계승). |
| `parts/head_base.webp` & `tuning.blush` | 정확한 피부 톤 샘플링 및 `model3d.yaml` `blush.color`/`intensity` 자동 설정. |
| `parts/brows.webp`, `parts/mouth_closed.webp` | 눈썹 두께/각도/색상 및 입술 톤 추출 -> `uv_brows_lashes` 및 `uv_face_skin` 전이. |
| `parts/front_hair.webp`, `back_hair.webp`, `hair_tail.webp`, `side_lock.webp` | 배경 간섭 없는 순수 알파 실루엣으로 헤어 모듈 매칭 정확도 향상 + 머리 그라디언트 색 추출. |
| `parts/body.webp` | 정면 의상 텍스처를 UV 아틀라스 정면에 투영하고, Nano Banana 3에 `body.webp` + `back_hair.webp`를 참조로 주어 **후면 의상/뒷머리 텍스처를 일관되게 보완 생성**. |
| `optional: true` 파츠 (`santa_hat`, `scarf`, `id_badge` 등) | 3D VRM에서도 별도 토글 가능한 메쉬 노드(`Acc_*`)로 배치하고 `model3d.yaml` `parts[]`에 `optional: true`로 등록. |
| 비인간형 마스코트 (`go-gopher` 등) | `landmarks` 비율과 `master.png` 분석 결과 인간형 비율에서 크게 벗어나면 `chibi_mascot` 아키타입(또는 Phase 4 마스코트 하이브리드 경로) 자동 선택. |

---

## 3. 오픈소스 VRM Base Mesh Kit 설계 (Zero VRoid Lock-in)

VRoid Studio의 `.vroid` 파일이나 재배포 제한이 걸린 상용 베이스에 의존하지 않기 위해, 프로젝트 내부(또는 별도 릴리스 에셋)에 **CC0/MIT 라이선스의 표준화된 Ravatar VRM Base Mesh Kit**를 둡니다.

### 3.1 Base Mesh 아키타입 및 라이선스 원칙

- **라이선스**: 모든 기본 메시·스켈레톤·모듈 파츠는 **CC0 1.0 또는 MIT/Apache-2.0**만 허용하여 사용자가 생성한 `.vrm` 아바타의 상업적/비상업적 수정·재배포·패키징에 법적 제약이 없도록 합니다.
- **지원 아키타입 (`base-kit/archetypes/`)**:
  1. `anime_female_v1.blend`: 표준 애니메이션 비율(5.5~6등신) 여성형 베이스. *(Wave 3D-4 우선 구현)*
  2. `anime_male_v1.blend`: 표준 애니메이션 비율(6~6.5등신) 남성형 베이스. *(Wave 3D-4 우선 구현)*
  3. `chibi_mascot_v1.blend`: 2~3등신 SD/마스코트형 베이스(`go-gopher` 스타일 및 SD 캐릭터 대응). *(Wave 3D-5 이연)*

### 3.2 Base Mesh 표준 계약 (`base_manifest.json`)

각 아키타입 `.blend`는 다음 계약을 반드시 만족해야 하며, 스크립트 검증으로 보증됩니다.

1. **좌표계 & 스켈레톤**:
   - VRM 1.0 규격(`+Z` 전방, `+Y` 상방, `1 unit = 1 meter`, A-pose 또는 T-pose 바인드 포즈).
   - `VRM Add-on for Blender` VRM 1.0 휴머노이드 본 전체 매핑 (`hips`, `spine`, `chest`, `upperChest`, `neck`, `head`, `leftEye`, `rightEye`, 필수 사지/손가락 본).
2. **표준 UV 아틀라스 레이아웃 (AI 텍스처 생성 친화적 설계)**:
   - AI가 예측 불가능한 복잡한 UV 조각(island)을 피하고, **정면 가독성이 높은 5개 단순 UV 시트**로 언랩합니다.
   - `uv_face_skin.png` (2048×2048): 좌우 대칭 정면 얼굴 + 귀 + 목.
   - `uv_eye_iris.png` (1024×1024): 공막(sclera) + 정사각형 홍채 영역(2D `iris.webp`를 최소 변형으로 매핑).
   - `uv_brows_lashes.png` (1024×1024): 알파 컷아웃 눈썹·속눈썹 시트.
   - `uv_body_outfit.png` (2048×2048): 앞판/뒷판이 명확히 분리된 상·하의 UV (정면 2D 의상 이미지를 바로 프로젝션 가능).
   - `uv_hair_strip.png` (1024×1024): 상단=모근, 하단=모발 끝인 수직 스트립 UV (모듈형 헤어 파츠가 모두 같은 UV 규격을 공유).
3. **사전 제작 셰이프 키 (Morph Targets)**:
   - **런타임 유지용 VRM 1.0 표정 (14종+)**: `happy`, `angry`, `sad`, `relaxed`, `surprised`, `blink`, `blinkLeft`, `blinkRight`, `aa`, `ih`, `ou`, `ee`, `oh`, `neutral` (+ 향후 ARKit 확장용 여분 키).
   - **생성 시점 베이킹용 파라메트릭 모프 (12종+)**: `param_face_width`, `param_jaw_taper`, `param_chin_height`, `param_eye_size`, `param_eye_spacing`, `param_eye_slant`, `param_nose_height`, `param_mouth_width`, `param_head_scale`, `param_shoulder_width`, `param_chest_scale`, `param_height_scale`.
     - *중요*: `param_*` 셰이프 키는 Blender 조립 단계에서 **영구 적용(bake)**한 뒤 `.vrm` 익스포트 전에 제거해, 런타임 메모리·버텍스 버퍼를 낭비하지 않습니다.
4. **모듈형 3D 파츠 라이브러리 (`base-kit/modules/`)**:
   - **Hair**: 앞머리(`bangs_parted`, `bangs_blunt`, `bangs_side`, `bangs_none`), 뒷머리(`back_short`, `back_bob`, `back_long_straight`, `back_wavy`), 서브 꼬리(`twin_tails`, `ponytail`, `side_locks`, `ahoge`) — 각 모듈마다 `spring_chains.json`(루트 본, 강성, 드래그, 충돌 반경) 포함.
   - **Outfit**: `casual_tshirt`, `hoodie`, `blazer_shirt`, `pleated_skirt`, `slacks`, `dress` — 동일 휴머노이드 아마추어에 스키닝 웨이트가 이미 페인팅된 상태로 보관.
   - **Accessories**: `glasses_round`, `glasses_rect`, `santa_hat`, `scarf`, `headphones`, `id_badge`.

---

## 4. 4단계 생성 파이프라인 (`VRM 생성 자동화.md` §6 정렬)

| 단계 | 구현 목표 | 핵심 처리 내용 |
| --- | --- | --- |
| **Phase 1: Texture & MToon Transfer (MVP)** | 기본 Base Mesh 1종에 입력 캐릭터의 얼굴·눈·피부·의상·헤어 색/텍스처 적용 | 1) UV 가이드 PNG를 레퍼런스로 Nano Banana 3(또는 Ravatar 2D 파츠 직접 추출/인페인팅)로 5개 UV 시트 생성.<br>2) 피부 경계색 블렌딩(목-몸통 이음새 제거).<br>3) 리트(Lit) 색상의 명도/채도를 낮추고 색상을 미세 회전(hue shift)해 **MToon `shadeColor` / `rimColor` 자동 산출**.<br>4) Blender 헤드리스 익스포트. |
| **Phase 2: Parametric Morph Fitting** | 입력 얼굴형·눈 크기·체형 비율 반영 | 1) Ravatar 2D `landmarks` 또는 정면 이미지 랜드마크(눈 너비/간격, 턱 길이, 어깨 비율)를 정규화.<br>2) `param_*` 셰이프 키 가중치 계산 -> 메쉬에 영구 베이킹.<br>3) 변형된 눈 위치에 맞춰 `leftEye`/`rightEye` 본 피벗 및 머리/가슴 **SpringBone 콜라이더 중심·반경 자동 재계산**. |
| **Phase 3: Modular Hair, Outfit & Accessories** | 다양한 헤어스타일·복장·탈착 액세서리 조합 | 1) `character_spec.json` 태그와 VLM 유사도 점수(`front_hair`, `back_hair`, `body` 실루엣 비교)로 최적 모듈 조합 선택.<br>2) 선택 모듈을 베이스 아마추어에 병합하고 `uv_hair_strip` / `uv_body_outfit` 텍스처 적용.<br>3) `spring_chains.json`을 VRM 1.0 `VRMC_springBone`으로 컴파일하고 `model3d.yaml` `parts[]` 토글 생성. |
| **Phase 4: Hybrid Generative 3D Parts** | 모듈로 표현 불가한 고유 헤어·모자·마스코트 등 생성형 3D 보완 | 1) 모듈 매칭 신뢰도가 임계치 미만인 특정 파츠(또는 `go-gopher` 같은 특수 마스코트)만 분리 이미지로 추출.<br>2) 로컬(DGX Spark의 Hunyuan3D / TRELLIS 등) 또는 API Image-to-3D로 원시 `.glb` 생성.<br>3) Blender Python으로 **자동 리메시/폴리곤 감축(Decimate <= 8k tris)** + UV 리베이크 + 가장 가까운 본(Head/Spine)으로부터 **웨이트 자동 전이(`DataTransfer`)** + 말단 헤어 체인 본 자동 생성 후 VRM에 합체. |

---

## 5. 스킬 디렉터리 구조, CLI 워크플로우 & 자동 QA

### 5.1 디렉터리 레이아웃

```text
skills/ravatar-vrm/
├── SKILL.md                      # 에이전트 지침 (입력 판별, 예산/품질 가드, QA 판정 기준)
├── .env.example                  # GEMINI_API_KEY / BLENDER_BIN / OPTIONAL_I23D_URL
├── base-kit/                     # CC0 VRM Base Mesh .blend 템플릿 + UV 가이드 + 모듈 라이브러리
│   ├── archetypes/
│   ├── uv-guides/
│   └── modules/
├── references/
│   ├── texture-prompts.md        # 3면도 및 UV 시트 생성 프롬프트 템플릿
│   ├── morph-rules.md            # 2D 랜드마크 -> 3D 파라메트릭 모프 매핑 공식
│   └── qa-vrm.md                 # 실패 유형별 진단 및 복구 가이드
└── scripts/
    ├── package.json              # sharp, yaml 등 (브라우저 의존성 없음)
    ├── vrm_pipeline.mjs          # analyze | turnaround | textures | assemble | validate | package
    ├── blender_assemble_vrm.py   # Blender --background 실행용 조립·모프·SpringBone·VRM1.0 익스포터
    └── qa_vrm.mjs                # VRM 정적 검증 + ravatar --render-snapshot 다각도 WebGPU QA
```

### 5.2 실행 워크플로우 (CLI)

```bash
# 작업 디렉터리 준비
P=skills/ravatar-vrm/scripts/vrm_pipeline.mjs
Q=skills/ravatar-vrm/scripts/qa_vrm.mjs
OUT="$HOME/Library/Application Support/dev.homin.ravatar/characters/<slug>-3d"

# 1) 입력 분석 (사진 또는 기존 Ravatar 2.5D zip 중 택1)
node --env-file=.env $P analyze --input photo.png --out work/<slug>/spec.json
# 또는:
node --env-file=.env $P analyze --from-ravatar assets/characters/rs-homin --out work/<slug>/spec.json

# 2) 3면도 보완 & 표준 UV 텍스처 생성
node --env-file=.env $P turnaround --spec work/<slug>/spec.json --out work/<slug>/
node --env-file=.env $P textures --spec work/<slug>/spec.json --out work/<slug>/textures/

# 3) 헤드리스 Blender 조립 + 파라메트릭 모프 + VRM 1.0 익스포트 + model3d.yaml 생성
node $P assemble --dir work/<slug> --slug <slug>-3d --out "$OUT"

# 4) 결정적 스키마 검증 & 네이티브 Ravatar WebGPU 다각도 QA
node $P validate --dir "$OUT"
node $Q --character "$OUT" --out work/<slug>/qa
```

### 5.3 자동 검증 및 네이티브 WebGPU QA (`qa_vrm.mjs`)

기존 [`skills/ravatar-character/scripts/qa_ravatar.mjs`](../../skills/ravatar-character/scripts/qa_ravatar.mjs)의 엄격한 품질 게이트를 3D로 확장합니다.

1. **정적 VRM 1.0 & 패키지 계약 검증 (`validate`)**:
   - 필수 휴머노이드 본(`hips`, `spine`, `head`, `leftUpperArm`.. 등) 존재 여부 및 본 계층 순환 없음 확인.
   - 모든 스키닝 버텍스의 `weights_0` 합이 `1.0 ± 1e-3`인지, `NaN`/`Inf` 좌표가 없는지 검증.
   - MToon 텍스처 누락 없음, 폴리곤 예산(기본 `<= 65,000 tris`) 및 텍스처 해상도 제한 확인.
   - `SpringBone` 조인트 길이 > 0 및 콜라이더 반경 > 0 검증.
   - `model3d.yaml` 스키마 및 `parts[]` 노드명이 실제 glTF 노드와 일치하는지 확인.
2. **네이티브 Ravatar WebGPU 오프스크린 렌더링 QA (`qa_vrm.mjs`)**:
   - `ravatar --render-snapshot`에 3D 카메라 플래그를 넘겨 다음 QA 시트를 자동 생성하고 `qa.json` (`"verdict": "PASS"`)을 산출:
     - `V1-turnaround.jpg` + `V1-neutral-transparent.png`: 정면(0°), ±45°, ±90° 측면, 180° 후면, 전신(`full`) 구도 + 투명 배경 알파(검은 테/구멍 없음) 확인.
     - `V2-expressions.jpg`: Ravatar 8종 표정(`normal`..`sleepy`) 시트(눈 찌그러짐·치아 관통 없음 확인).
     - `V3-visemes.jpg`: `aa`, `ih`, `ou`, `ee`, `oh` 5-모음 발화 형태 확인.
     - `V4-gaze-lookat.jpg`: 9방향 시선 추적 그리드(홍채가 공막 밖이나 눈꺼풀을 관통하지 않는지 확인).
     - `V5-springbone-wind.jpg`: 고개 회전 + 바람(`breeze`) 적용 시 머리카락·액세서리가 얼굴/어깨 콜라이더에 의해 자연스럽게 밀려나는지 확인.
     - `V6-wireframe-bones.png`: `wire` + 본 스켈레톤 오버레이.
   - **헤드리스 REST/gRPC 스모크 테스트**: `--headless`로 기동 후 `health`, `model`, `state`, `expression`, `camera`, `lighting`, `parts` 토글 왕복 검증.
