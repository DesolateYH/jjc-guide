"""把 kb-j3 markdown 离线转成四张 JSON 表。运行时不依赖本脚本。"""
import json, re, os

KB = "/Users/ws.qiu/orca/projects/kb-j3"
OUT = os.path.join(os.path.dirname(__file__), "..", "data")

COMBO_RE = re.compile(r"^## [一二三]、己方：(.+?)（(.+?)）\s*$")
# 任意二级标题；非组合的二级标题（概览/速查表/附录等）必须清空解析状态，
# 否则附录原文会泄漏进上一个组合的小节。
H2_RE = re.compile(r"^##\s+")
# 小节标题必须带 N.N 编号，保留全文作为 title（如「1.0 组合画像与共用资源」），
# 同时不会误匹配附录的「### 1. 某文章」。
SUB_RE = re.compile(r"^###\s+(\d+\.\d+)\s+(.+?)\s*$")
# 两种要点格式都要吃：
#   - **标签**：正文【资料｜S4】（对阵矩阵文件）
#   - 【资料】正文；或 - 【资料明确说明】正文（组合/附录文件）
POINT_BOLD_RE = re.compile(r"^-\s+\*\*(.+?)\*\*[：:]\s*(.+?)\s*$")
POINT_TAG_RE = re.compile(r"^-\s+【(?:资料明确说明|资料|推断)】\s*(.+?)\s*$")
SRC_RE = re.compile(r"【(?:资料|资料明确说明)[｜|]([S]\d+)】|\[(S\d+)\]")

def _freshness(text: str) -> str:
    if "苍生" in text and ("本赛季" in text or "当前" in text):
        return "苍生赛季"
    return "旧赛季需复核"

def _source(text: str, src_table: dict) -> str:
    m = SRC_RE.search(text)
    if not m:
        return ""
    sid = m.group(1) or m.group(2)
    return src_table.get(sid, "")

def _parse_source_table(lines):
    table = {}
    for ln in lines:
        m = re.match(r"^\|\s*(S\d+)\s*\|.*?\|\s*(https?://\S+?)\s*\|", ln)
        if m:
            table[m.group(1)] = m.group(2)
    return table

def parse_combos(md: str):
    lines = md.splitlines()
    src = _parse_source_table(lines)
    combos, cur, section = {}, None, None
    for ln in lines:
        m = COMBO_RE.match(ln)
        if m:
            key = m.group(1).strip()
            cur = combos.setdefault(key, {"key": key, "name": m.group(0).split("：",1)[1].strip(), "sections": {}})
            section = None
            continue
        if H2_RE.match(ln):
            cur, section = None, None
            continue
        sm = SUB_RE.match(ln)
        if sm and cur is not None:
            # 保留 KB 原文标题的编号（如「1.0 组合画像与共用资源」），
            # 与 model.rs GuideSection.title 的约定一致。
            section = f"{sm.group(1)} {sm.group(2)}"
            cur["sections"].setdefault(section, [])
            continue
        bold = POINT_BOLD_RE.match(ln)
        tag = POINT_TAG_RE.match(ln)
        if cur is not None and section is not None:
            if bold:
                text = f"{bold.group(1)}：{bold.group(2)}"
                cur["sections"][section].append({"text": text, "source": _source(ln, src), "freshness": _freshness(bold.group(2))})
            elif tag:
                cur["sections"][section].append({"text": tag.group(1), "source": _source(ln, src), "freshness": _freshness(tag.group(1))})
    # 转成 Rust ComboGuide 的 sections: [{title, points}] 结构
    for c in combos.values():
        c["sections"] = [{"title": t, "points": pts} for t, pts in c["sections"].items()]
    return combos

def parse_matchups(md: str):
    lines = md.splitlines()
    src = _parse_source_table(lines)
    out, own, enemy = [], None, None
    for ln in lines:
        m = COMBO_RE.match(ln)
        if m:
            own, enemy = m.group(1).strip(), None
            continue
        if H2_RE.match(ln):
            own, enemy = None, None
            continue
        sm = SUB_RE.match(ln)
        if sm:
            head = sm.group(2)
            if "vs" in head:
                enemy = re.split(r"[（(]", head)[0].replace("vs","").strip()
                out.append({"own_combo": own, "enemy_type": enemy, "points": []})
            else:
                enemy = None  # 非对阵小节（如「2.0 组合画像」）不得挂到上一条对阵
            continue
        pm = POINT_BOLD_RE.match(ln) or POINT_TAG_RE.match(ln)
        if pm and out and enemy is not None:
            text = f"{pm.group(1)}：{pm.group(2)}" if POINT_BOLD_RE.match(ln) else pm.group(1)
            out[-1]["points"].append({"text": text, "source": _source(ln, src), "freshness": _freshness(text)})
    return out

def parse_classes(kb: str):
    classes = {}
    for rel in ("02-近战职业", "03-远程职业", "04-治疗职业"):
        d = os.path.join(kb, rel)
        for fn in os.listdir(d):
            if not fn.endswith(".md") or fn.startswith("00-"):
                continue
            name = fn[:-3]
            classes.setdefault(name, {"name": name, "grab_signals": [], "burst": [], "countered_by": [], "talents": []})
    return classes

def _read(kb, rel):
    with open(os.path.join(kb, rel), encoding="utf-8") as f: return f.read()

def main():
    os.makedirs(OUT, exist_ok=True)
    match_md = _read(KB, "06-组合打法/04-对阵各阵容应对.md")
    combos = parse_combos(match_md)
    matchups = parse_matchups(match_md)
    classes = parse_classes(KB)
    generic = {
        "control_tiers": ["锁足/定身 < 晕眩 < 眩晕 < 击倒；击倒是最高级控制，无法被低级覆盖，也无法被第三方解控解除"],
        "heal_reduction_rules": ["同一目标同一时间同种减疗只存一种，取高值；普通/额外减疗异类可共存（本赛季规则）"],
        "four_dimensions": ["控制、生存、压制、爆发缺一不可；以小博大，用小爆发换对方大技能"],
    }
    for name, obj in [("combos", combos), ("classes", classes), ("matchups", matchups), ("generic", generic)]:
        with open(os.path.join(OUT, f"{name}.json"), "w", encoding="utf-8") as f:
            json.dump(obj, f, ensure_ascii=False, indent=2)
    print(f"wrote 4 tables: combos={len(combos)} classes={len(classes)} matchups={len(matchups)}")

if __name__ == "__main__":
    main()
