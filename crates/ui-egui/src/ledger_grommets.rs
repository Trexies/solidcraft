//! Grommets put where the shop puts them (owner, 2026-12-29): the middle of each hole 4-1/2" from the side edges of the
//! top, and 4-1/2" from the face of the modesty - or from the top's back edge where there is none. Left, center and right
//! are ticked each time and stand in one line, and one button moves them across the modesty.
//!
//! The openings face as in the shop's own drawing (SOL-DKS-3684-2D): the left and right ones toward each other, the center
//! one away from the modesty.

use crate::ledger_cams::Box3;
use serde_json::json;
use std::sync::Mutex;

/// From an edge or the modesty's face to the middle of the hole, mm (4-1/2").
pub const FROM: f64 = 114.3;
/// Half the ring's width, mm: a grommet's middle no nearer an edge than this.
const RING: f64 = 38.1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Left,
    Center,
    Right,
}

impl Spot {
    pub const ALL: [Spot; 3] = [Spot::Left, Spot::Center, Spot::Right];
    pub fn label(self) -> &'static str {
        match self {
            Spot::Left => "Left",
            Spot::Center => "Center",
            Spot::Right => "Right",
        }
    }
}

/// What is ticked, kept while the program runs.
pub static TICKED: Mutex<[bool; 3]> = Mutex::new([true; 3]);

/// The top's long side and its depth, as axes.
fn axes(top: &Box3) -> (usize, usize) {
    if top.hi[0] - top.lo[0] >= top.hi[1] - top.lo[1] { (0, 1) } else { (1, 0) }
}

fn flat(b: &Box3) -> bool {
    let size = [0, 1, 2].map(|k| b.hi[k] - b.lo[k]);
    size[2] < 60.0 && size[0] > 150.0 && size[1] > 150.0
}

/// The top meant: the flat board picked, else the highest one, the biggest of those.
fn top_of<'a>(boards: &'a [Box3], picked: &[String]) -> Option<&'a Box3> {
    let area = |b: &Box3| (b.hi[0] - b.lo[0]) * (b.hi[1] - b.lo[1]);
    boards.iter().filter(|b| flat(b)).find(|b| picked.contains(&b.name)).or_else(|| {
        let high = boards.iter().filter(|b| flat(b)).map(|b| b.hi[2]).fold(f64::MIN, f64::max);
        boards.iter().filter(|b| flat(b) && b.hi[2] > high - 5.0).max_by(|a, b| area(a).total_cmp(&area(b)))
    })
}

/// The modesty under a top: an upright board running along it, right under it. One the shop gave that role or name comes
/// first, then the longest.
fn modesty_of<'a>(top: &Box3, boards: &'a [Box3], said: &[String]) -> Option<&'a Box3> {
    let (along, deep) = axes(top);
    let named = |b: &Box3| said.contains(&b.name) || b.name.to_lowercase().contains("modesty");
    boards
        .iter()
        .filter(|b| {
            let long = b.hi[along] - b.lo[along];
            b.hi[deep] - b.lo[deep] < 60.0
                && b.hi[2] - b.lo[2] > 60.0
                && (top.lo[2] - b.hi[2]).abs() < 60.0
                && b.lo[deep] > top.lo[deep] - 1.0
                && b.hi[deep] < top.hi[deep] + 1.0
                && b.hi[along].min(top.hi[along]) - b.lo[along].max(top.lo[along]) > long * 0.9
                && long > (top.hi[along] - top.lo[along]) * 0.5
        })
        .max_by(|a, b| named(a).cmp(&named(b)).then((a.hi[along] - a.lo[along]).total_cmp(&(b.hi[along] - b.lo[along]))))
}

/// Where a grommet goes: the middle of its hole on the top's face, and how far it is turned (radians) from its own drawing,
/// whose opening faces -y.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub at: [f64; 3],
    pub turn: f64,
}

fn facing(axis: usize, sign: f64) -> f64 {
    let dir = if axis == 0 { [sign, 0.0] } else { [0.0, sign] };
    dir[1].atan2(dir[0]) + std::f64::consts::FRAC_PI_2
}

/// The rule. On the roomier side of the modesty, where the person sits; with none, along the back (low) edge.
fn place(top: &Box3, modesty: Option<&Box3>, spot: Spot) -> Result<Place, String> {
    let (along, deep) = axes(top);
    // Out from the modesty (or the back edge) into the top.
    let (line, out) = match modesty {
        Some(m) if m.lo[deep] - top.lo[deep] > top.hi[deep] - m.hi[deep] => (m.lo[deep] - FROM, -1.0),
        Some(m) => (m.hi[deep] + FROM, 1.0),
        None => (top.lo[deep] + FROM, 1.0),
    };
    if line < top.lo[deep] + RING || line > top.hi[deep] - RING {
        return Err(format!(
            "{} is not deep enough for a grommet 4-1/2\" from its {}",
            top.name,
            if modesty.is_some() { "modesty" } else { "back edge" }
        ));
    }
    if top.hi[along] - top.lo[along] < 2.0 * FROM + 2.0 * RING {
        return Err(format!("{} is too short for grommets 4-1/2\" from its sides", top.name));
    }
    let mut at = [0.0, 0.0, top.hi[2]];
    at[deep] = line;
    let turn;
    (at[along], turn) = match spot {
        Spot::Left => (top.lo[along] + FROM, facing(along, 1.0)),
        Spot::Center => ((top.lo[along] + top.hi[along]) / 2.0, facing(deep, out)),
        Spot::Right => (top.hi[along] - FROM, facing(along, -1.0)),
    };
    Ok(Place { at, turn })
}

/// A grommet across the modesty, as far from its other face as it was from this one; with no modesty, the same distance
/// from the top's other edge. `None` when there is no room there. The second answer: whether it turns round too (one whose
/// opening faces the modesty or away from it).
fn across(top: &Box3, modesty: Option<&Box3>, at: [f64; 3], opening: [f64; 2]) -> Option<([f64; 3], bool)> {
    let (_, deep) = axes(top);
    let now = at[deep];
    let then = match modesty {
        Some(m) if now > (m.lo[deep] + m.hi[deep]) / 2.0 => m.lo[deep] - (now - m.hi[deep]),
        Some(m) => m.hi[deep] + (m.lo[deep] - now),
        None => top.lo[deep] + top.hi[deep] - now,
    };
    let mut to = at;
    to[deep] = then;
    (then >= top.lo[deep] + RING - 0.01 && then <= top.hi[deep] - RING + 0.01).then_some((to, opening[deep].abs() > 0.7))
}

/// The middle of the box round these bodies, across the top: a grommet's own middle, as its ring is round and its widest part.
fn middle(app: &mut crate::SolveApp, bodies: &[String]) -> Option<[f64; 2]> {
    let measured = app.session.execute("inspect.measure", &json!({})).ok()?;
    let found: Vec<Box3> = crate::ledger_cams::boxes(&measured).into_iter().filter(|b| bodies.contains(&b.name)).collect();
    let mid = |k: usize| {
        let lo = found.iter().map(|b| b.lo[k]).fold(f64::MAX, f64::min);
        let hi = found.iter().map(|b| b.hi[k]).fold(f64::MIN, f64::max);
        (lo + hi) / 2.0
    };
    (!found.is_empty()).then(|| [mid(0), mid(1)])
}

/// Turn a grommet about the upright, and take its middle from `from` to `to`. Where the turn leaves it is measured, never
/// worked out: Move turns a placed part about the part's own zero, which is the drawing's only for one that came in there, so
/// the first of three landed off the board whenever the top was selected (owner, 2026-12-30). Not where it should be: an error.
fn carry(app: &mut crate::SolveApp, bodies: &[String], from: [f64; 3], to: [f64; 3], turn: f64) -> Result<(), String> {
    let mm = |v: f64| format!("{v} mm");
    let lost = || "the grommet could not be measured".to_owned();
    let turn = turn.rem_euclid(std::f64::consts::TAU);
    if turn > 1e-6 && turn < std::f64::consts::TAU - 1e-6 {
        app.run("solid.move", json!({ "bodies": bodies, "axis": [0, 0, 1], "angle": format!("{} deg", turn.to_degrees().round()) }))?;
    }
    let now = middle(app, bodies).ok_or_else(lost)?;
    let by = [to[0] - now[0], to[1] - now[1], to[2] - from[2]];
    if by.iter().any(|v| v.abs() > 1e-6) {
        app.run("solid.move", json!({ "bodies": bodies, "translate": by.map(mm) }))?;
    }
    let stands = middle(app, bodies).ok_or_else(lost)?;
    if (stands[0] - to[0]).hypot(stands[1] - to[1]) > 0.1 {
        return Err("a grommet did not land where it belongs - nothing was changed".to_owned());
    }
    Ok(())
}

/// One grommet standing in the design.
struct Standing {
    bodies: Vec<String>,
    at: [f64; 3],
    /// The way its opening faces.
    opening: [f64; 2],
}

fn is_grommet(name: &str) -> bool {
    name.trim().to_lowercase().starts_with("grommet")
}

/// The boards, and the grommets among them.
fn look(app: &mut crate::SolveApp) -> (Vec<Box3>, Vec<Standing>) {
    let placed = crate::ledger_designed::placed(&mut app.session);
    let bodies = app.session.execute("inspect.measure", &json!({})).map(|m| crate::ledger_cams::boxes(&m)).unwrap_or_default();
    let designed = crate::ledger_designed::list();
    let grommets = placed
        .iter()
        .filter_map(|piece| {
            let what = designed.iter().find(|d| d.id == piece.id && is_grommet(&d.name))?;
            let t = crate::ledger_designed::standing(piece, what, &bodies)?;
            Some(Standing { bodies: piece.bodies.clone(), at: [t[3][0], t[3][1], t[3][2]], opening: [-t[1][0], -t[1][1]] })
        })
        .collect();
    (crate::ledger_designed::boards_among(&placed, &bodies), grommets)
}

/// Holes worked out before no longer fit: taken out, so an old list never reaches a machine.
fn stale_holes(app: &mut crate::SolveApp) -> &'static str {
    let drawn = crate::ledger_hand::boxes(app).into_keys().any(|name| name.starts_with(crate::ledger_fittings::HOLE_MARKER));
    if drawn {
        crate::ledger_cams::clear_holes(app);
        " - the old holes were cleared, press Calc Holes again"
    } else {
        " - press Calc Holes to cut for them"
    }
}

/// One undo step, and nothing left behind when it fails part way.
fn whole(app: &mut crate::SolveApp, label: &str, work: impl FnOnce(&mut crate::SolveApp) -> Result<String, String>) -> Result<String, String> {
    let steps = app.session.undo.len();
    let done = crate::ledger_hand::as_one_step(app, label, work);
    if done.is_err() && app.session.undo.len() > steps {
        let _ = app.run("edit.undo", json!({}));
    }
    done
}

fn listed(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// Put a grommet at each spot, on the picked top (else the highest one). One undo step.
pub fn add(app: &mut crate::SolveApp, spots: &[Spot]) -> Result<String, String> {
    if spots.is_empty() {
        return Err("tick left, center or right first".to_owned());
    }
    let piece = crate::ledger_designed::list().into_iter().find(|d| is_grommet(&d.name)).ok_or("there is no Grommet in Ledger's Hardware tab")?;
    let picked = crate::ledger_resize::selected(app);
    let (boards, already) = look(app);
    let top = top_of(&boards, &picked).ok_or("no top found - select the board the grommets go in")?.clone();
    let modesty = modesty_of(&top, &boards, &crate::ledger_cams::declared_modesty()).cloned();
    let mut plan = Vec::new();
    for spot in spots {
        plan.push((*spot, place(&top, modesty.as_ref(), *spot)?));
    }
    let taken = |at: &[f64; 3]| already.iter().any(|g| (g.at[2] - at[2]).abs() < 10.0 && (g.at[0] - at[0]).hypot(g.at[1] - at[1]) < 2.0 * RING);
    let (skipped, plan): (Vec<_>, Vec<_>) = plan.into_iter().partition(|(_, place)| taken(&place.at));
    let skipped: Vec<&str> = skipped.iter().map(|(spot, _)| spot.label()).collect();
    if plan.is_empty() {
        return Err(format!("there is already a grommet at {}", listed(&skipped).to_lowercase()));
    }
    whole(app, "Add grommets", |app| {
        for (_, place) in &plan {
            let before: Vec<String> = crate::ledger_designed::placed(&mut app.session).into_iter().map(|p| p.occurrence).collect();
            crate::ledger_designed::insert(app, &piece)?;
            let new = crate::ledger_designed::placed(&mut app.session)
                .into_iter()
                .find(|p| !before.contains(&p.occurrence))
                .ok_or("the grommet did not come in")?;
            let from = [new.transform[3][0], new.transform[3][1], new.transform[3][2]];
            carry(app, &new.bodies, from, place.at, place.turn)?;
        }
        let done: Vec<&str> = plan.iter().map(|(spot, _)| spot.label()).collect();
        let mut line = format!(
            "grommets at {} of {}, 4-1/2\" from {}",
            listed(&done).to_lowercase(),
            top.name,
            modesty.as_ref().map_or("the back edge (no modesty found)".to_owned(), |m| m.name.clone())
        );
        if !skipped.is_empty() {
            line.push_str(&format!("; {} already had one", listed(&skipped).to_lowercase()));
        }
        line.push_str(stale_holes(app));
        Ok(line)
    })
}

/// Move the picked grommets - every one, with none picked - to the other side of the modesty. All of them or none.
pub fn swap(app: &mut crate::SolveApp) -> Result<String, String> {
    let picked = crate::ledger_resize::selected(app);
    let (boards, grommets) = look(app);
    if grommets.is_empty() {
        return Err("there are no grommets to swap".to_owned());
    }
    let some = grommets.iter().any(|g| g.bodies.iter().any(|b| picked.contains(b)));
    let said = crate::ledger_cams::declared_modesty();
    let mut plan = Vec::new();
    let mut by = None;
    for g in grommets.iter().filter(|g| !some || g.bodies.iter().any(|b| picked.contains(b))) {
        let top = boards
            .iter()
            .find(|b| flat(b) && (b.hi[2] - g.at[2]).abs() < 10.0 && (0..2).all(|k| g.at[k] > b.lo[k] && g.at[k] < b.hi[k]))
            .ok_or("a grommet is not on a top")?;
        let modesty = modesty_of(top, &boards, &said);
        let (to, round) = across(top, modesty, g.at, g.opening)
            .ok_or_else(|| format!("no room on the other side of {} - nothing was moved", modesty.map_or(top.name.as_str(), |m| m.name.as_str())))?;
        by = by.or(modesty.map(|m| m.name.clone()));
        plan.push((g, to, if round { std::f64::consts::PI } else { 0.0 }));
    }
    whole(app, "Swap grommets", |app| {
        for (g, to, turn) in &plan {
            carry(app, &g.bodies, g.at, *to, *turn)?;
        }
        let n = plan.len();
        Ok(format!(
            "{n} {} moved to the other side of {}{}",
            if n == 1 { "grommet" } else { "grommets" },
            by.as_deref().unwrap_or("the top (no modesty found)"),
            stale_holes(app)
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::{FRAC_PI_2, PI};

    fn board(name: &str, lo: [f64; 3], hi: [f64; 3]) -> Box3 {
        Box3 { name: name.into(), lo, hi }
    }

    /// SOL-DKS-3684-2D, from the shop's drawing: a 82-3/4 x 35-1/2 in top, sides, and the modesty 22-1/2 in from the front.
    fn desk() -> Vec<Box3> {
        let i = 25.4;
        vec![
            board("Top", [0.0, -35.5 * i, 29.0 * i], [82.75 * i, 0.0, 30.0 * i]),
            board("Left Side", [0.078 * i, -34.5 * i, 0.0], [0.828 * i, 0.0, 29.0 * i]),
            board("Right Side", [81.922 * i, -34.5 * i, 0.0], [82.672 * i, 0.0, 29.0 * i]),
            board("Part (4)", [0.828 * i, -23.25 * i, 0.0], [81.922 * i, -22.5 * i, 29.0 * i]),
        ]
    }

    #[test]
    fn grommets_stand_in_line_off_the_sides_and_the_modesty() {
        let boards = desk();
        let top = top_of(&boards, &[]).unwrap();
        let modesty = modesty_of(top, &boards, &[]).unwrap();
        assert_eq!((top.name.as_str(), modesty.name.as_str()), ("Top", "Part (4)"));
        let line = (-22.5 + 4.5) * 25.4;
        for (spot, x, turn) in [(Spot::Left, 4.5, FRAC_PI_2), (Spot::Center, 41.375, PI), (Spot::Right, 78.25, 3.0 * FRAC_PI_2)] {
            let p = place(top, Some(modesty), spot).unwrap();
            assert!((p.at[0] - x * 25.4).abs() < 1e-6 && (p.at[1] - line).abs() < 1e-6 && (p.at[2] - 762.0).abs() < 1e-6, "{p:?}");
            assert!((p.turn.rem_euclid(2.0 * PI) - turn).abs() < 1e-9, "{spot:?} {p:?}");
        }
        // No modesty: off the back edge.
        let p = place(top, None, Spot::Left).unwrap();
        assert!((p.at[1] - (-35.5 + 4.5) * 25.4).abs() < 1e-6);
        // Too shallow is said, not squeezed in.
        assert!(place(&board("shelf", [0.0; 3], [900.0, 151.0, 25.0]), None, Spot::Left).is_err());
    }

    #[test]
    fn they_swap_across_the_modesty_and_back() {
        let boards = desk();
        let (top, modesty) = (&boards[0], &boards[3]);
        let at = place(top, Some(modesty), Spot::Center).unwrap().at;
        let (there, round) = across(top, Some(modesty), at, [0.0, 1.0]).unwrap();
        assert!(round && (there[1] - (-23.25 - 4.5) * 25.4).abs() < 1e-6 && there[0] == at[0]);
        let (back, _) = across(top, Some(modesty), there, [0.0, -1.0]).unwrap();
        assert!((back[1] - at[1]).abs() < 1e-6);
        assert!(!across(top, Some(modesty), at, [1.0, 0.0]).unwrap().1, "one facing along the top keeps facing in");
        // A modesty at the very back leaves no room behind it.
        let flush = board("Modesty", [20.0, -900.0, 0.0], [2080.0, -881.0, 736.0]);
        assert!(across(top, Some(&flush), at, [0.0, 1.0]).is_none());
    }

    /// One that came in away from the drawing's zero (the top was selected) still turns and lands where it is sent.
    #[test]
    fn a_grommet_that_came_in_on_the_board_lands_where_it_belongs() {
        let path = std::env::temp_dir().join(format!("ledger-grommet-{}.solidcraft", std::process::id()));
        let path = path.to_string_lossy().into_owned();
        let mut h = crate::scenario::Harness::new();
        h.app
            .run(
                "solid.cylinder",
                json!({ "base": [0, 0, 0], "axis": [0, 0, 1], "diameter": "76 mm", "height": "6 mm", "body_name": "Grommet Ring" }),
            )
            .unwrap();
        h.app.run("file.save_as", json!({ "path": path, "overwrite": true })).unwrap();
        for (at, turn) in
            [([0.0; 3], FRAC_PI_2), ([838.0, -305.0, 762.0], FRAC_PI_2), ([838.0, -305.0, 762.0], PI), ([838.0, -305.0, 762.0], 3.0 * FRAC_PI_2)]
        {
            let mut h = crate::scenario::Harness::new();
            h.app.run("component.insert_design", json!({ "path": path, "name": "Grommet v1", "translate": at })).unwrap();
            let bodies = vec!["Grommet Ring".to_owned()];
            let to = [114.3, -114.3, 762.0];
            carry(&mut h.app, &bodies, at, to, turn).unwrap();
            let now = middle(&mut h.app, &bodies).unwrap();
            assert!((now[0] - to[0]).abs() < 0.01 && (now[1] - to[1]).abs() < 0.01, "{at:?} {turn}: {now:?}");
            // And again from there, as Swap does.
            carry(&mut h.app, &bodies, to, [114.3, -500.0, 762.0], PI).unwrap();
        }
        let _ = std::fs::remove_file(&path);
    }
}
