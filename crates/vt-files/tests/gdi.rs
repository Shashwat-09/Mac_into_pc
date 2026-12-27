//! Alone in its own process, so no other test changes the counts.
use windows::Win32::System::Threading::{GetCurrentProcess, GetGuiResources, GR_GDIOBJECTS, GR_USEROBJECTS};

fn counts() -> (i64, i64) {
    unsafe { (GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS).into(), GetGuiResources(GetCurrentProcess(), GR_USEROBJECTS).into()) }
}

#[test]
fn two_hundred_pictures_leak_nothing() {
    let folder = std::env::temp_dir().join(format!("vt-files-gdi-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let photo = folder.join("photo.png");
    image::RgbaImage::from_pixel(300, 200, image::Rgba([10, 120, 220, 255])).save(&photo).unwrap();
    let photo = photo.to_string_lossy().into_owned();

    let round = |n: usize| {
        for _ in 0..n {
            assert!(vt_files::picture_png("C:\\Windows\\explorer.exe", 64, false).is_some());
            assert!(vt_files::picture_png(&photo, 128, true).is_some());
            assert!(vt_files::picture_png("C:\\no such file.png", 64, false).is_none());
        }
    };
    round(5); // Windows loads and keeps its own things the first time
    let before = counts();
    round(200);
    let after = counts();
    std::fs::remove_dir_all(&folder).unwrap();
    println!("GDI {} -> {}, USER {} -> {}", before.0, after.0, before.1, after.1);
    assert!(before.0 > 0, "the count itself does not work");
    assert!(after.0 - before.0 < 10, "GDI objects {before:?} -> {after:?}");
    assert!(after.1 - before.1 < 10, "USER objects {before:?} -> {after:?}");
}
