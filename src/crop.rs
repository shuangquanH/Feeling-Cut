use crate::model::Crop;

fn even(v: u32) -> u32 {
    v & !1
}

fn even_min2(v: u32) -> u32 {
    even(v).max(2)
}

/// Allowed crop-box range in source-normalized coordinates: the visible canvas area,
/// which always contains the whole source frame [0,1] and extends past it on one axis
/// when the source and canvas aspects differ.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CropBounds {
    pub x0: f64,
    pub x1: f64,
    pub y0: f64,
    pub y1: f64,
}

pub fn canvas_bounds(asset_w: u32, asset_h: u32, canvas_w: u32, canvas_h: u32) -> CropBounds {
    let sr = asset_w.max(1) as f64 / asset_h.max(1) as f64;
    let cr = canvas_w.max(2) as f64 / canvas_h.max(2) as f64;
    if sr < cr {
        let ext = (cr / sr - 1.0) * 0.5;
        CropBounds { x0: -ext, x1: 1.0 + ext, y0: 0.0, y1: 1.0 }
    } else if sr > cr {
        let ext = (sr / cr - 1.0) * 0.5;
        CropBounds { x0: 0.0, x1: 1.0, y0: -ext, y1: 1.0 + ext }
    } else {
        CropBounds { x0: 0.0, x1: 1.0, y0: 0.0, y1: 1.0 }
    }
}

pub fn clamp_to_bounds(c: Crop, b: CropBounds) -> Crop {
    let w = c.w.clamp(0.001, (b.x1 - b.x0).max(0.001));
    let h = c.h.clamp(0.001, (b.y1 - b.y0).max(0.001));
    let x = c.x.clamp(b.x0, b.x1 - w);
    let y = c.y.clamp(b.y0, b.y1 - h);
    Crop { x, y, w, h }
}

fn dedup_sorted(mut v: Vec<f64>) -> Vec<f64> {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    v.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    v
}

/// Vertical snap lines in source-normalized x: source edges/center plus canvas edges/center.
pub fn snap_targets_x(b: CropBounds) -> Vec<f64> {
    dedup_sorted(vec![b.x0, (b.x0 + b.x1) * 0.5, b.x1, 0.0, 0.5, 1.0])
}

/// Horizontal snap lines in source-normalized y: source edges/center plus canvas edges/center.
pub fn snap_targets_y(b: CropBounds) -> Vec<f64> {
    dedup_sorted(vec![b.y0, (b.y0 + b.y1) * 0.5, b.y1, 0.0, 0.5, 1.0])
}

pub fn snap_to(v: f64, targets: &[f64], tol: f64) -> Option<f64> {
    targets
        .iter()
        .copied()
        .filter(|t| (v - *t).abs() <= tol)
        .min_by(|a, b| (v - *a).abs().partial_cmp(&(v - *b).abs()).unwrap_or(std::cmp::Ordering::Equal))
}

/// Snap a moving box on one axis when its left edge, center, or right edge nears a guide.
/// Returns the adjusted box start along that axis.
pub fn snap_move_axis(pos: f64, size: f64, targets: &[f64], tol: f64) -> f64 {
    let anchors = [pos, pos + size * 0.5, pos + size];
    let mut best: Option<(f64, f64)> = None;
    for a in anchors {
        if let Some(t) = snap_to(a, targets, tol) {
            let delta = t - a;
            if best.map(|(bd, _)| delta.abs() < bd).unwrap_or(true) {
                best = Some((delta.abs(), delta));
            }
        }
    }
    pos + best.map(|(_, d)| d).unwrap_or(0.0)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Zone {
    Nw,
    Ne,
    Sw,
    Se,
    N,
    S,
    W,
    E,
}

impl Zone {
    pub const ALL: [Zone; 8] = [Zone::Nw, Zone::Ne, Zone::Sw, Zone::Se, Zone::N, Zone::S, Zone::W, Zone::E];
    pub fn is_corner(self) -> bool {
        matches!(self, Zone::Nw | Zone::Ne | Zone::Sw | Zone::Se)
    }
}

/// Normalized crop w/h (in source-frame fractions) that yields the preset's pixel aspect.
pub fn ratio_k_for_key(key: &str, asset_w: u32, asset_h: u32) -> Option<f64> {
    let aw = asset_w.max(1) as f64;
    let ah = asset_h.max(1) as f64;
    let pixel = match key {
        "自由" => return None,
        "原始" => aw / ah,
        "1:1" => 1.0,
        "9:16" => 9.0 / 16.0,
        "16:9" => 16.0 / 9.0,
        "4:3" => 4.0 / 3.0,
        "3:4" => 3.0 / 4.0,
        "21:9" => 21.0 / 9.0,
        _ => return None,
    };
    Some(pixel * ah / aw)
}

/// Largest centered source-frame box with normalized w/h = k.
pub fn frame_box(k: f64) -> Crop {
    let k = if k.is_finite() && k > 1e-6 { k } else { 1.0 };
    let (fw, fh) = if k >= 1.0 { (1.0, 1.0 / k) } else { (k, 1.0) };
    Crop {
        x: (1.0 - fw) * 0.5,
        y: (1.0 - fh) * 0.5,
        w: fw,
        h: fh,
    }
    .clamped()
}

/// Default source-frame crop box for a preset key.
pub fn frame_box_for_key(key: &str, asset_w: u32, asset_h: u32) -> Crop {
    match ratio_k_for_key(key, asset_w, asset_h) {
        Some(k) => frame_box(k),
        None => Crop::full(),
    }
}

/// Free-mode resize: the dragged edge/corner follows the pointer while the opposite one stays anchored.
pub fn resize_free_crop(orig: Crop, zone: Zone, px: f64, py: f64, min_w: f64, min_h: f64, b: CropBounds) -> Crop {
    let c = orig.clamped();
    let min_w = min_w.min((b.x1 - b.x0).max(0.001)).clamp(0.001, 0.99);
    let min_h = min_h.min((b.y1 - b.y0).max(0.001)).clamp(0.001, 0.99);
    let (mut x0, mut y0) = (c.x, c.y);
    let (mut x1, mut y1) = (c.x + c.w, c.y + c.h);
    match zone {
        Zone::Nw => {
            x0 = px.min(x1 - min_w).max(b.x0);
            y0 = py.min(y1 - min_h).max(b.y0);
        }
        Zone::Ne => {
            x1 = px.max(x0 + min_w).min(b.x1);
            y0 = py.min(y1 - min_h).max(b.y0);
        }
        Zone::Sw => {
            x0 = px.min(x1 - min_w).max(b.x0);
            y1 = py.max(y0 + min_h).min(b.y1);
        }
        Zone::Se => {
            x1 = px.max(x0 + min_w).min(b.x1);
            y1 = py.max(y0 + min_h).min(b.y1);
        }
        Zone::W => x0 = px.min(x1 - min_w).max(b.x0),
        Zone::E => x1 = px.max(x0 + min_w).min(b.x1),
        Zone::N => y0 = py.min(y1 - min_h).max(b.y0),
        Zone::S => y1 = py.max(y0 + min_h).min(b.y1),
    }
    Crop { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }.clamped()
}

/// Resize the crop box while keeping a fixed normalized w/h ratio. The box may extend
/// outside the source picture but never past the canvas bounds; the opposite edge stays anchored.
pub fn resize_locked_crop(orig: Crop, zone: Zone, px: f64, py: f64, k: f64, min_w: f64, min_h: f64, b: CropBounds) -> Crop {
    let c = orig.clamped();
    let k = if k.is_finite() && k > 1e-9 { k } else { (c.w / c.h).max(1e-9) };
    let (x0, y0) = (c.x, c.y);
    let (x1, y1) = (c.x + c.w, c.y + c.h);
    let (cx, cy) = (c.x + c.w * 0.5, c.y + c.h * 0.5);
    let w_min = (k * min_h.clamp(0.001, 1.0)).max(min_w.clamp(0.001, 1.0));
    let h_max_center = 2.0 * (cy - b.y0).min(b.y1 - cy).max(0.0);
    let w_max_center = 2.0 * (cx - b.x0).min(b.x1 - cx).max(0.0);
    let clamp_span = |v: f64, lo: f64, hi: f64| -> f64 {
        let hi = hi.max(lo);
        let lo = lo.min(hi);
        v.clamp(lo, hi)
    };
    let (w, h, nx, ny) = match zone {
        Zone::E => {
            let w_max = (b.x1 - x0).min(k * h_max_center);
            let w = clamp_span(px - x0, w_min, w_max);
            (w, w / k, x0, cy - w / k * 0.5)
        }
        Zone::W => {
            let w_max = (x1 - b.x0).min(k * h_max_center);
            let w = clamp_span(x1 - px, w_min, w_max);
            (w, w / k, x1 - w, cy - w / k * 0.5)
        }
        Zone::S => {
            let h_max = (b.y1 - y0).min(w_max_center / k);
            let h = clamp_span(py - y0, w_min / k, h_max);
            (h * k, h, cx - h * k * 0.5, y0)
        }
        Zone::N => {
            let h_max = (y1 - b.y0).min(w_max_center / k);
            let h = clamp_span(y1 - py, w_min / k, h_max);
            (h * k, h, cx - h * k * 0.5, y1 - h)
        }
        Zone::Se => {
            let w_max = (b.x1 - x0).min(k * (b.y1 - y0));
            let w = clamp_span(px - x0, w_min, w_max);
            (w, w / k, x0, y0)
        }
        Zone::Sw => {
            let w_max = (x1 - b.x0).min(k * (b.y1 - y0));
            let w = clamp_span(x1 - px, w_min, w_max);
            (w, w / k, x1 - w, y0)
        }
        Zone::Ne => {
            let w_max = (b.x1 - x0).min(k * (y1 - b.y0));
            let w = clamp_span(px - x0, w_min, w_max);
            (w, w / k, x0, y1 - w / k)
        }
        Zone::Nw => {
            let w_max = (x1 - b.x0).min(k * (y1 - b.y0));
            let w = clamp_span(x1 - px, w_min, w_max);
            (w, w / k, x1 - w, y1 - w / k)
        }
    };
    Crop { x: nx, y: ny, w, h }.clamped()
}

pub fn hit_zone(crop: &Crop, px: f64, py: f64, tol_x: f64, tol_y: f64) -> Option<Zone> {
    let x0 = crop.x;
    let y0 = crop.y;
    let x1 = crop.x + crop.w;
    let y1 = crop.y + crop.h;
    let cx = (x0 + x1) * 0.5;
    let cy = (y0 + y1) * 0.5;
    let pts = [
        (Zone::Nw, x0, y0),
        (Zone::Ne, x1, y0),
        (Zone::Sw, x0, y1),
        (Zone::Se, x1, y1),
        (Zone::N, cx, y0),
        (Zone::S, cx, y1),
        (Zone::W, x0, cy),
        (Zone::E, x1, cy),
    ];
    let mut best: Option<(Zone, f64)> = None;
    for (z, hx, hy) in pts {
        let dx = (px - hx).abs();
        let dy = (py - hy).abs();
        if dx <= tol_x && dy <= tol_y {
            let d = dx * dx + dy * dy;
            if best.map(|(_, bd)| d < bd).unwrap_or(true) {
                best = Some((z, d));
            }
        }
    }
    best.map(|(z, _)| z)
}

/// Pixel geometry: the part of the crop box covered by source pixels, placed inside the
/// fitted crop box on the fixed canvas. Areas of the box outside the source stay black.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CropGeometry {
    pub sx: u32,
    pub sy: u32,
    pub sw: u32,
    pub sh: u32,
    pub out_w: u32,
    pub out_h: u32,
    pub pad_x: u32,
    pub pad_y: u32,
    pub pic_w: u32,
    pub pic_h: u32,
}

pub fn crop_geometry(crop: Option<Crop>, asset_w: u32, asset_h: u32, canvas_w: u32, canvas_h: u32) -> CropGeometry {
    let aw = asset_w.max(1);
    let ah = asset_h.max(1);
    let cw = canvas_w.max(2);
    let ch = canvas_h.max(2);
    let c = crop.unwrap_or_else(Crop::full).clamped();
    let empty = CropGeometry { sx: 0, sy: 0, sw: 2, sh: 2, out_w: cw, out_h: ch, pad_x: 0, pad_y: 0, pic_w: 0, pic_h: 0 };
    let ix0 = c.x.max(0.0);
    let iy0 = c.y.max(0.0);
    let ix1 = (c.x + c.w).min(1.0);
    let iy1 = (c.y + c.h).min(1.0);
    if ix1 - ix0 <= 1e-9 || iy1 - iy0 <= 1e-9 {
        return empty;
    }
    let x0 = ((ix0 * aw as f64).round() as u32).min(aw.saturating_sub(2));
    let x1 = ((ix1 * aw as f64).round() as u32).min(aw);
    let y0 = ((iy0 * ah as f64).round() as u32).min(ah.saturating_sub(2));
    let y1 = ((iy1 * ah as f64).round() as u32).min(ah);
    let sx = even(x0.min(aw.saturating_sub(2)));
    let sy = even(y0.min(ah.saturating_sub(2)));
    let sw = even_min2(x1.saturating_sub(sx)).clamp(2, aw.saturating_sub(sx).max(2));
    let sh = even_min2(y1.saturating_sub(sy)).clamp(2, ah.saturating_sub(sy).max(2));
    // Fit the whole crop box (including out-of-picture margins) into the canvas.
    let box_w = c.w * aw as f64;
    let box_h = c.h * ah as f64;
    if !(box_w > 1e-6 && box_h > 1e-6) {
        return empty;
    }
    let scale = (cw as f64 / box_w).min(ch as f64 / box_h);
    let content_w = box_w * scale;
    let content_h = box_h * scale;
    let content_x = (cw as f64 - content_w) * 0.5;
    let content_y = (ch as f64 - content_h) * 0.5;
    // Offset of the in-picture intersection inside the crop box.
    let dx = sx as f64 - c.x * aw as f64;
    let dy = sy as f64 - c.y * ah as f64;
    let pad_x = (content_x + dx * scale).round().clamp(0.0, (cw - 2) as f64) as u32;
    let pad_y = (content_y + dy * scale).round().clamp(0.0, (ch - 2) as f64) as u32;
    let pic_w = even_min2((sw as f64 * scale).round().max(2.0) as u32).clamp(2, cw.saturating_sub(pad_x).max(2));
    let pic_h = even_min2((sh as f64 * scale).round().max(2.0) as u32).clamp(2, ch.saturating_sub(pad_y).max(2));
    CropGeometry { sx, sy, sw, sh, out_w: cw, out_h: ch, pad_x, pad_y, pic_w, pic_h }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-6, "{a} != {b}");
    }

    fn full_bounds() -> CropBounds {
        CropBounds { x0: 0.0, x1: 1.0, y0: 0.0, y1: 1.0 }
    }

    #[test]
    fn free_resize_moves_only_dragged_edges() {
        let base = Crop { x: 0.2, y: 0.2, w: 0.6, h: 0.6 };
        let b = full_bounds();
        let r = resize_free_crop(base, Zone::Se, 0.9, 0.85, 0.02, 0.02, b);
        approx(r.x, 0.2);
        approx(r.y, 0.2);
        approx(r.w, 0.7);
        approx(r.h, 0.65);
        let r2 = resize_free_crop(base, Zone::Nw, 0.1, 0.05, 0.02, 0.02, b);
        approx(r2.x, 0.1);
        approx(r2.y, 0.05);
        approx(r2.x + r2.w, 0.8);
        approx(r2.y + r2.h, 0.8);
        for z in Zone::ALL {
            for (px, py) in [(0.01, 0.01), (0.5, 0.5), (0.99, 0.99)] {
                let out = resize_free_crop(base, z, px, py, 0.02, 0.02, b);
                assert!(out.x >= -1e-9 && out.y >= -1e-9);
                assert!(out.x + out.w <= 1.0 + 1e-9 && out.y + out.h <= 1.0 + 1e-9);
            }
        }
    }

    #[test]
    fn locked_resize_keeps_aspect_and_anchors_opposite_edge() {
        let base = Crop { x: 0.2, y: 0.2, w: 0.6, h: 0.6 };
        let b = full_bounds();
        let k = 0.5625;
        for z in Zone::ALL {
            let r = resize_locked_crop(base, z, 0.9, 0.9, k, 0.01, 0.01, b);
            assert!((r.w / r.h - k).abs() < 1e-6, "{z:?}: {r:?}");
            assert!(r.x >= -1e-9 && r.y >= -1e-9 && r.x + r.w <= 1.0 + 1e-9 && r.y + r.h <= 1.0 + 1e-9);
        }
        let e = resize_locked_crop(base, Zone::E, 0.9, 0.5, k, 0.01, 0.01, b);
        approx(e.x, 0.2);
        let s = resize_locked_crop(base, Zone::S, 0.5, 0.9, k, 0.01, 0.01, b);
        approx(s.y, 0.2);
        let nw = resize_locked_crop(base, Zone::Nw, 0.1, 0.1, k, 0.01, 0.01, b);
        approx(nw.x + nw.w, 0.8);
        approx(nw.y + nw.h, 0.8);
    }

    #[test]
    fn ratio_presets_are_source_pixel_aspects() {
        let sq = frame_box_for_key("1:1", 1920, 1080);
        approx((sq.w * 1920.0) / (sq.h * 1080.0), 1.0);
        assert!((sq.w - 0.5625).abs() < 1e-9 && (sq.h - 1.0).abs() < 1e-9);
        let portrait = frame_box_for_key("9:16", 1920, 1080);
        approx((portrait.w * 1920.0) / (portrait.h * 1080.0), 9.0 / 16.0);
        let wide = frame_box_for_key("4:3", 1440, 1080);
        approx((wide.w * 1440.0) / (wide.h * 1080.0), 4.0 / 3.0);
        let ultra = frame_box_for_key("21:9", 1920, 1080);
        approx((ultra.w * 1920.0) / (ultra.h * 1080.0), 21.0 / 9.0);
        assert!(frame_box_for_key("原始", 1920, 1080).is_full());
    }

    #[test]
    fn crop_geometry_fits_source_region_into_fixed_canvas() {
        let g = crop_geometry(None, 1080, 1080, 1920, 1080);
        assert_eq!((g.sx, g.sy, g.sw, g.sh), (0, 0, 1080, 1080));
        assert_eq!((g.out_w, g.out_h), (1920, 1080));
        assert_eq!((g.pic_w, g.pic_h, g.pad_x, g.pad_y), (1080, 1080, 420, 0));

        let half = Crop { x: 0.5, y: 0.0, w: 0.5, h: 1.0 };
        let g = crop_geometry(Some(half), 1920, 1080, 1920, 1080);
        assert_eq!((g.sx, g.sy, g.sw, g.sh), (960, 0, 960, 1080));
        assert_eq!((g.pic_w, g.pic_h, g.pad_x, g.pad_y), (960, 1080, 480, 0));

        let g = crop_geometry(None, 1920, 1080, 1080, 1920);
        assert_eq!((g.out_w, g.out_h), (1080, 1920));
        assert_eq!((g.pic_w, g.pic_h), (1080, 608));
        assert_eq!((g.pad_x, g.pad_y), (0, 656));

        // Crop box wider than a portrait source: the overhang becomes black side bars.
        let wide = Crop { x: -0.5, y: 0.0, w: 2.0, h: 1.0 };
        let g = crop_geometry(Some(wide), 624, 1024, 1920, 1080);
        assert_eq!((g.sx, g.sy, g.sw, g.sh), (0, 0, 624, 1024));
        assert_eq!((g.out_w, g.out_h), (1920, 1080));
        assert_eq!((g.pad_x, g.pad_y, g.pic_w, g.pic_h), (631, 0, 658, 1080));

        // Crop box entirely outside the source yields a fully black canvas.
        let outside = Crop { x: -0.5, y: 0.0, w: 0.25, h: 1.0 };
        let g = crop_geometry(Some(outside), 624, 1024, 1920, 1080);
        assert_eq!((g.pic_w, g.pic_h), (0, 0));
    }

    #[test]
    fn drag_can_exceed_source_but_stops_at_canvas() {
        let base = Crop { x: 0.2, y: 0.2, w: 0.6, h: 0.6 };
        // 4:3 source inside a 16:9 canvas: the canvas allows 1/6 extra on each side.
        let b = canvas_bounds(1024, 768, 1920, 1080);
        approx(b.x0, -1.0 / 6.0);
        approx(b.x1, 1.0 + 1.0 / 6.0);
        approx(b.y0, 0.0);
        approx(b.y1, 1.0);
        let e = resize_free_crop(base, Zone::E, 1.8, 0.5, 0.02, 0.02, b);
        approx(e.x + e.w, b.x1);
        approx(e.x, 0.2);
        let w = resize_free_crop(base, Zone::W, -0.8, 0.5, 0.02, 0.02, b);
        approx(w.x, b.x0);
        let locked = resize_locked_crop(base, Zone::E, 1.8, 0.5, 1.0, 0.02, 0.02, b);
        approx(locked.x + locked.w, b.x1);
        assert!((locked.w / locked.h - 1.0).abs() < 1e-6);
        assert!(locked.y >= -1e-9 && locked.y + locked.h <= b.y1 + 1e-9);
        // A box extended past full width must not be mistaken for an uncropped frame.
        assert!(!Crop { x: 0.0, y: 0.0, w: 1.2, h: 1.0 }.is_full());
        let clamped = clamp_to_bounds(Crop { x: -1.0, y: -1.0, w: 0.5, h: 0.5 }, b);
        approx(clamped.x, b.x0);
        approx(clamped.y, b.y0);
    }

    #[test]
    fn snapping_targets_cover_picture_edges_centers_and_canvas() {
        let b = canvas_bounds(1024, 768, 1920, 1080);
        let xt = snap_targets_x(b);
        assert!(xt.iter().any(|v| (*v - b.x0).abs() < 1e-9));
        assert!(xt.iter().any(|v| (*v - 0.0).abs() < 1e-9));
        assert!(xt.iter().any(|v| (*v - 0.5).abs() < 1e-9));
        assert!(xt.iter().any(|v| (*v - 1.0).abs() < 1e-9));
        assert!(xt.iter().any(|v| (*v - b.x1).abs() < 1e-9));
        let yt = snap_targets_y(b);
        assert!(yt.iter().any(|v| (*v - 0.5).abs() < 1e-9));
        assert!(snap_to(0.02, &xt, 0.05).unwrap().abs() < 1e-9);
        assert!(snap_to(0.52, &xt, 0.05).unwrap() - 0.5 < 1e-9);
        assert!(snap_to(0.3, &xt, 0.05).is_none());
        // Moving a 0.4-wide box whose center is near 0.5 snaps the center to 0.5.
        let pos = snap_move_axis(0.28, 0.4, &xt, 0.05);
        approx(pos, 0.3);
        // Left edge snapping to canvas left.
        let left = snap_move_axis(-0.15, 0.4, &xt, 0.05);
        approx(left, -1.0 / 6.0);
    }

    #[test]
    fn hit_zone_finds_handles_only() {
        let c = Crop { x: 0.2, y: 0.2, w: 0.6, h: 0.6 };
        assert_eq!(hit_zone(&c, 0.2, 0.2, 0.03, 0.03), Some(Zone::Nw));
        assert_eq!(hit_zone(&c, 0.5, 0.8, 0.03, 0.03), Some(Zone::S));
        assert_eq!(hit_zone(&c, 0.35, 0.2, 0.03, 0.03), None);
    }
}
