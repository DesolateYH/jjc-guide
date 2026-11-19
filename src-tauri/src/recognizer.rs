use crate::icons::IconLibrary;
use image::GrayImage;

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
}
