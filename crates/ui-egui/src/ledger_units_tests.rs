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
