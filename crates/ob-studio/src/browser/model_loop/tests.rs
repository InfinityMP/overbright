use std::sync::Arc;

use ob_formats::formats::solid::{Material, Solid, Vertex};
use ob_formats::formats::texture::{Blend, PixelFormat, Scroll, Texture};

use super::*;
use crate::history::disk;

fn v(p: [f32; 3], uv: [f32; 2]) -> Vertex {
    Vertex { position: p, color: [1, 2, 3, 200], uv }
}

fn orig() -> Solid {
    Solid {
        name: "XC_CONE".into(),
        hash: 0xAB,
        bbox_min: [0.0; 3],
        bbox_max: [1.0, 1.0, 2.0],
        textures: vec![10, 11],
        vertices: vec![
            v([0.0, 0.0, 0.0], [0.0, 0.0]),
            v([1.0, 0.0, 0.0], [1.0, 0.0]),
            v([1.0, 1.0, 2.0], [1.0, 1.0]),
            v([0.0, 1.0, 2.0], [0.0, 1.0]),
        ],
        normals: vec![],
        light_materials: vec![],
        indices: vec![0, 1, 2, 0, 2, 3],
        materials: vec![
            Material { texture_slot: 0, light_material: 0xFF, first_index: 0, index_count: 3, flags: 5 },
            Material { texture_slot: 1, light_material: 0xFF, first_index: 3, index_count: 3, flags: 6 },
        ],
        mesh_flags: 0,
        markers: vec![],
        light_markers: vec![],
    }
}

fn tex(hash: u32, name: &str) -> Texture {
    Texture {
        name: name.into(),
        hash,
        width: 2,
        height: 2,
        format: PixelFormat::Rgba8,
        mip_count: 1,
        data: vec![200u8; 16].into(),
        palette: vec![],
        alpha_test: false,
        blend: Blend::None,
        rendering_order: 0,
        late_buckets: false,
        scroll: Scroll::default(),
    }
}

fn textures() -> HashMap<u32, Texture> {
    HashMap::from([(10, tex(10, "ASPHALT")), (11, tex(11, "PAINT"))])
}

fn mod_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ob-modelloop-{tag}-{}", ob_core::unique_tag())).join("docks");
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(ob_map::tools::map::store::FILE), "").unwrap();
    dir
}

fn history(dir: &Path) -> History {
    History::open(dir, &dir.join(".editor"), crate::MOD_DOCS, "test", Arc::new(disk::Real)).unwrap()
}

/// Look until a save settles (two looks), then take it in.
fn save(w: &mut ModelWatch, h: &mut History, text: &mut Option<String>) -> Vec<Result<Take, String>> {
    let mut out = vec![];
    for _ in 0..4 {
        w.tick(h, "test", text, &mut |r| out.push(r)).unwrap();
    }
    out
}

fn move_vertex(file: &Path, x: f32) {
    let bin = file.with_extension("bin");
    let mut b = std::fs::read(&bin).unwrap();
    b[0..4].copy_from_slice(&x.to_le_bytes());
    std::fs::write(&bin, b).unwrap();
}

/// Add a triangle with its own material `CHROME` to the file (reusing the positions).
fn add_object(file: &Path) {
    let mut doc: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    let bin = file.with_extension("bin");
    let mut b = std::fs::read(&bin).unwrap();
    while b.len() % 4 != 0 {
        b.push(0);
    }
    let at = b.len();
    for i in [0u16, 1, 2, 0] {
        b.extend_from_slice(&i.to_le_bytes());
    }
    doc["bufferViews"].as_array_mut().unwrap().push(json!({ "buffer": 0, "byteOffset": at, "byteLength": 8 }));
    let view = doc["bufferViews"].as_array().unwrap().len() - 1;
    doc["accessors"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "bufferView": view, "componentType": 5123, "count": 3, "type": "SCALAR" }));
    let acc = doc["accessors"].as_array().unwrap().len() - 1;
    doc["materials"].as_array_mut().unwrap().push(json!({ "name": "CHROME" }));
    let mat = doc["materials"].as_array().unwrap().len() - 1;
    let attrs = doc["meshes"][0]["primitives"][0]["attributes"].clone();
    doc["meshes"][0]["primitives"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "attributes": attrs, "indices": acc, "material": mat, "mode": 4 }));
    doc["buffers"][0]["byteLength"] = json!(b.len());
    std::fs::write(&bin, b).unwrap();
    std::fs::write(file, serde_json::to_string_pretty(&doc).unwrap()).unwrap();
}

#[test]
fn the_view_export_says_so_and_carries_colours_and_every_range() {
    let mut o = orig();
    // A range cut by the end of the index array, and one wholly past it.
    o.materials.push(Material { texture_slot: 0, light_material: 0xFF, first_index: 3, index_count: 12, flags: 0 });
    o.materials.push(Material { texture_slot: 0, light_material: 0xFF, first_index: 40, index_count: 3, flags: 0 });
    let (doc, buf, _) = gltf::build(&o, &textures(), "x", "L4RA").unwrap();
    assert_eq!(doc["asset"]["extras"]["ob_view"], json!(true));
    let prims = doc["meshes"][0]["primitives"].as_array().unwrap();
    assert_eq!(prims.len(), 3);
    assert_eq!(prims[2]["extras"], json!({ "ob_range": 2, "ob_clamped": true }));
    assert_eq!(doc["meshes"][0]["extras"]["ob_ranges_outside_indices"], json!([3]));
    let acc = &doc["accessors"][prims[2]["indices"].as_u64().unwrap() as usize];
    assert_eq!(acc["count"], json!(3));
    // COLOR_0 is RGBA from the game's BGRA, normalized bytes.
    let c = &doc["accessors"][prims[0]["attributes"]["COLOR_0"].as_u64().unwrap() as usize];
    assert_eq!(
        (c["componentType"].as_u64(), c["normalized"].as_bool(), c["type"].as_str()),
        (Some(5121), Some(true), Some("VEC4"))
    );
    let view = &doc["bufferViews"][c["bufferView"].as_u64().unwrap() as usize];
    let at = view["byteOffset"].as_u64().unwrap() as usize;
    assert_eq!(&buf[at..at + 4], &[3, 2, 1, 200]);
}

#[test]
fn a_saved_edit_is_one_step_and_undo_takes_the_save_back() {
    let dir = mod_dir("steps");
    let edir = dir.join(".editor");
    let o = orig();
    let refdir = gltf::reference_dir(&dir);
    let file = gltf::write_reference(&refdir, None, &o, &textures(), "L4RA").unwrap().gltf;
    let mut h = history(&dir);
    let mut w = ModelWatch::new(&dir, &edir, &file, o.clone(), textures(), "L4RA");
    w.set_racy_window(Duration::ZERO);
    let mut text = h.doc(FILE).map(str::to_string);
    // Nothing saved yet: nothing taken in.
    assert!(save(&mut w, &mut h, &mut text).is_empty());
    let steps = h.steps().len();

    move_vertex(&file, 3.0);
    let r = save(&mut w, &mut h, &mut text);
    assert_eq!(r.len(), 1, "{r:?}");
    assert!(matches!(r[0].as_ref().unwrap().result, Imported::Step(_)));
    assert_eq!(h.steps().len(), steps + 1);
    let kept = import::models_dir(&dir, false).join("XC_CONE.gltf");
    let first = std::fs::read(&kept).unwrap();
    assert_eq!(Models::parse(h.doc(FILE).unwrap()).unwrap().entries.len(), 1);

    move_vertex(&file, 5.0);
    assert_eq!(save(&mut w, &mut h, &mut text).len(), 1);
    assert_eq!(h.steps().len(), steps + 2);
    assert_ne!(std::fs::read(&kept).unwrap(), first);

    // Undo steps back exactly one save; the kept files follow.
    h.undo("test").unwrap();
    save(&mut w, &mut h, &mut text);
    assert_eq!(std::fs::read(&kept).unwrap(), first);
    h.undo("test").unwrap();
    save(&mut w, &mut h, &mut text);
    assert!(!kept.exists(), "the first save undone takes its files with it");
    assert!(Models::parse(h.doc(FILE).unwrap_or_default()).unwrap().entries.is_empty());
}

#[test]
fn new_objects_are_marked_as_your_own_and_kept_apart() {
    let dir = mod_dir("own");
    let edir = dir.join(".editor");
    let o = orig();
    let file = gltf::write_reference(&gltf::reference_dir(&dir), None, &o, &textures(), "L4RA").unwrap().gltf;
    let mut h = history(&dir);
    let mut w = ModelWatch::new(&dir, &edir, &file, o.clone(), textures(), "L4RA");
    w.set_racy_window(Duration::ZERO);
    let mut text = h.doc(FILE).map(str::to_string);
    add_object(&file);
    let r = save(&mut w, &mut h, &mut text);
    let t = r[0].as_ref().unwrap();
    assert_eq!(t.objects, vec![Piece { name: "CHROME".into(), triangles: 1 }]);
    assert!(words(t).contains("marked as your own (CHROME)"));
    let e = Models::parse(h.doc(FILE).unwrap()).unwrap().entries.values().next().unwrap().clone();
    assert_eq!(e.parts.len(), 2, "the model keeps its own parts");
    // The own objects are a shared file without the game's pictures; the model stays local-only.
    let shared = import::models_dir(&dir, true).join("XC_CONE.objects.gltf");
    let own: Value = serde_json::from_slice(&std::fs::read(&shared).unwrap()).unwrap();
    assert_eq!(own["asset"]["extras"]["origin"], json!("own"));
    assert!(own.get("images").is_none());
    assert!(import::models_dir(&dir, false).join("XC_CONE.gltf").is_file());
    assert!(
        crate::browser::gltf::NOTE_FILE.len() > 0 && import::models_dir(&dir, false).join(gltf::NOTE_FILE).is_file()
    );
    // A save with the object gone drops the shared file again.
    let file2 = gltf::write_reference(&gltf::reference_dir(&dir), None, &o, &textures(), "L4RA").unwrap().gltf;
    assert_eq!(file2, file);
    move_vertex(&file, 2.0);
    save(&mut w, &mut h, &mut text);
    assert!(!shared.exists());
}

#[test]
fn a_file_that_cannot_be_mapped_is_refused_and_makes_no_step() {
    let dir = mod_dir("refuse");
    let edir = dir.join(".editor");
    let o = orig();
    let file = gltf::write_reference(&gltf::reference_dir(&dir), None, &o, &textures(), "L4RA").unwrap().gltf;
    let mut h = history(&dir);
    let mut w = ModelWatch::new(&dir, &edir, &file, o.clone(), textures(), "L4RA");
    w.set_racy_window(Duration::ZERO);
    let mut text = h.doc(FILE).map(str::to_string);
    let steps = h.steps().len();
    let mut doc: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    doc["asset"]["extras"]["model"] = json!("OTHER");
    std::fs::write(&file, serde_json::to_string_pretty(&doc).unwrap()).unwrap();
    let r = save(&mut w, &mut h, &mut text);
    assert!(r[0].as_ref().unwrap_err().contains("exported from OTHER"), "{r:?}");
    assert_eq!(h.steps().len(), steps);
}

fn list_with(name: &str, blob: &str) -> String {
    format!(
        "format = 1\n\n[[model]]\nmodel = \"M\"\nhash = \"0x1\"\nregion = \"r\"\nvertices = 0\ntriangles = 0\nfiles = [{{ name = {name:?}, blob = {blob:?} }}]\nparts = []\nobjects = []\nobject_files = []\n"
    )
}

#[test]
fn a_list_that_names_a_file_outside_the_models_folder_is_refused() {
    let good = "0123456789abcdef";
    assert!(Models::parse(&list_with("a.gltf", good)).is_ok());
    for name in ["../x", "/abs", "a/b", "a\\b", "..", ".", "", "C:x"] {
        assert!(Models::parse(&list_with(name, good)).is_err(), "{name:?} must be refused");
    }
    for blob in ["../../../x", "/abs/path/xxxxx", "0123", "0123456789abcdeg", "0123456789ABCDEF", ""] {
        assert!(Models::parse(&list_with("a.gltf", blob)).is_err(), "{blob:?} must be refused");
    }
}

#[test]
fn materialize_and_removal_stay_under_their_folders() {
    let dir = mod_dir("escape");
    let edir = dir.join(".editor");
    let victim = dir.join("victim.txt");
    std::fs::write(&victim, b"keep").unwrap();
    let mut bad = Models::default();
    let entry = |name: &str, blob: &str| Entry {
        model: "M".into(),
        hash: "0x1".into(),
        region: "r".into(),
        files: vec![Kept { name: name.into(), blob: blob.into() }],
        vertices: 0,
        triangles: 0,
        parts: vec![],
        objects: vec![],
        object_files: vec![],
    };
    for (i, (n, b)) in [("../../victim.txt", "0123456789abcdef"), ("/abs", "0123456789abcdef"), ("a/b", "0123456789abcdef"), ("a", "../x")].iter().enumerate() {
        bad.entries.insert(format!("{i}"), entry(n, b));
    }
    assert!(wanted(&dir, &bad).is_err());
    assert!(materialize(&dir, &edir, &Models::default(), &bad).is_err());
    // As the list `before`, the same entries remove nothing.
    assert!(materialize(&dir, &edir, &bad, &Models::default()).is_ok());
    assert_eq!(std::fs::read(&victim).unwrap(), b"keep");
}
