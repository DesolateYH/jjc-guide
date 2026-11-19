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

# --- regression cases for the appendix-leak / matchup-source defects ---

APPENDIX_SAMPLE = """# 对阵各阵容应对

## 一、己方：策藏（天策 + 藏剑）
### 1.0 组合画像与共用资源
- **定位**：天策是辅助型外功。【资料｜S4】
### 1.1 vs 双近战菜刀（苍藏 / 策霸）
- **集火目标**：优先压对方天策。【资料｜S5】

## 四、覆盖度速查表
- **覆盖**：这里是速查表内容，不是攻略要点。

## 附录：链接正文提取
### 1. 某文章
- **附录摘录**：这是附录原文摘录，不应进入数据。【资料｜S5】
### 16. 另一篇文章
- **附录摘录2**：更多附录原文。
"""

SOURCE_SAMPLE = """# 对阵各阵容应对

| 编号 | 来源 | URL | 时效 |
| S5 | 52pk 气纯心得 | https://example.com/s5 | 2012 |

## 一、己方：策藏（天策 + 藏剑）
### 1.1 vs 双近战菜刀（苍藏 / 策霸）
- **集火目标**：优先压对方天策。【资料｜S5】
"""

def test_appendix_content_excluded():
    combos = build_data.parse_combos(APPENDIX_SAMPLE)
    secs = combos["策藏"]["sections"]
    assert len(secs) == 2
    assert all("某文章" not in s["title"] and "另一篇文章" not in s["title"] for s in secs)
    assert all("附录摘录" not in p["text"] for s in secs for p in s["points"])
    ms = build_data.parse_matchups(APPENDIX_SAMPLE)
    assert all("附录摘录" not in p["text"] for m in ms for p in m["points"])

def test_matchup_points_keep_source():
    ms = build_data.parse_matchups(SOURCE_SAMPLE)
    pts = ms[0]["points"]
    assert len(pts) == 1
    assert pts[0]["source"] == "https://example.com/s5"
