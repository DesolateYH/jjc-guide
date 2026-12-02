import sys, os
sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import pytest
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

# --- class guide parsing ---

CLASS_DIRS = ("02-近战职业", "03-远程职业", "04-治疗职业")
CLASS_BUCKETS = ("grab_signals", "burst", "countered_by", "talents")


def _write_class_kb(tmp_path, md, filename="天策.md", rel="02-近战职业"):
    for d in CLASS_DIRS:
        (tmp_path / d).mkdir(parents=True, exist_ok=True)
    (tmp_path / rel / filename).write_text(md, encoding="utf-8")
    return tmp_path


def _all_class_points(classes, name="天策"):
    return [p for bucket in CLASS_BUCKETS for p in classes[name][bucket]]


CLASS_SAMPLE = """# 天策（傲血战意）

## 来源列表
| 编号 | 来源 | URL | 时效 |
| S5 | 52pk 天策心得 | https://example.com/s5 | 2012 |

## 1. 职业特点与定位
- 【资料】没有分类关键词的要点应跳过。【资料｜S5】

## 2. 打法思路
### 起手 / 连招
- 【资料】起手连招也应跳过。【资料｜S5】
### 爆发
- **爆发**：半血灭接龙牙。【资料｜S5】
### 防守 / 拆火
- 【资料】被缴械时先拉开。【资料｜S5】

## 3. 关键抓点（控制链与爆发窗口）
- **破绽**：交解控后可以抓。【资料｜S5】
- 【资料】免控结束前两秒是抓点机会。【资料｜S5】

## 4. 被克制与应对
- **应对**：被剑飞打断任驰骋后要补免控。【资料｜S5】

## 5. 奇穴配置
### 怒翼（入门）
- **奇穴**：青阳、霹雳、飞遁。【资料｜S5】
"""


def test_class_points_are_bucketed_by_heading(tmp_path):
    classes = build_data.parse_classes(str(_write_class_kb(tmp_path, CLASS_SAMPLE)))
    c = classes["天策"]

    assert set(c) == {"name", "grab_signals", "burst", "countered_by", "talents"}
    assert c["name"] == "天策"
    assert all(set(p) == {"text", "source", "freshness"} for p in _all_class_points(classes))
    assert [p["text"] for p in c["grab_signals"]] == [
        "破绽：交解控后可以抓。【资料｜S5】",
        "免控结束前两秒是抓点机会。【资料｜S5】",
    ]
    assert [p["text"] for p in c["burst"]] == ["爆发：半血灭接龙牙。【资料｜S5】"]
    assert [p["text"] for p in c["countered_by"]] == [
        "被缴械时先拉开。【资料｜S5】",
        "应对：被剑飞打断任驰骋后要补免控。【资料｜S5】",
    ]
    assert [p["text"] for p in c["talents"]] == ["奇穴：青阳、霹雳、飞遁。【资料｜S5】"]

    texts = [p["text"] for p in _all_class_points(classes)]
    assert all("没有分类关键词" not in t for t in texts)
    assert all("起手连招" not in t for t in texts)


CLASS_SOURCE_SAMPLE = """## 来源列表
| 编号 | 来源 | URL | 时效 |
| S5 | 52pk 天策心得 | https://example.com/s5 | 2012 |

## 关键抓点
- **破绽**：苍生本赛季免控结束前可抓。【资料｜S5】
- 【资料明确说明】旧赛季的抓点资料。【资料｜S5】
"""


def test_class_source_table_resolves_url_and_freshness(tmp_path):
    classes = build_data.parse_classes(str(_write_class_kb(tmp_path, CLASS_SOURCE_SAMPLE)))
    pts = classes["天策"]["grab_signals"]

    assert len(pts) == 2
    assert {p["source"] for p in pts} == {"https://example.com/s5"}
    assert all(p["freshness"] for p in pts)
    assert pts[0]["freshness"] == "苍生赛季"


CLASS_UNKNOWN_SAMPLE = """## 1. 职业特点与定位
- 【资料】定位不是四类要点。【资料｜S5】
### 闲聊
- **破绽**：标题没有关键词，不能进抓点。【资料｜S5】

## 2. 关键抓点
- **破绽**：这条应该进抓点。【资料｜S5】

## 3. 暂缺项
- 【资料】暂缺内容不能进桶。【资料｜S5】

## 附录：链接正文提取
### T2-5 爆发 / 减伤 / 免控窗口
- 【资料】附录里的爆发不能泄漏。【资料｜S5】
"""


def test_unrecognized_headings_do_not_leak(tmp_path):
    classes = build_data.parse_classes(str(_write_class_kb(tmp_path, CLASS_UNKNOWN_SAMPLE)))
    c = classes["天策"]

    assert [p["text"] for p in c["grab_signals"]] == ["破绽：这条应该进抓点。【资料｜S5】"]
    assert c["burst"] == []
    assert c["countered_by"] == []
    assert c["talents"] == []

    texts = [p["text"] for p in _all_class_points(classes)]
    assert all("定位不是" not in t for t in texts)
    assert all("闲聊" not in t for t in texts)
    assert all("暂缺内容" not in t for t in texts)
    assert all("附录里的爆发" not in t for t in texts)


def test_missing_class_directory_raises_actionable_error(tmp_path):
    (tmp_path / "02-近战职业").mkdir()
    (tmp_path / "03-远程职业").mkdir()
    with pytest.raises(FileNotFoundError) as excinfo:
        build_data.parse_classes(str(tmp_path))

    msg = str(excinfo.value)
    assert "04-治疗职业" in msg
    assert "KB_J3" in msg
    assert "--kb" in msg


def test_main_reports_missing_kb_without_traceback(tmp_path, capsys):
    rc = build_data.main(["--kb", str(tmp_path / "missing-kb")])
    err = capsys.readouterr().err

    assert rc == 2
    assert "KB_J3" in err
    assert "--kb" in err
    assert "Traceback" not in err


CLASS_REAL_FORMAT_SAMPLE = """## 来源列表
| 编号 | 来源 | 日期 | 说明 |
| S1 | https://example.com/s1 | 2026-11-02 | 当前赛季 |

## 3. 奇穴（天赋）配置及理由
- 奶秀属于团队空间治疗心法【来源S1】。
### 本赛季可确认的信息
- 调整【鸾月】与【承清】以简化铺 HOT【来源S1】。

## 4. 被抓时的生存与拆火手段
- 鹊踏枝是核心解控，应留一层应对转火【来源S1】。

## 5. 驱散 / 减伤关键点
- 风袖低昂提供 50% 伤害化解【来源S1】。
"""


def test_real_class_format_bare_bullets_and_source_marks(tmp_path):
    classes = build_data.parse_classes(
        str(_write_class_kb(tmp_path, CLASS_REAL_FORMAT_SAMPLE, filename="奶秀.md"))
    )
    c = classes["奶秀"]

    assert [p["text"] for p in c["talents"]] == [
        "奶秀属于团队空间治疗心法。",
        "调整【鸾月】与【承清】以简化铺 HOT。",
    ]
    assert [p["text"] for p in c["countered_by"]] == [
        "鹊踏枝是核心解控，应留一层应对转火。",
        "风袖低昂提供 50% 伤害化解。",
    ]
    all_points = _all_class_points(classes, "奶秀")
    assert all(p["source"] == "https://example.com/s1" for p in all_points)
    assert all("【来源S1】" not in p["text"] and "https://" not in p["text"] for p in all_points)


def test_class_name_comes_from_filename_stem(tmp_path):
    kb = _write_class_kb(tmp_path, "## 关键抓点\n- 【资料】抓点内容。\n", filename="测试心法.md")
    (kb / "02-近战职业" / "00-近战职业总览.md").write_text(
        "## 关键抓点\n- 【资料】总览不是职业。\n", encoding="utf-8"
    )

    classes = build_data.parse_classes(str(kb))

    assert list(classes) == ["测试心法"]
    assert classes["测试心法"]["name"] == "测试心法"


SAMPLE_TALENTS = """# 冰心
| 编号 | 来源 | URL |
| S1 | 某文章 | https://example.com/s1 |

## 关键抓点
- 没点承华时要么带免控/减伤，要么解掉剑气防被抓死。【来源S1】

## 奇穴配置
- 【御龙】（第二重）：亢龙内力需求降到 30%。【来源S1】
- 【资料明确说明】这是一句不应产生奇穴名的描述。
- 己方建议切换：把第 5 层换成玉骨。【来源S1】
- 具体切法见 05-奇穴切换指南.md。
"""

def test_talent_conditional_sentence_extracted():
    out = build_data.extract_talent_points(SAMPLE_TALENTS.splitlines(), build_data._parse_source_table(SAMPLE_TALENTS.splitlines()))
    assert "承华" in out
    p = out["承华"][0]
    assert "没点承华时" in p["text"]
    assert p["source"] == "https://example.com/s1"
    assert p["freshness"]

def test_talent_descriptive_under_qixue_heading():
    src = build_data._parse_source_table(SAMPLE_TALENTS.splitlines())
    out = build_data.extract_talent_points(SAMPLE_TALENTS.splitlines(), src)
    assert "御龙" in out
    assert "亢龙内力需求" in out["御龙"][0]["text"]

def test_talent_blacklist_and_meta_tags():
    src = build_data._parse_source_table(SAMPLE_TALENTS.splitlines())
    out = build_data.extract_talent_points(SAMPLE_TALENTS.splitlines(), src)
    # 「己方建议切换」「切换指南」主语行不入表；元标记不是奇穴名。
    assert "玉骨" not in out
    assert "资料明确说明" not in out
    assert "切换指南" not in out

def test_talent_class_attribution(tmp_path):
    # 职业文件归心法，其余目录归「综合」；00- 开头文件与非 02/03/04 目录同归「综合」。
    kb = tmp_path / "kb"
    (kb / "02-近战职业").mkdir(parents=True)
    (kb / "06-组合打法").mkdir()
    (kb / "02-近战职业" / "天策.md").write_text(
        "- 没点青阳时灭没有免控。\n", encoding="utf-8")
    (kb / "06-组合打法" / "某组合.md").write_text(
        "- 不点乘龙时绝不能提前拆伞。\n", encoding="utf-8")
    out = build_data.parse_talents(str(kb))
    assert "天策" in out and any(e["name"] == "青阳" for e in out["天策"]["talents"])
    assert "综合" in out and any(e["name"] == "乘龙" for e in out["综合"]["talents"])
    assert all("talents" in v for v in out.values())

def test_talents_json_artifact():
    # 构建产物结构回归：字段齐全、非空（Task 5 Step 5 生成后生效）。
    import json, os
    path = os.path.join(os.path.dirname(__file__), "..", "..", "data", "talents.json")
    with open(path, encoding="utf-8") as f:
        data = json.load(f)
    assert data, "talents.json 不应为空"
    total = 0
    for class_name, bucket in data.items():
        assert class_name and isinstance(bucket["talents"], list)
        for entry in bucket["talents"]:
            assert entry["name"]
            assert entry["points"], f"{class_name}/{entry['name']} 不应有空 points"
            for p in entry["points"]:
                assert "text" in p and "source" in p and "freshness" in p
                total += 1
    assert total >= 1
    # 规模与已知样例锚点：防「正则退化仍全绿」。
    assert len(data) >= 20, f"桶数塌缩：{len(data)}"
    # 已知条件句锚点：原承华/没点承华 样例源句为「冰心防断疗：…」（类名前缀），
    # 被综合桶净化正确过滤——改用必然存活的乘龙样例（源句以【碧海逍遥】开头，非门派前缀）。
    known = any(
        entry["name"] == "乘龙" and any("不点乘龙" in p["text"] for p in entry["points"])
        for bucket in data.values() for entry in bucket["talents"]
    )
    assert known, "已知条件句「不点乘龙」应存在于产物"
    # 去重契约：任意桶内同奇穴不得有重复 text。
    for bucket in data.values():
        for entry in bucket["talents"]:
            texts = [p["text"] for p in entry["points"]]
            assert len(texts) == len(set(texts)), f"{entry['name']} 存在重复 text"


def test_talent_dedup_same_file_and_across_files(tmp_path):
    kb = tmp_path / "kb"
    (kb / "02-近战职业").mkdir(parents=True)
    (kb / "06-组合打法").mkdir()
    # 同文件两行相同文本 → 只留 1 条（seen 随添加更新的回归锚点）。
    (kb / "02-近战职业" / "天策.md").write_text(
        "- 没点青阳时灭没有免控。\n- 没点青阳时灭没有免控。\n", encoding="utf-8")
    # 两个文件同句 → 跨文件仍去重（seen 每文件重建，但 entry 已有该 text）。
    (kb / "06-组合打法" / "甲.md").write_text(
        "- 不点乘龙时绝不能提前拆伞。\n", encoding="utf-8")
    (kb / "06-组合打法" / "乙.md").write_text(
        "- 不点乘龙时绝不能提前拆伞。\n", encoding="utf-8")
    out = build_data.parse_talents(str(kb))
    tq = next(e for e in out["天策"]["talents"] if e["name"] == "青阳")
    assert len(tq["points"]) == 1, "同文件重复文本必须只留 1 条"
    cl = next(e for e in out["综合"]["talents"] if e["name"] == "乘龙")
    assert len(cl["points"]) == 1, "跨文件同句必须去重"


def test_talent_zero_dash_file_goes_to_comprehensive(tmp_path):
    # 00- 开头文件即使放在职业目录也归「综合」（修 Minor #2：注释曾承诺但无覆盖）。
    kb = tmp_path / "kb"
    (kb / "02-近战职业").mkdir(parents=True)
    (kb / "02-近战职业" / "00-总览.md").write_text(
        "- 没点破重围时封轻功缺失。\n", encoding="utf-8")
    out = build_data.parse_talents(str(kb))
    assert "综合" in out and "天策" not in out


def test_parse_talents_missing_path_raises(tmp_path):
    import pytest
    with pytest.raises(FileNotFoundError):
        build_data.parse_talents(str(tmp_path / "nope-kb"))


def test_comprehensive_bucket_filters_scoped_and_junk(tmp_path):
    kb = tmp_path / "kb"
    (kb / "06-组合打法").mkdir(parents=True)
    # 「类名前缀 → 过滤」需要非空 class_names：补一个类文件（真实 KB 中 冰心
    # 位于 03-远程职业、非 00- 开头），否则 _collect_class_names 返回空集，
    # 类名规则永远不命中——这是计划样例本身的缺口，断言按计划原样保留。
    (kb / "03-远程职业").mkdir(parents=True)
    (kb / "03-远程职业" / "冰心.md").write_text("占位\n", encoding="utf-8")
    (kb / "06-组合打法" / "x.md").write_text(
        "- 冰心防断疗：没点承华时先处理。\n"      # 类名前缀 → 过滤
        "- 模式·测试：没点青阳时改。\n"            # X·Y： → 过滤
        "- 武学修复（PVP 相关）：没点青阳时改。\n"  # X（Y）： → 过滤
        # 抽取名恰为「第一层」「技能」（实证：冒号截断），断言精确命中——
        # 原样例抽出的是「第一层该」「技能有哪」，断言空转、变异不红。
        "- 奇穴第一层：怎么点。\n"                 # 碎片名 → 整条目跳过
        "- 奇穴技能：有哪些。\n"                   # 碎片名 → 整条目跳过
        "- 【冰心·云裳心经】没点青阳时改。\n"      # 形态5：括内含类名 → 过滤
        "- 【青阳】没点青阳时：灭没有免控。\n"      # 形态5：奇穴名括号（无类名）→ 保留
        "- 没点青阳时：灭没有免控。\n"            # 通用条件句 → 保留
        # 形态6/7（11A v2）：门派全名/心法全名不在类名词表（文件 stem 是短别名）。
        "- 七秀云裳心经：没点青阳时改。\n"        # 裸门派前缀 → 过滤
        "- 万花离经易道：没点太素九针时把自济留着。\n"  # 裸心法全名前缀 → 过滤
        "- 【五毒·補天訣】没点青阳时改。\n"        # 首括含门派（括内无类名）→ 过滤
        "- 【武学调整】万花#离经易道#修复，没点青阳时再改。\n"  # 聚合行：首括非门派、裸起始非门派 → 保留
        "\n", encoding="utf-8")
    out = build_data.parse_talents(str(kb))
    zh = out["综合"]["talents"]
    names = {e["name"] for e in zh}
    assert "青阳" in names, "通用条件句必须保留"
    assert "第一层" not in names and "技能" not in names, "碎片名必须剔除"
    texts = [p["text"] for e in zh for p in e["points"]]
    assert any("没点青阳时" in t for t in texts)
    assert not any(t.startswith("冰心防断疗") for t in texts)
    assert not any("武学修复" in t for t in texts)
    assert not any(t.startswith("【冰心") for t in texts), "类名括号前缀必须过滤"
    assert any(t.startswith("【青阳】") for t in texts), "奇穴名括号必须保留"
    import re as _re
    assert not any(_re.match(r"^[一-龥]{2,4}·", t) for t in texts)
    # 形态6/7（11A v2）：门派/心法全名前缀必须过滤。
    assert not any(t.startswith("七秀云裳心经") for t in texts), "裸门派前缀必须过滤"
    assert not any(t.startswith("万花离经易道") for t in texts), "裸心法全名前缀必须过滤"
    assert not any(t.startswith("【五毒") for t in texts), "首括含门派必须过滤"
    # 精确性：真聚合行（首括=武学调整、裸起始非门派）必须保留。
    assert any(t.startswith("【武学调整】") for t in texts), "聚合行必须保留"


def test_scoped_point_faction_and_spec_full_names():
    # 形态6/7（11A v2）：类名词表只有 KB 文件 stem（短别名），门派全名/心法全名
    # 两段都匹配不上——实测综合桶残留 86 点，需独立词汇表兜住。
    cls = {"奶秀", "花间"}   # 短别名：与「七秀云裳心经」「万花离经易道」均不重叠
    # 裸前缀（startswith only，形态6）
    assert build_data._is_scoped_point("七秀云裳心经：没点青阳时改。", cls)
    assert build_data._is_scoped_point("万花离经易道：把太素九针融入自济。", cls)
    # 首括含门派/心法（仅看 ^【…】，形态7）
    assert build_data._is_scoped_point("【五毒·補天訣】没点青阳时改。", cls)
    assert build_data._is_scoped_point("【七秀·云裳心经】没点青阳时改。", cls)
    # KEEP：首括=武学调整、裸起始非门派——聚合行不得误伤
    assert not build_data._is_scoped_point("【武学调整】万花#离经易道#修复。", cls)
    assert not build_data._is_scoped_point("没点青阳时：灭没有免控。", cls)


def test_scoped_point_shape5_braced_faction_prefix():
    # 形态5：【门派·心法】括号前缀——括内命中类名才滤，奇穴名括号必须放行。
    cls = {"万花", "冰心", "唐门"}
    assert build_data._is_scoped_point("【万花·花间游】对【踏蓮】这类奇穴要点吗。", cls)
    assert build_data._is_scoped_point("【唐门·天罗诡道】机关先手。", cls)
    assert not build_data._is_scoped_point("【青阳】没点青阳时：灭没有免控。", cls)
    assert not build_data._is_scoped_point("【横断山河】起手爆发。", cls)


def test_comprehensive_bucket_scoped_and_junk_free():
    # 真实产物锚点：综合桶零门派前缀、零碎片名（变异时必须红）。
    import json, os, re
    base = os.path.join(os.path.dirname(__file__), "..", "..", "data")
    with open(os.path.join(base, "talents.json"), encoding="utf-8") as f:
        data = json.load(f)
    with open(os.path.join(base, "classes.json"), encoding="utf-8") as f:
        cls_names = set(json.load(f).keys())
    zh = data.get("综合", {"talents": []})["talents"]
    assert zh, "综合桶不应为空"
    for e in zh:
        assert not build_data._is_junk_composite_name(e["name"]), f"碎片名: {e['name']}"
        for p in e["points"]:
            assert not build_data._is_scoped_point(p["text"], cls_names), f"{e['name']}: {p['text'][:40]}"
