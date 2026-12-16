//! A fast reader for the map text [`FileMap::render`] writes (a base set's maps are that text exactly). It takes the
//! text line by line in the writer's own shapes and gives up (`None`) at anything else, a string with an escape
//! included; [`FileMap::parse`] then reads the text with the general TOML parser. The two give the same map for every
//! text this reader accepts (checked by the tests here and, on a real install, by the unit's round trip).

use super::{Container, CopyRef, External, Fate, FileMap, KeptRef, Layout, Node, Proof, Wrap};
use crate::digest::Digest;

/// A cursor over one line's value.
struct Cur<'a>(&'a str);

impl<'a> Cur<'a> {
    fn eat(&mut self, s: &str) -> Option<()> {
        self.0 = self.0.strip_prefix(s)?;
        Some(())
    }

    fn num(&mut self) -> Option<u64> {
        let n = self.0.bytes().take_while(u8::is_ascii_digit).count();
        // A leading zero would be a TOML error; leave it to the general parser.
        if n == 0 || (n > 1 && self.0.starts_with('0')) {
            return None;
        }
        let v = self.0[..n].parse().ok()?;
        self.0 = &self.0[n..];
        Some(v)
    }

    /// A basic string without escapes.
    fn string(&mut self) -> Option<&'a str> {
        self.eat("\"")?;
        let end = self.0.find('"')?;
        let s = &self.0[..end];
        if s.bytes().any(|b| b == b'\\' || b < 0x20) {
            return None;
        }
        self.0 = &self.0[end + 1..];
        Some(s)
    }

    fn done(&self) -> Option<()> {
        self.0.is_empty().then_some(())
    }
}

fn digest(s: &str) -> Option<Digest> {
    Digest::parse(s).ok()
}

fn kept_ref(c: &mut Cur) -> Option<KeptRef> {
    c.eat("{ file = ")?;
    let file = c.string()?.to_string();
    c.eat(", offset = ")?;
    let offset = c.num()?;
    c.eat(", count = ")?;
    let count = c.num()?;
    c.eat(", layout = ")?;
    let layout = Layout::parse(c.string()?)?;
    c.eat(" }")?;
    Some(KeptRef { file, offset, count, layout })
}

/// What a node's lines have given so far.
#[derive(Default)]
struct Pending {
    path: Option<String>,
    offset: Option<u64>,
    size: Option<u64>,
    fate: Option<Fate>,
    node: Option<Node>,
    wrap: (Option<String>, Option<u64>, Option<Digest>),
}

pub(super) fn parse(text: &str) -> Option<FileMap> {
    let mut lines = text.lines();
    let mut head = |key: &str| -> Option<String> {
        let l = lines.next()?;
        Some(l.strip_prefix(key)?.strip_prefix(" = ")?.to_string())
    };
    if head("schema")? != format!("\"{}\"", super::MAP_SCHEMA) {
        return None;
    }
    let original = {
        let v = head("original")?;
        let mut c = Cur(&v);
        let s = c.string()?.to_string();
        c.done()?;
        s
    };
    let num = |v: String| -> Option<u64> {
        let mut c = Cur(&v);
        let n = c.num()?;
        c.done()?;
        Some(n)
    };
    let dg = |v: String| -> Option<Digest> {
        let mut c = Cur(&v);
        let s = c.string()?;
        c.done()?;
        digest(s)
    };
    let original_size = num(head("original_size")?)?;
    let original_digest = dg(head("original_digest")?)?;
    let container = {
        let v = head("container")?;
        let mut c = Cur(&v);
        let s = c.string()?;
        c.done()?;
        Container::parse(s)?
    };
    let content_size = num(head("content_size")?)?;
    let content_digest = dg(head("content_digest")?)?;
    let mut nodes: Vec<Node> = Vec::new();
    let mut cur: Option<Pending> = None;
    let mut finish = |p: Pending, nodes: &mut Vec<Node>| -> Option<()> {
        let mut n = p.node?;
        n.path = p.path?;
        n.offset = p.offset?;
        n.size = p.size?;
        n.fate = p.fate?;
        match p.wrap {
            (Some(kind), Some(size), Some(digest)) => n.wrap = Some(Wrap { kind, size, digest }),
            (None, None, None) => {}
            _ => return None,
        }
        nodes.push(n);
        Some(())
    };
    for l in lines {
        if l.is_empty() {
            continue;
        }
        if l == "[[node]]" {
            if let Some(p) = cur.take() {
                finish(p, &mut nodes)?;
            }
            cur = Some(Pending { node: Some(Node::new("", 0, 0, Fate::Kept)), ..Default::default() });
            continue;
        }
        let p = cur.as_mut()?;
        let (key, val) = l.split_once(" = ")?;
        let mut c = Cur(val);
        let n = p.node.as_mut()?;
        match key {
            "path" => p.path = Some(c.string()?.to_string()),
            "offset" => p.offset = Some(c.num()?),
            "size" => p.size = Some(c.num()?),
            "fate" => p.fate = Some(Fate::parse(c.string()?)?),
            "count" => {
                let v = u32::try_from(c.num()?).ok().filter(|&v| v >= 1)?;
                n.count = v;
            }
            "header" => n.header = c.num()?,
            "wrap" => p.wrap.0 = Some(c.string()?.to_string()),
            "wrap_size" => p.wrap.1 = Some(c.num()?),
            "wrap_digest" => p.wrap.2 = Some(digest(c.string()?)?),
            "items" => {
                c.eat("[")?;
                if !c.0.starts_with(']') {
                    loop {
                        n.items.push(c.string()?.to_string());
                        if c.eat(", ").is_none() {
                            break;
                        }
                    }
                }
                c.eat("]")?;
            }
            "proof" => n.proof = Some(Proof::parse(c.string()?)?),
            "kept" => n.kept = Some(kept_ref(&mut c)?),
            "patch" => n.patch = Some(kept_ref(&mut c)?),
            "fill" => n.fill = u8::try_from(c.num()?).ok()?,
            "chunk" => {
                c.eat("true")?;
                n.chunk = true;
            }
            "copy" => {
                c.eat("{ original = ")?;
                let original = c.string()?.to_string();
                c.eat(", offset = ")?;
                let offset = c.num()?;
                c.eat(", size = ")?;
                let size = c.num()?;
                c.eat(" }")?;
                n.copy = Some(CopyRef { original, offset, size });
            }
            "external" => {
                c.eat("{ path = ")?;
                let path = c.string()?.to_string();
                c.eat(", size = ")?;
                let size = c.num()?;
                c.eat(", sha256 = ")?;
                let sha256 = digest(c.string()?)?;
                c.eat(" }")?;
                n.external = Some(External { path, size, sha256 });
            }
            "reason" => n.reason = Some(c.string()?.to_string()),
            _ => return None,
        }
        c.done()?;
    }
    if let Some(p) = cur.take() {
        finish(p, &mut nodes)?;
    }
    Some(FileMap { original, original_size, original_digest, container, content_size, content_digest, nodes })
}
