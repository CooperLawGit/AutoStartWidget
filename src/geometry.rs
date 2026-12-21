#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Area(pub i32, pub i32, pub i32, pub i32);
pub type Point = (i32, i32);
impl Area {
    pub fn contains(self, (x, y): Point) -> bool {
        x >= self.0 && y >= self.1 && x < self.0 + self.2 && y < self.1 + self.3
    }
    pub fn clip(self, b: Self) -> Option<Self> {
        let x = self.0.max(b.0);
        let y = self.1.max(b.1);
        let w = (self.0 + self.2).min(b.0 + b.2) - x;
        let h = (self.1 + self.3).min(b.1 + b.3) - y;
        (w > 0 && h > 0).then_some(Self(x, y, w, h))
    }
    pub fn scaled(self, z: i32) -> Point {
        ((self.2 * z / 100).max(1), (self.3 * z / 100).max(1))
    }
}
pub fn select(start: Point, end: Point, windows: &[Area]) -> Option<Area> {
    if start == end {
        return windows.iter().copied().find(|a| a.contains(start));
    }
    let (x, y) = start;
    let (u, v) = end;
    let raw = Area(
        x.min(u),
        y.min(v),
        (x - u).abs().max(1),
        (y - v).abs().max(1),
    );
    const SNAP: i32 = 12;
    if raw.2.min(raw.3) <= 2 * SNAP {
        return Some(raw);
    }
    let mut best = raw;
    let mut score = (0, 0);
    for &Area(l, t, w, h) in windows {
        if raw.clip(Area(l, t, w, h)).is_none() {
            continue;
        }
        let mut rank = (0, 0);
        let mut snap = |a: i32, b: i32| {
            let d = (a - b).abs();
            if d > 0 && d <= SNAP {
                rank.0 += 1;
                rank.1 -= d;
                b
            } else {
                a
            }
        };
        let left = snap(raw.0, l);
        let top = snap(raw.1, t);
        let right = snap(raw.0 + raw.2, l + w);
        let bottom = snap(raw.1 + raw.3, t + h);
        if rank > score {
            score = rank;
            best = Area(left, top, right - left, bottom - top)
        }
    }
    Some(best)
}
