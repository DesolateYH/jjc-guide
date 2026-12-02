"""从奇穴面板截图裁切图标模板，生成 data/talent_icons/。

用法（rects 为像素坐标 "x,y,w,h;..."，names 与 rects 一一对应；坐标以实际标定为准）：

    python3 tools/crop_talent_icons.py --shot panel_1920x1080.png --class 天策 \
        --rects "800,300,36,36;844,300,36,36" --names "青阳,破重围"

注意：模板尺寸不得大于运行时槽位（talent_profiles 标定的矩形）。识别器会静默跳过
大于槽位的模板——那将导致全部槽位「未识别」且没有任何日志指向尺寸问题。

产物：data/talent_icons/<心法>/<奇穴名>.png + talent_icons.json（id/name/file）。
json 按心法合并：同心法重裁替换其条目，其他心法保留。
"""
import argparse
import json
import os
import sys

from PIL import Image


def crop_panel(shot_path, rects, names, class_name, out_dir):
    if len(rects) != len(names):
        raise ValueError(f"槽位数 {len(rects)} 与奇穴名数 {len(names)} 不一致")
    if not class_name:
        raise ValueError("class_name 不能为空")
    if any(sep in class_name for sep in ("/", "\\", "..")):
        raise ValueError(f"class_name 含路径分隔符：{class_name}")
    names = [n.strip() for n in names]
    if len(set(names)) != len(names):
        raise ValueError(f"奇穴名重复：{names}")
    img = Image.open(shot_path).convert("RGBA")
    entries = []
    for (x, y, w, h), name in zip(rects, names):
        if w <= 0 or h <= 0:
            raise ValueError(f"槽位 {name} 宽高必须为正：{x},{y},{w},{h}")
        if x < 0 or y < 0 or x + w > img.width or y + h > img.height:
            raise ValueError(f"槽位 {name} 超出截图范围：{x},{y},{w},{h}")
        name = name.strip()
        if not name:
            raise ValueError("奇穴名不能为空")
        if any(sep in name for sep in ("/", "\\", "..")):
            raise ValueError(f"奇穴名含路径分隔符：{name}")
        crop = img.crop((x, y, x + w, y + h))
        rel = f"{class_name}/{name}.png"
        os.makedirs(os.path.join(out_dir, class_name), exist_ok=True)
        crop.save(os.path.join(out_dir, rel))
        entries.append({"id": f"{class_name}/{name}", "name": name, "file": rel})
    meta_path = os.path.join(out_dir, "talent_icons.json")
    existing = []
    if os.path.exists(meta_path):
        with open(meta_path, encoding="utf-8") as f:
            existing = json.load(f)
    kept = [e for e in existing if not e.get("file", "").startswith(f"{class_name}/")]
    merged = kept + entries
    with open(meta_path, "w", encoding="utf-8") as f:
        json.dump(merged, f, ensure_ascii=False, indent=2)
    return entries


def _parse_rects(s):
    rects = []
    for part in s.split(";"):
        part = part.strip()
        if not part:
            continue
        vals = [int(v) for v in part.split(",")]
        if len(vals) != 4:
            raise ValueError(f"槽位坐标格式应为 x,y,w,h：{part}")
        rects.append(tuple(vals))
    return rects


def main(argv=None):
    ap = argparse.ArgumentParser(description="裁切奇穴面板图标模板")
    ap.add_argument("--shot", required=True, help="面板截图 PNG")
    ap.add_argument("--class", dest="class_name", required=True, help="心法名，如 天策")
    ap.add_argument("--rects", required=True, help='像素坐标 "x,y,w,h;x,y,w,h"')
    ap.add_argument("--names", required=True, help='奇穴名 "青阳,破重围"，与 rects 一一对应')
    ap.add_argument(
        "--out",
        default=os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "data", "talent_icons")),
        help="输出目录（默认 data/talent_icons）",
    )
    args = ap.parse_args(argv)
    rects = _parse_rects(args.rects)
    names = [n.strip() for n in args.names.split(",")]
    entries = crop_panel(args.shot, rects, names, args.class_name, args.out)
    print(f"wrote {len(entries)} template(s) -> {args.out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
