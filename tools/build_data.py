"""把 kb-j3 markdown 离线转成四张 JSON 表。运行时不依赖本脚本。"""
import argparse, json, re, os, sys

KB_ENV = "KB_J3"
DEFAULT_KB = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", "kb-j3"))
OUT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "data"))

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

CLASS_DIRS = ("02-近战职业", "03-远程职业", "04-治疗职业")
# 顺序即优先级：同时含「抓点」和「爆发」的标题（如「关键抓点（控制链与爆发窗口）」）归抓点。
CLASS_BUCKETS = (
    ("grab_signals", ("抓点", "信号", "破绽", "机会", "打断", "进攻窗口")),
    ("burst", ("爆发", "伤害", "击杀", "斩杀")),
    ("countered_by", ("克制", "被克", "应对", "拆火", "防守", "生存", "减伤", "驱散", "被抓", "自保")),
    ("talents", ("奇穴", "天赋", "加点", "配置", "秘籍")),
)
CLASS_HEADING_RE = re.compile(r"^(#{2,3})\s+(.+?)\s*$")
# 职业文件既有 `- **标签**：正文`，也有大量裸列表项和行尾【来源Sx】。
CLASS_BULLET_RE = re.compile(r"^\s*-\s+(.+?)\s*$")
CLASS_BOLD_RE = re.compile(r"^\s*-\s+\*\*(.+?)\*\*[：:]\s*(.+?)\s*$")
CLASS_TAG_RE = re.compile(r"^\s*-\s+【(?:资料明确说明|资料|推断|来源)】\s*(.+?)\s*$")
SOURCE_MARK_RE = re.compile(r"【来源\s*(S\d+)[^】]*】")
INLINE_SOURCE_RE = re.compile(
    r"来源\s*(?:（[^）]*）|\([^)]*\))?\s*[：:]\s*(https?://[^\s，。；、）)]+)"
)
URL_RE = re.compile(r"https?://[^\s，。；、）)]+")

def resolve_kb(cli_kb=None):
    """CLI --kb 优先，其次 KB_J3，最后默认到仓库同级的 projects/kb-j3。"""
    raw = cli_kb or os.environ.get(KB_ENV) or DEFAULT_KB
    return os.path.abspath(os.path.expanduser(os.path.expandvars(raw)))

def _require_kb(kb):
    if not os.path.isdir(kb):
        raise FileNotFoundError(
            f"找不到 kb-j3 知识库根目录：{kb}\n"
            f"请设置环境变量 {KB_ENV}=<kb-j3 路径>，或使用 --kb <kb-j3 路径>。"
        )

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
    """解析来源表；兼容「URL 在第二列」和「URL 在第三列」两种表头。"""
    table = {}
    for ln in lines:
        if not ln.lstrip().startswith("|"):
            continue
        cells = [c.strip() for c in ln.strip().strip("|").split("|")]
        if not cells:
            continue
        sid = cells[0]
        if not re.match(r"^S\d+$", sid):
            continue
        for cell in cells[1:]:
            m = re.search(r"https?://\S+", cell)
            if m:
                table[sid] = m.group(0).rstrip("，。；、）)")
                break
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

def _class_source(text: str, src_table: dict) -> str:
    """职业文件来源优先级：行内【来源Sx】→ 行内「来源：URL」→ 任意 URL。"""
    m = SOURCE_MARK_RE.search(text)
    if m:
        url = src_table.get(m.group(1), "")
        if url:
            return url
    # 兼容旧的【资料｜S5】/ [S5] 标记。
    m = SRC_RE.search(text)
    if m:
        url = src_table.get(m.group(1) or m.group(2), "")
        if url:
            return url
    m = INLINE_SOURCE_RE.search(text)
    if m:
        return m.group(1).rstrip("，。；、）)")
    m = URL_RE.search(text)
    return m.group(0).rstrip("，。；、）)") if m else ""


def _clean_class_text(text: str) -> str:
    """去掉行尾来源标记/链接，避免展示文本里重复出现 URL。"""
    text = SOURCE_MARK_RE.sub("", text)
    text = INLINE_SOURCE_RE.sub("", text)
    text = re.sub(r"【(?:资料明确说明|资料|推断|来源)】", "", text)
    return text.strip(" \t\r\n-—")


def _bucket_for_heading(title: str):
    for bucket, keywords in CLASS_BUCKETS:
        if any(k in title for k in keywords):
            return bucket
    return None

def _parse_class_md(md: str):
    """返回 ({bucket: [Point...]}, 被跳过的未分类要点数)。"""
    lines = md.splitlines()
    src = _parse_source_table(lines)
    points = {bucket: [] for bucket, _ in CLASS_BUCKETS}
    h2_bucket = h3_bucket = None
    in_appendix = False
    skipped = 0
    for ln in lines:
        hm = CLASS_HEADING_RE.match(ln)
        if hm:
            level = len(hm.group(1))
            title = hm.group(2).strip()
            if level == 2:
                # 附录的 H3 标题常含「爆发/奇穴」等关键词，整段排除以免泄漏。
                in_appendix = title.startswith("附录")
                h2_bucket = None if in_appendix else _bucket_for_heading(title)
                h3_bucket = None
            elif in_appendix:
                h3_bucket = None
            else:
                # H3 未命中关键词时保留 H2 的分类（如「奇穴」下的具体流派小节）。
                h3_bucket = _bucket_for_heading(title)
            continue

        bullet = CLASS_BULLET_RE.match(ln)
        if not bullet:
            continue
        bucket = h3_bucket or h2_bucket
        if bucket is None:
            skipped += 1
            continue
        bold = CLASS_BOLD_RE.match(ln)
        tag = CLASS_TAG_RE.match(ln)
        if bold:
            text = f"{bold.group(1)}：{bold.group(2)}"
            freshness = _freshness(bold.group(2))
        elif tag:
            text = tag.group(1)
            freshness = _freshness(tag.group(1))
        else:
            text = bullet.group(1)
            freshness = _freshness(text)
        text = _clean_class_text(text)
        if not text:
            continue
        points[bucket].append({"text": text, "source": _class_source(ln, src), "freshness": freshness})
    return points, skipped

# --- 奇穴应对提取（全库扫描，spec §4）---

TALENT_META_TAGS = {
    "资料", "资料明确说明", "推断", "来源", "暂缺", "原文",
    "苍生赛季", "旧赛季需复核", "严格补提取", "资料·旧版层号",
}
TALENT_BRACKET_RE = re.compile(r"【([一-龥]{2,6})】")
# 奇穴X 模式：排除「奇穴名称/奇穴码/奇穴切换」等非奇穴名后缀，避免吞进句子碎片。
TALENT_QIXUE_RE = re.compile(r"奇穴(?!名|码|切|面|板)([一-龥]{2,4})")
# 没点/不点/未点 后紧跟奇穴名：惰性匹配 + 时/标点/行尾前瞻，避免吞掉后文。
TALENT_COND_NAME_RE = re.compile(r"(?:没点|未点|不点)([一-龥]{2,4}?)(?=时|，|,|。|、|）|\)|$)")
TALENT_COND_KW_RE = re.compile(r"没点|未点|不点|点了|点了解控")
# 己方视角/切换建议/奇穴码表等句子已在 matchups/combos 或非本表用途（spec §4 防误伤）。
TALENT_BLACKLIST_RE = re.compile(r"己方|我们|我方|建议切换|切换提示|切换指南|切法见|奇穴码|速查")
# 只扫列表项：`- `、`* `、`1.`、引用 `>`；标题/表格/正文段落不参与。
TALENT_LIST_RE = re.compile(r"^\s*(?:[-*]|\d+[.)]|>)\s+(.+)$")
# 生成物/元数据目录不参与扫描。
TALENT_SKIP_DIRS = {"site", "site-assets", ".site-docs", ".subtitles", ".git", "scripts", "docs", "__pycache__"}


# --- 综合桶净化（Task 11A，最终评审 Important #2）---
# 类名集合：与 parse_talents 归属同谓词（CLASS_DIRS 且非 00- 开头的 .md 文件名 stem）。
def _collect_class_names(kb: str):
    names = set()
    for root, dirs, files in os.walk(kb):
        dirs[:] = sorted(d for d in dirs if d not in TALENT_SKIP_DIRS)
        for fn in sorted(files):
            if fn.lower().endswith(".md") and not fn.startswith("00-"):
                rel = os.path.relpath(os.path.join(root, fn), kb)
                if rel.split(os.sep)[0] in CLASS_DIRS:
                    names.add(os.path.splitext(fn)[0])
    return names

# JX3 稳定门派/心法全名词汇，KB 正文大量出现，与关键词表同为硬编码先例。
# 类名词表只有文件 stem（短别名），门派全名/心法全名两段都匹配不上（11A v2）。
FACTION_NAMES = ("天策", "纯阳", "万花", "七秀", "少林", "藏剑", "五毒", "唐门", "明教",
                 "丐帮", "苍云", "长歌", "霸刀", "蓬莱", "凌雪阁", "衍天宗", "药宗",
                 "北天药宗", "刀宗", "万灵", "万灵山庄", "段氏")
SPEC_FULL_NAMES = ("云裳心经", "补天诀", "補天诀", "隐龙诀", "灵素", "离经易道",
                   "花间游", "冰心诀", "惊羽诀", "天罗诡道", "傲血战意", "铁牢律",
                   "北傲诀", "孤锋诀", "山海心訣", "山海心诀")

def _is_scoped_point(text: str, class_names) -> bool:
    """综合桶正文以「门派/心法/模式」前缀开头 → 非心法无关，剔除。
    实测（原产物 1450 点）：原 4 形态命中 299，形态 5 再 +92 → 共 391；
    连碎片名规则共移除 501 点（与碎片名重叠 11）。
    形态 6/7（11A v2）补的缺口：类名词表 = KB 文件 stem（`奶秀`/`冰心` 等短别名），
    门派全名（`七秀云裳心经：…`）与心法全名（`【五毒·補天訣】…`）都漏，
    实测综合桶残留 86 点，由 FACTION_NAMES/SPEC_FULL_NAMES 兜住。
    形态（共 7）：类名开头（霸刀北傲诀：/天策破重围…）、前 12 字内含类名
    （冰心防断疗：/衍天宗太玄经：）、X·Y：、X（Y）：、
    【门派·心法】括号前缀（首括内含类名才滤，奇穴名括号放行）、
    门派/心法全名裸起始（仅 startswith，不扫全文，聚合行 `…万花#离经易道#…` 不中）、
    首括含门派/心法全名（只看 `^【…】` 首括）。"""
    if any(text.startswith(c) for c in class_names):
        return True
    m = re.match(r"^.{0,12}?[：:]", text)
    if m and any(c in m.group(0) for c in class_names):
        return True
    if re.match(r"^[一-龥]{2,4}·[一-龥]{2,6}[：:]", text):
        return True
    if re.match(r"^[一-龥]{2,6}（[^）]{2,8}）[：:]", text):
        return True
    bm = re.match(r"^【([^】]*)】", text)   # 形态 5/7 共用首括提取
    if bm and any(c in bm.group(1) for c in class_names):   # 形态 5
        return True
    if any(text.startswith(n) for n in FACTION_NAMES + SPEC_FULL_NAMES):   # 形态 6
        return True
    if bm and any(n in bm.group(1) for n in FACTION_NAMES + SPEC_FULL_NAMES):   # 形态 7
        return True
    return False

_JUNK_NAME_LAYER_RE = re.compile(r"^第[一二三四五六七八九十]+[层重套]")
_JUNK_NAME_KEYWORDS = ("选择", "推荐", "代码", "技能", "体系", "数量", "方案",
                       "精简", "层数", "产生", "耗蓝", "占公共", "后增伤")

def _is_junk_composite_name(name: str) -> bool:
    """综合桶里的句子碎片名（实测 27 个第X层式 + 47 个关键词式）。
    判据仅用于综合桶：类桶同形条目（如丐帮「第一重」，实测 58 名/216 次命中）
    不受此判据过滤、也不受影响。"""
    if _JUNK_NAME_LAYER_RE.match(name):
        return True
    if name in _JUNK_NAME_KEYWORDS:
        return True
    return len(name) >= 3 and any(k in name for k in _JUNK_NAME_KEYWORDS)


def _talent_names(body: str):
    """从一行正文里抽奇穴名：【】内、奇穴X、没点X 三种模式，去元标记、保序去重。"""
    names = []
    for rx in (TALENT_BRACKET_RE, TALENT_QIXUE_RE, TALENT_COND_NAME_RE):
        for m in rx.finditer(body):
            n = m.group(1)
            if n not in TALENT_META_TAGS and n not in names:
                names.append(n)
    return names


def extract_talent_points(lines, src_table):
    """扫描一个文件的行，返回 {奇穴名: [Point...]}。

    入表条件（二选一）：条件式（没点/不点/点了…）或描述式（当前标题或本行含「奇穴」）。
    列表行 + 不在黑名单 + 抽得到奇穴名，三者同时满足才入表。
    """
    out = {}
    heading = ""
    for ln in lines:
        hm = CLASS_HEADING_RE.match(ln)
        if hm:
            heading = hm.group(2)
            continue
        if TALENT_BLACKLIST_RE.search(ln):
            continue
        item = TALENT_LIST_RE.match(ln)
        if not item:
            continue
        body = item.group(1)
        names = _talent_names(body)
        if not names:
            continue
        is_cond = bool(TALENT_COND_KW_RE.search(body))
        is_desc = "奇穴" in heading or "奇穴" in body
        if not (is_cond or is_desc):
            continue
        text = _clean_class_text(body)
        if not text:
            continue
        point = {
            "text": text,
            "source": _class_source(ln, src_table),
            "freshness": _freshness(text),
        }
        for n in names:
            out.setdefault(n, []).append(point)
    return out


def parse_talents(kb: str):
    """全库扫描 -> {心法: {"talents": [{name, points}]}}。

    归属：02/03/04 职业目录（非 00- 开头）按文件名归心法，其余归「综合」，
    查询时「综合」对所有心法生效（spec §4）。
    """
    if not os.path.isdir(kb):
        raise FileNotFoundError(f"KB 路径不存在：{kb}")   # 与 parse_classes 语义一致，杜绝「成功但空」
    class_names = _collect_class_names(kb)   # 综合桶净化用（轻量文件名遍历）
    out = {}
    for root, dirs, files in os.walk(kb):
        dirs[:] = sorted(d for d in dirs if d not in TALENT_SKIP_DIRS)
        for fn in sorted(files):
            if not fn.lower().endswith(".md"):
                continue
            rel = os.path.relpath(os.path.join(root, fn), kb)
            top = rel.split(os.sep)[0]
            stem = os.path.splitext(fn)[0]
            cls = stem if (top in CLASS_DIRS and not fn.startswith("00-")) else "综合"
            with open(os.path.join(root, fn), encoding="utf-8") as f:
                lines = f.read().splitlines()
            src = _parse_source_table(lines)
            for name, pts in extract_talent_points(lines, src).items():
                if cls == "综合":
                    if _is_junk_composite_name(name):
                        continue
                    pts = [p for p in pts if not _is_scoped_point(p["text"], class_names)]
                    if not pts:
                        continue   # 全被过滤 → 不建条目（保持「条目必有要点」契约）
                bucket = out.setdefault(cls, {"talents": []})
                entry = next((e for e in bucket["talents"] if e["name"] == name), None)
                if entry is None:
                    entry = {"name": name, "points": []}
                    bucket["talents"].append(entry)
                seen = {p["text"] for p in entry["points"]}
                for p in pts:
                    if p["text"] not in seen:
                        entry["points"].append(dict(p))   # dict(p)：解除同名多键的别名共享
                        seen.add(p["text"])               # 关键修复：去重集合随添加更新
    return out


def parse_classes(kb: str):
    classes = {}
    skipped_total = 0
    for rel in CLASS_DIRS:
        d = os.path.join(kb, rel)
        if not os.path.isdir(d):
            raise FileNotFoundError(
                f"缺少职业目录：{d}\n"
                f"请确认 {KB_ENV} 或 --kb 指向 kb-j3 根目录；"
                f"根目录下应包含：{'、'.join(CLASS_DIRS)}。"
            )
        for root, dirs, files in os.walk(d):
            dirs.sort()
            for fn in sorted(files):
                if not fn.lower().endswith(".md") or fn.startswith("00-"):
                    continue
                name = os.path.splitext(fn)[0]
                with open(os.path.join(root, fn), encoding="utf-8") as f:
                    md = f.read()
                points, skipped = _parse_class_md(md)
                skipped_total += skipped
                obj = classes.setdefault(name, {"name": name, "grab_signals": [], "burst": [], "countered_by": [], "talents": []})
                for bucket, pts in points.items():
                    obj[bucket].extend(pts)
    if skipped_total:
        print(f"classes: skipped {skipped_total} point(s) under unrecognized/appendix headings")
    return classes

def _read(kb, rel):
    path = os.path.join(kb, rel)
    try:
        with open(path, encoding="utf-8") as f:
            return f.read()
    except FileNotFoundError:
        raise FileNotFoundError(f"缺少 KB 文件：{path}") from None

def main(argv=None):
    ap = argparse.ArgumentParser(description="把 kb-j3 markdown 离线转成 data/*.json")
    ap.add_argument("--kb", metavar="PATH", help=f"kb-j3 根目录（覆盖环境变量 {KB_ENV}）")
    args = ap.parse_args(argv)
    kb = resolve_kb(args.kb)
    try:
        _require_kb(kb)
        match_md = _read(kb, "06-组合打法/04-对阵各阵容应对.md")
        combos = parse_combos(match_md)
        matchups = parse_matchups(match_md)
        classes = parse_classes(kb)
        talents = parse_talents(kb)
    except OSError as e:
        print(f"error: {e}", file=sys.stderr)
        print(f"hint: 设置环境变量 {KB_ENV} 或传入 --kb <path>；默认路径：{DEFAULT_KB}", file=sys.stderr)
        return 2

    os.makedirs(OUT, exist_ok=True)
    generic = {
        "control_tiers": ["锁足/定身 < 晕眩 < 眩晕 < 击倒；击倒是最高级控制，无法被低级覆盖，也无法被第三方解控解除"],
        "heal_reduction_rules": ["同一目标同一时间同种减疗只存一种，取高值；普通/额外减疗异类可共存（本赛季规则）"],
        "four_dimensions": ["控制、生存、压制、爆发缺一不可；以小博大，用小爆发换对方大技能"],
    }
    for name, obj in [("combos", combos), ("classes", classes), ("matchups", matchups), ("talents", talents), ("generic", generic)]:
        with open(os.path.join(OUT, f"{name}.json"), "w", encoding="utf-8") as f:
            json.dump(obj, f, ensure_ascii=False, indent=2)
    non_empty = sum(1 for c in classes.values() if any(c[b] for b, _ in CLASS_BUCKETS))
    talent_count = sum(len(v["talents"]) for v in talents.values())
    print(f"wrote 5 tables: combos={len(combos)} classes={len(classes)} matchups={len(matchups)} talents={len(talents)} classes/{talent_count} entries")
    print(f"classes with non-empty content: {non_empty}/{len(classes)}")
    if non_empty == 0:
        print("warning: all class point arrays are empty; check KB headings and point formats", file=sys.stderr)
    return 0

if __name__ == "__main__":
    sys.exit(main())
