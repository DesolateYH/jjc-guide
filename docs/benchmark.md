# 性能基准

目标：按热键到悬浮窗出结果 < 3s。

识别准确率的真实截图校准与回归测试见 `docs/recognition-calibration.md`
（`cd src-tauri && cargo test --test recognition_real`）。

方法：
1. 用 `tests/fixtures/` 下的真实 3v3 截图，在目标 Windows 机上跑 `cargo tauri dev`。
2. 触发 Ctrl+Shift+G，观察 DevTools console 的 `analysis ms:`。
3. 连续 10 次取 P95，须 < 3000ms；识别部分目标 < 1000ms。
4. 记录机器配置、分辨率、游戏是否全屏。
