use std::{env, fs, path::PathBuf};

fn main() {
    let assets = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap())
        .join("../ui/src/core/assets/bundled");
    let mut output =
        String::from("pub fn embedded_asset(path: &str) -> Option<&'static [u8]> { match path {\n");
    let mut dirs = vec![assets.clone()];
    while let Some(dir) = dirs.pop() {
        println!("cargo:rerun-if-changed={}", dir.display());
        for entry in fs::read_dir(dir).expect("bundled mapper assets") {
            let path = entry.expect("mapper asset entry").path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().and_then(|ext| ext.to_str()) == Some("png") {
                let relative = path
                    .strip_prefix(&assets)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                output.push_str(&format!(
                    "{relative:?} => Some(include_bytes!({path:?})),\n"
                ));
            }
        }
    }
    output.push_str("_ => None } }\n");
    let dest = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("assets.rs");
    fs::write(dest, output).expect("write bundled mapper asset table");
}
