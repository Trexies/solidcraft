//! Hardware is the same size in a design shown in inches as in one shown in millimetres, whichever came first, the
//! hardware or the switch (shop report, 2026-12-23: a 15 mm cam came out 15 inches across).

use serde_json::json;
use std::collections::BTreeMap;

type Boxes = BTreeMap<String, [f64; 6]>;

fn boxes(app: &mut crate::SolveApp) -> Boxes {
    let measured = app.session.execute("inspect.measure", &json!({})).unwrap();
    let at = |b: &serde_json::Value, k: &str, i: usize| b["bbox"][k][i].as_f64().unwrap();
    measured["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            let lo_hi = [at(b, "min", 0), at(b, "min", 1), at(b, "min", 2), at(b, "max", 0), at(b, "max", 1), at(b, "max", 2)];
            (b["name"].as_str().unwrap().to_owned(), lo_hi)
        })
        .collect()
}

/// A cabinet of 19.05 board with a loose shelf, its corners as points (always millimetres) and sizes with their unit.
fn cabinet() -> crate::scenario::Harness {
    let mut h = crate::scenario::Harness::new();
    for (name, lo, size) in [
        ("side - left", [0.0, 0.0, 0.0], [19.05, 400.0, 800.0]),
        ("side - right", [780.95, 0.0, 0.0], [19.05, 400.0, 800.0]),
        ("bottom", [19.05, 0.0, 0.0], [761.9, 400.0, 19.05]),
        ("top", [0.0, 0.0, 800.0], [800.0, 400.0, 25.4]),
        ("shelf", [19.05, 0.0, 400.0], [761.9, 400.0, 19.05]),
    ] {
        let mm = |v: f64| format!("{v} mm");
        h.app.run("solid.box", json!({"corner": lo, "length": mm(size[0]), "width": mm(size[1]), "height": mm(size[2]), "body_name": name})).unwrap();
    }
    h
}

fn pick(app: &mut crate::SolveApp, name: &str) {
    app.session.selection = vec![solidcraft_engine::Sel::Body { name: name.to_owned() }];
}

/// Every tool that draws or cuts by a size, one after the other: what stood after each.
fn work(app: &mut crate::SolveApp) -> Vec<(&'static str, Boxes)> {
    let mut out = Vec::new();
    crate::ledger_cams::calc(app);
    out.push(("Calc Camlocks", boxes(app)));
    let cams: Vec<String> = boxes(app).into_keys().filter(|name| name.starts_with("cam ")).take(2).collect();
    assert_eq!(crate::ledger_hand::flip(app, &cams).done.len(), 2);
    out.push(("flip", boxes(app)));
    // As Ledger sends a turned board: about a point, whose bare numbers are millimetres.
    app.run("solid.move", json!({"bodies": ["top"], "axis": [0.0, 0.0, 1.0], "angle": 180.0, "center": [400.0, 200.0, 812.7]})).unwrap();
    out.push(("a turned board", boxes(app)));
    pick(app, "side - left");
    crate::ledger_insert::add(app, crate::ledger_insert::Add::Handle).unwrap();
    out.push(("a handle", boxes(app)));
    for (what, kind) in [("Calc Pins", crate::ledger_pins::Kind::Adjustable), ("locking pins", crate::ledger_pins::Kind::Locking)] {
        pick(app, "shelf");
        crate::ledger_pins::calc(app, kind);
        out.push((what, boxes(app)));
    }
    crate::ledger_cams::holes(app);
    out.push(("Calc Holes", boxes(app)));
    let now = crate::ledger_resize::boxes(app);
    let plan = crate::ledger_resize::plan_all(&now, &["top".to_owned()], 19.05).unwrap();
    crate::ledger_resize::apply(app, &plan).unwrap();
    out.push(("another thickness", boxes(app)));
    let board = crate::ledger_boards::Board {
        path: Vec::new(),
        material: "Asian Night".to_owned(),
        colour: "#424242".to_owned(),
        width: 2743.0,
        height: 1524.0,
        thickness: 19.05,
        density_g_cm3: None,
        folder: None,
    };
    crate::ledger_boards::insert(app, &board, (700.0, 300.0)).unwrap();
    out.push(("a new board", boxes(app)));
    out
}

/// What differs, in words; empty when nothing does.
fn differences(when: &str, a: &Boxes, b: &Boxes) -> Vec<String> {
    let mut out = Vec::new();
    if a.keys().ne(b.keys()) {
        out.push(format!("{when}: {} bodies became {}", a.len(), b.len()));
    }
    for (name, was) in a {
        let Some(now) = b.get(name) else { continue };
        if was.iter().zip(now).any(|(x, y)| (x - y).abs() > 1e-4) {
            let size = |c: &[f64; 6]| c.map(|v| (v * 1e4).round() / 1e4);
            out.push(format!("{when}: {name} {:?} -> {:?}", size(was), size(now)));
        }
    }
    out
}

#[test]
fn hardware_put_in_an_inch_design_is_its_own_size() {
    let mut mm = cabinet();
    let want = work(&mut mm.app);
    assert!(want[0].1.len() > 8 && want[6].1.len() > want[5].1.len(), "hardware and holes were drawn");
    let mut inches = cabinet();
    inches.app.run("document.units", json!({"units": "in"})).unwrap();
    let got = work(&mut inches.app);
    let bad: Vec<String> = want.iter().zip(&got).flat_map(|((when, a), (_, b))| differences(when, a, b)).collect();
    assert!(bad.is_empty(), "{} wrong, first: {:#?}", bad.len(), &bad[..bad.len().min(12)]);
}

#[test]
fn hardware_already_in_a_design_keeps_its_size_when_the_units_change() {
    let mut h = cabinet();
    let want = work(&mut h.app).pop().unwrap().1;
    for units in ["in", "mm", "in"] {
        h.app.run("document.units", json!({"units": units})).unwrap();
        let bad = differences(units, &want, &boxes(&mut h.app));
        assert!(bad.is_empty(), "{} wrong, first: {:#?}", bad.len(), &bad[..bad.len().min(12)]);
    }
}

/// Hardware designed as its own SolidCraft design comes in at its own size too, whatever units either design shows.
#[test]
fn designed_hardware_comes_in_at_its_own_size() {
    let file = std::env::temp_dir().join(format!("ledger-units-{}.solidcraft", std::process::id()));
    for theirs in ["mm", "in"] {
        let mut part = crate::scenario::Harness::new();
        part.app.run("parameters.add", json!({"name": "w", "expression": "12", "unit": ""})).unwrap();
        part.app.run("solid.cylinder", json!({"diameter": 20, "height": "w", "body_name": "clamp"})).unwrap();
        part.app.run("document.units", json!({"units": theirs})).unwrap();
        part.app.run("file.save_as", json!({"path": file.to_string_lossy(), "overwrite": true})).unwrap();
        let mut h = cabinet();
        h.app.run("document.units", json!({"units": "in"})).unwrap();
        h.app.run("component.insert_design", json!({"path": file.to_string_lossy(), "name": "Clamp v1"})).unwrap();
        for units in ["in", "mm", "in"] {
            h.app.run("document.units", json!({"units": units})).unwrap();
            let all = boxes(&mut h.app);
            let (_, b) = all.iter().find(|(name, _)| name.starts_with("clamp")).expect("the clamp");
            assert!((b[3] - b[0] - 20.0).abs() < 0.01 && (b[5] - b[2] - 12.0).abs() < 0.01, "{theirs} part in {units}: {b:?}");
        }
    }
    let _ = std::fs::remove_file(&file);
}

/// By hand, the pop-up electrical module (owner, 2026-12-29): `LEDGER_MODULE_MAKE=<file>` models it, and
/// `LEDGER_MODULE_PLACE="<design>|<board>|<out>|<dx>|<dy>;..."` puts the published one in each design's board, that far from
/// the middle, and runs Calc Holes. `LEDGER_BOARDS` names the data folder's `boards.json`.
#[test]
fn a_module_by_hand() {
    let mm = |v: f64| format!("{v} mm");
    if let Ok(file) = std::env::var("LEDGER_MODULE_MAKE") {
        let mut h = crate::scenario::Harness::new();
        let end = (247.65 + 13.6) / 2.0;
        for (name, middle, size) in [
            ("Module Plate", [0.0, 0.0, 1.0], [286.0, 122.0, 2.0]),
            ("Module Box", [0.0, 0.0, -28.0], [245.0, 107.0, 56.0]),
            ("cut pocket 1", [0.0, 0.0, -28.0], [247.65, 109.5375, 66.0]),
            ("cut pocket 2", [-end, 0.0, -8.89 / 2.0], [13.6, 109.5375, 8.89]),
            ("cut pocket 3", [end, 0.0, -8.89 / 2.0], [13.6, 109.5375, 8.89]),
        ] {
            let lo = [0, 1, 2].map(|k| middle[k] - size[k] / 2.0);
            h.app
                .run("solid.box", json!({"corner": lo, "length": mm(size[0]), "width": mm(size[1]), "height": mm(size[2]), "body_name": name}))
                .unwrap();
        }
        h.app.run("appearance.assign", json!({"bodies": ["Module Plate"], "color": "#C9CCD0"})).unwrap();
        h.app.run("appearance.assign", json!({"bodies": ["Module Box"], "color": "#1A1A1A"})).unwrap();
        h.app.run("file.save_as", json!({"path": file, "overwrite": true})).unwrap();
        println!("MADE {:?}", boxes(&mut h.app));
    }
    for job in std::env::var("LEDGER_MODULE_PLACE").unwrap_or_default().split(';').filter(|job| !job.is_empty()) {
        let [design, board, out, dx, dy] = job.split('|').collect::<Vec<_>>()[..] else { panic!("{job}") };
        let mut h = crate::scenario::Harness::new();
        if design == "square" {
            h.app
                .run(
                    "solid.box",
                    json!({"corner": [0.0, 0.0, 736.6], "length": mm(1524.0), "width": mm(762.0), "height": mm(25.4), "body_name": board}),
                )
                .unwrap();
        } else {
            h.app.run("doc.open", json!({"path": design})).unwrap();
        }
        let piece =
            crate::ledger_designed::list().into_iter().find(|d| d.cutters.iter().any(|c| c.across.is_some())).expect("the module is published");
        pick(&mut h.app, board);
        println!("{}", crate::ledger_designed::insert(&mut h.app, &piece).unwrap());
        let placed = crate::ledger_designed::placed(&mut h.app.session);
        assert!(!placed[0].bodies.is_empty() && placed[0].bodies.iter().all(|body| !body.starts_with("cut")), "{:?}", placed[0].bodies);
        let by = [dx.parse::<f64>().unwrap(), dy.parse::<f64>().unwrap(), 0.0];
        if by != [0.0; 3] {
            h.app.run("solid.move", json!({"bodies": placed[0].bodies, "translate": by.map(mm)})).unwrap();
        }
        let placed = crate::ledger_designed::placed(&mut h.app.session);
        println!("AT {:?} {:?}", placed[0].transform[3], placed[0].bodies);
        let outcome = crate::ledger_cams::holes(&mut h.app);
        println!("HOLES {}", outcome.message());
        println!("POCKETS {}", crate::ledger_boards::ledger_meta(&mut h.app)["bores"]["pockets"]);
        h.app.run("file.save_as", json!({"path": out, "overwrite": true})).unwrap();
    }
}

/// By hand, the grommet buttons on real designs: `LEDGER_GROMMETS="<design>|<out>;..."`: all three, holes, swapped, holes,
/// swapped back; undone after each.
#[test]
fn grommets_by_hand() {
    use crate::ledger_grommets::{Spot, add, swap};
    for job in std::env::var("LEDGER_GROMMETS").unwrap_or_default().split(';').filter(|job| !job.is_empty()) {
        let (design, out) = job.split_once('|').unwrap();
        let mut h = crate::scenario::Harness::new();
        h.app.run("doc.open", json!({"path": design})).unwrap();
        // With LEDGER_GROMMETS_MERGE, the loose edgebanding joined to its boards, as the button does.
        if std::env::var("LEDGER_GROMMETS_MERGE").is_ok() {
            println!("BEFORE {}", crate::ledger_cams::holes(&mut h.app).message());
            let by_board = |app: &mut crate::SolveApp| {
                let mut n = std::collections::BTreeMap::<String, usize>::new();
                for hole in crate::ledger_boards::ledger_meta(app)["bores"]["holes"].as_array().into_iter().flatten() {
                    *n.entry(hole["board"].to_string()).or_default() += 1;
                }
                n
            };
            println!("LOOSE {} BOARDS {:?}", crate::ledger_edgeband::loose(&mut h.app), by_board(&mut h.app));
            println!("MERGE {:?}", crate::ledger_edgeband::merge(&mut h.app));
            println!("MERGED {}", crate::ledger_cams::holes(&mut h.app).message());
            println!("LOOSE {} BOARDS {:?}", crate::ledger_edgeband::loose(&mut h.app), by_board(&mut h.app));
        }
        let start = boxes(&mut h.app).len();
        let pockets = |app: &mut crate::SolveApp| {
            let meta = crate::ledger_boards::ledger_meta(app)["bores"]["pockets"].clone();
            meta.as_array().map(|p| p.iter().map(|p| format!("{} {} {}..{}", p["board"], p["hardware"], p["from"], p["to"])).collect::<Vec<_>>())
        };
        // `<out>!` starts with the top selected, as a person does it.
        let (out, pick) = out.strip_suffix('!').map_or((out, false), |out| (out, true));
        let tops: Vec<String> = boxes(&mut h.app).into_keys().filter(|n| n.to_lowercase().contains("top")).collect();
        if pick {
            h.app.session.selection = tops.iter().take(1).map(|name| solidcraft_engine::Sel::Body { name: name.clone() }).collect();
        }
        println!("== {design} picked {pick} tops {tops:?}\nADD {:?}", add(&mut h.app, &Spot::ALL));
        for (name, b) in boxes(&mut h.app).into_iter().filter(|(n, _)| n.starts_with("Grommet Ring") || tops.contains(n)) {
            println!("AT {name} {b:.1?}");
        }
        println!("AGAIN {:?}", add(&mut h.app, &Spot::ALL));
        println!("{}\n{:#?}", crate::ledger_cams::holes(&mut h.app).message(), pockets(&mut h.app));
        println!("SWAP {:?}", swap(&mut h.app));
        println!("STALE {:?}", pockets(&mut h.app));
        println!("{}\n{:#?}", crate::ledger_cams::holes(&mut h.app).message(), pockets(&mut h.app));
        h.app.run("file.save_as", json!({"path": out, "overwrite": true})).unwrap();
        println!("BACK {:?}", swap(&mut h.app));
        println!("{}\n{:#?}", crate::ledger_cams::holes(&mut h.app).message(), pockets(&mut h.app));
        for _ in 0..6 {
            let _ = h.app.run("edit.undo", json!({}));
        }
        println!("UNDONE {} bodies, {start} at first", boxes(&mut h.app).len());
    }
}

/// Clear Camlocks (owner, 2026-12-30): they go with their holes, Calc Holes does not drill for them after, and Calc Camlocks
/// brings back the same ones without asking about changes by hand.
#[test]
fn cleared_camlocks_are_not_drilled_and_come_back() {
    let mut h = cabinet();
    let app = &mut h.app;
    crate::ledger_cams::calc(app);
    let cams = |app: &mut crate::SolveApp| boxes(app).into_keys().filter(|n| n.starts_with("cam ") || n.contains("dowel ")).collect::<Vec<_>>();
    let holes = |app: &mut crate::SolveApp| crate::ledger_boards::ledger_meta(app)["bores"]["holes"].as_array().map_or(0, Vec::len);
    let first = cams(app);
    crate::ledger_cams::holes(app);
    let drilled = holes(app);
    assert!(first.len() > 3 && drilled > first.len());
    let steps = app.session.undo.len();
    let (line, warn) = crate::ledger_cams::clear_camlocks(app);
    assert!(!warn && app.session.undo.len() == steps + 1, "{line}");
    assert!(cams(app).is_empty() && holes(app) == 0);
    crate::ledger_cams::holes(app);
    assert!(holes(app) + first.len() <= drilled, "{} holes for cams that are gone", holes(app));
    assert!(crate::ledger_cams::clear_camlocks(app).1, "nothing left to clear");
    assert!(crate::ledger_hand::hand_changed(app).is_empty());
    crate::ledger_cams::calc(app);
    assert_eq!(cams(app), first);
    crate::ledger_cams::holes(app);
    assert_eq!(holes(app), drilled);
}
