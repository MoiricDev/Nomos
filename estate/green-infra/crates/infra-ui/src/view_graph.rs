//! 3-tier cached dual-projection topology canvas (`2.5D Isometric` + `2D Orthogonal`)
//! with 360-degree right-drag orbit, right-click context menu trigger, and O(1)-AABB hover hit index.

use crate::model::{AppState, Message};
use crate::tokens::MaterialTokens;
use crate::view_graph_2d::{draw_2d_overlay, draw_2d_static};
use crate::view_graph_anim::draw_satisfactory_overlay;
pub(crate) use crate::view_graph_cache::CachedGraphLayout;
use crate::view_graph_cache::{
    ActiveLayout, CachedProjector, FocusCacheKey, WorldCacheKey, apply_camera_command, cam_bits,
    hit_test_layout, layout_fingerprint, resolve_active_layout, resolve_projector,
};
use crate::view_graph_hit::GraphCamera;
use crate::view_graph_hit::{
    CachedHitIndex, CameraGoal, orbit_drag, step_damping, zoom_around_cursor,
};
use crate::view_graph_iso::{draw_isometric_focus, draw_isometric_world};
use iced::widget::canvas::{self, Cache, Canvas, Frame, Geometry};
use iced::widget::{container, text};
use iced::{Element, Length, Point, Rectangle, Renderer, Theme, mouse, window};
use std::cell::RefCell;
use std::time::Instant;

#[derive(Default)]
pub struct GraphCanvasState {
    pub hovered_urn: Option<String>,
    pub cam: GraphCamera,
    pub cam_goal: Option<CameraGoal>,
    pub dragging_left: bool,
    pub right_down_pos: Option<Point>,
    pub right_dragging: bool,
    pub last_cursor: Option<Point>,
    pub applied_cam_rev: u64,
    pub last_redraw: Option<Instant>,
    world_cache: Cache,
    world_key: RefCell<Option<WorldCacheKey>>,
    focus_cache: Cache,
    focus_key: RefCell<Option<FocusCacheKey>>,
    proj_cache: RefCell<Option<CachedProjector>>,
    hit_index: Option<CachedHitIndex>,
}

pub struct TopologyCanvas<'a> {
    state: &'a AppState,
    layout_fingerprint: u64,
    layout: ActiveLayout,
    tokens: &'a MaterialTokens,
}

impl<'a> TopologyCanvas<'a> {
    pub fn view(state: &'a AppState, tokens: &'a MaterialTokens) -> Element<'a, Message> {
        let visible = state.visible_targets();
        if visible.is_empty() {
            return container(text("No cluster nodes in current filter").color(tokens.ink_muted))
                .width(Length::Fill)
                .height(Length::Fill)
                .into();
        }
        let fingerprint = layout_fingerprint(state, &visible);
        let layout = resolve_active_layout(state, &visible, fingerprint);
        Canvas::new(Self {
            state,
            layout_fingerprint: fingerprint,
            layout,
            tokens,
        })
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    fn hit_test_fast(
        &self,
        cs: &mut GraphCanvasState,
        bounds: Rectangle,
        pos: Point,
    ) -> Option<String> {
        hit_test_layout(
            &mut cs.hit_index,
            &self.layout,
            self.layout_fingerprint,
            cs.cam,
            bounds,
            pos,
        )
    }

    fn has_dynamic_overlay(&self, interacting: bool) -> bool {
        !interacting && self.state.is_animating()
    }
}

impl canvas::Program<Message> for TopologyCanvas<'_> {
    type State = GraphCanvasState;

    fn update(
        &self,
        cs: &mut Self::State,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        if cs.applied_cam_rev != self.state.camera_cmd_rev {
            cs.applied_cam_rev = self.state.camera_cmd_rev;
            if let Some(cmd) = self.state.camera_cmd {
                apply_camera_command(cs.cam, &mut cs.cam_goal, cmd);
                return Some(canvas::Action::request_redraw());
            }
        }

        match event {
            canvas::Event::Window(window::Event::RedrawRequested(now)) => {
                if let Some(goal) = cs.cam_goal {
                    let dt_ms = cs
                        .last_redraw
                        .map_or(16, |prev| {
                            now.saturating_duration_since(prev).as_millis() as u64
                        })
                        .clamp(4, 50);
                    cs.last_redraw = Some(*now);
                    let moving = step_damping(&mut cs.cam, goal, dt_ms);
                    cs.world_cache.clear();
                    cs.focus_cache.clear();
                    if moving {
                        return Some(canvas::Action::request_redraw());
                    }
                    cs.cam_goal = None;
                    return Some(canvas::Action::request_redraw());
                }
                None
            }
            canvas::Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let pos = cursor.position_in(bounds)?;
                let lines = match *delta {
                    mouse::ScrollDelta::Lines { y, .. } => y,
                    mouse::ScrollDelta::Pixels { y, .. } => y / 28.0,
                };
                let factor = (1.0 + lines * 0.14).clamp(0.75, 1.35);
                let mut goal = cs.cam_goal.unwrap_or_else(|| CameraGoal::from(cs.cam));
                zoom_around_cursor(&mut goal, bounds, pos, factor);
                cs.cam_goal = Some(goal);
                Some(canvas::Action::request_redraw().and_capture())
            }
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let pos = cursor.position_in(bounds)?;
                if self.state.context_menu.is_some() {
                    return Some(canvas::Action::publish(Message::CloseContextMenu).and_capture());
                }
                if let Some(urn) = self.hit_test_fast(cs, bounds, pos) {
                    Some(canvas::Action::publish(Message::SelectUrn(urn)).and_capture())
                } else {
                    cs.dragging_left = true;
                    cs.last_cursor = cursor.position();
                    cs.cam_goal = None;
                    Some(canvas::Action::capture())
                }
            }
            canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if cs.dragging_left {
                    cs.dragging_left = false;
                    cs.last_cursor = None;
                    return Some(canvas::Action::request_redraw().and_capture());
                }
                None
            }
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
                if !cursor.is_over(bounds) {
                    return None;
                }
                let win_pos = cursor.position()?;
                cs.right_down_pos = Some(win_pos);
                cs.right_dragging = false;
                cs.last_cursor = Some(win_pos);
                cs.cam_goal = None;
                Some(canvas::Action::capture())
            }
            canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Right)) => {
                let down = cs.right_down_pos.take()?;
                let was_drag = cs.right_dragging;
                cs.right_dragging = false;
                cs.last_cursor = None;
                if was_drag {
                    return Some(canvas::Action::request_redraw().and_capture());
                }
                let target_urn = cursor
                    .position_in(bounds)
                    .and_then(|p| self.hit_test_fast(cs, bounds, p));
                Some(
                    canvas::Action::publish(Message::OpenContextMenu {
                        x: down.x,
                        y: down.y,
                        target_urn,
                    })
                    .and_capture(),
                )
            }
            canvas::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let (Some(down), Some(curr)) = (cs.right_down_pos, cursor.position()) {
                    let prev = cs.last_cursor.unwrap_or(down);
                    if !cs.right_dragging && (curr.x - down.x).hypot(curr.y - down.y) > 5.0 {
                        cs.right_dragging = true;
                    }
                    if cs.right_dragging {
                        orbit_drag(&mut cs.cam, curr.x - prev.x, curr.y - prev.y);
                        cs.last_cursor = Some(curr);
                        cs.world_cache.clear();
                        cs.focus_cache.clear();
                        return Some(canvas::Action::request_redraw().and_capture());
                    }
                    return None;
                }
                if cs.dragging_left
                    && let (Some(prev), Some(curr)) = (cs.last_cursor, cursor.position())
                {
                    cs.cam.pan_x += curr.x - prev.x;
                    cs.cam.pan_y += curr.y - prev.y;
                    cs.last_cursor = Some(curr);
                    cs.world_cache.clear();
                    cs.focus_cache.clear();
                    return Some(canvas::Action::request_redraw().and_capture());
                }
                let next_hover = cursor
                    .position_in(bounds)
                    .and_then(|p| self.hit_test_fast(cs, bounds, p));
                if next_hover != cs.hovered_urn {
                    cs.hovered_urn = next_hover;
                    cs.focus_cache.clear();
                    return Some(canvas::Action::request_redraw());
                }
                None
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        cs: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let interacting = cs.dragging_left || cs.right_dragging;
        let lod_fast = interacting || cs.cam_goal.is_some() || self.state.ui_gov.low_detail_mode();
        let wkey = WorldCacheKey {
            layout_fingerprint: self.layout_fingerprint,
            projection: self.state.projection,
            theme_mode: self.state.theme_mode,
            cam_bits: cam_bits(cs.cam),
            size_bits: (bounds.width.to_bits(), bounds.height.to_bits()),
            lod_fast,
        };
        if cs.world_key.borrow().as_ref() != Some(&wkey) {
            cs.world_cache.clear();
            cs.focus_cache.clear();
            *cs.world_key.borrow_mut() = Some(wkey.clone());
        }
        let fkey = FocusCacheKey {
            world: wkey,
            selected_urn: self.state.selected_urn.clone(),
            hovered_urn: cs.hovered_urn.clone(),
            active_service: self.state.active_service,
        };
        if cs.focus_key.borrow().as_ref() != Some(&fkey) {
            cs.focus_cache.clear();
            *cs.focus_key.borrow_mut() = Some(fkey);
        }

        let proj = match &self.layout {
            ActiveLayout::Isometric(iso) => Some(resolve_projector(
                &cs.proj_cache,
                self.layout_fingerprint,
                iso,
                bounds,
                cs.cam,
            )),
            ActiveLayout::Ortho2D(_) => None,
        };

        let world_geom = cs.world_cache.draw(renderer, bounds.size(), |frame| {
            frame.fill_rectangle(Point::ORIGIN, bounds.size(), self.tokens.canvas);
            match (&self.layout, proj.as_ref()) {
                (ActiveLayout::Isometric(iso), Some(p)) => {
                    draw_isometric_world(frame, iso, self.state, p, bounds, lod_fast, self.tokens);
                }
                (ActiveLayout::Ortho2D(flat), _) => {
                    draw_2d_static(
                        frame,
                        flat,
                        self.state,
                        cs.hovered_urn.as_deref(),
                        cs.cam,
                        bounds,
                        self.tokens,
                    );
                }
                _ => {}
            }
        });

        let focus_geom = cs.focus_cache.draw(renderer, bounds.size(), |frame| {
            if let (ActiveLayout::Isometric(iso), Some(p)) = (&self.layout, proj.as_ref()) {
                draw_isometric_focus(
                    frame,
                    iso,
                    self.state,
                    cs.hovered_urn.as_deref(),
                    p,
                    cs.cam,
                    bounds,
                    lod_fast,
                    self.tokens,
                );
            }
        });

        if !self.has_dynamic_overlay(interacting) {
            return vec![world_geom, focus_geom];
        }

        let mut overlay = Frame::new(renderer, bounds.size());
        match (&self.layout, proj.as_ref()) {
            (ActiveLayout::Isometric(iso), Some(p)) => draw_satisfactory_overlay(
                &mut overlay,
                iso,
                self.state,
                cs.hovered_urn.as_deref(),
                p,
                self.tokens,
            ),
            (ActiveLayout::Ortho2D(flat), _) => draw_2d_overlay(
                &mut overlay,
                flat,
                self.state,
                cs.hovered_urn.as_deref(),
                cs.cam,
                bounds,
                self.tokens,
            ),
            _ => {}
        }
        vec![world_geom, focus_geom, overlay.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        cs: &Self::State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if cs.dragging_left || cs.right_dragging {
            mouse::Interaction::Grabbing
        } else if cs.hovered_urn.is_some() {
            mouse::Interaction::Pointer
        } else if cursor.is_over(bounds) {
            mouse::Interaction::Grab
        } else {
            mouse::Interaction::Idle
        }
    }
}
