import json, os, sys
sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import pytest
from PIL import Image
import crop_talent_icons


def make_shot(path, mark_xy=(10, 10)):
    img = Image.new("RGBA", (100, 100), (30, 30, 30, 255))
    x, y = mark_xy
    for i in range(20):
        for j in range(20):
            img.putpixel((x + i, y + j), (200, 100, 50, 255))
    img.save(path)


def test_crop_panel_writes_png_and_meta(tmp_path):
    shot = tmp_path / "panel.png"
    make_shot(str(shot))
    out = tmp_path / "talent_icons"
    entries = crop_talent_icons.crop_panel(
        str(shot), [(10, 10, 20, 20)], ["青阳"], "天策", str(out)
    )
    assert entries[0]["name"] == "青阳"
    png = out / "天策" / "青阳.png"
    assert png.exists()
    assert Image.open(png).getpixel((0, 0))[:3] == (200, 100, 50)
    meta = json.loads((out / "talent_icons.json").read_text(encoding="utf-8"))
    assert meta == [{"id": "天策/青阳", "name": "青阳", "file": "天策/青阳.png"}]


def test_crop_panel_merges_classes_replaces_same_class(tmp_path):
    shot = tmp_path / "panel.png"
    make_shot(str(shot))
    out = tmp_path / "talent_icons"
    crop_talent_icons.crop_panel(str(shot), [(10, 10, 20, 20)], ["青阳"], "天策", str(out))
    crop_talent_icons.crop_panel(str(shot), [(10, 10, 20, 20)], ["乘龙"], "蓬莱", str(out))
    meta = json.loads((out / "talent_icons.json").read_text(encoding="utf-8"))
    assert {m["name"] for m in meta} == {"青阳", "乘龙"}
    # 同心法重裁只替换该心法条目，不追加重复；旧 PNG 残留无害，json 为准。
    crop_talent_icons.crop_panel(str(shot), [(10, 10, 20, 20)], ["破重围"], "天策", str(out))
    meta = json.loads((out / "talent_icons.json").read_text(encoding="utf-8"))
    assert {m["name"] for m in meta} == {"破重围", "乘龙"}
    assert (out / "天策" / "破重围.png").exists()


def test_mismatched_rects_and_names_raise(tmp_path):
    shot = tmp_path / "panel.png"
    make_shot(str(shot))
    with pytest.raises(ValueError):
        crop_talent_icons.crop_panel(
            str(shot), [(10, 10, 20, 20)], ["青阳", "破重围"], "天策", str(tmp_path / "o")
        )
    with pytest.raises(ValueError):
        crop_talent_icons.crop_panel(
            str(shot), [(0, 0, 0, 20)], ["青阳"], "天策", str(tmp_path / "o")
        )


def test_out_of_bounds_and_edge_and_empty_name(tmp_path):
    shot = tmp_path / "panel.png"
    make_shot(str(shot))
    out = tmp_path / "talent_icons"
    # 越界：x+w 超出 100 宽 → ValueError
    with pytest.raises(ValueError):
        crop_talent_icons.crop_panel(str(shot), [(90, 90, 20, 20)], ["青阳"], "天策", str(out))
    # 恰好贴边（80+20 == 100）必须放行——锁住 `>` 而非 `>=` 的边界语义
    entries = crop_talent_icons.crop_panel(str(shot), [(80, 80, 20, 20)], ["贴边"], "天策", str(out))
    assert entries[0]["name"] == "贴边"
    # 空名（strip 后为空）→ ValueError
    with pytest.raises(ValueError, match="奇穴名不能为空"):
        crop_talent_icons.crop_panel(str(shot), [(10, 10, 20, 20)], ["  "], "天策", str(out))
