use super::*;

/// A chunk: id, size, body.
fn chunk(id: u32, body: &[u8]) -> Vec<u8> {
    let mut v = id.to_le_bytes().to_vec();
    v.extend_from_slice(&(body.len() as u32).to_le_bytes());
    v.extend_from_slice(body);
    v
}

/// A small chunk file: a container with two leaves, a zero padding chunk, a leaf, and a torn tail.
pub(crate) fn sample() -> Vec<u8> {
    let mut inner = chunk(0x0000_0010, b"alpha alpha!");
    inner.extend(chunk(0x0000_0011, &[1, 2, 3, 4]));
    let mut f = chunk(0x8000_0001, &inner);
    f.extend(chunk(0, &[0; 24]));
    f.extend(chunk(0x0000_0010, b"second 0x10"));
    f.extend_from_slice(&[9, 9, 9]);
    f
}

struct NoEncoder<'a>(&'a [u8]);
impl Source for NoEncoder<'_> {
    fn kept(&self, _: &str) -> Option<&[u8]> {
        Some(self.0)
    }
    fn encode(&self, node: &Node, _: &mut Vec<u8>) -> Result<(), String> {
        Err(format!("no encoder for {}", node.path))
    }
    fn copy_of(&self, o: &str, _: u64, _: u64) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(Rule::Res5, o.to_string()))
    }
}

fn map_of(content: &[u8], sc: &ChunkScaffold) -> FileMap {
    FileMap {
        original: "CARS/X/GEOMETRY.BIN".into(),
        original_size: content.len() as u64,
        original_digest: Alg::Sha256.of(content),
        container: Container::Chunks,
        content_size: content.len() as u64,
        content_digest: Alg::Xxh3_128.of(content),
        nodes: sc.nodes.clone(),
    }
}

#[test]
fn a_chunk_file_scaffolds_and_rebuilds_byte_for_byte() {
    let f = sample();
    let sc = ChunkScaffold::build(&f, "g.kept.bin", &mut |_| Claim::Default).unwrap();
    let m = map_of(&f, &sc);
    m.validate().unwrap();
    m.check_kept(&sc.kept).unwrap();
    let paths: Vec<&str> = m.nodes.iter().map(|n| n.path.as_str()).collect();
    assert_eq!(
        paths,
        ["0x80000001", "0x80000001/0x00000010", "0x80000001/0x00000011", "0x00000000", "0x00000010", "tail"]
    );
    assert_eq!(m.nodes[3].fate, Fate::Fill);
    let out = rebuild(&m, &NoEncoder(&sc.kept)).unwrap();
    assert_eq!(out, f);
    check_content(&m, &out).unwrap();
}

#[test]
fn repeated_ids_get_a_repeat_suffix() {
    let mut f = chunk(0x10, b"a");
    f.extend(chunk(0x10, b"b"));
    let sc = ChunkScaffold::build(&f, "k", &mut |_| Claim::Default).unwrap();
    assert_eq!(sc.nodes[1].path, "0x00000010#1");
}

#[test]
fn render_parse_is_stable() {
    let f = sample();
    let sc = ChunkScaffold::build(&f, "g.kept.bin", &mut |c| {
        if c.id == 0x11 {
            Claim::Decode { count: 1, items: vec!["car:X".into()], proof: Proof::Values, patches: vec![] }
        } else {
            Claim::Default
        }
    })
    .unwrap();
    let m = map_of(&f, &sc);
    let t = m.render();
    let back = FileMap::parse(&t).unwrap();
    assert_eq!(back, m);
    assert_eq!(back.render(), t);
}

#[test]
fn values_nodes_keep_a_shadow_and_bytes_nodes_keep_nothing() {
    let f = sample();
    let sc = ChunkScaffold::build(&f, "k", &mut |c| match c.id {
        0x10 if c.offset < 30 => Claim::Decode { count: 1, items: vec![], proof: Proof::Bytes, patches: vec![] },
        0x11 => Claim::Decode { count: 1, items: vec![], proof: Proof::Values, patches: vec![] },
        _ => Claim::Default,
    })
    .unwrap();
    let m = map_of(&f, &sc);
    let c = m.counts();
    assert_eq!((c.bytes, c.values), (1, 1));
    // The `bytes` node's bytes are not in the kept file; its encoder must give them.
    struct Enc<'a>(&'a [u8], &'a [u8]);
    impl Source for Enc<'_> {
        fn kept(&self, _: &str) -> Option<&[u8]> {
            Some(self.0)
        }
        fn encode(&self, n: &Node, out: &mut Vec<u8>) -> Result<(), String> {
            out.extend_from_slice(&self.1[n.offset as usize..n.end() as usize]);
            Ok(())
        }
        fn copy_of(&self, o: &str, _: u64, _: u64) -> Result<Vec<u8>, Refusal> {
            Err(Refusal::new(Rule::Res5, o.to_string()))
        }
    }
    assert!(!sc.kept.windows(10).any(|w| w == b"alpha alph"));
    assert_eq!(rebuild(&m, &Enc(&sc.kept, &f)).unwrap(), f);
}

#[test]
fn patches_fix_the_encoders_output() {
    // Too many patches for a small node is RES.6.
    let tiny = chunk(0x10, &[1; 4]);
    let sc = ChunkScaffold::build(&tiny, "k", &mut |_| Claim::Decode {
        count: 1,
        items: vec![],
        proof: Proof::Patched,
        patches: vec![(0, 1)],
    })
    .unwrap();
    assert_eq!(map_of(&tiny, &sc).validate().unwrap_err().rule, Rule::Res6);
    let big = vec![5u8; 400];
    let mut f2 = chunk(0x10, &big);
    f2[100] = 7;
    let sc = ChunkScaffold::build(&f2, "k", &mut |_| Claim::Decode {
        count: 1,
        items: vec![],
        proof: Proof::Patched,
        patches: vec![(100, 7)],
    })
    .unwrap();
    let m = map_of(&f2, &sc);
    m.validate().unwrap();
    m.check_kept(&sc.kept).unwrap();
    struct Enc(Vec<u8>);
    impl Source for Enc {
        fn kept(&self, _: &str) -> Option<&[u8]> {
            None
        }
        fn encode(&self, _: &Node, out: &mut Vec<u8>) -> Result<(), String> {
            out.extend_from_slice(&self.0);
            Ok(())
        }
        fn copy_of(&self, o: &str, _: u64, _: u64) -> Result<Vec<u8>, Refusal> {
            Err(Refusal::new(Rule::Res5, o.to_string()))
        }
    }
    struct Both<'a>(&'a [u8], Enc);
    impl Source for Both<'_> {
        fn kept(&self, _: &str) -> Option<&[u8]> {
            Some(self.0)
        }
        fn encode(&self, n: &Node, o: &mut Vec<u8>) -> Result<(), String> {
            self.1.encode(n, o)
        }
        fn copy_of(&self, o: &str, a: u64, b: u64) -> Result<Vec<u8>, Refusal> {
            self.1.copy_of(o, a, b)
        }
    }
    let mut enc = f2.clone();
    enc[100] = 0;
    assert_eq!(rebuild(&m, &Both(&sc.kept, Enc(enc))).unwrap(), f2);
}

#[test]
fn gaps_overlaps_and_short_maps_are_res1() {
    let f = sample();
    let sc = ChunkScaffold::build(&f, "k", &mut |_| Claim::Default).unwrap();
    let base = map_of(&f, &sc);
    let mut gap = base.clone();
    gap.nodes[4].offset += 1;
    assert_eq!(gap.validate().unwrap_err().rule, Rule::Res1);
    let mut short = base.clone();
    short.nodes.pop();
    assert_eq!(short.validate().unwrap_err().rule, Rule::Res1);
    let mut long = base.clone();
    long.content_size -= 1;
    assert_eq!(long.validate().unwrap_err().rule, Rule::Res1);
}

#[test]
fn a_values_node_without_kept_bytes_is_res2_and_external_res7() {
    let f = sample();
    let sc = ChunkScaffold::build(&f, "k", &mut |_| Claim::Default).unwrap();
    let mut m = map_of(&f, &sc);
    m.nodes[1].fate = Fate::Decoded;
    m.nodes[1].proof = Some(Proof::Values);
    m.nodes[1].kept = None;
    assert_eq!(m.validate().unwrap_err().rule, Rule::Res2);
    let mut m = map_of(&f, &sc);
    m.nodes[1].fate = Fate::External;
    assert_eq!(m.validate().unwrap_err().rule, Rule::Res7);
}

#[test]
fn a_wrong_rebuild_is_res3_and_a_kept_range_outside_is_res2() {
    let f = sample();
    let sc = ChunkScaffold::build(&f, "k", &mut |_| Claim::Default).unwrap();
    let m = map_of(&f, &sc);
    let mut bad = sc.kept.clone();
    bad[0] ^= 1;
    let out = rebuild(&m, &NoEncoder(&bad)).unwrap();
    assert_eq!(check_content(&m, &out).unwrap_err().rule, Rule::Res3);
    assert_eq!(m.check_kept(&sc.kept[..4]).unwrap_err().rule, Rule::Res2);
}

#[test]
fn copy_cycles_are_res5() {
    let mk = |name: &str, other: &str| {
        let mut n = Node::new("file", 0, 4, Fate::Copy);
        n.copy = Some(CopyRef { original: other.into(), offset: 0, size: 4 });
        FileMap {
            original: name.into(),
            original_size: 4,
            original_digest: Alg::Sha256.of(b""),
            container: Container::Plain,
            content_size: 4,
            content_digest: Alg::Xxh3_128.of(b""),
            nodes: vec![n],
        }
    };
    let (a, b) = (mk("A", "B"), mk("B", "A"));
    assert_eq!(check_copies(&[&a, &b]).unwrap_err().rule, Rule::Res5);
}

#[test]
fn a_run_node_covers_siblings_with_their_padding() {
    let mut f = chunk(0x10, b"one");
    f.extend(chunk(0, &[0; 5]));
    f.extend(chunk(0x10, b"two"));
    f.extend(chunk(0x20, b"other"));
    let sc = ChunkScaffold::build(&f, "k", &mut |c| {
        if c.id == 0x10 {
            Claim::Decode { count: 3, items: vec![], proof: Proof::Bytes, patches: vec![] }
        } else {
            Claim::Default
        }
    })
    .unwrap();
    assert_eq!(sc.nodes.len(), 2);
    assert_eq!((sc.nodes[0].count, sc.nodes[0].size), (3, 11 + 13 + 11));
    map_of(&f, &sc).validate().unwrap();
}

/// The fast reader and the general TOML reader give the same map for every shape the writer makes.
#[test]
fn fast_reader_equals_the_toml_reader() {
    let digest = |b: u8| Digest::Sha256([b; 32]);
    let mut nodes = Vec::new();
    let mut at = 0;
    let mut add = |mut n: Node| {
        n.offset = at;
        at += n.size;
        nodes.push(n);
    };
    let mut a = Node::new("0x00000010#1", 0, 8, Fate::Container);
    a.header = 8;
    a.count = 3;
    add(a);
    let mut b = Node::new("0x00000011", 0, 40, Fate::Decoded);
    b.items = vec!["car:X".into(), "tex y, z".into()];
    b.proof = Some(Proof::Bytes);
    add(b);
    let mut c = Node::new("0x00000012", 0, 16, Fate::Decoded);
    c.proof = Some(Proof::Patched);
    c.patch = Some(KeptRef { file: "k.bin".into(), offset: 32, count: 2, layout: Layout::BytePatch });
    add(c);
    let mut d = Node::new("0x00000013", 0, 24, Fate::Kept);
    d.kept = Some(KeptRef { file: "k.bin".into(), offset: 0, count: 24, layout: Layout::RawU8 });
    d.reason = Some("not read".into());
    add(d);
    let mut e = Node::new("0x00000000", 0, 32, Fate::Fill);
    e.fill = 0xAB;
    e.chunk = true;
    add(e);
    let mut f = Node::new("0x00000014", 0, 12, Fate::Copy);
    f.copy = Some(CopyRef { original: "A/B.BIN".into(), offset: 4, size: 12 });
    add(f);
    let mut g = Node::new("0x00000015", 0, 99, Fate::Kept);
    g.wrap = Some(Wrap { kind: "jdlz".into(), size: 50, digest: digest(7) });
    g.kept = Some(KeptRef { file: "k.bin".into(), offset: 0, count: 50, layout: Layout::RawU8 });
    g.external = Some(External { path: "x".into(), size: 3, sha256: digest(9) });
    add(g);
    let m = FileMap {
        original: "TRACKS/L4RA.BUN".into(),
        original_size: at,
        original_digest: digest(1),
        container: Container::Chunks,
        content_size: at,
        content_digest: Digest::Xxh3_128([2; 16]),
        nodes,
    };
    let text = m.render();
    let fast = super::fast::parse(&text).expect("the writer's own text is read by the fast reader");
    let toml: toml::Table = text.parse().unwrap();
    assert!(toml.contains_key("node"));
    assert_eq!(fast, m);
    // A text the fast reader refuses falls back to the general reader.
    let odd = text.replacen("\n[[node]]", "\n\n[[node]]", 1).replace("fate = \"fill\"", "fate = \"fill\" # note");
    assert!(super::fast::parse(&odd).is_none());
    assert_eq!(FileMap::parse(&odd).unwrap(), m);
}
