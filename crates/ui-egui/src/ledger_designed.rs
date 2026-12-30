//! Hardware the shop designed in SolidCraft (Ledger's Hardware tab, owner 2026-11-19).
//!
//! An admin models a clamp, a bracket at its real size; each hole it drills is a **cutter**, a cylinder named "cut …".
//! Ledger keeps every changed save as a version (`hardware/HW-<id>-v<N>.solidcraft`) and publishes the newest with its
//! cutters, and every older version's cutters, in `hardware.json`. A box named "cut pocket …" cuts a rectangle instead
//! (the pop-up electrical module, owner 2026-12-29): down the hardware's own Z, into the one board it stands on.
//!
//! Here: `Add ▾` inserts the newest version as a linked part, set on the selected board; a placement is any component
//! whose linked file is one of those versions. Calc Holes drills each placement's cutters, in the version the placement
//! was given - a product keeps the hardware it was made with (owner: an edit affects only products from then on), so
//! nothing here ever refreshes a link. The cutters are moved by the placement's own transform, so a piece turned to any
//! angle drills where it now points. Hardware is never a board: its bodies stay out of the camlock and edgebanding rules.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use serde_json::{Value, json};

use crate::ledger_cams::Box3;
use crate::ledger_fittings::Bore;

/// Overlap below this (mm) is a touch, not a hole.
const TOUCH: f64 = 0.05;

/// One hole a piece of hardware drills: its centre line in the hardware's own frame, and its diameter.
#[derive(Clone, Debug, PartialEq)]
pub struct Cutter {
    pub name: String,
    pub diameter: f64,
    pub from: [f64; 3],
    pub to: [f64; 3],
    /// A rectangular cut's sides along the hardware's X and Y; its line then runs along Z. `None` for a hole drilled
    /// along the line. With a `diameter` too it is a round cutout (a grommet): a circle, but cut as a rectangle is - right
    /// through the one board it stands on, however thick.
    pub across: Option<[f64; 2]>,
}

/// A piece of hardware as Ledger published it: its newest version, and the cutters of every version.
#[derive(Clone, Debug, PartialEq)]
pub struct Designed {
    pub id: i64,
    pub name: String,
    pub version: u32,
    /// The newest version's file, relative to Ledger's data folder.
    pub file: String,
    pub cutters: Vec<Cutter>,
    pub history: BTreeMap<u32, Vec<Cutter>>,
}

impl Designed {
    /// The cutters of one version of it.
    pub fn cutters_of(&self, version: u32) -> Option<&[Cutter]> {
        if version == self.version {
            return Some(&self.cutters);
        }
        self.history.get(&version).map(Vec::as_slice)
    }
}

fn point(value: &Value) -> Option<[f64; 3]> {
    let list = value.as_array()?;
    Some([list.first()?.as_f64()?, list.get(1)?.as_f64()?, list.get(2)?.as_f64()?])
}

fn cutters_from(value: &Value) -> Vec<Cutter> {
    value
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|cut| {
                    Some(Cutter {
                        name: cut.get("name")?.as_str()?.to_owned(),
                        diameter: cut.get("diameter")?.as_f64()?,
                        from: point(cut.get("from")?)?,
                        to: point(cut.get("to")?)?,
                        across: cut.get("across").and_then(Value::as_array).and_then(|a| Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?])),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The designed hardware in Ledger's `hardware.json` text: rows with a design only.
pub fn parse(text: &str) -> Vec<Designed> {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let Some(rows) = value.get("hardware").and_then(Value::as_array) else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| {
            let design = row.get("design").filter(|design| design.is_object())?;
            Some(Designed {
                id: row.get("id")?.as_i64()?,
                name: row.get("name")?.as_str()?.to_owned(),
                version: u32::try_from(design.get("version")?.as_u64()?).ok()?,
                file: design.get("file")?.as_str()?.to_owned(),
                cutters: cutters_from(design.get("cutters").unwrap_or(&Value::Null)),
                history: design
                    .get("history")
                    .and_then(Value::as_object)
                    .map(|map| map.iter().filter_map(|(key, cuts)| Some((key.parse().ok()?, cutters_from(cuts)))).collect())
                    .unwrap_or_default(),
            })
        })
        .collect()
}

/// The designed hardware Ledger published beside the boards.
pub fn list() -> Vec<Designed> {
    std::fs::read_to_string(crate::ledger_boards::file().with_file_name("hardware.json")).map(|text| parse(&text)).unwrap_or_default()
}

/// Which hardware and version a linked file is: `…/HW-3-v2.solidcraft` → (3, 2).
pub fn version_of(path: &str) -> Option<(i64, u32)> {
    let name = path.rsplit(['/', '\\']).next()?;
    let (id, version) = name.strip_suffix(".solidcraft")?.strip_prefix("HW-")?.split_once("-v")?;
    Some((id.parse().ok()?, version.parse().ok()?))
}

/// One piece of designed hardware placed in the design.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    /// The occurrence's name, as the tree shows it (`Test clamp v1:1`).
    pub occurrence: String,
    pub id: i64,
    pub version: u32,
    /// Its bodies' names in this design (renamed on a clash: `cut 1 (2)`).
    pub bodies: Vec<String>,
    /// Where it stands: rows are the images of its x, y and z axes, then its origin.
    pub transform: [[f64; 4]; 4],
}

const IDENTITY: [[f64; 4]; 4] = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

fn matrix(value: &Value) -> Option<[[f64; 4]; 4]> {
    let rows = value.as_array()?;
    let mut out = [[0.0; 4]; 4];
    for (i, row) in rows.iter().take(4).enumerate() {
        let row = row.as_array()?;
        for (j, slot) in out[i].iter_mut().enumerate() {
            *slot = row.get(j)?.as_f64()?;
        }
    }
    Some(out)
}

/// The placements, from `component.links` and `component.list {compact, bodies}`.
pub fn placed_in(links: &Value, list: &Value) -> Vec<Placed> {
    let files: BTreeMap<u64, (i64, u32)> = links
        .get("links")
        .and_then(Value::as_array)
        .map(|links| {
            links
                .iter()
                .filter_map(|link| {
                    let component = link.get("component")?.as_u64()?;
                    let file = link.get("file").or_else(|| link.get("path"))?.as_str()?;
                    Some((component, version_of(file)?))
                })
                .collect()
        })
        .unwrap_or_default();
    let mut out = Vec::new();
    for component in list.get("components").and_then(Value::as_array).into_iter().flatten() {
        let Some(&(id, version)) = component.get("id").and_then(Value::as_u64).and_then(|c| files.get(&c)) else {
            continue;
        };
        let bodies: Vec<String> = component
            .get("bodies")
            .and_then(Value::as_array)
            .map(|bodies| bodies.iter().filter_map(|b| b.as_str().map(str::to_owned)).collect())
            .unwrap_or_default();
        for occurrence in component.get("occurrences").and_then(Value::as_array).into_iter().flatten() {
            // The compact list leaves the transform out for one that stands at the design's zero, unturned.
            let transform = occurrence.get("transform").map_or(Some(IDENTITY), matrix);
            let (Some(name), Some(transform)) = (occurrence.get("name").and_then(Value::as_str), transform) else {
                continue;
            };
            out.push(Placed { occurrence: name.to_owned(), id, version, bodies: bodies.clone(), transform });
        }
    }
    out
}

/// The designed hardware placed in this design.
pub fn placed(session: &mut solidcraft_engine::Session) -> Vec<Placed> {
    let Ok(links) = session.execute("component.links", &json!({})) else {
        return Vec::new();
    };
    let Ok(list) = session.execute("component.list", &json!({ "compact": true, "bodies": true })) else {
        return Vec::new();
    };
    placed_in(&links, &list)
}

/// The bodies of designed hardware in the design last looked at, and which design and revision that was.
static BODIES: Mutex<Option<(String, u64, BTreeSet<String>)>> = Mutex::new(None);

/// Read again which bodies are designed hardware, when the design changed since the last look.
pub fn refresh(app: &mut crate::SolveApp) {
    let document = app.session.document_id.clone();
    let revision = app.session.revision;
    {
        let seen = BODIES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if seen.as_ref().is_some_and(|(d, r, _)| *d == document && *r == revision) {
            return;
        }
    }
    let bodies: BTreeSet<String> = placed(&mut app.session).into_iter().flat_map(|placed| placed.bodies).collect();
    *BODIES.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((document, app.session.revision, bodies));
}

/// Whether a body belongs to designed hardware: never a board.
pub fn is_hardware_body(name: &str) -> bool {
    BODIES.lock().ok().and_then(|seen| seen.as_ref().map(|(_, _, bodies)| bodies.contains(name))).unwrap_or(false)
}

/// A point of the hardware's own frame, where the placement puts it.
fn apply(transform: &[[f64; 4]; 4], p: [f64; 3]) -> [f64; 3] {
    let mut out = [0.0; 3];
    for (j, slot) in out.iter_mut().enumerate() {
        *slot = p[0] * transform[0][j] + p[1] * transform[1][j] + p[2] * transform[2][j] + transform[3][j];
    }
    out
}

/// A design file's bodies where they were modelled, kept once read: a version's file never changes.
static MODELLED: Mutex<BTreeMap<String, Vec<Box3>>> = Mutex::new(BTreeMap::new());

fn modelled(piece: &Placed, cutters: &[Cutter]) -> Vec<Box3> {
    let key = format!("hardware/HW-{}-v{}.solidcraft", piece.id, piece.version);
    if let Some(found) = MODELLED.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).get(&key) {
        return found.clone();
    }
    let path = crate::ledger_boards::file().with_file_name("hardware").join(format!("HW-{}-v{}.solidcraft", piece.id, piece.version));
    if path.is_file() {
        let mut session = solidcraft_engine::Session::default();
        if session.execute("doc.open", &json!({ "path": path.to_string_lossy() })).is_ok()
            && let Ok(measured) = session.execute("inspect.measure", &json!({}))
        {
            let bodies = crate::ledger_cams::boxes(&measured);
            MODELLED.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).insert(key, bodies.clone());
            return bodies;
        }
    }
    // Not on this PC: its cutters, which Ledger published, still say where it stands.
    cutters
        .iter()
        .map(|cutter| {
            let line = [0, 1, 2].map(|k| (cutter.to[k] - cutter.from[k]).abs());
            let r = |k: usize| match cutter.across {
                Some(across) => {
                    if k < 2 {
                        across[k] / 2.0
                    } else {
                        0.0
                    }
                }
                None => {
                    if line[k] > 0.01 {
                        0.0
                    } else {
                        cutter.diameter / 2.0
                    }
                }
            };
            Box3 {
                name: cutter.name.clone(),
                lo: [0, 1, 2].map(|k| cutter.from[k].min(cutter.to[k]) - r(k)),
                hi: [0, 1, 2].map(|k| cutter.from[k].max(cutter.to[k]) + r(k)),
            }
        })
        .collect()
}

/// Every way to turn by quarters, none first.
fn quarter_turns() -> Vec<[[f64; 3]; 3]> {
    let mut out = Vec::new();
    for order in [[0, 1, 2], [1, 2, 0], [2, 0, 1], [0, 2, 1], [2, 1, 0], [1, 0, 2]] {
        for signs in 0..8 {
            let mut m = [[0.0; 3]; 3];
            for (row, axis) in order.iter().enumerate() {
                m[row][*axis] = if signs >> row & 1 == 1 { -1.0 } else { 1.0 };
            }
            let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
                + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
            if det > 0.0 {
                out.push(m);
            }
        }
    }
    out
}

/// Where the piece really stands. Move on its bodies (a click in the view, then M) shifts them and leaves the component's own
/// transform behind, so the holes were cut where it used to be; the bodies are what the person sees. `None` when no one move
/// puts every body where it is: part of it was moved alone, or it was turned by an odd angle.
fn stands(piece: &Placed, native: &[Box3], bodies: &[Box3]) -> Option<[[f64; 4]; 4]> {
    let plain = |name: &str| name.rsplit_once(" (").filter(|(_, n)| n.trim_end_matches(')').parse::<u32>().is_ok()).map(|(base, _)| base.to_owned());
    let pairs: Vec<(&Box3, &Box3)> = piece
        .bodies
        .iter()
        .filter_map(|name| {
            let body = bodies.iter().find(|b| b.name == *name)?;
            let was = native.iter().find(|n| n.name == *name).or_else(|| native.iter().find(|n| Some(&n.name) == plain(name).as_ref()))?;
            Some((was, body))
        })
        .collect();
    let Some((first, stood)) = pairs.first() else { return Some(piece.transform) };
    let t = &piece.transform;
    let square = (0..3).all(|i| along([t[i][0], t[i][1], t[i][2]]).is_some());
    quarter_turns().into_iter().find_map(|turn| {
        let mut to = [[0.0; 4]; 4];
        to[3][3] = 1.0;
        for i in 0..3 {
            for j in 0..3 {
                to[i][j] = (0..3).map(|k| t[i][k] * turn[k][j]).sum();
            }
        }
        // The component's own place when it fits, else wherever the first body went.
        let (at, now) = (apply(&to, centre(first)), centre(stood));
        for j in 0..3 {
            to[3][j] = now[j] - at[j];
        }
        let fits = pairs.iter().all(|(was, body)| {
            let (at, now) = (apply(&to, centre(was)), centre(body));
            (0..3).all(|j| {
                let long: f64 = (0..3).map(|i| to[i][j].abs() * (was.hi[i] - was.lo[i])).sum();
                (at[j] - now[j]).abs() < 0.05 && (!square || (long - (body.hi[j] - body.lo[j])).abs() < 0.05)
            })
        });
        fits.then_some(to)
    })
}

/// Where a placed piece really stands ([`stands`]), read from its own design.
pub(crate) fn standing(piece: &Placed, designed: &Designed, bodies: &[Box3]) -> Option<[[f64; 4]; 4]> {
    stands(piece, &modelled(piece, designed.cutters_of(piece.version).unwrap_or_default()), bodies)
}

/// The share of the line a → b inside the box, as fractions of it.
fn clip(a: [f64; 3], b: [f64; 3], lo: [f64; 3], hi: [f64; 3]) -> Option<(f64, f64)> {
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    for i in 0..3 {
        let d = b[i] - a[i];
        if d.abs() < 1e-9 {
            if a[i] < lo[i] - 1e-6 || a[i] > hi[i] + 1e-6 {
                return None;
            }
            continue;
        }
        let (mut u, mut v) = ((lo[i] - a[i]) / d, (hi[i] - a[i]) / d);
        if u > v {
            std::mem::swap(&mut u, &mut v);
        }
        t0 = t0.max(u);
        t1 = t1.min(v);
        if t0 >= t1 {
            return None;
        }
    }
    Some((t0, t1))
}

fn lerp(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// One cutter's hole in one board: where it opens, which way it runs, how deep.
#[derive(Clone, Debug, PartialEq)]
pub struct Cut {
    pub board: String,
    pub mouth: [f64; 3],
    pub dir: [f64; 3],
    pub depth: f64,
}

/// Where a cutter running from `near` (the hardware's end) to `far` cuts each board. The mouth is where it enters the
/// board from the hardware's side - on the board's face even when the cutter starts inside it - and the depth runs to
/// where the cutter ends or the board does.
pub(crate) fn cuts(near: [f64; 3], far: [f64; 3], boards: &[Box3]) -> Vec<Cut> {
    let length = distance(near, far);
    if length < TOUCH {
        return Vec::new();
    }
    let dir = [(far[0] - near[0]) / length, (far[1] - near[1]) / length, (far[2] - near[2]) / length];
    let mut out = Vec::new();
    for board in boards {
        let Some((t0, t1)) = clip(near, far, board.lo, board.hi) else {
            continue;
        };
        let end = lerp(near, far, t1);
        let mut mouth = lerp(near, far, t0);
        if t0 <= 1e-9 {
            // The cutter starts inside the board: the hole still opens on the face it came through.
            let back = [near[0] - dir[0] * 1.0e4, near[1] - dir[1] * 1.0e4, near[2] - dir[2] * 1.0e4];
            if let Some((s0, _)) = clip(back, near, board.lo, board.hi) {
                mouth = lerp(back, near, s0);
            }
        }
        let depth = distance(mouth, end);
        if depth < TOUCH {
            continue;
        }
        out.push(Cut { board: board.name.clone(), mouth, dir, depth: (depth * 100.0).round() / 100.0 });
    }
    out
}

fn centre(b: &Box3) -> [f64; 3] {
    [(b.lo[0] + b.hi[0]) / 2.0, (b.lo[1] + b.hi[1]) / 2.0, (b.lo[2] + b.hi[2]) / 2.0]
}

/// The holes every placed piece of designed hardware drills on the engine's boards (`panels`), and what is wrong with
/// any piece: a version Ledger has no cuts for, a cutter touching no board, a 1/2" board.
pub(crate) fn holes(placed: &[Placed], designed: &[Designed], bodies: &[Box3], panels: &[ledger_holes::Panel]) -> (Vec<Bore>, Vec<String>) {
    let boards = boards_among(placed, bodies);
    let mut bores = Vec::new();
    let mut problems = Vec::new();
    for piece in placed {
        let Some(cutters) = designed.iter().find(|d| d.id == piece.id).and_then(|d| d.cutters_of(piece.version)) else {
            problems.push(format!("{}: Ledger has no cuts for version {} of this hardware", piece.occurrence, piece.version));
            continue;
        };
        let Some(transform) = stands(piece, &modelled(piece, cutters), bodies) else {
            problems.push(format!(
                "{}: part of it was moved on its own, or it is turned at an angle - undo that, or delete it and add it again",
                piece.occurrence
            ));
            continue;
        };
        // The hardware's own body, to tell which end of each cutter is the hardware's.
        let solid: Vec<[f64; 3]> =
            bodies.iter().filter(|b| piece.bodies.contains(&b.name) && !b.name.to_lowercase().starts_with("cut")).map(centre).collect();
        let anchor = if solid.is_empty() {
            [transform[3][0], transform[3][1], transform[3][2]]
        } else {
            let n = solid.len() as f64;
            [0, 1, 2].map(|i| solid.iter().map(|c| c[i]).sum::<f64>() / n)
        };
        let mut drilled = 0;
        for cutter in cutters.iter().filter(|cutter| cutter.across.is_none()) {
            let (a, b) = (apply(&transform, cutter.from), apply(&transform, cutter.to));
            let (near, far) = if distance(a, anchor) <= distance(b, anchor) { (a, b) } else { (b, a) };
            let found = cuts(near, far, &boards);
            if found.is_empty() {
                problems.push(format!("{} {}: touches no board", piece.occurrence, cutter.name));
                continue;
            }
            for cut in found {
                let board = boards.iter().find(|b| b.name == cut.board);
                let thin = board.map_or(0.0, |b| (0..3).map(|i| b.hi[i] - b.lo[i]).fold(f64::MAX, f64::min));
                if thin < ledger_holes::rules::MIN_HARDWARE_THICKNESS {
                    problems.push(format!("{}: {} is 1/2\" board - no hardware", piece.occurrence, cut.board));
                    continue;
                }
                let Some(panel) = panels.iter().find(|p| p.name == cut.board) else {
                    problems.push(format!(
                        "{}: {} is not a board the hole rules can read - if its edgebanding is loose, press Merge edgebanding, then Calc Holes",
                        piece.occurrence, cut.board
                    ));
                    continue;
                };
                bores.push(crate::ledger_cams::bore_at(panel, ledger_holes::HoleKind::Designed, cut.mouth, cut.dir, cutter.diameter, cut.depth, 0));
                drilled += 1;
            }
        }
        let _ = drilled;
    }
    (bores, problems)
}

/// The bodies that are boards: not hardware, not a marker.
pub(crate) fn boards_among(placed: &[Placed], bodies: &[Box3]) -> Vec<Box3> {
    let hardware: BTreeSet<&str> = placed.iter().flat_map(|p| p.bodies.iter().map(String::as_str)).collect();
    bodies.iter().filter(|b| !hardware.contains(b.name.as_str()) && !crate::ledger_cams::stays_solid(&b.name)).cloned().collect()
}

/// One rectangle cut into a board, square to its sides.
#[derive(Clone, Debug, PartialEq)]
pub struct Pocket {
    pub board: String,
    /// The placed piece it is for, as the tree names it.
    pub hardware: String,
    pub name: String,
    /// The cut itself, in the world: inside the board, from the face it opens on.
    pub lo: [f64; 3],
    pub hi: [f64; 3],
    /// Out of the board, toward the hardware.
    pub out: [f64; 3],
    pub depth: f64,
    pub through: bool,
    pub face: ledger_holes::Face,
    /// Its corner nearest the board's own corner, and its sides, in the frame the holes are listed in.
    pub local: [f64; 2],
    pub sides: [f64; 2],
    /// A circle that wide, not a rectangle.
    pub round: bool,
    /// The board's sides in that frame, and its box in the world.
    pub panel: [f64; 3],
    pub board_lo: [f64; 3],
    pub board_hi: [f64; 3],
}

/// How far the hardware's own zero may stand off the face of the board it is in, mm.
const ON_FACE: f64 = 10.0;
/// Board left round a rectangle, mm: nearer an edge than this and the strip breaks out.
const RIM: f64 = 10.0;

/// The world axis `dir` lies along, or `None` when it is at an angle.
fn along(dir: [f64; 3]) -> Option<usize> {
    (0..3).find(|i| dir[*i].abs() > 0.99999)
}

/// The rectangles every placed piece cuts, and what is wrong with any. Unlike a round cutter, one cuts only the board the
/// piece stands on: the module's hole goes right through that board however thick, and never into a leg under it.
pub(crate) fn pockets(placed: &[Placed], designed: &[Designed], bodies: &[Box3], panels: &[ledger_holes::Panel]) -> (Vec<Pocket>, Vec<String>) {
    let boards = boards_among(placed, bodies);
    let (mut found, mut problems) = (Vec::new(), Vec::new());
    for piece in placed {
        // A version with no cuts is said by `holes`.
        let cutters = designed.iter().find(|d| d.id == piece.id).and_then(|d| d.cutters_of(piece.version)).unwrap_or_default();
        let native = modelled(piece, cutters);
        let cutters: Vec<&Cutter> = cutters.iter().filter(|cutter| cutter.across.is_some()).collect();
        if cutters.is_empty() {
            continue;
        }
        // Said by `holes`.
        let Some(t) = stands(piece, &native, bodies) else { continue };
        let t = &t;
        let axis = |i: usize| [t[i][0], t[i][1], t[i][2]];
        // A round cutout may be turned any way on the board; a rectangle lies square to it.
        let round = cutters.iter().all(|cutter| cutter.diameter > 0.0);
        let square = round || (along(axis(0)).is_some() && along(axis(1)).is_some());
        let (true, Some(thick)) = (square, along(axis(2))) else {
            problems.push(format!("{}: turn it square to the board (quarter turns)", piece.occurrence));
            continue;
        };
        let (out, zero) = (axis(2), [t[3][0], t[3][1], t[3][2]]);
        let up = out[thick] > 0.0;
        let face_of = |b: &Box3| if up { b.hi[thick] } else { b.lo[thick] };
        let board = boards
            .iter()
            .filter(|b| (0..3).all(|k| k == thick || (zero[k] > b.lo[k] && zero[k] < b.hi[k])) && (face_of(b) - zero[thick]).abs() <= ON_FACE)
            .min_by(|a, b| (face_of(a) - zero[thick]).abs().total_cmp(&(face_of(b) - zero[thick]).abs()));
        let Some(board) = board else {
            problems.push(format!("{}: it is not on a board's face", piece.occurrence));
            continue;
        };
        let size = [0, 1, 2].map(|k| board.hi[k] - board.lo[k]);
        if (0..3).any(|k| size[k] < size[thick]) {
            problems.push(format!("{}: it is in the edge of {}, not its face", piece.occurrence, board.name));
            continue;
        }
        if size[thick] < ledger_holes::rules::MIN_HARDWARE_THICKNESS {
            problems.push(format!("{}: {} is 1/2\" board - no hardware", piece.occurrence, board.name));
            continue;
        }
        let Some(panel) = panels.iter().find(|p| p.name == board.name) else {
            problems.push(format!(
                "{}: {} is not a board the hole rules can read - if its edgebanding is loose, press Merge edgebanding, then Calc Holes",
                piece.occurrence, board.name
            ));
            continue;
        };
        for cutter in cutters {
            let Some(across) = cutter.across else { continue };
            let corner = |s: f64, end: [f64; 3]| apply(t, [end[0] + s * across[0] / 2.0, end[1] + s * across[1] / 2.0, end[2]]);
            let (a, b) = (corner(-1.0, cutter.from), corner(1.0, cutter.to));
            let mut lo = [0, 1, 2].map(|k| a[k].min(b[k]));
            let mut hi = [0, 1, 2].map(|k| a[k].max(b[k]));
            if cutter.diameter > 0.0 {
                let middle = apply(t, cutter.from);
                for k in (0..3).filter(|k| *k != thick) {
                    (lo[k], hi[k]) = (middle[k] - cutter.diameter / 2.0, middle[k] + cutter.diameter / 2.0);
                }
            }
            // From the face it opens on to where the cutter ends, or the board does.
            if up {
                (lo[thick], hi[thick]) = (lo[thick].max(board.lo[thick]), board.hi[thick]);
            } else {
                (lo[thick], hi[thick]) = (board.lo[thick], hi[thick].min(board.hi[thick]));
            }
            let depth = hi[thick] - lo[thick];
            if depth < TOUCH {
                problems.push(format!("{} {}: touches no board", piece.occurrence, cutter.name));
                continue;
            }
            if (0..3).any(|k| k != thick && (lo[k] < board.lo[k] + RIM || hi[k] > board.hi[k] - RIM)) {
                problems.push(format!("{} {}: less than {RIM:.0} mm from the edge of {}", piece.occurrence, cutter.name, board.name));
                continue;
            }
            let (p, q) = (panel.frame.to_local(lo), panel.frame.to_local(hi));
            let z = panel.frame.z;
            let front = out[0] * z[0] + out[1] * z[1] + out[2] * z[2] > 0.0;
            found.push(Pocket {
                board: board.name.clone(),
                hardware: piece.occurrence.clone(),
                name: cutter.name.clone(),
                lo,
                hi,
                out,
                depth,
                through: depth > size[thick] - TOUCH,
                face: if front { ledger_holes::Face::Front } else { ledger_holes::Face::Back },
                local: [p[0].min(q[0]) + panel.width / 2.0, p[1].min(q[1]) + panel.height / 2.0],
                sides: [(p[0] - q[0]).abs(), (p[1] - q[1]).abs()],
                round: cutter.diameter > 0.0,
                panel: [panel.width, panel.height, panel.thickness],
                board_lo: board.lo,
                board_hi: board.hi,
            });
        }
    }
    (found, problems)
}

/// Every hole a rectangle runs into.
pub(crate) fn clashes(pockets: &[Pocket], bores: &[Bore]) -> Vec<String> {
    let mut out = BTreeSet::new();
    for pocket in pockets {
        for bore in bores.iter().filter(|bore| bore.board == pocket.board) {
            let r = bore.dia / 2.0;
            let hit = (0..3).all(|k| {
                let (a, b) = (bore.mouth[k], bore.mouth[k] + bore.dir[k] * bore.depth);
                let side = if bore.dir[k].abs() > 0.9 { 0.0 } else { r };
                (a.max(b) + side).min(pocket.hi[k]) - (a.min(b) - side).max(pocket.lo[k]) > TOUCH
            });
            if hit {
                out.insert(format!("{}: its cutout runs into a hole in {}", pocket.hardware, pocket.board));
            }
        }
    }
    // Two pieces of hardware in the same place. A module's own ledges touch its own hole.
    for (i, a) in pockets.iter().enumerate() {
        for b in pockets[i + 1..].iter().filter(|b| b.board == a.board && b.hardware != a.hardware) {
            if (0..3).all(|k| a.hi[k].min(b.hi[k]) - a.lo[k].max(b.lo[k]) > TOUCH) {
                out.insert(format!("{}: its cutout runs into the one for {}", a.hardware, b.hardware));
            }
        }
    }
    out.into_iter().collect()
}

/// Put the newest version of `piece` into the design as a linked part, on top of the selected board (at its centre) or
/// at the origin. Refused inside a hardware design itself.
pub fn insert(app: &mut crate::SolveApp, piece: &Designed) -> Result<String, String> {
    crate::ledger_hand::as_one_step(app, "Add hardware", |app| insert_inner(app, piece))
}

/// A cutter's body among a placed piece's: `cut pocket 1`, or `cut pocket 1 (2)` where the name was taken.
fn is_cutter(body: &str, cutters: &[Cutter]) -> bool {
    let plain = body.rsplit_once(" (").filter(|(_, n)| n.trim_end_matches(')').parse::<u32>().is_ok()).map(|(base, _)| base);
    cutters.iter().any(|cutter| cutter.name == body || Some(cutter.name.as_str()) == plain)
}

/// Take the cutters' bodies out of the product (owner, 2026-12-29): they are only the shape of the hole, which Calc Holes
/// works out from the hardware's own file and draws itself. Hardware that is nothing but its cutters keeps them, or there
/// would be nothing left to see or move.
pub fn take_cutters_out(app: &mut crate::SolveApp) {
    let placed = placed(&mut app.session);
    if placed.is_empty() {
        return;
    }
    let designed = list();
    let mut out: Vec<String> = Vec::new();
    for piece in &placed {
        let Some(cutters) = designed.iter().find(|d| d.id == piece.id).and_then(|d| d.cutters_of(piece.version)) else { continue };
        let found: Vec<&String> = piece.bodies.iter().filter(|body| is_cutter(body, cutters)).collect();
        if found.len() < piece.bodies.len() {
            out.extend(found.into_iter().cloned());
        }
    }
    if !out.is_empty() {
        let _ = app.session.execute("solid.remove", &json!({ "bodies": out }));
    }
}

fn insert_inner(app: &mut crate::SolveApp, piece: &Designed) -> Result<String, String> {
    if crate::ledger_save::tab_name(&app.session).starts_with("HW-") {
        return Err("this tab is a hardware design - add hardware to a product".to_owned());
    }
    let folder = crate::ledger_boards::file().parent().map(std::path::Path::to_path_buf).unwrap_or_default();
    let path = folder.join(piece.file.replace('/', std::path::MAIN_SEPARATOR_STR));
    if !path.is_file() {
        return Err(format!("{} v{}: its file is not on this PC yet ({})", piece.name, piece.version, path.display()));
    }
    let chosen = crate::ledger_resize::selected(app);
    let at = app
        .session
        .execute("inspect.measure", &json!({}))
        .ok()
        .map(|measured| crate::ledger_cams::boxes(&measured))
        .and_then(|bodies| bodies.into_iter().find(|b| chosen.contains(&b.name) && !b.is_marker() && !crate::ledger_cams::stays_solid(&b.name)))
        .map_or([0.0, 0.0, 0.0], |board| [(board.lo[0] + board.hi[0]) / 2.0, (board.lo[1] + board.hi[1]) / 2.0, board.hi[2]]);
    // A name of its own, so a second one in the tree and in Calc Holes' messages is told apart: "Clamp v1 (2)".
    let base = format!("{} v{}", piece.name, piece.version);
    let taken: Vec<String> = app
        .session
        .execute("component.list", &json!({ "compact": true }))
        .ok()
        .and_then(|list| list.get("components").and_then(Value::as_array).cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|c| c.get("name").and_then(Value::as_str).map(str::to_owned))
        .collect();
    let name = (1..).map(|n| if n == 1 { base.clone() } else { format!("{base} ({n})") }).find(|name| !taken.contains(name)).unwrap_or(base);
    app.run("component.insert_design", json!({ "path": path.to_string_lossy(), "name": name, "translate": at }))?;
    take_cutters_out(app);
    // The board it was set on stays unselected: a selection narrows Calc Holes to the boards picked.
    let _ = app.run("select.clear", json!({}));
    refresh(app);
    Ok(format!("added {name} - move and turn it into place, then press Calc Holes"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board(name: &str, lo: [f64; 3], hi: [f64; 3]) -> Box3 {
        Box3 { name: name.into(), lo, hi }
    }

    /// Stage 0's test product: a 3/4" top, a 3/4" front rail standing under its front edge, a 1/2" back.
    fn product() -> Vec<Box3> {
        vec![
            board("top", [0.0, 0.0, 0.0], [600.0, 400.0, 19.0]),
            board("front rail", [0.0, -19.0, -300.0], [600.0, 0.0, 0.0]),
            board("back", [0.0, 400.0, -300.0], [600.0, 412.7, 0.0]),
        ]
    }

    fn clamp(version: u32, diameter: f64) -> Designed {
        let cut = |name: &str, x: f64| Cutter { name: name.into(), diameter, from: [x, 10.0, -12.0], to: [x, 10.0, 0.0], across: None };
        Designed {
            id: 8,
            name: "Test clamp".into(),
            version,
            file: format!("hardware/HW-8-v{version}.solidcraft"),
            cutters: vec![cut("cut 1", 10.0), cut("cut 2", 30.0)],
            history: BTreeMap::new(),
        }
    }

    fn at(translate: [f64; 3]) -> [[f64; 4]; 4] {
        [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [translate[0], translate[1], translate[2], 1.0]]
    }

    #[test]
    fn a_linked_file_names_its_hardware_and_version() {
        assert_eq!(version_of(r"D:\Ledger\data\hardware\HW-8-v2.solidcraft"), Some((8, 2)));
        assert_eq!(version_of("hardware/HW-12-v10.solidcraft"), Some((12, 10)));
        assert_eq!(version_of("clamp.solidcraft"), None);
    }

    #[test]
    fn hardware_json_gives_every_versions_cuts() {
        let text = r#"{"format":"ledger-hardware/1","hardware":[
            {"id":8,"name":"Test clamp","kind":"other","design":{"version":2,"file":"hardware/HW-8-v2.solidcraft",
             "cutters":[{"name":"cut 1","diameter":8.0,"from":[10,10,-12],"to":[10,10,0]}],
             "history":{"1":[{"name":"cut 1","diameter":5.0,"from":[10,10,-12],"to":[10,10,0]}]}}},
            {"id":2,"name":"Cam","kind":"cam","design":null}]}"#;
        let list = parse(text);
        assert_eq!(list.len(), 1, "a row without a design is not designed hardware");
        assert_eq!(list[0].cutters_of(2).unwrap()[0].diameter, 8.0);
        assert_eq!(list[0].cutters_of(1).unwrap()[0].diameter, 5.0, "a product holding v1 drills v1's holes");
        assert_eq!(list[0].cutters_of(3), None);
    }

    #[test]
    fn placements_are_the_components_linked_to_a_version() {
        let links = json!({"links": [
            {"component": 4, "file": "D:\\Ledger\\data\\hardware\\HW-8-v1.solidcraft", "name": "Test clamp v1"},
            {"component": 9, "file": "D:\\elsewhere\\chair.solidcraft", "name": "Chair"}]});
        let list = json!({"components": [
            {"id": 0, "name": "desk", "bodies": ["top"], "occurrences": []},
            {"id": 4, "name": "Test clamp v1", "bodies": ["Clamp", "cut 1", "cut 2"],
             "occurrences": [{"name": "Test clamp v1:1", "transform": at([100.0, 100.0, 19.0])}]},
            {"id": 9, "name": "Chair", "bodies": ["seat"], "occurrences": [{"name": "Chair:1", "transform": at([0.0; 3])}]}]});
        let placed = placed_in(&links, &list);
        assert_eq!(placed.len(), 1);
        assert_eq!((placed[0].id, placed[0].version), (8, 1));
        assert_eq!(placed[0].bodies, ["Clamp", "cut 1", "cut 2"]);
    }

    /// Placement A of stage 0: on the top, its cutters 12 mm down into the 19 mm top.
    #[test]
    fn a_cutter_drills_the_board_it_points_into() {
        let piece = clamp(1, 5.0);
        let t = at([100.0, 100.0, 19.0]);
        let near = apply(&t, piece.cutters[0].to);
        let far = apply(&t, piece.cutters[0].from);
        let found = cuts(near, far, &product());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].board, "top");
        assert_eq!(found[0].mouth, [110.0, 110.0, 19.0]);
        assert_eq!(found[0].dir, [0.0, 0.0, -1.0]);
        assert_eq!(found[0].depth, 12.0);
    }

    /// Turned a quarter about z (stage 0's rotation): the cutters follow the turn.
    #[test]
    fn a_turned_piece_drills_where_its_cutters_now_are() {
        let piece = clamp(1, 5.0);
        let t = [[0.0, 1.0, 0.0, 0.0], [-1.0, 0.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [120.0, 100.0, 19.0, 1.0]];
        let mouths: Vec<[f64; 3]> = piece.cutters.iter().map(|c| cuts(apply(&t, c.to), apply(&t, c.from), &product())[0].mouth).collect();
        assert_eq!(mouths, [[110.0, 110.0, 19.0], [110.0, 130.0, 19.0]]);
    }

    /// The pop-up electrical module (owner, 2026-12-29): 9-3/4 x 4-5/16 in right through, and a ledge 13.6 mm long and
    /// 0.35 in deep outside each short end.
    fn module() -> Designed {
        let cut = |name: &str, x: f64, long: f64, deep: f64| Cutter {
            name: name.into(),
            diameter: 0.0,
            from: [x, 0.0, -deep],
            to: [x, 0.0, 5.0],
            across: Some([long, 109.5375]),
        };
        let end = (247.65 + 13.6) / 2.0;
        Designed {
            id: 20,
            name: "Pop-up".into(),
            version: 1,
            file: "hardware/HW-20-v1.solidcraft".into(),
            cutters: vec![cut("cut pocket 1", 0.0, 247.65, 60.0), cut("cut pocket 2", -end, 13.6, 8.89), cut("cut pocket 3", end, 13.6, 8.89)],
            history: BTreeMap::new(),
        }
    }

    /// A grommet (owner, 2026-12-29): a round 2.3886 in hole right through the top, whichever way its notch is turned.
    #[test]
    fn a_grommet_cuts_a_round_hole_through_its_own_board() {
        let desk = [board("top", [0.0, 0.0, 736.6], [1500.0, 750.0, 762.0]), board("leg", [700.0, 100.0, 0.0], [719.0, 700.0, 736.6])];
        let panels = crate::ledger_cams::panels_from(&desk, None);
        let dia = 60.6704;
        let mut grommet = module();
        grommet.cutters =
            vec![Cutter { name: "cut round pocket 1".into(), diameter: dia, from: [0.0, 0.0, -60.0], to: [0.0, 0.0, 5.0], across: Some([dia, dia]) }];
        let (s, c) = 0.6_f64.sin_cos();
        for t in [at([700.0, 600.0, 762.0]), [[c, s, 0.0, 0.0], [-s, c, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [700.0, 600.0, 762.0, 1.0]]] {
            let piece = Placed { occurrence: "Grommet:1".into(), id: 20, version: 1, bodies: Vec::new(), transform: t };
            let (found, problems) = pockets(std::slice::from_ref(&piece), std::slice::from_ref(&grommet), &desk, &panels);
            assert!(problems.is_empty() && found.len() == 1, "{problems:?}");
            let p = &found[0];
            assert!(p.round && p.through && p.board == "top" && (p.depth - 25.4).abs() < 1e-9);
            assert!((p.sides[0] - dia).abs() < 1e-9 && (p.lo[0] - (700.0 - dia / 2.0)).abs() < 1e-9 && (p.hi[1] - (600.0 + dia / 2.0)).abs() < 1e-9);
            // Not drilled a second time as a plain round hole.
            assert!(holes(&[piece], std::slice::from_ref(&grommet), &desk, &panels).0.is_empty());
        }
    }

    /// Added with no board picked it stands at zero, where the engine lists no transform: it was not seen, and got no holes.
    #[test]
    fn hardware_at_zero_is_still_seen() {
        let links = json!({ "links": [{ "component": 7, "path": "../hardware/HW-24-v1.solidcraft" }] });
        let list = json!({ "components": [{ "id": 7, "bodies": ["Grommet Ring"], "occurrences": [{ "name": "Grommet v1:1" }] }] });
        let found = placed_in(&links, &list);
        assert_eq!((found.len(), found[0].id, found[0].transform), (1, 24, IDENTITY));
    }

    #[test]
    fn only_the_cutters_bodies_are_taken_out() {
        let cutters = module().cutters;
        assert!(is_cutter("cut pocket 1", &cutters) && is_cutter("cut pocket 2 (3)", &cutters));
        assert!(!is_cutter("Module Plate", &cutters) && !is_cutter("Outlet 1 slot 1", &cutters) && !is_cutter("cut pocket 9", &cutters));
    }

    #[test]
    fn a_module_cuts_its_hole_and_its_ledges_in_the_board_it_is_in() {
        // A leg stands right under it: the module's hole is in the top alone.
        let desk = [board("top", [0.0, 0.0, 736.6], [1500.0, 750.0, 762.0]), board("leg", [700.0, 100.0, 0.0], [719.0, 700.0, 736.6])];
        let panels = crate::ledger_cams::panels_from(&desk, None);
        let place = |t: [[f64; 4]; 4]| Placed { occurrence: "Pop-up:1".into(), id: 20, version: 1, bodies: Vec::new(), transform: t };
        let near = |a: [f64; 3], b: [f64; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-6);
        let (found, problems) = pockets(&[place(at([700.0, 600.0, 762.0]))], &[module()], &desk, &panels);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(found.iter().map(|p| (p.board.as_str(), p.through)).collect::<Vec<_>>(), [("top", true), ("top", false), ("top", false)]);
        assert!(near(found[0].lo, [576.175, 545.23125, 736.6]) && near(found[0].hi, [823.825, 654.76875, 762.0]), "{:?}", found[0]);
        assert!(near(found[1].lo, [562.575, 545.23125, 753.11]) && near(found[1].hi, [576.175, 654.76875, 762.0]), "{:?}", found[1]);
        assert!((found[2].depth - 8.89).abs() < 1e-9 && (found[2].lo[0] - 823.825).abs() < 1e-6);
        // Turned a quarter: its long side runs front to back.
        let turned = [[0.0, 1.0, 0.0, 0.0], [-1.0, 0.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [300.0, 400.0, 762.0, 1.0]];
        let (found, _) = pockets(&[place(turned)], &[module()], &desk, &panels);
        assert!((found[0].hi[1] - found[0].lo[1] - 247.65).abs() < 1e-6 && (found[0].hi[0] - found[0].lo[0] - 109.5375).abs() < 1e-6);
        // Not square to the board, too near its edge, off it: said, never cut.
        let (s, c) = 0.3_f64.sin_cos();
        let askew = [[c, s, 0.0, 0.0], [-s, c, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [700.0, 400.0, 762.0, 1.0]];
        for (t, why) in [(askew, "quarter turns"), (at([700.0, 700.0, 762.0]), "from the edge"), (at([700.0, 400.0, 900.0]), "not on a board")] {
            let (_, problems) = pockets(&[place(t)], &[module()], &desk, &panels);
            assert!(problems.iter().any(|p| p.contains(why)), "{why}: {problems:?}");
        }
        // Moved by its bodies alone, the component's own transform left behind: the cut goes with the bodies, turned or not,
        // and a part moved by itself is refused.
        let native = [
            board("Plate", [-143.0, -61.0, 0.0], [143.0, 61.0, 2.0]),
            board("cut pocket 2", [-137.425, -54.76875, -8.89], [-123.825, 54.76875, 0.0]),
        ];
        let piece = Placed {
            occurrence: "Pop-up:1".into(),
            id: 20,
            version: 1,
            bodies: vec!["Plate".into(), "cut pocket 2 (2)".into()],
            transform: at([700.0, 400.0, 762.0]),
        };
        let moved = [
            board("Plate", [657.0, 539.0, 762.0], [943.0, 661.0, 764.0]),
            board("cut pocket 2 (2)", [662.575, 545.23125, 753.11], [676.175, 654.76875, 762.0]),
        ];
        assert!(near(stands(&piece, &native, &moved).map(|t| [t[3][0], t[3][1], t[3][2]]).unwrap(), [800.0, 600.0, 762.0]));
        let quarter = [
            board("Plate", [739.0, 457.0, 762.0], [861.0, 743.0, 764.0]),
            board("cut pocket 2 (2)", [745.23125, 462.575, 753.11], [854.76875, 476.175, 762.0]),
        ];
        let t = stands(&piece, &native, &quarter).unwrap();
        assert!(near([t[3][0], t[3][1], t[3][2]], [800.0, 600.0, 762.0]) && t[0][0].abs() < 1e-9 && t[2][2] > 0.9, "{t:?}");
        let apart = [moved[0].clone(), board("cut pocket 2 (2)", [562.575, 345.23125, 753.11], [576.175, 454.76875, 762.0])];
        assert!(stands(&piece, &native, &apart).is_none());
        // A cam's housing in the way is named.
        let (found, _) = pockets(&[place(at([700.0, 600.0, 762.0]))], &[module()], &desk, &panels);
        let bore =
            |x: f64| crate::ledger_cams::bore_at(&panels[0], ledger_holes::HoleKind::CamCup, [x, 600.0, 736.6], [0.0, 0.0, 1.0], 15.0, 12.5, 0);
        assert_eq!(clashes(&found, &[bore(700.0)]).len(), 1);
        assert!(clashes(&found, &[bore(500.0)]).is_empty());
    }

    /// A cutter that starts inside the board (the hardware sunk a little) still opens on the board's face.
    #[test]
    fn a_hole_opens_on_the_face_even_when_the_cutter_starts_inside() {
        let found = cuts([50.0, 50.0, 17.0], [50.0, 50.0, 5.0], &product());
        assert_eq!(found[0].mouth, [50.0, 50.0, 19.0]);
        assert_eq!(found[0].depth, 14.0);
    }

    #[test]
    fn a_piece_off_the_boards_or_on_a_half_inch_one_drills_nothing_and_says_why() {
        let designed = [clamp(1, 5.0)];
        let place = |translate: [f64; 3], name: &str| Placed {
            occurrence: name.into(),
            id: 8,
            version: 1,
            bodies: vec!["Clamp".into(), "cut 1".into(), "cut 2".into()],
            transform: at(translate),
        };
        // Off in the air (placement D), and on the 1/2" back's top edge (placement C).
        let (bores, problems) =
            holes(&[place([700.0, 0.0, 100.0], "Clamp D:1"), place([200.0, 396.35, 0.0], "Clamp C:1")], &designed, &product(), &[]);
        assert!(bores.is_empty());
        assert!(problems.iter().any(|p| p.starts_with("Clamp D:1 cut 1: touches no board")), "{problems:?}");
        assert!(problems.iter().any(|p| p.contains("back is 1/2\" board")), "{problems:?}");
        // A version Ledger has no cuts for is said, not guessed.
        let (_, problems) = holes(&[Placed { version: 4, ..place([100.0, 100.0, 19.0], "Clamp A:1") }], &designed, &product(), &[]);
        assert_eq!(problems, ["Clamp A:1: Ledger has no cuts for version 4 of this hardware"]);
    }
}
