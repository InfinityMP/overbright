//! The reader of the glTF profile (meshes.md §3): a scanner over the file's bytes that parses only what the profile
//! holds, straight into [`Solid`]s, with the solid nodes parsed in parallel. It is the loader's hot path: a general
//! JSON tree took four times as long as the original's parser on the same car.

use super::doc::{HEADER_WORDS, Layout, MESH_HEADER_WORDS, Marker, Mesh, RANGE_LEN, Solid};
use super::gltf::{AXES, HEADER_F32, HEADER_U32, IDENTITY, MESH_U32, SCHEMA};
use rayon::prelude::*;
use std::borrow::Cow;

struct P<'a> {
    b: &'a [u8],
    i: usize,
}

type Key<'a> = Cow<'a, str>;

impl<'a> P<'a> {
    fn new(b: &'a [u8]) -> Self {
        P { b, i: 0 }
    }
    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t') {
            self.i += 1;
        }
    }
    fn peek(&mut self) -> Option<u8> {
        self.ws();
        self.b.get(self.i).copied()
    }
    fn eat(&mut self, c: u8) -> Option<()> {
        (self.peek()? == c).then(|| self.i += 1)
    }
    fn string(&mut self) -> Option<Key<'a>> {
        self.eat(b'"')?;
        let start = self.i;
        let mut escaped = false;
        loop {
            match *self.b.get(self.i)? {
                b'"' => break,
                b'\\' => {
                    escaped = true;
                    self.i += 2;
                }
                _ => self.i += 1,
            }
        }
        let raw = &self.b[start..self.i];
        self.i += 1;
        if escaped {
            let q = &self.b[start - 1..self.i];
            serde_json::from_slice::<String>(q).ok().map(Cow::Owned)
        } else {
            std::str::from_utf8(raw).ok().map(Cow::Borrowed)
        }
    }
    fn number(&mut self) -> Option<&'a str> {
        self.ws();
        let start = self.i;
        while self.i < self.b.len() && matches!(self.b[self.i], b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E') {
            self.i += 1;
        }
        std::str::from_utf8(&self.b[start..self.i]).ok().filter(|s| !s.is_empty())
    }
    fn skip(&mut self) -> Option<()> {
        match self.peek()? {
            b'"' => self.string().map(|_| ()),
            b'{' | b'[' => {
                let mut depth = 0usize;
                loop {
                    match *self.b.get(self.i)? {
                        b'{' | b'[' => depth += 1,
                        b'}' | b']' => {
                            depth -= 1;
                            if depth == 0 {
                                self.i += 1;
                                return Some(());
                            }
                        }
                        b'"' => {
                            self.string()?;
                            continue;
                        }
                        _ => {}
                    }
                    self.i += 1;
                }
            }
            b't' | b'n' => {
                while self.i < self.b.len() && self.b[self.i].is_ascii_alphabetic() {
                    self.i += 1;
                }
                Some(())
            }
            b'f' => {
                self.i += 5;
                Some(())
            }
            _ => self.number().map(|_| ()),
        }
    }
    /// Starts an object.
    fn obj(&mut self) -> Option<bool> {
        self.eat(b'{')?;
        Some(true)
    }
    /// The next key of an object (its colon eaten), or None at the end.
    fn key(&mut self, first: &mut bool) -> Option<Option<Key<'a>>> {
        if self.peek()? == b'}' {
            self.i += 1;
            return Some(None);
        }
        if !*first {
            self.eat(b',')?;
        }
        *first = false;
        let k = self.string()?;
        self.eat(b':')?;
        Some(Some(k))
    }
    fn arr(&mut self) -> Option<()> {
        self.eat(b'[')
    }
    /// Whether another element follows in an array (comma eaten).
    fn more(&mut self, first: &mut bool) -> Option<bool> {
        if self.peek()? == b']' {
            self.i += 1;
            return Some(false);
        }
        if !*first {
            self.eat(b',')?;
        }
        *first = false;
        Some(true)
    }
    fn f32_bits(&mut self) -> Option<u32> {
        if self.peek()? == b'"' {
            let s = self.string()?;
            let h = s.strip_prefix("bits:0x")?;
            return u32::from_str_radix(h, 16).ok().filter(|_| h.len() == 8);
        }
        Some((self.number()?.parse::<f64>().ok()? as f32).to_bits())
    }
    fn u64(&mut self) -> Option<u64> {
        self.number()?.parse().ok()
    }
    fn u32(&mut self) -> Option<u32> {
        u32::try_from(self.u64()?).ok()
    }
    fn hash(&mut self) -> Option<u32> {
        u32::from_str_radix(self.string()?.strip_prefix("0x")?, 16).ok()
    }
    fn floats<const N: usize>(&mut self) -> Option<[u32; N]> {
        self.arr()?;
        let mut out = [0u32; N];
        let mut first = true;
        for o in out.iter_mut() {
            if !self.more(&mut first)? {
                return None;
            }
            *o = self.f32_bits()?;
        }
        (!self.more(&mut first)?).then_some(out)
    }
    fn hex(&mut self, n: usize) -> Option<Vec<u8>> {
        let s = self.string()?;
        if s.len() != n * 2 {
            return None;
        }
        (0..n).map(|i| u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok()).collect()
    }
    fn hashes(&mut self) -> Option<Vec<u32>> {
        self.arr()?;
        let mut v = Vec::new();
        let mut first = true;
        while self.more(&mut first)? {
            v.push(self.hash()?);
        }
        Some(v)
    }
}

enum Extra {
    View(usize),
    Bytes(Vec<u8>),
}

struct SolidNode {
    name: String,
    children: Vec<u32>,
    header: [u32; HEADER_WORDS],
    words: [u32; MESH_HEADER_WORDS],
    layout: Layout,
    /// `layout = "none"`: a solid with no geometry (meshes.md §3.4).
    placeholder: bool,
    name_truncated: bool,
    textures: Vec<u32>,
    light_materials: Option<Vec<u32>>,
    ranges: Vec<[u8; RANGE_LEN]>,
    extras: Vec<(u32, Extra)>,
}

struct MarkerNode {
    matrix: [u32; 16],
    hash: u32,
    kind: u32,
    u_0x08: u32,
    u_0x0c: u32,
}

enum Node {
    Solid(Box<SolidNode>),
    Marker(MarkerNode),
    Root(Vec<u32>),
}

fn parse_node(b: &[u8]) -> Option<Node> {
    let mut p = P::new(b);
    p.obj()?;
    let mut first = true;
    let mut name = String::new();
    let mut children = Vec::new();
    let mut matrix = None;
    let mut solid: Option<SolidNode> = None;
    let mut marker: Option<(u32, u32, u32, u32)> = None;
    let mut is_root = false;
    while let Some(k) = p.key(&mut first)? {
        match &*k {
            "name" => {
                name = p.string()?.into_owned();
                is_root |= name == "OB_Z_UP";
            }
            "children" => {
                p.arr()?;
                let mut f = true;
                while p.more(&mut f)? {
                    children.push(p.u32()?);
                }
            }
            "matrix" => matrix = Some(p.floats::<16>()?),
            "extensions" => {
                p.obj()?;
                let mut f = true;
                while let Some(e) = p.key(&mut f)? {
                    match &*e {
                        "OB_solid" => solid = Some(parse_solid_ext(&mut p)?),
                        "OB_marker" => marker = Some(parse_marker_ext(&mut p)?),
                        _ => p.skip()?,
                    }
                }
            }
            _ => p.skip()?,
        }
    }
    if is_root {
        return Some(Node::Root(children));
    }
    if let Some(mut s) = solid {
        s.name = name;
        s.children = children;
        return Some(Node::Solid(Box::new(s)));
    }
    let (hash, kind, u_0x08, u_0x0c) = marker?;
    Some(Node::Marker(MarkerNode { matrix: matrix?, hash, kind, u_0x08, u_0x0c }))
}

fn parse_marker_ext(p: &mut P) -> Option<(u32, u32, u32, u32)> {
    p.obj()?;
    let (mut h, mut k, mut a, mut c) = (None, 0, 0, 0);
    let mut first = true;
    while let Some(key) = p.key(&mut first)? {
        match &*key {
            "hash" => h = Some(p.hash()?),
            "kind" => k = p.u32()?,
            "u_0x08" => a = p.u32()?,
            "u_0x0c" => c = p.u32()?,
            _ => p.skip()?,
        }
    }
    Some((h?, k, a, c))
}

fn parse_solid_ext(p: &mut P) -> Option<SolidNode> {
    p.obj()?;
    let mut h = [0u32; HEADER_WORDS];
    for &(_, i, d) in HEADER_U32 {
        h[i] = d;
    }
    for &(_, i, d) in HEADER_F32 {
        h[i] = d;
    }
    for (i, &w) in AXES.iter().enumerate() {
        h[w] = IDENTITY[i];
    }
    let mut w = [0u32; MESH_HEADER_WORDS];
    for &(_, i, d) in MESH_U32 {
        w[i] = d;
    }
    let (mut layout, mut name_truncated, mut have_hash, mut have_tc) = (None, false, false, false);
    let mut placeholder = false;
    let mut mesh_tc = None;
    let (mut textures, mut light_materials, mut ranges, mut extras) = (None, None, None, Vec::new());
    let mut first = true;
    while let Some(k) = p.key(&mut first)? {
        let k: &str = &k;
        match k {
            "hash" => {
                h[4] = p.hash()?;
                have_hash = true;
            }
            "layout" => {
                let l = p.string()?;
                if &*l == "none" {
                    placeholder = true;
                    layout = Some(Layout::World24);
                } else {
                    layout = Layout::parse(&l);
                }
            }
            "name_truncated" => name_truncated = p.peek()? == b't' && p.skip().is_some(),
            "bbox_min" => h[8..11].copy_from_slice(&p.floats::<3>()?),
            "bbox_max" => h[12..15].copy_from_slice(&p.floats::<3>()?),
            "axes" => {
                let a = p.floats::<9>()?;
                for (i, &wd) in AXES.iter().enumerate() {
                    h[wd] = a[i];
                }
            }
            "translation" => h[28..31].copy_from_slice(&p.floats::<3>()?),
            "triangle_count" => {
                h[5] = p.u32()?;
                have_tc = true;
            }
            "mesh" => {
                p.obj()?;
                let mut f = true;
                while let Some(mk) = p.key(&mut f)? {
                    match &*mk {
                        "flags" => w[3] = p.u32()?,
                        "triangle_count" => mesh_tc = Some(p.u32()?),
                        n => match MESH_U32.iter().find(|t| t.0 == n) {
                            Some(&(_, i, _)) => w[i] = p.u32()?,
                            None => p.skip()?,
                        },
                    }
                }
            }
            "textures" => textures = Some(p.hashes()?),
            "light_materials" => light_materials = Some(p.hashes()?),
            "draw_ranges" => ranges = Some(parse_ranges(p)?),
            "extra_chunks" => {
                p.arr()?;
                let mut f = true;
                while p.more(&mut f)? {
                    p.obj()?;
                    let (mut id, mut view, mut bytes) = (None, None, None);
                    let mut g = true;
                    while let Some(xk) = p.key(&mut g)? {
                        match &*xk {
                            "id" => id = Some(p.hash()?),
                            "bufferView" => view = Some(p.u64()? as usize),
                            "bytes" => {
                                let s = p.string()?;
                                bytes = Some(
                                    (0..s.len() / 2)
                                        .map(|i| u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok())
                                        .collect::<Option<Vec<u8>>>()?,
                                );
                            }
                            _ => p.skip()?,
                        }
                    }
                    extras.push((id?, view.map(Extra::View).or(bytes.map(Extra::Bytes))?));
                }
            }
            n => {
                if let Some(&(_, i, _)) = HEADER_U32.iter().find(|t| t.0 == n) {
                    h[i] = p.u32()?;
                } else if let Some(&(_, i, _)) = HEADER_F32.iter().find(|t| t.0 == n) {
                    h[i] = p.f32_bits()?;
                } else {
                    p.skip()?;
                }
            }
        }
    }
    if !have_hash || !have_tc {
        return None;
    }
    w[9] = mesh_tc.unwrap_or(h[5]);
    let ranges = ranges?;
    w[4] = ranges.len() as u32;
    Some(SolidNode {
        name: String::new(),
        children: Vec::new(),
        header: h,
        words: w,
        layout: layout?,
        placeholder,
        name_truncated,
        textures: textures?,
        light_materials,
        ranges,
        extras,
    })
}

fn parse_ranges(p: &mut P) -> Option<Vec<[u8; RANGE_LEN]>> {
    p.arr()?;
    let mut out = Vec::new();
    let mut f = true;
    while p.more(&mut f)? {
        p.obj()?;
        let mut b = [0u8; RANGE_LEN];
        b[0x20] = 0xFF;
        let put = |b: &mut [u8; RANGE_LEN], at: usize, x: u32| b[at..at + 4].copy_from_slice(&x.to_le_bytes());
        let mut g = true;
        while let Some(k) = p.key(&mut g)? {
            match &*k {
                "bbox_min" => {
                    for (i, x) in p.floats::<3>()?.into_iter().enumerate() {
                        put(&mut b, i * 4, x);
                    }
                }
                "bbox_max" => {
                    for (i, x) in p.floats::<3>()?.into_iter().enumerate() {
                        put(&mut b, 0x10 + i * 4, x);
                    }
                }
                "index_count" => {
                    let x = p.u32()?;
                    put(&mut b, 0x0C, x);
                }
                "first_index" => {
                    let x = p.u32()?;
                    put(&mut b, 0x34, x);
                }
                "texture_slot" => b[0x1C] = u8::try_from(p.u64()?).ok()?,
                "u_0x1d" => b[0x1D..0x20].copy_from_slice(&p.hex(3)?),
                "light_material" => b[0x20] = u8::try_from(p.u64()?).ok()?,
                "palette" => b[0x21..0x34].copy_from_slice(&p.hex(19)?),
                "flags" => {
                    let x = p.u32()?;
                    put(&mut b, 0x38, x);
                }
                _ => p.skip()?,
            }
        }
        out.push(b);
    }
    Some(out)
}

/// Reads a solid list written by [`super::gltf::write_list`].
pub fn read_list<'a>(json: &[u8], bin: &'a [u8]) -> Result<Vec<Solid<'a>>, String> {
    let bad = |what: &str| format!("the glTF file is not a solid list of this profile: {what}");
    // The file's top level: the byte range of every member.
    let mut p = P::new(json);
    p.obj().ok_or_else(|| bad("not an object"))?;
    let (mut views, mut nodes, mut scenes) = (None, None, None);
    let mut first = true;
    while let Some(k) = p.key(&mut first).ok_or_else(|| bad("syntax"))? {
        p.ws();
        let from = p.i;
        p.skip().ok_or_else(|| bad("syntax"))?;
        let r = &json[from..p.i];
        match &*k {
            "bufferViews" => views = Some(r),
            "nodes" => nodes = Some(r),
            "scenes" => scenes = Some(r),
            _ => {}
        }
    }
    let (views, nodes, scenes) = (
        views.ok_or_else(|| bad("bufferViews"))?,
        nodes.ok_or_else(|| bad("nodes"))?,
        scenes.ok_or_else(|| bad("scenes"))?,
    );
    let schema = serde_json::from_slice::<serde_json::Value>(scenes)
        .ok()
        .and_then(|v| v.pointer("/0/extensions/OB_solid_list/schema").and_then(|s| s.as_str().map(str::to_string)))
        .ok_or_else(|| bad("no OB_solid_list.schema"))?;
    if schema != SCHEMA {
        return Err(bad(&format!("schema {schema}")));
    }
    // Buffer views: (offset, length).
    let mut vs = Vec::new();
    let mut p = P::new(views);
    p.arr().ok_or_else(|| bad("bufferViews"))?;
    let mut f = true;
    while p.more(&mut f).ok_or_else(|| bad("bufferViews"))? {
        p.obj().ok_or_else(|| bad("bufferViews"))?;
        let (mut o, mut l) = (0usize, 0usize);
        let mut g = true;
        while let Some(k) = p.key(&mut g).ok_or_else(|| bad("bufferViews"))? {
            match &*k {
                "byteOffset" => o = p.u64().ok_or_else(|| bad("byteOffset"))? as usize,
                "byteLength" => l = p.u64().ok_or_else(|| bad("byteLength"))? as usize,
                _ => p.skip().ok_or_else(|| bad("bufferViews"))?,
            }
        }
        vs.push((o, l));
    }
    let view = |i: usize| -> Option<&'a [u8]> {
        let &(o, l) = vs.get(i)?;
        bin.get(o..o.checked_add(l)?)
    };
    // Node ranges, then the nodes in parallel.
    let mut ranges = Vec::new();
    let mut p = P::new(nodes);
    p.arr().ok_or_else(|| bad("nodes"))?;
    let mut f = true;
    while p.more(&mut f).ok_or_else(|| bad("nodes"))? {
        p.ws();
        let from = p.i;
        p.skip().ok_or_else(|| bad("nodes"))?;
        ranges.push(&nodes[from..p.i]);
    }
    let mut parsed: Vec<Option<Node>> = ranges.par_iter().map(|r| parse_node(r)).collect();
    let Some(Some(Node::Root(top))) = parsed.first() else { return Err(bad("root node")) };
    let top = top.clone();
    let mut next_view = 0usize;
    let mut out = Vec::with_capacity(top.len());
    for t in top {
        let Some(Some(Node::Solid(s))) = parsed.get_mut(t as usize).map(Option::take) else {
            return Err(bad("a solid node"));
        };
        let (vv, iv): (&'a [u8], &'a [u8]) = if s.placeholder {
            (&[], &[])
        } else {
            let v = (
                view(next_view).ok_or_else(|| bad("vertex view"))?,
                view(next_view + 1).ok_or_else(|| bad("index view"))?,
            );
            next_view += 2;
            v
        };
        if vv.len() % s.layout.stride() != 0 {
            return Err(bad("vertex view"));
        }
        let mut words = s.words;
        words[13] = (vv.len() / s.layout.stride()) as u32;
        let mut extras = Vec::with_capacity(s.extras.len());
        for (id, e) in &s.extras {
            extras.push((
                *id,
                match e {
                    Extra::View(i) => Cow::Borrowed(view(*i).ok_or_else(|| bad("extra chunk view"))?),
                    Extra::Bytes(b) => Cow::Owned(b.clone()),
                },
            ));
        }
        next_view += s.extras.iter().filter(|(_, e)| matches!(e, Extra::View(_))).count();
        let markers = if s.children.is_empty() {
            None
        } else {
            let mut v = Vec::with_capacity(s.children.len());
            for &c in &s.children {
                let Some(Some(Node::Marker(m))) = parsed.get_mut(c as usize).map(Option::take) else {
                    return Err(bad("a marker node"));
                };
                v.push(Marker { hash: m.hash, kind: m.kind, u_0x08: m.u_0x08, u_0x0c: m.u_0x0c, matrix: m.matrix });
            }
            Some(v)
        };
        out.push(Solid {
            header: s.header,
            name: s.name,
            name_truncated: s.name_truncated,
            textures: s.textures,
            light_materials: s.light_materials,
            markers,
            mesh: Mesh {
                words,
                layout: s.layout,
                vertices: Cow::Borrowed(vv),
                ranges: s.ranges,
                indices: Cow::Borrowed(iv),
            },
            extras,
        });
    }
    Ok(out)
}
