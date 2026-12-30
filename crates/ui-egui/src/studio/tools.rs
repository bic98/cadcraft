//! The tools PAULGA Studio runs in this program. Each one is a thin face on registered commands,
//! so Studio can do nothing the command line cannot, and every change is an ordinary undo step.
//!
//! [`call`] is the single entry: the control method `studio.tool` and the command of the same
//! name both go through it, with the same checks.

use serde_json::{Map, Value, json};

use crate::CadApp;

/// What a tool does to the drawing; Studio asks its operator before a `Change`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Read,
    Change,
    /// Runs code Studio sent. Only with the authorization Studio's bridge puts on that one
    /// request ([`authorize`]), never from a parameter.
    Script,
}

pub struct Tool {
    pub name: &'static str,
    pub access: Access,
    pub domain: &'static str,
    pub risk: &'static str,
    pub description: &'static str,
    /// The parameters as JSON Schema properties: `(name, type, description)`.
    pub params: &'static [(&'static str, &'static str, &'static str)],
}

const fn read(name: &'static str, domain: &'static str, description: &'static str, params: &'static [(&'static str, &'static str, &'static str)]) -> Tool {
    Tool { name, access: Access::Read, domain, risk: "low", description, params }
}

const fn change(
    name: &'static str,
    domain: &'static str,
    risk: &'static str,
    description: &'static str,
    params: &'static [(&'static str, &'static str, &'static str)],
) -> Tool {
    Tool { name, access: Access::Change, domain, risk, description, params }
}

/// Every tool, in the order `get-capabilities` lists them. Studio's allowlist for this program
/// (`CadPlatform::PaulgaCad` in its `cad/protocol.rs`) names exactly these.
pub const TOOLS: &[Tool] = &[
    read("get-capabilities", "system", "List the tools PAULGA CAD runs for PAULGA Studio.", &[]),
    read("get-context", "document", "The open drawings and the active one: name, path, space, current layer, extents, view, object counts.", &[]),
    read(
        "inspect-drawing",
        "document",
        "Full summary of the active drawing: entity counts, extents, layers, styles, blocks, layouts, selection, undo history.",
        &[("entities", "boolean", "Include entities with handles and geometry (default false)."), ("limit", "integer", "Most entities returned.")],
    ),
    read(
        "find-text",
        "data",
        "Find texts in the drawing (TEXT, MTEXT, block attributes, multileaders) filtered by substring, layer, or window.",
        &[
            ("contains", "string", "Case-insensitive substring filter."),
            ("layer", "string", "Optional layer filter."),
            ("window", "array", "Optional [[x0,y0],[x1,y1]] window in drawing units."),
            ("limit", "integer", "Page size (default 200)."),
            ("offset", "integer", "Items to skip."),
        ],
    ),
    read(
        "get-selection",
        "object",
        "Handles of the selected objects; with `geometry`, their layers and geometry too.",
        &[
            ("geometry", "boolean", "Also return each object's layer and geometry (default false)."),
            ("limit", "integer", "Most objects returned with geometry (default 200)."),
            ("idsFilePath", "string", "PAULGA Studio's new selection id file (software-snapshots/<uuid>.ids): the whole selection is written there and only counts are returned."),
        ],
    ),
    read(
        "query-entities",
        "data",
        "Objects with handles, layers and geometry, a page at a time.",
        &[
            ("type", "string", "Only this object type (Line, Circle, Polyline, Text…)."),
            ("layer", "string", "Only this layer."),
            ("selected", "boolean", "Only the selected objects."),
            ("window", "array", "[[x0,y0],[x1,y1]] in drawing units."),
            ("crossing", "boolean", "With `window`: objects that touch it (default) or lie inside it (false)."),
            ("limit", "integer", "Page size (default 200, at most 5000)."),
            ("offset", "integer", "Objects to skip."),
            ("boundsMinX", "number", "With boundsMinY/MaxX/MaxY: a box in millimetres (PAULGA Studio's drawing tools; answers `rows` as the AutoCAD plugin does)."),
            ("boundsMinY", "number", "See boundsMinX."),
            ("boundsMaxX", "number", "See boundsMinX."),
            ("boundsMaxY", "number", "See boundsMinX."),
            ("boundsMode", "string", "`inside` (default) or `intersects`."),
            ("types", "array", "Only these types, in the AutoCAD plugin's words (Line, Polyline, Arc, Circle, BlockReference, Text, MText, Dimension…)."),
            ("layers", "array", "Only these layers."),
            ("spaceMode", "string", "`model` (default) or `paper` (the open layout)."),
        ],
    ),
    read(
        "capture-drawing-vector",
        "data",
        "Geometry records of exact handles (`scope: handles`) or of the space, in drawing units, as the AutoCAD plugin writes them: line, polyline, circle, arc, block_reference, dimension, text, mtext.",
        &[
            ("scope", "string", "`handles` (the given handles) or `current_view` (the space)."),
            ("handles", "array", "Object handles, at most 5000."),
            ("maxEntities", "integer", "Most records for a space read (default 2000)."),
        ],
    ),
    read(
        "export-plan-lines",
        "data",
        "Of the selection: the lines, polylines, arcs, circles, ellipses and splines on `layers` (into blocks too, layer 0 inside a block taking the reference's layer) written to `bundleFilePath` as a mesh bundle in millimetres; with `countOnly`, the lines each layer has. As the AutoCAD plugin's tool does.",
        &[
            ("countOnly", "boolean", "Only count the selection's lines per layer (`layers` [{name, lines, visible}], `total`)."),
            ("layers", "array", "Layer names."),
            ("bundleFilePath", "string", "Where PAULGA Studio wants the bundle."),
            ("maxCurves", "integer", "Most lines (default 250,000); more fails with PLAN_LINES_TOO_MANY."),
        ],
    ),
    change(
        "import-topo-dxf",
        "document",
        "medium",
        "Bring a DXF PAULGA Studio wrote (a plan tool's result) into the drawing it was made for, as one undo step.",
        &[
            ("dxfFilePath", "string", "The DXF."),
            ("targetDocumentPath", "string", "The drawing it was made for (refused if another is open)."),
            ("targetDocumentName", "string", "Its name, when it has no path."),
        ],
    ),
    change(
        "create-layer",
        "layer",
        "low",
        "Make a layer if it is missing (`created`), in ACI `colorIndex`, as the AutoCAD plugin's tool does.",
        &[("name", "string", "Layer name."), ("colorIndex", "integer", "ACI colour 1..255.")],
    ),
    change(
        "ensure-layer",
        "layer",
        "low",
        "Make a layer if it is missing (`created`).",
        &[("layerName", "string", "Layer name."), ("category", "string", "What the layer is for (kept for the AutoCAD plugin's shape).")],
    ),
    change(
        "change-layer-color",
        "layer",
        "low",
        "Set the ACI colour of layers.",
        &[("layers", "array", "Layer names."), ("colorIndex", "integer", "ACI colour 1..255.")],
    ),
    change(
        "create-polyline",
        "draw",
        "medium",
        "Draw one polyline from millimetre points on a layer; answers its handle in `handles`.",
        &[("pointsMm", "array", "[{x, y, z?}] in millimetres."), ("closed", "boolean", "Closed polyline."), ("layerName", "string", "An existing layer.")],
    ),
    change(
        "create-polylines",
        "draw",
        "medium",
        "Draw up to 5,000 polylines (200,000 vertices) on a layer as one undo step; answers their handles in order.",
        &[("polylines", "array", "[{pointsMm, closed, bulges?}]"), ("layerName", "string", "An existing layer.")],
    ),
    change(
        "delete-objects",
        "modify",
        "medium",
        "Erase objects by handle; answers `deleted`, `deletedIds` and the `missingIds` already gone.",
        &[("ids", "array", "Object handles.")],
    ),
    read(
        "query-layers",
        "layer",
        "The drawing's layers as the AutoCAD plugin lists them: `items[]` {kind: layer, name, on, frozen, locked, colorHex, linetype, objectCount?}.",
        &[("counts", "boolean", "Also count each layer's model-space objects.")],
    ),
    read(
        "query-buckets",
        "layer",
        "The drawing's layers as buckets: id `layer:<name>`, name, colour, whether shown.",
        &[("counts", "boolean", "Also count each layer's objects (default false; slower in a large drawing).")],
    ),
    read(
        "list-commands",
        "system",
        "PAULGA CAD's command catalog for `run-command`: id, label, aliases and the JSON parameters each takes.",
        &[("filter", "string", "Only commands whose id, label or alias contains this text."), ("limit", "integer", "Most commands returned (default 60).")],
    ),
    read(
        "capture-view",
        "view",
        "A PNG of the drawing: the current view or the whole drawing.",
        &[
            ("mode", "string", "`current` (default) or `whole`."),
            ("longEdgePx", "integer", "Long edge in pixels, 256 to 8192 (default 2560)."),
            ("background", "string", "`white` (default), `dark`, `paper` or `#rrggbb`."),
        ],
    ),
    change(
        "restore-view",
        "view",
        "low",
        "Move the view to a `viewState` that `capture-view` or `frame-objects` returned.",
        &[("viewState", "object", "{center: [x,y], height, twist?}.")],
    ),
    change(
        "frame-objects",
        "view",
        "low",
        "Zoom to the given objects, or to the whole drawing. Returns the view it left.",
        &[("ids", "array", "Object handles; without them the whole drawing is framed.")],
    ),
    change(
        "zoom-to-objects",
        "view",
        "low",
        "Frame a box in millimetres (boundsMinX/MinY/MaxX/MaxY, paddingPct) or the given handles, as the AutoCAD plugin's tool does.",
        &[
            ("boundsMinX", "number", "Box in millimetres, with boundsMinY/MaxX/MaxY."),
            ("boundsMinY", "number", "See boundsMinX."),
            ("boundsMaxX", "number", "See boundsMinX."),
            ("boundsMaxY", "number", "See boundsMinX."),
            ("paddingPct", "number", "Margin around the box, percent (default 5)."),
            ("handles", "array", "Object handles instead of a box."),
        ],
    ),
    change(
        "select",
        "object",
        "low",
        "Select objects by handle, or clear the selection.",
        &[
            ("ids", "array", "Object handles to select."),
            ("add", "boolean", "Add to the selection instead of replacing it."),
            ("clear", "boolean", "Clear the selection."),
        ],
    ),
    change(
        "apply-layer-visibility",
        "display",
        "medium",
        "Show or hide layers, as one undo step. A layer shown is turned on and thawed.",
        &[("states", "array", "[{name, visible}] for the layers to change."), ("showAll", "boolean", "Show every layer.")],
    ),
    change(
        "new-drawing",
        "document",
        "medium",
        "Create a new drawing (metric or imperial).",
        &[("metric", "boolean", "Use metric units (default true).")],
    ),
    change(
        "open-document",
        "document",
        "medium",
        "Open a DXF or DWG drawing from disk.",
        &[("path", "string", "Absolute path to the DXF/DWG file.")],
    ),
    change(
        "save-document",
        "document",
        "medium",
        "Save the drawing (DXF/DWG), or export it to SVG, PNG, JPEG or PDF by the path's extension. An export leaves the drawing where it is saved.",
        &[("path", "string", "Destination file path (default: the drawing's own file).")],
    ),
    change(
        "place-image",
        "object",
        "medium",
        "Attach/place a raster image (PNG/JPEG/BMP/TIFF) into the drawing (`imageattach`).",
        &[
            ("path", "string", "Absolute path to the image file."),
            ("at", "array", "Lower-left insertion point [x, y] (default [0, 0])."),
            ("scale", "number", "Scale factor (default 1)."),
            ("width", "number", "Optional width in drawing units (instead of `scale`)."),
            ("rotation", "number", "Optional rotation in degrees."),
            ("name", "string", "Optional image reference name."),
        ],
    ),
    change(
        "command-line",
        "system",
        "high",
        "Run one AutoCAD-style command line input, e.g. `line 0,0 10,0 10,5 c`, `circle 5,2.5 1`, `zoom e`.",
        &[("text", "string", "Command-line input text.")],
    ),
    change(
        "run-batch",
        "system",
        "high",
        "Run a multi-line AutoCAD `.scr` command script (one or more inputs per line) or JSON `steps` array.",
        &[
            ("text", "string", "Multi-line `.scr` command text."),
            ("steps", "array", "Alternative: array of at most 100 `{command, params}` objects."),
        ],
    ),
    change(
        "run-command",
        "system",
        "high",
        "Run one PAULGA CAD command with JSON parameters (see `list-commands`). Never opens a dialog. Commands that run scripts or LISP, or quit the program, are refused.",
        &[("command", "string", "Command id or alias, e.g. `line`, `circle`, `layer.new`."), ("params", "object", "The command's parameters.")],
    ),
    change("undo", "system", "medium", "Undo the last change, or the last `count` changes.", &[("count", "integer", "Steps to undo (default 1).")]),
    change("redo", "system", "medium", "Redo the last undone change, or the last `count` changes.", &[("count", "integer", "Steps to redo (default 1).")]),
    change("cancel", "system", "low", "Cancel the active command or clear the selection (Escape).", &[]),
    read(
        "export-selected-mesh",
        "object",
        "Export selected objects (or the whole drawing) as a PAULGA Send Mode mesh bundle.",
        &[
            ("scope", "string", "`selection-only`, `selection-or-all` (default), or `all`."),
            ("ids", "array", "Optional object handles to export directly."),
            ("bundleFilePath", "string", "Optional file path to write the bundle JSON to."),
        ],
    ),
    change(
        "import-mesh-bundle",
        "object",
        "medium",
        "Import a PAULGA Send Mode mesh bundle (curves, meshes, points, texts) into the open drawing as one undo step.",
        &[
            ("bundle", "object", "Inline Send Mode bundle JSON."),
            ("bundleFilePath", "string", "Path to a Send Mode bundle JSON file."),
            ("bundleFilePaths", "array", "Chunked Send Mode bundle JSON file paths."),
            ("targetLayer", "string", "Optional layer name to place imported objects on."),
        ],
    ),
    Tool {
        name: "execute-script",
        access: Access::Script,
        domain: "system",
        risk: "high",
        description: "Run AutoLISP in the open drawing, as one undo step; a script that fails is undone. It reads and writes files only in PAULGA CAD's scripts folder, stays in its drawing, and leaves no functions or variables behind. Needs script execution switched on in PAULGA Studio.",
        params: &[
            ("code", "string", "AutoLISP source, at most 16000 characters. (command …) runs PAULGA CAD commands."),
            ("inputs", "array", "Answers to the script's get… calls, in order: numbers, strings, [x, y] points."),
        ],
    },
];

/// Commands `run-command` does not run: they execute code or files the person did not see, or end
/// the session. Compared after aliases are resolved.
const REFUSED: &[&str] = &["script", "lisp", "appload", "ui.quit", "studio.tool", "studio.connect", "studio.disconnect"];

/// The longest script, in characters (Studio's own limit for generated code).
const MAX_SCRIPT_CHARS: usize = 16_000;
/// The furthest ahead an authorization may expire.
const MAX_AUTHORIZATION_MS: u64 = 5 * 60 * 1000;

const DEFAULT_PAGE: u64 = 200;
const MAX_PAGE: u64 = 5000;
/// The most `steps` one `run-batch` runs.
const MAX_STEPS: usize = 100;

pub fn find(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|tool| tool.name == name)
}

/// What `get-capabilities` answers: one descriptor per tool.
pub fn capabilities() -> Value {
    let operations: Vec<Value> = TOOLS
        .iter()
        .map(|tool| {
            let verb = tool.name.replace('-', "_");
            let properties: Map<String, Value> =
                tool.params.iter().map(|(name, kind, description)| (name.to_string(), json!({ "type": kind, "description": description }))).collect();
            json!({
                "toolName": tool.name,
                "action": format!("cad.{verb}"),
                "domain": tool.domain,
                "verb": verb,
                "description": tool.description,
                "risk": tool.risk,
                "access": match tool.access {
                    Access::Read => "read",
                    Access::Change => "change",
                    Access::Script => "script",
                },
                "requiresScriptAuthorization": tool.access == Access::Script,
                "paramSchema": { "type": "object", "properties": properties },
            })
        })
        .collect();
    json!({
        "platform": super::PLATFORM,
        "displayName": "PAULGA CAD",
        "pluginVersion": env!("CARGO_PKG_VERSION"),
        "cadVersion": cadcraft_engine::build_version(),
        "units": "drawing units",
        "supportsDocumentFence": true,
        // capture-drawing-vector reads exact handles (dwg_compat.rs): Studio's change checks read by handle.
        "captureHandleScopeMaxHandles": super::dwg_compat::MAX_CAPTURE_HANDLES,
        // Every tool checks `expectedRuntimeDocumentId` before it runs (`call`).
        "documentFenceToolNames": TOOLS.iter().map(|tool| tool.name).collect::<Vec<_>>(),
        // get-selection writes Studio's selection id file and export-selected-mesh reads it (ids_file.rs).
        "selectionIdsFileVersion": 1,
        "operations": operations,
    })
}

/// Run the tool `params` names: `{name | toolName, parameters?, expectedRuntimeDocumentId?}`.
///
/// A request meant for another drawing than the open one is refused before anything runs, and so
/// is a change while a command waits for the person's input.
pub fn call(app: &mut CadApp, ctx: &egui::Context, params: &Value) -> Result<Value, String> {
    let name = params.get("name").or_else(|| params.get("toolName")).and_then(Value::as_str).ok_or("missing tool `name`")?;
    let tool = find(name).ok_or_else(|| format!("UNSUPPORTED_TOOL: PAULGA CAD has no tool named `{name}`; get-capabilities lists them"))?;
    let empty = json!({});
    let parameters = match params.get("parameters") {
        None | Some(Value::Null) => &empty,
        Some(p) if p.is_object() => p,
        Some(_) => return Err("tool `parameters` must be an object".into()),
    };
    super::publish(app);
    if let (Some(expected), Some(link)) = (params.get("expectedRuntimeDocumentId").and_then(Value::as_str), &app.studio) {
        let open = link.snapshot().document.runtime_id;
        if open != expected {
            return Err(format!("DOCUMENT_FENCE_MISMATCH: the request was for drawing {expected}, and PAULGA CAD now shows {open}"));
        }
    }
    if tool.access == Access::Script {
        let open = app.studio.as_ref().map(|link| link.snapshot().document.runtime_id);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
        authorize(params, open.as_deref(), now)?;
    }
    if tool.access != Access::Read
        && let Some(running) = &app.session.running
    {
        return Err(format!("CAD_BUSY: the {} command is waiting for input in PAULGA CAD; finish or cancel it first", running.id.to_uppercase()));
    }
    let result = run(app, ctx, tool.name, parameters)?;
    if tool.access != Access::Read {
        // The change did not come from this window: say so where the person looks.
        app.set_status(crate::tf!("PAULGA Studio ran {tool}", tool = tool.name));
    }
    Ok(result)
}

fn run(app: &mut CadApp, ctx: &egui::Context, name: &str, p: &Value) -> Result<Value, String> {
    match name {
        "get-capabilities" => Ok(capabilities()),
        "get-context" => Ok(context(app)),
        "inspect-drawing" => app.run("drawing.inspect", p.clone()),
        "find-text" => app.run("texts", p.clone()),
        "get-selection" => selection(app, p),
        "query-entities" if super::dwg_compat::wants_rows(p) => super::dwg_compat::query_entities(app, p),
        "query-entities" => entities(app, p),
        "capture-drawing-vector" => super::dwg_compat::capture_drawing_vector(app, p),
        "query-layers" => super::dwg_compat::query_layers(app, p),
        "zoom-to-objects" => super::dwg_compat::zoom_to_objects(app, p),
        "export-plan-lines" => super::dwg_compat::export_plan_lines(app, p),
        "import-topo-dxf" => super::dwg_compat::import_topo_dxf(app, p),
        "create-layer" => super::dwg_compat::create_layer(app, p),
        "ensure-layer" => super::dwg_compat::ensure_layer(app, p),
        "change-layer-color" => super::dwg_compat::change_layer_color(app, p),
        "create-polyline" => super::dwg_compat::create_polyline(app, p),
        "create-polylines" => super::dwg_compat::create_polylines(app, p),
        "delete-objects" => super::dwg_compat::delete_objects(app, p),
        "query-buckets" => buckets(app, p),
        "list-commands" => Ok(commands(app, p)),
        "capture-view" => capture(app, ctx, p),
        "restore-view" => restore_view(app, p),
        "frame-objects" => frame(app, p),
        "select" => select(app, p),
        "apply-layer-visibility" => layer_visibility(app, p),
        "new-drawing" => app.run("new", p.clone()),
        "open-document" => crate::control::call(app, ctx, "app.open", p.clone()),
        "save-document" => save_document(app, ctx, p),
        "place-image" => app.run("imageattach", p.clone()),
        "command-line" => crate::control::call(app, ctx, "cmdline.input", p.clone()),
        "run-batch" => run_batch(app, ctx, p),
        "run-command" => run_command(app, p),
        "undo" => app.run("undo", json!({ "count": p.get("count").and_then(Value::as_u64).unwrap_or(1).clamp(1, 1000) })),
        "redo" => app.run("redo", json!({ "count": p.get("count").and_then(Value::as_u64).unwrap_or(1).clamp(1, 1000) })),
        "cancel" => crate::control::call(app, ctx, "cmdline.key", json!({ "key": "escape" })),
        "export-selected-mesh" => super::exchange::export_selected_mesh(app, p),
        "import-mesh-bundle" => super::exchange::import_mesh_bundle(app, p),
        "execute-script" => script(app, p),
        other => Err(format!("UNSUPPORTED_TOOL: {other}")),
    }
}

/// Saves the drawing, or exports it when `path` names a picture or a PDF.
fn save_document(app: &mut CadApp, ctx: &egui::Context, p: &Value) -> Result<Value, String> {
    let extension = p.get("path").and_then(Value::as_str).and_then(|path| std::path::Path::new(path).extension()?.to_str()).unwrap_or("").to_ascii_lowercase();
    if ["svg", "png", "jpg", "jpeg", "pdf"].contains(&extension.as_str()) {
        return app.run("export", p.clone());
    }
    crate::control::call(app, ctx, "app.save", p.clone())
}

fn run_batch(app: &mut CadApp, ctx: &egui::Context, p: &Value) -> Result<Value, String> {
    if let Some(steps) = p.get("steps").and_then(Value::as_array) {
        // Refused before anything runs: the steps past a cut would be left out unsaid.
        if steps.len() > MAX_STEPS {
            return Err(format!("run-batch takes at most {MAX_STEPS} `steps`, not {}; nothing was run", steps.len()));
        }
        let mut results = Vec::new();
        for (idx, step) in steps.iter().enumerate() {
            match run_command(app, step) {
                Ok(res) => results.push(res),
                Err(error) => return Ok(json!({ "completed": idx, "failed": { "step": idx, "error": error }, "results": results })),
            }
        }
        return Ok(json!({ "completed": results.len(), "failed": Value::Null, "results": results }));
    }
    crate::control::call(app, ctx, "cmdline.script", p.clone())
}

/// Whether the request may run a script: `scriptAuthorization` must be Studio's, for this very
/// request (`requestId`), this connection (`clientId`) and the drawing that is open (`open`),
/// and not expired. The host puts `requestId` and `clientId` on the request from the connection
/// itself, so tool parameters cannot grant it.
pub fn authorize(request: &Value, open: Option<&str>, now_unix_ms: u64) -> Result<(), String> {
    let invalid = |why: &str| Err(format!("SCRIPT_AUTHORIZATION_INVALID: {why}"));
    let Some(auth) = request.get("scriptAuthorization").filter(|a| a.is_object()) else {
        return Err("SCRIPT_AUTHORIZATION_REQUIRED: PAULGA CAD runs a script only when PAULGA Studio authorizes that request; switch script execution on for PAULGA CAD in PAULGA Studio".into());
    };
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    if auth.get("enabled") != Some(&Value::Bool(true)) {
        return invalid("it is not enabled");
    }
    let (Some(request_id), Some(client_id), Some(open)) = (text(request, "requestId"), text(request, "clientId"), open) else {
        return invalid("the request does not come from a PAULGA Studio connection");
    };
    if text(auth, "requestId").as_deref() != Some(request_id.as_str()) {
        return invalid("it is for another request");
    }
    if text(auth, "targetClientId").as_deref() != Some(client_id.as_str()) {
        return invalid("it is for another connection");
    }
    if text(auth, "runtimeDocumentId").as_deref() != Some(open) {
        return invalid("it is for another drawing than the open one");
    }
    match auth.get("expiresAtUnixMs").and_then(Value::as_u64) {
        Some(expires) if expires <= now_unix_ms => Err("SCRIPT_AUTHORIZATION_EXPIRED: the authorization ran out before the script started".into()),
        Some(expires) if expires - now_unix_ms > MAX_AUTHORIZATION_MS => invalid("it lasts longer than five minutes"),
        Some(_) => Ok(()),
        None => invalid("it has no expiry"),
    }
}

/// The one folder a script may read and write: `%APPDATA%\@paulga\paulga-cad\scripts`.
fn scripts_folder() -> Result<std::path::PathBuf, String> {
    let unavailable = |why: String| format!("SCRIPT_SANDBOX_UNAVAILABLE: {why}; the script was not run");
    let root = std::env::var_os("APPDATA").filter(|v| !v.is_empty());
    // The tests also run on systems without APPDATA (only the Windows app has the connection).
    #[cfg(test)]
    let root = root.or_else(|| Some(std::env::temp_dir().join(format!("paulga-scripts-{}", std::process::id())).into_os_string()));
    let root = root.ok_or_else(|| unavailable("APPDATA is not set".into()))?;
    let folder = std::path::PathBuf::from(root).join("@paulga").join("paulga-cad").join("scripts");
    std::fs::create_dir_all(&folder).map_err(|e| unavailable(format!("{}: {e}", folder.display())))?;
    Ok(folder)
}

fn revision(app: &CadApp) -> Option<u64> {
    app.session.state().ok().map(|state| state.revision)
}

fn script(app: &mut CadApp, p: &Value) -> Result<Value, String> {
    let code = p.get("code").or_else(|| p.get("script")).and_then(Value::as_str).filter(|c| !c.trim().is_empty()).ok_or("execute-script needs `code`")?;
    if code.chars().count() > MAX_SCRIPT_CHARS {
        return Err(format!("SCRIPT_TOO_LONG: a script is at most {MAX_SCRIPT_CHARS} characters"));
    }
    if p.get("language").and_then(Value::as_str).is_some_and(|l| !matches!(l.trim().to_ascii_lowercase().as_str(), "autolisp" | "lisp")) {
        return Err("SCRIPT_LANGUAGE_UNSUPPORTED: PAULGA CAD runs AutoLISP".into());
    }
    let folder = scripts_folder()?;
    let roots = cadcraft_engine::file_access::AutomationRoots::new(Some(&folder), Some(&folder))
        .map_err(|e| format!("SCRIPT_SANDBOX_UNAVAILABLE: {e}; the script was not run"))?;
    let before = revision(app);
    let mut run = json!({ "code": code, "script": true });
    if let Some(inputs) = p.get("inputs").filter(|i| i.is_array()) {
        run["inputs"] = inputs.clone();
    }
    // Every file the script or a command it starts reaches is held to the folder.
    let outcome = cadcraft_engine::file_access::confine(roots.as_ref(), || app.run("lisp", run))?;
    let output = outcome.get("output").cloned().unwrap_or_else(|| json!([]));
    if let Some(error) = outcome.get("error").and_then(Value::as_str) {
        // What it changed before failing is one undo step: take it back.
        let undone = revision(app) != before && app.run("undo", json!({ "count": 1 })).is_ok();
        let lines: Vec<&str> = output.as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let tail = lines.get(lines.len().saturating_sub(6)..).unwrap_or_default().join(" | ");
        return Err(format!(
            "SCRIPT_FAILED: {error}. {} Last output: {}",
            if undone { "Its changes were undone." } else { "It changed nothing." },
            if tail.is_empty() { "(none)" } else { &tail }
        ));
    }
    Ok(json!({
        "value": outcome.get("value").cloned().unwrap_or(Value::Null),
        "output": output,
        "changed": revision(app) != before,
        "scriptsFolder": folder.display().to_string(),
    }))
}

fn context(app: &mut CadApp) -> Value {
    let summary = app.session.summary();
    let documents = summary.get("documents").cloned().unwrap_or_else(|| json!([]));
    let runtime_id = app.studio.as_ref().map(|link| link.snapshot().document.runtime_id);
    let mut out = json!({
        "platform": super::PLATFORM,
        "cadVersion": cadcraft_engine::build_version(),
        "documents": documents,
        "document": Value::Null,
        "runtimeDocumentId": runtime_id,
        "selectedCount": summary.get("selection").and_then(Value::as_array).map_or(0, Vec::len),
        "running": summary.get("running").cloned().unwrap_or(Value::Null),
    });
    // No drawing open (the Start tab): the list is empty and `document` stays null.
    if let Ok(Value::Object(mut drawing)) = app.run("drawing.inspect", json!({ "entities": false })) {
        for key in ["entities", "selection", "linetypes", "textStyles", "dimStyles", "blocks", "layers"] {
            drawing.remove(key);
        }
        out["document"] = Value::Object(drawing);
    }
    out
}

fn handles(p: &Value) -> Option<Vec<Value>> {
    ["ids", "handles", "selectedIds"].iter().find_map(|key| p.get(*key).and_then(Value::as_array)).cloned()
}

fn page(p: &Value) -> u64 {
    p.get("limit").and_then(Value::as_u64).unwrap_or(DEFAULT_PAGE).clamp(1, MAX_PAGE)
}

fn selection(app: &mut CadApp, p: &Value) -> Result<Value, String> {
    // `idsFilePath`: the selection goes into Studio's id file, whatever its size; only counts come back.
    if let Some(raw) = p.get("idsFilePath").and_then(Value::as_str) {
        let colours: std::collections::HashMap<String, String> = layers(app)?
            .iter()
            .filter_map(|layer| Some((layer.get("name")?.as_str()?.to_string(), layer.get("colorRgb")?.as_str()?.to_string())))
            .collect();
        return super::exchange::capture_selection_ids(app, raw, &colours);
    }
    let ids = app.session.summary().get("selection").cloned().unwrap_or_else(|| json!([]));
    let count = ids.as_array().map_or(0, Vec::len);
    let (items, mm) = super::dwg_compat::selection_items(app)?;
    let mut out = json!({ "selectedIds": ids, "selectedCount": count, "items": items, "truncated": false, "unitToMmScale": mm });
    if p.get("geometry").and_then(Value::as_bool) == Some(true) && count > 0 {
        let found = app.run("entities", json!({ "selected": true, "limit": page(p) }))?;
        out["entities"] = found.get("entities").cloned().unwrap_or_else(|| json!([]));
        out["returned"] = found.get("returned").cloned().unwrap_or(Value::Null);
    }
    Ok(out)
}

fn entities(app: &mut CadApp, p: &Value) -> Result<Value, String> {
    let mut query = Map::new();
    for key in ["type", "layer", "selected", "window", "crossing", "offset"] {
        if let Some(value) = p.get(key).filter(|v| !v.is_null()) {
            query.insert(key.into(), value.clone());
        }
    }
    query.insert("limit".into(), json!(page(p)));
    app.run("entities", Value::Object(query))
}

fn layers(app: &mut CadApp) -> Result<Vec<Value>, String> {
    let listed = app.run("layer", json!({}))?;
    Ok(listed.get("layers").and_then(Value::as_array).cloned().unwrap_or_default())
}

fn shown(layer: &Value) -> bool {
    layer["on"] != false && layer["frozen"] != true
}

fn buckets(app: &mut CadApp, p: &Value) -> Result<Value, String> {
    let counts = p.get("counts").and_then(Value::as_bool) == Some(true);
    let mut out = Vec::new();
    for layer in layers(app)? {
        let Some(name) = layer.get("name").and_then(Value::as_str) else { continue };
        let mut bucket = json!({
            "id": format!("layer:{name}"),
            "name": name,
            "kind": "layer",
            "visible": shown(&layer),
            "color": layer.get("colorRgb").cloned().unwrap_or(Value::Null),
            "meta": {
                "on": layer["on"], "frozen": layer["frozen"], "locked": layer["locked"], "current": layer["current"],
                "plot": layer["plot"], "linetype": layer["linetype"], "lineweight": layer["lineweight"], "used": layer["used"],
            },
        });
        if counts {
            bucket["objectCount"] = app.run("entities", json!({ "layer": name, "limit": 1 }))?.get("count").cloned().unwrap_or(Value::Null);
        }
        out.push(bucket);
    }
    Ok(json!({ "kinds": ["layer"], "count": out.len(), "buckets": out }))
}

fn commands(app: &CadApp, p: &Value) -> Value {
    let filter = p.get("filter").and_then(Value::as_str).unwrap_or("").to_lowercase();
    let limit = p.get("limit").and_then(Value::as_u64).unwrap_or(60).clamp(1, 1000) as usize;
    let text = |v: &Value| v.as_str().unwrap_or("").to_lowercase();
    let all = crate::control::all_commands(app);
    let matching: Vec<&Value> = all
        .as_array()
        .map(|list| {
            list.iter()
                .filter(|c| !REFUSED.contains(&text(&c["id"]).as_str()))
                .filter(|c| {
                    filter.is_empty()
                        || text(&c["id"]).contains(&filter)
                        || text(&c["label"]).contains(&filter)
                        || c["aliases"].as_array().is_some_and(|aliases| aliases.iter().any(|a| text(a).contains(&filter)))
                })
                .collect()
        })
        .unwrap_or_default();
    let listed: Vec<Value> =
        matching.iter().take(limit).map(|c| json!({ "id": c["id"], "label": c["label"], "aliases": c["aliases"], "params": c["params"], "enabled": c["enabled"] })).collect();
    json!({ "count": matching.len(), "returned": listed.len(), "commands": listed })
}

fn view_state(app: &mut CadApp) -> Result<Value, String> {
    let view = app.run("view.get", json!({}))?;
    Ok(json!({ "tool": super::PLATFORM, "center": view["center"], "height": view["height"], "twist": view["twist"] }))
}

fn capture(app: &mut CadApp, ctx: &egui::Context, p: &Value) -> Result<Value, String> {
    let whole = match p.get("mode").and_then(Value::as_str).unwrap_or("current") {
        "current" => false,
        "whole" => true,
        other => return Err(format!("capture-view mode must be `current` or `whole`, not `{other}`")),
    };
    let long_edge = p.get("longEdgePx").and_then(Value::as_f64).unwrap_or(2560.0).clamp(256.0, 8192.0);
    // The picture has the drawing area's shape, so `current` shows what the person sees.
    let aspect = app.canvas.rect.filter(|r| r.width() > 1.0 && r.height() > 1.0).map_or(1.6, |r| f64::from(r.width() / r.height())).clamp(0.2, 5.0);
    let (width, height) = if aspect >= 1.0 { (long_edge, long_edge / aspect) } else { (long_edge * aspect, long_edge) };
    let background = p.get("background").and_then(Value::as_str).unwrap_or("white");
    let state = view_state(app)?;
    let rendered =
        crate::control::call(app, ctx, "ui.render", json!({ "width": width.round(), "height": height.round(), "fit": whole, "background": background }))?;
    Ok(json!({
        "image": rendered["pngBase64"],
        "mimeType": "image/png",
        "width": rendered["width"],
        "height": rendered["height"],
        "mode": if whole { "whole" } else { "current" },
        "truncated": rendered["truncated"],
        "viewState": state,
    }))
}

fn restore_view(app: &mut CadApp, p: &Value) -> Result<Value, String> {
    let state = p.get("viewState").filter(|v| v.is_object()).unwrap_or(p);
    let (Some(center), Some(height)) = (state.get("center").filter(|c| c.is_array()), state.get("height").and_then(Value::as_f64)) else {
        return Err("restore-view needs a viewState with `center` [x, y] and `height`".into());
    };
    let mut view = json!({ "center": center, "height": height });
    if let Some(twist) = state.get("twist").and_then(Value::as_f64) {
        view["twist"] = json!(twist);
    }
    app.run("view.set", view)?;
    Ok(json!({ "viewState": view_state(app)? }))
}

fn frame(app: &mut CadApp, p: &Value) -> Result<Value, String> {
    let previous = view_state(app)?;
    match handles(p).filter(|ids| !ids.is_empty()) {
        Some(ids) => app.run("zoom", json!({ "mode": "object", "handles": ids }))?,
        None => app.run("zoom", json!({ "mode": "extents" }))?,
    };
    Ok(json!({ "previousViewState": previous, "viewState": view_state(app)? }))
}

fn select(app: &mut CadApp, p: &Value) -> Result<Value, String> {
    let result = match handles(p) {
        Some(ids) => app.run("select", json!({ "handles": ids, "add": p.get("add").and_then(Value::as_bool).unwrap_or(false) }))?,
        None if p.get("clear").and_then(Value::as_bool) == Some(true) => app.run("select", json!({ "clear": true }))?,
        None => return Err("select needs `ids` (object handles) or `clear: true`".into()),
    };
    let ids = app.session.summary().get("selection").cloned().unwrap_or_else(|| json!([]));
    Ok(json!({ "selectedCount": ids.as_array().map_or(0, Vec::len), "selectedIds": ids, "result": result }))
}

fn layer_visibility(app: &mut CadApp, p: &Value) -> Result<Value, String> {
    let existing = layers(app)?;
    let mut wanted: Vec<(String, bool)> = Vec::new();
    if p.get("showAll").and_then(Value::as_bool) == Some(true) {
        wanted.extend(existing.iter().filter_map(|l| l.get("name").and_then(Value::as_str)).map(|name| (name.to_string(), true)));
    }
    for state in p.get("states").and_then(Value::as_array).into_iter().flatten() {
        let name = state.get("name").and_then(Value::as_str).or_else(|| state.get("id").and_then(Value::as_str).and_then(|id| id.strip_prefix("layer:")));
        let (Some(name), Some(visible)) = (name, state.get("visible").and_then(Value::as_bool)) else {
            return Err("each of `states` needs a layer `name` and a boolean `visible`".into());
        };
        wanted.retain(|(n, _)| !n.eq_ignore_ascii_case(name));
        wanted.push((name.to_string(), visible));
    }
    if wanted.is_empty() {
        return Err("apply-layer-visibility needs `states` [{name, visible}] or `showAll: true`".into());
    }
    let (mut changed, mut unchanged, mut failed) = (0u32, 0u32, Vec::new());
    app.run("undo", json!({ "mode": "begin" }))?;
    for (name, visible) in &wanted {
        let Some(layer) = existing.iter().find(|l| l.get("name").and_then(Value::as_str).is_some_and(|n| n.eq_ignore_ascii_case(name))) else {
            failed.push(json!({ "name": name, "error": "no such layer" }));
            continue;
        };
        if shown(layer) == *visible {
            unchanged += 1;
            continue;
        }
        // Shown means on and thawed; hidden only turns the layer off, so thawing is never needed
        // to bring it back and the current layer (which cannot be frozen) hides like any other.
        let set = if *visible { json!({ "name": name, "on": true, "frozen": false }) } else { json!({ "name": name, "on": false }) };
        match app.run("layer.set", set) {
            Ok(_) => changed += 1,
            Err(error) => failed.push(json!({ "name": name, "error": error })),
        }
    }
    app.run("undo", json!({ "mode": "end" }))?;
    Ok(json!({ "changed": changed, "unchanged": unchanged, "failed": failed }))
}

fn run_command(app: &mut CadApp, p: &Value) -> Result<Value, String> {
    let typed = p.get("command").or_else(|| p.get("id")).and_then(Value::as_str).map(str::trim).filter(|c| !c.is_empty()).ok_or("run-command needs `command`")?;
    let id = cadcraft_engine::cmd::resolve_alias(typed);
    if REFUSED.contains(&id.as_str()) || REFUSED.contains(&typed.to_ascii_lowercase().as_str()) {
        return Err(format!("COMMAND_REFUSED: PAULGA Studio does not run {} through run-command", id.to_uppercase()));
    }
    let params = match p.get("params") {
        None | Some(Value::Null) => json!({}),
        Some(params) if params.is_object() => params.clone(),
        Some(_) => return Err("run-command `params` must be an object".into()),
    };
    let result = app.run(&id, params)?;
    Ok(json!({ "command": id, "result": result }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::Link;
    use cadcraft_engine::Session;
    use std::collections::BTreeSet;

    fn app() -> CadApp {
        let mut app = CadApp::new(Session::empty(), crate::Services::default());
        app.run("new", json!({})).unwrap();
        app
    }

    fn tool(app: &mut CadApp, name: &str, parameters: Value) -> Result<Value, String> {
        call(app, &egui::Context::default(), &json!({ "name": name, "parameters": parameters }))
    }

    /// PAULGA Studio's AutoCAD-family reads and writes, on a drawing of every kind its change checks
    /// read (11-29). With `PAULGA_CONTRACT_OUT` set, the answers are written there for Studio's own
    /// parsers to read back (its `paulga_cad_contract` test).
    #[test]
    fn studios_autocad_family_tools_answer_as_the_plugin_does() {
        let link = Link::new(true);
        let mut app = app().with_studio(link.clone());
        crate::studio::publish(&app);
        // A new drawing is in inches; this one is drawn in millimetres, as Studio's plans are.
        app.session.doc_mut().unwrap().header.set_i64("INSUNITS", 4);
        let run = |app: &mut CadApp, command: &str, params: Value| app.run(command, params).unwrap();
        run(&mut app, "line", json!({ "points": [[0, 0], [1000, 0]] }));
        run(&mut app, "pline", json!({ "vertices": [[0, 0], [2000, 0], { "p": [2000, 1000], "bulge": 0.5 }, [0, 1000]], "closed": true }));
        run(&mut app, "arc", json!({ "center": [5000, 0], "radius": 500, "start": 0, "end": 90 }));
        run(&mut app, "circle", json!({ "center": [8000, 0], "radius": 300 }));
        run(&mut app, "text", json!({ "at": [0, 3000], "text": "ROOM 101", "height": 250 }));
        run(&mut app, "dimlinear", json!({ "p1": [0, -500], "p2": [2000, -500], "at": [1000, -900] }));
        let square = run(&mut app, "line", json!({ "points": [[0, 0], [100, 0], [100, 100], [0, 100]], "closed": true }));
        let _ = square;
        let parts = tool(&mut app, "query-entities", json!({ "types": ["Line"], "limit": 5000 })).unwrap();
        let square_handles: Vec<Value> = parts["rows"].as_array().unwrap().iter().skip(1).map(|r| r["handle"].clone()).collect();
        run(&mut app, "block", json!({ "name": "CHAIR", "base": [0, 0], "handles": square_handles, "keep": "delete" }));
        run(&mut app, "insert", json!({ "name": "CHAIR", "at": [10000, 0], "rotation": 30 }));

        let caps = tool(&mut app, "get-capabilities", json!({})).unwrap();
        assert_eq!(caps["supportsDocumentFence"], true);
        assert!(caps["captureHandleScopeMaxHandles"].as_u64().unwrap() >= 5000);
        let names: Vec<&str> = caps["operations"].as_array().unwrap().iter().map(|o| o["toolName"].as_str().unwrap()).collect();
        for needed in ["get-selection", "query-entities", "capture-drawing-vector", "query-layers", "ensure-layer", "create-polyline", "delete-objects", "create-polylines"] {
            assert!(names.contains(&needed), "{needed}");
        }

        let query = tool(&mut app, "query-entities", json!({ "boundsMinX": -100000, "boundsMinY": -100000, "boundsMaxX": 100000, "boundsMaxY": 100000, "boundsMode": "intersects", "limit": 5000, "offset": 0 })).unwrap();
        let rows = query["rows"].as_array().unwrap();
        let types: BTreeSet<&str> = rows.iter().map(|r| r["type"].as_str().unwrap()).collect();
        assert_eq!(types, BTreeSet::from(["Arc", "BlockReference", "Circle", "Dimension", "Line", "Polyline", "Text"]), "{query}");
        assert_eq!(query["totalMatched"], json!(rows.len()));
        assert_eq!(query["truncated"], false);
        assert_eq!(query["unitToMmScale"], 1.0);
        assert!(rows.iter().all(|r| r["bbox"]["minX"].is_number() && r["lineweight"].is_number()), "{query}");
        let block = rows.iter().find(|r| r["type"] == "BlockReference").unwrap();
        assert_eq!(block["blockName"], "CHAIR");
        assert!(block["attributes"].is_array());
        let polyline = rows.iter().find(|r| r["type"] == "Polyline").unwrap();
        assert_eq!(polyline["closed"], true);
        assert!(polyline["areaMm2"].as_f64().unwrap() > 2_000_000.0, "a bulge adds area: {polyline}");
        // A box that only touches the circle finds it when intersecting and not when inside.
        let touch = json!({ "boundsMinX": 7900, "boundsMinY": -100, "boundsMaxX": 8100, "boundsMaxY": 100, "limit": 10 });
        assert_eq!(tool(&mut app, "query-entities", touch.clone()).unwrap()["totalMatched"], 0);
        let mut crossing = touch;
        crossing["boundsMode"] = json!("intersects");
        assert_eq!(tool(&mut app, "query-entities", crossing).unwrap()["totalMatched"], 1);
        // The program's own filters keep their old answer.
        assert!(tool(&mut app, "query-entities", json!({ "type": "line" })).unwrap()["entities"].is_array());

        let handles: Vec<Value> = rows.iter().map(|r| r["handle"].clone()).collect();
        let mut asked = handles.clone();
        asked.push(json!("FFFFF"));
        let capture = tool(&mut app, "capture-drawing-vector", json!({ "scope": "handles", "handles": asked, "includeSvg": false, "maxEntities": asked.len() })).unwrap();
        let captured = capture["entities"].as_array().unwrap();
        assert_eq!(captured.len(), handles.len());
        assert_eq!(capture["summary"]["missingRequestedHandleCount"], 1);
        assert_eq!(capture["units"], "Millimeters");
        assert_eq!(capture["spaceMode"], "model_space");
        let kinds: BTreeSet<&str> = captured.iter().map(|e| e["geometry"]["kind"].as_str().unwrap()).collect();
        assert_eq!(kinds, BTreeSet::from(["arc", "block_reference", "circle", "dimension", "line", "polyline", "text"]));
        assert_eq!(capture["runtimeDocumentId"], query["runtimeDocumentId"]);

        let layers = tool(&mut app, "query-layers", json!({ "counts": true })).unwrap();
        assert!(layers["items"].as_array().unwrap().iter().any(|l| l["kind"] == "layer" && l["name"] == "0" && l["objectCount"].as_u64().unwrap() >= 7));

        tool(&mut app, "select", json!({ "ids": handles })).unwrap();
        let selection = tool(&mut app, "get-selection", json!({})).unwrap();
        assert_eq!(selection["items"].as_array().unwrap().len(), handles.len());
        assert_eq!(selection["unitToMmScale"], 1.0);
        let survey = tool(&mut app, "export-plan-lines", json!({ "countOnly": true })).unwrap();
        assert!(survey["total"].as_u64().unwrap() >= 5, "line, polyline, arc, circle and the block's four lines: {survey}");
        let dir = std::env::temp_dir().join(format!("paulga-contract-{}", std::process::id()));
        let bundle_path = dir.join("plan.json");
        let exported = tool(&mut app, "export-plan-lines", json!({ "layers": ["0"], "bundleFilePath": bundle_path.to_string_lossy() })).unwrap();
        let bundle: Value = serde_json::from_slice(&std::fs::read(&bundle_path).unwrap()).unwrap();
        assert_eq!(bundle["units"], "mm");
        assert_eq!(bundle["curves"].as_array().unwrap().len() as u64, exported["curveCount"].as_u64().unwrap());

        assert_eq!(tool(&mut app, "ensure-layer", json!({ "layerName": "PAULGA-OUTLINE" })).unwrap()["created"], true);
        assert_eq!(tool(&mut app, "create-layer", json!({ "name": "PAULGA-OUTLINE", "colorIndex": 3 })).unwrap()["created"], false);
        tool(&mut app, "change-layer-color", json!({ "layers": ["PAULGA-OUTLINE"], "colorIndex": 3 })).unwrap();
        let drawn = tool(
            &mut app,
            "create-polylines",
            json!({ "layerName": "PAULGA-OUTLINE", "polylines": [
                { "pointsMm": [{ "x": 0, "y": 0 }, { "x": 500, "y": 0 }, { "x": 500, "y": 500 }], "closed": true },
                { "pointsMm": [{ "x": 0, "y": 600 }, { "x": 500, "y": 600 }], "closed": false, "bulges": [0.3, 0] }
            ] }),
        )
        .unwrap();
        let made: Vec<Value> = drawn["handles"].as_array().unwrap().clone();
        assert_eq!(made.len(), 2);
        let outline = tool(&mut app, "query-entities", json!({ "layers": ["PAULGA-OUTLINE"], "limit": 10 })).unwrap();
        assert_eq!(outline["totalMatched"], 2);
        assert_eq!(app.session.doc().unwrap().header.str("CLAYER", "0"), "0", "the current layer is left as it was");
        let deleted = tool(&mut app, "delete-objects", json!({ "ids": [made[0].clone(), "FFFFF"] })).unwrap();
        assert_eq!((deleted["deleted"].clone(), deleted["missingIds"].clone()), (json!(1), json!(["FFFFF"])));
        tool(&mut app, "zoom-to-objects", json!({ "boundsMinX": 0, "boundsMinY": 0, "boundsMaxX": 2000, "boundsMaxY": 1000, "paddingPct": 5 })).unwrap();

        if let Some(out) = std::env::var_os("PAULGA_CONTRACT_OUT") {
            let dump = json!({ "capabilities": caps, "query": query, "capture": capture, "layers": layers, "selection": selection, "survey": survey });
            std::fs::write(out, serde_json::to_vec_pretty(&dump).unwrap()).unwrap();
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn every_listed_tool_is_one_the_dispatcher_runs() {
        let listed: Vec<String> = capabilities()["operations"].as_array().unwrap().iter().map(|o| o["toolName"].as_str().unwrap().to_string()).collect();
        assert_eq!(listed.len(), TOOLS.len());
        let mut app = app();
        for name in &listed {
            let error = tool(&mut app, name, json!({})).err().unwrap_or_default();
            assert!(!error.starts_with("UNSUPPORTED_TOOL"), "{name}: {error}");
        }
        assert!(tool(&mut app, "execute-python", json!({})).unwrap_err().starts_with("UNSUPPORTED_TOOL"));
    }

    fn now() -> u64 {
        u64::try_from(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis()).unwrap()
    }

    /// A script request as the host forwards it, with Studio's authorization for `document`.
    fn script_request(code: &str, document: &str) -> Value {
        json!({
            "name": "execute-script", "parameters": { "code": code }, "requestId": "r-9", "clientId": "c-1",
            "scriptAuthorization": { "enabled": true, "requestId": "r-9", "targetClientId": "c-1", "runtimeDocumentId": document, "expiresAtUnixMs": now() + 60_000 },
        })
    }

    #[test]
    fn a_script_runs_only_with_studios_authorization_for_this_request_and_drawing() {
        let good = script_request("(+ 1 2)", "doc:1");
        let at = now();
        assert_eq!(authorize(&good, Some("doc:1"), at), Ok(()));
        let with = |edit: fn(&mut Value)| {
            let mut request = script_request("(+ 1 2)", "doc:1");
            edit(&mut request);
            authorize(&request, Some("doc:1"), now()).unwrap_err()
        };
        assert!(with(|r| r["scriptAuthorization"] = Value::Null).starts_with("SCRIPT_AUTHORIZATION_REQUIRED"));
        // An authorization written into the tool's own parameters grants nothing.
        assert!(with(|r| r["parameters"]["scriptAuthorization"] = r["scriptAuthorization"].take()).starts_with("SCRIPT_AUTHORIZATION_REQUIRED"));
        let edits: [fn(&mut Value); 8] = [
            |r| r["scriptAuthorization"]["enabled"] = json!(false),
            |r| r["scriptAuthorization"]["requestId"] = json!("r-8"),
            |r| r["scriptAuthorization"]["targetClientId"] = json!("c-2"),
            |r| r["scriptAuthorization"]["runtimeDocumentId"] = json!("doc:2"),
            |r| r["scriptAuthorization"]["expiresAtUnixMs"] = json!(u64::MAX),
            |r| r["scriptAuthorization"]["expiresAtUnixMs"] = Value::Null,
            |r| r["requestId"] = Value::Null,
            |r| r["clientId"] = json!(""),
        ];
        for edit in edits {
            let error = with(edit);
            assert!(error.starts_with("SCRIPT_AUTHORIZATION_INVALID"), "{error}");
        }
        assert!(authorize(&good, Some("doc:1"), at + 61_000).unwrap_err().starts_with("SCRIPT_AUTHORIZATION_EXPIRED"));
        assert!(authorize(&good, None, at).is_err(), "no Studio connection: no script");
    }

    #[test]
    fn an_authorized_script_draws_as_one_undo_step_and_a_failed_one_is_undone() {
        let link = Link::new(true);
        let mut app = app().with_studio(link.clone());
        crate::studio::publish(&app);
        let open = link.snapshot().document.runtime_id;
        let ctx = egui::Context::default();
        let count = |app: &mut CadApp| tool(app, "query-entities", json!({})).unwrap()["count"].as_u64().unwrap();

        let refused = call(&mut app, &ctx, &json!({ "name": "execute-script", "parameters": { "code": "(+ 1 2)" } })).unwrap_err();
        assert!(refused.starts_with("SCRIPT_AUTHORIZATION_REQUIRED"), "{refused}");

        let two_lines = r#"(command "line" (list 0 0) (list 5 0) "") (command "line" (list 0 1) (list 5 1) "") (* 6 7)"#;
        let done = call(&mut app, &ctx, &script_request(two_lines, &open)).unwrap();
        assert_eq!((done["value"].clone(), done["changed"].clone()), (json!("42"), json!(true)));
        assert_eq!(count(&mut app), 2);
        tool(&mut app, "undo", json!({})).unwrap();
        assert_eq!(count(&mut app), 0, "both lines were one undo step");

        let failing = r#"(command "line" (list 0 0) (list 5 0) "") (car 5)"#;
        let error = call(&mut app, &ctx, &script_request(failing, &open)).unwrap_err();
        assert!(error.starts_with("SCRIPT_FAILED") && error.contains("undone"), "{error}");
        assert_eq!(count(&mut app), 0, "the line it drew before failing is gone");

        // It may not leave the drawing it was sent to.
        let documents = app.session.docs.len();
        let _ = call(&mut app, &ctx, &script_request(r#"(command "new")"#, &open));
        assert_eq!(app.session.docs.len(), documents);
    }

    #[test]
    fn a_command_studio_runs_draws_and_undoes_like_one_the_person_typed() {
        let mut app = app();
        let drawn = tool(&mut app, "run-command", json!({ "command": "L", "params": { "points": [[0, 0], [10, 0]] } })).unwrap();
        assert_eq!(drawn["command"], "line", "the alias is resolved");
        let found = tool(&mut app, "query-entities", json!({ "type": "Line" })).unwrap();
        assert_eq!(found["count"], 1);
        tool(&mut app, "undo", json!({})).unwrap();
        assert_eq!(tool(&mut app, "query-entities", json!({})).unwrap()["count"], 0);
    }

    #[test]
    fn run_command_refuses_code_and_quitting_under_any_name() {
        let mut app = app();
        for command in ["lisp", "LISP", "script", "appload", "ui.quit", "studio.disconnect"] {
            let error = tool(&mut app, "run-command", json!({ "command": command, "params": { "code": "(+ 1 2)" } })).unwrap_err();
            assert!(error.starts_with("COMMAND_REFUSED"), "{command}: {error}");
        }
        let listed = tool(&mut app, "list-commands", json!({ "filter": "lisp", "limit": 1000 })).unwrap();
        assert!(listed["commands"].as_array().unwrap().iter().all(|c| c["id"] != "lisp"));
    }

    #[test]
    fn selecting_by_handle_is_what_get_selection_reads_back() {
        let mut app = app();
        tool(&mut app, "run-command", json!({ "command": "circle", "params": { "center": [0, 0], "radius": 5 } })).unwrap();
        let handle = tool(&mut app, "query-entities", json!({})).unwrap()["entities"][0]["handle"].clone();
        assert_eq!(tool(&mut app, "select", json!({ "ids": [handle] })).unwrap()["selectedCount"], 1);
        let read = tool(&mut app, "get-selection", json!({ "geometry": true })).unwrap();
        assert_eq!(read["selectedIds"], json!([handle]));
        assert_eq!(read["entities"][0]["type"], "Circle");
        assert_eq!(tool(&mut app, "select", json!({ "clear": true })).unwrap()["selectedCount"], 0);
    }

    #[test]
    fn hiding_layers_is_one_undo_step_and_reports_what_it_could_not_find() {
        let mut app = app();
        for name in ["Walls", "Doors"] {
            tool(&mut app, "run-command", json!({ "command": "layer.new", "params": { "name": name } })).unwrap();
        }
        let visible = |app: &mut CadApp, name: &str| {
            let listed = tool(app, "query-buckets", json!({})).unwrap();
            listed["buckets"].as_array().unwrap().iter().find(|b| b["name"] == name).map(|b| b["visible"] == true)
        };
        let states = json!({ "states": [{ "name": "Walls", "visible": false }, { "id": "layer:Doors", "visible": false }, { "name": "Nowhere", "visible": false }] });
        let done = tool(&mut app, "apply-layer-visibility", states).unwrap();
        assert_eq!(done["changed"], 2);
        assert_eq!(done["failed"][0]["name"], "Nowhere");
        assert_eq!(visible(&mut app, "Walls"), Some(false));
        assert_eq!(visible(&mut app, "Doors"), Some(false));
        tool(&mut app, "undo", json!({})).unwrap();
        assert_eq!(visible(&mut app, "Walls"), Some(true));
        assert_eq!(visible(&mut app, "Doors"), Some(true), "both layers came back with one undo");
        tool(&mut app, "apply-layer-visibility", json!({ "states": [{ "name": "Walls", "visible": false }] })).unwrap();
        tool(&mut app, "apply-layer-visibility", json!({ "showAll": true })).unwrap();
        assert_eq!(visible(&mut app, "Walls"), Some(true));
    }

    #[test]
    fn a_capture_is_a_png_with_the_view_that_restores_it() {
        let mut app = app();
        tool(&mut app, "run-command", json!({ "command": "rectang", "params": { "p1": [0, 0], "p2": [40, 20] } })).unwrap();
        let shot = tool(&mut app, "capture-view", json!({ "mode": "whole", "longEdgePx": 256 })).unwrap();
        assert!(shot["image"].as_str().unwrap().starts_with("iVBOR"), "base64 of a PNG");
        assert_eq!(shot["width"], 256);
        assert!(shot["height"].as_u64().unwrap() < 256);
        let before = shot["viewState"].clone();
        let framed = tool(&mut app, "frame-objects", json!({})).unwrap();
        assert_eq!(framed["previousViewState"], before);
        let back = tool(&mut app, "restore-view", json!({ "viewState": before })).unwrap();
        assert_eq!(back["viewState"]["center"], before["center"]);
        assert!(tool(&mut app, "capture-view", json!({ "mode": "sideways" })).is_err());
    }

    #[test]
    fn a_request_for_another_drawing_changes_nothing() {
        let link = Link::new(true);
        let mut app = app().with_studio(link.clone());
        crate::studio::publish(&app);
        let open = link.snapshot().document.runtime_id;
        let ctx = egui::Context::default();
        let draw = |expected: &str| {
            json!({ "name": "run-command", "expectedRuntimeDocumentId": expected,
                    "parameters": { "command": "line", "params": { "points": [[0, 0], [1, 1]] } } })
        };
        assert!(call(&mut app, &ctx, &draw("someone-else:1")).unwrap_err().starts_with("DOCUMENT_FENCE_MISMATCH"));
        assert_eq!(tool(&mut app, "query-entities", json!({})).unwrap()["count"], 0);
        call(&mut app, &ctx, &draw(&open)).unwrap();
        assert_eq!(tool(&mut app, "query-entities", json!({})).unwrap()["count"], 1);
    }

    #[test]
    fn a_change_waits_while_the_person_is_inside_a_command_and_reads_do_not() {
        let mut app = app();
        app.start("line");
        assert!(app.session.running.is_some());
        let error = tool(&mut app, "run-command", json!({ "command": "circle", "params": { "center": [0, 0], "radius": 1 } })).unwrap_err();
        assert!(error.starts_with("CAD_BUSY"), "{error}");
        assert!(tool(&mut app, "get-context", json!({})).is_ok());
        assert!(app.session.running.is_some(), "the person's command is still running");
    }

    #[test]
    fn the_context_names_the_open_drawing_and_is_empty_without_one() {
        let mut none = CadApp::new(Session::empty(), crate::Services::default());
        let empty = tool(&mut none, "get-context", json!({})).unwrap();
        assert_eq!(empty["document"], Value::Null);
        assert_eq!(empty["documents"], json!([]));
        let mut app = app();
        let context = tool(&mut app, "get-context", json!({})).unwrap();
        assert_eq!(context["documents"].as_array().unwrap().len(), 1);
        assert!(context["document"]["title"].is_string());
        assert!(context["document"].get("layers").is_none(), "layers come from query-buckets");
    }

    #[test]
    fn mesh_bundle_round_trips_lines_circles_and_external_meshes() {
        let mut src = app();
        tool(&mut src, "run-command", json!({ "command": "line", "params": { "points": [[0, 0], [100, 0]] } })).unwrap();
        tool(&mut src, "run-command", json!({ "command": "circle", "params": { "center": [50, 50], "radius": 25 } })).unwrap();
        let exported = tool(&mut src, "export-selected-mesh", json!({ "scope": "all" })).unwrap();
        assert_eq!(exported["exportedCount"], 2);
        let bundle = exported["bundle"].clone();
        assert_eq!(bundle["curves"].as_array().unwrap().len(), 2);

        let mut dst = app();
        let imported = tool(&mut dst, "import-mesh-bundle", json!({ "bundle": bundle })).unwrap();
        assert_eq!(imported["importedCount"], 2);
        assert_eq!(tool(&mut dst, "query-entities", json!({})).unwrap()["count"], 2);
        // Undo rolls back the entire import in one step.
        tool(&mut dst, "undo", json!({})).unwrap();
        assert_eq!(tool(&mut dst, "query-entities", json!({})).unwrap()["count"], 0);

        // External 3D mesh (e.g. from Rhino/Blender) also imports cleanly.
        let ext = json!({
            "schemaVersion": "3.1",
            "units": "mm",
            "meshes": [{ "id": "m1", "layerName": "RhinoWall", "vertices": [0,0,0, 10,0,0, 10,10,0], "indices": [0,1,2] }],
            "curves": []
        });
        let imp2 = tool(&mut dst, "import-mesh-bundle", json!({ "bundle": ext })).unwrap();
        assert_eq!(imp2["meshCount"], 1);
        assert_eq!(tool(&mut dst, "query-entities", json!({})).unwrap()["count"], 1);
    }

    // Studio's agent transfer compares these counts: a handle not in the drawing was counted as sent,
    // and the receiver said neither how many it was given nor what it left out.
    #[test]
    fn mesh_exchange_counts_what_was_found_given_and_left_out() {
        let mut src = app();
        tool(&mut src, "run-command", json!({ "command": "line", "params": { "points": [[0, 0], [100, 0]] } })).unwrap();
        let handle = tool(&mut src, "query-entities", json!({})).unwrap()["entities"][0]["handle"].clone();
        let exported = tool(&mut src, "export-selected-mesh", json!({ "scope": "selection-only", "ids": [handle, "FFFFFF"] })).unwrap();
        assert_eq!(exported["selectedCount"], 1, "the missing handle is not counted as selected");
        assert_eq!(exported["missingHandleCount"], 1);
        assert_eq!(exported["skipped"]["count"], 0);

        let mut dst = app();
        let triangles: Vec<u32> = (0..5_001u32).flat_map(|_| [0, 1, 2]).collect();
        let bundle = json!({
            "schemaVersion": "3.1", "units": "mm",
            "curves": [{ "points": [0,0,0, 10,0,0] }, { "points": [5,5,0] }],
            "meshes": [{ "vertices": [0,0,0, 10,0,0, 10,10,0], "faces": triangles }],
            "instances": [{ "definitionId": "d1" }],
        });
        let imported = tool(&mut dst, "import-mesh-bundle", json!({ "bundle": bundle })).unwrap();
        assert_eq!(imported["sourceCount"], 4);
        assert_eq!(imported["importedCount"], 2);
        assert_eq!(imported["skipped"]["count"], 2);
        assert_eq!(imported["skipped"]["byReason"], json!({ "unsupported": 1, "empty": 1 }));
        assert_eq!(imported["skipped"]["partialPieces"], 1);
        assert_eq!(imported["skipped"]["piecesByReason"], json!({ "limit": 1 }));
    }

    // Texts from AutoCAD (and this program's own export) never came in: `text` was given `position`
    // for `at`, and radians for degrees.
    #[test]
    fn a_received_text_comes_in_where_and_turned_as_it_was_sent() {
        let mut dst = app();
        let bundle = json!({
            "schemaVersion": "3.1", "units": "mm",
            "texts": [{ "text": "STAIR B", "position": { "x": 120.0, "y": 40.0, "z": 0 }, "height": 3.8, "rotation": std::f64::consts::FRAC_PI_2 }],
        });
        let imported = tool(&mut dst, "import-mesh-bundle", json!({ "bundle": bundle })).unwrap();
        assert_eq!((imported["textCount"].clone(), imported["skipped"]["count"].clone()), (json!(1), json!(0)));
        let back = tool(&mut dst, "export-selected-mesh", json!({ "scope": "all" })).unwrap();
        let text = &back["bundle"]["texts"][0];
        assert_eq!(text["text"], "STAIR B");
        assert_eq!((text["position"]["x"].clone(), text["position"]["y"].clone()), (json!(120.0), json!(40.0)));
        assert!((text["rotation"].as_f64().unwrap() - std::f64::consts::FRAC_PI_2).abs() < 1e-9, "{text}");
    }

    // `layer.set` has no `current` and `point` takes `at`: every received object went on the layer
    // that was current, and no point came in.
    #[test]
    fn received_objects_go_on_their_own_layers_and_points_come_in() {
        let mut dst = app();
        let bundle = json!({
            "schemaVersion": "3.1", "units": "mm",
            "curves": [{ "layerName": "WALLS", "points": [0,0,0, 10,0,0] }, { "layerName": "Site::Kerb", "points": [0,5,0, 10,5,0] }],
            "points": [{ "layerName": "SURVEY", "position": { "x": 3.0, "y": 4.0, "z": 0 } }],
            "texts": [{ "layerName": "0", "text": "A", "position": { "x": 0, "y": 0, "z": 0 }, "height": 1 }],
        });
        let imported = tool(&mut dst, "import-mesh-bundle", json!({ "bundle": bundle })).unwrap();
        assert_eq!((imported["pointCount"].clone(), imported["skipped"]["count"].clone()), (json!(1), json!(0)), "{imported}");
        let on = |app: &mut CadApp, layer: &str| tool(app, "query-entities", json!({ "layer": layer })).unwrap()["count"].clone();
        for layer in ["WALLS", "SURVEY", "Site__Kerb", "0"] {
            assert_eq!(on(&mut dst, layer), 1, "{layer}");
        }
        assert_eq!(dst.session.doc().unwrap().header.str("CLAYER", "0"), "0", "the current layer is left as it was");
        tool(&mut dst, "import-mesh-bundle", json!({ "bundle": bundle, "targetLayer": "FROM STUDIO" })).unwrap();
        assert_eq!(on(&mut dst, "FROM STUDIO"), 4);
    }

    #[test]
    fn the_whole_command_catalog_fits_one_answer_and_a_long_batch_is_refused_not_cut() {
        let mut app = app();
        let listed = tool(&mut app, "list-commands", json!({ "limit": 1_000_000 })).unwrap();
        assert_eq!(listed["returned"], listed["count"]);
        let step = json!({ "command": "point", "params": { "at": [0, 0] } });
        assert!(tool(&mut app, "run-batch", json!({ "steps": vec![step; MAX_STEPS + 1] })).is_err());
        assert_eq!(tool(&mut app, "query-entities", json!({})).unwrap()["count"], 0);
    }
}
