//! Write every texture of a bundle to PNG: tex_png <bundle> <out dir>.
fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("bundle");
    let out = std::path::PathBuf::from(args.next().unwrap_or(".".into()));
    let raw = std::fs::read(&path)?;
    let data = ob_asset_format::packed::unpack(raw).map_err(anyhow::Error::msg)?;
    for t in ob_asset_format::textures::packs_of(&data).into_iter().flatten().flatten() {
        let p = out.join(format!("{}.png", t.name));
        let _ = image::save_buffer(&p, &t.decode_rgba(), t.width, t.height, image::ColorType::Rgba8);
        println!("{}", p.display());
    }
    Ok(())
}
