use eomap_rust::gfx;
use std::{env, fs, path::Path};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    for path in env::args_os().skip(1) {
        let file = Path::new(&path)
            .file_stem()
            .and_then(|name| name.to_str())
            .ok_or("missing EGF name")?;
        let id: u32 = file
            .strip_prefix("gfx")
            .ok_or("expected gfxNNN.egf")?
            .parse()?;
        let bytes = fs::read(&path)?;
        let entries = gfx::index(&bytes)?;
        for (&resource, info) in &entries {
            let image = gfx::decode(info.bytes(&bytes)?)
                .map_err(|error| format!("{file}:{resource}: {error}"))?;
            assert_eq!((image.width, image.height), (info.width, info.height));
            println!(
                "{id},{resource},{},{},{:08x}",
                image.width,
                image.height,
                crc32fast::hash(&image.pixels)
            );
        }
    }
    Ok(())
}
