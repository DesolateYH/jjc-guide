use crate::config::SlotRect;
use crate::icons::IconLibrary;
use image::{GrayImage, RgbaImage};
use serde::Serialize;

/// 圆形掩码半径相对模板短边的比例：忽略方形模板四角的背景/描边。
const MASK_RADIUS_RATIO: f32 = 0.44;

/// 归一化互相关(NCC)匹配，返回 best (id, name, score)
pub fn match_slot(slot: &GrayImage, lib: &IconLibrary) -> Option<(String, String, f32)> {
    let (sw, sh) = (slot.width(), slot.height());
    let mut best: Option<(String, String, f32)> = None;
    for (meta, tpl) in &lib.templates {
        let (tw, th) = (tpl.width(), tpl.height());
        if tw == 0 || th == 0 || tw > sw || th > sh {
            continue;
        }
        let mut mean_t = 0f32;
        let mut count = 0f32;
        for y in 0..th {
            for x in 0..tw {
                mean_t += tpl.get_pixel(x, y).0[0] as f32;
                count += 1.0;
            }
        }
        mean_t /= count;
        // 在 slot 上滑动窗口，取最大 NCC
        let mut local_best = -1f32;
        for y in 0..=(sh - th) {
            for x in 0..=(sw - tw) {
                let mut mean_s = 0f32;
                let mut num = 0f32;
                let mut den_s = 0f32;
                let mut den_t = 0f32;
                for j in 0..th {
                    for i in 0..tw {
                        let s = slot.get_pixel(x + i, y + j).0[0] as f32;
                        let t = tpl.get_pixel(i, j).0[0] as f32;
                        mean_s += s;
                        num += s * t;
                        den_t += (t - mean_t) * (t - mean_t);
                    }
                }
                mean_s /= count;
                for j in 0..th {
                    for i in 0..tw {
                        let s = slot.get_pixel(x + i, y + j).0[0] as f32;
                        den_s += (s - mean_s) * (s - mean_s);
                    }
                }
                // 常量图（方差为 0）时 NCC 无定义，跳过该窗口。
                if den_s > 0.0 && den_t > 0.0 {
                    let ncc = (num - count * mean_s * mean_t) / (den_s.sqrt() * den_t.sqrt());
                    if ncc > local_best {
                        local_best = ncc;
                    }
                }
            }
        }
        if local_best > best.as_ref().map(|b| b.2).unwrap_or(-1.0) {
            best = Some((meta.id.clone(), meta.name.clone(), local_best));
        }
    }
    best
}

/// 圆形掩码 NCC 匹配：只用模板中心圆内的像素（半径 `0.44 * min(tw, th)`），
/// 忽略方形模板四角的背景/描边差异。模板大于槽位时安全跳过；
/// 最高分低于 `min_score` 时返回 None。
///
/// 与 [`match_slot`] 的区别：每个模板只在掩码内统计均值/方差，并且只在这些
/// 像素上计算相关系数，因此 38px 的圆形技能槽可以用 33px 的方形图标模板匹配。
pub fn match_icon_slot(
    slot: &GrayImage,
    lib: &IconLibrary,
    min_score: f32,
) -> Option<(String, String, f32)> {
    let (sw, sh) = (slot.width(), slot.height());
    let mut best: Option<(String, String, f32)> = None;

    for (meta, tpl) in &lib.templates {
        let (tw, th) = (tpl.width(), tpl.height());
        if tw == 0 || th == 0 || tw > sw || th > sh {
            continue;
        }

        // 以模板几何中心为圆心，像素中心参与距离计算。
        let cx = tw as f32 / 2.0;
        let cy = th as f32 / 2.0;
        let radius = MASK_RADIUS_RATIO * tw.min(th) as f32;
        let radius_sq = radius * radius;

        let mut mask: Vec<(u32, u32)> = Vec::new();
        let mut sum_t = 0f32;
        for y in 0..th {
            for x in 0..tw {
                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                if dx * dx + dy * dy <= radius_sq {
                    mask.push((x, y));
                    sum_t += tpl.get_pixel(x, y).0[0] as f32;
                }
            }
        }
        let n = mask.len() as f32;
        if n == 0.0 {
            continue;
        }

        // 模板均值/方差每个模板只算一次。
        let mean_t = sum_t / n;
        let mut var_t = 0f32;
        for &(x, y) in &mask {
            let t = tpl.get_pixel(x, y).0[0] as f32;
            var_t += (t - mean_t) * (t - mean_t);
        }
        // 常量模板的 NCC 无定义。
        if var_t <= 1e-6 {
            continue;
        }

        let mut local_best = f32::NEG_INFINITY;
        for oy in 0..=(sh - th) {
            for ox in 0..=(sw - tw) {
                let mut sum_s = 0f32;
                let mut sum_st = 0f32;
                for &(x, y) in &mask {
                    let s = slot.get_pixel(ox + x, oy + y).0[0] as f32;
                    let t = tpl.get_pixel(x, y).0[0] as f32;
                    sum_s += s;
                    sum_st += s * t;
                }
                let mean_s = sum_s / n;

                let mut var_s = 0f32;
                for &(x, y) in &mask {
                    let s = slot.get_pixel(ox + x, oy + y).0[0] as f32;
                    var_s += (s - mean_s) * (s - mean_s);
                }
                // 槽位窗口在掩码内是常量时 NCC 无定义，跳过。
                if var_s <= 1e-6 {
                    continue;
                }

                let cov = sum_st - n * mean_s * mean_t;
                let ncc = (cov / (var_s.sqrt() * var_t.sqrt())).clamp(-1.0, 1.0);
                if ncc > local_best {
                    local_best = ncc;
                }
            }
        }

        if local_best.is_finite()
            && local_best >= min_score
            && local_best > best.as_ref().map(|b| b.2).unwrap_or(-2.0)
        {
            best = Some((meta.id.clone(), meta.name.clone(), local_best));
        }
    }

    best
}

/// 与 [`match_slot`] 相同，但分数低于 `min_score` 时视为未命中并返回 None。
pub fn match_slot_with_threshold(
    slot: &GrayImage,
    lib: &IconLibrary,
    min_score: f32,
) -> Option<(String, String, f32)> {
    let best = match_slot(slot, lib)?;
    if best.2.is_finite() && best.2 >= min_score {
        Some(best)
    } else {
        None
    }
}

fn scaled_edge(v: f32, len: u32) -> u32 {
    (v * len as f32).round().clamp(0.0, len as f32) as u32
}

/// 按归一化矩形裁切灰度图；越界部分自动裁掉，无效/零面积矩形返回 None。
///
/// 注意：槽位坐标目前没有用真实截图校准，调用方应只使用人工标定后的矩形。
pub fn crop_normalized(img: &GrayImage, rect: &SlotRect) -> Option<GrayImage> {
    let rect = rect.clamped()?;
    let (iw, ih) = (img.width(), img.height());
    if iw == 0 || ih == 0 {
        return None;
    }
    let x0 = scaled_edge(rect.x, iw);
    let y0 = scaled_edge(rect.y, ih);
    let x1 = scaled_edge(rect.x + rect.w, iw);
    let y1 = scaled_edge(rect.y + rect.h, ih);
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let (w, h) = (x1 - x0, y1 - y0);
    let mut out = GrayImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            out.put_pixel(x, y, *img.get_pixel(x0 + x, y0 + y));
        }
    }
    Some(out)
}

/// 单个槽位的识别结果。未命中时 `name`/`id` 为 None，`score` 为 0.0。
#[derive(Debug, Clone, Serialize)]
pub struct SlotMatch {
    pub name: Option<String>,
    pub id: Option<String>,
    pub score: f32,
}

/// 对整屏 RGBA 截图逐槽识别，返回项数与 `rects` 一致。
pub fn recognize_slots(
    shot: &RgbaImage,
    lib: &IconLibrary,
    rects: &[SlotRect],
    min_score: f32,
) -> Vec<SlotMatch> {
    let gray = image::DynamicImage::ImageRgba8(shot.clone()).to_luma8();
    rects
        .iter()
        .map(|rect| {
            let slot = match crop_normalized(&gray, rect) {
                Some(s) => s,
                None => return SlotMatch { name: None, id: None, score: 0.0 },
            };
            match match_icon_slot(&slot, lib, min_score) {
                Some((id, name, score)) => SlotMatch { name: Some(name), id: Some(id), score },
                None => SlotMatch { name: None, id: None, score: 0.0 },
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::icons::{IconLibrary, IconMeta};

    fn lib_with_patch() -> IconLibrary {
        // 用有方差的梯度图做模板：常量模板会让 den_t == 0，NCC 无定义，
        // 导致恒等匹配也取不到分数（match_slot 返回 None）。
        let mut tpl = GrayImage::new(4, 4);
        for y in 0..4 {
            for x in 0..4 {
                tpl.put_pixel(x, y, image::Luma([(x * 60 + y * 15) as u8]));
            }
        }
        IconLibrary {
            templates: vec![(
                IconMeta {
                    id: "a".into(),
                    name: "测试心法".into(),
                    file: "a.png".into(),
                },
                tpl,
            )],
            by_id: vec![("a".into(), "测试心法".into())].into_iter().collect(),
        }
    }

    #[test]
    fn matches_exact_template() {
        let slot = lib_with_patch().templates[0].1.clone();
        let r = match_slot(&slot, &lib_with_patch()).unwrap();
        assert_eq!(r.1, "测试心法");
        assert!(r.2 > 0.99);
    }

    #[test]
    fn low_similarity_still_returns_best_with_low_score() {
        // 常量 slot 的方差 den_s == 0，NCC 无定义 -> 该窗口被跳过 -> best 为 None。
        let mut slot = GrayImage::new(4, 4);
        for y in 0..4 {
            for x in 0..4 {
                slot.put_pixel(x, y, image::Luma([10u8]));
            }
        }
        let r = match_slot(&slot, &lib_with_patch());
        assert!(r.is_none() || r.unwrap().2 < 0.5);
    }

    fn lib_with(tpl: GrayImage) -> IconLibrary {
        IconLibrary {
            templates: vec![(
                IconMeta {
                    id: "tpl".into(),
                    name: "测试心法".into(),
                    file: "tpl.png".into(),
                },
                tpl,
            )],
            by_id: vec![("tpl".into(), "测试心法".into())].into_iter().collect(),
        }
    }

    fn gradient_template() -> GrayImage {
        let mut tpl = GrayImage::new(6, 6);
        for y in 0..6 {
            for x in 0..6 {
                tpl.put_pixel(x, y, image::Luma([(20 + x * 25 + y * 7) as u8]));
            }
        }
        tpl
    }

    fn paste_template(shot: &mut RgbaImage, tpl: &GrayImage, ox: u32, oy: u32) {
        for y in 0..tpl.height() {
            for x in 0..tpl.width() {
                let v = tpl.get_pixel(x, y).0[0];
                shot.put_pixel(ox + x, oy + y, image::Rgba([v, v, v, 255]));
            }
        }
    }

    fn paste_gray(dst: &mut GrayImage, tpl: &GrayImage, ox: u32, oy: u32) {
        for y in 0..tpl.height() {
            for x in 0..tpl.width() {
                dst.put_pixel(ox + x, oy + y, *tpl.get_pixel(x, y));
            }
        }
    }

    /// 33x33 方形图标模板：圆内有纹理、圆外的方角为 0（模拟透明角落）。
    fn masked_template(size: u32) -> GrayImage {
        let mut tpl = GrayImage::new(size, size);
        let center = size as f32 / 2.0;
        let radius = MASK_RADIUS_RATIO * size as f32;
        let radius_sq = radius * radius;
        for y in 0..size {
            for x in 0..size {
                let dx = x as f32 + 0.5 - center;
                let dy = y as f32 + 0.5 - center;
                let v = if dx * dx + dy * dy <= radius_sq {
                    (40 + (x * 29 + y * 47) % 180) as u8
                } else {
                    0
                };
                tpl.put_pixel(x, y, image::Luma([v]));
            }
        }
        tpl
    }

    fn dark_icon_slot(tpl: &GrayImage, offset: u32) -> GrayImage {
        let mut slot = GrayImage::from_pixel(38, 38, image::Luma([30]));
        paste_gray(&mut slot, tpl, offset, offset);
        slot
    }

    #[test]
    fn icon_slot_matches_33px_template_in_38px_slot() {
        let tpl = masked_template(33);
        let lib = lib_with(tpl.clone());
        let slot = dark_icon_slot(&tpl, 3);

        let got = match_icon_slot(&slot, &lib, 0.6).expect("33px 模板应匹配 38px 槽位");
        assert_eq!(got.0, "tpl");
        assert_eq!(got.1, "测试心法");
        assert!(got.2 > 0.75, "score = {}", got.2);
        // 超过满分 1.0 的阈值必须返回 None。
        assert!(match_icon_slot(&slot, &lib, 1.01).is_none());
    }

    #[test]
    fn icon_slot_rejects_flat_slot() {
        let lib = lib_with(masked_template(33));
        let slot = GrayImage::from_pixel(38, 38, image::Luma([30]));

        // 纯色槽位在圆掩码内方差为 0，NCC 无定义；即使阈值放到最低也不命中。
        assert!(match_icon_slot(&slot, &lib, 0.0).is_none());
    }

    #[test]
    fn icon_slot_ignores_corner_differences() {
        let tpl = masked_template(33);
        let lib = lib_with(tpl.clone());
        let mut slot = dark_icon_slot(&tpl, 3);

        // 只改粘贴区域四个 5x5 角块；它们全部落在半径 0.44*33 ≈ 14.5 的圆外。
        for &(cx, cy) in &[(3u32, 3u32), (31, 3), (3, 31), (31, 31)] {
            for y in 0..5 {
                for x in 0..5 {
                    slot.put_pixel(cx + x, cy + y, image::Luma([220]));
                }
            }
        }

        let masked = match_icon_slot(&slot, &lib, 0.6).expect("角落差异应被圆掩码忽略");
        assert!(masked.2 > 0.75, "masked score = {}", masked.2);

        // 对照：同一份图走无掩码的旧匹配会因角落差异跌破 0.75，证明掩码生效。
        let unmasked = match_slot(&slot, &lib).expect("模板仍有方差");
        assert!(
            unmasked.2 < 0.75,
            "unmasked score = {}, masked score = {}",
            unmasked.2,
            masked.2
        );
    }

    #[test]
    fn icon_slot_skips_template_larger_than_slot() {
        let lib = lib_with(masked_template(48));
        let slot = GrayImage::from_pixel(38, 38, image::Luma([30]));

        assert!(match_icon_slot(&slot, &lib, 0.0).is_none());
    }

    #[test]
    fn threshold_filters_low_score() {
        let tpl = gradient_template();
        let lib = lib_with(tpl.clone());
        assert!(match_slot_with_threshold(&tpl, &lib, 0.99).is_some());
        assert!(match_slot_with_threshold(&tpl, &lib, 1.01).is_none());
    }

    #[test]
    fn crop_normalized_clamps_and_rejects_invalid() {
        let img = GrayImage::new(100, 50);
        let cropped =
            crop_normalized(&img, &SlotRect { x: 0.5, y: 0.0, w: 0.5, h: 1.0 }).unwrap();
        assert_eq!((cropped.width(), cropped.height()), (50, 50));

        // 越界矩形裁到画面内，而不是 panic。
        let clamped =
            crop_normalized(&img, &SlotRect { x: 0.9, y: 0.0, w: 0.5, h: 1.0 }).unwrap();
        assert_eq!((clamped.width(), clamped.height()), (10, 50));

        assert!(crop_normalized(&img, &SlotRect { x: 0.0, y: 0.0, w: 0.0, h: 0.5 }).is_none());
        assert!(
            crop_normalized(&img, &SlotRect { x: 0.0, y: 0.0, w: f32::NAN, h: 0.5 }).is_none()
        );
    }

    #[test]
    fn recognizes_three_slots_with_blank_middle() {
        let tpl = gradient_template();
        let lib = lib_with(tpl.clone());

        let mut shot = RgbaImage::new(300, 120);
        for px in shot.pixels_mut() {
            *px = image::Rgba([30, 30, 30, 255]);
        }
        // 第 1、3 槽贴入模板；第 2 槽保持纯色，NCC 无定义 -> 未命中。
        paste_template(&mut shot, &tpl, 10, 10);
        paste_template(&mut shot, &tpl, 210, 50);

        let rects = vec![
            SlotRect { x: 0.0, y: 0.0, w: 0.33, h: 1.0 },
            SlotRect { x: 0.33, y: 0.0, w: 0.34, h: 1.0 },
            SlotRect { x: 0.67, y: 0.0, w: 0.33, h: 1.0 },
        ];
        let got = recognize_slots(&shot, &lib, &rects, 0.6);
        assert_eq!(got.len(), 3);
        assert_eq!(got[0].name.as_deref(), Some("测试心法"));
        assert!(got[0].score > 0.99);
        assert!(got[1].name.is_none());
        assert_eq!(got[1].score, 0.0);
        assert_eq!(got[2].name.as_deref(), Some("测试心法"));
        assert!(got[2].score > 0.99);
    }

    #[test]
    fn recognizes_seven_of_nine_talent_slots() {
        let tpl = gradient_template();
        let lib = lib_with(tpl.clone());
        let mut shot = RgbaImage::new(900, 120);
        for px in shot.pixels_mut() {
            *px = image::Rgba([30, 30, 30, 255]);
        }
        // 9 槽等距排列，第 3、6 槽留空（0 基索引 2、5）-> 7 命中 2 未命中。
        for i in 0..9u32 {
            if i == 2 || i == 5 {
                continue;
            }
            paste_template(&mut shot, &tpl, 10 + i * 95, 40);
        }
        let rects: Vec<SlotRect> = (0..9)
            .map(|i| SlotRect {
                x: (10 + i * 95) as f32 / 900.0,
                y: 40.0 / 120.0,
                w: 38.0 / 900.0,
                h: 38.0 / 120.0,
            })
            .collect();
        let got = recognize_slots(&shot, &lib, &rects, 0.6);
        assert_eq!(got.len(), 9);
        assert_eq!(got.iter().filter(|m| m.name.is_some()).count(), 7);
        assert!(got[2].name.is_none() && got[5].name.is_none());
        assert_eq!(got[2].score, 0.0, "未命中槽 score 归零");
    }
}
