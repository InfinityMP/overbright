//! tex_find PATTERN FILE...: textures whose name contains PATTERN, with format, blend and alpha test.
fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let pat = args.next().expect("pattern");
    for path in args {
        let raw = std::fs::read(&path)?;
        let data = ob_asset_format::packed::unpack(raw).map_err(anyhow::Error::msg)?;
        let textures = ob_asset_format::textures::packs_of(&data).into_iter().flatten().flatten();
        for t in textures.filter(|t| t.name.contains(&pat)) {
            println!("{path}: {} {}x{} {:?} {:?} test {}", t.name, t.width, t.height, t.format, t.blend, t.alpha_test);
        }
    }
    Ok(())
}
