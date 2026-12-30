//! Calc Camlocks: the vendor's hole engine, run on the bodies the editor has open, and a block drawn at every
//! **station**.
//!
//! This is the pass the shop runs from Ledger's parts window, moved to where the design is — and it is now literally the
//! same code: `ledger-holes`, the crate Ledger's `src/vendor/` re-exports, which is the port of the vendor client's
//! `CreateHolesInfo` / `AddSanHeYiToPart` / `CheckPunchConflict` chain. The bodies' names and world boxes go in as
//! `translate::Board`s, the engine answers with the holes it would drill, and each station becomes a `cam` block at its
//! mouth. No seam rule of our own is applied here; the count is the engine's.
//!
//! A bore is a block - orange, the size of the cutter - never a hole in the panel, because cutting would destroy the
//! drawing. The block is 15 x 15 x 14.2, the cam cup's own cutter, and it stands at the bore's mouth in model space: the
//! engine reports a hole in its panel's frame, and [`ledger_holes::hole_at_world`] undoes that frame (and the vendor's
//! `0..thickness` z scale) so the block lands where the panel is.
//!
//! # One marker per station, not per bore
//!
//! The engine emits **bores**, and a fastener is several of them. One cam is three: the ⌀8 bolt up the source's edge,
//! the ⌀15 cup 33 mm in on the mating face, and the ⌀10 pre-hole in the mate — which lands on the bolt's *own* world
//! point. One dowel is two, again coincident. Drawing a block per bore therefore drew every joint twice, and at a
//! leg/top corner, where three joints converge (leg→top, apron→top, leg→back panel), a dozen blocks landed in a 150 mm
//! cube. The arithmetic says the fault was never in the holes: all 60 coincidences in the 48x72 fixture are bolt/mate
//! pairs, and no two joints drill the same point.
//!
//! [`ledger_holes::Hole::station`] is the engine's own answer to "which fastener is this bore part of", so the block is
//! placed once per station — 60 of them on the 48x72's 166 bores — and on the bore that *is* the joint: the mate's
//! ⌀10 pre-hole, where the two boards meet ([`ledger_holes::station_anchor`]). Placing it on the cup instead marked only
//! the board that carries the fitting, so the tabletop — 22 pre-holes and 6 dowel mates on part 1, and no cup anywhere —
//! showed no marks at all, and the ones beside it belonged to the rails and legs underneath. Nothing the engine returned
//! changes; the status line states the bores, the fittings and the stations so the three numbers can never be mistaken
//! for each other.
//!
//! # The tree: one `Hardware` folder, one folder per kind
//!
//! What the pass draws is hardware, so it is filed as hardware: every marker lands in a browser folder `Hardware`, and
//! inside it a folder per kind — `Cams`, `Dowels`, `Holes` (a shelf pin's bore is a plain hole). The tree then reads
//! `Bodies › Hardware › Cams`, and the fifty-odd `cam N` rows are one row that folds away, instead of a flat list the
//! panel has to be scrolled through. The folders are design objects (`browser.group`), so they save with the design and
//! undo like any other change. A pass starts by clearing what an earlier pass left — the `cam`/`dowel`/`pin` bodies
//! *and* their folders, wherever in the tree they now sit — so pressing the button twice redraws one set, never two,
//! and never leaves a stale `Hardware` behind.
//!
//! # Which rule set drills the drawing
//!
//! The count comes from `ledger-holes`, and that crate has two rule sets: the vendor's count tables, which drill a
//! 1153 mm seam with four cams, and the shop's **SOL-DKS desk standard**, which drills the desk with eleven because the
//! BOM says eleven. Which one runs is the *item's* answer, not the drawing's: Ledger writes the item it opened into
//! `current.json` beside `boards.json`, and an item whose `construction` is `desk` gets the desk standard. Everything
//! else — a cabinet, a table, an island, or no file at all — keeps the vendor's tables, which is what this button did
//! before. The status line names the rule set, so a count that changed can be traced to the decision rather than
//! looking like the button miscounting.
//!
//! # The desk's modesty is read off the drawing
//!
//! The desk standard is keyed by *part* (top, side, modesty), and the shop's imported STEP calls every body
//! `Part (n)` — nothing in the drawing says which one is the modesty, and the owner should not have to say it either.
//! [`ledger_holes::read_desk`] reads the parts in the owner's order of authority: a part the shop assigned a role to
//! (the parts window, which travels in `current.json` as `"parts": [{"name": "Part (4)", "role": "modesty"}, …]`) is
//! what the owner said it is; the board's own name is next (`Top`, `Side - left`, `Full Modesty`); and where neither
//! says anything the **boxes** decide — the plate spanning between the two ends, its top edge under the top, is the
//! modesty of the desk the construction says this is. The status line quotes which of the three answered and names
//! the board, so eleven is traceable to a board rather than to a guess.

use std::collections::{BTreeMap, BTreeSet};

use ledger_holes::construction::{Construction, declare_desk_links, read_desk};
use ledger_holes::translate::{Board, Role, translate_boards};
use ledger_holes::{Fastener, Hole, Panel, Plan, Settings, Standard, hole_at_world, plan_with_standard, station_anchor};
use serde_json::{Value, json};

/// The cam cup's cutter: the block this button has always drawn, wherever it now stands.
const MARKER: f64 = 15.0;
const MARKER_DEEP: f64 = 14.2;
/// The tree folder every marker is filed under; each kind gets its own folder inside it.
const HARDWARE: &str = "Hardware";

#[derive(Debug, Clone)]
pub(crate) struct Box3 {
    pub(crate) name: String,
    pub(crate) lo: [f64; 3],
    pub(crate) hi: [f64; 3],
}

impl Box3 {
    /// A bore marker this button put in the design on an earlier click.
    pub(crate) fn is_marker(&self) -> bool {
        is_marker_name(&self.name)
    }
}

/// Whether a body name is one this tab writes: `cam 7`, `dowel 2`, `wooden dowel 4`, `pin 1`, and Calc Holes' `hole 3`.
pub(crate) fn is_marker_name(name: &str) -> bool {
    name.starts_with("cam ")
        || name.starts_with("dowel ")
        || name.starts_with(WOODEN.word_prefix())
        || name.starts_with("pin ")
        || name.starts_with("screw ")
        || crate::ledger_handle::is_handle_name(name)
        || name.starts_with(crate::ledger_fittings::HOLE_MARKER)
}

/// Whether a body is hardware the Ledger tab's **edges** view keeps solid: a fitting or hole marker this tab drew, or
/// a foot the Name button named. Everything else is a board, drawn as outlines only.
pub(crate) fn stays_solid(name: &str) -> bool {
    if crate::ledger_designed::is_hardware_body(name) {
        return true;
    }
    let lower = name.trim().to_ascii_lowercase();
    is_marker_name(&lower) || lower == "foot" || lower.starts_with("foot ") || lower.starts_with("foot-")
}

/// The folder each kind of marker is filed in, by its name.
fn folder_of(name: &str) -> Option<&'static str> {
    if name.starts_with("cam ") {
        Some("Cams")
    } else if name.starts_with("dowel ") {
        Some("Dowels")
    } else if name.starts_with(WOODEN.word_prefix()) {
        Some(WOODEN.folder)
    } else if name.starts_with(crate::ledger_pins::LOCK_PREFIX) {
        Some(LOCKS)
    } else if name.starts_with("pin ") {
        Some("Shelf pins")
    } else if name.starts_with("screw ") {
        Some("Foot screws")
    } else if crate::ledger_handle::is_handle_name(name) {
        Some("Handles")
    } else if name.starts_with(crate::ledger_fittings::HOLE_MARKER) {
        Some(HOLES)
    } else {
        None
    }
}

/// The folder the locking shelf connectors are filed in.
const LOCKS: &str = "Shelf locks";

/// The folder Calc Holes files its markers in.
const HOLES: &str = "Holes";

/// The desk's malleted ⌀8 x 10 dowel (the CAD team, 2026-11-12): named and filed apart from the 8 x 40.
const WOODEN: ledger_holes::table_rules::DowelHardware = ledger_holes::table_rules::DowelHardware::WOODEN_8X10;

trait WordPrefix {
    fn word_prefix(&self) -> &'static str;
}

impl WordPrefix for ledger_holes::table_rules::DowelHardware {
    /// `wooden dowel ` - the name's word and its space, which is what a numbered marker starts with.
    fn word_prefix(&self) -> &'static str {
        if self.word == WOODEN.word { "wooden dowel " } else { "dowel " }
    }
}

/// The folder and word a station's fitting is filed and numbered under: a dowel by the bores it was drilled with, so
/// the wooden one is never counted as an 8 x 40.
fn family_of(fastener: Fastener, bores: &[&Hole]) -> (&'static str, &'static str) {
    if fastener == Fastener::Dowel {
        let depth = |kind: ledger_holes::HoleKind| bores.iter().find(|hole| hole.kind == kind).map(|hole| hole.depth);
        let edge = depth(ledger_holes::HoleKind::DowelEdge);
        let mate = depth(ledger_holes::HoleKind::DowelMateHole);
        if let (Some(edge), Some(mate)) = (edge, mate) {
            if let Some(dowel) = ledger_holes::table_rules::DowelHardware::of_bores(edge, mate) {
                return (dowel.folder, dowel.word);
            }
        }
    }
    family(fastener)
}

/// The folder a kind of fastener is filed in, and the word its markers are numbered from.
pub(crate) fn family(fastener: Fastener) -> (&'static str, &'static str) {
    match fastener {
        Fastener::Cam => ("Cams", "cam"),
        Fastener::Dowel => ("Dowels", "dowel"),
        Fastener::ShelfPin => ("Shelf pins", "pin"),
        Fastener::Screw => ("Foot screws", "screw"),
        Fastener::Handle => ("Handles", "handle"),
        Fastener::Designed => ("Hardware holes", "hardware"),
    }
}

pub(crate) fn boxes(value: &Value) -> Vec<Box3> {
    let mut out = Vec::new();
    let Some(list) = value.get("bodies").and_then(Value::as_array) else {
        return out;
    };
    for body in list {
        let (Some(name), Some(bbox)) = (body.get("name").and_then(Value::as_str), body.get("bbox")) else {
            continue;
        };
        let corner = |key: &str| -> Option<[f64; 3]> {
            let items = bbox.get(key)?.as_array()?;
            Some([items.first()?.as_f64()?, items.get(1)?.as_f64()?, items.get(2)?.as_f64()?])
        };
        let (Some(lo), Some(hi)) = (corner("min"), corner("max")) else { continue };
        out.push(Box3 { name: name.to_owned(), lo, hi });
    }
    out
}

/// The bore a foot's fixing screw needs: ⌀8 × 25 mm, straight up into the board the foot sits under, centred on the
/// foot's footprint. Auto-detected: for each foot, the board directly above whose bottom face it touches.
///
/// Its machine-list position is read in the **engine's** frame for that board (`panels`, from [`panels_from`]), the
/// same frame every cam and dowel bore of the board is in. An earlier build measured it in a frame of its own (x along
/// the board's longest side, from its low end), which on a board the engine turns over - the desk's `side (2)` - put
/// the screw at the wrong end of the board in the machine list.
fn foot_screws(bodies: &[Box3], panels: &[Panel]) -> Vec<crate::ledger_fittings::Bore> {
    const DIA: f64 = 8.0;
    const DEPTH: f64 = 25.0;
    let mut out = Vec::new();
    for foot in bodies.iter().filter(|b| stays_solid(&b.name) && !is_marker_name(&b.name) && !crate::ledger_designed::is_hardware_body(&b.name)) {
        let cx = (foot.lo[0] + foot.hi[0]) / 2.0;
        let cy = (foot.lo[1] + foot.hi[1]) / 2.0;
        let top = foot.hi[2];
        // The board whose footprint the foot's centre sits in, and whose bottom face is nearest the foot's top: the
        // board the foot is screwed up into. A foot tucked a hair past the bottom edge still counts (the screw leaves
        // the foot's top and enters the board's underside).
        let above = bodies
            .iter()
            .filter(|b| !stays_solid(&b.name) && !b.is_marker())
            .filter(|b| b.lo[0] <= cx && cx <= b.hi[0] && b.lo[1] <= cy && cy <= b.hi[1] && b.hi[2] > top && (b.lo[2] - top).abs() < 6.0)
            .min_by(|a, b| (a.lo[2] - top).abs().total_cmp(&(b.lo[2] - top).abs()));
        let Some(board) = above else { continue };
        let Some(panel) = panels.iter().find(|panel| panel.name == board.name) else { continue };
        // The screw drills straight up into the board above, entering at the board's own underside - not at the foot's
        // top, which can sit a hair inside the board (a side's foot overlaps it 1.75 mm) and would start the bore inside
        // the wood. A board lying flat takes it in its face, one standing on its edge in that edge.
        out.push(bore_at(panel, ledger_holes::HoleKind::Screw, [cx, cy, board.lo[2]], [0.0, 0.0, 1.0], DIA, DEPTH, 0));
    }
    out
}

/// A bore at a world point, drilled along `dir`, as the engine would record it on `panel`: which face it enters (a
/// face of the board when `dir` runs through its thickness - front or back by which side the mouth is on - else an
/// edge), and its machine-list position in the board's own frame. Built through [`crate::ledger_fittings::bore`],
/// the conversion every engine bore goes through, so a bore placed here and one the engine placed on the same board
/// read alike.
pub(crate) fn bore_at(
    panel: &Panel,
    kind: ledger_holes::HoleKind,
    mouth: [f64; 3],
    dir: [f64; 3],
    dia: f64,
    depth: f64,
    station: u32,
) -> crate::ledger_fittings::Bore {
    let z = panel.frame.z;
    let through = (dir[0] * z[0] + dir[1] * z[1] + dir[2] * z[2]).abs() > 0.9;
    let local = panel.frame.to_local(mouth);
    let face = if !through {
        ledger_holes::Face::Edge
    } else if local[2] > 0.0 {
        ledger_holes::Face::Front
    } else {
        ledger_holes::Face::Back
    };
    // The vendor's conventions (`Hole::at`): y mirrored for a back-face hole, z measured from the near face.
    let y = if face == ledger_holes::Face::Back { -local[1] } else { local[1] };
    let hole = Hole { part_id: panel.id, station, kind, face, at: [local[0], y, local[2] + panel.thickness / 2.0], dia, depth };
    crate::ledger_fittings::bore(panel, &hole)
}

/// The boards of the design as the engine reads them - frames, thicknesses, ids - without drilling anything: the
/// frames a bore placed by hand must be measured in.
pub(crate) fn panels_from(bodies: &[Box3], declared: Option<&BTreeMap<String, Role>>) -> Vec<Panel> {
    let boards: Vec<Board> = bodies
        .iter()
        .filter(|body| !body.is_marker() && !crate::ledger_designed::is_hardware_body(&body.name))
        .map(|body| Board {
            name: body.name.clone(),
            lo: body.lo,
            hi: body.hi,
            role: None,
            declared_role: declared.and_then(|roles| roles.get(&body.name).copied()),
            link: None,
            hole_txt: None,
        })
        .collect();
    translate_boards(&boards).panels
}

/// The engine's run over exactly `bodies` (no selection narrowing it), with the item's construction choosing the
/// rules: what Calc Camlocks would place on them. `None` with fewer than two boards.
pub(crate) fn run_on(bodies: &[Box3]) -> Option<(Vec<Panel>, Plan)> {
    let current = current();
    let declared = current.as_ref().map(|current| &current.roles);
    let boards: Vec<Board> = bodies
        .iter()
        .filter(|body| !body.is_marker() && !crate::ledger_designed::is_hardware_body(&body.name))
        .map(|body| Board {
            name: body.name.clone(),
            lo: body.lo,
            hi: body.hi,
            role: None,
            declared_role: declared.and_then(|roles| roles.get(&body.name).copied()),
            link: None,
            hole_txt: None,
        })
        .collect();
    let mut translation = translate_boards(&boards);
    let mut panels = std::mem::take(&mut translation.panels);
    if panels.len() < 2 {
        return None;
    }
    let construction = current.as_ref().and_then(|current| current.construction);
    let (run, _, _) = drill(&mut panels, &translation.roles, construction);
    Some((panels, run))
}

/// [`panels_from`] for the design as it stands, with the roles Ledger published.
pub(crate) fn panels_now(bodies: &[Box3]) -> Vec<Panel> {
    let current = current();
    panels_from(bodies, current.as_ref().map(|current| &current.roles))
}

/// One fastener in the drawing: an engine station, where its block goes, and which fitting it is.
struct Station {
    /// The engine's station id, so two stations can never be the same fastener.
    id: u32,
    fastener: Fastener,
    /// Where the block stands, in model millimetres.
    at: [f64; 3],
}

/// What one pass did: what it drew, and the engine's own account of the run.
#[derive(Debug, Default, Clone)]
pub struct Outcome {
    /// Bores the engine returned — every side of every joint, so a cam counts its bolt, its cup and its ⌀10 mate.
    pub holes: usize,
    /// Fasteners the engine fitted, i.e. distinct stations: 46 cams and 14 dowels are 60.
    pub stations: usize,
    /// Markers actually placed — one per station, unless the safety cap stopped the pass short.
    pub drawn: usize,
    /// Camlocks among the stations.
    pub cams: usize,
    /// Dowels among the stations. A dowel fitted beside a cam is its own fastener, so it is its own station.
    pub dowels: usize,
    /// Movable-shelf pins among the stations.
    pub pins: usize,
    /// Panels the translation accepted.
    pub panels: usize,
    /// Joints whose first position punched a neighbour and were moved (`CheckPunchConflict`).
    pub retried: usize,
    /// Seams refused outright.
    pub dropped: usize,
    /// Seams no count table covered.
    pub unbanded: usize,
    /// Positions the port has no emitter for yet.
    pub unported: usize,
    /// Positions a `自定义` hole string spelled but could not be parsed.
    pub unparsed: usize,
    /// The shop standard that drilled this run, by name. `None` is the vendor's count tables — what every run
    /// before a construction existed did, and what an item with no construction still gets.
    pub standard: Option<&'static str>,
    /// The one thing a reader of the count needs to know about the standard, stated by the pass: which board it
    /// had to take for the desk's modesty, or that it could not name one. Empty when nothing needed saying.
    pub rule: String,
    /// Joints left with no hardware because a board in them is 1/2" or thinner: "side (2) -> top (12.7 mm)".
    pub too_thin: Vec<String>,
}

/// The joints a run refused for a board too thin for hardware, in words.
fn thin_lines(panels: &[Panel], run: &Plan) -> Vec<String> {
    let name = |id: u32| panels.iter().find(|p| p.id == id).map(|p| p.name.clone()).unwrap_or_else(|| format!("part {id}"));
    run.too_thin.iter().map(|(source, mate, thick)| format!("{} → {} ({:.1} mm board)", name(*source), name(*mate), thick)).collect()
}

/// The warning for joints that got no hardware, or nothing when every joint got its fittings.
pub fn thin_warning(lines: &[String]) -> Option<String> {
    if lines.is_empty() {
        return None;
    }
    Some(format!(
        "no hardware in 1/2\" board - {} {} left without cams or dowels: {}",
        lines.len(),
        if lines.len() == 1 { "joint" } else { "joints" },
        lines.join(", ")
    ))
}

/// `0 camlocks`, `1 camlock`, `46 camlocks` — the shop's plural, not a naive `s`.
fn plural(n: usize, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

impl Outcome {
    /// The status line, in the ribbon's voice.
    ///
    /// Every count is always reported: the bores are the engine's answer, the fittings are what the shop ordered, and
    /// the stations are what the drawing now shows. A reader who sees only one of the three cannot tell a doubled joint
    /// from a missing one.
    pub fn message(&self) -> String {
        let base = self.counts();
        match thin_warning(&self.too_thin) {
            Some(warning) => format!("{warning}. {base}"),
            None => base,
        }
    }

    /// Whether something the operator must act on was left undone.
    pub fn is_warning(&self) -> bool {
        !self.too_thin.is_empty()
    }

    fn counts(&self) -> String {
        if self.panels == 0 {
            return "no boards to count - a flat-pack carcass needs two boards meeting".to_owned();
        }
        if self.holes == 0 {
            return format!("{} panels, no bore fitted on them", self.panels);
        }
        let mut fittings = format!("{} and {}", plural(self.cams, "camlock"), plural(self.dowels, "dowel"));
        if self.pins > 0 {
            fittings.push_str(&format!(" and {}", plural(self.pins, "shelf pin")));
        }
        let short = if self.drawn == self.stations { String::new() } else { format!(", {} markers drawn", self.drawn) };
        // Which rule set drilled this run, and the one thing about it a reader of the count needs: "eleven, not
        // four" is the same drawing under a different rule, so the rule has to be on the line.
        let mut rule = match self.standard {
            Some(standard) => format!("; rule set {standard}"),
            None => String::new(),
        };
        if !self.rule.is_empty() {
            rule.push_str(&format!("; {}", self.rule));
        }
        format!(
            "{} at {} stations ({} holes{}{}; engine: retried {}, dropped {}, unbanded {}, unported {}, unparsed {})",
            fittings, self.stations, self.holes, short, rule, self.retried, self.dropped, self.unbanded, self.unported, self.unparsed
        )
    }
}

/// Run the vendor's engine over the selected bodies - or all of them when nothing is selected - and draw one block
/// per station (fastener) it fits.
pub fn calc(app: &mut crate::SolveApp) -> Outcome {
    calc_keep(app, &std::collections::BTreeSet::new())
}

/// [`calc`], keeping the fittings named in `keep` - the ones changed by hand - exactly where they are, and placing by
/// the rule only the rest. One undo step.
pub fn calc_keep(app: &mut crate::SolveApp, keep: &std::collections::BTreeSet<String>) -> Outcome {
    crate::ledger_hand::as_one_step(app, "Calc Camlocks", |app| calc_inner(app, keep))
}

fn calc_inner(app: &mut crate::SolveApp, keep: &std::collections::BTreeSet<String>) -> Outcome {
    let Ok(measured) = app.session.execute("inspect.measure", &json!({})) else {
        return Outcome::default();
    };
    let bodies = boxes(&measured);
    if cams_cleared(app) {
        let _ = crate::ledger_boards::set_ledger_entry(app, CLEARED, json!(false));
    }
    let records = crate::ledger_hand::load(app);
    let (kept, removed): (BTreeMap<String, crate::ledger_hand::Fitting>, BTreeMap<String, crate::ledger_hand::Fitting>) =
        records.into_iter().filter(|(name, _)| keep.contains(name)).partition(|(name, _)| bodies.iter().any(|b| &b.name == name));
    // A fitting deleted by hand stays deleted when the operator keeps their changes: its place in the rule's layout is
    // taken, and its record is kept (with no body) so the next Calc Camlocks still knows.
    let kept_keys: std::collections::BTreeSet<String> = kept.values().chain(removed.values()).map(|f| f.key.clone()).collect();
    // What an earlier click drew is cleared first: a second press redraws the marks, it never adds a second set on top
    // of the first (88 marks had piled up in the 48x72 that way, and every one of them was still listed in the tree).
    // Hand-changed fittings the operator chose to keep stay.
    let earlier: Vec<String> = bodies
        .iter()
        .filter(|body| {
            body.is_marker()
                    && !kept.contains_key(&body.name)
                    && !crate::ledger_handle::is_handle_name(&body.name)
                    // Shelf pins are Calc Pins' (owner, 2026-12-21: cams and pins are separate buttons).
                    && !crate::ledger_pins::is_pin_record(&body.name)
        })
        .map(|body| body.name.clone())
        .collect();
    if !earlier.is_empty() {
        let _ = app.session.execute("solid.remove", &json!({ "bodies": earlier }));
    }
    // The folders go whether or not bodies were left behind: a pass whose markers were deleted by hand, or undone,
    // leaves its `Hardware` standing, and a second one beside it is exactly the stacking this pass must never make.
    clear_folders(app);
    let (panels, run, standard, rule) = match engine(app) {
        Ok(found) => found,
        Err(panels) => {
            // What is left (shelf pins, kept fittings) goes back in its folders.
            refile(app);
            return Outcome { panels, ..Outcome::default() };
        }
    };
    let mut drawn = 0usize;
    /// A carcass has tens of bores. Hundreds means the pairing is wrong, and drawing them would bury the design.
    const MOST_MARKERS: usize = 600;

    // **One marker per station, at the joint.** The engine says which fastener each bore belongs to
    // (`Hole::station`), so the list is grouped by that id rather than by proximity: the bolt and its ⌀10 mate are the
    // same world point, and one cam is three bores. Within a station the block goes on the bore that *is* the joint —
    // `ledger_holes::station_anchor` prefers the mate's pre-hole, i.e. the point where the two boards meet. That is
    // what makes a board which only receives mates (the tabletop: 22 pre-holes and 6 dowel mates, no cup at all)
    // carry a mark, and it puts the cup board's mark on the same point instead of 33 mm in from the seam; a corner
    // no longer collects a pile of blocks either.
    let mut stations: Vec<Station> = Vec::new();
    let mut bores: Vec<Vec<&Hole>> = Vec::new();
    for hole in &run.holes {
        if !panels.iter().any(|panel| panel.id == hole.part_id) {
            continue;
        }
        match stations.iter().position(|station| station.id == hole.station) {
            Some(index) => bores[index].push(hole),
            None => {
                stations.push(Station { id: hole.station, fastener: hole.kind.fastener(), at: [0.0; 3] });
                bores.push(vec![hole]);
            }
        }
    }
    // Each bore at the size the shop set in Ledger's Hardware tab (the fitting drawn and the record kept follow it).
    let placed: Vec<Vec<crate::ledger_fittings::Bore>> = bores
        .iter()
        .map(|group| {
            let mut group: Vec<crate::ledger_fittings::Bore> = group
                .iter()
                .filter_map(|hole| panels.iter().find(|panel| panel.id == hole.part_id).map(|panel| crate::ledger_fittings::bore(panel, hole)))
                .collect();
            crate::ledger_boards::apply_shop_sizes(&mut group);
            group
        })
        .collect();
    for (station, group) in stations.iter_mut().zip(&bores) {
        let Some(anchor) = station_anchor(group.iter().copied()) else {
            continue;
        };
        let Some(panel) = panels.iter().find(|panel| panel.id == anchor.part_id) else {
            continue;
        };
        station.at = hole_at_world(panel, anchor);
        station.fastener = anchor.kind.fastener();
    }

    let mut filed: std::collections::BTreeMap<&'static str, Vec<String>> = std::collections::BTreeMap::new();
    let mut numbers: std::collections::BTreeMap<&'static str, usize> = std::collections::BTreeMap::new();
    let mut coloured: std::collections::BTreeMap<&'static str, Vec<String>> = std::collections::BTreeMap::new();
    // Which fitting of the rule's layout each station is, so a kept hand-changed one is not placed a second time.
    let board_boxes: BTreeMap<String, ([f64; 3], [f64; 3])> = bodies.iter().map(|b| (b.name.clone(), (b.lo, b.hi))).collect();
    let keys = station_keys(&stations, &placed, &bores, &board_boxes);
    let mut made_fittings: Vec<(String, usize)> = Vec::new();
    let mut kept_stations = 0usize;
    for (index, (station, group)) in stations.iter().zip(&placed).enumerate() {
        if drawn >= MOST_MARKERS {
            break;
        }
        if kept_keys.contains(&keys[index]) {
            kept_stations += 1;
            continue;
        }
        let (folder, word) = family_of(station.fastener, &bores[index]);
        let number = numbers.entry(word).or_insert(0);
        *number += 1;
        // A kept fitting holds its name, and so does one deleted by hand (its record stays, so the next Calc Camlocks
        // still knows it was taken out): the new ones count past both.
        while kept.contains_key(&format!("{word} {number}")) || removed.contains_key(&format!("{word} {number}")) {
            *number += 1;
        }
        let name = format!("{word} {number}");
        // The fitting as it is fitted - a housing turned to its bolt, a dowel across the seam - from the station's own
        // bores; the plain block only where the engine left the station without the bore the drawing is placed from.
        let refs: Vec<&crate::ledger_fittings::Bore> = group.iter().collect();
        let created: Vec<String> = match crate::ledger_fittings::fitting_steps(station.fastener, &refs) {
            Some(steps) => match crate::ledger_fittings::draw(app, &name, steps) {
                Some(body) => vec![body],
                None => continue,
            },
            None => {
                let made = app.session.execute(
                    "solid.box",
                    &crate::ledger_fittings::in_mm(json!({
                        "length": MARKER,
                        "width": MARKER,
                        "height": MARKER_DEEP,
                        "center": station.at,
                        "name": name,
                        "body_name": name,
                    })),
                );
                // Only what the kernel actually made is filed: a refused box must not leave a name in a folder, and a
                // name the kernel had to change must be filed under the name the tree now shows.
                let Ok(made) = made else { continue };
                made.get("created_bodies")
                    .and_then(Value::as_array)
                    .map(|list| list.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                    .unwrap_or_else(|| vec![name])
            }
        };
        if created.is_empty() {
            continue;
        }
        coloured.entry(crate::ledger_fittings::colour(station.fastener)).or_default().extend(created.iter().cloned());
        if let Some(first) = created.first() {
            made_fittings.push((first.clone(), index));
        }
        filed.entry(folder).or_default().extend(created);
        drawn += 1;
    }
    // The record the holes follow from now on: each fitting's bores, where it stands, and its joint's line.
    {
        let now = crate::ledger_hand::boxes(app);
        let mut record = kept;
        record.extend(removed);
        // The shelf pins' records stay with their pins.
        for (name, fitting) in crate::ledger_hand::load(app) {
            if crate::ledger_pins::is_pin_record(&name) {
                record.entry(name).or_insert(fitting);
            }
        }
        for (name, index) in &made_fittings {
            let Some(body) = now.get(name).copied() else { continue };
            let group = &placed[*index];
            let refs: Vec<&crate::ledger_fittings::Bore> = group.iter().collect();
            let frames = group
                .iter()
                .map(|b| panels.iter().find(|p| p.name == b.board).map_or(([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]), |p| (p.frame.x, p.frame.y)))
                .collect();
            record.insert(
                name.clone(),
                crate::ledger_hand::Fitting {
                    key: keys[*index].clone(),
                    bores: group.clone(),
                    at: crate::ledger_hand::centre(body),
                    seam: crate::ledger_hand::seam_of(&refs, &board_boxes),
                    frames,
                    flipped: false,
                    hand: false,
                },
            );
        }
        crate::ledger_hand::save(app, &record);
        let thin = thin_lines(&panels, &run);
        let _ = crate::ledger_boards::set_ledger_entry(app, "too_thin", json!(thin));
    }
    let _ = kept_stations;
    for (colour, bodies) in &coloured {
        let _ = app.session.execute("appearance.assign", &json!({ "bodies": bodies, "color": colour }));
    }
    let _ = filed;
    // A shelf on pins never keeps a cam or dowel, even one kept by hand (owner, 2026-12-22).
    crate::ledger_pins::purge_shelf_hardware(app);
    refile(app);
    let count = |fastener: Fastener| stations.iter().filter(|station| station.fastener == fastener).count();
    Outcome {
        holes: run.holes.len(),
        stations: stations.len(),
        drawn,
        cams: count(Fastener::Cam),
        dowels: count(Fastener::Dowel),
        pins: count(Fastener::ShelfPin),
        panels: panels.len(),
        retried: run.retried,
        dropped: run.dropped,
        unbanded: run.unbanded,
        unported: run.unported,
        unparsed: run.unparsed,
        standard,
        rule,
        too_thin: thin_lines(&panels, &run),
    }
}

/// Which fitting of the rule's layout each station is: `source|mate|word|n`, `n` counting along the joint.
fn station_keys(
    stations: &[Station],
    placed: &[Vec<crate::ledger_fittings::Bore>],
    bores: &[Vec<&Hole>],
    boards: &BTreeMap<String, ([f64; 3], [f64; 3])>,
) -> Vec<String> {
    let mut parts: Vec<(String, f64)> = Vec::new();
    for (index, station) in stations.iter().enumerate() {
        let group = &placed[index];
        let source = group.iter().find(|b| b.face == ledger_holes::Face::Edge).or_else(|| group.first()).map(|b| b.board.clone()).unwrap_or_default();
        let mate = group.iter().map(|b| b.board.clone()).find(|b| *b != source).unwrap_or_default();
        let word = family_of(station.fastener, &bores[index]).1;
        let refs: Vec<&crate::ledger_fittings::Bore> = group.iter().collect();
        let seam = crate::ledger_hand::seam_of(&refs, boards);
        let along = station.at[0] * seam[0] + station.at[1] * seam[1] + station.at[2] * seam[2];
        parts.push((format!("{source}|{mate}|{word}"), along));
    }
    let mut out = vec![String::new(); parts.len()];
    for (index, (joint, along)) in parts.iter().enumerate() {
        let n = parts.iter().filter(|(j, a)| j == joint && *a < *along - 0.01).count();
        out[index] = format!("{joint}|{n}");
    }
    out
}

/// What recalculating would give on the design as a resize would leave it: `(cams, dowels, refused joints)`.
pub fn dry_run(app: &crate::SolveApp, after: &[crate::ledger_resize::Box3]) -> (usize, usize, Vec<String>) {
    let bodies: Vec<Box3> = after.iter().map(|b| Box3 { name: b.name.clone(), lo: b.lo, hi: b.hi }).collect();
    let Ok((panels, run, _, _)) = engine_on(app, bodies) else {
        return (0, 0, Vec::new());
    };
    let count = |kind: ledger_holes::HoleKind| run.holes.iter().filter(|hole| hole.kind == kind).count();
    (count(ledger_holes::HoleKind::EdgeBolt), count(ledger_holes::HoleKind::DowelEdge), thin_lines(&panels, &run))
}

/// Whether the design has cams, dowels or hole markers this tab drew - something a resize leaves behind.
pub fn has_markers(app: &mut crate::SolveApp) -> (bool, bool) {
    let Ok(measured) = app.session.execute("inspect.measure", &json!({})) else {
        return (false, false);
    };
    let names: Vec<String> = boxes(&measured).into_iter().map(|b| b.name).collect();
    let fittings =
        names.iter().any(|n| n.starts_with("cam ") || n.starts_with("dowel ") || n.starts_with(WOODEN.word_prefix()) || n.starts_with("pin "));
    let holes = names.iter().any(|n| n.starts_with(crate::ledger_fittings::HOLE_MARKER));
    (fittings, holes)
}

/// The engine's run over the bodies in the drawing - the selected ones, or all of them - leaving out what this tab
/// drew itself. `Err` carries how many panels there were when fewer than two (nothing can be joined).
fn engine(app: &mut crate::SolveApp) -> Result<(Vec<Panel>, Plan, Option<&'static str>, String), usize> {
    let Ok(measured) = app.session.execute("inspect.measure", &json!({})) else {
        return Err(0);
    };
    let bodies = boxes(&measured);
    engine_on(app, bodies)
}

/// [`engine`] over boxes the caller supplies - the design as a resize *would* leave it, for the preview.
fn engine_on(app: &crate::SolveApp, bodies: Vec<Box3>) -> Result<(Vec<Panel>, Plan, Option<&'static str>, String), usize> {
    // A selection narrows the pass to those boards, which is what a person who picked two panels meant. Selected hardware
    // (a cam picked to flip, a foot) narrows nothing: with only that selected, the pass found no boards at all.
    let selected: BTreeSet<String> = app
        .session
        .selection
        .iter()
        .filter_map(|sel| match sel {
            solidcraft_engine::Sel::Body { name } if !is_marker_name(name) && !stays_solid(name) => Some(name.clone()),
            _ => None,
        })
        .collect();
    let current = current();
    // The roles Ledger publishes are the owner's word; a part nobody spoke about carries none and the rule decides.
    let declared_roles = current.as_ref().map(|current| &current.roles);
    // An adjustable shelf sits on pins (Calc Pins), never on cams: it is left out of the joints - and a selection of
    // nothing but adjustable shelves narrows nothing.
    let adjustable = crate::ledger_pins::adjustable_in(app);
    let selected: BTreeSet<String> = selected.into_iter().filter(|name| !adjustable.contains(name)).collect();
    let boards: Vec<Board> = bodies
        .iter()
        .filter(|body| !body.is_marker() && !crate::ledger_designed::is_hardware_body(&body.name))
        .filter(|body| !adjustable.contains(&body.name))
        .filter(|body| selected.is_empty() || selected.contains(&body.name))
        .map(|body| Board {
            name: body.name.clone(),
            lo: body.lo,
            hi: body.hi,
            role: None,
            // The word the parts window stored, matched by the body name Ledger published it under. `None` is
            // Automatic: the rule reads the name first, then the box, exactly as before.
            declared_role: declared_roles.and_then(|roles| roles.get(&body.name).copied()),
            link: None,
            hole_txt: None,
        })
        .collect();
    let mut translation = translate_boards(&boards);
    let mut panels = std::mem::take(&mut translation.panels);
    if panels.len() < 2 {
        return Err(panels.len());
    }
    let construction = current.as_ref().and_then(|current| current.construction);
    let (run, standard, rule) = drill(&mut panels, &translation.roles, construction);
    Ok((panels, run, standard, rule))
}

/// Calc Holes: draw every bore the engine drills as a marker, replacing an earlier press's, and keep the list.
pub fn holes(app: &mut crate::SolveApp) -> crate::ledger_fittings::HolesOutcome {
    crate::ledger_hand::as_one_step(app, "Calc Holes", |app| {
        // A shelf on pins is never drilled for a cam or dowel (owner, 2026-12-22).
        crate::ledger_pins::purge_shelf_hardware(app);
        // Hardware placed before its cutters were left out of the product.
        crate::ledger_designed::take_cutters_out(app);
        holes_inner(app)
    })
}

/// Take the hole markers and the machine list out, leaving the hardware. One undo step.
pub fn clear_holes(app: &mut crate::SolveApp) -> usize {
    crate::ledger_hand::as_one_step(app, "Clear holes", |app| {
        let names: Vec<String> =
            crate::ledger_hand::boxes(app).into_keys().filter(|name| name.starts_with(crate::ledger_fittings::HOLE_MARKER)).collect();
        if !names.is_empty() {
            let _ = app.session.execute("solid.remove", &json!({ "bodies": names }));
        }
        let _ =
            crate::ledger_boards::set_ledger_entry(app, "bores", json!({ "format": "ledger-bores/1", "units": "mm", "holes": [], "cleared": true }));
        refile(app);
        names.len()
    })
}

/// Set by Clear Camlocks, gone with the next Calc Camlocks: this product has no cams on purpose. Without it a design with
/// no recorded fitting reads as one whose cams were never drawn, and Calc Holes drilled the rule's own for hardware that
/// is not there.
const CLEARED: &str = "cams_cleared";

fn cams_cleared(app: &mut crate::SolveApp) -> bool {
    crate::ledger_boards::ledger_meta(app).get(CLEARED).and_then(Value::as_bool).unwrap_or(false)
}

fn is_cam_or_dowel(name: &str) -> bool {
    name.starts_with("cam ") || name.starts_with("dowel ") || name.starts_with(WOODEN.word_prefix())
}

/// Clear Camlocks: every cam and dowel out, with the holes worked out so far (they were for those too). Pins, handles, feet
/// and designed hardware stay. One undo step. Answers what was done, in words, and whether nothing was.
pub fn clear_camlocks(app: &mut crate::SolveApp) -> (String, bool) {
    let Ok(measured) = app.session.execute("inspect.measure", &json!({})) else {
        return ("the design could not be read".to_owned(), true);
    };
    let names: Vec<String> = boxes(&measured).into_iter().filter(|b| b.is_marker() && is_cam_or_dowel(&b.name)).map(|b| b.name).collect();
    let mut records = crate::ledger_hand::load(app);
    let known = records.len();
    records.retain(|name, _| !is_cam_or_dowel(name));
    if names.is_empty() && records.len() == known {
        return ("there are no camlocks to clear".to_owned(), true);
    }
    crate::ledger_hand::as_one_step(app, "Clear Camlocks", |app| {
        if !names.is_empty() {
            let _ = app.session.execute("solid.remove", &json!({ "bodies": names }));
        }
        crate::ledger_hand::save(app, &records);
        let _ = crate::ledger_boards::set_ledger_entry(app, CLEARED, json!(true));
        // Joints refused for a thin board are no longer waiting for hardware.
        let _ = crate::ledger_boards::set_ledger_entry(app, "too_thin", json!([]));
        clear_holes(app);
    });
    let cams = names.iter().filter(|name| name.starts_with("cam ")).count();
    (format!("{} and {} taken out, and the holes cleared", plural(cams, "camlock"), plural(names.len() - cams, "dowel")), false)
}

/// Calc Holes from the fittings as they stand: each one's bores where it was moved to and on the face it was flipped
/// to, every bore checked. `None` when the design has no recorded fitting (an older design, or none drawn yet).
fn holes_from_fittings(app: &mut crate::SolveApp, uncut: usize) -> Option<crate::ledger_fittings::HolesOutcome> {
    let mut records = crate::ledger_hand::load(app);
    // No record at all is an older design (or none drawn yet): the engine's own holes. A record whose fittings were
    // all deleted by hand is not that - it drills none, rather than the rule putting back what was taken out.
    if records.is_empty() && !cams_cleared(app) {
        return None;
    }
    let now = crate::ledger_hand::boxes(app);
    records.retain(|name, _| now.contains_key(name));
    let mut all: Vec<(String, crate::ledger_fittings::Bore)> = Vec::new();
    let mut changed = false;
    for (number, (name, fitting)) in records.iter_mut().enumerate() {
        let here = crate::ledger_hand::centre(now[name]);
        if fitting.moved(here) && !fitting.hand {
            fitting.hand = true;
            changed = true;
        }
        for mut bore in crate::ledger_hand::bores_now(fitting, here) {
            // One station per fitting, numbered afresh: kept fittings and new ones came from different runs.
            bore.station = u32::try_from(number + 1).unwrap_or(u32::MAX);
            all.push((name.clone(), bore));
        }
    }
    if changed {
        let mut every = crate::ledger_hand::load(app);
        for (name, fitting) in &records {
            every.insert(name.clone(), fitting.clone());
        }
        crate::ledger_hand::save(app, &every);
    }
    crate::ledger_designed::refresh(app);
    let placed = crate::ledger_designed::placed(&mut app.session);
    let handles = match app.session.execute("inspect.measure", &json!({})) {
        Ok(measured) => {
            let bodies = boxes(&measured);
            let panels_here = panels_now(&bodies);
            let (mut found, mut wrong) = crate::ledger_handle::bolts(&bodies, &panels_here);
            // Hardware designed in SolidCraft: each placed piece's cutters, in the version that piece was given.
            let (cuts, wrong_cuts) = crate::ledger_designed::holes(&placed, &crate::ledger_designed::list(), &bodies, &panels_here);
            found.extend(cuts);
            wrong.extend(wrong_cuts);
            let (pockets, wrong_pockets) = crate::ledger_designed::pockets(&placed, &crate::ledger_designed::list(), &bodies, &panels_here);
            wrong.extend(wrong_pockets);
            let mut every: Vec<crate::ledger_fittings::Bore> = all.iter().map(|(_, bore)| bore.clone()).collect();
            every.extend(found.iter().cloned());
            every.extend(foot_screws(&bodies, &panels_here));
            wrong.extend(crate::ledger_designed::clashes(&pockets, &every));
            (found, wrong, pockets)
        }
        Err(_) => (Vec::new(), Vec::new(), Vec::new()),
    };
    let mut problems = handles.1;
    for name in records.keys() {
        let mine: Vec<crate::ledger_fittings::Bore> = all.iter().filter(|(n, _)| n == name).map(|(_, b)| b.clone()).collect();
        problems.extend(crate::ledger_hand::check(name, &mine, &now, &all));
    }
    let thin: Vec<String> = crate::ledger_boards::ledger_meta(app)
        .get("too_thin")
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default();
    let blocked = if !problems.is_empty() {
        Some(format!("{} hardware problem(s): {}", problems.len(), problems.join("; ")))
    } else if !thin.is_empty() {
        Some("joints without hardware: a board is 1/2\" or thinner".to_owned())
    } else {
        None
    };
    let mut bores: Vec<crate::ledger_fittings::Bore> = all.into_iter().map(|(_, b)| b).collect();
    bores.extend(handles.0);
    // A foot is screwed to the board it sits under: its ⌀8 × 25 hole is added over whatever the fittings placed.
    if let Ok(measured) = app.session.execute("inspect.measure", &json!({})) {
        let bodies = boxes(&measured);
        bores.extend(foot_screws(&bodies, &panels_now(&bodies)));
    }
    // The sizes set in Ledger's Hardware tab, also over fittings placed before they were changed (owner, 2026-12-18).
    crate::ledger_boards::apply_shop_sizes(&mut bores);
    if bores.is_empty() && handles.2.is_empty() && problems.is_empty() {
        refile(app);
        return Some(crate::ledger_fittings::HolesOutcome {
            nothing: Some("no hardware to make holes for - press Calc Camlocks first".to_owned()),
            uncut,
            ..Default::default()
        });
    }
    let mut outcome = crate::ledger_fittings::mark(app, &bores, &handles.2, blocked);
    outcome.uncut = uncut;
    outcome.too_thin = thin;
    outcome.problems.extend(problems);
    refile(app);
    Some(outcome)
}

fn holes_inner(app: &mut crate::SolveApp) -> crate::ledger_fittings::HolesOutcome {
    let uncut = crate::ledger_fittings::clear_bores(app);
    if let Ok(measured) = app.session.execute("inspect.measure", &json!({})) {
        let earlier: Vec<String> =
            boxes(&measured).into_iter().map(|body| body.name).filter(|name| name.starts_with(crate::ledger_fittings::HOLE_MARKER)).collect();
        if !earlier.is_empty() {
            let _ = app.session.execute("solid.remove", &json!({ "bodies": earlier }));
        }
    }
    if let Some(outcome) = holes_from_fittings(app, uncut) {
        return outcome;
    }
    crate::ledger_designed::refresh(app);
    let placed = crate::ledger_designed::placed(&mut app.session);
    let (panels, run) = match engine(app) {
        Ok((panels, run, _, _)) => (panels, Some(run)),
        // Designed hardware drills a single board too: no joint is needed for it.
        Err(_) if !placed.is_empty() => (Vec::new(), None),
        Err(panels) => {
            refile(app);
            return crate::ledger_fittings::HolesOutcome {
                nothing: Some(if panels == 0 {
                    "no boards to drill".to_owned()
                } else {
                    "no boards to drill - holes join two boards, and only one is here".to_owned()
                }),
                uncut,
                ..Default::default()
            };
        }
    };
    let mut bores: Vec<crate::ledger_fittings::Bore> = run
        .iter()
        .flat_map(|run| run.holes.iter())
        .filter_map(|hole| panels.iter().find(|panel| panel.id == hole.part_id).map(|panel| crate::ledger_fittings::bore(panel, hole)))
        .collect();
    // A foot is screwed to the board it sits under: its ⌀8 × 25 hole is added over the engine's joints; a handle is
    // bolted through the board it stands on.
    let mut problems = Vec::new();
    let mut pockets = Vec::new();
    if let Ok(measured) = app.session.execute("inspect.measure", &json!({})) {
        let bodies = boxes(&measured);
        let panels_here = panels_now(&bodies);
        bores.extend(foot_screws(&bodies, &panels_here));
        let (bolts, wrong) = crate::ledger_handle::bolts(&bodies, &panels_here);
        bores.extend(bolts);
        problems = wrong;
        // Hardware designed in SolidCraft: each placed piece's cutters, in the version that piece was given.
        let (cuts, wrong) = crate::ledger_designed::holes(&placed, &crate::ledger_designed::list(), &bodies, &panels_here);
        bores.extend(cuts);
        problems.extend(wrong);
        let (cutouts, wrong) = crate::ledger_designed::pockets(&placed, &crate::ledger_designed::list(), &bodies, &panels_here);
        problems.extend(wrong);
        problems.extend(crate::ledger_designed::clashes(&cutouts, &bores));
        pockets = cutouts;
    }
    if bores.is_empty() && pockets.is_empty() && problems.is_empty() {
        refile(app);
        return crate::ledger_fittings::HolesOutcome {
            nothing: Some(format!("{} boards, no bore fitted on them", panels.len())),
            uncut,
            ..Default::default()
        };
    }
    let refused = run.as_ref().map(|run| thin_lines(&panels, run)).unwrap_or_default();
    let blocked = if !problems.is_empty() {
        Some(format!("{} hardware problem(s): {}", problems.len(), problems.join("; ")))
    } else {
        (!refused.is_empty()).then(|| "joints without hardware: a board is 1/2\" or thinner".to_owned())
    };
    // The sizes set in Ledger's Hardware tab, also over fittings placed before they were changed (owner, 2026-12-18).
    crate::ledger_boards::apply_shop_sizes(&mut bores);
    let mut outcome = crate::ledger_fittings::mark(app, &bores, &pockets, blocked);
    outcome.uncut = uncut;
    outcome.too_thin = refused;
    outcome.problems.extend(problems);
    refile(app);
    outcome
}

/// File every marker in the design under `Hardware`, one folder per kind - the fittings Calc Camlocks drew and the
/// holes Calc Holes drew together, so neither button's press unfiles the other's.
pub(crate) fn refile(app: &mut crate::SolveApp) {
    clear_folders(app);
    let Ok(measured) = app.session.execute("inspect.measure", &json!({})) else {
        return;
    };
    let mut filed: BTreeMap<&'static str, Vec<String>> = BTreeMap::new();
    for body in boxes(&measured) {
        if let Some(folder) = folder_of(&body.name) {
            filed.entry(folder).or_default().push(body.name);
        }
    }
    file_under_hardware(app, &filed);
}

/// The engine's run over the drawing, with the item's **construction** choosing the rule set.
///
/// The boards say what each part is; Ledger's `current.json` — the item the editor was opened for — says what the
/// whole item is. A desk selects the shop's [`ledger_holes::table_rules::DKS_DESK`] standard, and that is the only
/// thing that turns the SOL-DKS drawing's four cams into the eleven the BOM calls for. Everything else (a cabinet, a
/// table, an island, or no construction at all — an editor started on its own) keeps the vendor's count tables, byte
/// for byte as before.
///
/// Since 2026-12-17 every product is drilled by the shop's rule (the owner): a desk by its standard, anything else - or
/// an item with no construction - by the shop's joints, cams 3" from each end of a joint and cam -> dowel -> cam.
fn drill(panels: &mut [Panel], roles: &[Role], construction: Option<Construction>) -> (Plan, Option<&'static str>, String) {
    if construction == Some(Construction::Desk) {
        if let Some(standard) = Construction::Desk.standard() {
            return run_with(panels, roles, standard);
        }
    }
    let standard = ledger_holes::construction::standard_of(construction);
    (plan_with_standard(panels, &shop_settings(), standard, &[]), Some(standard.name), String::new())
}

/// The engine's settings with what the shop set in Ledger's Hardware tab: where the cam's housing is drilled.
fn shop_settings() -> Settings {
    Settings { cam_centre_mm: crate::ledger_boards::cam_centre(), ..Settings::default() }
}

/// The standard's run, and what a reader must know about the parts it was given.
///
/// The parts are read by [`read_desk`], in the engine both programs share: the role the shop assigned first (a part
/// recorded as `modesty` *is* the modesty, with no geometry test), then the board's own name, and — where the drawing
/// names nothing, which is every imported `Part (n)` — the boxes. Whichever answered is named on the status line
/// beside the board, so a count that changed can be traced to the board that changed it.
fn run_with(panels: &mut [Panel], roles: &[Role], standard: &'static Standard) -> (Plan, Option<&'static str>, String) {
    let read = read_desk(panels, roles);
    let name_of = |id: u32| -> String { panels.iter().find(|panel| panel.id == id).map(|panel| panel.name.clone()).unwrap_or_default() };
    // `role`, `name` or `geometric`: the word is the answer to "why is this board the modesty", and without it
    // eleven cams on a drawing nobody described would look like the button inventing a panel.
    let note = match &read.modesty {
        Some(found) => format!("modesty `{}` ({})", name_of(found.panel), found.source.word()),
        None => "no modesty panel could be named".to_owned(),
    };
    // The modesty's contact set is one no vendor string spells, so its joints only exist once the standard gives it
    // the shop's `固定` where the drawing left it undecided.
    declare_desk_links(panels, &read.declared);
    let run = plan_with_standard(panels, &shop_settings(), standard, &read.declared);
    (run, Some(standard.name), note)
}

/// What Ledger says about the item the editor was opened for.
///
/// `current.json` belongs to Ledger, not to the editor, and it is only a hint: absent, half written, carrying another
/// format marker or a word the shop does not use all mean "nothing declared" — the vendor's tables, which is today's
/// behaviour. Nothing here may fail a pass or block the UI over a file the operator never sees.
#[derive(Debug, Default)]
struct Current {
    /// `desk`, `table`, … — the word the owner set on the item (or the SKU gave it).
    construction: Option<Construction>,
    /// The role each part was assigned, by the body name Ledger published it under. An automatic part is absent.
    roles: BTreeMap<String, Role>,
}

fn current() -> Option<Current> {
    let text = std::fs::read_to_string(crate::ledger_boards::file().with_file_name("current.json")).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    if value.get("format").and_then(Value::as_str) != Some("ledger-current/1") {
        return None;
    }
    let mut roles = BTreeMap::new();
    for part in value.get("parts").and_then(Value::as_array).into_iter().flatten() {
        let (Some(name), Some(role)) = (part.get("name").and_then(Value::as_str), part.get("role").and_then(Value::as_str)) else {
            continue;
        };
        // A word this build does not know is ignored, not turned into a guess.
        if let Some(role) = Role::from_token(role) {
            roles.insert(name.to_owned(), role);
        }
    }
    Some(Current { construction: value.get("construction").and_then(Value::as_str).and_then(Construction::from_token), roles })
}

/// The parts the shop said are a modesty, by name (the parts window).
pub(crate) fn declared_modesty() -> Vec<String> {
    current().map(|current| current.roles.into_iter().filter(|(_, role)| *role == Role::Modesty).map(|(name, _)| name).collect()).unwrap_or_default()
}

/// Whether a browser group is one this pass owns: `Hardware` itself, or a kind folder inside it, **and** holding
/// nothing but this pass's own markers. A folder the operator made and named `Cams` is theirs, and is left alone.
fn is_hardware_folder(group: &solidcraft_engine::doc::BrowserGroup) -> bool {
    let named = group.name == HARDWARE
        || [Fastener::Cam, Fastener::Dowel, Fastener::ShelfPin].iter().any(|f| family(*f).0 == group.name)
        || group.name == WOODEN.folder
        || group.name == LOCKS
        || group.name == HOLES;
    named && group.items.iter().all(|item| is_marker_name(item))
}

/// Remove the folders an earlier pass made, so a re-run never stacks a second `Hardware` beside the first. Every folder
/// of the set is removed in its own right: ungrouping a parent moves its children **up into its place**, so a child left
/// out of the list would survive as a stray `Cams` at the folder's own level.
fn clear_folders(app: &mut crate::SolveApp) {
    let component = app.session.active_component;
    let ids: Vec<u64> = app
        .session
        .doc
        .browser_groups
        .iter()
        .filter(|g| g.component == component && g.folder == "bodies" && is_hardware_folder(g))
        .map(|g| g.id)
        .collect();
    // A parent first would leave its kind folders to be swept too; either order ends with none of them standing.
    for id in ids {
        let _ = app.session.execute("browser.ungroup", &json!({ "group": id }));
    }
}

/// File what the pass drew: one `Hardware` folder in the drawing's Bodies, and a folder per kind nested inside it.
///
/// `browser.group` is the editor's own browser-folder command, so the folders are saved in the design and undone like
/// any other change; a group is keyed by body name, which is exactly what the markers are called. A kind with nothing
/// in it gets no folder — an empty `Holes (0)` row would be clutter pretending to be hardware.
fn file_under_hardware(app: &mut crate::SolveApp, filed: &std::collections::BTreeMap<&'static str, Vec<String>>) {
    if filed.is_empty() {
        return;
    }
    let component = app.session.active_component;
    let Ok(hardware) = app.session.execute("browser.group", &json!({ "folder": "bodies", "component": component, "name": HARDWARE })) else {
        return;
    };
    let Some(parent) = hardware.get("group").and_then(Value::as_u64) else {
        return;
    };
    for (folder, names) in filed {
        let _ = app
            .session
            .execute("browser.group", &json!({ "folder": "bodies", "component": component, "name": folder, "parent": parent, "items": names }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(name: &str, lo: [f64; 3], hi: [f64; 3]) -> Box3 {
        Box3 { name: name.into(), lo, hi }
    }

    #[test]
    fn a_foot_gets_one_screw_into_the_board_above_it() {
        // The desk's front-left corner: a 21 mm foot on the floor, the left side's bottom edge over it.
        let bodies =
            vec![b("foot - front left", [0.44, -458.34, -1.75], [21.78, -437.01, 8.76]), b("side", [1.59, -600.07, 7.01], [20.64, 0.0, 736.6])];
        let screws = foot_screws(&bodies, &panels_from(&bodies, None));
        assert_eq!(screws.len(), 1, "{screws:?}");
        let s = &screws[0];
        assert_eq!(s.board, "side");
        assert_eq!(s.kind, ledger_holes::HoleKind::Screw);
        // Centred on the foot's footprint, entering at the side's own bottom (not the foot's top, 1.75 mm inside it),
        // drilling straight up.
        assert!((s.mouth[0] - 11.11).abs() < 1e-9 && (s.mouth[1] + 447.675).abs() < 1e-9, "{:?}", s.mouth);
        assert!((s.mouth[2] - 7.01).abs() < 1e-6, "{:?}", s.mouth);
        assert_eq!(s.dir, [0.0, 0.0, 1.0]);
        assert_eq!(s.dia, 8.0);
        assert_eq!(s.depth, 25.0);
        // The side stands on its bottom edge: the screw goes into that edge, at one end of the board as the engine's
        // own frame for it reads.
        assert_eq!(s.face, ledger_holes::Face::Edge);
        let panels = panels_from(&bodies, None);
        let side = panels.iter().find(|p| p.name == "side").expect("the side");
        let want = side.frame.to_local(s.mouth)[0] + side.width / 2.0;
        assert!((s.local[0] - want).abs() < 1e-6, "{:?} vs {want}", s.local);
        assert!(s.local[0].abs() < 1e-6 || (s.local[0] - side.width).abs() < 1e-6, "at an end: {:?}", s.local);
    }

    /// Both sides of a desk: each foot screw is at the bottom end of its side and each cam bolt at the top end, in the
    /// same frame the machine list reads - including `side (2)`, which the engine turns over. (An earlier build measured
    /// the screw in a frame of its own and put `side (2)`'s at the top end, beside the cams.)
    #[test]
    fn foot_screws_and_cam_bolts_read_in_the_same_board_frame() {
        let bodies = vec![
            b("top", [0.0, -600.0, 736.6], [1200.0, 0.0, 762.0]),
            b("side", [0.0, -600.0, 7.0], [19.05, 0.0, 736.6]),
            b("side (2)", [1180.95, -600.0, 7.0], [1200.0, 0.0, 736.6]),
            b("foot - front left", [1.0, -470.0, -1.75], [18.0, -440.0, 8.76]),
            b("foot - front right", [1182.0, -470.0, -1.75], [1199.0, -440.0, 8.76]),
        ];
        let (panels, run) = run_on(&bodies).expect("the engine ran");
        let screws = foot_screws(&bodies, &panels);
        assert_eq!(screws.len(), 2, "{screws:?}");
        for name in ["side", "side (2)"] {
            let panel = panels.iter().find(|p| p.name == name).expect("the side");
            let bolts: Vec<f64> = run
                .holes
                .iter()
                .filter(|h| h.part_id == panel.id && h.kind == ledger_holes::HoleKind::EdgeBolt)
                .map(|h| crate::ledger_fittings::bore(panel, h).local[0])
                .collect();
            assert!(!bolts.is_empty(), "{name} has cams into the top");
            let screw = screws.iter().find(|s| s.board == name).expect("its screw").local[0];
            for bolt in bolts {
                assert!((bolt - screw).abs() > panel.width / 2.0, "{name}: bolt at {bolt}, screw at {screw} - same end");
            }
        }
    }

    #[test]
    fn a_foot_under_a_board_lying_flat_screws_into_its_back_face() {
        let bodies = vec![b("foot", [100.0, 100.0, 0.0], [120.0, 120.0, 10.0]), b("bottom", [0.0, 0.0, 10.0], [800.0, 400.0, 29.05])];
        let screws = foot_screws(&bodies, &panels_from(&bodies, None));
        assert_eq!(screws.len(), 1, "{screws:?}");
        assert_eq!(screws[0].face, ledger_holes::Face::Back);
        assert!(screws[0].local[2].abs() < 1e-6, "at the underside: {:?}", screws[0].local);
    }

    #[test]
    fn a_foot_under_nothing_gets_no_screw() {
        let bodies = vec![b("foot - front left", [0.44, -458.34, -1.75], [21.78, -437.01, 8.76])];
        assert!(foot_screws(&bodies, &panels_from(&bodies, None)).is_empty());
    }

    #[test]
    fn the_desks_four_feet_each_screw_into_their_side() {
        // The owner's desk (SOL-DKS-2448), feet and sides only: every foot lands in the side it stands under.
        let bodies = vec![
            b("foot - front left", [0.44, -458.34, -1.75], [21.78, -437.01, 8.76]),
            b("foot - rear left", [0.44, -163.07, -1.75], [21.78, -141.73, 8.76]),
            b("foot - front right", [1177.97, -458.34, -1.75], [1199.31, -437.01, 8.76]),
            b("foot - rear right", [1177.97, -163.07, -1.75], [1199.31, -141.73, 8.76]),
            b("left side", [1.59, -600.07, 7.01], [20.64, 0.0, 736.6]),
            b("right side", [1179.12, -600.08, 7.01], [1198.17, 0.0, 736.6]),
        ];
        let screws = foot_screws(&bodies, &panels_from(&bodies, None));
        assert_eq!(screws.len(), 4, "{screws:?}");
        let left = screws.iter().filter(|s| s.board == "left side").count();
        let right = screws.iter().filter(|s| s.board == "right side").count();
        assert_eq!((left, right), (2, 2), "{screws:?}");
        for s in &screws {
            assert_eq!(s.dia, 8.0);
            assert_eq!(s.depth, 25.0);
            assert_eq!(s.dir, [0.0, 0.0, 1.0]);
        }
    }
}
