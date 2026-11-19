use image::GrayImage;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::PathBuf;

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
            let img = image::open(root.join(&m.file)).expect("open icon").to_luma8();
            by_id.insert(m.id.clone(), m.name.clone());
            templates.push((m, img));
        }
        Self { templates, by_id }
    }
}
