//! Fingerprinting, active layout memoization, and projector caching for `TopologyCanvas`.
//! Both 2.5D Isometric and 2D Orthogonal views share Jacquard's `iso-diagram::CompiledLayout`.

use crate::model::AppState;
use crate::model_demo::CameraCommand;
use crate::scene_adapter::{GraphProjection, snapshot_to_diagram};
use crate::services::DeployedService;
use crate::snapshot::TargetSnapshot;
use crate::tokens::ThemeMode;
use crate::view_graph_2d::hit_test_2d;
use crate::view_graph_hit::{CachedHitIndex, CameraGoal, GraphCamera};
use crate::view_graph_iso::projector_with_cam;
use iced::{Point, Rectangle};
use iso_diagram::layout::{CompiledLayout, compile_layout};
use iso_diagram::projection::IsoProjector;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

#[derive(Clone)]
pub(crate) enum ActiveLayout {
    Isometric(Arc<CompiledLayout>),
    Ortho2D(Arc<CompiledLayout>),
}

#[derive(Clone)]
pub(crate) struct CachedGraphLayout {
    pub(crate) fingerprint: u64,
    pub(crate) layout: ActiveLayout,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WorldCacheKey {
    pub layout_fingerprint: u64,
    pub projection: GraphProjection,
    pub theme_mode: ThemeMode,
    pub cam_bits: (u32, u32, u32, u32, u32),
    pub size_bits: (u32, u32),
    pub lod_fast: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FocusCacheKey {
    pub world: WorldCacheKey,
    pub selected_urn: String,
    pub hovered_urn: Option<String>,
    pub active_service: DeployedService,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CachedProjector {
    pub layout_fingerprint: u64,
    pub cam_bits: (u32, u32, u32, u32, u32),
    pub size_bits: (u32, u32),
    pub proj: IsoProjector,
}

pub(crate) fn resolve_projector(
    slot: &std::cell::RefCell<Option<CachedProjector>>,
    layout_fingerprint: u64,
    iso: &CompiledLayout,
    bounds: Rectangle,
    cam: GraphCamera,
) -> IsoProjector {
    let cb = cam_bits(cam);
    let sb = (bounds.width.to_bits(), bounds.height.to_bits());
    if let Some(c) = slot.borrow().as_ref()
        && c.layout_fingerprint == layout_fingerprint
        && c.cam_bits == cb
        && c.size_bits == sb
    {
        return c.proj;
    }
    let proj = projector_with_cam(iso, bounds, cam);
    *slot.borrow_mut() = Some(CachedProjector {
        layout_fingerprint,
        cam_bits: cb,
        size_bits: sb,
        proj,
    });
    proj
}

pub(crate) fn cam_bits(c: GraphCamera) -> (u32, u32, u32, u32, u32) {
    (
        c.pan_x.to_bits(),
        c.pan_y.to_bits(),
        c.zoom.to_bits(),
        c.yaw.to_bits(),
        c.pitch.to_bits(),
    )
}

pub(crate) fn resolve_active_layout(
    state: &AppState,
    visible: &[&TargetSnapshot],
    fingerprint: u64,
) -> ActiveLayout {
    if let Some(cached) = state.layout_cache.borrow().as_ref()
        && cached.fingerprint == fingerprint
    {
        return cached.layout.clone();
    }
    let compiled = if let Some((_, diag)) = &state.active_scene {
        Arc::new(compile_layout(diag))
    } else {
        let owned: Vec<TargetSnapshot> = visible.iter().map(|t| (*t).clone()).collect();
        let diag = snapshot_to_diagram(&owned, &state.snapshot.project_id, state.theme_mode);
        Arc::new(compile_layout(&diag))
    };
    let layout = match state.projection {
        GraphProjection::Isometric => ActiveLayout::Isometric(compiled),
        GraphProjection::Ortho2D => ActiveLayout::Ortho2D(compiled),
    };
    *state.layout_cache.borrow_mut() = Some(CachedGraphLayout {
        fingerprint,
        layout: layout.clone(),
    });
    layout
}

pub(crate) fn apply_camera_command(
    cam: GraphCamera,
    cam_goal: &mut Option<CameraGoal>,
    cmd: CameraCommand,
) {
    match cmd {
        CameraCommand::Reset => *cam_goal = Some(CameraGoal::from(GraphCamera::default())),
        CameraCommand::RotateYawDeg(deg) => {
            let mut goal = cam_goal.unwrap_or_else(|| CameraGoal::from(cam));
            goal.yaw = GraphCamera::wrap_yaw(goal.yaw + (deg as f32).to_radians());
            *cam_goal = Some(goal);
        }
    }
}

pub(crate) fn hit_test_layout(
    hit_index: &mut Option<CachedHitIndex>,
    layout: &ActiveLayout,
    layout_fingerprint: u64,
    cam: GraphCamera,
    bounds: Rectangle,
    pos: Point,
) -> Option<String> {
    match layout {
        ActiveLayout::Isometric(iso) => {
            let cb = cam_bits(cam);
            let sb = (bounds.width.to_bits(), bounds.height.to_bits());
            if hit_index.as_ref().is_none_or(|idx| {
                idx.key.layout_fingerprint != layout_fingerprint
                    || idx.key.cam_bits != cb
                    || idx.key.size_bits != sb
            }) {
                *hit_index = Some(CachedHitIndex::build_with_key(
                    layout_fingerprint,
                    cb,
                    iso,
                    bounds,
                    cam,
                ));
            }
            hit_index
                .as_ref()
                .and_then(|idx| idx.hit_test(pos))
                .map(str::to_owned)
        }
        ActiveLayout::Ortho2D(flat) => hit_test_2d(flat, bounds, cam, pos),
    }
}

pub(crate) fn layout_fingerprint(state: &AppState, visible: &[&TargetSnapshot]) -> u64 {
    let mut h = DefaultHasher::new();
    std::mem::discriminant(&state.projection).hash(&mut h);
    state.topology_rev.hash(&mut h);
    std::mem::discriminant(&state.active_service).hash(&mut h);
    std::mem::discriminant(&state.active_group).hash(&mut h);
    if let Some((name, diag)) = &state.active_scene {
        name.hash(&mut h);
        diag.nodes.len().hash(&mut h);
        diag.edges.len().hash(&mut h);
        for n in &diag.nodes {
            n.slug.hash(&mut h);
            std::mem::discriminant(&n.status).hash(&mut h);
            n.subtitle.hash(&mut h);
        }
    }
    visible.len().hash(&mut h);
    for t in visible {
        t.urn.hash(&mut h);
        std::mem::discriminant(&t.status).hash(&mut h);
        t.generation.hash(&mut h);
        t.latency_ms.hash(&mut h);
        t.drift_count.hash(&mut h);
        t.downstream.len().hash(&mut h);
    }
    h.finish()
}
