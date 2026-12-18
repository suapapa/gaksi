#!/usr/bin/env python3
"""
Generalized high-likeness texture synthesizer & glTF/VRM binary compactor
for `skills/ravatar-vrm/`.

Modes:
  1) Synthesize UV textures from `character_spec.json` + CC0 Base Kit (+ optional Ravatar 2.5D parts):
       python3 synthesize_textures.py --spec work/spec.json --base-kit ~/.cache/ravatar-vrm/base-kit --out work/textures
  2) Compact exported VRM 1.0 binary (strip Blender's orphaned morph accessors/bufferViews + JPEG opaque textures):
       python3 synthesize_textures.py --optimize raw.vrm avatar.vrm
"""
import argparse
import io
import json
import math
import struct
from pathlib import Path
import numpy as np
from PIL import Image, ImageDraw, ImageFilter


def hex_to_rgb(hex_str: str, fallback=(252, 222, 194)) -> np.ndarray:
    s = (hex_str or "").strip().lstrip("#")
    if len(s) == 6:
        try:
            return np.array([int(s[0:2], 16), int(s[2:4], 16), int(s[4:6], 16)], dtype=np.float32)
        except ValueError:
            pass
    return np.array(fallback, dtype=np.float32)


def load_rgba(path: Path) -> Image.Image:
    return Image.open(path).convert("RGBA")


def extract_glb_images(glb_path: Path, out_dir: Path) -> list[Path]:
    """Extracts embedded images from a GLB/VRM once into `out_dir`."""
    marker = out_dir / ".extracted"
    if marker.is_file():
        return sorted(out_dir.glob("*.png"))
    out_dir.mkdir(parents=True, exist_ok=True)
    data = glb_path.read_bytes()
    off = 12
    j = None
    blob = b""
    while off < len(data):
        clen, ctype = struct.unpack("<II", data[off : off + 8])
        chunk = data[off + 8 : off + 8 + clen]
        off += 8 + clen
        if ctype == 0x4E4F534A:
            j = json.loads(chunk.decode("utf-8"))
        elif ctype == 0x004E4942:
            blob = chunk
    bvs = j.get("bufferViews", [])
    written = []
    for idx, img in enumerate(j.get("images", [])):
        if "bufferView" not in img:
            continue
        bv = bvs[img["bufferView"]]
        raw = blob[bv.get("byteOffset", 0) : bv.get("byteOffset", 0) + bv["byteLength"]]
        safe = "".join(c if c.isalnum() or c in "-_" else "_" for c in (img.get("name") or f"img_{idx}"))
        out_p = out_dir / f"{idx:02d}_{safe}.png"
        Image.open(io.BytesIO(raw)).convert("RGBA").save(out_p)
        written.append(out_p)
    marker.write_text("ok\n", encoding="utf-8")
    return written


def find_tex(tex_dir: Path, substr: str) -> Path:
    pat = substr[:-4] if substr.lower().endswith(".png") else substr
    matches = [p for p in sorted(tex_dir.glob(f"*{pat}*.png")) if not p.name.endswith(("_nml.png", "_out.png", "_spe.png"))]
    if not matches:
        matches = sorted(tex_dir.glob(f"*{pat}*.png"))
    if not matches:
        raise FileNotFoundError(f"Missing base texture matching '*{substr}*' in {tex_dir}")
    return matches[0]


def sample_skin_rgb(spec: dict, parts_dir: Path | None) -> np.ndarray:
    if parts_dir and (parts_dir / "head_base.webp").is_file():
        hb = np.array(load_rgba(parts_dir / "head_base.webp"), dtype=np.float32)
        h, w = hb.shape[:2]
        patch = hb[int(h * 0.35) : int(h * 0.55), int(w * 0.38) : int(w * 0.62)]
        mask = patch[..., 3] > 230
        if mask.any():
            return np.median(patch[mask, :3], axis=0)
    return hex_to_rgb(spec.get("palette", {}).get("skin", "#FEDEC2"), (254, 222, 194))


def smooth_erase_rect(arr: np.ndarray, u0: float, u1: float, v0: float, v1: float, pad: float = 0.015):
    """Replaces painted features in [u0..u1, v0..v1] smoothly with surrounding skin color."""
    h, w = arr.shape[:2]
    x0, x1 = int(w * u0), int(w * u1)
    y0, y1 = int(h * v0), int(h * v1)
    px0, px1 = max(0, int(w * (u0 - pad))), min(w, int(w * (u1 + pad)))
    py0, py1 = max(0, int(h * (v0 - pad))), min(h, int(h * (v1 + pad)))

    ring = np.ones((py1 - py0, px1 - px0), dtype=bool)
    ring[y0 - py0 : y1 - py0, x0 - px0 : x1 - px0] = False
    border_px = arr[py0:py1, px0:px1, :3][ring]
    fill_col = np.median(border_px, axis=0)

    yy, xx = np.mgrid[py0:py1, px0:px1]
    cx, cy = 0.5 * (x0 + x1), 0.5 * (y0 + y1)
    rx, ry = max(1.0, 0.5 * (x1 - x0)), max(1.0, 0.5 * (y1 - y0))
    dist = np.maximum(np.abs(xx - cx) / rx, np.abs(yy - cy) / ry)
    # 1.0 inside core box, smooth cosine taper to 0.0 across outer pad
    alpha = np.clip(1.0 - (dist - 0.85) / 0.45, 0.0, 1.0)
    alpha = alpha * alpha * (3.0 - 2.0 * alpha)
    arr[py0:py1, px0:px1, :3] = (
        arr[py0:py1, px0:px1, :3] * (1.0 - alpha[..., None]) + fill_col[None, None, :] * alpha[..., None]
    )


def make_face_skin(spec: dict, shino_tex: Path, parts_dir: Path | None) -> Image.Image:
    """Synthesizes clean high-likeness anime face skin with real lips, double eyelids, soft nose & blush."""
    base = load_rgba(find_tex(shino_tex, "Face_00.png"))
    w, h = base.size
    arr = np.array(base, dtype=np.float32)

    target_skin = sample_skin_rgb(spec, parts_dir)
    src_skin = np.median(arr[int(h * 0.25) : int(h * 0.35), int(w * 0.44) : int(w * 0.56), :3], axis=(0, 1))
    delta = arr[..., :3] - src_skin[None, None, :]
    matched = np.clip(target_skin[None, None, :] + delta * np.array([0.72, 0.76, 0.78]), 0, 255)

    # 1) Erase Shino's old painted features: angry inner-brow V-creases, harsh black nose slit, flat mouth + white dot, cool cheek smudge
    smooth_erase_rect(matched, 0.350, 0.465, 0.455, 0.505, pad=0.018)
    smooth_erase_rect(matched, 0.535, 0.650, 0.455, 0.505, pad=0.018)
    smooth_erase_rect(matched, 0.478, 0.522, 0.620, 0.700, pad=0.022)
    smooth_erase_rect(matched, 0.425, 0.575, 0.725, 0.790, pad=0.022)
    smooth_erase_rect(matched, 0.195, 0.415, 0.620, 0.745, pad=0.025)
    smooth_erase_rect(matched, 0.585, 0.805, 0.620, 0.745, pad=0.025)

    out = Image.fromarray(np.dstack([matched.astype(np.uint8), np.full((h, w), 255, dtype=np.uint8)]), "RGBA")
    pal = spec.get("palette", {})
    face_cfg = spec.get("face", {})
    blush_rgb = hex_to_rgb(pal.get("blush", "#F49482"), (244, 148, 130)).astype(int)
    lip_rgb = hex_to_rgb(pal.get("lip", "#E8826E"), (232, 130, 110)).astype(int)

    # 2) Soft warm cheek blush (fill transparent background with blush RGB so GaussianBlur never bleeds black halos!)
    br, bg_c, bb = int(blush_rgb[0]), int(blush_rgb[1]), int(blush_rgb[2])
    blush = Image.new("RGBA", (w, h), (br, bg_c, bb, 0))
    bdraw = ImageDraw.Draw(blush)
    for cx_f in (0.302, 0.698):
        cx, cy = int(cx_f * w), int(0.682 * h)
        rx, ry = int(0.085 * w), int(0.044 * h)
        bdraw.ellipse([cx - rx, cy - ry, cx + rx, cy + ry], fill=(br, bg_c, bb, 82))
    blush = blush.filter(ImageFilter.GaussianBlur(radius=w * 0.024))
    out = Image.alpha_composite(out, blush)

    # Delicate warm peach blush hatch lines + specular cheek gloss (each on its own matching-RGB alpha=0 canvas)
    hatch = Image.new("RGBA", (w, h), (br, max(0, bg_c - 16), max(0, bb - 16), 0))
    hdraw = ImageDraw.Draw(hatch)
    gloss = Image.new("RGBA", (w, h), (255, 248, 242, 0))
    gdraw = ImageDraw.Draw(gloss)
    for cx_f, sgn in ((0.302, -1), (0.698, 1)):
        cx, cy = int(cx_f * w), int(0.680 * h)
        for dx in (-18, -6, 6, 18):
            hdraw.line([cx + dx - 3, cy + 6, cx + dx + 3, cy - 6], fill=(br, max(0, bg_c - 16), max(0, bb - 16), 55), width=2)
        hx = cx + sgn * int(0.024 * w)
        hy = cy - int(0.016 * h)
        gdraw.ellipse([hx - 5, hy - 3, hx + 5, hy + 3], fill=(255, 248, 242, 130))
    out = Image.alpha_composite(out, hatch.filter(ImageFilter.GaussianBlur(radius=1.2)))
    out = Image.alpha_composite(out, gloss.filter(ImageFilter.GaussianBlur(radius=1.5)))

    # 3) Double-eyelid crease lines cleanly above eye sockets (warm terracotta-brown, zero dark halo)
    if face_cfg.get("doubleEyelid", True):
        cr_col = (146, 86, 66)
        crease = Image.new("RGBA", (w, h), (*cr_col, 0))
        cdraw = ImageDraw.Draw(crease)
        for (u_lo, u_hi) in ((0.270, 0.438), (0.562, 0.730)):
            pts = []
            for k in range(13):
                t = k / 12.0
                uu = u_lo + (u_hi - u_lo) * t
                vv = 0.475 - 0.014 * math.sin(t * math.pi)
                pts.append((int(uu * w), int(vv * h)))
            cdraw.line(pts, fill=(*cr_col, 175), width=max(2, w // 360), joint="curve")
        out = Image.alpha_composite(out, crease.filter(ImageFilter.GaussianBlur(radius=1.0)))

    # 4) Subtle warm nose shadow + soft nose bridge highlight
    nose_intensity = float(face_cfg.get("noseIntensity", 0.28))
    if nose_intensity > 0.02:
        nx, ny = int(0.500 * w), int(0.665 * h)
        n_sh = Image.new("RGBA", (w, h), (212, 148, 120, 0))
        ImageDraw.Draw(n_sh).ellipse([nx - 4, ny - 8, nx + 6, ny + 7], fill=(212, 148, 120, int(115 * nose_intensity)))
        out = Image.alpha_composite(out, n_sh.filter(ImageFilter.GaussianBlur(radius=2.2)))
        n_hi = Image.new("RGBA", (w, h), (255, 246, 238, 0))
        ImageDraw.Draw(n_hi).ellipse([nx - 3, ny - 6, nx + 1, ny + 2], fill=(255, 246, 238, int(130 * nose_intensity)))
        out = Image.alpha_composite(out, n_hi.filter(ImageFilter.GaussianBlur(radius=1.5)))

    # 5) Real smiling coral lips: directly warp `parts/mouth_closed.webp` onto exact lip UV band (u=0.500, v=0.755)
    mouth_part = (parts_dir / "mouth_closed.webp") if parts_dir else None
    if mouth_part and mouth_part.is_file():
        m_im = load_rgba(mouth_part)
        ma = np.array(m_im)
        ys, xs = np.where(ma[..., 3] > 20)
        if len(xs):
            crop = m_im.crop((int(xs.min()), int(ys.min()), int(xs.max() + 1), int(ys.max() + 1)))
            mw_t = int(round(w * 0.132))
            mh_t = max(12, int(round(mw_t * crop.height / max(1, crop.width) * 0.88)))
            m_rs = crop.resize((mw_t, mh_t), Image.Resampling.LANCZOS)
            mx = int(round(0.500 * w - mw_t / 2))
            my = int(round(0.756 * h - mh_t * 0.42))
            out.alpha_composite(m_rs, (mx, my))
    else:
        lip_layer = Image.new("RGBA", (w, h), (0, 0, 0, 0))
        ld = ImageDraw.Draw(lip_layer)
        mx, my = int(0.500 * w), int(0.755 * h)
        lw = int(0.060 * w)
        # Soft coral lower & upper lip blush
        ld.ellipse([mx - lw, my - 10, mx + lw, my + 18], fill=(int(lip_rgb[0]), int(lip_rgb[1]), int(lip_rgb[2]), 135))
        lip_layer = lip_layer.filter(ImageFilter.GaussianBlur(radius=4.0))
        out = Image.alpha_composite(out, lip_layer)
        ld2 = ImageDraw.Draw(out)
        smile_lift = int(8 * float(face_cfg.get("mouthSmile", 0.5)))
        pts = [
            (mx - lw, my - smile_lift),
            (mx - lw // 2, my + 1),
            (mx, my + 4),
            (mx + lw // 2, my + 1),
            (mx + lw, my - smile_lift),
        ]
        ld2.line(pts, fill=(148, 62, 54, 210), width=max(2, w // 360), joint="curve")

    return out.resize((1024, 1024), Image.Resampling.LANCZOS)


def make_face_brow(spec: dict, parts_dir: Path | None) -> Image.Image:
    """Directly warps real Ravatar 2D `parts/brows.webp` into Shino's exact brow UV strips."""
    W, H = 512, 128
    out = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    brow_part = (parts_dir / "brows.webp") if parts_dir else None
    thick_scale = float(spec.get("face", {}).get("browThickness", 1.25))

    if brow_part and brow_part.is_file():
        src = load_rgba(brow_part)
        arr = np.array(src)
        sw = src.width
        # Shino Brow L: u=[0.072..0.411], R: u=[0.588..0.927], v=[0.461..0.629] (1:1 orientation!)
        boxes = [
            (slice(0, sw // 2), 0, 0.068, 0.422),
            (slice(sw // 2, sw), sw // 2, 0.578, 0.932),
        ]
        for sl, ox, u0, u1 in boxes:
            ys, xs = np.where(arr[:, sl, 3] > 20)
            if len(xs) == 0:
                continue
            crop = src.crop((int(xs.min() + ox), int(ys.min()), int(xs.max() + ox + 1), int(ys.max() + 1)))
            tw = int(round((u1 - u0) * W))
            th = max(14, min(int(H * 0.42), int(round(H * 0.24 * thick_scale))))
            rs = crop.resize((tw, th), Image.Resampling.LANCZOS)
            px = int(round(u0 * W))
            py = int(round(0.54 * H - th * 0.5))
            out.alpha_composite(rs, (px, py))
        return out

    # Procedural feathered Korean arched brows for Path A
    brow_rgb = hex_to_rgb(spec.get("palette", {}).get("brow", "#4C3227"), (76, 50, 39)).astype(int)
    d = ImageDraw.Draw(out)
    for (u0, u1, inner_right) in ((0.075, 0.415, True), (0.585, 0.925, False)):
        pts = []
        for k in range(15):
            t = k / 14.0
            x = int((u0 + (u1 - u0) * t) * W)
            arch = math.sin(t * math.pi)
            y = int((0.58 - 0.12 * arch) * H)
            pts.append((x, y))
        w_px = max(6, int(round(9 * thick_scale)))
        d.line(pts, fill=(int(brow_rgb[0]), int(brow_rgb[1]), int(brow_rgb[2]), 235), width=w_px, joint="curve")
    return out.filter(ImageFilter.GaussianBlur(radius=0.8))


def make_face_eyeline(spec: dict) -> Image.Image:
    """Paints sleek curved dark-espresso winged eyeliner matching Korean semi-anime eyes."""
    W, H = 512, 128
    out = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    d = ImageDraw.Draw(out)
    col = hex_to_rgb(spec.get("palette", {}).get("eyelash", "#2B1812"), (43, 24, 18)).astype(int)
    c_main = (int(col[0]), int(col[1]), int(col[2]), 252)
    c_soft = (int(min(255, col[0] + 38)), int(min(255, col[1] + 22)), int(min(255, col[2] + 16)), 185)

    # Left eye outer=0.08 -> inner=0.47; Right eye inner=0.53 -> outer=0.92
    for side in (-1, 1):
        pts_top = []
        pts_bot = []
        for k in range(21):
            t = k / 20.0  # 0 = outer corner, 1 = inner corner
            u = (0.078 + 0.398 * t) if side == -1 else (0.922 - 0.398 * t)
            # Thickest along upper-outer arch (t ~ 0.25..0.55), sleek taper toward inner corner
            thick = (0.175 * math.sin(min(1.0, t * 1.15) * math.pi) + 0.055 * (1.0 - t))
            wing_lift = 0.048 * max(0.0, 1.0 - t / 0.24) ** 2
            y_base = 0.495 - wing_lift
            pts_top.append((u * W, (y_base - thick) * H))
            pts_bot.append((u * W, (y_base + 0.020 * (1.0 - 0.4 * t)) * H))
        poly = pts_top + list(reversed(pts_bot))
        d.polygon(poly, fill=c_main)

        # Delicate soft winged tip extending outward at outer corner
        u_out = 0.078 if side == -1 else 0.922
        u_tip = 0.044 if side == -1 else 0.956
        d.polygon(
            [
                (u_out * W, 0.39 * H),
                (u_tip * W, 0.34 * H),
                (u_out * W, 0.48 * H),
            ],
            fill=c_main,
        )
        # Subtle warm brown lower-outer corner shadow accent
        u_lo0 = 0.095 if side == -1 else 0.905
        u_lo1 = 0.210 if side == -1 else 0.790
        d.line([(u_lo0 * W, 0.53 * H), (u_lo1 * W, 0.56 * H)], fill=c_soft, width=3)

    return out.filter(ImageFilter.GaussianBlur(radius=0.6))


def make_face_eyelash(spec: dict) -> Image.Image:
    """Replaces jagged Shino full-lid thorns with sleek delicate outer corner lash flicks."""
    W, H = 512, 128
    out = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    d = ImageDraw.Draw(out)
    col = hex_to_rgb(spec.get("palette", {}).get("eyelash", "#2B1812"), (43, 24, 18)).astype(int)
    c_lash = (int(col[0]), int(col[1]), int(col[2]), 240)

    # 3 dainty curved outer lashes per eye matching parts/eye_white.webp
    for side in (-1, 1):
        flicks = [
            (0.088, 0.048, 0.46, 0.26, 5),
            (0.145, 0.098, 0.45, 0.22, 4),
            (0.215, 0.175, 0.45, 0.28, 3),
        ]
        for u_b, u_t, v_b, v_t, w_px in flicks:
            xb = (u_b if side == -1 else 1.0 - u_b) * W
            xt = (u_t if side == -1 else 1.0 - u_t) * W
            d.polygon(
                [(xb - w_px * 0.6, v_b * H), (xb + w_px * 0.6, v_b * H), (xt, v_t * H)],
                fill=c_lash,
            )
    return out.filter(ImageFilter.GaussianBlur(radius=0.5))


def make_eye_iris(spec: dict, parts_dir: Path | None) -> Image.Image:
    """Warps real `parts/iris.webp` or synthesizes luminous dual-catchlight anime iris."""
    W, H = 512, 256
    pal = spec.get("palette", {})
    top_col = hex_to_rgb(pal.get("irisTop", "#3B2218"), (59, 34, 24))
    bot_col = hex_to_rgb(pal.get("irisBottom", "#C98552"), (201, 133, 82))
    limbal = tuple(np.clip(top_col * 0.72, 12, 255).astype(int).tolist()) + (255,)
    out = Image.new("RGBA", (W, H), limbal)

    iris_part = (parts_dir / "iris.webp") if parts_dir else None
    if iris_part and iris_part.is_file():
        iris_src = load_rgba(iris_part)
        iw = iris_src.width
        ia = np.array(iris_src)
        halves = [
            (slice(0, iw // 2), 0, 0.2505, 0.4925),
            (slice(iw // 2, iw), iw // 2, 0.7495, 0.4925),
        ]
        for sl, off_x, cu, cv in halves:
            ys, xs = np.where(ia[:, sl, 3] > 25)
            if len(xs) == 0:
                continue
            crop = iris_src.crop((int(xs.min() + off_x), int(ys.min()), int(xs.max() + off_x + 1), int(ys.max() + 1)))
            bg = Image.new("RGBA", crop.size, limbal)
            flat = Image.alpha_composite(bg, crop)
            tw = int(round(0.240 * W))
            th = int(round(0.535 * H))
            resized = flat.resize((tw, th), Image.Resampling.LANCZOS)
            rarr = np.array(resized, dtype=np.float32)
            rarr[..., :3] = np.clip(rarr[..., :3] * np.array([1.15, 1.10, 1.04]) + 6.0, 0, 255)
            resized = Image.fromarray(rarr.astype(np.uint8), "RGBA")
            out.paste(resized, (int(round(cu * W - tw / 2)), int(round(cv * H - th / 2))))
        return out

    # Procedural multi-layer anime iris for Path A
    yy, xx = np.mgrid[0:H, 0:W]
    arr = np.array(out, dtype=np.float32)
    for cu in (0.2505, 0.7495):
        cx, cy = cu * W, 0.4925 * H
        rx, ry = 0.118 * W, 0.262 * H
        dx, dy = (xx - cx) / rx, (yy - cy) / ry
        r = np.hypot(dx, dy)
        inside = r <= 1.0
        v_grad = np.clip((dy + 1.0) * 0.5, 0.0, 1.0)
        # Smooth luminous lower crescent glow + dark top upper iris shadow
        col = top_col[None, None, :] * (1.0 - v_grad[..., None] ** 1.4) + bot_col[None, None, :] * (v_grad[..., None] ** 1.4)
        # Dark outer limbal ring
        rim = np.clip((r - 0.80) / 0.20, 0.0, 1.0)[..., None]
        col = col * (1.0 - 0.55 * rim) + (top_col * 0.6)[None, None, :] * (0.55 * rim)
        # Central dark pupil
        pupil = r < 0.34
        col[pupil] = top_col * 0.45
        arr[inside, :3] = col[inside]
    out = Image.fromarray(np.clip(arr, 0, 255).astype(np.uint8), "RGBA")
    d = ImageDraw.Draw(out)
    for cu in (0.2505, 0.7495):
        cx, cy = int(cu * W), int(0.4925 * H)
        d.ellipse([cx - 24, cy - 30, cx - 2, cy - 8], fill=(255, 255, 255, 248))
        d.ellipse([cx + 8, cy + 12, cx + 20, cy + 24], fill=(255, 250, 245, 215))
    return out


def make_eye_white(shino_tex: Path) -> Image.Image:
    src = load_rgba(find_tex(shino_tex, "EyeWhite_00")).resize((512, 256), Image.Resampling.LANCZOS)
    arr = np.array(src, dtype=np.float32)
    luma = (arr[..., 0] * 0.299 + arr[..., 1] * 0.587 + arr[..., 2] * 0.114) / 255.0
    bright = np.clip(0.85 + 0.15 * luma, 0.0, 1.0)
    rgb = np.stack([bright * 255.0, bright * 252.0, bright * 250.0], axis=-1)
    a = np.full((256, 512, 1), 255, dtype=np.uint8)
    return Image.fromarray(np.concatenate([np.clip(rgb, 0, 255).astype(np.uint8), a], axis=-1), "RGBA")


def make_body_skin(spec: dict, shino_tex: Path, parts_dir: Path | None) -> Image.Image:
    """Color-matches body skin seamlessly to face skin (warm hands, seamless legs, white crew socks)."""
    base = load_rgba(find_tex(shino_tex, "Body_00.png"))
    bw, bh = base.size
    arr = np.array(base, dtype=np.float32)
    target_skin = sample_skin_rgb(spec, parts_dir)

    src_neck = np.median(arr[int(bh * 0.05) : int(bh * 0.11), int(bw * 0.47) : int(bw * 0.53), :3], axis=(0, 1))
    luma = arr[..., 0] * 0.299 + arr[..., 1] * 0.587 + arr[..., 2] * 0.114
    yy, xx = np.mgrid[0:bh, 0:bw]
    in_leg_panel = (xx < int(bw * 0.24)) | (xx > int(bw * 0.76))

    delta = arr[..., :3] - src_neck[None, None, :]
    matched = np.clip(target_skin[None, None, :] + delta * np.array([0.55, 0.58, 0.60]), 0, 255)

    is_white_or_clear = (arr[..., 3] < 200) | ((arr[..., 0] > 238) & (arr[..., 1] > 238) & (arr[..., 2] > 238))
    matched[is_white_or_clear] = target_skin * np.array([0.985, 0.975, 0.970])

    # Seamless bare legs replacing Shino's thigh-high stockings
    thigh_ref = np.median(matched[int(bh * 0.70) : int(bh * 0.750), 40:190], axis=(0, 1))
    calf_skin_zone = in_leg_panel & (yy >= int(bh * 0.754)) & (yy <= int(bh * 0.935)) & (luma < 205.0)
    matched[calf_skin_zone] = thigh_ref
    seam_y0, seam_y1 = int(bh * 0.742), int(bh * 0.762)
    seam_band = in_leg_panel & (yy >= seam_y0) & (yy <= seam_y1)
    w_seam = np.clip((yy - seam_y0) / max(1.0, float(seam_y1 - seam_y0)), 0.0, 1.0)[..., None]
    matched[seam_band] = (matched * (1.0 - w_seam) + thigh_ref * w_seam)[seam_band]

    socks_style = spec.get("outfit", {}).get("socks", "white_crew")
    sock_col = np.array([244.0, 246.0, 250.0]) if socks_style == "white_crew" else np.array([46.0, 50.0, 58.0])
    if socks_style != "none":
        sock_leg = in_leg_panel & (yy > int(bh * 0.935))
        matched[sock_leg] = sock_col
        dark_socks = (~in_leg_panel) & (yy > int(bh * 0.60)) & (yy < int(bh * 0.87)) & (luma < 225.0)
        matched[dark_socks] = sock_col
    else:
        matched[in_leg_panel & (yy > int(bh * 0.935))] = thigh_ref

    is_shorts = (~in_leg_panel) & (yy > int(bh * 0.55)) & (yy < int(bh * 0.69)) & (arr[..., 2] > arr[..., 0] + 8)
    matched[is_shorts] = np.array([236.0, 239.0, 245.0])

    out = Image.fromarray(np.dstack([np.clip(matched, 0, 255).astype(np.uint8), np.full((bh, bw), 255, dtype=np.uint8)]), "RGBA")
    return out.resize((1024, 1024), Image.Resampling.LANCZOS)


def make_hair_strand(spec: dict) -> Image.Image:
    """Synthesizes painterly anime hair fiber + glossy angel-ring highlight strip (v=0 root -> v=1 tip)."""
    W, H = 512, 512
    pal = spec.get("palette", {})
    base_col = hex_to_rgb(pal.get("hairBase", "#4E3A32"), (78, 58, 50))
    dark_col = hex_to_rgb(pal.get("hairShade", "#311F19"), (49, 31, 25))
    hi_col = hex_to_rgb(pal.get("hairHighlight", "#9E725E"), (158, 114, 94))

    yy, xx = np.mgrid[0:H, 0:W]
    u = xx / float(W - 1)
    v = yy / float(H - 1)

    # Multi-frequency vertical strand fibers + subtle painted clump shadows along edges
    rng = np.random.default_rng(42)
    f_coarse = np.interp(u, np.linspace(0, 1, 24), rng.uniform(0.0, 1.0, 24))
    f_mid = np.interp(u, np.linspace(0, 1, 72), rng.uniform(0.0, 1.0, 72))
    f_fine = np.interp(u, np.linspace(0, 1, 220), rng.uniform(0.0, 1.0, 220))
    # Add 3 distinct anime painted lock dark grooves across ribbon width
    grooves = (
        np.exp(-((u - 0.04) / 0.035) ** 2)
        + np.exp(-((u - 0.96) / 0.035) ** 2)
        + 0.45 * np.exp(-((u - 0.34) / 0.025) ** 2)
        + 0.45 * np.exp(-((u - 0.67) / 0.025) ** 2)
    )
    fibers = np.clip(0.45 * f_coarse + 0.35 * f_mid + 0.20 * f_fine - 0.42 * grooves, 0.0, 1.0)

    # Subtle crown root shading & tip deepening
    root_dark = np.exp(-v / 0.11) * 0.22
    tip_dark = np.clip((v - 0.74) / 0.26, 0.0, 1.0) * 0.26

    # Crisp anime zigzag glossy angel-ring highlight around v ~ 0.28..0.38
    zigzag = 0.035 * np.sin(u * 2.0 * math.pi * 3.0) + 0.018 * np.cos(u * 2.0 * math.pi * 7.0)
    halo_main = np.exp(-((v - (0.31 + zigzag)) / 0.055) ** 2) * (0.35 + 0.65 * fibers)
    halo_sub = np.exp(-((v - (0.43 + zigzag * 0.6)) / 0.032) ** 2) * (0.25 + 0.75 * f_mid) * 0.42
    halo = np.clip(halo_main + halo_sub, 0.0, 1.0)

    t = np.clip(0.32 + 0.68 * fibers - root_dark - tip_dark, 0.0, 1.0)
    rgb = dark_col[None, None, :] * (1.0 - t[..., None]) + base_col[None, None, :] * t[..., None]
    rgb = rgb * (1.0 - 0.68 * halo[..., None]) + hi_col[None, None, :] * (0.68 * halo[..., None])
    return Image.fromarray(np.dstack([np.clip(rgb, 0, 255).astype(np.uint8), np.full((H, W), 255, dtype=np.uint8)]), "RGBA")


def make_hair_scalp(spec: dict) -> Image.Image:
    pal = spec.get("palette", {})
    base_col = hex_to_rgb(pal.get("hairBase", "#4E3A32"), (78, 58, 50))
    dark_col = hex_to_rgb(pal.get("hairShade", "#311F19"), (49, 31, 25))
    W, H = 256, 256
    yy, xx = np.mgrid[0:H, 0:W]
    r = np.hypot((xx - W * 0.5) / (W * 0.5), (yy - H * 0.5) / (H * 0.5))
    t = np.clip(1.0 - r * 0.65, 0.25, 1.0)
    rgb = dark_col[None, None, :] * (1.0 - t[..., None]) + base_col[None, None, :] * t[..., None]
    return Image.fromarray(np.dstack([np.clip(rgb, 0, 255).astype(np.uint8), np.full((H, W), 255, dtype=np.uint8)]), "RGBA")


def extract_clean_chip_graphic(parts_dir: Path | None, accent_rgb: np.ndarray) -> Image.Image | None:
    """Extracts crisp sky-blue </> microchip graphic from `parts/body.webp`, masking upper-right stray dash."""
    if not parts_dir or not (parts_dir / "body.webp").is_file():
        return None
    body = load_rgba(parts_dir / "body.webp")
    w, h = body.size
    crop = body.crop((int(w * 0.335), int(h * 0.295), int(w * 0.660), int(h * 0.580)))
    ca = np.array(crop, dtype=np.float32)
    ch, cw = ca.shape[:2]
    # Mask out upper-right stray glitch bar (rx > 0.76, ry < 0.31)
    yy, xx = np.mgrid[0:ch, 0:cw]
    stray_mask = (xx > int(cw * 0.76)) & (yy < int(ch * 0.31))

    cream = np.array([241.0, 233.0, 217.0])
    dist_cream = np.linalg.norm(ca[..., :3] - cream[None, None, :], axis=-1)
    blue_excess = (ca[..., 2] - ca[..., 0]) + 0.5 * (ca[..., 1] - ca[..., 0])
    # Also exclude outer blue hoodie fabric edges (very dark blue near left/right crop border)
    not_hoodie_edge = (xx > int(cw * 0.03)) & (xx < int(cw * 0.97)) & (ca[..., 0] > 55.0)
    alpha = np.where(
        (ca[..., 3] > 180) & (blue_excess > 18.0) & (dist_cream > 18.0) & not_hoodie_edge & (~stray_mask),
        np.clip((blue_excess - 14.0) * 6.5, 0, 255),
        0,
    )
    out = np.zeros_like(ca, dtype=np.uint8)
    out[..., 0] = int(accent_rgb[0])
    out[..., 1] = int(accent_rgb[1])
    out[..., 2] = int(accent_rgb[2])
    out[..., 3] = alpha.astype(np.uint8)
    chip_im = Image.fromarray(out, "RGBA")
    ys, xs = np.where(np.array(chip_im)[..., 3] > 25)
    if len(xs) == 0:
        return None
    return chip_im.crop((int(xs.min()), int(ys.min()), int(xs.max() + 1), int(ys.max() + 1)))


def make_inner_tee(spec: dict, parts_dir: Path | None) -> Image.Image:
    """Planar-UV inner crew-neck T-shirt texture with clean fabric shading & centered </> chip graphic."""
    S = 512
    pal = spec.get("palette", {})
    tee_col = hex_to_rgb(pal.get("topInner", "#F3EBDC"), (243, 235, 220))
    shade_col = tee_col * np.array([0.87, 0.85, 0.82])
    accent_rgb = hex_to_rgb(pal.get("accent", "#54ACE4"), (84, 172, 228))

    yy, xx = np.mgrid[0:S, 0:S]
    u = xx / float(S - 1)
    v = yy / float(S - 1)
    # Soft natural anime shirt shading (gentle side shadowing & subtle waist fold)
    side_shade = np.clip((np.abs(u - 0.5) - 0.28) / 0.22, 0.0, 1.0) ** 1.5 * 0.55
    bottom_fold = np.clip((v - 0.72) / 0.28, 0.0, 1.0) * 0.25
    w_s = np.clip(side_shade + bottom_fold, 0.0, 0.75)[..., None]
    rgb = tee_col[None, None, :] * (1.0 - w_s) + shade_col[None, None, :] * w_s

    im = Image.fromarray(np.dstack([np.clip(rgb, 0, 255).astype(np.uint8), np.full((S, S), 255, dtype=np.uint8)]), "RGBA")
    d = ImageDraw.Draw(im)
    # Crisp crew-neck ribbed collar shadow band at top (v ~ 0.02..0.09)
    d.arc([int(S * 0.14), int(-S * 0.10), int(S * 0.86), int(S * 0.14)], start=12, end=168, fill=(208, 194, 174, 255), width=5)

    if spec.get("outfit", {}).get("hasTeeGraphic", True):
        chip = extract_clean_chip_graphic(parts_dir, accent_rgb)
        if chip is not None:
            cw_t = int(S * 0.54)
            ch_t = int(cw_t * chip.height / max(1, chip.width))
            chip_rs = chip.resize((cw_t, ch_t), Image.Resampling.LANCZOS)
            im.alpha_composite(chip_rs, ((S - cw_t) // 2, int(S * 0.14)))
    im.putalpha(255)
    return im


def make_chest_badge_tex(spec: dict) -> Image.Image:
    """High-DPI circular Vibe Maker crest emblem mapped cleanly onto the 3D circular chest patch."""
    hi = 512
    im = Image.new("RGBA", (hi, hi), (14, 20, 32, 255))
    d = ImageDraw.Draw(im)
    c = hi // 2
    r_outer = int(hi * 0.48)
    d.ellipse([c - r_outer, c - r_outer, c + r_outer, c + r_outer], fill=(13, 18, 28, 255), outline=(8, 12, 20, 255), width=8)
    # Outer split gradient rings (sky blue left -> warm amber-gold right, matching dbg_badge.png)
    r1 = int(hi * 0.42)
    d.arc([c - r1, c - r1, c + r1, c + r1], start=115, end=275, fill=(92, 162, 242, 255), width=11)
    d.arc([c - r1, c - r1, c + r1, c + r1], start=275, end=115, fill=(238, 172, 86, 255), width=11)
    r2 = int(hi * 0.34)
    d.arc([c - r2, c - r2, c + r2, c + r2], start=105, end=285, fill=(116, 182, 246, 220), width=6)
    d.arc([c - r2, c - r2, c + r2, c + r2], start=285, end=105, fill=(236, 178, 98, 220), width=6)
    # Inner obsidian face
    r_in = int(hi * 0.31)
    d.ellipse([c - r_in, c - r_in, c + r_in, c + r_in], fill=(16, 22, 34, 255))
    # Crisp geometric 'V' + amber accent bar matching dbg_badge.png
    pts_v = [
        (c - 86, c - 46),
        (c - 22, c + 46),
        (c + 6, c + 46),
        (c + 44, c - 46),
        (c + 12, c - 46),
        (c - 10, c + 12),
        (c - 52, c - 46),
    ]
    d.polygon(pts_v, fill=(98, 168, 246, 255))
    # Warm gold right wing accent
    d.polygon([(c + 34, c - 46), (c + 86, c - 46), (c + 72, c - 22), (c + 42, c - 22)], fill=(238, 174, 88, 255))
    # Subtle circuit wave lines at bottom of inner disc
    d.arc([c - 95, c + 16, c + 95, c + 115], start=210, end=330, fill=(108, 186, 250, 235), width=6)
    d.arc([c - 75, c + 36, c + 75, c + 120], start=215, end=325, fill=(236, 180, 98, 225), width=5)
    im = im.resize((256, 256), Image.Resampling.LANCZOS)
    im.putalpha(255)
    return im


def draw_sleeve_circuits(draw: ImageDraw.ImageDraw, cx: int, y0: int, y1: int, mirror: bool = False):
    """Draws sleek, delicate white/ice-blue PCB traces down outer hoodie sleeves matching arm_L.webp."""
    col = (228, 241, 255, 250)
    shadow = (22, 46, 102, 165)
    s = -1 if mirror else 1
    h = y1 - y0
    tracks = [
        [(0, 0.00), (0, 0.26), (s * 8, 0.35), (s * 8, 0.64), (0, 0.73), (0, 0.94)],
        [(s * -10, 0.08), (s * -10, 0.30), (s * -2, 0.39), (s * -2, 0.68), (s * -10, 0.77), (s * -10, 0.89)],
        [(s * 11, 0.14), (s * 11, 0.56), (s * 4, 0.65), (s * 4, 0.85)],
    ]
    for pts_rel in tracks:
        pts = [(cx + dx, int(y0 + ry * h)) for dx, ry in pts_rel]
        draw.line(pts, fill=shadow, width=5, joint="curve")
        draw.line(pts, fill=col, width=2, joint="curve")
        for ex, ey in (pts[0], pts[-1]):
            draw.ellipse([ex - 4, ey - 4, ex + 4, ey + 4], fill=(42, 92, 182, 255), outline=col, width=2)


def make_tops_hoodie(spec: dict, wh_tex: Path) -> Image.Image:
    """Clean royal-blue open hoodie fabric (zero gutter dark bleed, white drawstrings, sleek PCB sleeves)."""
    S = 1024
    wh = load_rgba(wh_tex).resize((S, S), Image.Resampling.LANCZOS)
    wha = np.array(wh, dtype=np.float32)
    luma = (wha[..., 0] * 0.299 + wha[..., 1] * 0.587 + wha[..., 2] * 0.114) / 255.0
    # Mask dark UV gutter padding (luma < 0.54) to neutral fold=0 so seam mipmaps never bleed dark patches
    clean_luma = np.where(luma < 0.54, 0.84, luma)
    fold = np.clip((clean_luma - 0.84) * 1.45, -0.42, 0.25)

    pal = spec.get("palette", {})
    base_blue = hex_to_rgb(pal.get("topPrimary", "#2C5EB8"), (44, 94, 184))
    shade_blue = hex_to_rgb(pal.get("topShade", "#1A3B86"), (26, 59, 134))
    hi_blue = np.clip(base_blue * 1.28 + 14.0, 0, 255)

    neg = np.clip(-fold * 2.1, 0.0, 1.0)[..., None]
    pos = np.clip(fold * 2.8, 0.0, 1.0)[..., None]
    rgb = base_blue * (1.0 - neg) + shade_blue * neg
    rgb = rgb * (1.0 - pos) + hi_blue * pos

    # Keep the two isolated 3D drawstring UV islands clean off-white cotton with metallic silver aglets
    for du0, du1 in ((int(S * 0.315), int(S * 0.370)), (int(S * 0.630), int(S * 0.685))):
        dv0, dv1 = int(S * 0.430), int(S * 0.630)
        ds_neg = np.clip(-fold[dv0:dv1, du0:du1] * 1.2, 0.0, 1.0)[..., None]
        rgb[dv0:dv1, du0:du1] = np.array([245.0, 247.0, 252.0]) * (1.0 - ds_neg) + np.array([196.0, 204.0, 218.0]) * ds_neg
        ag0, ag1 = int(S * 0.594), int(S * 0.630)
        rgb[ag0:ag1, du0:du1] = np.array([186.0, 196.0, 212.0])

    out_im = Image.fromarray(np.dstack([np.clip(rgb, 0, 255).astype(np.uint8), np.full((S, S), 255, dtype=np.uint8)]), "RGBA")
    draw = ImageDraw.Draw(out_im)

    if spec.get("outfit", {}).get("hasSleeveCircuits", False):
        draw_sleeve_circuits(draw, int(S * 0.144), int(S * 0.185), int(S * 0.378), mirror=False)
        draw_sleeve_circuits(draw, int(S * 0.856), int(S * 0.185), int(S * 0.378), mirror=True)

    # Subtle vertical knit ribbing on sleeve cuffs and bottom waistband (blended gently, never harsh black ticks!)
    rib_layer = Image.new("RGBA", (S, S), (*np.clip(shade_blue * 0.90, 0, 255).astype(int).tolist(), 0))
    rdraw = ImageDraw.Draw(rib_layer)
    rib_col = tuple(np.clip(shade_blue * 0.90, 0, 255).astype(int).tolist()) + (72,)
    for rx in range(8, int(S * 0.288), 9):
        rdraw.line([rx, int(S * 0.408), rx, int(S * 0.436)], fill=rib_col, width=2)
    for rx in range(int(S * 0.712), S - 8, 9):
        rdraw.line([rx, int(S * 0.408), rx, int(S * 0.436)], fill=rib_col, width=2)
    for rx in range(int(S * 0.105), int(S * 0.895), 10):
        rdraw.line([rx, int(S * 0.880), rx, int(S * 0.910)], fill=rib_col, width=2)
    out_im = Image.alpha_composite(out_im, rib_layer)

    out_im.putalpha(255)
    return out_im


def make_bottoms_skirt(spec: dict, shino_tex: Path) -> Image.Image:
    base = load_rgba(find_tex(shino_tex, "Bottoms_01")).resize((512, 256), Image.Resampling.LANCZOS)
    arr = np.array(base, dtype=np.float32)
    luma = (arr[..., 0] * 0.299 + arr[..., 1] * 0.587 + arr[..., 2] * 0.114) / 255.0
    norm = np.clip((luma - 0.16) / 0.28, 0.0, 1.0)
    base_col = hex_to_rgb(spec.get("palette", {}).get("bottomPrimary", "#343740"), (52, 55, 64))
    dark = base_col * 0.56
    light = np.clip(base_col * 1.38, 0, 255)
    rgb = dark[None, None, :] * (1.0 - norm[..., None]) + light[None, None, :] * norm[..., None]
    return Image.fromarray(np.dstack([np.clip(rgb, 0, 255).astype(np.uint8), np.full((256, 512), 255, dtype=np.uint8)]), "RGBA")


def make_shoes_sneakers(spec: dict, shino_tex: Path) -> Image.Image:
    """Sporty sneakers with crisp white rubber midsole perimeter, royal-blue upper & white shoelaces."""
    base = load_rgba(find_tex(shino_tex, "Shoes_01")).resize((512, 512), Image.Resampling.LANCZOS)
    arr = np.array(base, dtype=np.float32)
    luma = (arr[..., 0] * 0.299 + arr[..., 1] * 0.587 + arr[..., 2] * 0.114) / 255.0
    yy, xx = np.mgrid[0:512, 0:512]
    pal = spec.get("palette", {})
    upper_col = hex_to_rgb(pal.get("shoePrimary", "#2B5DB8"), (43, 93, 184))
    sole_col = hex_to_rgb(pal.get("shoeSole", "#F2F4F8"), (242, 244, 248))

    norm = np.clip(luma * 2.2, 0.0, 1.0)
    rgb = (upper_col * 0.55)[None, None, :] * (1.0 - norm[..., None]) + np.clip(upper_col * 1.25, 0, 255)[None, None, :] * norm[..., None]
    # Sole & bottom rubber sidewall rim -> bright sneaker white
    rgb[yy < 228] = sole_col
    # Outer bottom U-rim of shoe sidewalls -> crisp white rubber midsole stripe
    outer_rim = (yy > 448) | ((yy > 280) & ((xx < 118) | (xx > 394)))
    rgb[outer_rim] = sole_col

    out = Image.fromarray(np.dstack([np.clip(rgb, 0, 255).astype(np.uint8), np.full((512, 512), 255, dtype=np.uint8)]), "RGBA")
    if spec.get("outfit", {}).get("shoes", "sneakers") == "sneakers":
        d = ImageDraw.Draw(out)
        # Clean white tongue panel & 4 crisp white shoelace bars on center vamp
        d.rounded_rectangle([210, 286, 302, 368], radius=8, fill=(238, 242, 248, 255))
        for ly in (298, 316, 334, 352):
            d.line([204, ly, 308, ly], fill=(252, 253, 255, 255), width=6)
            d.line([204, ly + 4, 308, ly + 4], fill=(180, 192, 214, 255), width=2)
    out.putalpha(255)
    return out


def make_id_badge_tex(spec: dict, parts_dir: Path | None) -> Image.Image:
    W, H = 512, 512
    im = Image.new("RGBA", (W, H), (26, 48, 102, 255))
    d = ImageDraw.Draw(im)
    d.rectangle([0, 0, 255, H - 1], fill=(24, 46, 98, 255))
    d.rectangle([52, 0, 204, H - 1], fill=(34, 62, 126, 255))
    d.rectangle([0, int(H * 0.84), 255, H - 1], fill=(196, 204, 218, 255))

    badge_part = (parts_dir / "id_badge.webp") if parts_dir else None
    if badge_part and badge_part.is_file():
        src = load_rgba(badge_part)
        # Auto-locate lower vertical card area
        arr = np.array(src)
        sh, sw = arr.shape[:2]
        card_zone = arr[int(sh * 0.62) :, :]
        ys, xs = np.where(card_zone[..., 3] > 200)
        if len(xs):
            y0 = int(sh * 0.62) + int(ys.min())
            y1 = int(sh * 0.62) + int(ys.max()) + 1
            x0, x1 = int(xs.min()), int(xs.max()) + 1
            card = src.crop((x0, y0, x1, y1)).convert("RGBA")
        else:
            card = src.crop((64, 665, 234, 1001)).convert("RGBA")
        card_bg = Image.new("RGBA", (256, H), (228, 236, 246, 255))
        card_rs = card.resize((244, H - 18), Image.Resampling.LANCZOS)
        card_bg.alpha_composite(card_rs, (6, 9))
        im.paste(card_bg, (256, 0))
    else:
        # Clean generic tech creator ID card for Path A
        d.rounded_rectangle([264, 12, 504, 500], radius=16, fill=(238, 243, 250, 255), outline=(146, 160, 182, 255), width=6)
        d.rectangle([280, 96, 488, 300], fill=(214, 224, 240, 255))
        d.line([(335, 198), (368, 162)], fill=(48, 86, 152, 255), width=10)
        d.line([(335, 198), (368, 234)], fill=(48, 86, 152, 255), width=10)
        d.line([(396, 154), (374, 242)], fill=(48, 86, 152, 255), width=10)
        d.line([(433, 198), (400, 162)], fill=(48, 86, 152, 255), width=10)
        d.line([(433, 198), (400, 234)], fill=(48, 86, 152, 255), width=10)
    im.putalpha(255)
    return im


def make_santa_hat_tex() -> Image.Image:
    W, H = 256, 256
    im = Image.new("RGBA", (W, H), (224, 42, 46, 255))
    d = ImageDraw.Draw(im)
    for y in range(0, 140):
        t = y / 139.0
        r = int(238 * (1.0 - t) + 196 * t)
        g = int(48 * (1.0 - t) + 28 * t)
        b = int(52 * (1.0 - t) + 34 * t)
        d.line([0, y, W - 1, y], fill=(r, g, b, 255))
    d.rectangle([0, 140, W - 1, H - 1], fill=(252, 250, 246, 255))
    return im


def optimize_glb_textures(src_glb: Path, dst_glb: Path):
    """Re-encodes opaque textures as JPEG q=92 and compacts unreferenced accessors/bufferViews."""
    data = src_glb.read_bytes()
    magic, _, _ = struct.unpack("<4sII", data[:12])
    assert magic == b"glTF"
    off = 12
    j = None
    blob = b""
    while off < len(data):
        clen, ctype = struct.unpack("<II", data[off : off + 8])
        chunk = data[off + 8 : off + 8 + clen]
        off += 8 + clen
        if ctype == 0x4E4F534A:
            j = json.loads(chunk.decode("utf-8"))
        elif ctype == 0x004E4942:
            blob = chunk

    old_bvs = j.get("bufferViews", [])
    bv_blobs = [blob[bv.get("byteOffset", 0) : bv.get("byteOffset", 0) + bv["byteLength"]] for bv in old_bvs]

    textures = j.get("textures", [])
    used_img_indices: set[int] = set()
    alpha_img_indices: set[int] = set()
    thumb_img = j.get("extensions", {}).get("VRMC_vrm", {}).get("meta", {}).get("thumbnailImage")
    if isinstance(thumb_img, int):
        used_img_indices.add(thumb_img)

    tex_keys = {
        "baseColorTexture", "shadeMultiplyTexture", "normalTexture", "emissiveTexture",
        "rimMultiplyTexture", "matcapTexture", "shadingShiftTexture",
        "outlineWidthMultiplyTexture", "uvAnimationMaskTexture",
        "metallicRoughnessTexture", "occlusionTexture",
    }

    def collect_tex_refs(obj, out_set: set):
        if isinstance(obj, dict):
            for k, v in obj.items():
                if k in tex_keys and isinstance(v, dict) and "index" in v:
                    t_idx = v["index"]
                    if 0 <= t_idx < len(textures) and "source" in textures[t_idx]:
                        out_set.add(textures[t_idx]["source"])
                else:
                    collect_tex_refs(v, out_set)
        elif isinstance(obj, list):
            for item in obj:
                collect_tex_refs(item, out_set)

    for mat in j.get("materials", []):
        mat_imgs: set[int] = set()
        collect_tex_refs(mat, mat_imgs)
        used_img_indices.update(mat_imgs)
        if mat.get("alphaMode", "OPAQUE") in ("BLEND", "MASK"):
            alpha_img_indices.update(mat_imgs)

    tiny_buf = io.BytesIO()
    Image.new("RGB", (1, 1), (255, 255, 255)).save(tiny_buf, format="JPEG", quality=80)
    tiny_jpg = tiny_buf.getvalue()

    for img_idx, img in enumerate(j.get("images", [])):
        bv_idx = img.get("bufferView")
        if bv_idx is None:
            continue
        if img_idx not in used_img_indices:
            bv_blobs[bv_idx] = tiny_jpg
            img["mimeType"] = "image/jpeg"
            continue
        pil_im = Image.open(io.BytesIO(bv_blobs[bv_idx])).convert("RGBA")
        if max(pil_im.size) > 1024:
            pil_im.thumbnail((1024, 1024), Image.Resampling.LANCZOS)
        arr = np.array(pil_im)
        has_alpha = (img_idx in alpha_img_indices) and bool((arr[..., 3] < 252).any())
        buf = io.BytesIO()
        if has_alpha:
            pil_im.save(buf, format="PNG", optimize=True)
            img["mimeType"] = "image/png"
        else:
            pil_im.convert("RGB").save(buf, format="JPEG", quality=92, optimize=True)
            img["mimeType"] = "image/jpeg"
        bv_blobs[bv_idx] = buf.getvalue()

    # Compact unreferenced accessors & bufferViews (strips Blender VRM addon orphaned morph NORMAL buffers)
    used_acc: set[int] = set()
    for mesh in j.get("meshes", []):
        for prim in mesh.get("primitives", []):
            for v in prim.get("attributes", {}).values():
                used_acc.add(v)
            if "indices" in prim:
                used_acc.add(prim["indices"])
            for tgt in prim.get("targets", []):
                for v in tgt.values():
                    used_acc.add(v)
    for skin in j.get("skins", []):
        if "inverseBindMatrices" in skin:
            used_acc.add(skin["inverseBindMatrices"])
    for anim in j.get("animations", []):
        for samp in anim.get("samplers", []):
            if "input" in samp:
                used_acc.add(samp["input"])
            if "output" in samp:
                used_acc.add(samp["output"])

    old_accs = j.get("accessors", [])
    kept_acc_old = sorted(i for i in used_acc if 0 <= i < len(old_accs))
    acc_map = {old_i: new_i for new_i, old_i in enumerate(kept_acc_old)}
    j["accessors"] = [old_accs[i] for i in kept_acc_old]

    for mesh in j.get("meshes", []):
        for prim in mesh.get("primitives", []):
            for k, v in list(prim.get("attributes", {}).items()):
                prim["attributes"][k] = acc_map[v]
            if "indices" in prim:
                prim["indices"] = acc_map[prim["indices"]]
            for tgt in prim.get("targets", []):
                for k, v in list(tgt.items()):
                    tgt[k] = acc_map[v]
    for skin in j.get("skins", []):
        if "inverseBindMatrices" in skin:
            skin["inverseBindMatrices"] = acc_map[skin["inverseBindMatrices"]]
    for anim in j.get("animations", []):
        for samp in anim.get("samplers", []):
            if "input" in samp:
                samp["input"] = acc_map[samp["input"]]
            if "output" in samp:
                samp["output"] = acc_map[samp["output"]]

    used_bv: set[int] = set()
    for acc in j.get("accessors", []):
        if "bufferView" in acc:
            used_bv.add(acc["bufferView"])
        sp = acc.get("sparse", {})
        if isinstance(sp.get("indices"), dict) and "bufferView" in sp["indices"]:
            used_bv.add(sp["indices"]["bufferView"])
        if isinstance(sp.get("values"), dict) and "bufferView" in sp["values"]:
            used_bv.add(sp["values"]["bufferView"])
    for img in j.get("images", []):
        if "bufferView" in img:
            used_bv.add(img["bufferView"])

    kept_bv_old = sorted(i for i in used_bv if 0 <= i < len(old_bvs))
    bv_map = {old_i: new_i for new_i, old_i in enumerate(kept_bv_old)}
    new_bvs = [dict(old_bvs[old_i]) for old_i in kept_bv_old]

    for acc in j.get("accessors", []):
        if "bufferView" in acc:
            acc["bufferView"] = bv_map[acc["bufferView"]]
        sp = acc.get("sparse", {})
        if isinstance(sp.get("indices"), dict) and "bufferView" in sp["indices"]:
            sp["indices"]["bufferView"] = bv_map[sp["indices"]["bufferView"]]
        if isinstance(sp.get("values"), dict) and "bufferView" in sp["values"]:
            sp["values"]["bufferView"] = bv_map[sp["values"]["bufferView"]]
    for img in j.get("images", []):
        if "bufferView" in img:
            img["bufferView"] = bv_map[img["bufferView"]]

    new_blob = bytearray()
    for new_i, old_i in enumerate(kept_bv_old):
        while len(new_blob) % 4 != 0:
            new_blob.append(0)
        new_bvs[new_i]["byteOffset"] = len(new_blob)
        chunk = bv_blobs[old_i]
        new_bvs[new_i]["byteLength"] = len(chunk)
        new_blob.extend(chunk)
    while len(new_blob) % 4 != 0:
        new_blob.append(0)
    j["bufferViews"] = new_bvs

    if j.get("buffers"):
        j["buffers"][0]["byteLength"] = len(new_blob)

    j_bytes = json.dumps(j, separators=(",", ":"), ensure_ascii=False).encode("utf-8")
    while len(j_bytes) % 4 != 0:
        j_bytes += b" "

    total = 12 + 8 + len(j_bytes) + 8 + len(new_blob)
    dst_glb.parent.mkdir(parents=True, exist_ok=True)
    with open(dst_glb, "wb") as f:
        f.write(struct.pack("<4sII", b"glTF", 2, total))
        f.write(struct.pack("<II", len(j_bytes), 0x4E4F534A))
        f.write(j_bytes)
        f.write(struct.pack("<II", len(new_blob), 0x004E4942))
        f.write(new_blob)
    print(
        f"Compacted accessors {len(old_accs)} -> {len(j['accessors'])}, "
        f"bufferViews {len(old_bvs)} -> {len(new_bvs)}; "
        f"wrote {dst_glb} ({dst_glb.stat().st_size / 1024:.1f} KiB / {dst_glb.stat().st_size / (1024*1024):.2f} MiB)"
    )


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--optimize", nargs=2, metavar=("SRC_VRM", "DST_VRM"))
    parser.add_argument("--spec", type=Path)
    parser.add_argument("--base-kit", type=Path)
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()

    if args.optimize:
        optimize_glb_textures(Path(args.optimize[0]), Path(args.optimize[1]))
        return

    if not (args.spec and args.base_kit and args.out):
        parser.error("Provide either `--optimize SRC DST` or `--spec SPEC --base-kit BASE --out DIR`")

    spec = json.loads(args.spec.read_text(encoding="utf-8"))
    parts_dir_raw = spec.get("partsDir")
    parts_dir = Path(parts_dir_raw) if parts_dir_raw and Path(parts_dir_raw).is_dir() else None

    shino_tex = args.base_kit / "extracted" / "shino"
    wh_tex_dir = args.base_kit / "extracted" / "whitehoodie"
    extract_glb_images(args.base_kit / "Sendagaya_Shino.vrm", shino_tex)
    wh_imgs = extract_glb_images(args.base_kit / "whitehoodie_tpose.glb", wh_tex_dir)
    wh_tex = wh_imgs[0]

    args.out.mkdir(parents=True, exist_ok=True)
    jobs = {
        "face_skin.png": make_face_skin(spec, shino_tex, parts_dir),
        "body_skin.png": make_body_skin(spec, shino_tex, parts_dir),
        "eye_iris.png": make_eye_iris(spec, parts_dir),
        "eye_white.png": make_eye_white(shino_tex),
        "eye_highlight.png": Image.new("RGBA", (512, 256), (0, 0, 0, 0)),
        "face_eyeline.png": make_face_eyeline(spec),
        "face_eyelash.png": make_face_eyelash(spec),
        "face_brow.png": make_face_brow(spec, parts_dir),
        "face_mouth.png": load_rgba(find_tex(shino_tex, "FaceMouth_00")).resize((512, 512), Image.Resampling.LANCZOS),
        "tops_hoodie.png": make_tops_hoodie(spec, wh_tex),
        "inner_tee.png": make_inner_tee(spec, parts_dir),
        "chest_badge.png": make_chest_badge_tex(spec),
        "bottoms_skirt.png": make_bottoms_skirt(spec, shino_tex),
        "shoes_sneakers.png": make_shoes_sneakers(spec, shino_tex),
        "hair_scalp.png": make_hair_scalp(spec),
        "hair_strand.png": make_hair_strand(spec),
        "id_badge.png": make_id_badge_tex(spec, parts_dir),
        "santa_hat.png": make_santa_hat_tex(),
    }
    for name, im in jobs.items():
        p = args.out / name
        im.save(p)
        print(f"wrote {name:20s} {im.size} {p.stat().st_size // 1024} KiB")


if __name__ == "__main__":
    main()
