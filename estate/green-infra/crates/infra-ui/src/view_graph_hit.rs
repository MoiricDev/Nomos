//! Cached spatial hit index (AABB + convex hull) and smooth cursor-anchored camera controls.

use crate::view_graph_iso::projector_with_cam;
use iced::{Point, Rectangle};
use iso_diagram::camera::point_in_poly;
use iso_diagram::layout::CompiledLayout;
use iso_diagram::projection::{IsoProjector, Pt2, Rect2};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GraphCamera {
    pub pan_x: f32,
    pub pan_y: f32,
    pub zoom: f32,
    pub yaw: f32,
    pub pitch: f32,
}

impl Default for GraphCamera {
    fn default() -> Self {
        Self {
            pan_x: 0.0,
            pan_y: 0.0,
            zoom: 1.0,
            yaw: iso_diagram::camera::DEFAULT_YAW,
            pitch: iso_diagram::camera::DEFAULT_PITCH,
        }
    }
}

impl GraphCamera {
    pub fn clamped_zoom(z: f32) -> f32 {
        z.clamp(0.55, 2.2)
    }

    pub fn clamped_pitch(p: f32) -> f32 {
        iso_diagram::camera::clamp_pitch(p)
    }

    pub fn wrap_yaw(y: f32) -> f32 {
        iso_diagram::camera::wrap_yaw(y)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HitIndexKey {
    pub layout_fingerprint: u64,
    pub cam_bits: (u32, u32, u32, u32, u32),
    pub size_bits: (u32, u32),
}

#[derive(Debug, Clone)]
struct HitEntry {
    urn: String,
    aabb: Rect2,
    hull: Vec<Pt2>,
}

/// Pre-computed front-to-back spatial index enabling zero-allocation O(N) AABB + hull hover tests.
#[derive(Debug, Clone)]
pub struct CachedHitIndex {
    pub(crate) key: HitIndexKey,
    proj: IsoProjector,
    entries: Vec<HitEntry>,
}

impl CachedHitIndex {
    pub fn build_with_key(
        layout_fingerprint: u64,
        cam_bits: (u32, u32, u32, u32, u32),
        layout: &CompiledLayout,
        bounds: Rectangle,
        cam: GraphCamera,
    ) -> Self {
        let key = HitIndexKey {
            layout_fingerprint,
            cam_bits,
            size_bits: (bounds.width.to_bits(), bounds.height.to_bits()),
        };
        Self::build(key, layout, bounds, cam)
    }

    pub fn build(
        key: HitIndexKey,
        layout: &CompiledLayout,
        bounds: Rectangle,
        cam: GraphCamera,
    ) -> Self {
        let proj = projector_with_cam(layout, bounds, cam);
        let mut order: Vec<usize> = (0..layout.nodes.len()).collect();
        order.sort_by(|&a, &b| {
            let (na, nb) = (&layout.nodes[a], &layout.nodes[b]);
            proj.depth(nb.u, nb.v).total_cmp(&proj.depth(na.u, na.v))
        });
        let mut entries = Vec::with_capacity(order.len());
        for idx in order {
            let node = &layout.nodes[idx];
            let hull = proj.prism_hull(
                node.u,
                node.v,
                node.half_u + 0.14,
                node.half_v + 0.14,
                0.0,
                node.height_z + 0.08,
            );
            let aabb = poly_aabb(&hull);
            entries.push(HitEntry {
                urn: node.spec.slug.clone(),
                aabb,
                hull,
            });
        }
        Self { key, proj, entries }
    }

    pub fn build_for_viewport(
        layout_fingerprint: u64,
        layout: &CompiledLayout,
        width: f32,
        height: f32,
        cam: GraphCamera,
    ) -> Self {
        let cb = (
            cam.pan_x.to_bits(),
            cam.pan_y.to_bits(),
            cam.zoom.to_bits(),
            cam.yaw.to_bits(),
            cam.pitch.to_bits(),
        );
        Self::build_with_key(
            layout_fingerprint,
            cb,
            layout,
            Rectangle::new(Point::ORIGIN, iced::Size::new(width, height)),
            cam,
        )
    }

    pub fn projector(&self) -> &IsoProjector {
        &self.proj
    }

    pub fn hit_test_xy(&self, x: f32, y: f32) -> Option<&str> {
        let pt = Pt2::new(x, y);
        for entry in &self.entries {
            if pt.x >= entry.aabb.x
                && pt.x <= entry.aabb.right()
                && pt.y >= entry.aabb.y
                && pt.y <= entry.aabb.bottom()
                && point_in_poly(pt, &entry.hull)
            {
                return Some(entry.urn.as_str());
            }
        }
        None
    }

    pub fn hit_test(&self, cursor: Point) -> Option<&str> {
        self.hit_test_xy(cursor.x, cursor.y)
    }
}

fn poly_aabb(pts: &[Pt2]) -> Rect2 {
    if pts.is_empty() {
        return Rect2::default();
    }
    let (mut min_x, mut max_x, mut min_y, mut max_y) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for &p in pts {
        min_x = min_x.min(p.x);
        max_x = max_x.max(p.x);
        min_y = min_y.min(p.y);
        max_y = max_y.max(p.y);
    }
    Rect2::new(
        min_x,
        min_y,
        (max_x - min_x).max(0.0),
        (max_y - min_y).max(0.0),
    )
}

/// Exponential spring target for jitter-free cursor scroll zoom and 360-degree camera pivots.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraGoal {
    pub zoom: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub pan_x: f32,
    pub pan_y: f32,
}

impl From<GraphCamera> for CameraGoal {
    fn from(cam: GraphCamera) -> Self {
        Self {
            zoom: cam.zoom,
            yaw: cam.yaw,
            pitch: cam.pitch,
            pan_x: cam.pan_x,
            pan_y: cam.pan_y,
        }
    }
}

/// Applies cursor-anchored zoom to `goal` (or active `cam`) keeping the point under `cursor` stationary.
pub fn zoom_around_cursor(goal: &mut CameraGoal, bounds: Rectangle, cursor: Point, factor: f32) {
    let old_z = goal.zoom.max(0.1);
    let new_z = GraphCamera::clamped_zoom(old_z * factor);
    let ratio = new_z / old_z;
    let cx = bounds.width * 0.5;
    let cy = bounds.height * 0.52;
    goal.pan_x = (cursor.x - cx) - (cursor.x - cx - goal.pan_x) * ratio;
    goal.pan_y = (cursor.y - cy) - (cursor.y - cy - goal.pan_y) * ratio;
    goal.zoom = new_z;
}

/// Rotates orbit camera yaw (360° wrap) and vertical elevation pitch from a right-mouse drag delta.
pub fn orbit_drag(cam: &mut GraphCamera, dx: f32, dy: f32) {
    cam.yaw = GraphCamera::wrap_yaw(cam.yaw + dx * 0.0085);
    cam.pitch = GraphCamera::clamped_pitch(cam.pitch + dy * 0.0028);
}

/// Steps exponential damping of `cam` toward `goal`; returns `false` once settled cleanly.
pub fn step_damping(cam: &mut GraphCamera, goal: CameraGoal, dt_ms: u64) -> bool {
    let dt = (dt_ms.clamp(4, 50) as f32) / 1000.0;
    let alpha = 1.0 - (-dt * 18.0).exp();
    cam.zoom += (goal.zoom - cam.zoom) * alpha;
    cam.pitch += (goal.pitch - cam.pitch) * alpha;
    cam.pan_x += (goal.pan_x - cam.pan_x) * alpha;
    cam.pan_y += (goal.pan_y - cam.pan_y) * alpha;

    let mut dyaw = goal.yaw - cam.yaw;
    dyaw = (dyaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
    cam.yaw = GraphCamera::wrap_yaw(cam.yaw + dyaw * alpha);

    let settled = (goal.zoom - cam.zoom).abs() < 8e-4
        && (goal.pitch - cam.pitch).abs() < 8e-4
        && dyaw.abs() < 1e-3
        && (goal.pan_x - cam.pan_x).abs() < 0.25
        && (goal.pan_y - cam.pan_y).abs() < 0.25;
    if settled {
        cam.zoom = goal.zoom;
        cam.pitch = goal.pitch;
        cam.yaw = goal.yaw;
        cam.pan_x = goal.pan_x;
        cam.pan_y = goal.pan_y;
        false
    } else {
        true
    }
}
