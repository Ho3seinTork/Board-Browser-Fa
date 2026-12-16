//! Rectangles: which part of a card's native web view may be shown.
//!
//! The board UI (toolbar, card headers, minimap, menus) lives in one web view
//! at the bottom. Each card's page is a native child window on top of it, and
//! a native window always covers what is under it. So each card window gets a
//! clip region: its own body, minus every card above it, minus the floating
//! UI, minus the resize grip.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RectF {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl RectF {
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> f64 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }
    pub fn is_empty(&self) -> bool {
        !(self.w > 0.0 && self.h > 0.0) || !self.x.is_finite() || !self.y.is_finite()
    }
    pub fn intersect(&self, o: &RectF) -> Option<RectF> {
        let x = self.x.max(o.x);
        let y = self.y.max(o.y);
        let r = self.right().min(o.right());
        let b = self.bottom().min(o.bottom());
        let out = RectF::new(x, y, r - x, b - y);
        if out.is_empty() {
            None
        } else {
            Some(out)
        }
    }
    pub fn area(&self) -> f64 {
        if self.is_empty() {
            0.0
        } else {
            self.w * self.h
        }
    }
    /// `self` minus `o`: up to four rectangles (top band, bottom band,
    /// left and right pieces of the middle band).
    pub fn subtract(&self, o: &RectF) -> Vec<RectF> {
        let Some(i) = self.intersect(o) else {
            return vec![*self];
        };
        let mut out = Vec::with_capacity(4);
        let push = |v: &mut Vec<RectF>, r: RectF| {
            if !r.is_empty() {
                v.push(r)
            }
        };
        push(&mut out, RectF::new(self.x, self.y, self.w, i.y - self.y));
        push(
            &mut out,
            RectF::new(self.x, i.bottom(), self.w, self.bottom() - i.bottom()),
        );
        push(&mut out, RectF::new(self.x, i.y, i.x - self.x, i.h));
        push(
            &mut out,
            RectF::new(i.right(), i.y, self.right() - i.right(), i.h),
        );
        out
    }
}

/// The visible pieces of `body`: inside `clip`, outside all `occluders`.
/// The result does not overlap itself.
pub fn visible_rects(body: RectF, clip: RectF, occluders: &[RectF]) -> Vec<RectF> {
    let Some(start) = body.intersect(&clip) else {
        return Vec::new();
    };
    let mut pieces = vec![start];
    for o in occluders {
        if o.is_empty() {
            continue;
        }
        let mut next = Vec::with_capacity(pieces.len() + 3);
        for p in &pieces {
            next.extend(p.subtract(o));
        }
        pieces = next;
        if pieces.is_empty() {
            break;
        }
    }
    pieces
}

/// A rectangle in device pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RectI {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Logical (CSS) pixels to device pixels. Edges are rounded, not the size,
/// so neighbouring rectangles still meet exactly.
pub fn to_physical(r: RectF, scale: f64) -> RectI {
    let l = (r.x * scale).round();
    let t = (r.y * scale).round();
    let rr = (r.right() * scale).round();
    let b = (r.bottom() * scale).round();
    RectI {
        x: l as i32,
        y: t as i32,
        w: (rr - l).max(0.0) as i32,
        h: (b - t).max(0.0) as i32,
    }
}

/// One card as the board reports it, in window client coordinates (CSS px).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CardLayout {
    pub id: String,
    /// The whole card on screen: header, border and body.
    pub frame: RectF,
    /// Where the page goes.
    pub body: RectF,
    /// Parts of the body that must stay board UI (the resize grip).
    #[serde(default)]
    pub holes: Vec<RectF>,
    /// Stacking order; higher is on top.
    pub z: i64,
}

/// For every card, the visible pieces of its body (in the same coordinates).
/// `overlays` are floating board UI that is above every card.
pub fn clip_all(
    cards: &[CardLayout],
    viewport: RectF,
    overlays: &[RectF],
) -> Vec<(String, Vec<RectF>)> {
    let mut order: Vec<&CardLayout> = cards.iter().collect();
    order.sort_by_key(|c| c.z);
    let mut out = Vec::with_capacity(cards.len());
    for (i, c) in order.iter().enumerate() {
        let mut occ: Vec<RectF> = overlays.to_vec();
        occ.extend(c.holes.iter().copied());
        occ.extend(order[i + 1..].iter().map(|above| above.frame));
        out.push((c.id.clone(), visible_rects(c.body, viewport, &occ)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn total(v: &[RectF]) -> f64 {
        v.iter().map(|r| r.area()).sum()
    }

    fn no_overlap(v: &[RectF]) -> bool {
        for i in 0..v.len() {
            for j in i + 1..v.len() {
                if v[i].intersect(&v[j]).is_some() {
                    return false;
                }
            }
        }
        true
    }

    #[test]
    fn subtract_center_hole() {
        let a = RectF::new(0.0, 0.0, 100.0, 100.0);
        let hole = RectF::new(25.0, 25.0, 50.0, 50.0);
        let parts = a.subtract(&hole);
        assert_eq!(parts.len(), 4);
        assert_eq!(total(&parts), 10000.0 - 2500.0);
        assert!(no_overlap(&parts));
        for p in &parts {
            assert!(p.intersect(&hole).is_none());
        }
    }

    #[test]
    fn subtract_disjoint_and_cover() {
        let a = RectF::new(0.0, 0.0, 10.0, 10.0);
        assert_eq!(a.subtract(&RectF::new(20.0, 20.0, 5.0, 5.0)), vec![a]);
        assert!(a.subtract(&RectF::new(-1.0, -1.0, 12.0, 12.0)).is_empty());
        // Touching edges do not intersect.
        assert_eq!(a.subtract(&RectF::new(10.0, 0.0, 5.0, 10.0)), vec![a]);
    }

    #[test]
    fn visible_with_many_occluders() {
        let body = RectF::new(0.0, 0.0, 200.0, 100.0);
        let clip = RectF::new(0.0, 0.0, 150.0, 1000.0);
        let occ = [
            RectF::new(10.0, 10.0, 20.0, 20.0),
            RectF::new(20.0, 20.0, 20.0, 20.0),
            RectF::new(140.0, 90.0, 100.0, 100.0),
        ];
        let v = visible_rects(body, clip, &occ);
        assert!(no_overlap(&v));
        // 150*100 visible after clip, minus union of the occluders inside it.
        let union = 400.0 + 400.0 - 100.0 + 10.0 * 10.0;
        assert!((total(&v) - (15000.0 - union)).abs() < 1e-9);
    }

    #[test]
    fn offscreen_is_empty() {
        let body = RectF::new(-500.0, 0.0, 100.0, 100.0);
        let clip = RectF::new(0.0, 0.0, 800.0, 600.0);
        assert!(visible_rects(body, clip, &[]).is_empty());
    }

    #[test]
    fn physical_rounding_keeps_edges_shared() {
        let a = RectF::new(0.0, 0.0, 10.3, 10.0);
        let b = RectF::new(10.3, 0.0, 10.3, 10.0);
        let pa = to_physical(a, 1.25);
        let pb = to_physical(b, 1.25);
        assert_eq!(pa.x + pa.w, pb.x);
    }

    #[test]
    fn top_card_hides_card_below() {
        let viewport = RectF::new(0.0, 0.0, 1000.0, 800.0);
        let below = CardLayout {
            id: "a".into(),
            frame: RectF::new(0.0, 0.0, 400.0, 340.0),
            body: RectF::new(1.0, 40.0, 398.0, 299.0),
            holes: vec![RectF::new(383.0, 323.0, 16.0, 16.0)],
            z: 1,
        };
        let above = CardLayout {
            id: "b".into(),
            frame: RectF::new(200.0, 100.0, 400.0, 340.0),
            body: RectF::new(201.0, 140.0, 398.0, 299.0),
            holes: vec![],
            z: 2,
        };
        let toolbar = RectF::new(300.0, 0.0, 400.0, 60.0);
        let res = clip_all(&[above.clone(), below.clone()], viewport, &[toolbar]);
        let a = &res.iter().find(|(id, _)| id == "a").unwrap().1;
        let b = &res.iter().find(|(id, _)| id == "b").unwrap().1;
        for r in a {
            assert!(r.intersect(&above.frame).is_none());
            assert!(r.intersect(&below.holes[0]).is_none());
        }
        assert!(total(b) > 0.0);
        for r in b {
            assert!(r.intersect(&toolbar).is_none());
        }
        assert!((total(b) - above.body.area()).abs() < 1e-9);
    }
}
