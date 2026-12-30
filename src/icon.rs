//! A neutral app icon: green circle with a white speech bubble (no copied logo).

pub fn fallback_icon() -> image::RgbaImage {
    let n = 256u32;
    let c = n as f32 / 2.0;
    image::RgbaImage::from_fn(n, n, |x, y| {
        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
        let d = ((fx - c).powi(2) + (fy - c).powi(2)).sqrt();
        let ring = ((fx - c).powi(2) + (fy - c + 6.0).powi(2)).sqrt();
        let bubble = (ring > 56.0 && ring < 72.0)
            || (fx > 66.0 && fx < 100.0 && fy > 150.0 && fy < 196.0 && (fx - 66.0) > (fy - 150.0) * 0.55);
        if d > 120.0 {
            image::Rgba([0, 0, 0, 0])
        } else if bubble {
            image::Rgba([255, 255, 255, 255])
        } else {
            image::Rgba([37, 211, 102, 255])
        }
    })
}
