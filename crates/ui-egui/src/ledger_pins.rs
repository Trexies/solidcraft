//! Calc Pins: adjustable shelves, held on shelf pins instead of cams (owner, 2026-12-21).
//!
//! The original program (Dianhui) has this as a shelf's joint type, `活动` "adjustable": the shelf itself is never
//! drilled, it is cut a little short so it drops in between its two sides (`BACKLASH`, 0.5 mm an end), and the sides
//! get the pin holes just under it. The shop's rule adds the column: from each pin, a straight line of holes up and down
//! the side at an even pitch, stopping an inch (by default) short of the boards above and below, so the shelf can be
//! moved.
//!
//! The button is its own, beside Calc Camlocks, because cams and pins are different work (the owner): Calc Pins makes
//! the selected shelves adjustable (and redoes the ones already adjustable), Clear Pins puts them back. Calc Camlocks
//! leaves an adjustable shelf out of its joints, so it never cams one, and leaves the pins alone.
//!
//! Every number comes from Ledger's Hardware tab, the `shelf pin` row: the hole's diameter and depth, and in its layout
//! the shelf's clearance at each end, the column's pitch, how far short of the boards above and below it stops, how far
//! in from the shelf's front and back the pins go, and how far under the shelf the pin's centre is.
//!
//! The pins are fittings like a cam: each is a `pin N` body in Hardware › Shelf pins, with its record (its own hole and
//! its column's) under `shop.ledger.fittings`, so Calc Holes drills them and the machine list carries them.

use std::collections::BTreeSet;

use ledger_holes::{Face, Hole, HoleKind, Panel};
use serde_json::{Value, json};

use crate::ledger_cams::Box3;

/// Where the names of the adjustable shelves are kept, under `shop.ledger`.
pub const KEY: &str = "adjustable_shelves";

/// Where the names of the shelves held on locking connectors are kept (a part of [`KEY`]'s list).
pub const LOCK_KEY: &str = "locking_shelves";

/// Which hardware holds a shelf: the adjustable pin, or the locking connector (owner, 2026-12-21).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Adjustable,
    Locking,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Kind::Adjustable => "adjustable pins",
            Kind::Locking => "locking connectors",
        }
    }
}

/// What a locking connector's body name starts with (before `pin `, so every pin pass takes it along).
pub const LOCK_PREFIX: &str = "pin lock ";

/// What a fitting record of a pin's key starts with.
const PIN_KEY: &str = "pins|";

/// How far a shelf's end may stand off a side and still be carried by it, in mm.
const REACH: f64 = 3.0;
/// How much a side must share with a shelf's end (across the depth) to carry it, in mm.
const SHARE: f64 = 1.0;
/// A change of a shelf's end smaller than this is not made, in mm.
const NUDGE: f64 = 0.01;
/// Two holes of one column closer than this (wall to wall), in mm, are one too many: the later is left out.
const APART: f64 = 2.0;

/// The shop's shelf pin, from Ledger's Hardware tab (the defaults are Dianhui's and the owner's).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PinSettings {
    /// The hole's diameter, mm.
    pub dia: f64,
    /// The hole's depth into the side, mm.
    pub depth: f64,
    /// How much shorter the shelf is at each end than the gap it sits in, mm.
    pub clearance: f64,
    /// The column's pitch, mm.
    pub pitch: f64,
    /// The safety space at the bottom and top of a bay, where no hole goes: the first hole is this far above the board
    /// under the shelf, the last no nearer than this to the board over it (to the hole's centre), mm.
    pub margin: f64,
    /// How far in from the shelf's front and back edges the pins go, mm.
    pub inset: f64,
    /// How far under the shelf's underside the pin's centre is, mm.
    pub below: f64,
    /// The locking connector's cup: its bore in the shelf's underside, mm.
    pub lock_bore_dia: f64,
    pub lock_bore_depth: f64,
    /// The connector's screw hole in the side (the same column as the pins), mm.
    pub lock_screw_dia: f64,
    pub lock_screw_depth: f64,
    /// How far in from the shelf's end the cup's centre is, mm (10 with a 20 bore: the cut opens through the end).
    pub lock_from_end: f64,
    /// How high above the shelf's underside the screw's centre is, mm.
    pub lock_above: f64,
}

impl Default for PinSettings {
    fn default() -> Self {
        PinSettings {
            dia: 5.0,
            depth: 12.0,
            clearance: 1.0,
            pitch: 32.0,
            margin: 50.8,
            inset: 50.8,
            below: 2.5,
            lock_bore_dia: 20.0,
            lock_bore_depth: 12.0,
            lock_screw_dia: 5.0,
            lock_screw_depth: 12.0,
            lock_from_end: 10.0,
            lock_above: 5.0,
        }
    }
}

/// The two sides that carry a shelf: along `span` (0 = X, 1 = Y) the shelf runs from one to the other.
#[derive(Debug, Clone, PartialEq)]
pub struct Carried {
    pub shelf: String,
    pub span: usize,
    /// The low end's side and the plane of its face the shelf meets; then the high end's.
    pub ends: [(String, f64); 2],
    /// Held on locking connectors, not adjustable pins.
    pub lock: bool,
}

fn size(b: &Box3, axis: usize) -> f64 {
    b.hi[axis] - b.lo[axis]
}

fn overlap(a: (f64, f64), b: (f64, f64)) -> f64 {
    a.1.min(b.1) - a.0.max(b.0)
}

/// A board lying flat: thinnest up and down, and board-thin.
pub(crate) fn lies_flat(b: &Box3) -> bool {
    let t = size(b, 2);
    t > 0.0 && t <= 40.0 && t < size(b, 0) && t < size(b, 1)
}

/// The two sides a flat shelf sits between, or why there are not two.
pub(crate) fn carriers(shelf: &Box3, boards: &[Box3]) -> Result<Carried, String> {
    if !lies_flat(shelf) {
        return Err(format!("{} does not lie flat", shelf.name));
    }
    // The longer way across first: a shelf spans its width, not its depth.
    let order = if size(shelf, 0) >= size(shelf, 1) { [0, 1] } else { [1, 0] };
    for span in order {
        let depth = 1 - span;
        let stands_by = |b: &&Box3| {
            b.name != shelf.name
                && size(b, span) <= size(b, depth).min(size(b, 2))
                && overlap((b.lo[depth], b.hi[depth]), (shelf.lo[depth], shelf.hi[depth])) > SHARE
                && b.lo[2] <= shelf.lo[2] + 0.5
                && b.hi[2] >= shelf.hi[2] - 0.5
        };
        let low = boards
            .iter()
            .filter(stands_by)
            .filter(|b| b.hi[span] <= shelf.lo[span] + 0.6 && b.hi[span] >= shelf.lo[span] - REACH)
            .min_by(|a, b| (shelf.lo[span] - a.hi[span]).abs().total_cmp(&(shelf.lo[span] - b.hi[span]).abs()));
        let high = boards
            .iter()
            .filter(stands_by)
            .filter(|b| b.lo[span] >= shelf.hi[span] - 0.6 && b.lo[span] <= shelf.hi[span] + REACH)
            .min_by(|a, b| (a.lo[span] - shelf.hi[span]).abs().total_cmp(&(b.lo[span] - shelf.hi[span]).abs()));
        if let (Some(low), Some(high)) = (low, high) {
            return Ok(Carried {
                shelf: shelf.name.clone(),
                span,
                ends: [(low.name.clone(), low.hi[span]), (high.name.clone(), high.lo[span])],
                lock: false,
            });
        }
    }
    Err(format!("{} has no side standing at both of its ends", shelf.name))
}

/// One end of a shelf to move: the body, a point on that end's face, and how far (positive: outward, it grows).
#[derive(Debug, Clone, PartialEq)]
pub struct EndMove {
    pub body: String,
    pub at: [f64; 3],
    pub distance: f64,
}

/// What brings a shelf's two ends to `clearance` short of its sides (0 puts it back against them).
pub(crate) fn end_moves(shelf: &Box3, carried: &Carried, clearance: f64) -> Vec<EndMove> {
    let span = carried.span;
    let mut out = Vec::new();
    let mid = |axis: usize| (shelf.lo[axis] + shelf.hi[axis]) / 2.0;
    // The low end's face is at `lo`, its side's face below it; the high end's at `hi`, its side's above.
    let low_gap = shelf.lo[span] - carried.ends[0].1;
    let high_gap = carried.ends[1].1 - shelf.hi[span];
    for (gap, plane) in [(low_gap, shelf.lo[span]), (high_gap, shelf.hi[span])] {
        let distance = gap - clearance;
        if distance.abs() > NUDGE {
            let mut at = [mid(0), mid(1), mid(2)];
            at[span] = plane;
            out.push(EndMove { body: shelf.name.clone(), at, distance });
        }
    }
    out
}

/// Whether a shelf's ends came out `clearance` short of its sides and nothing else of it changed.
pub(crate) fn cut_right(was: &Box3, now: &Box3, carried: &Carried, clearance: f64) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() < 0.05;
    near(now.lo[carried.span] - carried.ends[0].1, clearance)
        && near(carried.ends[1].1 - now.hi[carried.span], clearance)
        && (0..3).filter(|k| *k != carried.span).all(|k| near(was.lo[k], now.lo[k]) && near(was.hi[k], now.hi[k]))
}

/// One pin: the side it goes in, where its hole's mouth is and which way the drill goes, and its column's holes.
#[derive(Debug, Clone, PartialEq)]
pub struct PinSpot {
    pub shelf: String,
    pub side: String,
    /// Which of the shelf's four pins: `low|front`, `high|back` ...
    pub which: String,
    pub mouth: [f64; 3],
    pub dir: [f64; 3],
    /// The column's other holes (mouths), up and down from the pin.
    pub column: Vec<[f64; 3]>,
    /// How far the shelf moves up (+) or down to sit on its pins: they are on the column's holes, not where the shelf
    /// was drawn.
    pub shift: f64,
    /// A locking connector's screw hole, not an adjustable pin's.
    pub lock: bool,
    /// How far under the shelf's underside the hole's centre is (negative: above it, a connector's screw).
    pub below: f64,
}

/// The bay a shelf's columns run in: from the fixed board under it to the fixed board over it (the bookcase's bottom and
/// top, or a fixed shelf), or the side's own ends where there is none.
fn column_range(shelf: &Box3, carried: &Carried, side: &Box3, boards: &[Box3], movable: &BTreeSet<String>) -> (f64, f64) {
    let span = carried.span;
    let depth = 1 - span;
    let bay = (carried.ends[0].1, carried.ends[1].1);
    let across = |b: &Box3| {
        lies_flat(b)
            && !movable.contains(&b.name)
            && overlap((b.lo[span], b.hi[span]), bay) > SHARE
            && overlap((b.lo[depth], b.hi[depth]), (shelf.lo[depth], shelf.hi[depth])) > SHARE
    };
    let lower = boards.iter().filter(|b| across(b) && b.hi[2] <= shelf.lo[2] + 0.5).map(|b| b.hi[2]).fold(side.lo[2], f64::max);
    let upper = boards.iter().filter(|b| across(b) && b.lo[2] >= shelf.hi[2] - 0.5).map(|b| b.lo[2]).fold(side.hi[2], f64::min);
    (lower, upper)
}

/// The column's holes (heights) in a bay from `lower` to `upper` (owner, 2026-12-21): nothing in the safety space at
/// the bottom and the top, the first hole right at the end of the bottom one, then one every `pitch` up to where the top
/// one starts.
pub(crate) fn column_heights(lower: f64, upper: f64, settings: &PinSettings) -> Vec<f64> {
    let first = lower + settings.margin;
    let last = upper - settings.margin;
    if settings.pitch <= 0.0 || last < first - 1e-6 {
        return if last >= first - 1e-6 { vec![first] } else { Vec::new() };
    }
    let n = ((last - first) / settings.pitch + 1e-6).floor() as i64;
    (0..=n).map(|k| first + k as f64 * settings.pitch).collect()
}

/// Every pin of every adjustable shelf and its columns, and the shelves that cannot be pinned (their bay has no room
/// for a hole). The pins go in the column holes nearest where the shelf was drawn, and the shelf moves onto them.
pub(crate) fn pin_spots(shelves: &[Carried], boards: &[Box3], settings: &PinSettings) -> (Vec<PinSpot>, Vec<String>) {
    let movable: BTreeSet<String> = shelves.iter().map(|c| c.shelf.clone()).collect();
    let find = |name: &str| boards.iter().find(|b| b.name == name);
    let mut spots: Vec<PinSpot> = Vec::new();
    let mut refused = Vec::new();
    for carried in shelves {
        let Some(shelf) = find(&carried.shelf) else { continue };
        let span = carried.span;
        let depth = 1 - span;
        let (d0, d1) = (shelf.lo[depth], shelf.hi[depth]);
        let across = if d1 - d0 >= 2.0 * settings.inset + settings.dia {
            [(d0 + settings.inset, "front"), (d1 - settings.inset, "back")]
        } else {
            [(d0 + (d1 - d0) / 4.0, "front"), (d1 - (d1 - d0) / 4.0, "back")]
        };
        // One bay for both sides, so the shelf sits level: the higher of their floors and the lower of their ceilings.
        let mut range = (f64::NEG_INFINITY, f64::INFINITY);
        for (side_name, _) in &carried.ends {
            if let Some(side) = find(side_name) {
                let (lo, hi) = column_range(shelf, carried, side, boards, &movable);
                range = (range.0.max(lo), range.1.min(hi));
            }
        }
        let heights = column_heights(range.0, range.1, settings);
        let thick = shelf.hi[2] - shelf.lo[2];
        // A connector's screw is above the shelf's underside, a pin under it: the same holes, the shelf higher or lower.
        let below = if carried.lock { -settings.lock_above } else { settings.below };
        // A hole the shelf fits on (under the bay's ceiling), nearest where it was drawn.
        let want = shelf.lo[2] - below;
        let Some(z) = heights
            .iter()
            .copied()
            .filter(|z| z + below + thick <= range.1 + 1e-6 && z + below >= range.0 - 1e-6)
            .min_by(|a, b| (a - want).abs().total_cmp(&(b - want).abs()))
        else {
            refused.push(format!("{} has no room for a hole between its safety spaces", carried.shelf));
            continue;
        };
        let shift = z - want;
        for (end, (side_name, plane)) in carried.ends.iter().enumerate() {
            let mut dir = [0.0; 3];
            dir[span] = if end == 0 { -1.0 } else { 1.0 };
            for (d, word) in across {
                let mut mouth = [0.0; 3];
                mouth[span] = *plane;
                mouth[depth] = d;
                mouth[2] = z;
                let column = heights
                    .iter()
                    .filter(|h| (*h - z).abs() > 1e-6)
                    .map(|h| {
                        let mut hole = mouth;
                        hole[2] = *h;
                        hole
                    })
                    .collect();
                spots.push(PinSpot {
                    shelf: carried.shelf.clone(),
                    side: side_name.clone(),
                    which: format!("{}|{word}", if end == 0 { "low" } else { "high" }),
                    mouth,
                    dir,
                    column,
                    shift,
                    lock: carried.lock,
                    below,
                });
            }
        }
    }
    // One line, one set of holes: the pins' own first, then each column hole not already there (shelves sharing a bay
    // share its holes).
    let near = |a: [f64; 3], b: [f64; 3]| {
        let d = ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
        d < settings.dia + APART
    };
    let mut placed: Vec<(String, [f64; 3])> = spots.iter().map(|s| (s.side.clone(), s.mouth)).collect();
    for spot in &mut spots {
        let mut kept = Vec::new();
        for hole in std::mem::take(&mut spot.column) {
            if placed.iter().any(|(side, at)| *side == spot.side && near(*at, hole)) {
                continue;
            }
            placed.push((spot.side.clone(), hole));
            kept.push(hole);
        }
        spot.column = kept;
    }
    (spots, refused)
}

/// A hole at `mouth` in `panel`'s face, as the engine would write it.
fn hole_in(panel: &Panel, mouth: [f64; 3], (dia, depth): (f64, f64), station: u32, kind: HoleKind) -> Hole {
    let local = panel.frame.to_local(mouth);
    let (face, at) = if local[2] >= 0.0 { (Face::Front, [local[0], local[1], panel.thickness]) } else { (Face::Back, [local[0], -local[1], 0.0]) };
    Hole { part_id: panel.id, station, kind, face, at, dia, depth }
}

/// The names of the adjustable shelves the design keeps.
pub fn adjustable(app: &mut crate::SolveApp) -> BTreeSet<String> {
    crate::ledger_boards::ledger_meta(app)
        .get(KEY)
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default()
}

/// The names of the shelves on locking connectors.
pub fn locking(app: &mut crate::SolveApp) -> BTreeSet<String> {
    crate::ledger_boards::ledger_meta(app)
        .get(LOCK_KEY)
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default()
}

/// The names of the adjustable shelves, read without a mutable app (Calc Camlocks' engine run).
pub fn adjustable_in(app: &crate::SolveApp) -> BTreeSet<String> {
    serde_json::to_value(&app.session.doc.metadata)
        .ok()
        .and_then(|meta| meta.get("shop.ledger")?.get(KEY)?.as_array().cloned())
        .map(|list| list.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default()
}

fn measure(app: &mut crate::SolveApp) -> Vec<Box3> {
    match app.session.execute("inspect.measure", &json!({})) {
        Ok(measured) => crate::ledger_cams::boxes(&measured),
        Err(_) => Vec::new(),
    }
}

/// The boards of the drawing: not hardware this tab drew, not designed hardware.
fn boards_of(bodies: &[Box3]) -> Vec<Box3> {
    bodies.iter().filter(|b| !b.is_marker() && !crate::ledger_designed::is_hardware_body(&b.name)).cloned().collect()
}

/// Take away pins (bodies and records): every one, or those of `shelves`.
fn remove_pins(app: &mut crate::SolveApp, shelves: Option<&BTreeSet<String>>) -> usize {
    let mut records = crate::ledger_hand::load(app);
    let gone: Vec<String> = records
        .iter()
        .filter(|(name, f)| {
            name.starts_with("pin ")
                && shelves.is_none_or(|set| f.key.strip_prefix(PIN_KEY).and_then(|k| k.split('|').next()).is_some_and(|s| set.contains(s)))
        })
        .map(|(name, _)| name.clone())
        .collect();
    let mut bodies: Vec<String> = gone.clone();
    if shelves.is_none() {
        // Pins with no record (drawn by an older build, or the record lost) go too.
        bodies.extend(measure(app).into_iter().map(|b| b.name).filter(|n| n.starts_with("pin ") && !gone.contains(n)));
    }
    let present: BTreeSet<String> = measure(app).into_iter().map(|b| b.name).collect();
    let bodies: Vec<String> = bodies.into_iter().filter(|n| present.contains(n)).collect();
    if !bodies.is_empty() {
        let _ = app.session.execute("solid.remove", &json!({ "bodies": bodies }));
    }
    for name in &gone {
        records.remove(name);
    }
    crate::ledger_hand::save(app, &records);
    gone.len().max(bodies.len())
}

/// Every cam and dowel on a shelf held on pins taken off (owner, 2026-12-22: a pinned shelf never gets cams or dowels,
/// whatever pass ran - Calc Camlocks, one kept by hand, a re-skin). Answers how many.
pub fn purge_shelf_hardware(app: &mut crate::SolveApp) -> usize {
    let shelves = adjustable(app);
    if shelves.is_empty() {
        return 0;
    }
    remove_cams_on(app, &shelves)
}

/// Cams and dowels that join an adjustable shelf: an adjustable shelf is never cammed. Answers how many were taken off.
fn remove_cams_on(app: &mut crate::SolveApp, shelves: &BTreeSet<String>) -> usize {
    let mut records = crate::ledger_hand::load(app);
    let gone: Vec<String> = records
        .iter()
        .filter(|(_, f)| {
            f.bores.iter().any(|b| shelves.contains(&b.board))
                && f.bores.iter().any(|b| {
                    matches!(
                        b.kind,
                        HoleKind::EdgeBolt | HoleKind::CamCup | HoleKind::MatePreHole | HoleKind::DowelEdge | HoleKind::DowelMateHole
                    )
                })
        })
        .map(|(name, _)| name.clone())
        .collect();
    if gone.is_empty() {
        return 0;
    }
    let present: BTreeSet<String> = measure(app).into_iter().map(|b| b.name).collect();
    let bodies: Vec<&String> = gone.iter().filter(|n| present.contains(*n)).collect();
    if !bodies.is_empty() {
        let _ = app.session.execute("solid.remove", &json!({ "bodies": bodies }));
    }
    for name in &gone {
        records.remove(name);
    }
    crate::ledger_hand::save(app, &records);
    gone.len()
}

fn move_ends(app: &mut crate::SolveApp, moves: &[EndMove]) -> Result<(), String> {
    for step in moves {
        app.session
            .execute("solid.offset_face", &crate::ledger_fittings::in_mm(json!({ "faces": [step.at], "distance": step.distance, "body": step.body })))
            .map_err(|error| format!("{} could not be shortened ({error})", step.body))?;
    }
    Ok(())
}

/// What Calc Pins did, for the status line.
#[derive(Debug, Default, Clone)]
pub struct PinsOutcome {
    pub shelves: Vec<String>,
    pub pins: usize,
    pub holes: usize,
    pub cams_taken_off: usize,
    pub refused: Vec<String>,
    pub resized: usize,
    pub nothing_chosen: bool,
    pub clearance: f64,
    /// Shelves moved onto the column's holes, in words.
    pub moved: Vec<String>,
    /// What the selected shelves were put on.
    pub kind: Option<Kind>,
    pub locks: usize,
}

impl PinsOutcome {
    pub fn message(&self) -> String {
        if self.nothing_chosen {
            return "Calc Pins: select the shelves, then choose Adjustable or Locking under Calc Pins".to_owned();
        }
        let mut line = if self.shelves.is_empty() {
            "no shelf put on pins".to_owned()
        } else {
            format!(
                "{} on {}: {}, {} holes; shelf ends {} mm clear of the sides{} - press Calc Holes to drill them",
                if self.shelves.len() == 1 { self.shelves[0].clone() } else { format!("{} shelves", self.shelves.len()) },
                self.kind.unwrap_or(Kind::Adjustable).word(),
                match (self.pins, self.locks) {
                    (p, 0) => plural(p, "pin", "pins"),
                    (0, l) => plural(l, "locking connector", "locking connectors"),
                    (p, l) => format!("{}, {}", plural(p, "pin", "pins"), plural(l, "locking connector", "locking connectors")),
                },
                self.holes,
                trim(self.clearance),
                if self.resized > 0 { format!(" ({} shortened)", plural(self.resized, "shelf", "shelves")) } else { String::new() },
            )
        };
        if !self.moved.is_empty() {
            line.push_str(&format!("; moved onto the hole grid: {}", self.moved.join(", ")));
        }
        if self.cams_taken_off > 0 {
            line.push_str(&format!("; {} that held them taken off", plural(self.cams_taken_off, "cam/dowel", "cams/dowels")));
        }
        if !self.refused.is_empty() {
            line.push_str(&format!("; not pinned: {}", self.refused.join("; ")));
        }
        line
    }

    pub fn is_warning(&self) -> bool {
        self.nothing_chosen || !self.refused.is_empty() || self.shelves.is_empty()
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn trim(value: f64) -> String {
    let text = format!("{value:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// Calc Pins: the selected shelves on `kind` (adjustable pins or locking connectors), and the shelves already on
/// either redone as they were. One undo step.
pub fn calc(app: &mut crate::SolveApp, kind: Kind) -> PinsOutcome {
    crate::ledger_hand::as_one_step(app, "Calc Pins", |app| calc_inner(app, kind))
}

fn calc_inner(app: &mut crate::SolveApp, kind: Kind) -> PinsOutcome {
    let settings = crate::ledger_boards::pin_settings();
    let bodies = measure(app);
    let boards = boards_of(&bodies);
    let selected: Vec<String> = crate::ledger_resize::selected(app).into_iter().filter(|n| boards.iter().any(|b| &b.name == n)).collect();
    let mut wanted = adjustable(app);
    let mut locked = locking(app);
    // A shelf renamed or deleted since is forgotten.
    wanted.retain(|n| boards.iter().any(|b| &b.name == n));
    locked.retain(|n| wanted.contains(n));
    wanted.extend(selected.iter().cloned());
    for name in &selected {
        match kind {
            Kind::Locking => locked.insert(name.clone()),
            Kind::Adjustable => locked.remove(name),
        };
    }
    let mut outcome = PinsOutcome { clearance: settings.clearance, kind: Some(kind), ..PinsOutcome::default() };
    if wanted.is_empty() {
        outcome.nothing_chosen = true;
        return outcome;
    }
    let mut carried: Vec<Carried> = Vec::new();
    for name in &wanted {
        let Some(shelf) = boards.iter().find(|b| &b.name == name) else { continue };
        match carriers(shelf, &boards) {
            Ok(c) => carried.push(Carried { lock: locked.contains(name), ..c }),
            Err(why) => outcome.refused.push(why),
        }
    }
    let shelves: BTreeSet<String> = carried.iter().map(|c| c.shelf.clone()).collect();
    locked.retain(|n| shelves.contains(n));
    remove_pins(app, None);
    outcome.cams_taken_off = remove_cams_on(app, &shelves);
    // Each shelf cut short of its sides by the clearance.
    for c in &carried {
        let Some(shelf) = boards.iter().find(|b| b.name == c.shelf) else { continue };
        let moves = end_moves(shelf, c, settings.clearance);
        if moves.is_empty() {
            continue;
        }
        match move_ends(app, &moves) {
            Ok(()) => outcome.resized += 1,
            Err(why) => outcome.refused.push(why),
        }
    }
    let before = boards;
    let bodies = measure(app);
    let boards = boards_of(&bodies);
    // Each cut checked by measuring: an end cut that lands on another face must be said, not drilled round.
    for c in &carried {
        let find = |list: &[Box3]| list.iter().find(|b| b.name == c.shelf).cloned();
        if let (Some(was), Some(now)) = (find(&before), find(&boards)) {
            if !cut_right(&was, &now, c, settings.clearance) {
                outcome.refused.push(format!("{} did not come out {} mm clear at both ends - check its size", c.shelf, trim(settings.clearance)));
            }
        }
    }
    let (spots, no_room) = pin_spots(&carried, &boards, &settings);
    outcome.refused.extend(no_room);
    // Each shelf onto its pins: they are in the column's holes, which start after the safety space.
    let mut moved: BTreeSet<String> = BTreeSet::new();
    for spot in &spots {
        if spot.shift.abs() > NUDGE && moved.insert(spot.shelf.clone()) {
            if let Err(error) = app.session.execute("solid.move", &crate::ledger_fittings::in_mm(json!({ "bodies": [spot.shelf], "translate": [0.0, 0.0, spot.shift] }))) {
                outcome.refused.push(format!("{} could not be moved onto its pins ({error})", spot.shelf));
            } else {
                outcome.moved.push(format!("{} {}{} mm", spot.shelf, if spot.shift > 0.0 { "up " } else { "down " }, trim(spot.shift.abs())));
            }
        }
    }
    // Measured again: the shelves have moved, and a connector's cup is bored into the shelf where it is now.
    let bodies = measure(app);
    let boards = boards_of(&bodies);
    let panels = crate::ledger_cams::panels_now(&bodies);
    let mut records = crate::ledger_hand::load(app);
    let mut number = 0usize;
    let mut lock_number = 0usize;
    let mut drawn: Vec<(String, String, Vec<crate::ledger_fittings::Bore>, Vec<([f64; 3], [f64; 3])>)> = Vec::new();
    for (index, spot) in spots.iter().enumerate() {
        let Some(panel) = panels.iter().find(|p| p.name == spot.side) else {
            outcome.refused.push(format!("{} could not be drilled", spot.side));
            continue;
        };
        let station = u32::try_from(index + 1).unwrap_or(u32::MAX);
        let size = if spot.lock { (settings.lock_screw_dia, settings.lock_screw_depth) } else { (settings.dia, settings.depth) };
        let mut bores: Vec<crate::ledger_fittings::Bore> = std::iter::once(spot.mouth)
            .chain(spot.column.iter().copied())
            .map(|mouth| {
                let kind = if spot.lock { HoleKind::ShelfLock } else { HoleKind::ShelfPin };
                crate::ledger_fittings::bore(panel, &hole_in(panel, mouth, size, station, kind))
            })
            .collect();
        let mut frames: Vec<([f64; 3], [f64; 3])> = bores.iter().map(|_| (panel.frame.x, panel.frame.y)).collect();
        let shelf_under = spot.mouth[2] + spot.below;
        let body = if spot.lock {
            // The cup's bore in the shelf's underside, its centre in from the shelf's end, square under the screw.
            let (Some(shelf), Some(shelf_panel)) = (boards.iter().find(|b| b.name == spot.shelf), panels.iter().find(|p| p.name == spot.shelf))
            else {
                outcome.refused.push(format!("{} could not be bored for its connectors", spot.shelf));
                continue;
            };
            let span = if spot.dir[0].abs() > 0.5 { 0 } else { 1 };
            let mut cup = spot.mouth;
            cup[span] = if spot.which.starts_with("low") { shelf.lo[span] + settings.lock_from_end } else { shelf.hi[span] - settings.lock_from_end };
            cup[2] = shelf.lo[2];
            bores.push(crate::ledger_fittings::bore(
                shelf_panel,
                &hole_in(shelf_panel, cup, (settings.lock_bore_dia, settings.lock_bore_depth), station, HoleKind::ShelfLock),
            ));
            frames.push((shelf_panel.frame.x, shelf_panel.frame.y));
            lock_number += 1;
            while records.contains_key(&format!("{LOCK_PREFIX}{lock_number}")) {
                lock_number += 1;
            }
            let name = format!("{LOCK_PREFIX}{lock_number}");
            let Some(body) = crate::ledger_fittings::draw(app, &name, lock_steps(&bores[0], cup, &settings)) else { continue };
            outcome.locks += 1;
            body
        } else {
            crate::ledger_boards::apply_shop_sizes(&mut bores);
            number += 1;
            while records.contains_key(&format!("pin {number}")) {
                number += 1;
            }
            let name = format!("pin {number}");
            let Some(body) = crate::ledger_fittings::draw(app, &name, pin_steps(&bores[0], shelf_under)) else { continue };
            outcome.pins += 1;
            body
        };
        outcome.holes += bores.len();
        drawn.push((body, format!("{PIN_KEY}{}|{}|{}", spot.shelf, spot.side, spot.which), bores, frames));
    }
    let now = crate::ledger_hand::boxes(app);
    let mut colour: Vec<String> = Vec::new();
    let mut black: Vec<String> = Vec::new();
    for (body, key, bores, frames) in drawn {
        let Some(b) = now.get(&body).copied() else { continue };
        if body.starts_with(LOCK_PREFIX) {
            black.push(body.clone());
        } else {
            colour.push(body.clone());
        }
        records.insert(
            body,
            crate::ledger_hand::Fitting { key, bores, at: crate::ledger_hand::centre(b), seam: [0.0; 3], frames, flipped: false, hand: false },
        );
    }
    crate::ledger_hand::save(app, &records);
    if !colour.is_empty() {
        let _ = app
            .session
            .execute("appearance.assign", &json!({ "bodies": colour, "color": crate::ledger_fittings::colour(ledger_holes::Fastener::ShelfPin) }));
    }
    if !black.is_empty() {
        // The connector as it comes: black plastic.
        let _ = app.session.execute("appearance.assign", &json!({ "bodies": black, "color": "#2E2E30" }));
    }
    let _ = crate::ledger_boards::set_ledger_entry(app, KEY, json!(shelves.iter().collect::<Vec<_>>()));
    let _ = crate::ledger_boards::set_ledger_entry(app, LOCK_KEY, json!(locked.iter().collect::<Vec<_>>()));
    crate::ledger_cams::refile(app);
    // The shelves were picked for this; left selected, the next Calc Camlocks would narrow itself to them.
    app.session.selection.clear();
    outcome.shelves = shelves.into_iter().collect();
    outcome
}

/// The pin as it looks (owner's picture, 2026-12-21): the shank in its hole, a plate against the side and a tab
/// under the shelf for it to sit on.
fn pin_steps(pin: &crate::ledger_fittings::Bore, shelf_under: f64) -> Vec<crate::ledger_fittings::Step> {
    let d = pin.dir;
    let out = [-d[0], -d[1], -d[2]];
    let across = [-d[1], d[0], 0.0];
    let at = |base: [f64; 3], k: f64, dir: [f64; 3]| [base[0] + dir[0] * k, base[1] + dir[1] * k, base[2] + dir[2] * k];
    const PLATE: f64 = 1.5;
    const WIDE: f64 = 12.0;
    let top = shelf_under;
    let bottom = (pin.mouth[2] - pin.dia / 2.0 - 5.0).min(top - 8.0);
    let plate_mid = [pin.mouth[0], pin.mouth[1], (top + bottom) / 2.0];
    let boxed = |centre: [f64; 3], a: [f64; 3], la: f64, b: [f64; 3], lb: f64, h: f64| {
        let mut size = [0.0; 3];
        for (dir, len) in [(a, la), (b, lb), ([0.0, 0.0, 1.0], h)] {
            for (k, v) in size.iter_mut().enumerate() {
                *v += dir[k].abs() * len;
            }
        }
        json!({ "center": centre, "length": size[0], "width": size[1], "height": size[2] })
    };
    let mut plate = boxed(at(plate_mid, PLATE / 2.0, out), out, PLATE, across, WIDE, top - bottom);
    plate["operation"] = json!("join");
    let tab_mid = [pin.mouth[0], pin.mouth[1], top - PLATE / 2.0];
    let mut tab = boxed(at(tab_mid, 8.0, out), out, 16.0, across, WIDE, PLATE);
    tab["operation"] = json!("join");
    vec![
        crate::ledger_fittings::Step {
            command: "solid.cylinder",
            params: json!({ "base": at(pin.mouth, pin.depth.min(10.0), d), "axis": out, "diameter": pin.dia,
                "height": pin.depth.min(10.0) + PLATE }),
        },
        crate::ledger_fittings::Step { command: "solid.box", params: plate },
        crate::ledger_fittings::Step { command: "solid.box", params: tab },
    ]
}

/// The locking connector as it looks (owner's pictures, 2026-12-21): the cup in its bore in the shelf, its flange on
/// the underside, and the screw from the cup into the side's hole.
fn lock_steps(screw: &crate::ledger_fittings::Bore, cup: [f64; 3], settings: &PinSettings) -> Vec<crate::ledger_fittings::Step> {
    let d = screw.dir;
    let out = [-d[0], -d[1], -d[2]];
    const FLANGE: f64 = 21.5;
    let tip = [screw.mouth[0] + d[0] * screw.depth.min(10.0), screw.mouth[1] + d[1] * screw.depth.min(10.0), screw.mouth[2]];
    let reach = ((cup[0] - tip[0]).powi(2) + (cup[1] - tip[1]).powi(2)).sqrt();
    vec![
        crate::ledger_fittings::Step {
            command: "solid.cylinder",
            params: json!({ "base": cup, "axis": [0.0, 0.0, 1.0], "diameter": settings.lock_bore_dia,
                "height": settings.lock_bore_depth.min(10.5) }),
        },
        crate::ledger_fittings::Step {
            command: "solid.cylinder",
            params: json!({ "base": cup, "axis": [0.0, 0.0, -1.0], "diameter": FLANGE.max(settings.lock_bore_dia),
                "height": 1.0, "operation": "join" }),
        },
        crate::ledger_fittings::Step {
            command: "solid.cylinder",
            params: json!({ "base": tip, "axis": out, "diameter": settings.lock_screw_dia.min(5.0),
                "height": reach.max(1.0), "operation": "join" }),
        },
    ]
}

/// Clear Pins: the selected shelves (or every adjustable one) back to fixed - their pins and holes taken away and
/// their ends back against the sides. One undo step. Answers what was done, in words.
pub fn clear(app: &mut crate::SolveApp) -> (String, bool) {
    crate::ledger_hand::as_one_step(app, "Clear Pins", clear_inner)
}

fn clear_inner(app: &mut crate::SolveApp) -> (String, bool) {
    let bodies = measure(app);
    let boards = boards_of(&bodies);
    let mut set = adjustable(app);
    let selected: BTreeSet<String> = crate::ledger_resize::selected(app).into_iter().filter(|n| set.contains(n)).collect();
    let going: BTreeSet<String> = if selected.is_empty() { set.clone() } else { selected };
    if going.is_empty() {
        let n = remove_pins(app, None);
        crate::ledger_cams::refile(app);
        return if n > 0 { (format!("{n} pins taken away"), false) } else { ("no shelf is on pins".to_owned(), true) };
    }
    let n = remove_pins(app, Some(&going));
    let mut back = 0;
    for name in &going {
        let Some(shelf) = boards.iter().find(|b| &b.name == name) else { continue };
        if let Ok(c) = carriers(shelf, &boards) {
            if move_ends(app, &end_moves(shelf, &c, 0.0)).is_ok() {
                back += 1;
            }
        }
    }
    set.retain(|n| !going.contains(n));
    let _ = crate::ledger_boards::set_ledger_entry(app, KEY, json!(set.iter().collect::<Vec<_>>()));
    let mut locked = locking(app);
    locked.retain(|n| set.contains(n));
    let _ = crate::ledger_boards::set_ledger_entry(app, LOCK_KEY, json!(locked.iter().collect::<Vec<_>>()));
    crate::ledger_cams::refile(app);
    (
        format!(
            "{} off pins ({n} pins taken away, {back} back against the sides) - press Calc Camlocks to cam {}",
            if going.len() == 1 { going.iter().next().cloned().unwrap_or_default() } else { format!("{} shelves", going.len()) },
            if going.len() == 1 { "it" } else { "them" }
        ),
        false,
    )
}

/// Whether a fitting record is a pin's (Calc Camlocks keeps these).
pub fn is_pin_record(name: &str) -> bool {
    name.starts_with("pin ")
}

/// For tests: the plan without a session.
#[cfg(test)]
pub(crate) fn plan(boards: &[Box3], shelves: &[&str], settings: &PinSettings) -> (Vec<Carried>, Vec<String>) {
    let mut out = Vec::new();
    let mut refused = Vec::new();
    for name in shelves {
        match boards.iter().find(|b| b.name == *name).map(|shelf| carriers(shelf, boards)) {
            Some(Ok(c)) => out.push(c),
            Some(Err(why)) => refused.push(why),
            None => refused.push(format!("{name} is not in the drawing")),
        }
    }
    let _ = settings;
    (out, refused)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(name: &str, lo: [f64; 3], hi: [f64; 3]) -> Box3 {
        Box3 { name: name.to_owned(), lo, hi }
    }

    /// A bookcase 800 wide, 300 deep, 1800 tall of 19 mm board: two sides, a bottom, a top, a fixed shelf at 900 and an
    /// adjustable one at 500 drawn touching its sides.
    fn bookcase() -> Vec<Box3> {
        vec![
            b("side - left", [0.0, 0.0, 0.0], [19.0, 300.0, 1800.0]),
            b("side - right", [781.0, 0.0, 0.0], [800.0, 300.0, 1800.0]),
            b("bottom", [19.0, 0.0, 50.0], [781.0, 300.0, 69.0]),
            b("top", [19.0, 0.0, 1781.0], [781.0, 300.0, 1800.0]),
            b("shelf", [19.0, 0.0, 900.0], [781.0, 300.0, 919.0]),
            b("shelf (2)", [19.0, 0.0, 500.0], [781.0, 300.0, 519.0]),
        ]
    }

    #[test]
    fn a_shelf_between_two_sides_is_carried_by_them() {
        let boards = bookcase();
        let c = carriers(&boards[5], &boards).expect("carried");
        assert_eq!(c.span, 0);
        assert_eq!(c.ends, [("side - left".to_owned(), 19.0), ("side - right".to_owned(), 781.0)]);
        assert!(carriers(&boards[0], &boards).is_err(), "a side does not lie flat");
    }

    #[test]
    fn the_shelf_is_cut_the_clearance_short_at_each_end() {
        let boards = bookcase();
        let c = carriers(&boards[5], &boards).unwrap();
        let moves = end_moves(&boards[5], &c, 0.5);
        assert_eq!(moves.len(), 2);
        assert!(moves.iter().all(|m| (m.distance + 0.5).abs() < 1e-9), "{moves:?}");
        assert!((moves[0].at[0] - 19.0).abs() < 1e-9 && (moves[1].at[0] - 781.0).abs() < 1e-9);
        // Already short by the clearance: nothing to do; back to the sides: grow by it.
        let short = b("shelf (2)", [19.5, 0.0, 500.0], [780.5, 300.0, 519.0]);
        let c = carriers(&short, &boards).unwrap();
        assert!(end_moves(&short, &c, 0.5).is_empty());
        assert!(end_moves(&short, &c, 0.0).iter().all(|m| (m.distance - 0.5).abs() < 1e-9));
    }

    #[test]
    fn a_cut_that_took_the_underside_instead_of_the_end_is_caught() {
        let boards = bookcase();
        let c = carriers(&boards[5], &boards).unwrap();
        let good = b("shelf (2)", [20.0, 0.0, 500.0], [780.0, 300.0, 519.0]);
        assert!(cut_right(&boards[5], &good, &c, 1.0));
        let shaved = b("shelf (2)", [19.0, 0.0, 501.0], [780.0, 300.0, 519.0]);
        assert!(!cut_right(&boards[5], &shaved, &c, 1.0));
    }

    #[test]
    fn two_pins_an_end_on_a_grid_from_the_safety_space_up() {
        let mut boards = bookcase();
        boards[5] = b("shelf (2)", [19.5, 0.0, 500.0], [780.5, 300.0, 519.0]);
        let settings = PinSettings::default();
        let c = carriers(&boards[5], &boards).unwrap();
        let (spots, refused) = pin_spots(&[c], &boards, &settings);
        assert!(refused.is_empty());
        assert_eq!(spots.len(), 4, "two pins at each end");
        let left: Vec<&PinSpot> = spots.iter().filter(|s| s.side == "side - left").collect();
        assert_eq!(left.len(), 2);
        assert!((left[0].mouth[1] - 50.8).abs() < 1e-9 && (left[1].mouth[1] - 249.2).abs() < 1e-9);
        assert_eq!(left[0].dir, [-1.0, 0.0, 0.0]);
        // The bay runs from the bottom's top (69) to the fixed shelf's underside (900): the first hole 2" up, at 119.8,
        // then every 32 mm, the last no nearer than 2" to 900.
        let mut zs: Vec<f64> = left[0].column.iter().map(|h| h[2]).collect();
        zs.push(left[0].mouth[2]);
        zs.sort_by(f64::total_cmp);
        assert!((zs[0] - 119.8).abs() < 1e-9, "{zs:?}");
        assert!(zs.windows(2).all(|w| (w[1] - w[0] - 32.0).abs() < 1e-9), "{zs:?}");
        let top = *zs.last().unwrap();
        assert!(top <= 900.0 - 50.8 + 1e-9 && top + 32.0 > 900.0 - 50.8, "{zs:?}");
        // The pin is the grid hole nearest where the shelf was drawn (497.5 under it), and the shelf moves onto it.
        let pin = left[0].mouth[2];
        assert!(zs.contains(&pin) && (pin - 497.5).abs() <= 16.0, "{pin}");
        assert!((left[0].shift - (pin - 497.5)).abs() < 1e-9);
    }

    #[test]
    fn column_heights_leave_the_safety_space_at_both_ends() {
        let s = PinSettings { pitch: 50.0, margin: 50.8, ..PinSettings::default() };
        let h = column_heights(0.0, 400.0, &s);
        assert_eq!(h.first().copied(), Some(50.8));
        assert!(h.iter().all(|z| *z <= 400.0 - 50.8 + 1e-9));
        assert_eq!(h.len(), 6, "{h:?}");
        assert!(column_heights(0.0, 90.0, &s).is_empty(), "no room between two 2\" spaces");
    }

    #[test]
    fn two_adjustable_shelves_in_one_bay_share_their_column() {
        let mut boards = bookcase();
        boards.push(b("shelf (3)", [19.5, 0.0, 700.0], [780.5, 300.0, 719.0]));
        boards[5] = b("shelf (2)", [19.5, 0.0, 500.0], [780.5, 300.0, 519.0]);
        let settings = PinSettings::default();
        let (carried, refused) = plan(&boards, &["shelf (2)", "shelf (3)"], &settings);
        assert!(refused.is_empty());
        let (spots, _) = pin_spots(&carried, &boards, &settings);
        let line: Vec<[f64; 3]> = spots
            .iter()
            .filter(|s| s.side == "side - left" && s.which.ends_with("front"))
            .flat_map(|s| std::iter::once(s.mouth).chain(s.column.iter().copied()))
            .collect();
        for (i, a) in line.iter().enumerate() {
            for c in &line[i + 1..] {
                assert!((a[2] - c[2]).abs() >= settings.dia + APART - 1e-9, "{a:?} and {c:?} too close");
            }
        }
        assert!(line.iter().any(|h| h[2] > 720.0));
    }

    #[test]
    fn a_locking_shelf_sits_lower_on_the_same_holes_with_its_screw_above_the_underside() {
        let mut boards = bookcase();
        boards[5] = b("shelf (2)", [19.5, 0.0, 500.0], [780.5, 300.0, 519.0]);
        let settings = PinSettings::default();
        let c = carriers(&boards[5], &boards).unwrap();
        let (pins, _) = pin_spots(&[c.clone()], &boards, &settings);
        let (locks, _) = pin_spots(&[Carried { lock: true, ..c }], &boards, &settings);
        assert!(locks.iter().all(|s| s.lock && (s.below + 5.0).abs() < 1e-9));
        // The same grid: every hole of the one is a hole of the other.
        let grid = |spots: &[PinSpot]| {
            let mut zs: Vec<i64> = spots[0].column.iter().chain([&spots[0].mouth]).map(|h| (h[2] * 1000.0).round() as i64).collect();
            zs.sort();
            zs
        };
        assert_eq!(grid(&pins), grid(&locks));
        // The screw is 5 mm above the shelf's underside, so the shelf, on the hole nearest, is where the drawing had it
        // within half a pitch.
        let under = locks[0].mouth[2] + locks[0].below;
        assert!((under - 500.0).abs() <= 16.0 + 1e-9, "{under}");
    }
}
