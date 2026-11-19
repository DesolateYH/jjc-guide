//! Recognition regression (integration) tests.
//!
//! NOTE: Rust cannot be compiled in this dev environment (arm64 host /
//! x86_64 rustc, no rustup / full Xcode), so these tests are written by
//! inspection against the crate's public API:
//!   `jjc_guide_lib::icons::IconLibrary` and
//!   `jjc_guide_lib::recognizer::match_slot`.
//! They are meant to be executed with:
//!   `cd src-tauri && cargo test --test recognition`
//! on the Windows target machine (or any host with a working Rust toolchain).
//!
//! This is the synthetic subset of Task 8: real 3v3 screenshots + labels.json
//! regression is deferred (see `tests/fixtures/README.md`) because no real
//! game screenshots are available here.

use std::path::PathBuf;

use image::{GrayImage, Luma};
use jjc_guide_lib::icons::IconLibrary;
use jjc_guide_lib::recognizer::match_slot;

/// Resolve `data/icons` relative to the crate dir so the test is CWD-independent.
fn load_library() -> IconLibrary {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../data/icons");
    IconLibrary::load(root.to_str().expect("non-UTF8 path"))
}

/// True if the image has at least two distinct gray values.
/// NCC is undefined for constant templates (den_t == 0), so skip those.
fn has_variance(img: &GrayImage) -> bool {
    let (w, h) = (img.width(), img.height());
    let mut min = 255u8;
    let mut max = 0u8;
    for y in 0..h {
        for x in 0..w {
            let v = img.get_pixel(x, y).0[0];
            if v < min {
                min = v;
            }
            if v > max {
                max = v;
            }
        }
    }
    min != max
}

/// Construct a synthetic "slot" by pasting a real library template into a
/// larger blank (black) canvas at a known offset, then assert match_slot
/// finds that exact template with a high NCC score.
#[test]
fn recognizes_template_pasted_into_larger_slot() {
    let lib = load_library();
    assert!(
        !lib.templates.is_empty(),
        "data/icons 应至少包含一个占位模板"
    );

    // 选一个有方差的占位模板（NCC 要求模板方差 > 0）。
    let (meta, tpl) = lib
        .templates
        .iter()
        .find(|(_, img)| has_variance(img))
        .expect("至少需要一个有方差的占位模板");
    let expected_name = meta.name.clone();

    // 把模板原样贴到更大黑色画布的已知偏移处，构造合成 slot。
    let (tw, th) = (tpl.width(), tpl.height());
    let (pad_x, pad_y) = (7u32, 5u32);
    let mut slot = GrayImage::new(tw + 2 * pad_x, th + 2 * pad_y);
    for y in 0..th {
        for x in 0..tw {
            let v = tpl.get_pixel(x, y).0[0];
            slot.put_pixel(x + pad_x, y + pad_y, Luma([v]));
        }
    }

    let (_, got_name, score) = match_slot(&slot, &lib).expect("应匹配到模板");
    assert_eq!(got_name, expected_name, "识别出的心法名应与模板一致");
    assert!(score > 0.9, "NCC 分数应 > 0.9，实际 {}", score);
}

/// 空模板库必须返回 None，不能 panic。
#[test]
fn empty_library_returns_none() {
    let lib = IconLibrary {
        templates: vec![],
        by_id: Default::default(),
    };
    let slot = GrayImage::new(16, 16);
    assert!(match_slot(&slot, &lib).is_none());
}
