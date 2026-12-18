//! tex_get BUNDLE NAME OUT.png [LEVEL]: one texture by its full name (hashed, so names
//! longer than the entry's field work) or by hex hash, its top level (or LEVEL's mip) as PNG.
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let want = u32::from_str_radix(a[1].trim_start_matches("0x"), 16).ok().filter(|_| a[1].starts_with("0x")).unwrap_or_else(|| ob_formats::formats::hash::bin_hash(&a[1].to_uppercase()));
    let raw = std::fs::read(&a[0])?;
    let data = ob_asset_format::packed::unpack(raw).map_err(anyhow::Error::msg)?;
    let mut textures = ob_asset_format::textures::packs_of(&data).into_iter().flatten().flatten();
    let Some(t) = textures.find(|t| t.hash == want) else { anyhow::bail!("not found") };
    println!("{} {:08x} {}x{} {:?} mips {}", t.name, t.hash, t.width, t.height, t.format, t.mip_count);
    image::save_buffer(&a[2], &t.decode_rgba(), t.width, t.height, image::ColorType::Rgba8).unwrap();
    Ok(())
}
