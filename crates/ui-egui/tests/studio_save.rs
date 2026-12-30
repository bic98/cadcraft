//! What PAULGA Studio's save-document writes to disk. In its own test binary because the engine's
//! I/O hooks are set once per process, and the library's unit tests register a writer that always
//! fails; these are the app's own.
#![cfg(not(target_arch = "wasm32"))]

use cadcraft_engine::Session;
use cadcraft_engine::cmd::file::{IoHooks, set_io};
use cadcraft_ui_egui::studio::tools;
use cadcraft_ui_egui::{CadApp, Services};
use serde_json::{Value, json};

#[path = "support/temp_dir.rs"]
mod temp_dir;

fn tool(app: &mut CadApp, name: &str, parameters: Value) -> Result<Value, String> {
    tools::call(app, &egui::Context::default(), &json!({ "name": name, "parameters": parameters }))
}

fn app() -> CadApp {
    // The files here are this test's own; the app converts DWG in a worker process.
    cadcraft_io::dwg_worker::allow_in_process();
    set_io(IoHooks {
        read: |bytes, name| cadcraft_io::read(bytes, name).map_err(|e| e.to_string()),
        write: |drawing, name| cadcraft_io::write(drawing, name).map_err(|e| e.to_string()),
        plot: Some(|drawing, space, options| cadcraft_io::plotter::plot(drawing, space, options).map_err(|e| e.to_string())),
    });
    CadApp::new(Session::empty(), Services::default())
}

#[test]
fn saving_writes_the_drawing_and_a_picture_or_pdf_is_an_export() {
    let mut app = app();
    app.run("new", json!({})).unwrap();
    tool(&mut app, "run-command", json!({ "command": "circle", "params": { "center": [0, 0], "radius": 5 } })).unwrap();
    let dir = temp_dir::TempDir::new("studio-save");
    let file = |name: &str| dir.path_str(name);
    let drawing = file("a.dxf");
    tool(&mut app, "save-document", json!({ "path": drawing })).unwrap();
    let read = cadcraft_io::read(&std::fs::read(&drawing).unwrap(), "a.dxf").unwrap();
    assert_eq!(read.model.len(), 1, "the circle is in the file");
    for (name, starts) in [("a.pdf", b"%PDF".as_slice()), ("a.png", b"\x89PNG"), ("a.svg", b"<")] {
        let path = file(name);
        tool(&mut app, "save-document", json!({ "path": path })).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(std::fs::read(&path).unwrap().starts_with(starts), "{name} is not one");
    }
    assert_eq!(app.session.state().unwrap().path.as_deref(), Some(drawing.as_str()), "an export leaves the drawing where it is");
}

/// The open drawing as Studio reads it: object counts by type, every layer, every text.
fn contents(app: &mut CadApp) -> [Value; 3] {
    let types = tool(app, "query-entities", json!({ "spaceMode": "model", "limit": 5000 })).unwrap();
    let mut objects: Vec<String> = types["rows"].as_array().unwrap().iter().map(|r| format!("{} {}", r["type"], r["layer"])).collect();
    objects.sort();
    let layers = tool(app, "query-layers", json!({ "counts": true })).unwrap()["items"].clone();
    let found = tool(app, "find-text", json!({ "limit": 5000 })).unwrap();
    let mut texts: Vec<String> = found["texts"].as_array().unwrap().iter().map(|t| format!("{} {} {}", t["layer"], t["text"], t["type"])).collect();
    texts.sort();
    assert!(!objects.is_empty() && !texts.is_empty(), "the drawing has objects and texts to compare");
    [json!(objects), layers, json!(texts)]
}

#[test]
fn a_drawing_studio_opens_saves_and_opens_again_has_the_same_objects_layers_and_texts() {
    let mut app = app();
    let sample = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/apartment.dxf");
    tool(&mut app, "open-document", json!({ "path": sample })).unwrap();
    tool(&mut app, "create-layer", json!({ "name": "주석", "colorIndex": 3 })).unwrap();
    tool(
        &mut app,
        "run-batch",
        json!({ "steps": [
        { "command": "layer.current", "params": { "name": "주석" } },
        { "command": "text", "params": { "at": [0, 0], "text": "거실 A-101", "height": 200 } },
    ] }),
    )
    .unwrap();
    let before = contents(&mut app);
    let dir = temp_dir::TempDir::new("studio-reopen");
    // Each file is written from the one before it: DXF to DWG to DWG to DXF.
    for name in ["a.dwg", "b.dwg", "c.dxf"] {
        let path = dir.path_str(name);
        tool(&mut app, "save-document", json!({ "path": path })).unwrap_or_else(|e| panic!("{name}: {e}"));
        app.run("close", json!({})).unwrap();
        tool(&mut app, "open-document", json!({ "path": path })).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(app.session.state().unwrap().path.as_deref(), Some(path.as_str()));
        assert_eq!(contents(&mut app), before, "{name}");
    }
}
