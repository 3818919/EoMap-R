use std::{env, fs, path::PathBuf};

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let version = env!("CARGO_PKG_VERSION");
        let version_parts = concat!(
            env!("CARGO_PKG_VERSION_MAJOR"),
            ",",
            env!("CARGO_PKG_VERSION_MINOR"),
            ",",
            env!("CARGO_PKG_VERSION_PATCH"),
            ",0"
        );
        println!("cargo:rerun-if-changed=assets/eomap-r.rc");
        println!("cargo:rerun-if-changed=assets/crescent-moon.ico");
        println!("cargo:rerun-if-changed=../LICENSE");
        println!("cargo:rerun-if-changed=../ui/LICENSE");
        println!("cargo:rerun-if-changed=assets/LICENSE-CODICONS");
        println!("cargo:rerun-if-changed=assets/LICENSE-SPECTRUM");
        embed_resource::compile(
            "assets/eomap-r.rc",
            &[
                format!("EOMAP_VERSION=\"{version}\""),
                format!("EOMAP_VERSION_PARTS={version_parts}"),
                format!("EOMAP_AUTHOR=\"{}\"", env!("CARGO_PKG_AUTHORS")),
            ],
        )
        .manifest_required()
        .expect("compile EoMap-R Windows resources");
    }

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
