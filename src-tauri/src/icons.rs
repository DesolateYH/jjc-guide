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
    /// 读取 `<root>/icons.json`；沿用旧的 panic 语义（调用方是内置数据目录）。
    pub fn load(root: &str) -> Self {
        Self::try_load(root, "icons.json")
            .unwrap_or_else(|e| panic!("{e}"))
    }

    /// 读取 `<root>/<meta_file>`；文件缺失/损坏/图片打不开都返回 Err，不 panic。
    /// 奇穴图标库（talent_icons.json）走这里：目录可能尚未标定生成。
    pub fn try_load(root: &str, meta_file: &str) -> Result<Self, String> {
        let root = PathBuf::from(root);
        let meta_path = root.join(meta_file);
        let meta_s = std::fs::read_to_string(&meta_path)
            .map_err(|e| format!("读取 {} 失败：{e}", meta_path.display()))?;
        let metas: Vec<IconMeta> = serde_json::from_str(&meta_s)
            .map_err(|e| format!("解析 {} 失败：{e}", meta_path.display()))?;
        let mut templates = vec![];
        let mut by_id = HashMap::new();
        for m in metas {
            let path = root.join(&m.file);
            let rgba = image::open(&path)
                .map_err(|e| format!("打开 {} 失败：{e}", path.display()))?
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
        Ok(Self { templates, by_id })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn try_load_missing_meta_returns_err_not_panic() {
        let dir = std::env::temp_dir().join(format!("jjc-no-icons-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let r = IconLibrary::try_load(dir.to_str().unwrap(), "talent_icons.json");
        assert!(r.is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn try_load_reads_talent_meta() {
        let dir = std::env::temp_dir().join(format!("jjc-talent-icons-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("天策")).unwrap();
        let img = RgbaImage::from_pixel(4, 4, image::Rgba([200, 100, 50, 255]));
        img.save(dir.join("天策/青阳.png")).unwrap();
        std::fs::write(
            dir.join("talent_icons.json"),
            r#"[{"id":"天策/青阳","name":"青阳","file":"天策/青阳.png"}]"#,
        )
        .unwrap();
        let lib = IconLibrary::try_load(dir.to_str().unwrap(), "talent_icons.json").unwrap();
        assert_eq!(lib.templates.len(), 1);
        assert_eq!(lib.by_id.get("天策/青阳").map(String::as_str), Some("青阳"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
