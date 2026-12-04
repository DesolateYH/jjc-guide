//! 奇穴面板真实截图回归测试。
//!
//! 样本：
//! - `tests/fixtures/talent_panel_cangyun.png`：真实 2v2 对局，苍云·分山劲，
//!   9 个奇穴全部可见（与现有 1920x1080 阵容档案同一场次）。
//! - `tests/fixtures/talent_panel_qichun.png`：另一场次，纯阳·紫霞功（气纯）。
//!   该场次面板比苍云样本约大 3.5%、整体下移约 13px——用于验证 60x60 运行时
//!   槽位能在槽内滑动搜索到 38x38 模板，从而吸收面板位置/缩放偏差。
//!
//! 两张截图都是 1920x1080 桌面捕获（PNG 高 1079px），坐标按 1920x1080 档案归一化。

use std::path::PathBuf;

use jjc_guide_lib::config::default_talent_profiles;
use jjc_guide_lib::icons::IconLibrary;
use jjc_guide_lib::recognizer::recognize_slots;

fn project_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("src-tauri 应有父目录（项目根）")
        .to_path_buf()
}

fn recognize_fixture(fixture: &str) -> Vec<(String, f32)> {
    let root = project_root();
    let shot = image::open(root.join("tests/fixtures").join(fixture))
        .unwrap_or_else(|e| panic!("读取样本 {fixture} 失败：{e}"))
        .to_rgba8();
    let lib_root = root.join("data/talent_icons");
    let lib = IconLibrary::try_load(lib_root.to_str().expect("路径应为 UTF-8"), "talent_icons.json")
        .expect("奇穴模板库应可加载");
    let profiles = default_talent_profiles();
    let rects = profiles.get("1920x1080").expect("1920x1080 奇穴档案应存在");
    recognize_slots(&shot, &lib, rects, 0.6)
        .into_iter()
        .map(|m| (m.name.unwrap_or_else(|| "未知".to_string()), m.score))
        .collect()
}

fn assert_slots(fixture: &str, expected: &[&str]) {
    let found = recognize_fixture(fixture);
    assert_eq!(found.len(), expected.len(), "{fixture} 槽位数不符");
    for (i, (name, score)) in found.iter().enumerate() {
        assert_eq!(
            name, expected[i],
            "{fixture} 槽 {} 识别为 {name}（分数 {score:.4}），期望 {}",
            i + 1,
            expected[i]
        );
        assert!(
            *score >= 0.6,
            "{fixture} 槽 {} {name} 分数 {score:.4} 低于阈值 0.6",
            i + 1
        );
        println!("{fixture} slot{}: {name} {score:.4}", i + 1);
    }
}

#[test]
fn recognizes_nine_cangyun_talents_from_real_panel_screenshot() {
    assert_slots(
        "talent_panel_cangyun.png",
        &["绝返", "血魄", "偃守孤旌", "残楼", "嗜血", "断马摧城", "麾远", "残裂", "刀煞"],
    );
}

#[test]
fn recognizes_nine_qichun_talents_across_panel_offset() {
    assert_slots(
        "talent_panel_qichun.png",
        &["洞渊", "八卦洞玄", "跬步", "自化", "心固", "不竭", "羽化", "定心", "临风"],
    );
}

#[test]
fn recognizes_nine_tiance_talents_from_real_panel_screenshot() {
    assert_slots(
        "talent_panel_tiance.png",
        &["破重围", "长征", "飞将", "连营", "力破万钧", "激雷", "战心", "龙血", "风虎"],
    );
}
