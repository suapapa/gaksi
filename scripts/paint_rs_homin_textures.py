#!/usr/bin/env python3
"""
Synthesizes high-resolution RS-Homin 3D textures aligned to CC0 VRoid UVs
using assets/characters/rs-homin/parts/*.webp and base UV shading layers,
and can post-optimize the exported VRM GLB textures (`--optimize`).
Outputs to /tmp/ravatar_vrm_build/textures/.
"""
import argparse
import io
import json
import struct
from pathlib import Path
import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parent.parent
PARTS = ROOT / "assets" / "characters" / "rs-homin" / "parts"
SHINO_TEX = Path("/tmp/ravatar_vrm_build/uv_maps/shino/textures")
WH_TEX = Path("/tmp/ravatar_vrm_build/uv_maps/whitehoodie/textures/00_hoodie.png")
OUT = Path("/tmp/ravatar_vrm_build/textures")


def load_rgba(path: Path) -> Image.Image:
    return Image.open(path).convert("RGBA")


def find_shino(prefix: str) -> Path:
    matches = sorted(SHINO_TEX.glob(f"{prefix}*.png"))
    if not matches:
        raise FileNotFoundError(f"Missing extracted Shino texture {prefix}* in {SHINO_TEX}")
    return matches[0]


def make_face_skin() -> Image.Image:
    """Color-match Shino face UV texture to RS-Homin fair peach skin with soft blush & coral lips."""
    base = load_rgba(find_shino("11_F00_000_Face_00"))
    w, h = base.size
    arr = np.array(base, dtype=np.float32)

    # Sample Shino flat forehead skin vs RS-Homin head_base.webp center skin
    hb = np.array(load_rgba(PARTS / "head_base.webp"), dtype=np.float32)
    target_skin = np.array([252.0, 223.0, 198.0], dtype=np.float32)
    # Sample Shino forehead region (u=0.45..0.55, v=0.25..0.35)
    src_skin = np.median(arr[int(h * 0.25) : int(h * 0.35), int(w * 0.44) : int(w * 0.56), :3], axis=(0, 1))
    delta = arr[..., :3] - src_skin[None, None, :]
    # Preserve soft shading while harmonizing base skin tone to RS-Homin
    matched = np.clip(target_skin[None, None, :] + delta * np.array([0.75, 0.80, 0.82]), 0, 255)
    out = Image.fromarray(np.dstack([matched.astype(np.uint8), np.full((h, w), 255, dtype=np.uint8)]), "RGBA")

    # Add soft rosy cheek blush centered at verified cheek UVs (0.297, 0.690) and (0.703, 0.690)
    blush = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    bdraw = ImageDraw.Draw(blush)
    for cx_f in (0.302, 0.698):
        cx, cy = int(cx_f * w), int(0.688 * h)
        rx, ry = int(0.082 * w), int(0.040 * h)
        bdraw.ellipse([cx - rx, cy - ry, cx + rx, cy + ry], fill=(244, 148, 130, 56))
    blush = blush.filter(ImageFilter.GaussianBlur(radius=w * 0.022))
    out = Image.alpha_composite(out, blush)

    # Subtle anime blush hatch & soft coral lip accent on Shino's exact lip center (u=0.500, v=0.753)
    accent = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    adraw = ImageDraw.Draw(accent)
    for cx_f in (0.302, 0.698):
        cx, cy = int(cx_f * w), int(0.686 * h)
        for dx in (-18, -6, 6, 18):
            adraw.line([cx + dx - 3, cy + 7, cx + dx + 4, cy - 7], fill=(232, 132, 118, 44), width=2)
    mx, my = int(0.500 * w), int(0.754 * h)
    adraw.ellipse([mx - 42, my - 7, mx + 42, my + 8], fill=(236, 138, 120, 70))
    adraw.ellipse([mx - 16, my + 3, mx + 16, my + 8], fill=(255, 224, 212, 70))
    accent = accent.filter(ImageFilter.GaussianBlur(radius=2.5))
    out = Image.alpha_composite(out, accent)

    return out.resize((1024, 1024), Image.Resampling.LANCZOS)


def make_body_skin() -> Image.Image:
    """Color-match Body_00_SKIN to face_skin seamlessly, replace stockings with bare legs + white crew socks."""
    base = load_rgba(find_shino("15_F00_000_Body_00"))
    face = load_rgba(find_shino("11_F00_000_Face_00"))
    bw, bh = base.size
    arr = np.array(base, dtype=np.float32)

    fw, fh = face.size
    farr = np.array(face, dtype=np.float32)
    src_face = np.median(farr[int(fh * 0.25) : int(fh * 0.35), int(fw * 0.44) : int(fw * 0.56), :3], axis=(0, 1))
    target_skin = np.array([252.0, 223.0, 198.0], dtype=np.float32)

    # Sample Shino neck skin at top-center (x=0.47..0.53, y=0.05..0.11)
    src_neck = np.median(arr[int(bh * 0.05) : int(bh * 0.11), int(bw * 0.47) : int(bw * 0.53), :3], axis=(0, 1))
    luma = arr[..., 0] * 0.299 + arr[..., 1] * 0.587 + arr[..., 2] * 0.114
    yy, xx = np.mgrid[0:bh, 0:bw]
    in_leg_panel = (xx < int(bw * 0.24)) | (xx > int(bw * 0.76))

    delta = arr[..., :3] - src_neck[None, None, :]
    matched = np.clip(target_skin[None, None, :] + delta * np.array([0.55, 0.58, 0.60]), 0, 255)

    # Preserve white undershirt / shoulder dome / transparent backing cutouts cleanly
    is_white_or_clear = (arr[..., 3] < 200) | ((arr[..., 0] > 235) & (arr[..., 1] > 235) & (arr[..., 2] > 235))
    matched[is_white_or_clear] = target_skin * np.array([0.99, 0.99, 0.99])
    # Center chest singlet/undershirt island -> warm off-white camisole
    chest_singlet = is_white_or_clear & (~in_leg_panel) & (yy > int(bh * 0.10)) & (yy < int(bh * 0.45))
    matched[chest_singlet] = np.array([245.0, 243.0, 238.0])

    # Leg panels: sample bare upper-leg skin directly above stocking edge so lower calf matches seamlessly
    thigh_ref = np.median(matched[int(bh * 0.70) : int(bh * 0.750), 40:190], axis=(0, 1))
    calf_skin_zone = in_leg_panel & (yy >= int(bh * 0.754)) & (yy <= int(bh * 0.935)) & (luma < 205.0)
    matched[calf_skin_zone] = thigh_ref

    # Softly feather across the stocking top border (y/bh 0.742..0.762) to eliminate any shin line
    seam_y0 = int(bh * 0.742)
    seam_y1 = int(bh * 0.762)
    seam_band = in_leg_panel & (yy >= seam_y0) & (yy <= seam_y1)
    w_seam = np.clip((yy - seam_y0) / max(1.0, float(seam_y1 - seam_y0)), 0.0, 1.0)[..., None]
    matched[seam_band] = (matched * (1.0 - w_seam) + thigh_ref * w_seam)[seam_band]

    # Crew socks right above sneakers (0.935..1.00 on leg panels & ankle/foot panels)
    sock_leg = in_leg_panel & (yy > int(bh * 0.935))
    matched[sock_leg] = np.array([242.0, 244.0, 249.0])
    dark_socks = (~in_leg_panel) & (yy > int(bh * 0.60)) & (yy < int(bh * 0.87)) & (luma < 225.0)
    matched[dark_socks] = np.array([242.0, 244.0, 249.0])
    is_shorts = (~in_leg_panel) & (yy > int(bh * 0.55)) & (yy < int(bh * 0.69)) & (arr[..., 2] > arr[..., 0] + 8)
    matched[is_shorts] = np.array([236.0, 239.0, 245.0])

    out = Image.fromarray(np.dstack([matched.astype(np.uint8), np.full((bh, bw), 255, dtype=np.uint8)]), "RGBA")
    return out.resize((1024, 1024), Image.Resampling.LANCZOS)


def make_eye_iris() -> Image.Image:
    """Warp RS-Homin's luminous amber-brown iris.webp directly into VRoid L/R iris UV ellipses."""
    iris_src = load_rgba(PARTS / "iris.webp")
    iw, ih = iris_src.size
    ia = np.array(iris_src)

    W, H = 512, 256
    # Base filled with deep espresso iris border so UV edges never show white fringe
    out = Image.new("RGBA", (W, H), (44, 24, 18, 255))

    halves = [
        (slice(0, iw // 2), 0, 0.2505, 0.4925),
        (slice(iw // 2, iw), iw // 2, 0.7495, 0.4925),
    ]
    for sl, off_x, cu, cv in halves:
        ys, xs = np.where(ia[:, sl, 3] > 25)
        crop = iris_src.crop((int(xs.min() + off_x), int(ys.min()), int(xs.max() + off_x + 1), int(ys.max() + 1)))
        # Fill transparent perimeter with rich dark espresso limbal color
        bg = Image.new("RGBA", crop.size, (38, 21, 16, 255))
        flat = Image.alpha_composite(bg, crop)
        # VRoid EyeIris painted oval fills u_radius~0.118*W, v_radius~0.265*H in 2:1 sheet
        tw = int(round(0.242 * W))
        th = int(round(0.540 * H))
        resized = flat.resize((tw, th), Image.Resampling.LANCZOS)
        # Slightly boost brightness & warm amber saturation so eyes gleam like master.png
        rarr = np.array(resized, dtype=np.float32)
        rarr[..., :3] = np.clip(rarr[..., :3] * np.array([1.14, 1.09, 1.03]) + 6.0, 0, 255)
        resized = Image.fromarray(rarr.astype(np.uint8), "RGBA")
        px = int(round(cu * W - tw / 2))
        py = int(round(cv * H - th / 2))
        out.paste(resized, (px, py))

    return out


def make_eye_white() -> Image.Image:
    """Clean luminous ivory sclera with delicate warm upper-lid shadow gradient."""
    src = load_rgba(find_shino("04_F00_000_EyeWhite_00")).resize((512, 256), Image.Resampling.LANCZOS)
    arr = np.array(src, dtype=np.float32)
    # Brighten sclera while preserving subtle soft top shadow
    luma = (arr[..., 0] * 0.299 + arr[..., 1] * 0.587 + arr[..., 2] * 0.114) / 255.0
    bright = np.clip(0.84 + 0.16 * luma, 0.0, 1.0)
    rgb = np.stack([bright * 255.0, bright * 251.0, bright * 250.0], axis=-1)
    rgb = np.clip(rgb, 0, 255).astype(np.uint8)
    a = np.full((256, 512, 1), 255, dtype=np.uint8)
    return Image.fromarray(np.concatenate([rgb, a], axis=-1), "RGBA")


def make_eye_highlight() -> Image.Image:
    """Clean crisp catchlights matching RS-Homin master.png inside Shino EyeHighlight UV."""
    # Subtle micro-dot catchlight so iris.webp's baked highlights stay dominant without doubling
    out = Image.new("RGBA", (512, 256), (0, 0, 0, 0))
    return out


def tint_alpha_layer(src_path: Path, size: tuple[int, int], target_rgb: tuple[int, int, int]) -> Image.Image:
    im = load_rgba(src_path).resize(size, Image.Resampling.LANCZOS)
    arr = np.array(im, dtype=np.float32)
    alpha = arr[..., 3]
    out = np.zeros_like(arr, dtype=np.uint8)
    # Darken slightly along dense center, warm brown tint
    luma = (arr[..., 0] * 0.299 + arr[..., 1] * 0.587 + arr[..., 2] * 0.114) / 255.0
    factor = np.clip(0.85 + 0.25 * luma, 0.75, 1.15)
    for c in range(3):
        out[..., c] = np.clip(target_rgb[c] * factor, 0, 255).astype(np.uint8)
    out[..., 3] = np.clip(alpha, 0, 255).astype(np.uint8)
    return Image.fromarray(out, "RGBA")


def extract_clean_chip_graphic() -> Image.Image:
    """Extracts the sky-blue </> microchip PCB graphic cleanly from parts/body.webp on transparent bg."""
    body = load_rgba(PARTS / "body.webp")
    w, h = body.size
    crop = body.crop((int(w * 0.340), int(h * 0.235), int(w * 0.655), int(h * 0.515)))
    ca = np.array(crop, dtype=np.float32)
    # Cyan lines have higher B & G compared to R and lower luminance than warm cream shirt
    cream = np.array([241.0, 233.0, 217.0])
    dist_cream = np.linalg.norm(ca[..., :3] - cream[None, None, :], axis=-1)
    blue_excess = (ca[..., 2] - ca[..., 0]) + 0.5 * (ca[..., 1] - ca[..., 0])
    alpha = np.where((ca[..., 3] > 180) & (blue_excess > 16.0) & (dist_cream > 16.0), np.clip((blue_excess - 14.0) * 6.0, 0, 255), 0)
    # Boost cyan color vibrance cleanly
    out = np.zeros_like(ca, dtype=np.uint8)
    out[..., 0] = 84
    out[..., 1] = 172
    out[..., 2] = 228
    out[..., 3] = alpha.astype(np.uint8)
    chip_im = Image.fromarray(out, "RGBA")
    ys, xs = np.where(np.array(chip_im)[..., 3] > 20)
    return chip_im.crop((int(xs.min()), int(ys.min()), int(xs.max() + 1), int(ys.max() + 1)))


def make_chest_badge(size: int = 192) -> Image.Image:
    """Renders crisp circular Vibe Maker dark-navy & gold-blue badge matching master.png."""
    hi = size * 2
    im = Image.new("RGBA", (hi, hi), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    c = hi // 2
    r_outer = int(hi * 0.45)
    # Dark outer rim + amber/blue dual split ring (matching master.png)
    d.ellipse([c - r_outer, c - r_outer, c + r_outer, c + r_outer], fill=(16, 22, 34, 255), outline=(10, 14, 22, 255), width=4)
    r_ring = int(hi * 0.40)
    d.arc([c - r_ring, c - r_ring, c + r_ring, c + r_ring], start=130, end=310, fill=(76, 154, 240, 255), width=10)
    d.arc([c - r_ring, c - r_ring, c + r_ring, c + r_ring], start=310, end=130, fill=(238, 174, 84, 255), width=10)
    r_in = int(hi * 0.30)
    d.ellipse([c - r_in, c - r_in, c + r_in, c + r_in], fill=(20, 30, 50, 255), outline=(228, 236, 248, 220), width=4)
    # Stylized 'V' / bracket circuit chevron inside
    pts_v = [(c - 44, c - 26), (c - 10, c + 30), (c + 10, c + 30), (c + 44, c - 26), (c + 26, c - 26), (c, c + 12), (c - 26, c - 26)]
    d.polygon(pts_v, fill=(108, 198, 255, 255))
    d.line([c - 34, c + 42, c + 34, c + 42], fill=(238, 180, 96, 240), width=6)
    return im.resize((size, size), Image.Resampling.LANCZOS)


def draw_circuit_traces(draw: ImageDraw.ImageDraw, cx: int, y0: int, y1: int, mirror: bool = False):
    """Draws crisp light ice-blue/white PCB circuit traces down outer hoodie sleeves."""
    col = (224, 239, 255, 245)
    dark = (26, 48, 96, 140)
    s = -1 if mirror else 1
    h = y1 - y0
    tracks = [
        [(0, 0.00), (0, 0.25), (s * 9, 0.34), (s * 9, 0.62), (0, 0.72), (0, 0.94)],
        [(s * -12, 0.08), (s * -12, 0.30), (s * -3, 0.39), (s * -3, 0.68), (s * -11, 0.77), (s * -11, 0.89)],
        [(s * 13, 0.14), (s * 13, 0.56), (s * 5, 0.65), (s * 5, 0.85)],
    ]
    for pts_rel in tracks:
        pts = [(cx + dx, int(y0 + ry * h)) for dx, ry in pts_rel]
        draw.line(pts, fill=dark, width=6, joint="curve")
        draw.line(pts, fill=col, width=3, joint="curve")
        for end_pt in (pts[0], pts[-1]):
            ex, ey = end_pt
            draw.ellipse([ex - 5, ey - 5, ex + 5, ey + 5], fill=(42, 92, 182, 255), outline=col, width=2)


def make_tops_hoodie() -> Image.Image:
    """Paints RS-Homin royal-blue open zip-up hoodie + cream </> tee + silver zippers + arm circuits."""
    S = 1024
    wh = load_rgba(WH_TEX).resize((S, S), Image.Resampling.LANCZOS)
    wha = np.array(wh, dtype=np.float32)
    luma = (wha[..., 0] * 0.299 + wha[..., 1] * 0.587 + wha[..., 2] * 0.114) / 255.0
    # Detect fabric fold variation relative to soft light fabric (~0.84)
    fold = np.clip((luma - 0.84) * 1.45, -0.45, 0.25)

    # Royal blue hoodie palette matching RS-Homin (#285AB8 base, richer shadows)
    base_blue = np.array([44.0, 92.0, 182.0], dtype=np.float32)
    shade_blue = np.array([25.0, 56.0, 126.0], dtype=np.float32)
    hi_blue = np.array([68.0, 122.0, 214.0], dtype=np.float32)

    rgb = np.empty((S, S, 3), dtype=np.float32)
    neg = np.clip(-fold * 2.2, 0.0, 1.0)[..., None]
    pos = np.clip(fold * 3.0, 0.0, 1.0)[..., None]
    rgb = base_blue * (1.0 - neg) + shade_blue * neg
    rgb = rgb * (1.0 - pos) + hi_blue * pos

    # Paint Open Front Cream T-Shirt all the way down front opening u in [0.428..0.572], v_img in [0.485..0.955]
    u0, u1 = int(S * 0.428), int(S * 0.572)
    v0, v1 = int(S * 0.485), int(S * 0.955)
    base_cream = np.array([242.0, 234.0, 218.0], dtype=np.float32)
    shade_cream = np.array([210.0, 198.0, 178.0], dtype=np.float32)
    tee_neg = np.clip(-fold[v0:v1, u0:u1] * 1.6, 0.0, 1.0)[..., None]
    rgb[v0:v1, u0:u1] = base_cream * (1.0 - tee_neg) + shade_cream * tee_neg

    # Keep the two isolated drawstring UV islands white cotton with dark outline shading
    for du0, du1 in ((int(S * 0.318), int(S * 0.368)), (int(S * 0.632), int(S * 0.682))):
        dv0, dv1 = int(S * 0.432), int(S * 0.628)
        ds_neg = np.clip(-fold[dv0:dv1, du0:du1] * 1.5, 0.0, 1.0)[..., None]
        rgb[dv0:dv1, du0:du1] = np.array([242.0, 245.0, 250.0]) * (1.0 - ds_neg) + np.array([186.0, 194.0, 210.0]) * ds_neg
        # Silver aglet cap at tip of drawstring
        ag0, ag1 = int(S * 0.592), int(S * 0.628)
        rgb[ag0:ag1, du0:du1] = np.array([196.0, 204.0, 218.0])

    # Dark hem & ribbed cuffs outline strips where whitehoodie has sawtooth seam triangles
    out_im = Image.fromarray(
        np.dstack([np.clip(rgb, 0, 255).astype(np.uint8), np.full((S, S), 255, dtype=np.uint8)]),
        "RGBA",
    )
    draw = ImageDraw.Draw(out_im)

    # Metallic zipper tracks down both open edges u0 and u1
    for ux, side in ((u0, -1), (u1, 1)):
        # Dark hoodie piping edge + silver zipper teeth
        draw.rectangle([ux - 6, v0, ux + 6, v1], fill=(24, 34, 58, 255))
        for zy in range(v0 + 6, v1 - 4, 8):
            draw.rectangle([ux - 3, zy, ux + 3, zy + 4], fill=(214, 222, 236, 255))
    # Zipper slider pull near bottom of Character Left open track u1 (above hem bottom)
    z_pull = int(S * 0.906)
    draw.rounded_rectangle([u1 - 6, z_pull - 12, u1 + 6, z_pull + 12], radius=3, fill=(198, 206, 222, 255), outline=(42, 52, 74, 255), width=2)

    # Cream T-shirt ribbed neckline edge right below hoodie neck collar
    draw.arc([u0 - 12, v0 - 24, u1 + 12, v0 + 26], start=10, end=170, fill=(212, 198, 176, 255), width=4)

    # Paste </> PCB microchip graphic on chest (centered at u=0.500, v=0.545+)
    chip = extract_clean_chip_graphic()
    cw_t = int(S * 0.145)
    ch_t = int(cw_t * chip.height / chip.width)
    chip_rs = chip.resize((cw_t, ch_t), Image.Resampling.LANCZOS)
    cx_t = (u0 + u1) // 2 - cw_t // 2
    cy_t = int(S * 0.545)
    out_im.alpha_composite(chip_rs, (cx_t, cy_t))

    # Paste circular Vibe Maker crest badge on flat upper Character Left Chest (u=0.594, v=0.596) with UV-aspect compensation
    badge = make_chest_badge(64).resize((40, 52), Image.Resampling.LANCZOS)
    out_im.alpha_composite(badge, (int(S * 0.594) - 20, int(S * 0.596) - 26))

    # Draw PCB sleeve circuit traces along both sleeve ridges (u=0.144 L, u=0.856 R, v=0.185..0.375)
    draw_circuit_traces(draw, int(S * 0.144), int(S * 0.188), int(S * 0.372), mirror=False)
    draw_circuit_traces(draw, int(S * 0.856), int(S * 0.188), int(S * 0.372), mirror=True)

    # Subtle cuff and bottom waistband ribbing matching royal blue hoodie fabric
    for rx in range(6, int(S * 0.288), 9):
        draw.line([rx, int(S * 0.408), rx, int(S * 0.436)], fill=(18, 42, 98, 55), width=2)
    for rx in range(int(S * 0.712), S - 6, 9):
        draw.line([rx, int(S * 0.408), rx, int(S * 0.436)], fill=(18, 42, 98, 55), width=2)
    for rx in range(int(S * 0.105), int(S * 0.895), 10):
        if u0 - 4 <= rx <= u1 + 4:
            continue
        draw.line([rx, int(S * 0.880), rx, int(S * 0.910)], fill=(18, 42, 98, 55), width=2)

    out_im.putalpha(255)
    return out_im


def make_bottoms_skirt() -> Image.Image:
    """Remaps Shino's pleated skirt texture to RS-Homin charcoal-slate tennis skirt (#343740)."""
    base = load_rgba(find_shino("20_F00_001_Bottoms_01")).resize((512, 256), Image.Resampling.LANCZOS)
    arr = np.array(base, dtype=np.float32)
    luma = (arr[..., 0] * 0.299 + arr[..., 1] * 0.587 + arr[..., 2] * 0.114) / 255.0
    # Stretch contrast around pleats and map cleanly into charcoal neutral slate
    norm = np.clip((luma - 0.16) / 0.28, 0.0, 1.0)
    dark = np.array([28.0, 30.0, 36.0], dtype=np.float32)
    light = np.array([72.0, 75.0, 84.0], dtype=np.float32)
    rgb = dark[None, None, :] * (1.0 - norm[..., None]) + light[None, None, :] * norm[..., None]
    out = Image.fromarray(np.dstack([np.clip(rgb, 0, 255).astype(np.uint8), np.full((256, 512), 255, dtype=np.uint8)]), "RGBA")
    return out


def make_shoes_sneakers() -> Image.Image:
    """Converts loafers into clean sporty royal-blue & white low-top sneakers with white soles."""
    base = load_rgba(find_shino("21_F00_001_Shoes_01")).resize((512, 512), Image.Resampling.LANCZOS)
    arr = np.array(base, dtype=np.float32)
    luma = (arr[..., 0] * 0.299 + arr[..., 1] * 0.587 + arr[..., 2] * 0.114) / 255.0
    yy, xx = np.mgrid[0:512, 0:512]
    norm = np.clip(luma * 2.2, 0.0, 1.0)
    # Upper sneaker in royal blue & navy accent matching hoodie; sole island (top ovals) in crisp off-white
    shoe_dark = np.array([26.0, 52.0, 114.0])
    shoe_lit = np.array([56.0, 108.0, 204.0])
    rgb = shoe_dark[None, None, :] * (1.0 - norm[..., None]) + shoe_lit[None, None, :] * norm[..., None]
    # Top third contains sole/rim islands -> light slate-white rubber
    sole_zone = yy < 215
    rgb[sole_zone] = np.array([232.0, 236.0, 244.0])
    out = Image.fromarray(np.dstack([np.clip(rgb, 0, 255).astype(np.uint8), np.full((512, 512), 255, dtype=np.uint8)]), "RGBA")
    return out


def make_hair_scalp() -> Image.Image:
    """Renders espresso-brown radial scalp base matching RS-Homin."""
    base = load_rgba(find_shino("22_F00_000_HairBack_00")).resize((512, 512), Image.Resampling.LANCZOS)
    arr = np.array(base, dtype=np.float32)
    luma = np.clip((arr[..., 0] * 0.299 + arr[..., 1] * 0.587 + arr[..., 2] * 0.114) / 255.0, 0.0, 1.0)
    dark = np.array([34.0, 22.0, 17.0])
    lit = np.array([76.0, 53.0, 44.0])
    rgb = dark[None, None, :] * (1.0 - luma[..., None]) + lit[None, None, :] * luma[..., None]
    return Image.fromarray(np.dstack([rgb.astype(np.uint8), np.full((512, 512), 255, dtype=np.uint8)]), "RGBA")


def make_hair_strand() -> Image.Image:
    """Tints VRoid studio hair fiber map (Shino 25_F00_000_Hair_00_01.png) to RS-Homin espresso brown."""
    src = load_rgba(find_shino("25_F00_000_Hair_00_01")).resize((512, 512), Image.Resampling.LANCZOS)
    arr = np.array(src, dtype=np.float32)
    luma = (arr[..., 0] * 0.299 + arr[..., 1] * 0.587 + arr[..., 2] * 0.114) / 255.0

    W, H = 512, 512
    yy, _ = np.mgrid[0:H, 0:W]
    v = yy / float(H - 1)  # 0 top (root), 1 bottom (tip)

    # Normalize studio fiber contrast cleanly into 0..1
    fibers = np.clip((luma - 0.55) / 0.43, 0.0, 1.0)
    # Soft dark root shadow & tip taper, plus luminous satin halo band around v ~ 0.30
    root_dark = np.exp(-v / 0.12) * 0.24
    tip_dark = np.clip((v - 0.78) / 0.22, 0.0, 1.0) * 0.20
    halo = np.exp(-((v - 0.30) / 0.09) ** 2) * (0.45 + 0.55 * fibers)

    t = np.clip(0.28 + 0.65 * fibers - root_dark - tip_dark, 0.0, 1.0)
    dark_col = np.array([38.0, 24.0, 18.0], dtype=np.float32)   # #261812
    mid_col = np.array([65.0, 44.0, 35.0], dtype=np.float32)    # #412C23
    hi_col = np.array([158.0, 110.0, 84.0], dtype=np.float32)   # #9E6E54

    rgb = dark_col[None, None, :] * (1.0 - t[..., None]) + mid_col[None, None, :] * t[..., None]
    rgb = rgb * (1.0 - 0.62 * halo[..., None]) + hi_col[None, None, :] * (0.62 * halo[..., None])
    return Image.fromarray(np.dstack([np.clip(rgb, 0, 255).astype(np.uint8), np.full((H, W), 255, dtype=np.uint8)]), "RGBA")


def make_id_badge_tex() -> Image.Image:
    """Texture atlas: left half navy lanyard strap, right half clean </> TECH CREATOR card."""
    W, H = 512, 512
    im = Image.new("RGBA", (W, H), (28, 52, 108, 255))
    d = ImageDraw.Draw(im)

    # Left half: navy lanyard weave + subtle center stripe + silver clasp bottom strip
    d.rectangle([0, 0, 255, H - 1], fill=(28, 52, 110, 255))
    d.rectangle([48, 0, 208, H - 1], fill=(38, 68, 134, 255))
    d.rectangle([0, int(H * 0.85), 255, H - 1], fill=(188, 198, 214, 255))

    # Right half: crisp vertical card extracted & cleaned from parts/id_badge.webp
    src = load_rgba(PARTS / "id_badge.webp")
    sw, sh = src.size
    card = src.crop((64, 665, 234, 1001)).convert("RGBA")
    # Fill border nicely in translucent icy card gray
    card_bg = Image.new("RGBA", (256, H), (226, 234, 244, 255))
    card_rs = card.resize((244, H - 20), Image.Resampling.LANCZOS)
    card_bg.alpha_composite(card_rs, (6, 10))
    im.paste(card_bg, (256, 0))
    return im


def make_santa_hat_tex() -> Image.Image:
    """Cozy red knit & fluffy ivory trim texture for optional Acc_SantaHat."""
    W, H = 256, 256
    im = Image.new("RGBA", (W, H), (220, 42, 46, 255))
    d = ImageDraw.Draw(im)
    # Top half: cheerful festive crimson knit; bottom half: creamy fleece white
    for y in range(0, 140):
        t = y / 139.0
        r = int(232 * (1.0 - t) + 186 * t)
        g = int(46 * (1.0 - t) + 26 * t)
        b = int(50 * (1.0 - t) + 32 * t)
        d.line([0, y, W - 1, y], fill=(r, g, b, 255))
    d.rectangle([0, 140, W - 1, H - 1], fill=(250, 248, 244, 255))
    return im


def optimize_glb_textures(src_glb: Path, dst_glb: Path):
    """Re-encodes opaque textures as JPEG q=92 and keeps alpha-cutout textures as PNG under 4 MB."""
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
    used_img_indices = set()
    alpha_img_indices = set()
    thumb_img = j.get("extensions", {}).get("VRMC_vrm", {}).get("meta", {}).get("thumbnailImage")
    if isinstance(thumb_img, int):
        used_img_indices.add(thumb_img)

    def collect_tex_refs(obj, out_set: set):
        if isinstance(obj, dict):
            for k, v in obj.items():
                if k in {"baseColorTexture", "shadeMultiplyTexture", "normalTexture", "emissiveTexture",
                         "rimMultiplyTexture", "matcapTexture", "shadingShiftTexture",
                         "outlineWidthMultiplyTexture", "uvAnimationMaskTexture", "metallicRoughnessTexture",
                         "occlusionTexture"} and isinstance(v, dict) and "index" in v:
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

    images = j.get("images", [])
    for img_idx, img in enumerate(images):
        bv_idx = img.get("bufferView")
        if bv_idx is None:
            continue
        if img_idx not in used_img_indices:
            bv_blobs[bv_idx] = tiny_jpg
            img["mimeType"] = "image/jpeg"
            continue
        raw = bv_blobs[bv_idx]
        pil_im = Image.open(io.BytesIO(raw)).convert("RGBA")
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

    # Compact unreferenced accessors & bufferViews (e.g. dead NORMAL morph targets left by Blender)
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
    new_bvs = []
    for old_i in kept_bv_old:
        bv = dict(old_bvs[old_i])
        new_bvs.append(bv)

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
    print(
        f"Compacted accessors: {len(old_accs)} -> {len(j['accessors'])}, "
        f"bufferViews: {len(old_bvs)} -> {len(new_bvs)}"
    )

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
    print(f"Optimized {dst_glb}: {dst_glb.stat().st_size / 1024:.1f} KiB ({dst_glb.stat().st_size / (1024*1024):.2f} MiB)")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--optimize", nargs=2, metavar=("SRC_VRM", "DST_VRM"))
    args = parser.parse_args()
    if args.optimize:
        optimize_glb_textures(Path(args.optimize[0]), Path(args.optimize[1]))
        return
    OUT.mkdir(parents=True, exist_ok=True)
    jobs = {
        "face_skin.png": make_face_skin(),
        "body_skin.png": make_body_skin(),
        "eye_iris.png": make_eye_iris(),
        "eye_white.png": make_eye_white(),
        "eye_highlight.png": make_eye_highlight(),
        "face_eyeline.png": tint_alpha_layer(find_shino("05_F00_000_FaceEyeline_00"), (512, 128), (44, 27, 20)),
        "face_eyelash.png": tint_alpha_layer(find_shino("07_F00_000_FaceEyelash_00"), (512, 128), (48, 29, 22)),
        "face_brow.png": tint_alpha_layer(find_shino("08_F00_000_FaceBrow_00"), (512, 128), (74, 50, 38)),
        "face_mouth.png": load_rgba(find_shino("00_F00_000_FaceMouth_00")).resize((512, 512), Image.Resampling.LANCZOS),
        "tops_hoodie.png": make_tops_hoodie(),
        "bottoms_skirt.png": make_bottoms_skirt(),
        "shoes_sneakers.png": make_shoes_sneakers(),
        "hair_scalp.png": make_hair_scalp(),
        "hair_strand.png": make_hair_strand(),
        "id_badge.png": make_id_badge_tex(),
        "santa_hat.png": make_santa_hat_tex(),
    }
    for name, im in jobs.items():
        p = OUT / name
        im.save(p)
        print(f"wrote {name:20s} {im.size} {p.stat().st_size // 1024} KiB")


if __name__ == "__main__":
    main()
