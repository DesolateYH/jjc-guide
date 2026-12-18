use crate::buff_rules::BuffRulesFile;
use crate::buff_tracker::{EnemyStatusSnapshot, MatchBuffTracker, RowObservation, TeamMark};
use crate::config::{BuffMonitorConfig, SlotRect};
use crate::voice::{AlertQueue, VoiceClipBank};
use image::{imageops::FilterType, RgbaImage};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant};

/// 归一化 RGB 模板（中心 76% 区域，规避图标边缘描边/边框色差异）。
#[derive(Debug, Clone)]
pub struct RgbTemplate {
    pub name: String,
    /// 展平后的中心区域 RGB 零均值单位向量，便于 O(N) 点积计算余弦相似度。
    pub unit_vec: Vec<f32>,
}

impl RgbTemplate {
    /// 将任意 RGBA 图像缩放到 `size x size`，取中心区域生成零均值单位向量。
    pub fn from_rgba(name: String, img: &RgbaImage, size: u32) -> Option<Self> {
        let resized = if img.width() == size && img.height() == size {
            img.clone()
        } else {
            image::imageops::resize(img, size, size, FilterType::Triangle)
        };
        let vec = extract_center_rgb_unit_vec(&resized)?;
        Some(Self {
            name,
            unit_vec: vec,
        })
    }
}

/// 提取中心区域（裁去四周各 12% 边框）的「分通道空间零均值」色度 + 亮度单位向量。
/// 关键约束：
/// 1. 分别对 R/G/B 色度与亮度减去各自的空间均值，彻底消除纯色/沙地/天空背景因「整体偏暖/偏蓝」导致的伪高分；
/// 2. 强制校验空间亮度方差（空槽/平滑地面方差极低直接返回 `None`）；
/// 3. 色度通道对半边暗影倒计时转圈天然鲁棒，同时保留 50% 亮度结构权重确保形状严格一致。
pub fn extract_center_rgb_unit_vec(img: &RgbaImage) -> Option<Vec<f32>> {
    let (w, h) = (img.width(), img.height());
    if w < 6 || h < 6 {
        return None;
    }
    let margin_x = (w as f32 * 0.12).floor() as u32;
    let margin_y = (h as f32 * 0.12).floor() as u32;
    let x0 = margin_x;
    let y0 = margin_y;
    let x1 = w.saturating_sub(margin_x).max(x0 + 1);
    let y1 = h.saturating_sub(margin_y).max(y0 + 1);

    let n = ((x1 - x0) * (y1 - y0)) as usize;
    if n == 0 {
        return None;
    }

    let mut cr_v = Vec::with_capacity(n);
    let mut cg_v = Vec::with_capacity(n);
    let mut cb_v = Vec::with_capacity(n);
    let mut lum_v = Vec::with_capacity(n);
    let (mut sum_cr, mut sum_cg, mut sum_cb, mut sum_l) = (0f32, 0f32, 0f32, 0f32);

    for y in y0..y1 {
        for x in x0..x1 {
            let p = img.get_pixel(x, y).0;
            let r = p[0] as f32;
            let g = p[1] as f32;
            let b = p[2] as f32;
            let denom = r + g + b + 24.0;
            let cr = r / denom;
            let cg = g / denom;
            let cb = b / denom;
            let l = 0.299 * r + 0.587 * g + 0.114 * b;
            cr_v.push(cr);
            cg_v.push(cg);
            cb_v.push(cb);
            lum_v.push(l);
            sum_cr += cr;
            sum_cg += cg;
            sum_cb += cb;
            sum_l += l;
        }
    }

    let nf = n as f32;
    let mean_cr = sum_cr / nf;
    let mean_cg = sum_cg / nf;
    let mean_cb = sum_cb / nf;
    let mean_l = sum_l / nf;

    let mut norm_l_sq = 0f32;
    for v in &mut lum_v {
        *v -= mean_l;
        norm_l_sq += *v * *v;
    }
    // 空间亮度方差过低说明是空槽或平滑背景（沙地/草地/水面），直接过滤。
    if norm_l_sq < nf * 180.0 {
        return None;
    }

    let mut norm_c_sq = 0f32;
    for v in &mut cr_v {
        *v -= mean_cr;
        norm_c_sq += *v * *v;
    }
    for v in &mut cg_v {
        *v -= mean_cg;
        norm_c_sq += *v * *v;
    }
    for v in &mut cb_v {
        *v -= mean_cb;
        norm_c_sq += *v * *v;
    }

    // 50% 空间色度结构 + 50% 空间亮度结构（能量各占 0.5，即幅值权重 0.7071）。
    let mut feat = Vec::with_capacity(n * 4);
    let w_c = if norm_c_sq > 1e-6 { 0.70710677 / norm_c_sq.sqrt() } else { 0.0 };
    let w_l = 0.70710677 / norm_l_sq.sqrt();
    for v in &cr_v {
        feat.push(*v * w_c);
    }
    for v in &cg_v {
        feat.push(*v * w_c);
    }
    for v in &cb_v {
        feat.push(*v * w_c);
    }
    for v in &lum_v {
        feat.push(*v * w_l);
    }
    let total_norm: f32 = feat.iter().map(|v| v * v).sum::<f32>().sqrt();
    if total_norm < 1e-6 {
        return None;
    }
    let inv = 1.0 / total_norm;
    for v in &mut feat {
        *v *= inv;
    }
    Some(feat)
}

fn dot_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() {
        return -1.0;
    }
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

/// 单局按需加载的轻量模板库（支持按单行心法精确过滤，杜绝跨门派误识别）。
#[derive(Debug, Default)]
pub struct MatchTemplateBank {
    pub sample_size: u32,
    pub buff_templates: Vec<RgbTemplate>,
    /// 跨门派通用外援保命模板。
    pub universal_templates: Vec<RgbTemplate>,
    /// 按心法名分组的专属 Buff 模板（某行已绑定心法时仅匹配该心法 + 通用外援）。
    pub class_templates: HashMap<String, Vec<RgbTemplate>>,
    pub mark_templates: Vec<(TeamMark, RgbTemplate)>,
}

fn load_icon_template(
    buff_name: &str,
    icon_file: &str,
    icon_dirs: &[&Path],
    size: u32,
) -> Option<RgbTemplate> {
    if icon_file.is_empty() {
        return None;
    }
    for dir in icon_dirs {
        let candidate = dir.join(icon_file);
        if candidate.is_file() {
            if let Ok(dyn_img) = image::open(&candidate) {
                let rgba = dyn_img.to_rgba8();
                if let Some(tpl) = RgbTemplate::from_rgba(buff_name.to_string(), &rgba, size) {
                    return Some(tpl);
                }
            }
        }
    }
    None
}

impl MatchTemplateBank {
    /// 加载本局所需 Buff 图标模板：
    /// - 优先按 `enemy_classes` 中的已知心法分组加载；
    /// - 若没有任何已知心法，才回退加载全 25 门派。
    pub fn load_for_match(
        rules: &BuffRulesFile,
        enemy_classes: &[String],
        icon_dirs: &[&Path],
        mark_dir: Option<&Path>,
        sample_size: u32,
    ) -> Self {
        let size = sample_size.clamp(16, 48);
        let known_classes: Vec<String> = enemy_classes
            .iter()
            .map(|c| c.trim().to_string())
            .filter(|c| !c.is_empty() && c != "未知" && rules.classes.contains_key(c))
            .collect();
        let effective_classes: Vec<String> = if known_classes.is_empty() {
            rules.classes.keys().cloned().collect()
        } else {
            known_classes
        };

        let mut universal_templates = Vec::new();
        for (buff_name, rule) in &rules.universal_defense_buffs {
            for icon in std::iter::once(&rule.icon).chain(rule.extra_icons.iter()) {
                if let Some(tpl) = load_icon_template(buff_name, icon, icon_dirs, size) {
                    universal_templates.push(tpl);
                }
            }
        }

        let mut class_templates: HashMap<String, Vec<RgbTemplate>> = HashMap::new();
        let mut seen_global: HashSet<(String, String)> = HashSet::new();
        let mut buff_templates = Vec::new();

        for tpl in &universal_templates {
            buff_templates.push(tpl.clone());
        }
        for cls in &effective_classes {
            if class_templates.contains_key(cls) {
                continue;
            }
            if let Some(class_rule) = rules.classes.get(cls) {
                let mut list = Vec::new();
                for (buff_name, rule) in &class_rule.buffs {
                    for icon in std::iter::once(&rule.icon).chain(rule.extra_icons.iter()) {
                        if let Some(tpl) = load_icon_template(buff_name, icon, icon_dirs, size) {
                            if seen_global.insert((buff_name.clone(), icon.clone())) {
                                buff_templates.push(tpl.clone());
                            }
                            list.push(tpl);
                        }
                    }
                }
                class_templates.insert(cls.clone(), list);
            }
        }

        let mut mark_templates = Vec::new();
        if let Some(dir) = mark_dir {
            let marks = [
                (TeamMark::Baiyun, "白云.png"),
                (TeamMark::Xiaojian, "小剑.png"),
                (TeamMark::Futou, "斧头.png"),
                (TeamMark::Gouzi, "钩子.png"),
                (TeamMark::Honggu, "红鼓.png"),
                (TeamMark::Jiandao, "剪刀.png"),
                (TeamMark::Bangchui, "棒槌.png"),
                (TeamMark::Ruyi, "如意.png"),
                (TeamMark::Feibiao, "飞镖.png"),
                (TeamMark::Shanzi, "扇子.png"),
            ];
            for (mark, file) in marks {
                let path = dir.join(file);
                if path.is_file() {
                    if let Ok(dyn_img) = image::open(&path) {
                        let rgba = dyn_img.to_rgba8();
                        if let Some(tpl) =
                            RgbTemplate::from_rgba(file.to_string(), &rgba, size)
                        {
                            mark_templates.push((mark, tpl));
                        }
                    }
                }
            }
        }

        Self {
            sample_size: size,
            buff_templates,
            universal_templates,
            class_templates,
            mark_templates,
        }
    }

    /// 匹配单个图标槽位（使用全局候选池），返回 `(buff_name, score)`。
    pub fn match_buff_cell(&self, cell: &RgbaImage, min_score: f32) -> Option<(String, f32)> {
        self.match_buff_cell_for_class(cell, None, min_score)
    }

    /// 按指定心法精准匹配单个图标槽位：
    /// 若 `class_name` 已在 `class_templates` 中，仅在该心法专属模板 + 通用外援模板中匹配，
    /// 彻底杜绝跨门派误识别（如天策不会误认成明教）。
    pub fn match_buff_cell_for_class(
        &self,
        cell: &RgbaImage,
        class_name: Option<&str>,
        min_score: f32,
    ) -> Option<(String, f32)> {
        let resized = if cell.width() == self.sample_size && cell.height() == self.sample_size {
            cell.clone()
        } else {
            image::imageops::resize(cell, self.sample_size, self.sample_size, FilterType::Triangle)
        };
        let vec = extract_center_rgb_unit_vec(&resized)?;
        let mut best: Option<(&str, f32)> = None;

        if let Some(cls) = class_name.filter(|c| !c.trim().is_empty() && *c != "未知") {
            if let Some(cls_list) = self.class_templates.get(cls) {
                for tpl in cls_list.iter().chain(self.universal_templates.iter()) {
                    let score = dot_similarity(&vec, &tpl.unit_vec);
                    if score >= min_score && score > best.map(|b| b.1).unwrap_or(-1.0) {
                        best = Some((tpl.name.as_str(), score));
                    }
                }
                return best.map(|(n, s)| (n.to_string(), s));
            }
        }

        for tpl in &self.buff_templates {
            let score = dot_similarity(&vec, &tpl.unit_vec);
            if score >= min_score && score > best.map(|b| b.1).unwrap_or(-1.0) {
                best = Some((tpl.name.as_str(), score));
            }
        }
        best.map(|(n, s)| (n.to_string(), s))
    }

    /// 匹配团队标点槽位。
    pub fn match_mark_cell(&self, cell: &RgbaImage, min_score: f32) -> TeamMark {
        if self.mark_templates.is_empty() {
            return TeamMark::None;
        }
        let resized = if cell.width() == self.sample_size && cell.height() == self.sample_size {
            cell.clone()
        } else {
            image::imageops::resize(cell, self.sample_size, self.sample_size, FilterType::Triangle)
        };
        let Some(vec) = extract_center_rgb_unit_vec(&resized) else {
            return TeamMark::None;
        };
        let mut best: Option<(TeamMark, f32)> = None;
        for (mark, tpl) in &self.mark_templates {
            let score = dot_similarity(&vec, &tpl.unit_vec);
            if score >= min_score && score > best.map(|b| b.1).unwrap_or(-1.0) {
                best = Some((*mark, score));
            }
        }
        best.map(|(m, _)| m).unwrap_or(TeamMark::None)
    }
}

fn crop_rect(frame: &RgbaImage, x: u32, y: u32, w: u32, h: u32) -> Option<RgbaImage> {
    if w == 0 || h == 0 || x + w > frame.width() || y + h > frame.height() {
        return None;
    }
    Some(image::imageops::crop_imm(frame, x, y, w, h).to_image())
}

/// 扫描整帧图像中的敌方 Buff 监控区与标点区，产出供 `MatchBuffTracker` 消费的观测列表。
/// 若 `row_classes` 指定了某行的心法，该行仅匹配该心法 + 通用外援模板。
pub fn scan_frame_observations_for_classes(
    frame: &RgbaImage,
    cfg: &BuffMonitorConfig,
    bank: &MatchTemplateBank,
    row_classes: &[String],
) -> Vec<RowObservation> {
    let fw = frame.width() as f32;
    let fh = frame.height() as f32;
    let mut rows = Vec::with_capacity(cfg.buff_row_starts.len());

    for (idx, start_rect) in cfg.buff_row_starts.iter().enumerate() {
        let mut obs = RowObservation::default();
        let row_cls = row_classes.get(idx).map(|s| s.as_str());

        // 1. 识别团队标点（若已标定）
        if let Some(mark_rect) = cfg.mark_slots.get(idx).and_then(SlotRect::clamped) {
            let mx = (mark_rect.x * fw).round() as u32;
            let my = (mark_rect.y * fh).round() as u32;
            let mw = (mark_rect.w * fw).round().max(1.0) as u32;
            let mh = (mark_rect.h * fh).round().max(1.0) as u32;
            if let Some(cell) = crop_rect(frame, mx, my, mw, mh) {
                obs.mark = bank.match_mark_cell(&cell, cfg.match_threshold);
            }
        }

        // 2. 从左到右扫描该行的 Buff 网格槽
        if let Some(rect) = start_rect.clamped() {
            let start_x = (rect.x * fw).round() as u32;
            let start_y = (rect.y * fh).round() as u32;
            let cell_w = (rect.w * fw).round().max(1.0) as u32;
            let cell_h = (rect.h * fh).round().max(1.0) as u32;
            let step_x = cell_w.saturating_add(cfg.icon_gap_px as u32);
            let min_score = cfg.match_threshold.max(0.70);

            // 扫描整行所有槽位（不因前面出现「傲血战意/阵眼」等非追踪被动 Buff 而提前中止）。
            const OFFSETS: [(i32, i32); 5] = [(0, 0), (-2, 0), (2, 0), (0, -2), (0, 2)];
            for slot_i in 0..cfg.max_slots_per_row {
                let cx = start_x.saturating_add(step_x.saturating_mul(slot_i as u32));
                if cx + cell_w > frame.width() || start_y + cell_h > frame.height() {
                    break;
                }
                let mut best_hit: Option<(String, f32)> = None;
                for (dx, dy) in OFFSETS {
                    let sx = (cx as i32 + dx).clamp(0, (frame.width() - cell_w) as i32) as u32;
                    let sy = (start_y as i32 + dy).clamp(0, (frame.height() - cell_h) as i32) as u32;
                    if let Some(cell) = crop_rect(frame, sx, sy, cell_w, cell_h) {
                        if let Some((name, score)) =
                            bank.match_buff_cell_for_class(&cell, row_cls, min_score)
                        {
                            if score > best_hit.as_ref().map(|b| b.1).unwrap_or(-1.0) {
                                best_hit = Some((name, score));
                            }
                            if score >= 0.85 {
                                break;
                            }
                        }
                    }
                }
                if let Some((buff_name, _score)) = best_hit {
                    if !obs.detected_buffs.contains(&buff_name) {
                        obs.detected_buffs.push(buff_name);
                    }
                }
            }
        }

        rows.push(obs);
    }

    rows
}

/// 兼容旧调用：不指定每行心法，使用全局模板池扫描。
pub fn scan_frame_observations(
    frame: &RgbaImage,
    cfg: &BuffMonitorConfig,
    bank: &MatchTemplateBank,
) -> Vec<RowObservation> {
    scan_frame_observations_for_classes(frame, cfg, bank, &[])
}

/// 实时监控后台运行时句柄（管理 5 FPS 采图识别线程与独立语音播放线程）。
pub struct BuffMonitorRuntime {
    running: Arc<AtomicBool>,
    tracker: Arc<Mutex<MatchBuffTracker>>,
    rules: Arc<BuffRulesFile>,
    bound_marks: Vec<TeamMark>,
    templates_loaded: usize,
    latest_snapshots: Arc<Mutex<Vec<EnemyStatusSnapshot>>>,
}

fn resolve_row_marks(cfg: &BuffMonitorConfig, count: usize) -> Vec<TeamMark> {
    (0..count)
        .map(|i| {
            cfg.row_marks
                .get(i)
                .map(|s| TeamMark::from_label(s))
                .filter(|&m| m != TeamMark::None)
                .unwrap_or_else(|| TeamMark::default_for_slot(i))
        })
        .collect()
}

fn apply_bound_marks(tracker: &mut MatchBuffTracker, marks: &[TeamMark]) {
    for (enemy, &mark) in tracker.enemies.iter_mut().zip(marks.iter()) {
        if mark != TeamMark::None {
            enemy.mark = mark;
        }
    }
}

impl BuffMonitorRuntime {
    pub fn start<F, V>(
        cfg: BuffMonitorConfig,
        enemy_classes: Vec<String>,
        rules: Arc<BuffRulesFile>,
        bank: Arc<MatchTemplateBank>,
        clips: Arc<VoiceClipBank>,
        on_snapshot: F,
        on_voice: V,
    ) -> Self
    where
        F: Fn(Vec<EnemyStatusSnapshot>) + Send + 'static,
        V: Fn(Vec<u8>, String) + Send + 'static,
    {
        let running = Arc::new(AtomicBool::new(true));
        let templates_loaded = bank.buff_templates.len();
        let bound_marks = resolve_row_marks(&cfg, enemy_classes.len());
        let mut initial_tracker = MatchBuffTracker::new(&enemy_classes, &rules);
        apply_bound_marks(&mut initial_tracker, &bound_marks);
        let tracker = Arc::new(Mutex::new(initial_tracker));
        let latest_snapshots = Arc::new(Mutex::new(Vec::new()));
        let alert_queue = Arc::new(Mutex::new(AlertQueue::default()));

        // 1. 独立语音分发线程：合成 WAV 后通过回调交给 WebView2 WASAPI 队列播放，零阻塞采图。
        let audio_running = running.clone();
        let audio_queue = alert_queue.clone();
        let audio_clips = clips.clone();
        let origin = Instant::now();
        std::thread::spawn(move || {
            while audio_running.load(Ordering::Relaxed) {
                let now_ms = origin.elapsed().as_millis() as u64;
                let next_alert = {
                    let mut q = audio_queue.lock().unwrap();
                    q.pop_fresh(now_ms)
                };
                if let Some(alert) = next_alert {
                    let text = alert.full_text();
                    if let Ok(wav) = audio_clips.synthesize_alert(&alert) {
                        on_voice(wav, text);
                    }
                } else {
                    std::thread::sleep(Duration::from_millis(30));
                }
            }
        });

        // 2. 5 FPS 采图与状态机推理线程。
        let loop_running = running.clone();
        let loop_tracker = tracker.clone();
        let loop_rules = rules.clone();
        let loop_snapshots = latest_snapshots.clone();
        let interval = Duration::from_millis((1000 / cfg.fps.clamp(1, 15) as u64).max(50));

        let loop_classes = enemy_classes.clone();
        std::thread::spawn(move || {
            while loop_running.load(Ordering::Relaxed) {
                let tick_start = Instant::now();
                if let Ok(frame) = crate::capture::capture_screen() {
                    let obs = scan_frame_observations_for_classes(&frame, &cfg, &bank, &loop_classes);
                    let now_ms = origin.elapsed().as_millis() as u64;
                    let (alerts, snaps) = {
                        let mut tr = loop_tracker.lock().unwrap();
                        let alerts = tr.update_frame(now_ms, &obs, &loop_rules);
                        let snaps = tr.snapshots(now_ms, &loop_rules);
                        (alerts, snaps)
                    };
                    if !alerts.is_empty() {
                        let mut q = alert_queue.lock().unwrap();
                        for a in alerts {
                            q.push(a);
                        }
                    }
                    *loop_snapshots.lock().unwrap() = snaps.clone();
                    on_snapshot(snaps);
                }
                let elapsed = tick_start.elapsed();
                if elapsed < interval {
                    std::thread::sleep(interval - elapsed);
                }
            }
        });

        Self {
            running,
            tracker,
            rules,
            bound_marks,
            templates_loaded,
            latest_snapshots,
        }
    }

    pub fn templates_loaded(&self) -> usize {
        self.templates_loaded
    }

    pub fn stop(&self) {
        self.running.store(false, Ordering::Relaxed);
    }

    pub fn apply_talents(&self, slot: usize, talents: Vec<String>) {
        if let Ok(mut tr) = self.tracker.lock() {
            tr.apply_talents(slot, talents, &self.rules);
        }
    }

    pub fn reset_match(&self, enemy_classes: &[String]) {
        if let Ok(mut tr) = self.tracker.lock() {
            tr.reset_match(enemy_classes, &self.rules);
            apply_bound_marks(&mut tr, &self.bound_marks);
        }
    }

    pub fn snapshots(&self) -> Vec<EnemyStatusSnapshot> {
        self.latest_snapshots.lock().unwrap().clone()
    }
}

impl Drop for BuffMonitorRuntime {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn make_pattern_icon(size: u32, seed: u8) -> RgbaImage {
        let mut img = RgbaImage::new(size, size);
        for y in 0..size {
            for x in 0..size {
                let r = ((x * 13 + y * 7 + seed as u32 * 31) % 256) as u8;
                let g = ((x * 5 + y * 19 + seed as u32 * 53) % 256) as u8;
                let b = ((x * 23 + y * 3 + seed as u32 * 17) % 256) as u8;
                img.put_pixel(x, y, Rgba([r, g, b, 255]));
            }
        }
        img
    }

    #[test]
    fn template_bank_matches_exact_icon_and_skips_blank() {
        let icon_a = make_pattern_icon(32, 1);
        let icon_b = make_pattern_icon(32, 5);
        let bank = MatchTemplateBank {
            sample_size: 24,
            buff_templates: vec![
                RgbTemplate::from_rgba("莺鸣柳".into(), &icon_a, 24).unwrap(),
                RgbTemplate::from_rgba("啸日".into(), &icon_b, 24).unwrap(),
            ],
            universal_templates: Vec::new(),
            class_templates: HashMap::new(),
            mark_templates: Vec::new(),
        };

        let hit = bank.match_buff_cell(&icon_a, 0.85).unwrap();
        assert_eq!(hit.0, "莺鸣柳");
        assert!(hit.1 > 0.98);

        let blank = RgbaImage::from_pixel(32, 32, Rgba([10, 10, 10, 255]));
        assert!(bank.match_buff_cell(&blank, 0.5).is_none());

        // 平滑暖色沙地背景（无图标边缘结构）不得误匹配暖色图标。
        let mut sand = RgbaImage::new(32, 32);
        for y in 0..32 {
            for x in 0..32 {
                let jitter = ((x + y) % 5) as u8;
                sand.put_pixel(x, y, Rgba([188 + jitter, 138 + jitter, 102 + jitter, 255]));
            }
        }
        assert!(bank.match_buff_cell(&sand, 0.5).is_none());
    }
}
