use iced::widget::canvas::Path;
use iced::{Point, Rectangle, Size, border};
use std::f32::consts::TAU;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeShape {
    Hexagon,
    DoubleRing,
    Diamond,
    Triangle,
    Pentagon,
    RoundedSquare,
    Circle,
}

impl NodeShape {
    pub fn from_kind_label(kind: &str) -> Self {
        match kind {
            "ComputeInstance" => Self::Hexagon,
            "WireGuardPeer" => Self::DoubleRing,
            "VpcNetwork" | "Ipv6Subnet" | "StaticIpv6Address" => Self::Diamond,
            "FirewallRule" => Self::Triangle,
            "ServiceAccount" => Self::Pentagon,
            "PersistentDisk" | "DriveBucketFolder" => Self::RoundedSquare,
            _ => Self::Circle,
        }
    }
}

pub fn regular_polygon(center: Point, radius: f32, sides: usize, rotation_rad: f32) -> Path {
    Path::new(|b| {
        for i in 0..sides {
            let angle = rotation_rad + (i as f32 / sides as f32) * TAU;
            let pt = Point::new(
                center.x + radius * angle.cos(),
                center.y + radius * angle.sin(),
            );
            if i == 0 {
                b.move_to(pt);
            } else {
                b.line_to(pt);
            }
        }
        b.close();
    })
}

pub fn shape_path(shape: NodeShape, center: Point, radius: f32) -> Path {
    match shape {
        NodeShape::Hexagon => regular_polygon(center, radius, 6, -TAU / 12.0),
        NodeShape::Diamond => regular_polygon(center, radius * 1.05, 4, -TAU / 4.0),
        NodeShape::Triangle => regular_polygon(center, radius * 1.1, 3, -TAU / 4.0),
        NodeShape::Pentagon => regular_polygon(center, radius * 1.02, 5, -TAU / 4.0),
        NodeShape::RoundedSquare => Path::rounded_rectangle(
            Point::new(center.x - radius * 0.88, center.y - radius * 0.88),
            Size::new(radius * 1.76, radius * 1.76),
            border::radius(3.0),
        ),
        NodeShape::Circle | NodeShape::DoubleRing => Path::circle(center, radius),
    }
}

pub fn closed_polygon(points: &[Point]) -> Path {
    Path::new(|b| {
        for (i, &pt) in points.iter().enumerate() {
            if i == 0 {
                b.move_to(pt);
            } else {
                b.line_to(pt);
            }
        }
        if points.len() >= 3 {
            b.close();
        }
    })
}

pub fn arrowhead(tip: Point, from: Point, size: f32) -> Path {
    let dx = tip.x - from.x;
    let dy = tip.y - from.y;
    let len = (dx * dx + dy * dy).sqrt().max(1.0);
    let ux = dx / len;
    let uy = dy / len;
    let px = -uy;
    let py = ux;
    let back = Point::new(tip.x - ux * size, tip.y - uy * size);
    let left = Point::new(back.x + px * (size * 0.55), back.y + py * (size * 0.55));
    let right = Point::new(back.x - px * (size * 0.55), back.y - py * (size * 0.55));
    Path::new(|b| {
        b.move_to(tip);
        b.line_to(left);
        b.line_to(right);
        b.close();
    })
}

pub fn trim_to_radius(from: Point, to: Point, radius: f32) -> Point {
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    let len = (dx * dx + dy * dy).sqrt().max(1.0);
    let shrink = (radius + 2.0).min(len * 0.45);
    Point::new(to.x - (dx / len) * shrink, to.y - (dy / len) * shrink)
}

pub fn eval_quad_bezier(p0: Point, ctrl: Point, p2: Point, t: f32) -> Point {
    let (t, u) = (t.clamp(0.0, 1.0), 1.0 - t.clamp(0.0, 1.0));
    Point::new(
        u * u * p0.x + 2.0 * u * t * ctrl.x + t * t * p2.x,
        u * u * p0.y + 2.0 * u * t * ctrl.y + t * t * p2.y,
    )
}

pub fn eval_cubic_bezier(p0: Point, c1: Point, c2: Point, p3: Point, t: f32) -> Point {
    let t = t.clamp(0.0, 1.0);
    let (u, tt, uu) = (1.0 - t, t * t, (1.0 - t) * (1.0 - t));
    Point::new(
        uu * u * p0.x + 3.0 * uu * t * c1.x + 3.0 * u * tt * c2.x + tt * t * p3.x,
        uu * u * p0.y + 3.0 * uu * t * c1.y + 3.0 * u * tt * c2.y + tt * t * p3.y,
    )
}

/// Deterministic travelling signal progress in `[0.0, 1.0]` along an edge (`None` while resting).
pub fn signal_progress(seed: u64, clock_s: f32, period_s: f32, travel_s: f32) -> Option<f32> {
    if period_s <= 0.0 || travel_s <= 0.0 {
        return None;
    }
    let phase = ((seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32) as f32) / (u32::MAX as f32);
    let at = ((clock_s + phase * period_s).rem_euclid(period_s)) / travel_s;
    if at <= 1.0 { Some(at) } else { None }
}

pub fn convex_hull(points: &[Point]) -> Vec<Point> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut pts = points.to_vec();
    pts.sort_by(|a, b| a.x.total_cmp(&b.x).then_with(|| a.y.total_cmp(&b.y)));
    let cross =
        |o: Point, a: Point, b: Point| (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x);
    let (mut lower, mut upper) = (Vec::new(), Vec::new());
    for &p in &pts {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 0.0 {
            lower.pop();
        }
        lower.push(p);
    }
    for &p in pts.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 0.0 {
            upper.pop();
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

pub fn expand_hull(hull: &[Point], pad: f32) -> Vec<Point> {
    if hull.is_empty() {
        return Vec::new();
    }
    let (sx, sy) = hull
        .iter()
        .fold((0.0, 0.0), |(ax, ay), p| (ax + p.x, ay + p.y));
    let (cx, cy) = (sx / hull.len() as f32, sy / hull.len() as f32);
    hull.iter()
        .map(|p| {
            let (dx, dy) = (p.x - cx, p.y - cy);
            let d = (dx * dx + dy * dy).sqrt().max(1.0);
            Point::new(p.x + (dx / d) * pad, p.y + (dy / d) * pad)
        })
        .collect()
}

pub fn polyline_path(pts: &[Point]) -> Path {
    Path::new(|b| {
        if let Some((first, rest)) = pts.split_first() {
            b.move_to(*first);
            for p in rest {
                b.line_to(*p);
            }
        }
    })
}

pub fn eval_polyline(pts: &[Point], t: f32) -> Option<(Point, Point)> {
    if pts.len() < 2 {
        return None;
    }
    let lengths: Vec<f32> = pts.windows(2).map(|w| w[0].distance(w[1])).collect();
    let total: f32 = lengths.iter().sum();
    if total < 1e-4 {
        return None;
    }
    let mut target = t.clamp(0.0, 1.0) * total;
    for (i, &seg) in lengths.iter().enumerate() {
        if seg > 1e-4 && (target <= seg || i + 1 == lengths.len()) {
            let f = (target / seg).clamp(0.0, 1.0);
            let p = Point::new(
                pts[i].x + (pts[i + 1].x - pts[i].x) * f,
                pts[i].y + (pts[i + 1].y - pts[i].y) * f,
            );
            return Some((p, pts[i]));
        }
        target -= seg;
    }
    Some((pts[pts.len() - 1], pts[pts.len() - 2]))
}

pub fn point_in_poly(pt: Point, poly: &[Point]) -> bool {
    let mut inside = false;
    let mut j = poly.len().saturating_sub(1);
    for (i, &pi) in poly.iter().enumerate() {
        let pj = poly[j];
        if ((pi.y > pt.y) != (pj.y > pt.y))
            && (pt.x < (pj.x - pi.x) * (pt.y - pi.y) / (pj.y - pi.y) + pi.x)
        {
            inside = !inside;
        }
        j = i;
    }
    inside
}

pub fn resolve_label_rects(
    desired: Vec<(String, Rectangle)>,
    bounds: Rectangle,
) -> Vec<(String, Rectangle)> {
    resolve_label_rects_with_obstacles(&[], desired, bounds)
}

pub fn resolve_label_rects_with_obstacles(
    obstacles: &[Rectangle],
    desired: Vec<(String, Rectangle)>,
    bounds: Rectangle,
) -> Vec<(String, Rectangle)> {
    let mut placed: Vec<(String, Rectangle)> = Vec::with_capacity(desired.len());
    let dy_steps = [
        0.0f32, -20.0, 20.0, -40.0, 40.0, -60.0, 60.0, -80.0, 80.0, -100.0, 100.0,
    ];
    let dx_steps = [0.0f32, -52.0, 52.0, -104.0, 104.0, -156.0, 156.0];
    for (urn, base) in desired {
        let max_x = (bounds.width - base.width - 6.0).max(6.0);
        let max_y = (bounds.height - base.height - 28.0).max(6.0);
        let base_x = base.x.clamp(6.0, max_x);
        let base_y = base.y.clamp(6.0, max_y);
        let mut chosen = Rectangle::new(Point::new(base_x, base_y), base.size());
        'search: for dx in dx_steps {
            for dy in dy_steps {
                let cand = Rectangle::new(
                    Point::new(
                        (base_x + dx).clamp(6.0, max_x),
                        (base_y + dy).clamp(6.0, max_y),
                    ),
                    base.size(),
                );
                if !obstacles.iter().any(|o| overlap(*o, cand))
                    && !placed.iter().any(|(_, p)| overlap(*p, cand))
                {
                    chosen = cand;
                    break 'search;
                }
            }
        }
        placed.push((urn, chosen));
    }
    placed
}

fn overlap(a: Rectangle, b: Rectangle) -> bool {
    a.x < b.x + b.width + 2.0
        && a.x + a.width + 2.0 > b.x
        && a.y < b.y + b.height + 2.0
        && a.y + a.height + 2.0 > b.y
}
