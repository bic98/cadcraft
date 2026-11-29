//! The reads PAULGA Studio's drawing tools make of the AutoCAD family (its change checks, area
//! and outline takeoff, layer judgement), answered the way the PAULGA AutoCAD plugin answers them,
//! so those tools work here unchanged (11-29: PAULGA CAD at AutoCAD's level).
//!
//! - `query-entities` with Studio's filters (`boundsMinX…`, `boundsMode`, `types`, `layers`,
//!   `spaceMode`) answers the plugin's rows: millimetres, the plugin's type words, lineweight and
//!   block attributes as fingerprints, and the page fields Studio pages by.
//! - `capture-drawing-vector` reads exact handles (or the space) as the plugin's geometry records
//!   in drawing units, with `units` named as the plugin names `$INSUNITS`.
//! - `query-layers`, `zoom-to-objects` and the selection's `items` take the plugin's shapes too.
//!
//! Everything here only reads, except `zoom-to-objects`, which moves the view.

use std::collections::BTreeSet;
use std::f64::consts::TAU;

use cadcraft_doc::{Drawing, Entity, EntityKind, Handle, Space};
use serde_json::{Map, Value, json};

use crate::CadApp;

/// The most rows one `query-entities` page returns, as the plugin's own limit.
const MAX_ROWS: u64 = 5000;
/// The most handles one `capture-drawing-vector` call reads (Studio asks `captureHandleScopeMaxHandles`).
pub const MAX_CAPTURE_HANDLES: u64 = 5000;
/// The most entities a space capture returns.
const MAX_CAPTURE_ENTITIES: u64 = 5000;
/// Bulge arcs are drawn with segments of at most this many degrees.
const BULGE_STEP_DEG: f64 = 2.0;
/// The most vertices one polyline record carries (the plugin's own cut); more is reported as cut.
const MAX_VERTICES: usize = 4096;
/// The most block attributes a row carries, as the plugin's fingerprint rule.
const MAX_ATTRIBUTES: usize = 64;

/// Whether a `query-entities` call is one of Studio's AutoCAD-family reads: it names one of the
/// plugin's filters, or asks only for a page (`{limit[, offset]}`) the way Studio reads the unit
/// scale and the total.
pub fn wants_rows(p: &Value) -> bool {
    const PLUGIN_KEYS: [&str; 8] = ["boundsMinX", "boundsMinY", "boundsMaxX", "boundsMaxY", "boundsMode", "types", "layers", "spaceMode"];
    let Some(object) = p.as_object() else { return false };
    if PLUGIN_KEYS.iter().any(|key| object.contains_key(*key)) {
        return true;
    }
    !object.is_empty() && object.keys().all(|key| key == "limit" || key == "offset")
}

/// Millimetres per drawing unit, and the plugin's name for the unit, from `$INSUNITS`.
pub fn units(d: &Drawing) -> (f64, &'static str) {
    match d.header.i64("INSUNITS", 4) {
        1 => (25.4, "Inches"),
        2 => (304.8, "Feet"),
        3 => (1_609_344.0, "Miles"),
        4 => (1.0, "Millimeters"),
        5 => (10.0, "Centimeters"),
        6 => (1000.0, "Meters"),
        7 => (1_000_000.0, "Kilometers"),
        8 => (25.4e-6, "Microinches"),
        9 => (0.0254, "Mils"),
        10 => (914.4, "Yards"),
        11 => (1e-7, "Angstroms"),
        12 => (1e-6, "Nanometers"),
        13 => (1e-3, "Micrometers"),
        14 => (100.0, "Decimeters"),
        15 => (10_000.0, "Dekameters"),
        16 => (100_000.0, "Hectometers"),
        21 => (1_200_000.0 / 3937.0, "USSurveyFeet"),
        // Unitless (and anything else): a drawing unit is read as a millimetre, as the plugin does.
        _ => (1.0, "Undefined"),
    }
}

/// The plugin's type word for an entity (its `MapType`).
pub fn type_word(kind: &EntityKind) -> &'static str {
    match kind {
        EntityKind::Insert(_) => "BlockReference",
        EntityKind::Line(_) => "Line",
        EntityKind::LwPolyline(_) | EntityKind::Polyline3d(_) => "Polyline",
        EntityKind::Circle(_) => "Circle",
        EntityKind::Arc(_) => "Arc",
        EntityKind::Ellipse(_) => "Ellipse",
        EntityKind::Spline(_) => "Spline",
        EntityKind::Text(_) => "Text",
        EntityKind::MText(_) => "MText",
        EntityKind::Dimension(_) => "Dimension",
        EntityKind::MLeader(_) => "MLeader",
        EntityKind::Leader(_) => "Leader",
        EntityKind::Hatch(_) => "Hatch",
        EntityKind::Point(_) => "Point",
        _ => "Other",
    }
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn xy(x: f64, y: f64) -> Value {
    json!({ "x": x, "y": y })
}

fn xyz(x: f64, y: f64, z: f64) -> Value {
    json!({ "x": x, "y": y, "z": z })
}

/// A polyline's points in drawing units, bulge arcs drawn as short segments, and its length
/// (bulge arcs measured as arcs). `None` points when it has more than [`MAX_VERTICES`].
fn lw_points(pl: &cadcraft_doc::LwPolyline) -> (Option<Vec<(f64, f64)>>, f64) {
    let n = pl.vertices.len();
    let mut points = Vec::with_capacity(n);
    let mut length = 0.0;
    let segments = if pl.closed { n } else { n.saturating_sub(1) };
    if let Some(first) = pl.vertices.first() {
        points.push((first.p.x, first.p.y));
    }
    for i in 0..segments {
        let a = pl.vertices[i].p;
        let b = pl.vertices[(i + 1) % n].p;
        let bulge = pl.vertices[i].bulge;
        let chord = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
        if bulge.abs() < 1e-12 || chord < 1e-12 {
            length += chord;
        } else {
            let theta = 4.0 * bulge.atan();
            let r = chord / (2.0 * (theta / 2.0).sin()).abs();
            length += r * theta.abs();
            // Centre: from the chord's midpoint along its left normal, r·cos(θ/2) for a positive
            // (counter-clockwise) bulge and the other way for a negative one; past a half circle
            // the cosine turns negative and the centre crosses the chord.
            let (mx, my) = ((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
            let (nx, ny) = (-(b.y - a.y) / chord, (b.x - a.x) / chord);
            let d = bulge.signum() * r * (theta / 2.0).cos();
            let (cx, cy) = (mx + nx * d, my + ny * d);
            let a0 = (a.y - cy).atan2(a.x - cx);
            let steps = ((theta.abs().to_degrees() / BULGE_STEP_DEG).ceil() as usize).max(2);
            for k in 1..steps {
                let t = a0 + theta * k as f64 / steps as f64;
                points.push((cx + r * t.cos(), cy + r * t.sin()));
            }
        }
        if !(pl.closed && i + 1 == n) {
            points.push((b.x, b.y));
        }
    }
    if points.len() > MAX_VERTICES {
        return (None, length);
    }
    (Some(points), length)
}

/// Shoelace area of a closed ring of points.
fn ring_area(points: &[(f64, f64)]) -> f64 {
    let n = points.len();
    if n < 3 {
        return 0.0;
    }
    let mut twice = 0.0;
    for i in 0..n {
        let (x0, y0) = points[i];
        let (x1, y1) = points[(i + 1) % n];
        twice += x0 * y1 - x1 * y0;
    }
    (twice / 2.0).abs()
}

fn arc_sweep(start: f64, end: f64) -> f64 {
    let s = (end - start).rem_euclid(TAU);
    if s < 1e-12 { TAU } else { s }
}

/// Length and area in drawing units, and whether the entity is closed, where it has them.
fn measures(kind: &EntityKind) -> (Option<f64>, Option<f64>, Option<bool>) {
    match kind {
        EntityKind::Line(l) => (Some(((l.b.x - l.a.x).powi(2) + (l.b.y - l.a.y).powi(2) + (l.b.z - l.a.z).powi(2)).sqrt()), None, Some(false)),
        EntityKind::LwPolyline(pl) => {
            let (points, length) = lw_points(pl);
            let area = if pl.closed { points.as_deref().map(ring_area) } else { None };
            (Some(length), area, Some(pl.closed))
        }
        EntityKind::Polyline3d(pl) => {
            let mut length = 0.0;
            let n = pl.points.len();
            let segments = if pl.closed { n } else { n.saturating_sub(1) };
            for i in 0..segments {
                let (a, b) = (pl.points[i], pl.points[(i + 1) % n]);
                length += ((b.x - a.x).powi(2) + (b.y - a.y).powi(2) + (b.z - a.z).powi(2)).sqrt();
            }
            let area = pl.closed.then(|| ring_area(&pl.points.iter().map(|p| (p.x, p.y)).collect::<Vec<_>>()));
            (Some(length), area, Some(pl.closed))
        }
        EntityKind::Circle(c) => (Some(TAU * c.radius), Some(std::f64::consts::PI * c.radius * c.radius), Some(true)),
        EntityKind::Arc(a) => (Some(a.radius * arc_sweep(a.start, a.end)), None, Some(false)),
        _ => (None, None, None),
    }
}

/// The colour the entity shows (`ByLayer` read from its layer), as the plugin's
/// `(colorIndex, colorHex, isByLayerColor)`.
fn colour(d: &Drawing, e: &Entity) -> (Option<i16>, String, bool) {
    use cadcraft_color::Color;
    let layer = d.layer(&e.common.layer);
    let by_layer = matches!(e.common.color, Color::ByLayer);
    let shown = match e.common.color {
        Color::ByLayer | Color::ByBlock => layer.map_or(Color::Index(7), |l| l.color),
        other => other,
    };
    match shown {
        Color::Index(i) => (Some(i16::from(i)), cadcraft_color::aci_rgb(i).hex(), by_layer),
        Color::True(rgb) => (None, rgb.hex(), by_layer),
        Color::ByLayer | Color::ByBlock => (Some(7), cadcraft_color::aci_rgb(7).hex(), by_layer),
    }
}

/// The plugin's lineweight enum value: -1 ByLayer, -2 ByBlock, -3 Default, else hundredths of a mm.
fn lineweight(e: &Entity) -> i64 {
    match e.common.lineweight {
        cadcraft_doc::Lineweight::ByLayer => -1,
        cadcraft_doc::Lineweight::ByBlock => -2,
        cadcraft_doc::Lineweight::Default => -3,
        cadcraft_doc::Lineweight::Mm100(n) => i64::from(n),
    }
}

fn text_preview(kind: &EntityKind) -> Option<String> {
    let raw = match kind {
        EntityKind::Text(t) => t.value.as_str(),
        EntityKind::MText(t) => t.contents.as_str(),
        _ => return None,
    };
    let plain: String = raw.chars().filter(|c| !c.is_control()).take(80).collect();
    (!plain.trim().is_empty()).then_some(plain)
}

/// A block reference's attributes as `{tag, value}` sorted by tag, at most [`MAX_ATTRIBUTES`],
/// and whether there were more.
fn attributes(kind: &EntityKind) -> Option<(Vec<Value>, bool)> {
    let EntityKind::Insert(insert) = kind else { return None };
    let mut pairs: Vec<(String, String)> = insert.attribs.iter().map(|a| (a.tag.clone(), a.text.value.clone())).collect();
    pairs.sort();
    let cut = pairs.len() > MAX_ATTRIBUTES;
    pairs.truncate(MAX_ATTRIBUTES);
    Some((pairs.into_iter().map(|(tag, value)| json!({ "tag": tag, "value": value })).collect(), cut))
}

/// The bounds Studio reads, in drawing units, or none for an entity that draws nothing.
fn bounds(d: &Drawing, e: &Entity) -> Option<[f64; 4]> {
    // `depth` is how deep in blocks `e` sits: a top-level entity is 0.
    let b = cadcraft_doc::entity_bounds(d, e, 0);
    (!b.is_empty() && b.min.x.is_finite() && b.min.y.is_finite() && b.max.x.is_finite() && b.max.y.is_finite())
        .then_some([b.min.x, b.min.y, b.max.x, b.max.y])
}

/// One `query-entities` row as the plugin writes it (millimetres).
fn row(d: &Drawing, e: &Entity, mm: f64, bbox: Option<[f64; 4]>) -> Value {
    let (index, hex, by_layer) = colour(d, e);
    let mut row = Map::new();
    row.insert("handle".into(), json!(e.handle.hex()));
    row.insert("type".into(), json!(type_word(&e.kind)));
    row.insert("layer".into(), json!(e.common.layer));
    row.insert("isByLayerColor".into(), json!(by_layer));
    if let Some(index) = index {
        row.insert("colorIndex".into(), json!(index));
    }
    row.insert("colorHex".into(), json!(hex));
    let linetype = if e.common.linetype.eq_ignore_ascii_case("bylayer") || e.common.linetype.is_empty() {
        d.layer(&e.common.layer).map_or_else(|| "Continuous".to_string(), |l| l.linetype.clone())
    } else {
        e.common.linetype.clone()
    };
    row.insert("linetype".into(), json!(linetype));
    let (length, area, closed) = measures(&e.kind);
    if let Some(length) = length {
        row.insert("lengthMm".into(), json!(round3(length * mm)));
    }
    if let Some(area) = area {
        row.insert("areaMm2".into(), json!(round3(area * mm * mm)));
    }
    if let Some(closed) = closed {
        row.insert("closed".into(), json!(closed));
    }
    if let Some([x0, y0, x1, y1]) = bbox {
        row.insert(
            "bbox".into(),
            json!({ "minX": round3(x0 * mm), "minY": round3(y0 * mm), "maxX": round3(x1 * mm), "maxY": round3(y1 * mm) }),
        );
    }
    if let EntityKind::Insert(insert) = &e.kind {
        row.insert("blockName".into(), json!(insert.block));
    }
    if let Some(text) = text_preview(&e.kind) {
        row.insert("textPreview".into(), json!(text));
    }
    row.insert("lineweight".into(), json!(lineweight(e)));
    if let Some((list, cut)) = attributes(&e.kind) {
        row.insert("attributes".into(), Value::Array(list));
        if cut {
            row.insert("attributesTruncated".into(), json!(true));
        }
    }
    Value::Object(row)
}

fn strings(p: &Value, key: &str) -> Option<Vec<String>> {
    p.get(key).and_then(Value::as_array).map(|list| list.iter().filter_map(Value::as_str).map(str::to_ascii_lowercase).collect())
}

fn number(p: &Value, key: &str) -> Option<f64> {
    p.get(key).and_then(Value::as_f64).filter(|v| v.is_finite())
}

/// The space Studio names (`spaceMode`: model by default, `paper` for the open layout).
fn space_of(p: &Value, current: &Space) -> Result<Space, String> {
    match p.get("spaceMode").and_then(Value::as_str).unwrap_or("model").to_ascii_lowercase().as_str() {
        "model" => Ok(Space::Model),
        "paper" => match current {
            Space::Paper(_) => Ok(current.clone()),
            Space::Model => Err("spaceMode paper: PAULGA CAD shows model space; open a layout tab first".into()),
        },
        other => Err(format!("spaceMode must be model or paper here, not `{other}`")),
    }
}

fn document_name(app: &CadApp) -> Option<String> {
    app.studio.as_ref().and_then(|link| link.snapshot().document.name)
}

fn runtime_id(app: &CadApp) -> Option<String> {
    app.studio.as_ref().map(|link| link.snapshot().document.runtime_id)
}

/// `query-entities` with the plugin's filters and answer.
pub fn query_entities(app: &mut CadApp, p: &Value) -> Result<Value, String> {
    let name = document_name(app);
    let runtime = runtime_id(app);
    let state = app.session.state().map_err(|e| e.to_string())?;
    let d = &state.doc;
    let (mm, _) = units(d);
    let space = space_of(p, &state.space)?;
    let types = strings(p, "types");
    let layers = strings(p, "layers");
    let window = match (number(p, "boundsMinX"), number(p, "boundsMinY"), number(p, "boundsMaxX"), number(p, "boundsMaxY")) {
        (Some(a), Some(b), Some(c), Some(e)) => Some([a.min(c), b.min(e), a.max(c), b.max(e)]),
        _ => None,
    };
    let intersects = p.get("boundsMode").and_then(Value::as_str).is_some_and(|m| m.eq_ignore_ascii_case("intersects"));
    let limit = p.get("limit").and_then(Value::as_u64).unwrap_or(1000).clamp(1, MAX_ROWS) as usize;
    let offset = p.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
    let mut total = 0usize;
    let mut rows = Vec::new();
    if let Some(store) = d.space(&space) {
        for e in store.iter() {
            if types.as_ref().is_some_and(|t| !t.iter().any(|w| w == &type_word(&e.kind).to_ascii_lowercase())) {
                continue;
            }
            if layers.as_ref().is_some_and(|l| !l.iter().any(|n| n == &e.common.layer.to_ascii_lowercase())) {
                continue;
            }
            let bbox = bounds(d, e);
            if let Some([wx0, wy0, wx1, wy1]) = window {
                // As the plugin: an active window drops entities without bounds; bounds are in mm.
                let Some([x0, y0, x1, y1]) = bbox.map(|b| b.map(|v| v * mm)) else { continue };
                let hit = if intersects {
                    x0 <= wx1 && x1 >= wx0 && y0 <= wy1 && y1 >= wy0
                } else {
                    x0 >= wx0 && x1 <= wx1 && y0 >= wy0 && y1 <= wy1
                };
                if !hit {
                    continue;
                }
            }
            if total >= offset && rows.len() < limit {
                rows.push(row(d, e, mm, bbox));
            }
            total += 1;
        }
    }
    let returned = rows.len();
    Ok(json!({
        "rows": rows,
        "count": returned,
        "returned": returned,
        "offset": offset,
        "totalMatched": total,
        "truncated": total > offset + returned,
        "scanTruncated": false,
        "scope": if matches!(space, Space::Model) { "model" } else { "paper" },
        "units": "mm",
        "unitToMmScale": mm,
        "documentName": name,
        "runtimeDocumentId": runtime,
    }))
}

/// One entity's geometry record as `capture-drawing-vector` writes it (drawing units).
fn geometry(e: &Entity) -> Option<(Value, Map<String, Value>, Option<String>, Option<String>, bool)> {
    let mut measurements = Map::new();
    let mut text = None;
    let mut dimension_text = None;
    let (length, area, _) = measures(&e.kind);
    if let Some(length) = length {
        measurements.insert("length".into(), json!(length));
    }
    if let Some(area) = area {
        measurements.insert("area".into(), json!(area));
    }
    let record = match &e.kind {
        EntityKind::Line(l) => json!({ "kind": "line", "start": xyz(l.a.x, l.a.y, l.a.z), "end": xyz(l.b.x, l.b.y, l.b.z) }),
        EntityKind::LwPolyline(pl) => {
            let (points, _) = lw_points(pl);
            let Some(points) = points else {
                return Some((json!({ "kind": "polyline", "closed": pl.closed, "points": [] }), measurements, None, None, true));
            };
            json!({ "kind": "polyline", "closed": pl.closed, "points": points.iter().map(|&(x, y)| xyz(x, y, pl.elevation)).collect::<Vec<_>>() })
        }
        EntityKind::Polyline3d(pl) => {
            if pl.points.len() > MAX_VERTICES {
                return Some((json!({ "kind": "polyline", "closed": pl.closed, "points": [] }), measurements, None, None, true));
            }
            json!({ "kind": "polyline", "closed": pl.closed, "points": pl.points.iter().map(|p| xyz(p.x, p.y, p.z)).collect::<Vec<_>>() })
        }
        EntityKind::Circle(c) => json!({ "kind": "circle", "center": xyz(c.center.x, c.center.y, c.center.z), "radius": c.radius, "normalZ": 1 }),
        EntityKind::Arc(a) => {
            let point = |t: f64| xyz(a.center.x + a.radius * t.cos(), a.center.y + a.radius * t.sin(), a.center.z);
            let mid = a.start + arc_sweep(a.start, a.end) / 2.0;
            json!({ "kind": "arc", "center": xyz(a.center.x, a.center.y, a.center.z), "radius": a.radius,
                    "start": point(a.start), "end": point(a.end), "midPoint": point(mid), "normalZ": 1 })
        }
        EntityKind::Insert(i) => json!({ "kind": "block_reference", "position": xyz(i.insert.x, i.insert.y, i.insert.z),
                                         "rotation": i.rotation, "scale": { "x": i.scale.x, "y": i.scale.y, "z": i.scale.z } }),
        EntityKind::Dimension(dm) => {
            measurements.insert("measurement".into(), json!(dm.measurement));
            let words = dm.text.trim();
            dimension_text = Some(if words.is_empty() || words == "<>" { format!("{}", round3(dm.measurement)) } else { dm.text.clone() });
            json!({ "kind": "dimension", "textPosition": xy(dm.text_mid.x, dm.text_mid.y) })
        }
        EntityKind::Text(t) => {
            text = Some(t.value.clone());
            json!({ "kind": "text", "position": xyz(t.insert.x, t.insert.y, t.insert.z), "height": t.height, "rotation": t.rotation })
        }
        EntityKind::MText(t) => {
            text = Some(t.contents.clone());
            json!({ "kind": "mtext", "position": xyz(t.insert.x, t.insert.y, t.insert.z), "height": t.height, "rotation": t.rotation })
        }
        _ => return None,
    };
    Some((record, measurements, text, dimension_text, false))
}

fn capture_record(d: &Drawing, e: &Entity) -> (Value, bool) {
    let mut out = Map::new();
    out.insert("handle".into(), json!(e.handle.hex()));
    out.insert("type".into(), json!(type_word(&e.kind)));
    out.insert("layer".into(), json!(e.common.layer));
    if let Some([x0, y0, x1, y1]) = bounds(d, e) {
        out.insert("bbox".into(), json!({ "minX": x0, "minY": y0, "maxX": x1, "maxY": y1 }));
    }
    let mut cut = false;
    match geometry(e) {
        Some((record, measurements, text, dimension_text, too_many)) => {
            out.insert("geometry".into(), record);
            if !measurements.is_empty() {
                out.insert("measurements".into(), Value::Object(measurements));
            }
            if let Some(text) = text.filter(|t| !t.trim().is_empty()) {
                out.insert("text".into(), json!(text));
            }
            if let Some(words) = dimension_text {
                out.insert("dimensionText".into(), json!(words));
            }
            cut = too_many;
        }
        None => {
            out.insert("geometry".into(), json!({ "kind": "other" }));
        }
    }
    if let EntityKind::Insert(insert) = &e.kind {
        out.insert("blockName".into(), json!(insert.block));
    }
    (Value::Object(out), cut)
}

/// `capture-drawing-vector`: `scope:"handles"` reads exactly those handles; otherwise the space.
pub fn capture_drawing_vector(app: &mut CadApp, p: &Value) -> Result<Value, String> {
    let name = document_name(app);
    let runtime = runtime_id(app);
    let state = app.session.state().map_err(|e| e.to_string())?;
    let d = &state.doc;
    let (mm, unit_name) = units(d);
    let space = space_of(p, &state.space)?;
    let store = d.space(&space);
    let by_handles = p.get("scope").and_then(Value::as_str) == Some("handles");
    let mut entities = Vec::new();
    let mut missing = Vec::new();
    let (mut truncated, mut geometry_cut) = (false, false);
    let mut requested = 0usize;
    if by_handles {
        let asked: Vec<String> = p.get("handles").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
        if asked.len() as u64 > MAX_CAPTURE_HANDLES {
            return Err(format!("capture-drawing-vector reads at most {MAX_CAPTURE_HANDLES} handles at once"));
        }
        requested = asked.len();
        let mut seen = BTreeSet::new();
        for raw in &asked {
            if !seen.insert(raw.to_ascii_uppercase()) {
                continue;
            }
            let found = Handle::parse_hex(raw).and_then(|h| store.and_then(|s| s.get(h)));
            match found {
                Some(e) => {
                    let (record, cut) = capture_record(d, e);
                    geometry_cut |= cut;
                    entities.push(record);
                }
                None => missing.push(json!({ "handle": raw, "reason": "not_found" })),
            }
        }
    } else {
        let max = p.get("maxEntities").and_then(Value::as_u64).unwrap_or(2000).clamp(1, MAX_CAPTURE_ENTITIES) as usize;
        for e in store.into_iter().flat_map(|s| s.iter()) {
            if entities.len() >= max {
                truncated = true;
                break;
            }
            let (record, cut) = capture_record(d, e);
            geometry_cut |= cut;
            entities.push(record);
        }
    }
    let returned = entities.len();
    Ok(json!({
        "entities": entities,
        "truncated": truncated,
        "geometryTruncated": geometry_cut,
        "payloadTruncated": false,
        "spaceMode": if matches!(space, Space::Model) { "model_space" } else { "paper_space" },
        "units": unit_name,
        "unitToMmScale": mm,
        "documentName": name,
        "runtimeDocumentId": runtime,
        "requestedHandles": { "count": requested, "missing": missing.len(), "handles": missing },
        "summary": {
            "requestedHandleCount": requested,
            "missingRequestedHandleCount": missing.len(),
            "returnedEntityCount": returned,
            "truncated": truncated,
            "geometryTruncated": geometry_cut,
        },
    }))
}

/// `query-layers`: every layer as the plugin lists it, with object counts when asked.
pub fn query_layers(app: &mut CadApp, p: &Value) -> Result<Value, String> {
    let counts = p.get("counts").and_then(Value::as_bool) == Some(true);
    let state = app.session.state().map_err(|e| e.to_string())?;
    let d = &state.doc;
    let mut tally: std::collections::HashMap<String, u64> = std::collections::HashMap::new();
    if counts {
        for e in d.model.iter() {
            *tally.entry(e.common.layer.to_ascii_lowercase()).or_default() += 1;
        }
    }
    let items: Vec<Value> = d
        .layers
        .iter()
        .map(|l| {
            let colour = match l.color {
                cadcraft_color::Color::True(rgb) => rgb.hex(),
                other => cadcraft_color::aci_rgb(u8::try_from(other.to_aci().clamp(1, 255)).unwrap_or(7)).hex(),
            };
            let mut item = json!({
                "kind": "layer",
                "name": l.name,
                "on": l.on,
                "frozen": l.frozen,
                "locked": l.locked,
                "colorHex": colour,
                "linetype": l.linetype,
            });
            if counts {
                item["objectCount"] = json!(tally.get(&l.name.to_ascii_lowercase()).copied().unwrap_or(0));
            }
            item
        })
        .collect();
    Ok(json!({ "count": items.len(), "items": items }))
}

/// `zoom-to-objects`: frame the box Studio gives in millimetres (or the handles), with padding.
pub fn zoom_to_objects(app: &mut CadApp, p: &Value) -> Result<Value, String> {
    if let Some(ids) = ["handles", "ids"].iter().find_map(|key| p.get(*key).and_then(Value::as_array)).filter(|ids| !ids.is_empty()).cloned() {
        app.run("zoom", json!({ "mode": "object", "handles": ids }))?;
        return Ok(json!({ "zoomed": true, "by": "handles" }));
    }
    let (Some(a), Some(b), Some(c), Some(e)) = (number(p, "boundsMinX"), number(p, "boundsMinY"), number(p, "boundsMaxX"), number(p, "boundsMaxY")) else {
        return Err("provide handles, or all of boundsMinX/boundsMinY/boundsMaxX/boundsMaxY (mm)".into());
    };
    let mm = app.session.state().map(|s| units(&s.doc).0).map_err(|e| e.to_string())?;
    let pad = 1.0 + number(p, "paddingPct").unwrap_or(5.0).clamp(0.0, 100.0) / 100.0;
    let (x0, y0, x1, y1) = (a.min(c) / mm, b.min(e) / mm, a.max(c) / mm, b.max(e) / mm);
    let aspect = app.canvas.rect.filter(|r| r.width() > 1.0 && r.height() > 1.0).map_or(1.6, |r| f64::from(r.width() / r.height())).clamp(0.2, 5.0);
    let height = ((y1 - y0).max((x1 - x0) / aspect) * pad).max(1e-6);
    app.run("view.set", json!({ "center": [(x0 + x1) / 2.0, (y0 + y1) / 2.0], "height": height }))?;
    Ok(json!({ "zoomed": true, "by": "bounds" }))
}

/// The selection's `items` (`{id, handle, type, layer}`) the plugin's `get-selection` lists.
pub fn selection_items(app: &CadApp) -> Result<(Vec<Value>, f64), String> {
    let state = app.session.state().map_err(|e| e.to_string())?;
    let d = &state.doc;
    let items = state
        .selection
        .iter()
        .filter_map(|h| d.entity(*h))
        .map(|e| json!({ "id": e.handle.hex(), "handle": e.handle.hex(), "type": type_word(&e.kind), "layer": e.common.layer }))
        .collect();
    Ok((items, units(d).0))
}

// ---- writes: the AutoCAD plugin's layer, polyline and delete tools (Studio's outline drawings) ----

fn layer_name(p: &Value) -> Result<String, String> {
    ["layerName", "name"]
        .iter()
        .find_map(|key| p.get(*key).and_then(Value::as_str))
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(String::from)
        .ok_or_else(|| "a layer `layerName` is required".into())
}

fn has_layer(app: &CadApp, name: &str) -> bool {
    app.session.doc().ok().is_some_and(|d| d.layer(name).is_some())
}

fn aci(p: &Value) -> Option<u64> {
    p.get("colorIndex").and_then(Value::as_u64).filter(|i| (1..=255).contains(i))
}

/// `create-layer` {name, colorIndex?}: the layer, made if missing (`created`), in that colour.
pub fn create_layer(app: &mut CadApp, p: &Value) -> Result<Value, String> {
    let name = layer_name(p)?;
    if has_layer(app, &name) {
        return Ok(json!({ "created": false, "name": name }));
    }
    let mut params = json!({ "name": name });
    if let Some(color) = aci(p) {
        params["color"] = json!(color);
    }
    app.run("layer.new", params)?;
    Ok(json!({ "created": true, "name": name }))
}

/// `ensure-layer` {layerName, category?}: the layer, made if missing.
pub fn ensure_layer(app: &mut CadApp, p: &Value) -> Result<Value, String> {
    let name = layer_name(p)?;
    if has_layer(app, &name) {
        return Ok(json!({ "created": false, "layerName": name }));
    }
    app.run("layer.new", json!({ "name": name }))?;
    Ok(json!({ "created": true, "layerName": name }))
}

/// `change-layer-color` {layers, colorIndex}.
pub fn change_layer_color(app: &mut CadApp, p: &Value) -> Result<Value, String> {
    let color = aci(p).ok_or("change-layer-color needs `colorIndex` 1..255")?;
    let names: Vec<String> = p.get("layers").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
    if names.is_empty() {
        return Err("change-layer-color needs `layers`".into());
    }
    app.run("undo", json!({ "mode": "begin" }))?;
    let results: Vec<Value> = names
        .iter()
        .map(|name| match app.run("layer.set", json!({ "name": name, "color": color })) {
            Ok(_) => json!({ "layer": name, "errors": [] }),
            Err(error) => json!({ "layer": name, "errors": [error] }),
        })
        .collect();
    app.run("undo", json!({ "mode": "end" }))?;
    Ok(json!({ "results": results }))
}

/// One polyline from millimetre points (and optional bulges) into the drawing: its handle.
fn add_polyline(app: &mut CadApp, mm: f64, item: &Value) -> Result<String, String> {
    let points: Vec<(f64, f64)> = item
        .get("pointsMm")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|p| Some((p.get("x")?.as_f64()? / mm, p.get("y")?.as_f64()? / mm)))
        .collect();
    if points.len() < 2 {
        return Err("a polyline needs at least two `pointsMm`".into());
    }
    let closed = item.get("closed").and_then(Value::as_bool).unwrap_or(false);
    let bulges: Vec<f64> = item.get("bulges").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_f64).collect();
    let vertices: Vec<Value> = points
        .iter()
        .enumerate()
        .map(|(i, &(x, y))| match bulges.get(i).filter(|b| b.abs() > 1e-12) {
            Some(bulge) => json!({ "p": [x, y], "bulge": bulge }),
            None => json!([x, y]),
        })
        .collect();
    let made = app.run("pline", json!({ "vertices": vertices, "closed": closed }))?;
    made.get("handle").and_then(Value::as_str).map(String::from).ok_or_else(|| "the polyline was not made".into())
}

/// Draw `items` on `layer` as one undo step, the current layer left as it was.
fn add_polylines(app: &mut CadApp, layer: &str, items: &[Value]) -> Result<Vec<String>, String> {
    let mm = app.session.doc().map(|d| units(d).0).map_err(|e| e.to_string())?;
    if !has_layer(app, layer) {
        return Err(format!("no layer `{layer}`; ensure-layer first"));
    }
    let previous = app.session.doc().map(|d| d.header.str("CLAYER", "0").to_string()).unwrap_or_else(|_| "0".into());
    app.run("undo", json!({ "mode": "begin" }))?;
    let mut handles = Vec::new();
    let mut failure = None;
    if let Err(error) = app.run("layer.current", json!({ "name": layer })) {
        failure = Some(error);
    } else {
        for item in items {
            match add_polyline(app, mm, item) {
                Ok(handle) => handles.push(handle),
                Err(error) => {
                    failure = Some(error);
                    break;
                }
            }
        }
    }
    let _ = app.run("layer.current", json!({ "name": previous }));
    app.run("undo", json!({ "mode": "end" }))?;
    match failure {
        // What was drawn stays in this one undo step; Studio rolls it back by handle.
        Some(error) if handles.is_empty() => Err(error),
        Some(error) => Err(format!("{error} (after {} polylines: {})", handles.len(), handles.join(","))),
        None => Ok(handles),
    }
}

/// `create-polyline` {pointsMm, closed, layerName}: `{handles: [h]}`.
pub fn create_polyline(app: &mut CadApp, p: &Value) -> Result<Value, String> {
    let layer = layer_name(p)?;
    let handles = add_polylines(app, &layer, std::slice::from_ref(p))?;
    Ok(json!({ "handles": handles, "layerName": layer }))
}

/// `create-polylines` {polylines: [{pointsMm, closed, bulges?}], layerName}: `{handles}` in order.
pub fn create_polylines(app: &mut CadApp, p: &Value) -> Result<Value, String> {
    let layer = layer_name(p)?;
    let items = p.get("polylines").and_then(Value::as_array).cloned().unwrap_or_default();
    if items.is_empty() || items.len() > 5000 {
        return Err("create-polylines takes 1 to 5,000 `polylines`".into());
    }
    let vertices: usize = items.iter().map(|i| i.get("pointsMm").and_then(Value::as_array).map_or(0, Vec::len)).sum();
    if vertices > 200_000 {
        return Err("create-polylines takes at most 200,000 vertices a call".into());
    }
    let handles = add_polylines(app, &layer, &items)?;
    Ok(json!({ "handles": handles, "layerName": layer }))
}

/// `delete-objects` {ids}: erase the ones still in the drawing; `{deleted, deletedIds, missingIds}`.
pub fn delete_objects(app: &mut CadApp, p: &Value) -> Result<Value, String> {
    let asked: Vec<String> = ["ids", "handles"].iter().find_map(|k| p.get(*k).and_then(Value::as_array)).into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
    if asked.is_empty() {
        return Err("delete-objects needs `ids`".into());
    }
    let (present, missing): (Vec<String>, Vec<String>) = {
        let d = app.session.doc().map_err(|e| e.to_string())?;
        asked.into_iter().partition(|id| Handle::parse_hex(id).and_then(|h| d.entity(h)).is_some())
    };
    if !present.is_empty() {
        app.run("erase", json!({ "handles": present }))?;
    }
    Ok(json!({ "deleted": present.len(), "deletedIds": present, "missingIds": missing }))
}

// ---- export-plan-lines: the lines of some layers, into blocks too, in millimetres ----

fn sampled(kind: &EntityKind) -> Option<(Vec<(f64, f64, f64)>, bool)> {
    let arc = |cx: f64, cy: f64, cz: f64, r: f64, start: f64, sweep: f64, closed: bool| {
        let steps = ((sweep.abs().to_degrees() / 5.0).ceil() as usize).max(4);
        let pts = (0..=steps).map(|i| {
            let t = start + sweep * i as f64 / steps as f64;
            (cx + r * t.cos(), cy + r * t.sin(), cz)
        });
        let mut pts: Vec<_> = pts.collect();
        if closed {
            pts.pop();
        }
        (pts, closed)
    };
    match kind {
        EntityKind::Line(l) => Some((vec![(l.a.x, l.a.y, l.a.z), (l.b.x, l.b.y, l.b.z)], false)),
        EntityKind::LwPolyline(pl) => lw_points(pl).0.map(|pts| (pts.into_iter().map(|(x, y)| (x, y, pl.elevation)).collect(), pl.closed)),
        EntityKind::Polyline3d(pl) => Some((pl.points.iter().map(|p| (p.x, p.y, p.z)).collect(), pl.closed)),
        EntityKind::Circle(c) => Some(arc(c.center.x, c.center.y, c.center.z, c.radius, 0.0, TAU, true)),
        EntityKind::Arc(a) => Some(arc(a.center.x, a.center.y, a.center.z, a.radius, a.start, arc_sweep(a.start, a.end), false)),
        EntityKind::Ellipse(e) => {
            let mut sweep = e.end - e.start;
            if sweep <= 0.0 {
                sweep += TAU;
            }
            let closed = (sweep - TAU).abs() < 1e-4;
            let steps = 72usize;
            let (mx, my) = (e.major.x, e.major.y);
            let (nx, ny) = (-my * e.ratio, mx * e.ratio);
            let mut pts: Vec<_> = (0..=steps)
                .map(|i| {
                    let t = e.start + sweep * i as f64 / steps as f64;
                    (e.center.x + mx * t.cos() + nx * t.sin(), e.center.y + my * t.cos() + ny * t.sin(), e.center.z)
                })
                .collect();
            if closed {
                pts.pop();
            }
            Some((pts, closed))
        }
        EntityKind::Spline(sp) => {
            let pts: Vec<_> = if sp.fit.is_empty() { sp.control.iter().map(|v| (v.x, v.y, 0.0)).collect() } else { sp.fit.iter().map(|v| (v.x, v.y, 0.0)).collect() };
            (pts.len() >= 2).then_some((pts, sp.closed))
        }
        _ => None,
    }
}

struct PlanLines<'a> {
    d: &'a Drawing,
    /// The layers whose lines are taken; none with `count_only`, which counts every layer's.
    layers: Option<BTreeSet<String>>,
    mm: f64,
    max: usize,
    curves: Vec<Value>,
    over: bool,
    count_only: bool,
    /// Lines per layer (lower-case key -> shown name, count), for `countOnly`.
    counts: std::collections::BTreeMap<String, (String, u64)>,
}

impl<'a> PlanLines<'a> {
    /// The lines among `entities` on the chosen layers; a block's contents follow its reference,
    /// those on layer 0 taking the reference's layer as AutoCAD draws them.
    fn walk(&mut self, entities: impl Iterator<Item = &'a std::sync::Arc<Entity>>, m: cadcraft_geom::Mat3, outer_layer: Option<&str>, depth: usize, owner: &str) {
        let d: &'a Drawing = self.d;
        for e in entities {
            if self.over {
                return;
            }
            let layer = match outer_layer {
                Some(outer) if e.common.layer == "0" => outer.to_string(),
                _ => e.common.layer.clone(),
            };
            if let EntityKind::Insert(insert) = &e.kind {
                if depth >= cadcraft_doc::MAX_BLOCK_DEPTH {
                    continue;
                }
                if let Some(block) = d.blocks.get(&insert.block) {
                    let inner = m.then_before(insert.transform(block.base.xy()));
                    let id = if depth == 0 { e.handle.hex() } else { owner.to_string() };
                    self.walk(block.entities.iter(), inner, Some(&layer), depth + 1, &id);
                }
                continue;
            }
            if self.layers.as_ref().is_some_and(|wanted| !wanted.contains(&layer.to_ascii_lowercase())) {
                continue;
            }
            if self.count_only {
                if sampled(&e.kind).is_some() {
                    let entry = self.counts.entry(layer.to_ascii_lowercase()).or_insert_with(|| (layer.clone(), 0));
                    entry.1 += 1;
                }
                continue;
            }
            let mut kind = e.kind.clone();
            if m != cadcraft_geom::Mat3::IDENTITY {
                kind.transform(&m);
            }
            let Some((points, closed)) = sampled(&kind) else { continue };
            if self.curves.len() >= self.max {
                self.over = true;
                return;
            }
            let id = if depth == 0 { e.handle.hex() } else { format!("{owner}/{}", e.handle.hex()) };
            let k = self.mm;
            self.curves.push(json!({
                "id": format!("curve_{id}"),
                "sourceObjectIds": [id],
                "layerName": layer,
                "type": "polyline",
                "closed": closed,
                "points": points.iter().map(|&(x, y, z)| xyz(round3(x * k), round3(y * k), round3(z * k))).collect::<Vec<_>>(),
            }));
        }
    }
}

/// `export-plan-lines` {layers, bundleFilePath, maxCurves} | {countOnly}: of what is selected, the
/// lines, polylines, arcs, circles, ellipses and splines on those layers, into blocks too, as a mesh
/// bundle in mm; with `countOnly`, how many lines each layer of the selection has (`layers`
/// [{name, lines, visible}], `total`), as the AutoCAD plugin's tool answers the plan survey.
pub fn export_plan_lines(app: &mut CadApp, p: &Value) -> Result<Value, String> {
    let count_only = p.get("countOnly").and_then(Value::as_bool) == Some(true);
    let layers: BTreeSet<String> = p.get("layers").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_ascii_lowercase).collect();
    if !count_only && layers.is_empty() {
        return Err("export-plan-lines needs `layers`".into());
    }
    let path = if count_only {
        String::new()
    } else {
        p.get("bundleFilePath").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).ok_or("export-plan-lines needs `bundleFilePath`")?.to_string()
    };
    let max = p.get("maxCurves").and_then(Value::as_u64).unwrap_or(250_000).clamp(1, 1_000_000) as usize;
    let name = document_name(app);
    let state = app.session.state().map_err(|e| e.to_string())?;
    let d = &state.doc;
    let picked: Vec<&std::sync::Arc<Entity>> = state.selection.iter().filter_map(|h| d.model.get(*h)).collect();
    if picked.is_empty() {
        return Err("NO_SELECTION: nothing is selected in PAULGA CAD's model space; select the plan first".into());
    }
    let mut lines = PlanLines {
        d,
        layers: (!count_only).then_some(layers),
        mm: units(d).0,
        max,
        curves: Vec::new(),
        over: false,
        count_only,
        counts: std::collections::BTreeMap::new(),
    };
    lines.walk(picked.into_iter(), cadcraft_geom::Mat3::IDENTITY, None, 0, "");
    if count_only {
        let rows: Vec<Value> = lines
            .counts
            .values()
            .map(|(layer, n)| {
                let visible = d.layer(layer).is_none_or(|l| l.on && !l.frozen);
                json!({ "name": layer, "lines": n, "visible": visible })
            })
            .collect();
        let total: u64 = lines.counts.values().map(|(_, n)| n).sum();
        return Ok(json!({ "layers": rows, "total": total }));
    }
    if lines.over {
        return Err(format!("PLAN_LINES_TOO_MANY: the chosen layers hold more than {max} lines; choose fewer layers"));
    }
    let count = lines.curves.len();
    let bundle = json!({
        "schemaVersion": "3.1",
        "units": "mm",
        "source": { "platform": super::PLATFORM, "documentName": name },
        "meshes": [], "curves": lines.curves, "points": [], "instances": [], "definitions": {}, "texts": [], "hatches": [],
        "stats": { "curveCount": count },
    });
    let bytes = serde_json::to_vec(&bundle).map_err(|e| format!("bundle serialize failed: {e}"))?;
    if let Some(parent) = std::path::Path::new(&path).parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(&path, &bytes).map_err(|e| format!("failed to write bundle file {path}: {e}"))?;
    Ok(json!({ "curveCount": count, "bundleFilePath": path, "bundleSizeBytes": bytes.len() }))
}

/// `import-topo-dxf` {dxfFilePath, targetDocumentPath | targetDocumentName}: a DXF Studio wrote
/// (a plan tool's result) into the drawing it was made for, as one undo step; `polylines`, `layers`.
pub fn import_topo_dxf(app: &mut CadApp, p: &Value) -> Result<Value, String> {
    let path = p.get("dxfFilePath").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).ok_or("import-topo-dxf needs `dxfFilePath`")?.to_string();
    if !std::path::Path::new(&path).is_file() {
        return Err(format!("no DXF at {path}"));
    }
    // The drawing it was made for must be the one open, as the AutoCAD plugin checks.
    let shown = document_name(app);
    let (open_name, open_path) = app
        .session
        .state()
        .map(|s| (shown.unwrap_or_else(|| s.title.clone()), s.path.clone()))
        .map_err(|e| e.to_string())?;
    if let Some(want) = p.get("targetDocumentPath").and_then(Value::as_str).filter(|w| !w.is_empty())
        && open_path.as_deref().is_none_or(|have| !have.eq_ignore_ascii_case(want))
    {
        return Err(format!("DOCUMENT_CHANGED: this was made for {want}; PAULGA CAD shows {open_name}"));
    }
    if let Some(want) = p.get("targetDocumentName").and_then(Value::as_str).filter(|w| !w.is_empty())
        && !open_name.eq_ignore_ascii_case(want)
    {
        return Err(format!("DOCUMENT_CHANGED: this was made for {want}; PAULGA CAD shows {open_name}"));
    }
    app.run("undo", json!({ "mode": "begin" }))?;
    let imported = app.run("import", json!({ "path": path }));
    app.run("undo", json!({ "mode": "end" }))?;
    let imported = imported?;
    let handles: Vec<Handle> = imported.get("handles").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).filter_map(Handle::parse_hex).collect();
    let polylines = app.session.doc().map_or(0, |d| {
        handles.iter().filter_map(|h| d.entity(*h)).filter(|e| matches!(e.kind, EntityKind::LwPolyline(_) | EntityKind::Polyline3d(_))).count()
    });
    let layers = match imported.get("layers") {
        Some(Value::Array(list)) => list.len() as u64,
        Some(v) => v.as_u64().unwrap_or(0),
        None => 0,
    };
    Ok(json!({ "polylines": polylines, "layers": layers, "imported": imported.get("imported").cloned().unwrap_or(json!(handles.len())) }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_geom::{PolyVertex, Vec2};

    fn pl(points: &[(f64, f64, f64)], closed: bool) -> cadcraft_doc::LwPolyline {
        cadcraft_doc::LwPolyline {
            vertices: points.iter().map(|&(x, y, bulge)| PolyVertex { p: Vec2::new(x, y), bulge, start_width: 0.0, end_width: 0.0 }).collect(),
            closed,
            const_width: 0.0,
            elevation: 0.0,
            plinegen: false,
        }
    }

    #[test]
    fn a_square_polyline_measures_as_the_plugin_does() {
        let square = pl(&[(0.0, 0.0, 0.0), (10.0, 0.0, 0.0), (10.0, 10.0, 0.0), (0.0, 10.0, 0.0)], true);
        let (points, length) = lw_points(&square);
        assert_eq!(points.unwrap().len(), 4);
        assert!((length - 40.0).abs() < 1e-9);
        let (len, area, closed) = measures(&EntityKind::LwPolyline(square));
        assert!((len.unwrap() - 40.0).abs() < 1e-9);
        assert!((area.unwrap() - 100.0).abs() < 1e-9);
        assert_eq!(closed, Some(true));
    }

    #[test]
    fn a_bulge_is_measured_as_an_arc_and_drawn_on_its_circle() {
        // A half circle of radius 5 from (0,0) to (10,0): bulge 1.
        let half = pl(&[(0.0, 0.0, 1.0), (10.0, 0.0, 0.0)], false);
        let (points, length) = lw_points(&half);
        assert!((length - std::f64::consts::PI * 5.0).abs() < 1e-9);
        let points = points.unwrap();
        assert!(points.len() > 10);
        for (x, y) in &points {
            assert!(((x - 5.0).powi(2) + y.powi(2)).sqrt() - 5.0 < 1e-6, "({x}, {y}) off the circle");
        }
        assert_eq!(points.first(), Some(&(0.0, 0.0)));
        assert_eq!(points.last(), Some(&(10.0, 0.0)));
    }

    #[test]
    fn studios_reads_are_recognised_and_the_old_ones_kept() {
        assert!(wants_rows(&json!({ "boundsMinX": 0, "boundsMinY": 0, "boundsMaxX": 1, "boundsMaxY": 1, "boundsMode": "intersects" })));
        assert!(wants_rows(&json!({ "types": ["Line"], "spaceMode": "model" })));
        assert!(wants_rows(&json!({ "limit": 1 })));
        assert!(wants_rows(&json!({ "limit": 5000, "offset": 5000 })));
        assert!(!wants_rows(&json!({ "type": "line", "layer": "wall" })));
        assert!(!wants_rows(&json!({ "window": [[0, 0], [1, 1]], "limit": 10 })));
        assert!(!wants_rows(&json!({})));
    }

    #[test]
    fn units_follow_insunits_as_the_plugin_names_them() {
        let mut d = Drawing::default();
        d.header.set_i64("INSUNITS", 6);
        assert_eq!(units(&d), (1000.0, "Meters"));
        d.header.set_i64("INSUNITS", 0);
        assert_eq!(units(&d), (1.0, "Undefined"));
    }
}
