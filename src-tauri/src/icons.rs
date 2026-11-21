use image::{GrayImage, RgbaImage};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::PathBuf;

/// 图标透明区域统一铺在这个深灰底色上，与游戏内技能面板背景一致，
/// 避免透明像素被 `to_luma8()` 当成纯黑，导致模板与截图的暗部方差不一致。
const ICON_BG: u8 = 30;

#[derive(Debug, Deserialize, Clone)]
pub struct IconMeta {
    pub id: String,
    pub name: String,
    pub file: String,
}

pub struct IconLibrary {
    pub templates: Vec<(IconMeta, GrayImage)>,
    pub by_id: HashMap<String, String>, // id -> 中文名
}

impl IconLibrary {
    pub fn load(root: &str) -> Self {
        let root = PathBuf::from(root);
        let meta_s = std::fs::read_to_string(root.join("icons.json")).expect("icons.json");
        let metas: Vec<IconMeta> = serde_json::from_str(&meta_s).expect("parse icons.json");
        let mut templates = vec![];
        let mut by_id = HashMap::new();
        for m in metas {
            let rgba = image::open(root.join(&m.file))
                .expect("open icon")
                .to_rgba8();
            let (w, h) = (rgba.width(), rgba.height());
            let mut composited = RgbaImage::new(w, h);
            let bg = ICON_BG as u32;
            for (x, y, px) in rgba.enumerate_pixels() {
                let alpha = px[3] as u32;
                // 逐通道按 alpha 混合到深灰底，再统一转灰度（舍入到最近整数）。
                let blend = |c: u8| -> u8 {
                    ((c as u32 * alpha + bg * (255 - alpha) + 127) / 255) as u8
                };
                composited.put_pixel(
                    x,
                    y,
                    image::Rgba([
                        blend(px[0]),
                        blend(px[1]),
                        blend(px[2]),
                        255, // 合成后完全不透明
                    ]),
                );
            }
            let img = image::DynamicImage::ImageRgba8(composited).to_luma8();
            by_id.insert(m.id.clone(), m.name.clone());
            templates.push((m, img));
        }
        Self { templates, by_id }
    }
}
