//! Pointer mapping and transitions in physical pixels, independent of global input state.
use fluo_upscale::Rect;
use windows::Win32::Foundation::RECT;
type Point = [i32; 2];
mod native;
pub use native::{Pointer, Snapshot, motion};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    pub source: RECT,
    pub dest: RECT,
    pub visible: RECT,
    pub screen: RECT,
}
fn contains(r: RECT, [x, y]: Point) -> bool {
    (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y)
}
fn clamp(r: RECT, p: Point) -> Point {
    [
        p[0].clamp(r.left, r.right - 1),
        p[1].clamp(r.top, r.bottom - 1),
    ]
}

impl Geometry {
    fn ratios(self) -> [f64; 2] {
        let d = self.dest;
        let s = self.source;
        [
            (d.right - d.left) as f64 / (s.right - s.left) as f64,
            (d.bottom - d.top) as f64 / (s.bottom - s.top) as f64,
        ]
    }
    fn map(self, p: Point) -> Point {
        let [sx, sy] = self.ratios();
        let f = |v: i32, from: i32, to: i32, s: f64| {
            (to as f64 + (f64::from(v) - f64::from(from) + 0.5) * s - 0.5).round_ties_even() as i32
        };
        [
            f(p[0], self.source.left, self.dest.left, sx),
            f(p[1], self.source.top, self.dest.top, sy),
        ]
    }
    fn unmap(self, p: Point) -> Point {
        let [sx, sy] = self.ratios();
        let f = |v: i32, from: i32, to: i32, s: f64| {
            (to as f64 + (f64::from(v) - f64::from(from) + 0.5) / s).floor() as i32
        };
        clamp(
            self.source,
            [
                f(p[0], self.dest.left, self.source.left, sx),
                f(p[1], self.dest.top, self.source.top, sy),
            ],
        )
    }
    fn clip(self) -> RECT {
        let v = self.visible;
        let [left, top] = self.unmap([v.left, v.top]);
        let [right, bottom] = self.unmap([v.right - 1, v.bottom - 1]);
        RECT {
            left,
            top,
            right: right + 1,
            bottom: bottom + 1,
        }
    }
}

#[derive(Default)]
struct Edge(Point);
impl Edge {
    fn push(&mut self, g: Geometry, p: Point, delta: Point, drag: bool) -> Option<Point> {
        let clip = g.clip();
        let margin = g.screen;
        for i in 0..2 {
            let d = delta[i];
            let outward = (p[i] <= [clip.left, clip.top][i] && d < 0)
                || (p[i] >= [clip.right, clip.bottom][i] - 1 && d > 0);
            self.0[i] = if !drag && outward {
                self.0[i].saturating_add(d)
            } else {
                0
            };
            if self.0[i].unsigned_abs() >= 2 {
                let mut target = clamp(margin, g.map(p));
                target[i] = if d < 0 {
                    [margin.left, margin.top][i] - 4
                } else {
                    [margin.right, margin.bottom][i] + 4
                };
                self.0 = [0, 0];
                return Some(target);
            }
        }
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    Take(Point),
    Keep(Point),
    Give(Point),
    Free,
}

#[derive(Default)]
struct Policy {
    last: Option<Point>,
    reenter: bool,
    fraction: [f64; 2],
}
impl Policy {
    fn step(&mut self, g: Geometry, p: Point, drag: bool, rects: &[Rect], adjust: bool) -> Action {
        let excluded = |[x, y]: Point| {
            rects
                .iter()
                .any(|r| x >= r.x && y >= r.y && x.abs_diff(r.x) < r.w && y.abs_diff(r.y) < r.h)
        };
        let clip = g.clip();
        let Some(old) = self.last else {
            if excluded(p)
                || !contains(g.screen, p)
                || drag
                || (self.reenter && !contains(g.visible, p))
            {
                self.reenter = true;
                return Action::Free;
            }
            let point = if self.reenter {
                g.unmap(p)
            } else {
                clamp(clip, p)
            };
            let point = clamp(clip, point);
            if excluded(g.map(point)) {
                self.reenter = true;
                return Action::Free;
            }
            self.last = Some(point);
            return Action::Take(point);
        };
        let mut next = p;
        if adjust {
            // Compensate only while captured. Preserve fractional motion and leave the
            // user's Windows-wide speed and acceleration settings untouched.
            for (axis, ratio) in g.ratios().into_iter().enumerate() {
                let delta = (f64::from(p[axis]) - f64::from(old[axis])) / ratio.max(1.)
                    + self.fraction[axis];
                let applied = delta.round_ties_even();
                self.fraction[axis] = delta - applied;
                next[axis] = old[axis].saturating_add(applied as i32);
            }
        }
        next = clamp(clip, next);
        let mapped = g.map(next);
        if excluded(mapped) {
            *self = Self {
                reenter: true,
                ..Default::default()
            };
            return Action::Give(mapped);
        }
        self.last = Some(next);
        Action::Keep(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rect(l: i32, t: i32, w: i32, h: i32) -> RECT {
        RECT {
            left: l,
            top: t,
            right: l + w,
            bottom: t + h,
        }
    }
    fn scene() -> Geometry {
        Geometry {
            source: rect(-1200, 100, 800, 400),
            dest: rect(-1800, 40, 1600, 800),
            visible: rect(-1800, 40, 1600, 800),
            screen: rect(-1920, 0, 1920, 1080),
        }
    }
    #[test]
    fn pixel_centers_round_trip_on_a_negative_origin_screen() {
        let g = scene();
        for p in [[-1200, 100], [-401, 499], [-761, 219]] {
            assert_eq!(g.unmap(g.map(p)), p);
        }
        assert_eq!(g.unmap([-9999, 9999]), [-1200, 499]);
    }
    #[test]
    fn exclusion_release_and_recapture_respect_buttons_and_half_open_edges() {
        let g = scene();
        let mut policy = Policy::default();
        let e = [Rect {
            x: -1810,
            y: 0,
            w: 240,
            h: 98,
        }];
        assert_eq!(
            policy.step(g, [-790, 360], false, &e, false),
            Action::Take([-790, 360])
        );
        assert_eq!(
            policy.step(g, [-1200, 100], false, &e, false),
            Action::Give(g.map([-1200, 100]))
        );
        assert_eq!(policy.step(g, [-1571, 50], false, &e, false), Action::Free);
        assert_eq!(policy.step(g, [-1570, 50], true, &e, false), Action::Free);
        assert_eq!(
            policy.step(g, [-1570, 50], false, &e, false),
            Action::Take(g.unmap([-1570, 50]))
        );
    }
    #[test]
    fn fractional_motion_scales_only_in_game_and_preserves_subpixel_remainder() {
        let g = scene();
        let mut policy = Policy::default();
        let mut p = [-900, 200];
        policy.step(g, p, false, &[], true);
        for _ in 0..10 {
            let Action::Keep(next) = policy.step(g, [p[0] + 1, p[1]], false, &[], true) else {
                panic!("unexpected release")
            };
            p = next;
        }
        assert_eq!(p, [-895, 200]);
        assert_eq!(
            policy.step(g, [-890, 200], false, &[], false),
            Action::Keep([-890, 200])
        );
    }
    #[test]
    fn fill_crops_and_black_bars_do_not_trap_the_mouse() {
        let mut g = scene();
        g.visible = rect(-1500, 100, 1000, 600);
        let mut policy = Policy::default();
        assert_eq!(policy.step(g, [40, 200], false, &[], false), Action::Free);
        assert_eq!(
            policy.step(g, [-1650, 200], false, &[], false),
            Action::Free
        );
        assert_eq!(
            policy.step(g, [-800, 400], false, &[], false),
            Action::Take(g.unmap([-800, 400]))
        );
        assert_eq!(g.clip(), rect(-1050, 130, 500, 300));
    }
    #[test]
    fn escape_requires_edge_pressure_and_never_activates_during_drag() {
        let g = scene();
        let p = [-401, 350];
        let mut edges = Edge::default();
        assert_eq!(edges.push(g, p, [3, 0], true), None);
        assert_eq!(edges.push(g, p, [1, 0], false), None);
        assert_eq!(edges.push(g, p, [1, 0], false), Some([4, g.map(p)[1]]));
        assert_eq!(edges.push(g, [-720, 300], [22, 0], false), None);
    }
}
