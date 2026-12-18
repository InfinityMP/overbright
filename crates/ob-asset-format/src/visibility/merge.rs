//! A mod pack's `visibility.toml` of a region over the loaded one (docs/modding/asset-format/world.md §4.5,
//! docs/modding/world-effects.md): an outline and a visible list are named by their `section`. It works on the engine's
//! own model, so it applies the same over a base set and over the original files. An entry that is wrong is left out
//! alone; a file that is wrong as a whole is not used at all.

use super::*;
use crate::layer_ops::{Op, expect, op};

/// The entries left out of the file, each with the reason.
pub type LeftOut = Vec<Refusal>;

pub fn visibility(src: &str, all: &mut Visibility) -> Result<LeftOut, Refusal> {
    let doc = text::parse_toml(src)?;
    text::check_schema(&doc, &[text::Supported { kind: "visibility", major: 1, minor: 0 }])?;
    let mut tab = Tab::new(&doc, "visibility file");
    tab.str("schema")?;
    let (outlines, lists) = (tab.tables("outline", MAX_ROWS)?, tab.tables("list", MAX_ROWS)?);
    let unused = [("track", tab.tables("track", MAX_ROWS)?.len()), ("group", tab.tables("group", MAX_ROWS)?.len())];
    tab.finish()?;
    let mut out = LeftOut::new();
    for (i, t) in outlines.into_iter().enumerate() {
        if let Err(r) = outline(&mut Tab::new(t, "outline"), all) {
            out.push(r.in_field(&format!("outline[{i}]")));
        }
    }
    for (i, t) in lists.into_iter().enumerate() {
        if let Err(r) = list(&mut Tab::new(t, "visible list"), all) {
            out.push(r.in_field(&format!("list[{i}]")));
        }
    }
    for (key, n) in unused {
        if n > 0 {
            let m = "Overbright holds the whole region in memory: what the original loads ahead has no effect";
            out.push(Refusal::new(Rule::Mrg3, m).in_field(key));
        }
    }
    Ok(out)
}

fn outline(t: &mut Tab, all: &mut Visibility) -> Result<(), Refusal> {
    let op = op(t)?;
    let section = t.int("section", 0, 65535, None)? as u32;
    let at = all.boundaries.iter().position(|b| b.section == section);
    expect(op, at.is_some(), format_args!("the outline of section {section}"))?;
    let below = at.filter(|_| op == Op::Merge).map(|i| &all.boundaries[i]);
    let points = match (t.has("points"), below) {
        (false, Some(b)) => b.points.clone(),
        _ => read_points(t, "outline")?.into_iter().map(Vec2::from).collect(),
    };
    if points.len() < 3 {
        return Err(Refusal::new(Rule::Wld8, "an outline has at least 3 points").in_field("points"));
    }
    if !points.iter().all(|p| p.is_finite()) {
        return Err(Refusal::new(Rule::Wld7, "`points` is not finite").in_field("points"));
    }
    // The box is the points' own when it is not given; the point inside is the original's alone.
    let (lo, hi) = points.iter().fold((points[0], points[0]), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    let b = t.floats("bbox", Some([lo.x, lo.y, hi.x, hi.y]))?;
    t.floats::<2>("inside", Some([0.0; 2]))?;
    t.done()?;
    let new = DrivableBoundary { section, bbox_min: Vec2::new(b[0], b[1]), bbox_max: Vec2::new(b[2], b[3]), points };
    match at {
        Some(i) => all.boundaries[i] = new,
        None => all.boundaries.push(new),
    }
    Ok(())
}

fn list(t: &mut Tab, all: &mut Visibility) -> Result<(), Refusal> {
    let op = op(t)?;
    let section = ri::u32_field(t, "section", None)?;
    let at = all.lists.iter().position(|l| l.section == section);
    expect(op, at.is_some(), format_args!("the visible list of section {section}"))?;
    let below = at.filter(|_| op == Op::Merge).map(|i| all.lists[i].visible.clone());
    let mut visible: Vec<u32> = match (t.has("sections"), below) {
        (false, Some(b)) => b,
        (false, None) => return Err(missing("visible list", "sections")),
        (true, _) => numbers(t, "sections", LIST_ROOM)?.into_iter().map(u32::from).collect(),
    };
    let take = numbers(t, "remove_sections", LIST_ROOM)?;
    visible.retain(|s| !take.iter().any(|&x| u32::from(x) == *s));
    for s in numbers(t, "add_sections", LIST_ROOM)? {
        if !visible.contains(&u32::from(s)) {
            visible.push(u32::from(s));
        }
    }
    numbers(t, "u_after", LIST_ROOM)?;
    t.done()?;
    if visible.len() > LIST_ROOM {
        let m = format!("{} sections, a list holds at most {LIST_ROOM}", visible.len());
        return Err(Refusal::new(Rule::Wld8, m).in_field("sections"));
    }
    match at {
        Some(i) => all.lists[i].visible = visible,
        None => all.lists.push(VisibleSections { section, visible }),
    }
    Ok(())
}

/// The start of a mod's file: the outlines and lists as they stand, in the file that changes them.
pub fn visibility_file(all: &Visibility) -> String {
    let mut o = String::from("schema = \"ob.visibility/1.0\"\n");
    for b in &all.boundaries {
        rt::line(&mut o, format_args!("\n[[outline]]\nsection = {}", b.section));
        rt::line(&mut o, format_args!("bbox = {}", rt::vec(&[b.bbox_min.x, b.bbox_min.y, b.bbox_max.x, b.bbox_max.y])));
        let points: Vec<String> = b.points.iter().map(|p| rt::vec(&p.to_array())).collect();
        rt::line(&mut o, format_args!("points = [{}]", points.join(", ")));
    }
    for l in &all.lists {
        rt::line(&mut o, format_args!("\n[[list]]\nsection = {}\nsections = {:?}", l.section, l.visible));
    }
    o
}
