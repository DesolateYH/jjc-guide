use image::RgbaImage;

#[cfg(target_os = "windows")]
pub fn capture_screen() -> Result<RgbaImage, String> {
    use windows::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
        GetDIBits, ReleaseDC, SelectObject, BI_RGB, DIB_RGB_COLORS, SRCCOPY, BITMAPINFO,
        BITMAPINFOHEADER,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
    unsafe {
        let w = GetSystemMetrics(SM_CXSCREEN);
        let h = GetSystemMetrics(SM_CYSCREEN);
        let hdc = GetDC(None);
        let mdc = CreateCompatibleDC(Some(hdc));
        let bmp = CreateCompatibleBitmap(hdc, w, h);
        let old = SelectObject(mdc, bmp.into());
        let _ = BitBlt(mdc, 0, 0, w, h, Some(hdc), 0, 0, SRCCOPY);
        let mut bi = BITMAPINFO::default();
        bi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let mut buf = vec![0u8; (w * h * 4) as usize];
        GetDIBits(
            mdc,
            bmp,
            0,
            h as u32,
            Some(buf.as_mut_ptr() as *mut std::ffi::c_void),
            &mut bi,
            DIB_RGB_COLORS,
        );
        SelectObject(mdc, old);
        DeleteObject(bmp.into());
        DeleteDC(mdc);
        ReleaseDC(None, hdc);
        // GDI 返回 BGRA，调换 R/B 通道得到 RGBA。
        for px in buf.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        RgbaImage::from_raw(w as u32, h as u32, buf).ok_or("image from raw failed".into())
    }
}

#[cfg(not(target_os = "windows"))]
pub fn capture_screen() -> Result<RgbaImage, String> {
    // 开发期在 macOS 用桌面截图命令取图，仅用于联调；正式目标为 Windows。
    let out = std::env::temp_dir().join("jjc-guide-shot.png");
    let status = std::process::Command::new("screencapture")
        .arg("-x")
        .arg(&out)
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err("screencapture failed".into());
    }
    image::open(out)
        .map(|i| i.to_rgba8())
        .map_err(|e| e.to_string())
}
