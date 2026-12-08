//! Circle packing: siblings placed side by side along a front chain, after
//! Wang et al., "Visualization of large hierarchical data by circle packing"
//! (CHI 2006), the way d3-hierarchy's `packSiblings` reads it.
//!
//! `pack` can stretch the chain into an ellipse, so a wide window fills
//! sideways instead of leaving its sides empty.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Circle {
    pub x: f64,
    pub y: f64,
    pub r: f64,
}

fn place(b: Circle, a: Circle, c: &mut Circle) {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let d2 = dx * dx + dy * dy;
    if d2 > 0.0 {
        let a2 = (a.r + c.r).powi(2);
        let b2 = (b.r + c.r).powi(2);
        if a2 > b2 {
            let x = (d2 + b2 - a2) / (2.0 * d2);
            let y = (b2 / d2 - x * x).max(0.0).sqrt();
            c.x = b.x - x * dx - y * dy;
            c.y = b.y - x * dy + y * dx;
        } else {
            let x = (d2 + a2 - b2) / (2.0 * d2);
            let y = (a2 / d2 - x * x).max(0.0).sqrt();
            c.x = a.x + x * dx - y * dy;
            c.y = a.y + x * dy + y * dx;
        }
    } else {
        c.x = a.x + c.r;
        c.y = a.y;
    }
}

fn intersects(a: Circle, b: Circle) -> bool {
    let dr = a.r + b.r - 1e-6;
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    dr > 0.0 && dr * dr > dx * dx + dy * dy
}

/// Packs `circles` (radii set, positions overwritten) around the origin.
/// `aspect` > 1 grows the pack wider than tall. Order matters: biggest first
/// gives the tightest pack.
pub fn pack(circles: &mut [Circle], aspect: f64) {
    let n = circles.len();
    if n == 0 {
        return;
    }
    let (ax, ay) = if aspect >= 1.0 { (aspect, 1.0) } else { (1.0, 1.0 / aspect) };
    circles[0].x = 0.0;
    circles[0].y = 0.0;
    if n == 1 {
        return;
    }
    circles[0].x = -circles[1].r;
    circles[1].x = circles[0].r;
    circles[1].y = 0.0;
    if n == 2 {
        return;
    }
    let (b0, a0) = (circles[1], circles[0]);
    place(b0, a0, &mut circles[2]);

    // The front chain: a ring of indices into `circles`.
    let mut next = vec![0usize; n];
    let mut prev = vec![0usize; n];
    let (mut a, mut b) = (0usize, 1usize);
    next[0] = 1;
    prev[1] = 0;
    next[1] = 2;
    prev[2] = 1;
    next[2] = 0;
    prev[0] = 2;

    let score = |cs: &[Circle], i: usize, j: usize| {
        let (p, q) = (cs[i], cs[j]);
        let ab = p.r + q.r;
        let dx = (p.x * q.r + q.x * p.r) / ab;
        let dy = (p.y * q.r + q.y * p.r) / ab;
        (dx / ax).powi(2) + (dy / ay).powi(2)
    };

    let mut i = 3;
    'pack: while i < n {
        let (ca, cb) = (circles[a], circles[b]);
        place(ca, cb, &mut circles[i]);
        let c = circles[i];
        // The closest circle on the chain that the new one overlaps, if any,
        // searching both ways at once by length along the chain.
        let (mut j, mut k) = (next[b], prev[a]);
        let (mut sj, mut sk) = (circles[b].r, circles[a].r);
        loop {
            if sj <= sk {
                if intersects(circles[j], c) {
                    b = j;
                    next[a] = b;
                    prev[b] = a;
                    continue 'pack;
                }
                sj += circles[j].r;
                j = next[j];
            } else {
                if intersects(circles[k], c) {
                    a = k;
                    next[a] = b;
                    prev[b] = a;
                    continue 'pack;
                }
                sk += circles[k].r;
                k = prev[k];
            }
            if j == next[k] {
                break;
            }
        }
        // No overlap: insert c between a and b.
        prev[i] = a;
        next[i] = b;
        next[a] = i;
        prev[b] = i;
        b = i;
        // The new pair closest to the centre.
        let mut best = score(circles, a, next[a]);
        let mut at = next[b];
        while at != b {
            let s = score(circles, at, next[at]);
            if s < best {
                a = at;
                best = s;
            }
            at = next[at];
        }
        b = next[a];
        i += 1;
    }
}

/// A circle around all `circles`: Badoiu and Clarkson's iteration from the
/// centroid, then the exact radius around the centre it found.
pub fn enclose(circles: &[Circle]) -> Circle {
    if circles.is_empty() {
        return Circle { x: 0.0, y: 0.0, r: 0.0 };
    }
    let w: f64 = circles.iter().map(|c| c.r * c.r).sum::<f64>().max(1e-12);
    let mut x = circles.iter().map(|c| c.x * c.r * c.r).sum::<f64>() / w;
    let mut y = circles.iter().map(|c| c.y * c.r * c.r).sum::<f64>() / w;
    let far = |x: f64, y: f64| {
        circles
            .iter()
            .map(|c| {
                let (dx, dy) = (c.x - x, c.y - y);
                let d = (dx * dx + dy * dy).sqrt();
                (d + c.r, c, d)
            })
            .max_by(|p, q| p.0.total_cmp(&q.0))
            .expect("not empty")
    };
    for step in 1..=64 {
        let (_, c, d) = far(x, y);
        // The point of `c` farthest from the centre.
        let (px, py) = if d > 1e-12 { (c.x + (c.x - x) / d * c.r, c.y + (c.y - y) / d * c.r) } else { (c.x + c.r, c.y) };
        let k = 1.0 / (step as f64 + 1.0);
        x += (px - x) * k;
        y += (py - y) * k;
    }
    let (r, _, _) = far(x, y);
    Circle { x, y, r }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn circles(radii: &[f64]) -> Vec<Circle> {
        radii.iter().map(|&r| Circle { x: 0.0, y: 0.0, r }).collect()
    }

    fn assert_apart(cs: &[Circle]) {
        for (i, a) in cs.iter().enumerate() {
            for b in &cs[i + 1..] {
                let d = ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt();
                assert!(d + 1e-6 >= a.r + b.r, "{a:?} overlaps {b:?}");
            }
        }
    }

    #[test]
    fn packed_circles_never_overlap() {
        let mut rng = 0x2545_f491_4f6c_dd1du64;
        let mut radii: Vec<f64> = (0..300)
            .map(|_| {
                rng ^= rng << 13;
                rng ^= rng >> 7;
                rng ^= rng << 17;
                1.0 + (rng % 1000) as f64 / 10.0
            })
            .collect();
        radii.sort_by(|a, b| b.total_cmp(a));
        for aspect in [1.0, 1.8, 0.6] {
            let mut cs = circles(&radii);
            pack(&mut cs, aspect);
            assert_apart(&cs);
        }
    }

    #[test]
    fn the_pack_is_tight() {
        let radii: Vec<f64> = (1..=60).rev().map(|r| r as f64).collect();
        let mut cs = circles(&radii);
        pack(&mut cs, 1.0);
        let e = enclose(&cs);
        let area: f64 = radii.iter().map(|r| r * r).sum();
        // Circles of mixed sizes fill well over half of their enclosing circle.
        assert!(area / (e.r * e.r) > 0.55, "density {}", area / (e.r * e.r));
    }

    #[test]
    fn a_stretched_pack_grows_sideways() {
        let radii = vec![10.0; 80];
        let mut cs = circles(&radii);
        pack(&mut cs, 2.0);
        let w = cs.iter().map(|c| c.x + c.r).fold(f64::MIN, f64::max) - cs.iter().map(|c| c.x - c.r).fold(f64::MAX, f64::min);
        let h = cs.iter().map(|c| c.y + c.r).fold(f64::MIN, f64::max) - cs.iter().map(|c| c.y - c.r).fold(f64::MAX, f64::min);
        assert!(w > h * 1.4, "{w} x {h}");
    }

    #[test]
    fn the_enclosing_circle_holds_every_circle() {
        let mut cs = circles(&[30.0, 20.0, 20.0, 9.0, 5.0, 5.0, 2.0]);
        pack(&mut cs, 1.0);
        let e = enclose(&cs);
        for c in &cs {
            let d = ((c.x - e.x).powi(2) + (c.y - e.y).powi(2)).sqrt();
            assert!(d + c.r <= e.r + 1e-9);
        }
        // Not much bigger than needed: two 30 and 20 side by side need 50.
        assert!(e.r < 62.0, "{}", e.r);
    }
}
