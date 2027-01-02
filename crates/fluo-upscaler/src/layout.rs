use crate::Result;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub w: u32,
    pub h: u32,
}
impl Size {
    pub fn new(w: u32, h: u32) -> Result<Self> {
        if w == 0 || h == 0 || w > 16384 || h > 16384 {
            return Err(format!("Invalid D3D11 texture size {w}x{h}").into());
        }
        Ok(Self { w, h })
    }
    pub fn pair(self) -> [u32; 2] {
        [self.w, self.h]
    }
    pub fn pixels(self) -> usize {
        self.w as usize * self.h as usize
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Destination {
    pub x: i32,
    pub y: i32,
    pub size: Size,
}

/// Compute in monitor-local pixels. Fill may intentionally extend outside the target.
pub fn layout(src: Size, canvas: Size, target: [u32; 2], mode: &str) -> Result<Destination> {
    let clamp = |requested: u32, max: u32| {
        if requested == 0 {
            max
        } else {
            requested.min(max)
        }
    };
    let w = clamp(target[0], canvas.w);
    let h = clamp(target[1], canvas.h);
    let x = w as f64 / src.w as f64;
    let y = h as f64 / src.h as f64;
    let integer = (w / src.w).min(h / src.h);
    let size = match mode.to_ascii_lowercase().as_str() {
        "stretch" => Size::new(w, h)?,
        "integer" if integer > 0 => Size::new(src.w * integer, src.h * integer)?,
        mode => {
            let factor = if mode == "fill" { x.max(y) } else { x.min(y) };
            let snap = |v: u32, limit: u32| {
                let scaled = ((v as f64 * factor).round_ties_even() as u32).max(1);
                if scaled.abs_diff(limit) <= 1 {
                    limit
                } else {
                    scaled
                }
            };
            Size::new(snap(src.w, w), snap(src.h, h))?
        }
    };
    let center =
        |outer: u32, b: u32, inner: u32| ((outer - b) / 2) as i32 + (b as i32 - inner as i32) / 2;
    Ok(Destination {
        x: center(canvas.w, w, size.w),
        y: center(canvas.h, h, size.h),
        size,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fits_crops_and_centers_on_odd_sized_canvases() {
        let src = Size::new(4, 3).unwrap();
        let canvas = Size::new(11, 7).unwrap();
        let fit = layout(src, canvas, [0, 0], "fit").unwrap();
        assert_eq!((fit.x, fit.y, fit.size.pair()), (1, 0, [9, 7]));
        let fill = layout(src, canvas, [0, 0], "fill").unwrap();
        assert_eq!((fill.x, fill.y, fill.size.pair()), (0, 0, [11, 7]));
        let crop = layout(Size::new(18, 9).unwrap(), canvas, [0, 0], "fill").unwrap();
        assert_eq!((crop.x, crop.y, crop.size.pair()), (-1, 0, [14, 7]));
    }
    #[test]
    fn target_is_centered_before_scaling_and_integer_can_downsample() {
        let src = Size::new(320, 180).unwrap();
        let canvas = Size::new(1920, 1080).unwrap();
        let dst = layout(src, canvas, [1000, 800], "INTEGER").unwrap();
        assert_eq!((dst.x, dst.y, dst.size.pair()), (480, 270, [960, 540]));
        let small = layout(src, canvas, [160, 0], "integer").unwrap();
        assert_eq!((small.x, small.y, small.size.pair()), (880, 495, [160, 90]));
        let stretch = layout(src, canvas, [1921, 301], "stretch").unwrap();
        assert_eq!(
            (stretch.x, stretch.y, stretch.size.pair()),
            (0, 389, [1920, 301])
        );
    }
    #[test]
    fn rejects_empty_or_unrepresentable_textures() {
        assert!(Size::new(0, 5).is_err());
        assert!(Size::new(16385, 1).is_err());
        assert!(
            layout(
                Size::new(12000, 1).unwrap(),
                Size::new(200, 100).unwrap(),
                [0, 0],
                "fill"
            )
            .is_err()
        );
    }
}
