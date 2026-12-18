use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::str::FromStr;
use tauri_plugin_global_shortcut::Shortcut;

fn default_talent_hotkey() -> String {
    "Ctrl+Shift+T".into()
}

/// 敌方头像槽位的归一化矩形，坐标相对整屏，取值 0.0..=1.0。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlotRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl SlotRect {
    /// 矩形是否可安全用于裁切：坐标有限、宽高为正，且完整落在 0.0..=1.0 内。
    pub fn valid(&self) -> bool {
        if ![self.x, self.y, self.w, self.h].iter().all(|v| v.is_finite()) {
            return false;
        }
        self.w > 0.0
            && self.h > 0.0
            && self.x >= 0.0
            && self.y >= 0.0
            && self.x + self.w <= 1.0
            && self.y + self.h <= 1.0
    }

    /// 将越界矩形裁到画面内；非有限值或裁切后零面积时返回 None。
    pub fn clamped(&self) -> Option<SlotRect> {
        if ![self.x, self.y, self.w, self.h].iter().all(|v| v.is_finite()) {
            return None;
        }
        if self.w <= 0.0 || self.h <= 0.0 {
            return None;
        }
        let x0 = self.x.clamp(0.0, 1.0);
        let y0 = self.y.clamp(0.0, 1.0);
        let x1 = (self.x + self.w).clamp(0.0, 1.0);
        let y1 = (self.y + self.h).clamp(0.0, 1.0);
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        Some(SlotRect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 })
    }
}

/// 按 1920 宽屏截图标定的敌方头像槽位档案：同列三行，图标 38x38。
/// 键为运行时截图尺寸（`"宽x高"`），值为槽位 1/2/3 的归一化矩形。
pub fn default_slot_profiles() -> HashMap<String, Vec<SlotRect>> {
    // 实测 1920x1032 截图：图标左上角 x=1748，y=802/845/888，边长 38。
    let x: f32 = 1748.0 / 1920.0;
    let w: f32 = 38.0 / 1920.0;
    let mut profiles = HashMap::new();
    profiles.insert(
        "1920x1032".to_string(),
        slot_column(x, w, [802.0, 845.0, 888.0], 1032.0),
    );
    // 1080 高屏幕上的窗口游戏：沿用同样的绝对像素 y，窗口贴顶时不会整体偏移。
    profiles.insert(
        "1920x1080".to_string(),
        slot_column(x, w, [802.0, 845.0, 888.0], 1080.0),
    );
    profiles
}

fn slot_column(x: f32, w: f32, pixel_ys: [f32; 3], screen_height: f32) -> Vec<SlotRect> {
    pixel_ys
        .into_iter()
        .map(|y| SlotRect {
            x,
            y: y / screen_height,
            w,
            h: 38.0 / screen_height,
        })
        .collect()
}

/// 奇穴面板槽位档案：键为运行时截图尺寸，值为面板 9 个奇穴槽的归一化矩形。
/// 坐标来自真实面板截图（1920x1080 捕获）：图标 38x38，槽中心间距约 69.5px，
/// 9 槽整体水平居中（中心 x=960）。
///
/// 实测不同场次的面板存在约 3.5% 缩放和 ±13px 纵向位移，因此运行时槽位放大到
/// 60x60（模板仍为 38x38）——`match_icon_slot` 会在槽内滑动搜索模板，从而吸收
/// 这些偏差；槽宽 60 < 槽间距 69.5，不会串到相邻奇穴。
pub fn default_talent_profiles() -> HashMap<String, Vec<SlotRect>> {
    // 槽中心 x：682 + 69.5*i；槽位取中心左右各 30px（模板 38px 可在其中滑动）。
    let centers: [f32; 9] = [
        682.0, 751.5, 821.0, 890.5, 960.0, 1029.5, 1099.0, 1168.5, 1238.0,
    ];
    // 纵向取两场实测中心（530 / 543）的中点，槽高 60 覆盖两端的模板偏移。
    let center_y: f32 = 536.5;
    let mut profiles = HashMap::new();
    profiles.insert(
        "1920x1080".to_string(),
        centers
            .iter()
            .map(|&cx| SlotRect {
                x: (cx - 30.0) / 1920.0,
                y: (center_y - 30.0) / 1080.0,
                w: 60.0 / 1920.0,
                h: 60.0 / 1080.0,
            })
            .collect(),
    );
    profiles
}

/// NapCat OneBot HTTP 推送配置。字段全部 serde(default) 兼容旧配置，
/// 默认值即 120 服务器上的真实部署参数。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NapcatConfig {
    #[serde(default = "default_napcat_url")]
    pub url: String,
    #[serde(default = "default_napcat_token")]
    pub token: String,
    #[serde(default = "default_napcat_group")]
    pub group_id: u64,
    #[serde(default = "default_napcat_push_hotkey")]
    pub push_hotkey: String,
    #[serde(default = "default_napcat_enabled")]
    pub enabled: bool,
}

fn default_napcat_url() -> String {
    "http://120.48.178.102:3000".into()
}
fn default_napcat_token() -> String {
    "P-80YTv4CezBlDwG".into()
}
fn default_napcat_group() -> u64 {
    940281944
}
fn default_napcat_push_hotkey() -> String {
    "Ctrl+Shift+H".into()
}
fn default_napcat_enabled() -> bool {
    true
}

impl Default for NapcatConfig {
    fn default() -> Self {
        Self {
            url: default_napcat_url(),
            token: default_napcat_token(),
            group_id: default_napcat_group(),
            push_hotkey: default_napcat_push_hotkey(),
            enabled: default_napcat_enabled(),
        }
    }
}

/// JJC 敌方 Buff 实时识别与语音播报配置（全部 serde(default) 兼容旧配置）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuffMonitorConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_monitor_fps")]
    pub fps: u8,
    #[serde(default = "default_monitor_max_slots")]
    pub max_slots_per_row: u8,
    #[serde(default = "default_monitor_icon_gap_px")]
    pub icon_gap_px: u16,
    #[serde(default = "default_monitor_threshold")]
    pub match_threshold: f32,
    /// 3 行敌方 Buff 监控的起始单格归一化矩形（x, y, 图标宽, 图标高）。
    #[serde(default)]
    pub buff_row_starts: Vec<SlotRect>,
    /// 3~5 行对应的团队标点图标归一化矩形（保留向后兼容，可为空）。
    #[serde(default)]
    pub mark_slots: Vec<SlotRect>,
    /// 每一行固定绑定的团队标记名（如 ["白云", "小剑", "斧头", "钩子", "红鼓"]）。
    #[serde(default)]
    pub row_marks: Vec<String>,
    /// 每一行手动指定的心法名（如 ["天策", "冰心", "刀宗"]；为空时自动跟随阵容槽位）。
    #[serde(default)]
    pub row_classes: Vec<String>,
    /// 语音播报音量（0.0..=1.0，默认 1.0）。
    #[serde(default = "default_monitor_volume")]
    pub volume: f32,
}

fn default_monitor_fps() -> u8 {
    5
}
fn default_monitor_max_slots() -> u8 {
    8
}
fn default_monitor_icon_gap_px() -> u16 {
    2
}
fn default_monitor_threshold() -> f32 {
    0.70
}
fn default_monitor_volume() -> f32 {
    1.0
}

impl Default for BuffMonitorConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            fps: default_monitor_fps(),
            max_slots_per_row: default_monitor_max_slots(),
            icon_gap_px: default_monitor_icon_gap_px(),
            match_threshold: default_monitor_threshold(),
            buff_row_starts: Vec::new(),
            mark_slots: Vec::new(),
            row_marks: Vec::new(),
            row_classes: Vec::new(),
            volume: default_monitor_volume(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// 己方预设组合 key，如 "策藏" / "冰蓬" / "策蓬"
    pub own_combo: Option<String>,
    /// 全局热键，如 "Ctrl+Shift+G"
    pub hotkey: String,
    /// 悬浮窗不透明度 0.0-1.0
    pub opacity: f64,
    /// 手动覆盖的敌方头像槽位，顺序为槽位 1/2/3。
    ///
    /// 为空或不足 3 个时，analyze 优先按截图分辨率匹配 `slot_profiles`，
    /// 再回退到整屏单次匹配。内置档案已用真实截图校准，正常无需手填。
    #[serde(default)]
    pub enemy_slots: Vec<SlotRect>,
    /// 按截图分辨率内置的槽位档案，键形如 "1920x1080"；旧配置缺失或为空时自动补默认值。
    #[serde(default = "default_slot_profiles")]
    pub slot_profiles: HashMap<String, Vec<SlotRect>>,
    /// NapCat QQ 群推送配置；旧配置缺失时按默认值补全。
    #[serde(default)]
    pub napcat: NapcatConfig,
    /// 奇穴识别热键，如 "Ctrl+Shift+T"；旧配置缺失时用默认值。
    #[serde(default = "default_talent_hotkey")]
    pub talent_hotkey: String,
    /// 按截图分辨率的奇穴面板槽位档案，键形如 "1920x1080"。
    /// 已用真实面板截图标定，见 `default_talent_profiles()`。
    #[serde(default = "default_talent_profiles")]
    pub talent_profiles: HashMap<String, Vec<SlotRect>>,
    /// 敌方 Buff 实时语音监控配置。
    #[serde(default)]
    pub buff_monitor: BuffMonitorConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            own_combo: None,
            hotkey: "Ctrl+Shift+G".into(),
            opacity: 0.9,
            enemy_slots: Vec::new(),
            slot_profiles: default_slot_profiles(),
            napcat: NapcatConfig::default(),
            talent_hotkey: default_talent_hotkey(),
            talent_profiles: default_talent_profiles(),
            buff_monitor: BuffMonitorConfig::default(),
        }
    }
}

impl Config {
    pub fn path() -> PathBuf {
        let dir = directories::ProjectDirs::from("com", "jjcguide", "jjc-guide")
            .expect("project dirs").config_dir().to_path_buf();
        std::fs::create_dir_all(&dir).ok();
        dir.join("config.json")
    }
    pub fn load() -> Self {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str::<Self>(&s).ok())
            .unwrap_or_default()
            .backfill_profiles()
    }
    /// 已有的旧配置可能显式写了空的档案表，加载时补回内置档案（阵容 + 奇穴）。
    fn backfill_profiles(mut self) -> Self {
        if self.slot_profiles.is_empty() {
            self.slot_profiles = default_slot_profiles();
        }
        if self.talent_profiles.is_empty() {
            self.talent_profiles = default_talent_profiles();
        }
        self
    }
    pub fn save(&self) {
        let s = serde_json::to_string_pretty(self).expect("serialize config");
        std::fs::write(Self::path(), s).expect("write config");
    }
}

/// 校验热键字符串可被 global-shortcut 解析；返回可读错误，绝不 panic。
pub fn validate_hotkey(s: &str) -> Result<(), String> {
    Shortcut::from_str(s)
        .map(|_| ())
        .map_err(|e| format!("热键「{s}」无效：{e}"))
}

/// 两个热键字符串是否为同一热键：解析后比较（大小写/写法变体视为相同）；
/// 任一解析失败时退化为字符串比较，避免非法串被误判为相同。
pub fn same_hotkey(a: &str, b: &str) -> bool {
    match (Shortcut::from_str(a), Shortcut::from_str(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// 判断这次触发的是哪条链路：Some("analyze") / Some("talent") / None。
/// 任一配置字符串非法或都不匹配时返回 None。
pub fn hotkey_action(analyze: &str, talent: &str, fired: &Shortcut) -> Option<&'static str> {
    if Shortcut::from_str(analyze).ok().as_ref() == Some(fired) {
        return Some("analyze");
    }
    if Shortcut::from_str(talent).ok().as_ref() == Some(fired) {
        return Some("talent");
    }
    None
}

/// 一次热键更新的执行计划；由 plan_hotkey_update 纯函数产出。
#[derive(Debug, PartialEq)]
pub struct HotkeyPlan {
    pub unregister: Vec<String>,
    pub register: Vec<String>,
}

/// 决定热键更新的注销/注册序列。返回 Ok(None) 表示无需动作。
/// - 触发条件：值有变化，或目标键当前未注册（启动注册失败后的同值重试）
/// - 校验：两个新键可解析，且**解析后**不相等（大小写差异绕过字符串比较的漏洞在此堵住）
pub fn plan_hotkey_update(
    old: &Config,
    new: &Config,
    registered: (bool, bool),
) -> Result<Option<HotkeyPlan>, String> {
    let changed = old.hotkey != new.hotkey || old.talent_hotkey != new.talent_hotkey;
    if !changed && registered.0 && registered.1 {
        return Ok(None);
    }
    validate_hotkey(&new.hotkey)?;
    validate_hotkey(&new.talent_hotkey)?;
    if let (Ok(a), Ok(b)) = (Shortcut::from_str(&new.hotkey), Shortcut::from_str(&new.talent_hotkey)) {
        if a == b {
            return Err("两个热键不能相同".into());
        }
    }
    let mut unregister = Vec::new();
    for h in [&old.hotkey, &old.talent_hotkey] {
        if !unregister.iter().any(|x| x == h) {
            unregister.push((*h).clone());
        }
    }
    let mut register = Vec::new();
    for h in [&new.hotkey, &new.talent_hotkey] {
        if !register.iter().any(|x| x == h) {
            register.push((*h).clone());
        }
    }
    Ok(Some(HotkeyPlan { unregister, register }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_config_without_enemy_slots_still_loads() {
        // 旧版 config.json 没有 enemy_slots / slot_profiles 字段，serde(default) 应补默认值。
        let cfg: Config = serde_json::from_str(
            r#"{"own_combo":null,"hotkey":"Ctrl+Shift+G","opacity":0.9}"#,
        )
        .unwrap();
        assert!(cfg.enemy_slots.is_empty());
        assert!(!cfg.slot_profiles.is_empty());
        assert_eq!(cfg.hotkey, "Ctrl+Shift+G");
    }

    #[test]
    fn empty_slot_profiles_are_backfilled() {
        let cfg: Config = serde_json::from_str(
            r#"{"own_combo":null,"hotkey":"Ctrl+Shift+G","opacity":0.9,"slot_profiles":{}}"#,
        )
        .unwrap();
        assert!(cfg.slot_profiles.is_empty());
        let cfg = cfg.backfill_profiles();
        assert_eq!(cfg.slot_profiles.len(), 2);
    }

    #[test]
    fn default_profiles_have_three_valid_slots_each() {
        let profiles = default_slot_profiles();
        for key in ["1920x1032", "1920x1080"] {
            let slots = profiles.get(key).expect("profile should exist");
            assert_eq!(slots.len(), 3);
            assert!(slots.iter().all(SlotRect::valid));
        }
    }

    #[test]
    fn profile_1920x1032_slot1_maps_to_calibrated_pixels() {
        let profiles = default_slot_profiles();
        let slot1 = &profiles["1920x1032"][0];
        assert!((slot1.x * 1920.0 - 1748.0).abs() < 0.5);
        assert!((slot1.y * 1032.0 - 802.0).abs() < 0.5);
        assert!((slot1.w * 1920.0 - 38.0).abs() < 0.5);
        assert!((slot1.h * 1032.0 - 38.0).abs() < 0.5);
    }

    #[test]
    fn slot_rect_validates_bounds_and_size() {
        assert!(SlotRect { x: 0.0, y: 0.0, w: 0.3, h: 0.2 }.valid());
        assert!(!SlotRect { x: 0.8, y: 0.0, w: 0.3, h: 0.2 }.valid());
        assert!(!SlotRect { x: 0.0, y: 0.0, w: 0.0, h: 0.2 }.valid());
        assert!(!SlotRect { x: f32::NAN, y: 0.0, w: 0.3, h: 0.2 }.valid());
    }

    #[test]
    fn old_config_without_napcat_gets_default_push_settings() {
        // 旧版 config.json 没有 napcat 字段，serde(default) 应补上预填的推送配置。
        let cfg: Config = serde_json::from_str(
            r#"{"own_combo":null,"hotkey":"Ctrl+Shift+G","opacity":0.9}"#,
        )
        .unwrap();
        assert!(cfg.napcat.enabled);
        assert_eq!(cfg.napcat.url, "http://120.48.178.102:3000");
        assert_eq!(cfg.napcat.token, "P-80YTv4CezBlDwG");
        assert_eq!(cfg.napcat.group_id, 940281944);
        assert_eq!(cfg.napcat.push_hotkey, "Ctrl+Shift+H");
    }

    #[test]
    fn partial_napcat_object_still_fills_missing_fields() {
        let cfg: Config = serde_json::from_str(
            r#"{"own_combo":null,"hotkey":"Ctrl+Shift+G","opacity":0.9,"napcat":{"enabled":false}}"#,
        )
        .unwrap();
        assert!(!cfg.napcat.enabled);
        assert_eq!(cfg.napcat.url, "http://120.48.178.102:3000");
        assert_eq!(cfg.napcat.token, "P-80YTv4CezBlDwG");
        assert_eq!(cfg.napcat.group_id, 940281944);
        assert_eq!(cfg.napcat.push_hotkey, "Ctrl+Shift+H");
    }

    #[test]
    fn slot_rect_clamps_to_screen() {
        let r = SlotRect { x: 0.9, y: -0.1, w: 0.5, h: 1.2 }.clamped().unwrap();
        assert!((r.x - 0.9).abs() < 1e-6);
        assert_eq!(r.y, 0.0);
        assert!((r.w - 0.1).abs() < 1e-6);
        assert_eq!(r.h, 1.0);
        assert!(SlotRect { x: 0.0, y: 0.0, w: 0.0, h: 0.2 }.clamped().is_none());
        assert!(SlotRect { x: 0.0, y: 0.0, w: f32::INFINITY, h: 0.2 }.clamped().is_none());
    }

    #[test]
    fn old_config_defaults_talent_fields() {
        // 旧版 config.json 没有 talent_hotkey / talent_profiles，serde default 应补默认值。
        let cfg: Config = serde_json::from_str(
            r#"{"own_combo":null,"hotkey":"Ctrl+Shift+G","opacity":0.9}"#,
        )
        .unwrap();
        assert_eq!(cfg.talent_hotkey, "Ctrl+Shift+T");
        assert!(!cfg.talent_profiles.is_empty());
    }

    #[test]
    fn empty_talent_profiles_are_backfilled() {
        let cfg: Config = serde_json::from_str(
            r#"{"own_combo":null,"hotkey":"Ctrl+Shift+G","opacity":0.9,"talent_profiles":{}}"#,
        )
        .unwrap();
        assert!(cfg.talent_profiles.is_empty());
        let cfg = cfg.backfill_profiles();
        assert!(!cfg.talent_profiles.is_empty());
    }

    #[test]
    fn default_talent_profiles_present_after_calibration() {
        let cfg = Config::default();
        assert!(!cfg.talent_profiles.is_empty());
        assert_eq!(cfg.talent_hotkey, "Ctrl+Shift+T");
    }

    #[test]
    fn default_talent_profiles_have_nine_slots_on_1920x1080() {
        // 2026-12-04 真实面板截图标定：图标 38x38、9 槽水平居中、槽间距 69.5px；
        // 运行时槽位放大到 60x60 以吸收面板位移/缩放，模板在槽内滑动搜索。
        let profiles = default_talent_profiles();
        let slots = profiles.get("1920x1080").expect("1920x1080 奇穴档案应存在");
        assert_eq!(slots.len(), 9);
        assert!(slots.iter().all(SlotRect::valid));
        let s = &slots[0];
        assert!((s.x * 1920.0 - 652.0).abs() < 0.5);
        assert!((s.y * 1080.0 - 506.5).abs() < 0.5);
        assert!((s.w * 1920.0 - 60.0).abs() < 0.5);
        assert!((s.h * 1080.0 - 60.0).abs() < 0.5);
    }

    #[test]
    fn default_talent_profiles_are_valid_and_roundtrip() {
        for (key, rects) in default_talent_profiles() {
            assert!(!rects.is_empty(), "{key} 档案不应为空");
            assert!(rects.iter().all(SlotRect::valid), "{key} 含非法矩形");
            let (ws, hs) = key.split_once('x').unwrap_or_else(|| panic!("{key} 应为 宽x高"));
            let (w, h): (f32, f32) = (
                ws.parse().unwrap_or_else(|_| panic!("{key} 宽非数字")),
                hs.parse().unwrap_or_else(|_| panic!("{key} 高非数字")),
            );
            let r = &rects[0];
            let px = (r.x * w).round();
            assert!(px >= 0.0 && px <= w, "{key} x 越界");
            let _ = (r.y * h, r.w * w, r.h * h);
        }
    }

    #[test]
    fn validate_hotkey_accepts_and_rejects() {
        assert!(super::validate_hotkey("Ctrl+Shift+G").is_ok());
        assert!(super::validate_hotkey("").is_err());
        assert!(super::validate_hotkey("+++").is_err());
        assert!(super::validate_hotkey("Ctrl+Shift+NotAKey").is_err());
        // 非法输入只返回 Err，不得 panic。
    }

    #[test]
    fn same_hotkey_parses_before_comparing() {
        // 大小写变体是同一热键
        assert!(super::same_hotkey("ctrl+shift+g", "Ctrl+Shift+G"));
        // 不同热键
        assert!(!super::same_hotkey("Ctrl+Shift+G", "Ctrl+Shift+H"));
        // 非法串退化为字符串比较：不相等
        assert!(!super::same_hotkey("+++", "Ctrl+Shift+G"));
        // 两个相同非法串视为相同
        assert!(super::same_hotkey("+++", "+++"));
    }

    #[test]
    fn hotkey_action_routes_by_config() {
        use std::str::FromStr;
        use tauri_plugin_global_shortcut::Shortcut;
        let fired = Shortcut::from_str("Ctrl+Shift+G").unwrap();
        let fired_talent = Shortcut::from_str("Ctrl+Shift+T").unwrap();
        let fired_other = Shortcut::from_str("Ctrl+Shift+Y").unwrap();
        assert_eq!(
            super::hotkey_action("Ctrl+Shift+G", "Ctrl+Shift+T", &fired),
            Some("analyze")
        );
        assert_eq!(
            super::hotkey_action("Ctrl+Shift+G", "Ctrl+Shift+T", &fired_talent),
            Some("talent")
        );
        assert_eq!(
            super::hotkey_action("Ctrl+Shift+G", "Ctrl+Shift+T", &fired_other),
            None
        );
        // 配置里有非法热键时静默不路由，不得 panic。
        assert_eq!(super::hotkey_action("bad!!", "Ctrl+Shift+T", &fired), None);
    }

    #[test]
    fn plan_skips_when_unchanged_and_registered() {
        let cfg = Config::default();
        assert!(super::plan_hotkey_update(&cfg, &Config::default(), (true, true)).unwrap().is_none());
    }

    #[test]
    fn plan_retries_when_target_not_registered() {
        let cfg = Config::default();
        let plan = super::plan_hotkey_update(&cfg, &Config::default(), (false, true))
            .unwrap()
            .expect("目标键未注册时即使值未变也必须重试");
        assert_eq!(plan.register, vec!["Ctrl+Shift+G", "Ctrl+Shift+T"]);
    }

    #[test]
    fn plan_rejects_same_key_differing_only_by_case() {
        let new = Config { talent_hotkey: "CTRL+SHIFT+G".into(), ..Default::default() };
        assert!(super::plan_hotkey_update(&Config::default(), &new, (true, true)).is_err());
    }

    #[test]
    fn plan_swap_registers_and_unregisters_both() {
        let old = Config { talent_hotkey: "Ctrl+Shift+Y".into(), ..Default::default() };
        let new = Config {
            hotkey: "Ctrl+Shift+Y".into(),
            talent_hotkey: "Ctrl+Shift+G".into(),
            ..Default::default()
        };
        let plan = super::plan_hotkey_update(&old, &new, (true, true)).unwrap().unwrap();
        assert_eq!(plan.unregister, vec!["Ctrl+Shift+G", "Ctrl+Shift+Y"]);
        assert_eq!(plan.register, vec!["Ctrl+Shift+Y", "Ctrl+Shift+G"]);
    }

    #[test]
    fn hotkey_action_matches_across_case_variants() {
        // 解析后相同即视为同一键：大小写变体路由到 analyze（先匹配者优先）。
        use std::str::FromStr;
        use tauri_plugin_global_shortcut::Shortcut;
        let fired = Shortcut::from_str("ctrl+shift+g").unwrap();
        assert_eq!(
            super::hotkey_action("Ctrl+Shift+G", "ctrl+shift+g", &fired),
            Some("analyze")
        );
    }

    #[test]
    fn talent_profile_entries_roundtrip_and_validate() {
        let mut profiles = HashMap::new();
        profiles.insert(
            "1920x1080".to_string(),
            vec![SlotRect { x: 0.5, y: 0.5, w: 0.1, h: 0.1 }],
        );
        let cfg = Config { talent_profiles: profiles, ..Config::default() };
        let s = serde_json::to_string(&cfg).unwrap();
        let back: Config = serde_json::from_str(&s).unwrap();
        for rects in back.talent_profiles.values() {
            // 每个槽位必须是合法归一化矩形（标定写入后此断言开始生效）。
            assert!(rects.iter().all(SlotRect::valid));
        }
        assert!((back.talent_profiles["1920x1080"][0].x - 0.5).abs() < 1e-6);
    }
}
