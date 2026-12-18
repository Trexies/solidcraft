//! Ledger's **Render** sheet: the design alone, for framing a product picture.
//!
//! The model is drawn exactly as the modelling view draws it (`viewport::paint_model`), on white, with nothing else: no
//! ribbon, browser, grid, axes, gizmo, handles or selection, and no command, key or pick reaches the design. The only thing
//! the pointer can change is the camera: left drag turns it, right drag (or middle, or Shift + left) moves it, the wheel
//! zooms and a double click fits the product to the frame. The frame, guides and every tool are Ledger's: it draws them
//! over this view and moves the camera through [`fit_frame`] and the public `SolveApp::cam`, so a change to them needs no
//! editor build.

use egui::{Color32, Rect, Sense};
use solidcraft_engine::geom::Vec3;
use solidcraft_engine::render::Camera;

use crate::SolveApp;
use crate::viewport::Hit;
use solidcraft_engine::Sel;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

/// The Render sheet's preview colours by body name: a piece listed here is drawn in that colour instead of its own, in
/// every view, until the host clears it. Nothing is written to the design.
static SKINS: Mutex<Option<HashMap<String, Color32>>> = Mutex::new(None);

/// A point the host asks about (a skin dragged over the view): the piece under it is worked out in the next [`show`].
static PROBE: Mutex<Option<egui::Pos2>> = Mutex::new(None);
static PROBED: Mutex<Option<String>> = Mutex::new(None);

/// Ask which piece is under `at` (screen points) from the next frame on; `None` stops asking.
pub fn probe(at: Option<egui::Pos2>) {
    *PROBE.lock().unwrap() = at;
    if at.is_none() {
        *PROBED.lock().unwrap() = None;
    }
}

/// The piece under the point last asked about, as of the last frame drawn.
pub fn probed() -> Option<String> {
    PROBED.lock().unwrap().clone()
}
/// Moves whenever [`SKINS`] changes, so the viewport rebuilds its scene.
static SKIN_GENERATION: AtomicU64 = AtomicU64::new(0);

/// Paint these pieces (body name -> `[r, g, b]`) in these colours; an empty map puts every piece back as designed. The
/// host sets it while its Render sheet is in front and clears it when it leaves, so the editor's own view never shows it.
pub fn set_skins(skins: HashMap<String, [u8; 3]>) {
    let next: HashMap<String, Color32> = skins.into_iter().map(|(name, [r, g, b])| (name, Color32::from_rgb(r, g, b))).collect();
    let mut slot = SKINS.lock().unwrap_or_else(|e| e.into_inner());
    let same = match slot.as_ref() {
        Some(now) => *now == next,
        None => next.is_empty(),
    };
    if !same {
        *slot = if next.is_empty() { None } else { Some(next) };
        SKIN_GENERATION.fetch_add(1, Ordering::Relaxed);
    }
}

/// The preview colour of a piece, if the Render sheet gave it one.
pub(crate) fn skin_of(name: &str) -> Option<Color32> {
    SKINS.lock().ok()?.as_ref()?.get(name).copied()
}

pub(crate) fn skin_generation() -> u64 {
    SKIN_GENERATION.load(Ordering::Relaxed)
}

/// The pieces picked in the framing view, in the order they were picked.
pub fn selected_bodies(app: &SolveApp) -> Vec<String> {
    app.session
        .selection
        .iter()
        .filter_map(|sel| match sel {
            Sel::Body { name } => Some(name.clone()),
            _ => None,
        })
        .collect()
}

/// The file the design in front was opened from (or last saved to), if it has one.
pub fn front_path(app: &SolveApp) -> Option<std::path::PathBuf> {
    app.session.path.as_ref().map(std::path::PathBuf::from)
}

/// Open a ready-built copy of a design (an OBJ the host wrote earlier) in a tab of its own, as clean: a mesh opens in
/// a fraction of a second, where replaying a design's features can take minutes. Reuses the tab if it is already open.
/// Answers the new tab's document uid. A mesh opens as an untitled design (no file of its own), so the host knows the tab
/// by this uid, not by a path.
pub fn open_copy(app: &mut SolveApp, path: &std::path::Path) -> Result<u64, String> {
    app.home.open = false;
    crate::documents::prepare_open(app);
    app.run("doc.open", serde_json::json!({ "path": path.to_string_lossy() }))?;
    // An opened mesh counts as an import; nothing in it is the operator's work, so closing it must not ask.
    app.session.mark_saved();
    Ok(app.session.uid)
}

/// Close the tab in front without asking (the host's own copy, never the operator's design).
pub fn close_front(app: &mut SolveApp) {
    let i = app.docs.active;
    crate::documents::close(app, i, true);
}

/// Write the design in front as an OBJ (one named object per body, millimetres) and answer `inspect.measure` for it -
/// from the bodies the editor already holds, so nothing is rebuilt.
pub fn export_front(app: &mut SolveApp, obj: &std::path::Path) -> Result<serde_json::Value, String> {
    let measured = app.session.execute("inspect.measure", &serde_json::json!({})).map_err(|e| e.to_string())?;
    app.session.execute("file.export", &serde_json::json!({ "path": obj.to_string_lossy() })).map_err(|e| e.to_string())?;
    Ok(measured)
}

/// The pieces of the design the view shows, by name, in model order.
pub fn piece_names(app: &SolveApp) -> Vec<String> {
    crate::open_meshing::shown_world(app).bodies.iter().filter(|b| app.session.body_visible(&b.name)).map(|b| b.name.clone()).collect()
}

/// Pick these pieces (or none).
pub fn select_bodies(app: &mut SolveApp, names: &[String]) {
    app.session.selection = names.iter().map(|name| Sel::Body { name: name.clone() }).collect();
}

/// The lens the framing view uses when the editor is in a parallel (orthographic) view: Blender renders in perspective,
/// so the frame must be seen in perspective too. 30 degrees reads as a product shot without distortion.
pub const PERSPECTIVE_FOV: f64 = 30.0_f64 * std::f64::consts::PI / 180.0;

/// Make the camera ready for framing: perspective, nothing selected or lit up.
pub fn prepare(app: &mut SolveApp) {
    app.cam_anim = None;
    app.pending_fit = None;
    app.viewport.orbit_free = None;
    if app.cam.fov <= 0.0 {
        app.cam.fov = PERSPECTIVE_FOV;
    }
    app.session.selection.clear();
    app.viewport.hover = None;
}

/// Whether the open design is fully in the view: its bodies meshed, so its bounds are real. The editor frames a freshly
/// opened design itself when meshing ends (a fit it applies in its own full draw, which this sheet never runs); a host
/// that took the camera before then would frame an empty box. [`prepare`] and [`show`] drop that queued fit.
pub fn settled(app: &SolveApp) -> bool {
    !crate::open_meshing::framing(app) && !crate::viewport::view_bounds(app).is_empty()
}

/// Draw the framing view filling `ui` and take camera gestures. `frame` is the picture's rectangle inside it (centred),
/// which a double click fits the product to with `margin` left clear.
pub fn show(app: &mut SolveApp, ui: &mut egui::Ui, frame: Rect, margin: f64) -> egui::Response {
    in_picture_style(app, |app| show_shaded(app, ui, frame, margin))
}

/// The style the picture is framed in: shaded with edges, whatever the editor was left in.
const PICTURE_STYLE: u8 = 0;

/// Run `f` with the view in [`PICTURE_STYLE`], then give the editor back its own style. The editor's view style is
/// shared with this sheet, so an editor left in the Ledger tab's **edges** view (or any wireframe) drew the framing
/// view as outlines with every cam showing. The edges view's own switch is put back too: the viewport ends it whenever
/// it draws out of wireframe, and the operator's edges view must still be on when they go back to the editor.
fn in_picture_style<R>(app: &mut SolveApp, f: impl FnOnce(&mut SolveApp) -> R) -> R {
    use std::sync::atomic::Ordering::Relaxed;
    let style = app.ui.visual_style;
    let edges_view = crate::ledger_boards::WIREFRAME_ON.load(Relaxed);
    app.ui.visual_style = PICTURE_STYLE;
    let answer = f(app);
    app.ui.visual_style = style;
    crate::ledger_boards::WIREFRAME_ON.store(edges_view, Relaxed);
    answer
}

fn show_shaded(app: &mut SolveApp, ui: &mut egui::Ui, frame: Rect, margin: f64) -> egui::Response {
    let rect = ui.max_rect();
    // The sheet owns the camera: a fit or a view animation the editor queued for its own view is not applied here.
    app.pending_fit = None;
    app.cam_anim = None;
    app.viewport.rect = Some(rect);
    crate::viewport::refresh_layout(app, ui.ctx());
    if app.cam.fov <= 0.0 {
        app.cam.fov = PERSPECTIVE_FOV;
    }
    let response = ui.interact(rect, ui.id().with("ledger_frame"), Sense::click_and_drag());
    navigate(app, ui, rect, frame, margin, &response);
    // Nothing lights up under the pointer: a piece lights up only when it is clicked (picked).
    app.viewport.hover = None;
    // The editor's own projection draws with its lens preference (or orthographic), whatever the camera says; this sheet
    // draws with the camera's own field of view, because that is the one Blender is given. Without this the view showed
    // the product at about 60% of the size it came out in the picture.
    let proj = {
        let mut proj = crate::viewport::projection(app, rect);
        let cam = app.cam;
        let aspect = f64::from(rect.width()) / f64::from(rect.height().max(1.0));
        proj.vp = cam.view_proj_bounds(aspect, &crate::viewport::view_bounds(app));
        proj.cam = cam;
        proj
    };
    let asked = *PROBE.lock().unwrap();
    if let Some(at) = asked {
        let body = if rect.contains(at) {
            crate::viewport::pick_3d(app, &proj, at).into_iter().find_map(|hit| match hit {
                Hit::Face { body, .. } | Hit::Edge { body, .. } | Hit::Vertex { body, .. } => Some(body),
                _ => None,
            })
        } else {
            None
        };
        *PROBED.lock().unwrap() = body;
    }
    // A click (not a drag) picks the piece under the pointer; Ctrl/Shift-click adds or removes it; a click on nothing
    // clears. Picking is all it does: the piece is not edited, only lit up for the host's Skin tools.
    if response.clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            let body = crate::viewport::pick_3d(app, &proj, pos).into_iter().find_map(|hit| match hit {
                Hit::Face { body, .. } | Hit::Edge { body, .. } | Hit::Vertex { body, .. } => Some(body),
                _ => None,
            });
            let add = ui.input(|i| i.modifiers.command || i.modifiers.ctrl || i.modifiers.shift);
            let mut picked = selected_bodies(app);
            match body {
                Some(body) if add => {
                    if let Some(at) = picked.iter().position(|name| *name == body) {
                        picked.remove(at);
                    } else {
                        picked.push(body);
                    }
                }
                Some(body) => picked = vec![body],
                None if add => {}
                None => picked.clear(),
            }
            select_bodies(app, &picked);
        }
    }
    if let Ok(mut cache) = app.viewport.display.lock() {
        cache.prepare(crate::open_meshing::shown_world(app), &proj, app.viewport.pixels_per_point());
    }
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, Color32::WHITE);
    crate::viewport::paint_model(app, ui, rect, &proj, &painter);
    // A gesture, or bodies still meshing after an open, keep frames coming until the picture settles.
    if response.dragged() || app.viewport.mesh_lods.busy() || crate::open_meshing::framing(app) {
        ui.ctx().request_repaint();
    }
    response
}

/// Point the camera at the product and pull back until the whole of it sits inside `frame` (a rectangle centred in
/// `view`), leaving `margin` (a share of the frame, each side) clear. Keeps the direction the camera looks from.
pub fn fit_frame(app: &mut SolveApp, view: Rect, frame: Rect, margin: f64) {
    let bounds = crate::viewport::view_bounds(app);
    if bounds.is_empty() || view.height() < 1.0 || frame.height() < 1.0 {
        return;
    }
    app.cam_anim = None;
    app.pending_fit = None;
    app.viewport.orbit_free = None;
    if app.cam.fov <= 0.0 {
        app.cam.fov = PERSPECTIVE_FOV;
    }
    let corners = box_corners(bounds.min, bounds.max);
    let (half_w, half_h) = frame_tangents(&app.cam, view, frame, margin);
    app.cam.target = bounds.center();
    fit_corners(&mut app.cam, &corners, half_w, half_h);
}

fn box_corners(lo: Vec3, hi: Vec3) -> Vec<Vec3> {
    (0..8)
        .map(|i| Vec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z }))
        .collect()
}

/// The frame's half width and half height as tangents of the view angle, less the margin.
fn frame_tangents(cam: &Camera, view: Rect, frame: Rect, margin: f64) -> (f64, f64) {
    let t = (cam.fov * 0.5).tan();
    let keep = (1.0 - 2.0 * margin.clamp(0.0, 0.45)).max(0.1);
    let half_h = t * f64::from(frame.height() / view.height()) * keep;
    let half_w = t * f64::from(frame.width() / view.height()) * keep;
    (half_w, half_h)
}

/// The distance that puts every corner inside the half-tangents from where the camera's target is.
fn distance_for(cam: &Camera, corners: &[Vec3], half_w: f64, half_h: f64) -> f64 {
    let (right, up, back) = cam.basis();
    let mut distance = 0.0_f64;
    for corner in corners {
        let r = *corner - cam.target;
        let (x, y, z) = (r.dot(right), r.dot(up), r.dot(back));
        distance = distance.max(z + x.abs() / half_w).max(z + y.abs() / half_h);
    }
    distance.max(1.0)
}

/// Distance and target that put every corner inside the half-tangents, centred. Repeated, re-centring each time on
/// what the last pass projected: perspective draws the near side larger, so the box's middle is not the picture's.
fn fit_corners(cam: &mut Camera, corners: &[Vec3], half_w: f64, half_h: f64) {
    for _ in 0..4 {
        cam.distance = distance_for(cam, corners, half_w, half_h);
        let (right, up, back) = cam.basis();
        let (mut lo_x, mut hi_x, mut lo_y, mut hi_y) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for corner in corners {
            let r = *corner - cam.target;
            let depth = (cam.distance - r.dot(back)).max(1e-6);
            let (x, y) = (r.dot(right) / depth, r.dot(up) / depth);
            lo_x = lo_x.min(x);
            hi_x = hi_x.max(x);
            lo_y = lo_y.min(y);
            hi_y = hi_y.max(y);
        }
        let shift_x = (lo_x + hi_x) * 0.5 * cam.distance;
        let shift_y = (lo_y + hi_y) * 0.5 * cam.distance;
        cam.target = cam.target + right * shift_x + up * shift_y;
    }
    // The last move can leave a corner a hair outside: settle the distance once more where the target now is.
    cam.distance = distance_for(cam, corners, half_w, half_h);
}

/// Left drag turns, right/middle drag or Shift + left drag moves, the wheel zooms, a double click fits the frame.
fn navigate(app: &mut SolveApp, ui: &egui::Ui, rect: Rect, frame: Rect, margin: f64, response: &egui::Response) {
    let (delta, shift, scroll, hover) = ui.input(|i| (i.pointer.delta(), i.modifiers.shift, i.smooth_scroll_delta.y, i.pointer.hover_pos()));
    if response.drag_started() {
        app.viewport.orbit_pivot = None;
        app.viewport.orbit_free = None;
    }
    let primary = response.dragged_by(egui::PointerButton::Primary);
    let pan = response.dragged_by(egui::PointerButton::Secondary) || response.dragged_by(egui::PointerButton::Middle) || (primary && shift);
    if pan && delta != egui::Vec2::ZERO {
        pan_by(&mut app.cam, rect, delta);
    } else if primary && delta != egui::Vec2::ZERO {
        // Turn about the target, never about a picked point: the product stays where the frame put it.
        app.cam.yaw += f64::from(delta.x) * 0.008;
        app.cam.pitch = (app.cam.pitch + f64::from(delta.y) * 0.008).clamp(-1.4, 1.5);
    }
    if scroll != 0.0 && hover.is_some_and(|p| rect.contains(p)) {
        let factor = (-f64::from(scroll) * 0.0015).exp();
        app.cam.distance = (app.cam.distance * factor).clamp(1.0, 1.0e7);
    }
    if response.double_clicked() {
        fit_frame(app, rect, frame, margin);
    }
}

/// Move the camera with the pointer: the point under it stays under it at the target's depth.
fn pan_by(cam: &mut Camera, rect: Rect, delta: egui::Vec2) {
    let per_point = 2.0 * cam.half_height() / f64::from(rect.height().max(1.0));
    let (right, up, _) = cam.basis();
    cam.target = cam.target - right * (f64::from(delta.x) * per_point) + up * (f64::from(delta.y) * per_point);
}

/// Quit as the title bar's × does: asks "save changes?" for each unsaved design, then closes the window. For Ledger's own
/// sheets, which close the window themselves (the Render sheet asks "Close Ledger?" first).
pub fn quit(app: &mut SolveApp) {
    crate::documents::request_quit(app);
}

/// Whether a quit is waiting on the "save changes?" question - drawn only on the editor's own sheet.
pub fn quit_asking(app: &SolveApp) -> bool {
    app.docs.quitting.is_some() && app.docs.closing.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fit_puts_every_corner_inside_the_frame_and_touches_it() {
        let mut cam = Camera { fov: PERSPECTIVE_FOV, yaw: 0.7, pitch: 0.35, ..Camera::default() };
        let corners = box_corners(Vec3::new(0.0, -600.0, 0.0), Vec3::new(1200.0, 0.0, 760.0));
        cam.target = Vec3::new(600.0, -300.0, 380.0);
        let (half_w, half_h) = (0.2, 0.15);
        fit_corners(&mut cam, &corners, half_w, half_h);
        let (right, up, back) = cam.basis();
        let mut worst = 0.0_f64;
        for corner in &corners {
            let r = *corner - cam.target;
            let depth = cam.distance - r.dot(back);
            let (x, y) = ((r.dot(right) / depth).abs() / half_w, (r.dot(up) / depth).abs() / half_h);
            assert!(x <= 1.0 + 1e-6 && y <= 1.0 + 1e-6, "corner outside: {x} {y}");
            worst = worst.max(x).max(y);
        }
        assert!(worst > 0.97, "the fit leaves too much room: {worst}");
    }

    #[test]
    fn the_picture_is_framed_shaded_and_the_editor_keeps_its_edges_view() {
        use std::sync::atomic::Ordering::Relaxed;
        let mut app = SolveApp::new(Default::default(), Default::default());
        app.ui.visual_style = 2;
        crate::ledger_boards::WIREFRAME_ON.store(true, Relaxed);
        let (style, hardware) = in_picture_style(&mut app, |app| (app.ui.visual_style, crate::ledger_boards::solid_hardware(app)));
        assert_eq!(style, PICTURE_STYLE, "the framing view draws shaded");
        assert!(!hardware, "no solid hardware over outlines in the picture");
        assert_eq!(app.ui.visual_style, 2, "the editor is still in wireframe");
        assert!(crate::ledger_boards::solid_hardware(&app), "and its edges view is still on");
        crate::ledger_boards::WIREFRAME_ON.store(false, Relaxed);
    }

    #[test]
    fn a_pan_moves_the_target_across_the_view_not_into_it() {
        let mut cam = Camera { fov: PERSPECTIVE_FOV, distance: 1000.0, ..Camera::default() };
        let before = cam.target;
        let back = cam.back();
        pan_by(&mut cam, Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 800.0)), egui::vec2(40.0, -25.0));
        let moved = cam.target - before;
        assert!(moved.dot(back).abs() < 1e-9, "no move along the view direction");
        assert!(moved.dot(moved) > 0.0);
    }
}
