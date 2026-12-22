use eomap_rust::emf;
use std::{
    env, fs,
    io::{self, BufWriter, Write},
    path::Path,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut paths = env::args_os().skip(1).collect::<Vec<_>>();
    if paths.first().is_some_and(|arg| arg == "--encode-stdout") && paths.len() == 2 {
        let map = emf::decode(&fs::read(&paths[1])?)?;
        io::stdout().write_all(&emf::encode(&map)?)?;
        return Ok(());
    }
    paths.sort();
    let mut output = BufWriter::new(io::stdout().lock());
    let mut failures = 0;
    for path in paths {
        let path = Path::new(&path);
        match inspect(path, &mut output) {
            Ok(()) => {}
            Err(error) => {
                eprintln!("{}: {error}", path.display());
                failures += 1;
            }
        }
    }
    output.flush()?;
    if failures > 0 {
        return Err(format!("{failures} map(s) failed validation").into());
    }
    Ok(())
}

fn inspect(path: &Path, output: &mut impl Write) -> Result<(), Box<dyn std::error::Error>> {
    let bytes = fs::read(path)?;
    let mut map = emf::decode(&bytes)?;
    let written = emf::encode(&map)?;
    let rebuilt = emf::decode(&written)?;
    map.fill_tile = rebuilt.fill_tile;
    if map != rebuilt {
        return Err("Rust map model changed after re-encoding".into());
    }
    let record = serde_json::json!({
        "file": path.file_name().and_then(|s| s.to_str()),
        "name": map.name,
        "width": map.width,
        "height": map.height,
        "encodedSize": written.len(),
        "exact": written == bytes,
        "legacySignBytes": map.legacy_sign_bytes.as_ref().map(Vec::len),
    });
    serde_json::to_writer(&mut *output, &record)?;
    writeln!(output)?;
    Ok(())
}
