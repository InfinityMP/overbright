//! `state_dump FILE`: every field of a world state file (`ob.state`, docs/developing/state-file.md), one per line.
fn main() -> anyhow::Result<()> {
    let Some(path) = std::env::args_os().nth(1) else {
        anyhow::bail!("usage: state_dump FILE (a world state file, ob.state)");
    };
    let file = ob_world::StateFile::read(std::path::Path::new(&path))?;
    print!("{}", file.dump()?);
    Ok(())
}
