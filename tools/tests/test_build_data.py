import sys, os
sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import build_data

SAMPLE = """# 对阵各阵容应对

## 一、己方：策藏（天策 + 藏剑）
### 1.0 组合画像与共用资源
- **定位**：天策是辅助型外功。【资料｜S4】
- **短板**：几乎没有拆集火能力。【推断】
### 1.1 vs 双近战菜刀（苍藏 / 策霸）
- **集火目标**：优先压对方天策。【资料｜S5】
"""

def test_parse_combo_heading():
    combos = build_data.parse_combos(SAMPLE)
    assert "策藏" in combos
    assert combos["策藏"]["name"] == "策藏（天策 + 藏剑）"

def test_points_keep_text_source_freshness():
    combos = build_data.parse_combos(SAMPLE)
    sec = next(s for s in combos["策藏"]["sections"] if s["title"] == "1.0 组合画像与共用资源")
    assert any("定位" in p["text"] for p in sec["points"])
    assert all(p["freshness"] for p in sec["points"])

def test_matchup_type_extraction():
    ms = build_data.parse_matchups(SAMPLE)
    assert any(m["enemy_type"] == "双近战菜刀" for m in ms)
