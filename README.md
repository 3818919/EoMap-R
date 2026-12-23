# EoMap-R

An Endless Map File (EMF) editor for Endless Online. EoMap-R pairs a shared Rust engine with a native desktop editor and a browser editor built with WebAssembly. Use it to draw isometric maps, edit tile properties, and place warps, signs, NPCs, and items.

![EoMap-R demo showing isometric maps, tile editing, and NPC and item selection](docs/images/eomap-r-demo.gif)

## Requirements

- **Desktop:** A graphical environment with a supported graphics driver. Building from source requires Rust 1.90 or later and Cargo.
- **Browser:** Node.js 22, npm, Rust 1.88 or later, and the `wasm32-unknown-unknown` Rust target. Local map and graphics workflows require a browser with the File System Access API.
- **Graphics:** Supply your client’s EGF files from a local graphics folder or a Mapper Service. The editor needs `gfx003.egf`, `gfx004.egf`, `gfx005.egf`, `gfx006.egf`, `gfx007.egf`, and `gfx022.egf`.
- **Client PUB files for desktop previews and selection:** Supply `dtn001.enf` (NPCs) and `dat001.eif` (items) from the client that matches your maps. The desktop editor uses these catalogs for NPC previews on the map and for NPC and item selection. Sprite art comes from `gfx021.egf` for NPCs and `gfx023.egf` for items.

## Native desktop

Download the standalone Windows x86-64 executable or Linux x86-64 AppImage from [GitHub Releases](https://github.com/3818919/EoMap-R/releases). On Linux, mark the AppImage executable with `chmod +x EoMap-R-x86_64.AppImage`. If FUSE is unavailable, launch it with `./EoMap-R-x86_64.AppImage --appimage-extract-and-run`.

To build from source, run these commands from the repository root:

```sh
cargo build --release --locked --manifest-path desktop/Cargo.toml
cargo run --release --locked --manifest-path desktop/Cargo.toml -- --gfx /path/to/gfx /path/to/map.emf
```

Both launch arguments are optional. Use **File → Settings** to select a graphics folder, a custom mapper-assets folder, or a Mapper Service. The release binary is built under `desktop/target/release/`.

In **File → Settings**, set **PUB folder** to the client folder containing both catalogs. The desktop editor can also discover a `pub/` folder beside the map directory or the client graphics directory.

## Browser development

From the repository root:

```sh
rustup target add wasm32-unknown-unknown
cd ui
npm ci
npm start
```

The development server opens the editor and reloads when browser source changes. Restart it after editing the Rust engine to rebuild WebAssembly.

| Command (from `ui/`) | Description |
| --- | --- |
| `npm ci` | Install the exact dependencies from the lockfile |
| `npm start` or `npm run start:web` | Build WebAssembly and start the development server |
| `npm run dist` or `npm run dist:web` | Build the standalone browser editor into `ui/dist/web/` |
| `npm run format` | Format JavaScript and Markdown with Prettier |

## Deploying to the web

Run `npm run dist:web` from `ui/` and serve the contents of `ui/dist/web/` over HTTPS or HTTP on localhost. Serve `index.html` and the generated scripts and styles from the same directory. The standalone build can open and save local maps through the browser’s File System Access API.

## Connected Mode

In **Settings → Connected Mode**, enable Connected Mode and enter the **Mapper Service URL**. This directs the editor to load graphics and mapper assets from that service.

### Hosting a Mapper Service

- Serve the required EGFs at `gfx/` relative to the service URL. For example, `https://mapper.example.com/gfx/gfx003.egf`.
- For desktop NPC and item previews and selection, also serve the two sprite EGFs at `gfx/gfx021.egf` and `gfx/gfx023.egf`, and the client catalogs at `pub/dtn001.enf` and `pub/dat001.eif`.
- Serve the contents of [`ui/src/core/assets/bundled/`](ui/src/core/assets/bundled/) at `assets/`, preserving subdirectories such as `specs/` and `entities/`.
- If the service and the browser editor use different origins, configure the service to allow the editor’s origin through CORS. Use HTTPS for the service when serving the editor over HTTPS.
- Enable ETags or another HTTP cache validator so browsers can revalidate assets efficiently.

### Forced Connected Mode

Pass `FORCE_CONNECTED_MODE_URL` to webpack to set the service URL and lock browser graphics loading to that service:

```sh
npm run start:web -- --env FORCE_CONNECTED_MODE_URL=https://mapper.example.com/
npm run dist:web -- --env FORCE_CONNECTED_MODE_URL=https://mapper.example.com/
```

## Dashboard build

`npm run dist:dashboard` from `ui/` builds into `ui/dist/dashboard/` for the EO Legends Dashboard integration. That build expects the Dashboard’s same-origin edit session, map endpoints, and graphics under `/map-editor/`. Use the standalone browser build for general web hosting.

## Tests

From the repository root:

```sh
cargo test --locked -- --skip installed_map_corpus_remains_semantically_stable
cargo test --locked --manifest-path desktop/Cargo.toml
```

The optional installed-map corpus test expects the original development fixture tree. To check a local map without modifying it, run `cargo run --locked --bin emf-audit -- /path/to/map.emf`. For interactive save tests, open a copy of the map.

## License and credits

EoMap-R uses the [MIT License](LICENSE) and builds on [Cirras/eomap-js](https://github.com/Cirras/eomap-js), whose [MIT notice](ui/LICENSE) is included. The source includes the license notices for [Microsoft Codicons](ui/LICENSE-CODICONS) and the [Adobe Spectrum sampler icon](desktop/assets/LICENSE-SPECTRUM).
