import init, { RavatarViewer } from "./pkg/ravatar_web.js";

const EXPRESSIONS = [
  { id: "normal", label: "Normal" },
  { id: "smile", label: "Smile" },
  { id: "tsun", label: "Tsun" },
  { id: "shy", label: "Shy" },
  { id: "wink", label: "Wink" },
  { id: "surprised", label: "Surprised" },
  { id: "angry", label: "Angry" },
  { id: "sleepy", label: "Sleepy" },
];

const SHARED_MOTIONS = [
  { id: "nod", label: "Nod" },
  { id: "tilt", label: "Tilt" },
  { id: "breeze", label: "Breeze" },
  { id: "hop", label: "Hop" },
  { id: "talk", label: "Talk" },
];

const VRM_MOTIONS = [
  { id: "wave", label: "Wave" },
  { id: "bow", label: "Bow" },
  { id: "clap", label: "Clap" },
  { id: "shrug", label: "Shrug" },
];

const MODES = [
  { id: "follow", label: "Follow" },
  { id: "idle", label: "Idle" },
  { id: "manual", label: "Manual" },
];

const BACKGROUNDS = [
  { id: "transparent", label: "Clear" },
  { id: "dark", label: "Dark" },
  { id: "studio", label: "Studio" },
  { id: "green", label: "Green" },
];

const FRAMINGS = [
  { id: "face", label: "Face" },
  { id: "bust", label: "Bust" },
  { id: "waist", label: "Waist" },
  { id: "full", label: "Full" },
  { id: "reset", label: "Reset" },
];

const SETTINGS = [
  { key: "breath", label: "Breath", min: 0, max: 2, step: 0.05, def: 1.0 },
  { key: "physics", label: "Physics", min: 0, max: 2, step: 0.05, def: 1.0 },
  { key: "hair", label: "Hair", min: 0, max: 2, step: 0.05, def: 1.0 },
  { key: "wind", label: "Wind", min: 0, max: 1.5, step: 0.05, def: 0.0 },
];

const PARAMS = [
  { key: "ax", label: "Head X (ax)", min: -1, max: 1, step: 0.02, def: 0.0 },
  { key: "ay", label: "Head Y (ay)", min: -1, max: 1, step: 0.02, def: 0.0 },
  { key: "az", label: "Head Tilt (az)", min: -15, max: 15, step: 0.25, def: 0.0 },
  { key: "bx", label: "Body X (bx)", min: -1, max: 1, step: 0.02, def: 0.0 },
  { key: "bz", label: "Body Tilt (bz)", min: -1, max: 1, step: 0.02, def: 0.0 },
  { key: "eyeL", label: "Eye L", min: 0, max: 1.2, step: 0.02, def: 1.0 },
  { key: "eyeR", label: "Eye R", min: 0, max: 1.2, step: 0.02, def: 1.0 },
  { key: "ebx", label: "Gaze X", min: -1, max: 1, step: 0.02, def: 0.0 },
  { key: "eby", label: "Gaze Y", min: -1, max: 1, step: 0.02, def: 0.0 },
  { key: "browY", label: "Brow Y", min: -1, max: 1, step: 0.02, def: 0.0 },
  { key: "browA", label: "Brow Angle", min: -1, max: 1, step: 0.02, def: 0.0 },
  { key: "mOpen", label: "Mouth Open", min: 0, max: 1, step: 0.02, def: 0.0 },
  { key: "mForm", label: "Mouth Form", min: -1, max: 1, step: 0.02, def: 0.15 },
  { key: "cheek", label: "Cheek Blush", min: 0, max: 1, step: 0.02, def: 0.0 },
];

const els = {
  stageWrap: document.getElementById("stage-wrap"),
  canvas: document.getElementById("avatar-canvas"),
  backendBadge: document.getElementById("backend-badge"),
  charPill: document.getElementById("char-pill"),
  charName: document.getElementById("char-name"),
  charMeta: document.getElementById("char-meta"),
  charIntro: document.getElementById("char-intro"),
  emptyHint: document.getElementById("empty-hint"),
  dropOverlay: document.getElementById("drop-overlay"),
  toast: document.getElementById("toast"),
  zipInput: document.getElementById("zip-input"),
  bundledList: document.getElementById("bundled-list"),
  exprGrid: document.getElementById("expr-grid"),
  motionGrid: document.getElementById("motion-grid"),
  modeGroup: document.getElementById("mode-group"),
  bgGroup: document.getElementById("bg-group"),
  framingWrap: document.getElementById("framing-3d-wrap"),
  framingGroup: document.getElementById("framing-group"),
  hudBottom: document.getElementById("hud-bottom"),
  chkWire: document.getElementById("chk-wire"),
  chkExplode: document.getElementById("chk-explode"),
  chkBlink: document.getElementById("chk-blink"),
  chkIdle: document.getElementById("chk-idle"),
  chkBreath: document.getElementById("chk-breath"),
  chkPhysics: document.getElementById("chk-physics"),
  sliderZoom: document.getElementById("slider-zoom"),
  valZoom: document.getElementById("val-zoom"),
  settingSliders: document.getElementById("setting-sliders"),
  paramSliders: document.getElementById("param-sliders"),
  partsCount: document.getElementById("parts-count"),
  partsList: document.getElementById("parts-list"),
  btnPoke: document.getElementById("btn-poke"),
  btnResetPose: document.getElementById("btn-reset-pose"),
  btnClearPins: document.getElementById("btn-clear-pins"),
};

let viewer = null;
let toastTimer = null;
let currentAvatarKind = "layered_2d";
const paramControls = new Map();
const settingControls = new Map();

function showToast(msg, isError = false) {
  if (!els.toast) return;
  els.toast.textContent = msg;
  els.toast.classList.toggle("error", isError);
  els.toast.classList.remove("hidden");
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => {
    els.toast.classList.add("hidden");
  }, 3200);
}

function setActiveButton(container, attr, value) {
  for (const btn of container.querySelectorAll("button")) {
    btn.classList.toggle("active", btn.dataset[attr] === value);
  }
}

function buildButtonUI() {
  for (const item of EXPRESSIONS) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "btn";
    btn.textContent = item.label;
    btn.dataset.expr = item.id;
    if (item.id === "normal") btn.classList.add("active");
    btn.addEventListener("click", () => {
      if (!viewer) return;
      try {
        viewer.set_expression(item.id);
        setActiveButton(els.exprGrid, "expr", item.id);
        syncStateFromViewer();
      } catch (err) {
        showToast(String(err), true);
      }
    });
    els.exprGrid.appendChild(btn);
  }

  renderMotionButtons(false);

  for (const item of MODES) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "btn";
    btn.textContent = item.label;
    btn.dataset.mode = item.id;
    if (item.id === "follow") btn.classList.add("active");
    btn.addEventListener("click", () => {
      if (!viewer) return;
      try {
        viewer.set_mode(item.id);
        setActiveButton(els.modeGroup, "mode", item.id);
      } catch (err) {
        showToast(String(err), true);
      }
    });
    els.modeGroup.appendChild(btn);
  }

  for (const item of BACKGROUNDS) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "btn";
    btn.textContent = item.label;
    btn.dataset.bg = item.id;
    if (item.id === "transparent") btn.classList.add("active");
    btn.addEventListener("click", () => {
      if (!viewer) return;
      try {
        viewer.set_background(item.id);
        setActiveButton(els.bgGroup, "bg", item.id);
        els.stageWrap.classList.toggle("bg-checker", item.id === "transparent");
      } catch (err) {
        showToast(String(err), true);
      }
    });
    els.bgGroup.appendChild(btn);
  }

  for (const item of FRAMINGS) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "btn";
    btn.textContent = item.label;
    btn.dataset.framing = item.id;
    if (item.id === "bust") btn.classList.add("active");
    btn.addEventListener("click", () => {
      if (!viewer) return;
      try {
        if (item.id === "reset") {
          viewer.reset_camera();
        } else {
          viewer.set_camera_framing(item.id);
        }
        syncStateFromViewer();
      } catch (err) {
        showToast(String(err), true);
      }
    });
    els.framingGroup.appendChild(btn);
  }

  for (const item of SETTINGS) {
    const row = document.createElement("div");
    row.className = "slider-row";
    const head = document.createElement("div");
    head.className = "slider-head";
    const label = document.createElement("label");
    label.textContent = item.label;
    const val = document.createElement("span");
    val.className = "mono";
    val.textContent = item.def.toFixed(2);
    head.append(label, val);

    const input = document.createElement("input");
    input.type = "range";
    input.min = String(item.min);
    input.max = String(item.max);
    input.step = String(item.step);
    input.value = String(item.def);
    input.addEventListener("input", () => {
      const n = Number(input.value);
      val.textContent = n.toFixed(2);
      if (viewer) viewer.set_setting(item.key, n);
    });
    row.append(head, input);
    els.settingSliders.appendChild(row);
    settingControls.set(item.key, { row, input, val, def: item.def });
  }

  for (const item of PARAMS) {
    const row = document.createElement("div");
    row.className = "slider-row";

    const head = document.createElement("div");
    head.className = "slider-head";

    const labelWrap = document.createElement("span");
    labelWrap.className = "slider-label-wrap";
    const dot = document.createElement("span");
    dot.className = "pin-dot";
    dot.title = "Pinned";
    const label = document.createElement("label");
    label.textContent = item.label;
    const unpinBtn = document.createElement("button");
    unpinBtn.type = "button";
    unpinBtn.className = "unpin-btn";
    unpinBtn.title = "핀 해제";
    unpinBtn.textContent = "×";
    unpinBtn.addEventListener("click", () => {
      if (!viewer) return;
      viewer.clear_param_pin(item.key);
      row.classList.remove("pinned");
      input.value = String(item.def);
      val.textContent = item.def.toFixed(2);
    });
    labelWrap.append(dot, label, unpinBtn);

    const val = document.createElement("span");
    val.className = "mono";
    val.textContent = item.def.toFixed(2);

    head.append(labelWrap, val);

    const input = document.createElement("input");
    input.type = "range";
    input.min = String(item.min);
    input.max = String(item.max);
    input.step = String(item.step);
    input.value = String(item.def);

    input.addEventListener("input", () => {
      const n = Number(input.value);
      val.textContent = n.toFixed(2);
      row.classList.add("pinned");
      if (viewer) viewer.set_param_pin(item.key, n);
    });

    input.addEventListener("dblclick", () => {
      if (!viewer) return;
      viewer.clear_param_pin(item.key);
      row.classList.remove("pinned");
      input.value = String(item.def);
      val.textContent = item.def.toFixed(2);
    });

    row.append(head, input);
    els.paramSliders.appendChild(row);
    paramControls.set(item.key, { row, input, val, def: item.def });
  }
}

function bindControlEvents() {
  els.btnPoke.addEventListener("click", () => {
    if (viewer) viewer.trigger_click_hop();
  });

  els.btnResetPose.addEventListener("click", () => {
    if (!viewer) return;
    viewer.reset_pose();
    syncStateFromViewer();
  });

  els.btnClearPins.addEventListener("click", () => {
    if (!viewer) return;
    for (const [key, ctl] of paramControls.entries()) {
      viewer.clear_param_pin(key);
      ctl.row.classList.remove("pinned");
      ctl.input.value = String(ctl.def);
      ctl.val.textContent = ctl.def.toFixed(2);
    }
  });

  els.chkWire.addEventListener("change", () => {
    if (viewer) viewer.set_wire(els.chkWire.checked);
  });
  els.chkExplode.addEventListener("change", () => {
    if (viewer) viewer.set_explode(els.chkExplode.checked);
  });
  els.chkBlink.addEventListener("change", () => {
    if (viewer) viewer.set_auto("blink", els.chkBlink.checked);
  });
  els.chkIdle.addEventListener("change", () => {
    if (viewer) viewer.set_auto("idle", els.chkIdle.checked);
  });
  els.chkBreath.addEventListener("change", () => {
    if (viewer) viewer.set_auto("breath", els.chkBreath.checked);
  });
  els.chkPhysics.addEventListener("change", () => {
    if (viewer) viewer.set_auto("physics", els.chkPhysics.checked);
  });

  els.sliderZoom.addEventListener("input", () => {
    const z = Number(els.sliderZoom.value);
    els.valZoom.textContent = z.toFixed(2);
    if (viewer) viewer.set_zoom(z);
  });

  els.zipInput.addEventListener("change", async () => {
    const file = els.zipInput.files?.[0];
    if (file) {
      await loadZipFile(file);
    }
    els.zipInput.value = "";
  });
}

function bindCanvasEvents() {
  const canvas = els.canvas;
  let dragMode = null; // "pan" | "orbit" | null
  let lastX = 0;
  let lastY = 0;
  let movedWhileDown = false;

  canvas.addEventListener("contextmenu", (e) => e.preventDefault());

  canvas.addEventListener("pointerdown", (e) => {
    if (!viewer) return;
    movedWhileDown = false;
    lastX = e.clientX;
    lastY = e.clientY;
    if (e.button === 1 || e.button === 2 || e.shiftKey) {
      dragMode = "pan";
      canvas.setPointerCapture(e.pointerId);
    } else if (e.button === 0 && currentAvatarKind === "vrm_3d") {
      dragMode = "orbit";
      canvas.setPointerCapture(e.pointerId);
    }
  });

  canvas.addEventListener("pointermove", (e) => {
    if (!viewer) return;
    const rect = canvas.getBoundingClientRect();
    if (dragMode === "pan") {
      const dx = e.clientX - lastX;
      const dy = e.clientY - lastY;
      if (Math.abs(dx) + Math.abs(dy) > 2) movedWhileDown = true;
      lastX = e.clientX;
      lastY = e.clientY;
      viewer.add_pan(dx, dy);
      return;
    }
    if (dragMode === "orbit") {
      const dx = e.clientX - lastX;
      const dy = e.clientY - lastY;
      if (Math.abs(dx) + Math.abs(dy) > 2) movedWhileDown = true;
      lastX = e.clientX;
      lastY = e.clientY;
      if (movedWhileDown) {
        viewer.orbit_camera(-dx * 0.45, dy * 0.35);
      }
      return;
    }
    viewer.set_pointer(e.clientX - rect.left, e.clientY - rect.top);
  });

  canvas.addEventListener("pointerup", (e) => {
    if (!viewer) return;
    const prevMode = dragMode;
    dragMode = null;
    if (canvas.hasPointerCapture(e.pointerId)) {
      canvas.releasePointerCapture(e.pointerId);
    }
    if (prevMode === "pan") {
      return;
    }
    if (!movedWhileDown && e.button === 0) {
      viewer.trigger_click_hop();
    }
  });

  canvas.addEventListener("pointerleave", () => {
    if (viewer && !dragMode) viewer.clear_pointer();
  });

  canvas.addEventListener(
    "wheel",
    (e) => {
      if (!viewer) return;
      e.preventDefault();
      if (currentAvatarKind === "vrm_3d") {
        viewer.dolly_camera(e.deltaY < 0 ? 0.90 : 1.11);
        syncStateFromViewer();
      } else {
        const cur = Number(els.sliderZoom.value);
        const next = Math.min(3.0, Math.max(0.6, cur * (e.deltaY < 0 ? 1.08 : 0.925)));
        els.sliderZoom.value = next.toFixed(2);
        els.valZoom.textContent = next.toFixed(2);
        viewer.set_zoom(next);
      }
    },
    { passive: false }
  );

  canvas.addEventListener("dblclick", () => {
    if (!viewer) return;
    viewer.reset_camera();
    syncStateFromViewer();
  });
}

function bindDragAndDrop() {
  let dragDepth = 0;

  window.addEventListener("dragenter", (e) => {
    if (!e.dataTransfer?.types?.includes("Files")) return;
    e.preventDefault();
    dragDepth += 1;
    els.dropOverlay.classList.remove("hidden");
  });

  window.addEventListener("dragover", (e) => {
    if (!e.dataTransfer?.types?.includes("Files")) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = "copy";
  });

  window.addEventListener("dragleave", (e) => {
    if (!e.dataTransfer?.types?.includes("Files")) return;
    e.preventDefault();
    dragDepth = Math.max(0, dragDepth - 1);
    if (dragDepth === 0) {
      els.dropOverlay.classList.add("hidden");
    }
  });

  window.addEventListener("drop", async (e) => {
    e.preventDefault();
    dragDepth = 0;
    els.dropOverlay.classList.add("hidden");
    const file = Array.from(e.dataTransfer?.files || []).find((f) => {
      const lower = f.name.toLowerCase();
      return lower.endsWith(".zip") || lower.endsWith(".vrm");
    });
    if (!file) {
      showToast(".zip 또는 .vrm 캐릭터 파일을 드롭해 주세요.", true);
      return;
    }
    await loadZipFile(file);
  });
}

function renderPartsList(parts) {
  els.partsList.innerHTML = "";
  els.partsCount.textContent = String(parts.length);
  for (const part of parts) {
    const label = document.createElement("label");
    label.className = "part-item";
    label.title = `${part.id} (${part.role}, z=${part.z})`;
    const input = document.createElement("input");
    input.type = "checkbox";
    input.checked = Boolean(part.visible);
    input.addEventListener("change", () => {
      if (viewer) viewer.set_part_visible(part.id, input.checked);
    });
    const span = document.createElement("span");
    span.textContent = part.id;
    label.append(input, span);
    els.partsList.appendChild(label);
  }
}

function renderMotionButtons(is3d) {
  if (!els.motionGrid) return;
  els.motionGrid.innerHTML = "";
  const items = is3d ? [...SHARED_MOTIONS, ...VRM_MOTIONS] : SHARED_MOTIONS;
  for (const item of items) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "btn";
    btn.textContent = item.label;
    btn.dataset.motion = item.id;
    if (VRM_MOTIONS.some((m) => m.id === item.id)) {
      btn.classList.add("is-3d-only");
      btn.title = "VRM 3D only";
    }
    btn.addEventListener("click", () => {
      if (!viewer) return;
      try {
        viewer.trigger_motion(item.id);
        syncStateFromViewer();
      } catch (err) {
        showToast(String(err), true);
      }
    });
    els.motionGrid.appendChild(btn);
  }
}

function applyCharacterSummary(summary) {
  currentAvatarKind = summary.avatarKind || "layered_2d";
  const is3d = currentAvatarKind === "vrm_3d";
  els.emptyHint.classList.add("hidden");
  els.charPill.classList.remove("hidden");
  els.charName.textContent = summary.name || summary.slug;
  if (is3d) {
    const ver = summary.vrmVersion || "VRM";
    els.charMeta.textContent = `3D VRM · ${ver} · ${summary.parts.length} parts`;
  } else {
    els.charMeta.textContent = `2.5D · ${Math.round(summary.width)}×${Math.round(summary.height)} · ${summary.parts.length} parts`;
  }
  els.charIntro.textContent = summary.intro || "";
  if (els.framingWrap) {
    els.framingWrap.classList.toggle("hidden", !is3d);
  }
  if (els.hudBottom) {
    els.hudBottom.innerHTML = is3d
      ? "<span>좌드래그: 3D 회전</span><span>클릭: 점프</span><span>휠: 거리</span><span>우클릭/Shift+드래그: 이동</span><span>더블클릭: 리셋</span>"
      : "<span>클릭: 리액션 점프</span><span>휠: 줌</span><span>우클릭/Shift+드래그: 이동</span><span>더블클릭: 카메라 리셋</span>";
  }
  renderMotionButtons(is3d);
  renderPartsList(summary.parts || []);
  syncStateFromViewer();
}

function syncStateFromViewer() {
  if (!viewer) return;
  const st = JSON.parse(viewer.get_state_json());
  if (st.avatarKind) {
    currentAvatarKind = st.avatarKind;
  }
  setActiveButton(els.exprGrid, "expr", st.expr);
  setActiveButton(els.modeGroup, "mode", st.mode);
  setActiveButton(els.bgGroup, "bg", st.bg);
  if (st.framing && els.framingGroup) {
    setActiveButton(els.framingGroup, "framing", st.framing);
  }

  const talkBtn = els.motionGrid.querySelector('button[data-motion="talk"]');
  if (talkBtn) talkBtn.classList.toggle("active", Boolean(st.talking));

  els.chkWire.checked = Boolean(st.wire);
  els.chkExplode.checked = Boolean(st.explode);
  els.chkBlink.checked = Boolean(st.auto?.blink);
  els.chkIdle.checked = Boolean(st.auto?.idle);
  els.chkBreath.checked = Boolean(st.auto?.breath);
  els.chkPhysics.checked = Boolean(st.auto?.physics);

  const z = Number(st.zoom ?? 1.0);
  els.sliderZoom.value = z.toFixed(2);
  els.valZoom.textContent = z.toFixed(2);

  for (const [key, ctl] of settingControls.entries()) {
    const val = Number(st.settings?.[key] ?? ctl.def);
    ctl.input.value = String(val);
    ctl.val.textContent = val.toFixed(2);
  }

  const pins = st.pins || {};
  for (const [key, ctl] of paramControls.entries()) {
    if (Object.prototype.hasOwnProperty.call(pins, key)) {
      const val = Number(pins[key]);
      ctl.row.classList.add("pinned");
      ctl.input.value = String(val);
      ctl.val.textContent = val.toFixed(2);
    } else {
      ctl.row.classList.remove("pinned");
      ctl.input.value = String(ctl.def);
      ctl.val.textContent = ctl.def.toFixed(2);
    }
  }
}

async function loadZipBytes(name, arrayBuffer) {
  if (!viewer) return;
  try {
    const bytes = new Uint8Array(arrayBuffer);
    const json = viewer.load_avatar(name, bytes);
    const summary = JSON.parse(json);
    applyCharacterSummary(summary);
    setActiveButton(els.bundledList, "slug", summary.slug);
    showToast(`로드 완료: ${summary.name || summary.slug}`);
  } catch (err) {
    showToast(`캐릭터 로드 실패: ${err}`, true);
  }
}

async function loadZipFile(file) {
  const buf = await file.arrayBuffer();
  await loadZipBytes(file.name, buf);
}

async function loadBundledCharacters() {
  try {
    const resp = await fetch("./characters/index.json");
    if (!resp.ok) return;
    const list = await resp.json();
    if (!Array.isArray(list) || list.length === 0) return;

    els.bundledList.innerHTML = "";
    for (const entry of list) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "btn btn-sm char-chip";
      btn.dataset.slug = entry.slug;
      const badge = document.createElement("span");
      badge.className = entry.kind === "vrm_3d" ? "char-badge is-3d" : "char-badge";
      badge.textContent = entry.kind === "vrm_3d" ? "3D" : "2.5D";
      const text = document.createElement("span");
      text.textContent = entry.name || entry.slug;
      btn.append(badge, text);
      btn.addEventListener("click", async () => {
        const res = await fetch(`./characters/${entry.file}`);
        if (!res.ok) {
          showToast(`번들 파일 로드 실패: ${entry.file}`, true);
          return;
        }
        await loadZipBytes(entry.file, await res.arrayBuffer());
      });
      els.bundledList.appendChild(btn);
    }

    const defaultChar =
      list.find((entry) => entry.slug === "rs-homin-3d") ||
      list.find((entry) => entry.kind === "vrm_3d") ||
      list.find((entry) => entry.slug === "rs-homin") ||
      list[0];
    const defaultResp = await fetch(`./characters/${defaultChar.file}`);
    if (defaultResp.ok) {
      await loadZipBytes(defaultChar.file, await defaultResp.arrayBuffer());
    }
  } catch {
    // Bundled characters are optional; Drag & Drop always works without them.
  }
}

function syncCanvasSize() {
  const rect = els.stageWrap.getBoundingClientRect();
  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  const w = Math.max(1, Math.round(rect.width * dpr));
  const h = Math.max(1, Math.round(rect.height * dpr));
  if (els.canvas.width !== w || els.canvas.height !== h) {
    els.canvas.width = w;
    els.canvas.height = h;
  }
  if (viewer) {
    viewer.resize(w, h, dpr);
  }
}

async function main() {
  buildButtonUI();
  bindControlEvents();
  bindCanvasEvents();
  bindDragAndDrop();
  syncCanvasSize();

  try {
    await init();
    viewer = await RavatarViewer.create(els.canvas);
    els.backendBadge.textContent = viewer.backend_name();
    els.backendBadge.classList.add("ok");
    syncCanvasSize();
  } catch (err) {
    els.backendBadge.textContent = "GPU Unavailable";
    showToast(`초기화 실패: ${err}`, true);
    return;
  }

  window.addEventListener("resize", syncCanvasSize);
  await loadBundledCharacters();

  let lastMs = performance.now();
  function frame(nowMs) {
    const dt = Math.min((nowMs - lastMs) / 1000, 0.05);
    lastMs = nowMs;
    try {
      viewer.step_and_render(dt);
    } catch (err) {
      showToast(`렌더 오류: ${err}`, true);
      return;
    }
    requestAnimationFrame(frame);
  }
  requestAnimationFrame(frame);
}

main();
