use crate::{edit, emf, gfx, render};
use std::cell::RefCell;

thread_local! {
    static INPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static OUTPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

// The host fills this buffer before calling eomap_call. Its pointer remains
// valid until the next input allocation within the same Wasm instance.
#[unsafe(no_mangle)]
pub extern "C" fn eomap_input(length: usize) -> *mut u8 {
    INPUT.with(|input| {
        let mut input = input.borrow_mut();
        input.resize(length, 0);
        input.as_mut_ptr()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn eomap_output_pointer() -> *const u8 {
    OUTPUT.with(|output| output.borrow().as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn eomap_output_length() -> usize {
    OUTPUT.with(|output| output.borrow().len())
}

#[unsafe(no_mangle)]
pub extern "C" fn eomap_call(operation: u32, arg: u32) -> u32 {
    let result = INPUT.with(|input| {
        let input = input.borrow();
        let input = input.as_slice();
        match operation {
            0 => emf::decode(input)
                .map_err(|error| error.to_string())
                .and_then(|map| serde_json::to_vec(&map).map_err(|error| error.to_string())),
            1 => serde_json::from_slice::<emf::Map>(input)
                .map_err(|error| error.to_string())
                .and_then(|map| emf::encode(&map).map_err(|error| error.to_string())),
            2 => gfx::index(input)
                .and_then(|index| serde_json::to_vec(&index).map_err(|error| error.to_string())),
            3 => gfx::decode(input).map(|bitmap| bitmap.pixels),
            4 => {
                let header = input.get(..4).ok_or("truncated map fill input");
                header
                    .map(|header| {
                        let width = u16::from_le_bytes([header[0], header[1]]) as usize;
                        let height = u16::from_le_bytes([header[2], header[3]]) as usize;
                        let values: Vec<_> = input[4..]
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .map(|value| i32::from_le_bytes(*value))
                            .collect();
                        edit::flood(width, height, arg as usize, &values)
                            .into_iter()
                            .flat_map(u32::to_le_bytes)
                            .collect()
                    })
                    .map_err(str::to_owned)
            }
            5 => serde_json::from_slice::<emf::Map>(input)
                .map_err(|error| error.to_string())
                .and_then(|mut map| {
                    edit::resize(&mut map, (arg >> 16) as u16, arg as u16)
                        .map_err(|error| error.to_string())?;
                    serde_json::to_vec(&map).map_err(|error| error.to_string())
                }),
            _ => Err("unknown eomap engine operation".into()),
        }
    });
    let (buffer, result) = match result {
        Ok(buffer) => (buffer, 0),
        Err(error) => (error.into_bytes(), 1),
    };
    OUTPUT.with(|output| *output.borrow_mut() = buffer);
    result
}

#[unsafe(no_mangle)]
pub extern "C" fn eomap_pick_x(x: f64, y: f64) -> i32 {
    render::pick(x, y).0
}

#[unsafe(no_mangle)]
pub extern "C" fn eomap_pick_y(x: f64, y: f64) -> i32 {
    render::pick(x, y).1
}

#[unsafe(no_mangle)]
pub extern "C" fn eomap_depth(x: i32, y: i32, layer: usize) -> i32 {
    render::depth(x, y, layer).unwrap_or_default()
}

#[unsafe(no_mangle)]
pub extern "C" fn eomap_alpha(layer: usize, selected: usize) -> f32 {
    render::alpha(layer, selected).unwrap_or_default()
}

#[unsafe(no_mangle)]
pub extern "C" fn eomap_place(x: i32, y: i32, layer: usize, width: i32, height: i32) -> i64 {
    let (x, y) = render::position(x, y, layer, width, height).unwrap_or_default();
    i64::from(x) << 32 | i64::from(y as u32)
}

thread_local! {
    static SCENES: RefCell<Vec<Option<render::SceneIndex>>> = const { RefCell::new(Vec::new()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn eomap_scene_new() -> usize {
    SCENES.with(|scenes| {
        let mut scenes = scenes.borrow_mut();
        if let Some(index) = scenes.iter().position(Option::is_none) {
            scenes[index] = Some(render::SceneIndex::default());
            index
        } else {
            scenes.push(Some(render::SceneIndex::default()));
            scenes.len() - 1
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn eomap_scene_free(handle: usize) {
    SCENES.with(|scenes| {
        if let Some(scene) = scenes.borrow_mut().get_mut(handle) {
            *scene = None;
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn eomap_scene_set(
    handle: usize,
    id: u32,
    layer: u32,
    depth: i32,
    left: i32,
    top: i32,
    width: i32,
    height: i32,
) {
    SCENES.with(|scenes| {
        if let Some(Some(scene)) = scenes.borrow_mut().get_mut(handle) {
            let bounds = render::Rect {
                left,
                top,
                right: left + width,
                bottom: top + height,
            };
            scene.upsert(id, layer, depth, bounds);
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn eomap_scene_remove(handle: usize, id: u32) {
    SCENES.with(|scenes| {
        if let Some(Some(scene)) = scenes.borrow_mut().get_mut(handle) {
            scene.remove(id);
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn eomap_scene_visible(
    handle: usize,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    mask: u32,
) {
    SCENES.with(|scenes| {
        let scenes = scenes.borrow();
        let bounds = render::Rect {
            left,
            top,
            right,
            bottom,
        };
        let visible = scenes
            .get(handle)
            .and_then(Option::as_ref)
            .map_or_else(Vec::new, |scene| scene.visible(bounds, mask));
        let bytes = visible.into_iter().flat_map(u32::to_le_bytes).collect();
        OUTPUT.with(|output| *output.borrow_mut() = bytes);
    });
}
