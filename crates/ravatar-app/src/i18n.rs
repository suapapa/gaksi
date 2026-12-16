use ravatar_rig::{
    BackgroundMode, ExpressionId, LocalizedText, MotionId, ParamKey, PartRole, SettingKey,
};

/// Supported UI & tray languages (`ko` default, matching `DESIGN.md` ADR-008).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Lang {
    #[default]
    Ko,
    En,
    Ja,
    Zh,
}

impl Lang {
    /// Ordered language list shown in the Control Panel switcher.
    pub const ALL: [Self; 4] = [Self::Ko, Self::En, Self::Ja, Self::Zh];

    /// Parses a language code (`ko`, `en`, `ja`, `zh`), defaulting to `Ko`.
    #[must_use]
    pub fn from_code(code: &str) -> Self {
        match code {
            "en" => Self::En,
            "ja" => Self::Ja,
            "zh" => Self::Zh,
            _ => Self::Ko,
        }
    }

    /// Returns the canonical 2-letter code.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Ko => "ko",
            Self::En => "en",
            Self::Ja => "ja",
            Self::Zh => "zh",
        }
    }

    /// Returns the native switcher button label.
    #[must_use]
    pub const fn button_label(self) -> &'static str {
        match self {
            Self::Ko => "한국어",
            Self::En => "EN",
            Self::Ja => "日本語",
            Self::Zh => "中文",
        }
    }
}

/// Returns a localized UI string by key and language.
#[must_use]
pub fn tr(lang: Lang, key: &str) -> &'static str {
    match (lang, key) {
        // Header & character card
        (Lang::Ko, "app_title") => "Ravatar 데스크톱 아바타",
        (Lang::En, "app_title") => "Ravatar Desktop Avatar",
        (Lang::Ja, "app_title") => "Ravatar デスクトップアバター",
        (Lang::Zh, "app_title") => "Ravatar 桌面虚拟形象",

        (Lang::Ko, "credit") => {
            "Nano Banana 3 분리 레이어 기반 Live2D 스타일 데스크톱 리그 · Live2D Inc.와 무관합니다"
        }
        (Lang::En, "credit") => {
            "Nano Banana 3 separated layers · Live2D-style desktop rig, not affiliated with Live2D Inc."
        }
        (Lang::Ja, "credit") => {
            "Nano Banana 3 分離レイヤーによる Live2D 風デスクトップリグ（Live2D Inc. とは無関係）"
        }
        (Lang::Zh, "credit") => {
            "基于 Nano Banana 3 分离图层的类 Live2D 桌面绑定 · 与 Live2D Inc. 无关"
        }

        (Lang::Ko, "bob_name") => "RS-Homin (보브컷)",
        (Lang::Ko, "bob_intro") => {
            "회로 프린트 블루 후디와 단발 보브 헤어를 착용한 테크 크리에이터 아바타."
        }

        // Sections
        (Lang::Ko, "sec_character") => "캐릭터",
        (Lang::En, "sec_character") => "Character",
        (Lang::Ja, "sec_character") => "キャラクター",
        (Lang::Zh, "sec_character") => "角色",

        (Lang::Ko, "refresh_characters") => "캐릭터 목록 새로고침",
        (Lang::En, "refresh_characters") => "Refresh character list",
        (Lang::Ja, "refresh_characters") => "キャラクター一覧を更新",
        (Lang::Zh, "refresh_characters") => "刷新角色列表",

        (Lang::Ko, "sec_overlay") => "오버레이 · 창",
        (Lang::En, "sec_overlay") => "Overlay & Window",
        (Lang::Ja, "sec_overlay") => "オーバーレイ・ウィンドウ",
        (Lang::Zh, "sec_overlay") => "透明悬浮窗",

        (Lang::Ko, "ov_group_display") => "표시 · 스타일",
        (Lang::En, "ov_group_display") => "Display & Style",
        (Lang::Ja, "ov_group_display") => "表示・スタイル",
        (Lang::Zh, "ov_group_display") => "显示与样式",

        (Lang::Ko, "ov_group_input") => "아바타 창 입력",
        (Lang::En, "ov_group_input") => "Avatar Window Input",
        (Lang::Ja, "ov_group_input") => "アバターウィンドウ入力",
        (Lang::Zh, "ov_group_input") => "虚拟形象窗口输入",

        (Lang::Ko, "sec_expr") => "표정",
        (Lang::En, "sec_expr") => "Expressions",
        (Lang::Ja, "sec_expr") => "表情",
        (Lang::Zh, "sec_expr") => "表情",

        (Lang::Ko, "sec_motion") => "모션",
        (Lang::En, "sec_motion") => "Motions",
        (Lang::Ja, "sec_motion") => "モーション",
        (Lang::Zh, "sec_motion") => "动作",

        (Lang::Ko, "sec_behavior") => "동작 · 보기",
        (Lang::En, "sec_behavior") => "Behavior & View",
        (Lang::Ja, "sec_behavior") => "動作・表示",
        (Lang::Zh, "sec_behavior") => "交互与视图",

        (Lang::Ko, "params") => "파라미터 제어",
        (Lang::En, "params") => "Parameters",
        (Lang::Ja, "sec_params") | (Lang::Ja, "params") => "パラメータ制御",
        (Lang::Zh, "params") => "参数控制",

        (Lang::Ko, "reset") => "초기화",
        (Lang::En, "reset") => "Reset",
        (Lang::Ja, "reset") => "リセット",
        (Lang::Zh, "reset") => "重置",

        (Lang::Ko, "reset_all") => "전체 초기화",
        (Lang::En, "reset_all") => "Reset All",
        (Lang::Ja, "reset_all") => "すべてリセット",
        (Lang::Zh, "reset_all") => "全部重置",

        // Overlay controls
        (Lang::Ko, "ov_transparent") => "투명 오버레이 (캐릭터만)",
        (Lang::En, "ov_transparent") => "Transparent Overlay",
        (Lang::Ja, "ov_transparent") => "透過オーバーレイ",
        (Lang::Zh, "ov_transparent") => "透明悬浮（仅角色）",

        (Lang::Ko, "ov_click_through") => "클릭 통과 (마우스 투과)",
        (Lang::En, "ov_click_through") => "Click-Through",
        (Lang::Ja, "ov_click_through") => "クリックスルー",
        (Lang::Zh, "ov_click_through") => "鼠标穿透",

        (Lang::Ko, "ov_always_on_top") => "항상 위",
        (Lang::En, "ov_always_on_top") => "Always on Top",
        (Lang::Ja, "ov_always_on_top") => "常に最前面",
        (Lang::Zh, "ov_always_on_top") => "置顶显示",

        (Lang::Ko, "ov_global_cursor") => "전역 커서 추적",
        (Lang::En, "ov_global_cursor") => "Global Cursor Follow",
        (Lang::Ja, "ov_global_cursor") => "グローバルカーソル追従",
        (Lang::Zh, "ov_global_cursor") => "全局光标跟随",

        (Lang::Ko, "ov_ignore_mouse_follow") => "마우스 따라가기 무시",
        (Lang::En, "ov_ignore_mouse_follow") => "Ignore Mouse Follow",
        (Lang::Ja, "ov_ignore_mouse_follow") => "マウス追従を無視",
        (Lang::Zh, "ov_ignore_mouse_follow") => "忽略鼠标跟随",

        (Lang::Ko, "ov_ignore_keyboard") => "키 입력 무시",
        (Lang::En, "ov_ignore_keyboard") => "Ignore Keyboard Input",
        (Lang::Ja, "ov_ignore_keyboard") => "キー入力を無視",
        (Lang::Zh, "ov_ignore_keyboard") => "忽略键盘输入",

        (Lang::Ko, "ov_show_avatar") => "아바타 창 표시",
        (Lang::En, "ov_show_avatar") => "Show Avatar Window",
        (Lang::Ja, "ov_show_avatar") => "アバター表示",
        (Lang::Zh, "ov_show_avatar") => "显示角色窗口",

        (Lang::Ko, "ov_size") => "창 크기",
        (Lang::En, "ov_size") => "Window Size",
        (Lang::Ja, "ov_size") => "ウィンドウサイズ",
        (Lang::Zh, "ov_size") => "窗口尺寸",

        (Lang::Ko, "ov_compact") => "작게 (400×530)",
        (Lang::En, "ov_compact") => "Compact 400×530",
        (Lang::Ja, "ov_compact") => "小 (400×530)",
        (Lang::Zh, "ov_compact") => "紧凑 400×530",

        (Lang::Ko, "ov_default") => "기본 (520×680)",
        (Lang::En, "ov_default") => "Default 520×680",
        (Lang::Ja, "ov_default") => "標準 (520×680)",
        (Lang::Zh, "ov_default") => "默认 520×680",

        (Lang::Ko, "ov_large") => "크게 (720×960)",
        (Lang::En, "ov_large") => "Large 720×960",
        (Lang::Ja, "ov_large") => "大 (720×960)",
        (Lang::Zh, "ov_large") => "大图 720×960",

        // Toolbar
        (Lang::Ko, "tb_follow") => "마우스 따라보기",
        (Lang::En, "tb_follow") => "Mouse follow",
        (Lang::Ja, "tb_follow") => "マウス追従",
        (Lang::Zh, "tb_follow") => "鼠标跟随",

        (Lang::Ko, "tb_blink") => "자동 깜빡임",
        (Lang::En, "tb_blink") => "Auto blink",
        (Lang::Ja, "tb_blink") => "自動まばたき",
        (Lang::Zh, "tb_blink") => "自动眨眼",

        (Lang::Ko, "tb_breath") => "호흡",
        (Lang::En, "tb_breath") => "Breathing",
        (Lang::Ja, "tb_breath") => "呼吸",
        (Lang::Zh, "tb_breath") => "呼吸",

        (Lang::Ko, "tb_physics") => "물리 흔들림",
        (Lang::En, "tb_physics") => "Physics",
        (Lang::Ja, "tb_physics") => "物理演算",
        (Lang::Zh, "tb_physics") => "物理",

        (Lang::Ko, "tb_wire") => "메시 보기 (w)",
        (Lang::En, "tb_wire") => "Show mesh (w)",
        (Lang::Ja, "tb_wire") => "メッシュ表示 (w)",
        (Lang::Zh, "tb_wire") => "网格显示 (w)",

        (Lang::Ko, "tb_layers") => "레이어 분해 (e)",
        (Lang::En, "tb_layers") => "Layer breakdown (e)",
        (Lang::Ja, "tb_layers") => "レイヤー分解 (e)",
        (Lang::Zh, "tb_layers") => "图层拆解 (e)",

        (Lang::Ko, "tb_view") => "뷰 초기화",
        (Lang::En, "tb_view") => "Reset view",
        (Lang::Ja, "tb_view") => "視点リセット",
        (Lang::Zh, "tb_view") => "视角重置",

        (Lang::Ko, "tb_bg") => "배경",
        (Lang::En, "tb_bg") => "Background",
        (Lang::Ja, "tb_bg") => "背景",
        (Lang::Zh, "tb_bg") => "背景",

        // Groups
        (Lang::Ko, "g_angle") => "머리·얼굴 각도 (ANGLE)",
        (Lang::En, "g_angle") => "Head & Face Angle (ANGLE)",
        (Lang::Ja, "g_angle") => "頭・顔角度 (ANGLE)",
        (Lang::Zh, "g_angle") => "头·脸角度 (ANGLE)",

        (Lang::Ko, "g_face") => "눈·표정 (EYES & FACE)",
        (Lang::En, "g_face") => "Eyes & Face (EYES & FACE)",
        (Lang::Ja, "g_face") => "目・表情 (EYES & FACE)",
        (Lang::Zh, "g_face") => "眼·表情 (EYES & FACE)",

        (Lang::Ko, "g_body") => "몸·물리 (BODY & PHYSICS)",
        (Lang::En, "g_body") => "Body & Physics (BODY & PHYSICS)",
        (Lang::Ja, "g_body") => "体・物理 (BODY & PHYSICS)",
        (Lang::Zh, "g_body") => "身体·物理 (BODY & PHYSICS)",

        (Lang::Ko, "g_parts") => "파츠 레이어 (PARTS)",
        (Lang::En, "g_parts") => "Part Layers (PARTS)",
        (Lang::Ja, "g_parts") => "パーツレイヤー (PARTS)",
        (Lang::Zh, "g_parts") => "部件图层 (PARTS)",

        (Lang::Ko, "pin_hint") => "드래그: 핀 고정 / 더블클릭: 핀 해제·초기화",
        (Lang::En, "pin_hint") => "Drag slider to pin · Double-click row to unpin/reset",
        (Lang::Ja, "pin_hint") => "ドラッグで固定 ／ ダブルクリックで解除・リセット",
        (Lang::Zh, "pin_hint") => "拖动滑块固定参数 ／ 双击行取消固定或重置",

        (Lang::Ko, "api_disabled") => "REST API: 비활성화됨",
        (Lang::En, "api_disabled") => "REST API: disabled",
        (Lang::Ja, "api_disabled") => "REST API: 無効",
        (Lang::Zh, "api_disabled") => "REST API: 已禁用",

        (Lang::Ko, "copy_url") => "URL 복사",
        (Lang::En, "copy_url") => "Copy URL",
        (Lang::Ja, "copy_url") => "URLコピー",
        (Lang::Zh, "copy_url") => "复制地址",

        (Lang::Ko, "copied") => "복사됨",
        (Lang::En, "copied") => "Copied",
        (Lang::Ja, "copied") => "コピー済み",
        (Lang::Zh, "copied") => "已复制",

        // Tabs
        (Lang::Ko, "tab_controls") => "컨트롤",
        (Lang::En, "tab_controls") => "Controls",
        (Lang::Ja, "tab_controls") => "コントロール",
        (Lang::Zh, "tab_controls") => "控制",

        (Lang::Ko, "tab_settings") => "설정",
        (Lang::En, "tab_settings") => "Settings",
        (Lang::Ja, "tab_settings") => "設定",
        (Lang::Zh, "tab_settings") => "设置",

        // Tray items
        (Lang::Ko, "tray_open_panel") => "설정 / 컨트롤 열기…",
        (Lang::En, "tray_open_panel") => "Open Settings / Controls…",
        (Lang::Ja, "tray_open_panel") => "設定 / コントロールを開く…",
        (Lang::Zh, "tray_open_panel") => "打开设置 / 控制面板…",

        (Lang::Ko, "tray_characters") => "캐릭터",
        (Lang::En, "tray_characters") => "Characters",
        (Lang::Ja, "tray_characters") => "キャラクター",
        (Lang::Zh, "tray_characters") => "角色",

        (Lang::Ko, "grpc_disabled") => "gRPC API: 비활성화됨",
        (Lang::En, "grpc_disabled") => "gRPC API: disabled",
        (Lang::Ja, "grpc_disabled") => "gRPC API: 無効",
        (Lang::Zh, "grpc_disabled") => "gRPC API: 已禁用",

        (Lang::Ko, "tray_quit") => "Ravatar 종료",
        (Lang::En, "tray_quit") => "Quit Ravatar",
        (Lang::Ja, "tray_quit") => "Ravatarを終了",
        (Lang::Zh, "tray_quit") => "退出 Ravatar",

        // Settings tab
        (Lang::Ko, "sec_startup") => "일반 · 시작 설정",
        (Lang::En, "sec_startup") => "General & Startup",
        (Lang::Ja, "sec_startup") => "一般・起動設定",
        (Lang::Zh, "sec_startup") => "常规与启动",

        (Lang::Ko, "sec_api_server") => "API 서버",
        (Lang::En, "sec_api_server") => "API Servers",
        (Lang::Ja, "sec_api_server") => "API サーバー",
        (Lang::Zh, "sec_api_server") => "API 服务器",

        (Lang::Ko, "set_api_auth_group") => "공통 인증 (REST · gRPC)",
        (Lang::En, "set_api_auth_group") => "Shared Auth (REST & gRPC)",
        (Lang::Ja, "set_api_auth_group") => "共通認証 (REST・gRPC)",
        (Lang::Zh, "set_api_auth_group") => "通用认证 (REST / gRPC)",

        (Lang::Ko, "sec_rest_api") => "REST API 서버",
        (Lang::En, "sec_rest_api") => "REST API Server",
        (Lang::Ja, "sec_rest_api") => "REST API サーバー",
        (Lang::Zh, "sec_rest_api") => "REST API 服务器",

        (Lang::Ko, "sec_grpc_api") => "gRPC API 서버",
        (Lang::En, "sec_grpc_api") => "gRPC API Server",
        (Lang::Ja, "sec_grpc_api") => "gRPC API サーバー",
        (Lang::Zh, "sec_grpc_api") => "gRPC API 服务器",

        (Lang::Ko, "sec_app_info") => "앱 정보",
        (Lang::En, "sec_app_info") => "App Info",
        (Lang::Ja, "sec_app_info") => "アプリ情報",
        (Lang::Zh, "sec_app_info") => "应用信息",

        (Lang::Ko, "set_open_panel_startup") => "시작 시 컨트롤 패널 열기 (--control-panel)",
        (Lang::En, "set_open_panel_startup") => "Open Control Panel on startup (--control-panel)",
        (Lang::Ja, "set_open_panel_startup") => {
            "起動時にコントロールパネルを開く (--control-panel)"
        }
        (Lang::Zh, "set_open_panel_startup") => "启动时打开控制面板 (--control-panel)",

        (Lang::Ko, "set_language") => "언어",
        (Lang::En, "set_language") => "Language",
        (Lang::Ja, "set_language") => "言語",
        (Lang::Zh, "set_language") => "语言",

        (Lang::Ko, "set_appearance") => "창 스타일 (--transparent / --opaque)",
        (Lang::En, "set_appearance") => "Window Mode (--transparent / --opaque)",
        (Lang::Ja, "set_appearance") => "ウィンドウ表示 (--transparent / --opaque)",
        (Lang::Zh, "set_appearance") => "窗口样式 (--transparent / --opaque)",

        (Lang::Ko, "set_drag_mode") => "왼쪽 드래그 동작",
        (Lang::En, "set_drag_mode") => "Left-Drag Mode",
        (Lang::Ja, "set_drag_mode") => "左ドラッグ動作",
        (Lang::Zh, "set_drag_mode") => "左键拖动模式",

        (Lang::Ko, "drag_window") => "창 이동",
        (Lang::En, "drag_window") => "Move Window",
        (Lang::Ja, "drag_window") => "ウィンドウ移動",
        (Lang::Zh, "drag_window") => "移动窗口",

        (Lang::Ko, "drag_pan") => "캔버스 이동",
        (Lang::En, "drag_pan") => "Pan Canvas",
        (Lang::Ja, "drag_pan") => "キャンバス移動",
        (Lang::Zh, "drag_pan") => "平移画布",

        (Lang::Ko, "set_character_path") => "캐릭터 경로 또는 슬러그 (--character)",
        (Lang::En, "set_character_path") => "Character path or slug (--character)",
        (Lang::Ja, "set_character_path") => "キャラクターパスまたはスラッグ (--character)",
        (Lang::Zh, "set_character_path") => "角色路径或标识 (--character)",

        (Lang::Ko, "set_character_path_hint") => "예: go-gopher, /path/to/character 또는 .zip",
        (Lang::En, "set_character_path_hint") => "e.g. go-gopher, /path/to/character, or .zip",
        (Lang::Ja, "set_character_path_hint") => "例: go-gopher、/path/to/character または .zip",
        (Lang::Zh, "set_character_path_hint") => "例: go-gopher、/path/to/character 或 .zip",

        (Lang::Ko, "btn_load_character") => "불러오기",
        (Lang::En, "btn_load_character") => "Load",
        (Lang::Ja, "btn_load_character") => "読み込む",
        (Lang::Zh, "btn_load_character") => "加载",

        (Lang::Ko, "set_user_chars_dir") => "사용자 캐릭터 폴더",
        (Lang::En, "set_user_chars_dir") => "User characters folder",
        (Lang::Ja, "set_user_chars_dir") => "ユーザーキャラクターフォルダ",
        (Lang::Zh, "set_user_chars_dir") => "用户角色目录",

        (Lang::Ko, "btn_open_folder") => "폴더 열기",
        (Lang::En, "btn_open_folder") => "Open Folder",
        (Lang::Ja, "btn_open_folder") => "フォルダを開く",
        (Lang::Zh, "btn_open_folder") => "打开文件夹",

        (Lang::Ko, "set_user_chars_dir_hint") => {
            "캐릭터 폴더 또는 .zip 파일을 이 폴더에 넣은 뒤 새로고침하세요."
        }
        (Lang::En, "set_user_chars_dir_hint") => {
            "Place character folders or .zip archives here, then refresh."
        }
        (Lang::Ja, "set_user_chars_dir_hint") => {
            "キャラクターフォルダまたは .zip ファイルをここに置いて更新してください。"
        }
        (Lang::Zh, "set_user_chars_dir_hint") => "将角色文件夹或 .zip 压缩包放入此目录后点击刷新。",

        (Lang::Ko, "set_rest_enabled") => "REST API 활성화 (미선택 시 --no-api)",
        (Lang::En, "set_rest_enabled") => "Enable REST API (off = --no-api)",
        (Lang::Ja, "set_rest_enabled") => "REST API を有効にする (オフ = --no-api)",
        (Lang::Zh, "set_rest_enabled") => "启用 REST API（关闭相当于 --no-api）",

        (Lang::Ko, "set_bind_addr") => "바인드 주소 (--api-bind)",
        (Lang::En, "set_bind_addr") => "Bind address (--api-bind)",
        (Lang::Ja, "set_bind_addr") => "バインドアドレス (--api-bind)",
        (Lang::Zh, "set_bind_addr") => "绑定地址 (--api-bind)",

        (Lang::Ko, "set_api_cors") => "CORS 헤더 허용 (--api-cors)",
        (Lang::En, "set_api_cors") => "Enable CORS headers (--api-cors)",
        (Lang::Ja, "set_api_cors") => "CORS ヘッダーを許可 (--api-cors)",
        (Lang::Zh, "set_api_cors") => "启用 CORS 响应头 (--api-cors)",

        (Lang::Ko, "set_api_token") => "Bearer 인증 토큰 (선택)",
        (Lang::En, "set_api_token") => "Bearer token (optional)",
        (Lang::Ja, "set_api_token") => "Bearer 認証トークン (任意)",
        (Lang::Zh, "set_api_token") => "Bearer 认证令牌（可选）",

        (Lang::Ko, "set_api_token_hint") => "비워두면 인증 없음",
        (Lang::En, "set_api_token_hint") => "Leave empty for no auth",
        (Lang::Ja, "set_api_token_hint") => "空欄の場合は認証なし",
        (Lang::Zh, "set_api_token_hint") => "留空表示无认证",

        (Lang::Ko, "set_env_token_override") => {
            "RAVATAR_API_TOKEN 환경변수가 설정되어 우선 적용됩니다."
        }
        (Lang::En, "set_env_token_override") => {
            "RAVATAR_API_TOKEN env var is set and takes precedence."
        }
        (Lang::Ja, "set_env_token_override") => {
            "環境変数 RAVATAR_API_TOKEN が設定されており優先されます。"
        }
        (Lang::Zh, "set_env_token_override") => "环境变量 RAVATAR_API_TOKEN 已设置并将优先生效。",

        (Lang::Ko, "btn_show") => "표시",
        (Lang::En, "btn_show") => "Show",
        (Lang::Ja, "btn_show") => "表示",
        (Lang::Zh, "btn_show") => "显示",

        (Lang::Ko, "btn_hide") => "숨김",
        (Lang::En, "btn_hide") => "Hide",
        (Lang::Ja, "btn_hide") => "非表示",
        (Lang::Zh, "btn_hide") => "隐藏",

        (Lang::Ko, "set_grpc_enabled") => "gRPC API 활성화 (미선택 시 --no-grpc)",
        (Lang::En, "set_grpc_enabled") => "Enable gRPC API (off = --no-grpc)",
        (Lang::Ja, "set_grpc_enabled") => "gRPC API を有効にする (オフ = --no-grpc)",
        (Lang::Zh, "set_grpc_enabled") => "启用 gRPC API（关闭相当于 --no-grpc）",

        (Lang::Ko, "set_grpc_bind_addr") => "gRPC 바인드 주소 (--grpc-bind)",
        (Lang::En, "set_grpc_bind_addr") => "gRPC bind address (--grpc-bind)",
        (Lang::Ja, "set_grpc_bind_addr") => "gRPC バインドアドレス (--grpc-bind)",
        (Lang::Zh, "set_grpc_bind_addr") => "gRPC 绑定地址 (--grpc-bind)",

        (Lang::Ko, "status_running") => "실행 중",
        (Lang::En, "status_running") => "Running",
        (Lang::Ja, "status_running") => "稼働中",
        (Lang::Zh, "status_running") => "运行中",

        (Lang::Ko, "status_stopped") => "중지됨",
        (Lang::En, "status_stopped") => "Stopped",
        (Lang::Ja, "status_stopped") => "停止中",
        (Lang::Zh, "status_stopped") => "已停止",

        (Lang::Ko, "btn_apply_save") => "적용 및 저장",
        (Lang::En, "btn_apply_save") => "Apply & Save",
        (Lang::Ja, "btn_apply_save") => "適用して保存",
        (Lang::Zh, "btn_apply_save") => "应用并保存",

        (Lang::Ko, "btn_reset_defaults") => "기본값 복원",
        (Lang::En, "btn_reset_defaults") => "Reset Defaults",
        (Lang::Ja, "btn_reset_defaults") => "初期値に戻す",
        (Lang::Zh, "btn_reset_defaults") => "恢复默认",

        (Lang::Ko, "settings_saved") => "설정이 적용되고 config.json에 저장되었습니다.",
        (Lang::En, "settings_saved") => "Settings applied and saved to config.json.",
        (Lang::Ja, "settings_saved") => "設定を適用し config.json に保存しました。",
        (Lang::Zh, "settings_saved") => "设置已应用并保存到 config.json。",

        (Lang::Ko, "settings_unsaved_hint") => {
            "변경 사항이 있습니다. '적용 및 저장'을 눌러 서버에 반영하세요."
        }
        (Lang::En, "settings_unsaved_hint") => {
            "Pending changes — click Apply & Save to restart API servers."
        }
        (Lang::Ja, "settings_unsaved_hint") => {
            "未適用の変更があります。「適用して保存」で反映します。"
        }
        (Lang::Zh, "settings_unsaved_hint") => "有未应用的更改 — 点击“应用并保存”以重启服务。",

        (Lang::Ko, "warn_non_loopback_no_token") => {
            "주의: 비루프백 주소(예: 0.0.0.0)에 인증 토큰 없이 바인딩하면 네트워크에서 접근할 수 있습니다."
        }
        (Lang::En, "warn_non_loopback_no_token") => {
            "Warning: Binding to a non-loopback address without an API token exposes control on your network."
        }
        (Lang::Ja, "warn_non_loopback_no_token") => {
            "注意: ループバック以外（例: 0.0.0.0）にトークンなしでバインドするとネットワークからアクセス可能になります。"
        }
        (Lang::Zh, "warn_non_loopback_no_token") => {
            "警告: 在未设置令牌的情况下绑定非回环地址可能会将控制接口暴露到网络。"
        }

        (Lang::Ko, "set_config_file") => "설정 파일",
        (Lang::En, "set_config_file") => "Config file",
        (Lang::Ja, "set_config_file") => "設定ファイル",
        (Lang::Zh, "set_config_file") => "配置文件",

        (Lang::Ko, "btn_reveal_file") => "Finder에서 보기",
        (Lang::En, "btn_reveal_file") => "Reveal",
        (Lang::Ja, "btn_reveal_file") => "Finder で表示",
        (Lang::Zh, "btn_reveal_file") => "在访达中显示",

        (Lang::Ko, "set_app_name") => "앱 이름",
        (Lang::En, "set_app_name") => "App Name",
        (Lang::Ja, "set_app_name") => "アプリ名",
        (Lang::Zh, "set_app_name") => "应用名称",

        (Lang::Ko, "set_author") => "제작자",
        (Lang::En, "set_author") => "Author",
        (Lang::Ja, "set_author") => "制作者",
        (Lang::Zh, "set_author") => "作者",

        (Lang::Ko, "set_version") => "버전",
        (Lang::En, "set_version") => "Version",
        (Lang::Ja, "set_version") => "バージョン",
        (Lang::Zh, "set_version") => "版本",

        (Lang::Ko, "character_skill_desc") => {
            "아이디어나 그림을 바탕으로 Gemini API (예, Nano Banana 3)를 이용해 Ravatar 캐릭터를 만드는 AI 에이전트 스킬입니다."
        }
        (Lang::En, "character_skill_desc") => {
            "This AI agent skill uses the Gemini API (e.g., Nano Banana 3) to turn an idea or illustration into a Ravatar character."
        }
        (Lang::Ja, "character_skill_desc") => {
            "Gemini API（例：Nano Banana 3）を使ってアイデアやイラストから Ravatar キャラクターを作る AI エージェント用スキルです。"
        }
        (Lang::Zh, "character_skill_desc") => {
            "这项 AI 智能体技能使用 Gemini API（例如 Nano Banana 3）将创意或插画转化为 Ravatar 角色。"
        }
        (Lang::Ko, "copy_install_command") => "설치 명령어 복사",
        (Lang::En, "copy_install_command") => "Copy install command",
        (Lang::Ja, "copy_install_command") => "インストールコマンドをコピー",
        (Lang::Zh, "copy_install_command") => "复制安装命令",
        (Lang::Ko, "copy_addr") => "복사",
        (Lang::En, "copy_addr") => "Copy",
        (Lang::Ja, "copy_addr") => "コピー",
        (Lang::Zh, "copy_addr") => "复制",

        // GPUI sidebar navigation & helpers
        (Lang::Ko, "nav_pose_mood") => "표정 · 모션",
        (Lang::En, "nav_pose_mood") => "Pose & Mood",
        (Lang::Ja, "nav_pose_mood") => "表情・モーション",
        (Lang::Zh, "nav_pose_mood") => "表情与动作",

        (Lang::Ko, "nav_parameters") => "파라미터",
        (Lang::En, "nav_parameters") => "Parameters",
        (Lang::Ja, "nav_parameters") => "パラメータ",
        (Lang::Zh, "nav_parameters") => "参数",

        (Lang::Ko, "nav_parts") => "파츠 레이어",
        (Lang::En, "nav_parts") => "Part Layers",
        (Lang::Ja, "nav_parts") => "パーツレイヤー",
        (Lang::Zh, "nav_parts") => "部件图层",

        (Lang::Ko, "nav_general") => "일반",
        (Lang::En, "nav_general") => "General",
        (Lang::Ja, "nav_general") => "一般",
        (Lang::Zh, "nav_general") => "常规",

        (Lang::Ko, "nav_overlay") => "오버레이",
        (Lang::En, "nav_overlay") => "Overlay & Window",
        (Lang::Ja, "nav_overlay") => "オーバーレイ",
        (Lang::Zh, "nav_overlay") => "悬浮窗",

        (Lang::Ko, "nav_character") => "캐릭터",
        (Lang::En, "nav_character") => "Character",
        (Lang::Ja, "nav_character") => "キャラクター",
        (Lang::Zh, "nav_character") => "角色",

        (Lang::Ko, "nav_api_servers") => "API 서버",
        (Lang::En, "nav_api_servers") => "API Servers",
        (Lang::Ja, "nav_api_servers") => "API サーバー",
        (Lang::Zh, "nav_api_servers") => "API 服务器",

        (Lang::Ko, "nav_app_info") => "앱 정보",
        (Lang::En, "nav_app_info") => "App Info",
        (Lang::Ja, "nav_app_info") => "アプリ情報",
        (Lang::Zh, "nav_app_info") => "应用信息",

        (Lang::Ko, "btn_clear_pins") => "모든 핀 해제",
        (Lang::En, "btn_clear_pins") => "Clear All Pins",
        (Lang::Ja, "btn_clear_pins") => "固定をすべて解除",
        (Lang::Zh, "btn_clear_pins") => "取消全部固定",

        (Lang::Ko, "status_pinned") => "고정됨",
        (Lang::En, "status_pinned") => "Pinned",
        (Lang::Ja, "status_pinned") => "固定",
        (Lang::Zh, "status_pinned") => "已固定",

        (Lang::Ko, "set_theme") => "패널 테마",
        (Lang::En, "set_theme") => "Panel Theme",
        (Lang::Ja, "set_theme") => "パネルテーマ",
        (Lang::Zh, "set_theme") => "面板主题",

        (Lang::Ko, "theme_dark") => "다크",
        (Lang::En, "theme_dark") => "Dark",
        (Lang::Ja, "theme_dark") => "ダーク",
        (Lang::Zh, "theme_dark") => "深色",

        (Lang::Ko, "theme_light") => "라이트",
        (Lang::En, "theme_light") => "Light",
        (Lang::Ja, "theme_light") => "ライト",
        (Lang::Zh, "theme_light") => "浅色",

        (Lang::Ko, "theme_system") => "시스템",
        (Lang::En, "theme_system") => "System",
        (Lang::Ja, "theme_system") => "システム",
        (Lang::Zh, "theme_system") => "跟随系统",

        (Lang::Ko, "parts_visible_summary") => "표시 중인 레이어",
        (Lang::En, "parts_visible_summary") => "Visible layers",
        (Lang::Ja, "parts_visible_summary") => "表示中のレイヤー",
        (Lang::Zh, "parts_visible_summary") => "可见图层",

        (Lang::Ko, "parts_optional_group") => "선택 파츠",
        (Lang::En, "parts_optional_group") => "Optional Parts",
        (Lang::Ja, "parts_optional_group") => "オプションパーツ",
        (Lang::Zh, "parts_optional_group") => "可选部件",

        (Lang::Ko, "parts_base_group") => "기본 레이어",
        (Lang::En, "parts_base_group") => "Base Layers",
        (Lang::Ja, "parts_base_group") => "基本レイヤー",
        (Lang::Zh, "parts_base_group") => "基础图层",

        (Lang::Ko, "no_characters_found") => "검색된 캐릭터가 없습니다",
        (Lang::En, "no_characters_found") => "No characters discovered",
        (Lang::Ja, "no_characters_found") => "キャラクターが見つかりません",
        (Lang::Zh, "no_characters_found") => "未找到角色",

        (Lang::En, _) => "",
        _ => tr(Lang::En, key),
    }
}

/// Localized label for an expression preset.
#[must_use]
pub fn expr_label(lang: Lang, expr: ExpressionId) -> &'static str {
    match (lang, expr) {
        (Lang::Ko, ExpressionId::Normal) => "기본",
        (Lang::Ko, ExpressionId::Smile) => "미소",
        (Lang::Ko, ExpressionId::Tsun) => "새침",
        (Lang::Ko, ExpressionId::Shy) => "수줍음",
        (Lang::Ko, ExpressionId::Wink) => "윙크",
        (Lang::Ko, ExpressionId::Surprised) => "놀람",
        (Lang::Ko, ExpressionId::Angry) => "화남",
        (Lang::Ko, ExpressionId::Sleepy) => "졸림",

        (Lang::En, ExpressionId::Normal) => "Neutral",
        (Lang::En, ExpressionId::Smile) => "Smile",
        (Lang::En, ExpressionId::Tsun) => "Pouty",
        (Lang::En, ExpressionId::Shy) => "Shy",
        (Lang::En, ExpressionId::Wink) => "Wink",
        (Lang::En, ExpressionId::Surprised) => "Surprised",
        (Lang::En, ExpressionId::Angry) => "Angry",
        (Lang::En, ExpressionId::Sleepy) => "Sleepy",

        (Lang::Ja, ExpressionId::Normal) => "通常",
        (Lang::Ja, ExpressionId::Smile) => "笑顔",
        (Lang::Ja, ExpressionId::Tsun) => "ツン",
        (Lang::Ja, ExpressionId::Shy) => "照れ",
        (Lang::Ja, ExpressionId::Wink) => "ウィンク",
        (Lang::Ja, ExpressionId::Surprised) => "驚き",
        (Lang::Ja, ExpressionId::Angry) => "怒り",
        (Lang::Ja, ExpressionId::Sleepy) => "おやすみ",

        (Lang::Zh, ExpressionId::Normal) => "平常",
        (Lang::Zh, ExpressionId::Smile) => "微笑",
        (Lang::Zh, ExpressionId::Tsun) => "傲娇",
        (Lang::Zh, ExpressionId::Shy) => "害羞",
        (Lang::Zh, ExpressionId::Wink) => "眨眼",
        (Lang::Zh, ExpressionId::Surprised) => "惊讶",
        (Lang::Zh, ExpressionId::Angry) => "生气",
        (Lang::Zh, ExpressionId::Sleepy) => "困了",
    }
}

/// Localized label for a motion preset.
#[must_use]
pub fn motion_label(lang: Lang, motion: MotionId) -> &'static str {
    match (lang, motion) {
        (Lang::Ko, MotionId::Nod) => "끄덕이기",
        (Lang::Ko, MotionId::Tilt) => "갸우뚱",
        (Lang::Ko, MotionId::Talk) => "말하기",
        (Lang::Ko, MotionId::Breeze) => "산들바람",
        (Lang::Ko, MotionId::Hop) => "폴짝",

        (Lang::En, MotionId::Nod) => "Nod",
        (Lang::En, MotionId::Tilt) => "Head tilt",
        (Lang::En, MotionId::Talk) => "Chat",
        (Lang::En, MotionId::Breeze) => "Breeze",
        (Lang::En, MotionId::Hop) => "Hop",

        (Lang::Ja, MotionId::Nod) => "うなずき",
        (Lang::Ja, MotionId::Tilt) => "首かしげ",
        (Lang::Ja, MotionId::Talk) => "おしゃべり",
        (Lang::Ja, MotionId::Breeze) => "そよ風",
        (Lang::Ja, MotionId::Hop) => "ぴょん",

        (Lang::Zh, MotionId::Nod) => "点头",
        (Lang::Zh, MotionId::Tilt) => "歪头",
        (Lang::Zh, MotionId::Talk) => "说话",
        (Lang::Zh, MotionId::Breeze) => "微风",
        (Lang::Zh, MotionId::Hop) => "跳一下",
    }
}

/// Localized label for a background mode.
#[must_use]
pub fn bg_label(lang: Lang, bg: BackgroundMode) -> &'static str {
    match (lang, bg) {
        (Lang::Ko, BackgroundMode::Transparent) => "투명",
        (Lang::Ko, BackgroundMode::Dark) => "다크",
        (Lang::Ko, BackgroundMode::Studio) => "스튜디오",
        (Lang::Ko, BackgroundMode::Green) => "그린스크린",

        (Lang::En, BackgroundMode::Transparent) => "Transparent",
        (Lang::En, BackgroundMode::Dark) => "Dark",
        (Lang::En, BackgroundMode::Studio) => "Studio Light",
        (Lang::En, BackgroundMode::Green) => "Green Screen",

        (Lang::Ja, BackgroundMode::Transparent) => "透明",
        (Lang::Ja, BackgroundMode::Dark) => "ダーク",
        (Lang::Ja, BackgroundMode::Studio) => "ライト",
        (Lang::Ja, BackgroundMode::Green) => "グリーンバック",

        (Lang::Zh, BackgroundMode::Transparent) => "透明",
        (Lang::Zh, BackgroundMode::Dark) => "深色",
        (Lang::Zh, BackgroundMode::Studio) => "浅色",
        (Lang::Zh, BackgroundMode::Green) => "绿幕",
    }
}

/// Localized label for a rig parameter slider.
#[must_use]
pub fn param_label(lang: Lang, key: ParamKey) -> &'static str {
    match (lang, key) {
        (Lang::Ko, ParamKey::Ax) => "얼굴 X (좌우)",
        (Lang::Ko, ParamKey::Ay) => "얼굴 Y (상하)",
        (Lang::Ko, ParamKey::Az) => "얼굴 Z (기울기)",
        (Lang::Ko, ParamKey::Bx) => "몸통 X (무게중심)",
        (Lang::Ko, ParamKey::Bz) => "몸통 Z (비틀림)",
        (Lang::Ko, ParamKey::EyeL) => "왼쪽 눈 개폐",
        (Lang::Ko, ParamKey::EyeR) => "오른쪽 눈 개폐",
        (Lang::Ko, ParamKey::Ebx) => "시선 X",
        (Lang::Ko, ParamKey::Eby) => "시선 Y",
        (Lang::Ko, ParamKey::BrowY) => "눈썹 높이",
        (Lang::Ko, ParamKey::BrowA) => "눈썹 각도",
        (Lang::Ko, ParamKey::MOpen) => "입 벌림",
        (Lang::Ko, ParamKey::MForm) => "입꼬리",
        (Lang::Ko, ParamKey::Cheek) => "볼 홍조",

        (Lang::En, ParamKey::Ax) => "Face X (turn)",
        (Lang::En, ParamKey::Ay) => "Face Y (nod)",
        (Lang::En, ParamKey::Az) => "Face Z (tilt)",
        (Lang::En, ParamKey::Bx) => "Body X (lean)",
        (Lang::En, ParamKey::Bz) => "Body Z (twist)",
        (Lang::En, ParamKey::EyeL) => "Left eye open",
        (Lang::En, ParamKey::EyeR) => "Right eye open",
        (Lang::En, ParamKey::Ebx) => "Gaze X",
        (Lang::En, ParamKey::Eby) => "Gaze Y",
        (Lang::En, ParamKey::BrowY) => "Brow height",
        (Lang::En, ParamKey::BrowA) => "Brow mood",
        (Lang::En, ParamKey::MOpen) => "Mouth open",
        (Lang::En, ParamKey::MForm) => "Mouth curve",
        (Lang::En, ParamKey::Cheek) => "Blush",

        (Lang::Ja, ParamKey::Ax) => "顔 X（左右）",
        (Lang::Ja, ParamKey::Ay) => "顔 Y（上下）",
        (Lang::Ja, ParamKey::Az) => "顔 Z（傾き）",
        (Lang::Ja, ParamKey::Bx) => "体 X（重心）",
        (Lang::Ja, ParamKey::Bz) => "体 Z（ひねり）",
        (Lang::Ja, ParamKey::EyeL) => "左目 開閉",
        (Lang::Ja, ParamKey::EyeR) => "右目 開閉",
        (Lang::Ja, ParamKey::Ebx) => "視線 X",
        (Lang::Ja, ParamKey::Eby) => "視線 Y",
        (Lang::Ja, ParamKey::BrowY) => "眉 上下",
        (Lang::Ja, ParamKey::BrowA) => "眉 表情",
        (Lang::Ja, ParamKey::MOpen) => "口 開閉",
        (Lang::Ja, ParamKey::MForm) => "口角",
        (Lang::Ja, ParamKey::Cheek) => "照れチーク",

        (Lang::Zh, ParamKey::Ax) => "脸 X（左右）",
        (Lang::Zh, ParamKey::Ay) => "脸 Y（上下）",
        (Lang::Zh, ParamKey::Az) => "脸 Z（倾斜）",
        (Lang::Zh, ParamKey::Bx) => "身体 X（重心）",
        (Lang::Zh, ParamKey::Bz) => "身体 Z（扭转）",
        (Lang::Zh, ParamKey::EyeL) => "左眼 开合",
        (Lang::Zh, ParamKey::EyeR) => "右眼 开合",
        (Lang::Zh, ParamKey::Ebx) => "视线 X",
        (Lang::Zh, ParamKey::Eby) => "视线 Y",
        (Lang::Zh, ParamKey::BrowY) => "眉毛 高低",
        (Lang::Zh, ParamKey::BrowA) => "眉毛 表情",
        (Lang::Zh, ParamKey::MOpen) => "嘴 开合",
        (Lang::Zh, ParamKey::MForm) => "嘴角",
        (Lang::Zh, ParamKey::Cheek) => "脸红",
    }
}

/// Localized label for a physics/wind setting slider.
#[must_use]
pub fn setting_label(lang: Lang, key: SettingKey) -> &'static str {
    match (lang, key) {
        (Lang::Ko, SettingKey::Breath) => "호흡 강도",
        (Lang::Ko, SettingKey::Physics) => "물리 흔들림 강도",
        (Lang::Ko, SettingKey::Hair) => "머리카락 흔들림",
        (Lang::Ko, SettingKey::Wind) => "바람",

        (Lang::En, SettingKey::Breath) => "Breathing",
        (Lang::En, SettingKey::Physics) => "Physics strength",
        (Lang::En, SettingKey::Hair) => "Hair sway",
        (Lang::En, SettingKey::Wind) => "Wind",

        (Lang::Ja, SettingKey::Breath) => "呼吸",
        (Lang::Ja, SettingKey::Physics) => "物理揺れ強度",
        (Lang::Ja, SettingKey::Hair) => "髪揺れ",
        (Lang::Ja, SettingKey::Wind) => "風",

        (Lang::Zh, SettingKey::Breath) => "呼吸",
        (Lang::Zh, SettingKey::Physics) => "物理摇摆强度",
        (Lang::Zh, SettingKey::Hair) => "头发摇摆",
        (Lang::Zh, SettingKey::Wind) => "风",
    }
}

/// Localized fallback label for a part role.
#[must_use]
pub fn role_label(lang: Lang, role: &PartRole) -> &str {
    match (lang, role) {
        (Lang::Ko, PartRole::BackHair) => "뒷머리",
        (Lang::Ko, PartRole::Body) => "몸통",
        (Lang::Ko, PartRole::HeadBase) => "얼굴 베이스",
        (Lang::Ko, PartRole::EyeWhite) => "흰자·속눈썹",
        (Lang::Ko, PartRole::Iris) => "눈동자",
        (Lang::Ko, PartRole::EyesClosed) => "감은 눈",
        (Lang::Ko, PartRole::Brows) => "눈썹",
        (Lang::Ko, PartRole::MouthClosed) => "다문 입",
        (Lang::Ko, PartRole::MouthOpen) => "벌린 입",
        (Lang::Ko, PartRole::Nose) => "코",
        (Lang::Ko, PartRole::FrontHair) => "앞머리",
        (Lang::Ko, PartRole::HairTail) => "머리꼬리",
        (Lang::Ko, PartRole::SideLock) => "옆머리",
        (Lang::Ko, PartRole::AccessoryHead) => "머리 장식",
        (Lang::Ko, PartRole::AccessoryBody) => "몸 장식",
        (Lang::Ko, PartRole::Arm) => "팔",

        (Lang::En, PartRole::BackHair) => "Back hair",
        (Lang::En, PartRole::Body) => "Body",
        (Lang::En, PartRole::HeadBase) => "Face base",
        (Lang::En, PartRole::EyeWhite) => "Eye whites & lashes",
        (Lang::En, PartRole::Iris) => "Irises",
        (Lang::En, PartRole::EyesClosed) => "Closed eyes",
        (Lang::En, PartRole::Brows) => "Brows",
        (Lang::En, PartRole::MouthClosed) => "Closed mouth",
        (Lang::En, PartRole::MouthOpen) => "Open mouth",
        (Lang::En, PartRole::Nose) => "Nose",
        (Lang::En, PartRole::FrontHair) => "Front hair",
        (Lang::En, PartRole::HairTail) => "Hair tails",
        (Lang::En, PartRole::SideLock) => "Side lock",
        (Lang::En, PartRole::AccessoryHead) => "Head accessory",
        (Lang::En, PartRole::AccessoryBody) => "Body accessory",
        (Lang::En, PartRole::Arm) => "Arm",

        (Lang::Ja, PartRole::BackHair) => "後ろ髪",
        (Lang::Ja, PartRole::Body) => "体",
        (Lang::Ja, PartRole::HeadBase) => "顔ベース",
        (Lang::Ja, PartRole::EyeWhite) => "白目・まつ毛",
        (Lang::Ja, PartRole::Iris) => "瞳",
        (Lang::Ja, PartRole::EyesClosed) => "閉じ目",
        (Lang::Ja, PartRole::Brows) => "眉",
        (Lang::Ja, PartRole::MouthClosed) => "閉じ口",
        (Lang::Ja, PartRole::MouthOpen) => "開き口",
        (Lang::Ja, PartRole::Nose) => "鼻",
        (Lang::Ja, PartRole::FrontHair) => "前髪",
        (Lang::Ja, PartRole::HairTail) => "房の髪",
        (Lang::Ja, PartRole::SideLock) => "サイド髪",
        (Lang::Ja, PartRole::AccessoryHead) => "頭のアクセサリー",
        (Lang::Ja, PartRole::AccessoryBody) => "体のアクセサリー",
        (Lang::Ja, PartRole::Arm) => "腕",

        (Lang::Zh, PartRole::BackHair) => "后发",
        (Lang::Zh, PartRole::Body) => "身体",
        (Lang::Zh, PartRole::HeadBase) => "脸部底层",
        (Lang::Zh, PartRole::EyeWhite) => "眼白与睫毛",
        (Lang::Zh, PartRole::Iris) => "瞳孔",
        (Lang::Zh, PartRole::EyesClosed) => "闭眼",
        (Lang::Zh, PartRole::Brows) => "眉毛",
        (Lang::Zh, PartRole::MouthClosed) => "闭嘴",
        (Lang::Zh, PartRole::MouthOpen) => "张嘴",
        (Lang::Zh, PartRole::Nose) => "鼻子",
        (Lang::Zh, PartRole::FrontHair) => "前发",
        (Lang::Zh, PartRole::HairTail) => "发束",
        (Lang::Zh, PartRole::SideLock) => "侧发",
        (Lang::Zh, PartRole::AccessoryHead) => "头部配件",
        (Lang::Zh, PartRole::AccessoryBody) => "身体配件",
        (Lang::Zh, PartRole::Arm) => "手臂",

        (_, PartRole::Unknown(other)) => other.as_str(),
    }
}

/// Resolves a character display name with localized fallbacks.
#[must_use]
pub fn character_display_name<'a>(
    slug: &'a str,
    name: Option<&'a LocalizedText>,
    lang: Lang,
) -> &'a str {
    if lang == Lang::Ko && name.and_then(|n| n.ko.as_deref()).is_none() && slug == "rs-homin-bob" {
        return tr(Lang::Ko, "bob_name");
    }
    name.and_then(|n| n.pick(lang.code())).unwrap_or(slug)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_settings_and_tray_keys_resolve_for_every_language() {
        let keys = [
            "tab_controls",
            "tab_settings",
            "tray_open_panel",
            "tray_characters",
            "grpc_disabled",
            "tray_quit",
            "sec_startup",
            "sec_overlay",
            "ov_group_display",
            "ov_group_input",
            "sec_api_server",
            "set_api_auth_group",
            "sec_rest_api",
            "sec_grpc_api",
            "sec_app_info",
            "set_open_panel_startup",
            "set_language",
            "set_appearance",
            "set_drag_mode",
            "drag_window",
            "drag_pan",
            "set_character_path",
            "set_character_path_hint",
            "btn_load_character",
            "set_user_chars_dir",
            "set_user_chars_dir_hint",
            "btn_open_folder",
            "set_rest_enabled",
            "set_bind_addr",
            "set_api_cors",
            "set_api_token",
            "set_api_token_hint",
            "set_env_token_override",
            "btn_show",
            "btn_hide",
            "set_grpc_enabled",
            "set_grpc_bind_addr",
            "status_running",
            "status_stopped",
            "btn_apply_save",
            "btn_reset_defaults",
            "settings_saved",
            "settings_unsaved_hint",
            "warn_non_loopback_no_token",
            "set_config_file",
            "btn_reveal_file",
            "set_app_name",
            "set_author",
            "set_version",
            "character_skill_desc",
            "copy_install_command",
            "copy_addr",
            "nav_pose_mood",
            "nav_parameters",
            "nav_parts",
            "nav_general",
            "nav_overlay",
            "nav_character",
            "nav_api_servers",
            "nav_app_info",
            "btn_clear_pins",
            "status_pinned",
            "set_theme",
            "theme_dark",
            "theme_light",
            "theme_system",
            "parts_visible_summary",
            "parts_optional_group",
            "parts_base_group",
            "no_characters_found",
            "reset_all",
        ];

        for lang in Lang::ALL {
            for key in keys {
                let text = tr(lang, key);
                assert!(!text.is_empty(), "empty translation for ({lang:?}, {key})");
            }
        }
    }

    #[test]
    fn unknown_key_does_not_recurse_infinitely() {
        assert!(tr(Lang::Ko, "__nonexistent__").is_empty());
        assert!(tr(Lang::En, "__nonexistent__").is_empty());
    }
}
