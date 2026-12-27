//! The four scenes: their shaders, how large their layers are, and the gradient that stands in where they cannot be drawn.
use image::{Rgb, RgbImage};

/// `scale`: the light is drawn at this part of the full size. `land`: it has a land that is worked out once per size.
pub struct Scene { pub id: &'static str, pub scale: f64, pub land: bool, pub code: &'static str, faces: [Face; 2] }
/// Angle in degrees as in a style sheet, then colours with their places.
struct Face(f64, &'static [(f64, u32)]);

pub static SCENES: [Scene; 4] = [
    Scene {
        id: "dunes", scale: 0.8, land: true, code: include_str!("dunes.hlsl"),
        faces: [Face(180.0, &[(0.0, 0xa9c3dc), (0.40, 0xf3dcc8), (0.62, 0xe2a985), (1.0, 0xc57f63)]), Face(180.0, &[(0.0, 0x0b1230), (0.40, 0x38406f), (0.62, 0x232c56), (1.0, 0x10142e)])],
    },
    Scene {
        id: "bay", scale: 0.75, land: true, code: include_str!("bay.hlsl"),
        faces: [Face(180.0, &[(0.0, 0xa8c4d8), (0.54, 0xf4d3c0), (0.58, 0xb9b7c4), (1.0, 0x7f93a8)]), Face(180.0, &[(0.0, 0x0a1530), (0.54, 0x6b4f77), (0.58, 0x2b2f55), (1.0, 0x0b1226)])],
    },
    Scene {
        id: "silk", scale: 0.5, land: false, code: include_str!("silk.hlsl"),
        faces: [Face(165.0, &[(0.0, 0xe9eef8), (0.35, 0xcfd9f5), (0.65, 0xf3c9cf), (1.0, 0xf7dcb4)]), Face(165.0, &[(0.0, 0x0a0b22), (0.35, 0x2a1f66), (0.65, 0x7a2f74), (1.0, 0xc25b4a)])],
    },
    Scene {
        id: "aurora", scale: 0.5, land: true, code: include_str!("aurora.hlsl"),
        faces: [Face(180.0, &[(0.0, 0x2c5c9f), (0.58, 0xa9cfe2), (0.80, 0xf3d9d6), (1.0, 0xdfe7f2)]), Face(180.0, &[(0.0, 0x050a1e), (0.50, 0x0b3a4a), (0.72, 0x2f8f78), (1.0, 0x0a1428)])],
    },
];

/// A name that nobody knows is the first one, as in the page.
pub fn find(id: &str) -> &'static Scene { SCENES.iter().find(|s| s.id == id).unwrap_or(&SCENES[0]) }

impl Scene {
    pub fn gradient(&self, dark: bool, w: u32, h: u32) -> RgbImage {
        let Face(angle, stops) = &self.faces[dark as usize];
        let (sin, cos) = angle.to_radians().sin_cos();
        let long = (w as f64 * sin).abs() + (h as f64 * cos).abs();
        let part = |c: u32, i: u32| (c >> (16 - 8 * i) & 255) as f64;
        RgbImage::from_fn(w, h, |x, y| {
            let at = ((x as f64 + 0.5 - w as f64 / 2.0) * sin - (y as f64 + 0.5 - h as f64 / 2.0) * cos) / long.max(1.0) + 0.5;
            let i = stops.iter().skip(1).position(|s| at <= s.0).unwrap_or(stops.len() - 2);
            let ((from, a), (to, b)) = (stops[i], stops[i + 1]);
            let k = ((at - from) / (to - from)).clamp(0.0, 1.0);
            Rgb([0, 1, 2].map(|i| (part(a, i) + (part(b, i) - part(a, i)) * k).round() as u8))
        })
    }
}
