use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

/// Create a crisp 18x18 monochrome template icon (upload arrow over a tray bar)
/// for the macOS menu bar.
fn make_upload_icon() -> Icon {
    let size = 18usize;
    let mut rgba = vec![0u8; size * size * 4];

    let mut set_px = |x: usize, y: usize| {
        if x < size && y < size {
            let idx = (y * size + x) * 4;
            rgba[idx] = 0;
            rgba[idx + 1] = 0;
            rgba[idx + 2] = 0;
            rgba[idx + 3] = 255;
        }
    };

    // Arrowhead pointing up (rows 2..=6)
    for dy in 0..=4 {
        let y = 2 + dy;
        let left = 9 - dy;
        let right = 9 + dy;
        for x in left..=right {
            set_px(x, y);
        }
    }

    // Arrow shaft (rows 6..=11, x = 8..=10)
    for y in 6..=11 {
        for x in 8..=10 {
            set_px(x, y);
        }
    }

    // Tray base (rows 13..=15, x = 3..=15)
    for x in 3..=15 {
        set_px(x, 14);
        set_px(x, 15);
    }
    for y in 11..=15 {
        set_px(3, y);
        set_px(4, y);
        set_px(14, y);
        set_px(15, y);
    }

    Icon::from_rgba(rgba, size as u32, size as u32).expect("valid 18x18 RGBA icon")
}

pub fn create_tray_icon() -> Result<TrayIcon, tray_icon::Error> {
    let builder = TrayIconBuilder::new().with_tooltip("Image Bucket Uploader");
    #[cfg(target_os = "macos")]
    let builder = builder.with_icon_templated(make_upload_icon());
    #[cfg(not(target_os = "macos"))]
    let builder = builder.with_icon(make_upload_icon());
    builder.build()
}
