//! 真实截图识别回归测试。
//!
//! 样本：`tests/fixtures/shot_1920x1032_desert.png`（真实剑网3 3v3 截图，
//! 1920x1032 窗口模式）。敌方队伍面板位于右下角，三个 38x38 槽位的像素
//! 左上角分别为 (1748, 802)、(1748, 845)、(1748, 888)。
//!
//! 标注（`tests/fixtures/labels.json`）：槽位 1 = 奶花，槽位 2 = 冰心，
//! 槽位 3 = null（本样本只有 2 名敌人，第三个槽位落在面板下方背景上）。
//!
//! 运行方式（需要可用的 Rust 工具链）：
//!
//! ```text
//! cd src-tauri
//! cargo test --test recognition_real -- --nocapture
//! ```
//!
//! 校准说明与实测分数见 `docs/recognition-calibration.md`。

use std::path::PathBuf;

use jjc_guide_lib::config::SlotRect;
use jjc_guide_lib::icons::IconLibrary;
use jjc_guide_lib::recognizer::{recognize_slots, SlotMatch};

/// 样本截图的原始像素尺寸。
const SHOT_W: f32 = 1920.0;
const SHOT_H: f32 = 1032.0;
/// 槽位图标边长（像素）。
const SLOT_SIZE: f32 = 38.0;
/// 低于该分数视为未识别。校准实测前两名分别为 0.838 / 0.893，背景为 0.261。
const MIN_SCORE: f32 = 0.6;

/// 仓库根目录：`CARGO_MANIFEST_DIR` 指向 `src-tauri`，其父目录即项目根。
fn project_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("src-tauri 应有父目录（项目根）")
        .to_path_buf()
}

/// 由像素坐标构造归一化槽位矩形。
fn slot_rect(x: f32, y: f32) -> SlotRect {
    SlotRect {
        x: x / SHOT_W,
        y: y / SHOT_H,
        w: SLOT_SIZE / SHOT_W,
        h: SLOT_SIZE / SHOT_H,
    }
}

/// 失败时输出全部槽位的实际名称与分数，便于判断是坐标、模板还是阈值问题。
fn describe(matches: &[SlotMatch]) -> String {
    matches
        .iter()
        .enumerate()
        .map(|(i, m)| {
            format!(
                "slot{}: name={:?}, id={:?}, score={:.4}",
                i + 1,
                m.name,
                m.id,
                m.score
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

#[test]
fn recognizes_naihua_bingxin_from_real_desert_screenshot() {
    let root = project_root();

    let icons_dir = root.join("data/icons");
    let lib = IconLibrary::load(icons_dir.to_str().expect("data/icons 路径应为 UTF-8"));
    assert!(
        !lib.templates.is_empty(),
        "图标库为空：{}（应包含 25 心法 x 33/48/64 px 模板）",
        icons_dir.display()
    );

    let shot_path = root.join("tests/fixtures/shot_1920x1032_desert.png");
    let shot = image::open(&shot_path)
        .unwrap_or_else(|err| panic!("无法打开真实截图 {}: {err}", shot_path.display()))
        .to_rgba8();
    assert_eq!(
        (shot.width(), shot.height()),
        (SHOT_W as u32, SHOT_H as u32),
        "样本尺寸变了，需要重新标定槽位坐标：{}",
        shot_path.display()
    );

    // 与 tests/fixtures/slots-1920x1032.json 及 config::default_slot_profiles 一致。
    let rects = vec![
        slot_rect(1748.0, 802.0),
        slot_rect(1748.0, 845.0),
        slot_rect(1748.0, 888.0),
    ];

    let got = recognize_slots(&shot, &lib, &rects, MIN_SCORE);
    let detail = describe(&got);

    assert_eq!(
        got.len(),
        3,
        "应返回 3 个槽位结果，实际 {} 个；{detail}",
        got.len()
    );

    assert_eq!(
        got[0].name.as_deref(),
        Some("奶花"),
        "槽位 1 应识别为「奶花」；{detail}"
    );
    assert!(
        got[0].score > MIN_SCORE,
        "槽位 1「奶花」分数应 > {MIN_SCORE}；{detail}"
    );

    assert_eq!(
        got[1].name.as_deref(),
        Some("冰心"),
        "槽位 2 应识别为「冰心」；{detail}"
    );
    assert!(
        got[1].score > MIN_SCORE,
        "槽位 2「冰心」分数应 > {MIN_SCORE}；{detail}"
    );

    assert_eq!(
        got[2].name, None,
        "槽位 3 是面板下方背景，应拒识（低于 {MIN_SCORE}）；{detail}"
    );
}
