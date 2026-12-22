use pelite::{PeFile, resources::Name};
use serde::Serialize;
use std::{collections::BTreeMap, ops::Range};

type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize)]
pub struct BitmapInfo {
    pub start: usize,
    pub size: usize,
    pub width: u32,
    pub height: u32,
}

impl BitmapInfo {
    pub fn bytes(self, egf: &[u8]) -> Result<&[u8]> {
        egf.get(range(self.start, self.size)?)
            .ok_or_else(|| "bitmap outside archive".into())
    }
}

pub fn index(bytes: &[u8]) -> Result<BTreeMap<u32, BitmapInfo>> {
    let pe = PeFile::from_bytes(bytes).map_err(|error| error.to_string())?;
    let resources = pe.resources().map_err(|error| error.to_string())?;
    let root = resources.root().map_err(|error| error.to_string())?;
    let bitmaps = root
        .get_dir(Name::Id(2))
        .map_err(|error| error.to_string())?;
    let mut result = BTreeMap::new();
    for entry in bitmaps.id_entries() {
        let Name::Id(id) = entry.name().map_err(|error| error.to_string())? else {
            continue;
        };
        let dib = resources
            .find_resource(&[Name::Id(2), Name::Id(id)])
            .map_err(|error| error.to_string())?;
        let start = dib.as_ptr() as usize - bytes.as_ptr() as usize;
        let (width, height, _) = dimensions(dib)?;
        result.insert(
            id,
            BitmapInfo {
                start,
                size: dib.len(),
                width,
                height,
            },
        );
    }
    Ok(result)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

fn range(start: usize, len: usize) -> Result<Range<usize>> {
    let end = start.checked_add(len).ok_or("bitmap offset overflow")?;
    Ok(start..end)
}

fn read<const N: usize>(bytes: &[u8], start: usize) -> Result<[u8; N]> {
    bytes
        .get(range(start, N)?)
        .and_then(|slice| slice.try_into().ok())
        .ok_or_else(|| "truncated bitmap".into())
}

fn dimensions(dib: &[u8]) -> Result<(u32, u32, bool)> {
    if u32::from_le_bytes(read(dib, 0)?) == 12 {
        let width = u16::from_le_bytes(read(dib, 4)?);
        let height = u16::from_le_bytes(read(dib, 6)?);
        return Ok((width.into(), height.into(), false));
    }
    let width = i32::from_le_bytes(read(dib, 4)?);
    let height = i32::from_le_bytes(read(dib, 8)?);
    if width <= 0 || height == 0 {
        return Err("invalid bitmap dimensions".into());
    }
    Ok((width as u32, height.unsigned_abs(), height < 0))
}

#[derive(Clone, Copy)]
struct Mask {
    bits: u32,
    shift: u32,
}

impl Mask {
    fn new(mask: u32, depth: u16) -> Result<Self> {
        if mask == 0 {
            return Ok(Self { bits: 0, shift: 0 });
        }
        let shift = mask.trailing_zeros();
        let bits = (mask >> shift).trailing_ones();
        if bits != mask.count_ones() || bits + shift > u32::from(depth) {
            return Err("invalid bitmap color mask".into());
        }
        Ok(Self {
            bits: bits.min(8),
            shift: shift + bits.saturating_sub(8),
        })
    }

    fn color(self, pixel: u32) -> u8 {
        let max = (1 << self.bits) - 1;
        if max == 0 {
            return 0;
        }
        let n = (pixel >> self.shift) & max;
        if self.bits == 7 {
            return ((n << 1) | (n >> 6)) as u8;
        }
        ((n * 255 + max / 2) / max) as u8
    }
}

fn rgba(rgb: [u8; 3]) -> [u8; 4] {
    let [r, g, b] = rgb;
    [r, g, b, if rgb == [0; 3] { 0 } else { 255 }]
}

pub fn decode(dib: &[u8]) -> Result<Bitmap> {
    let header = u32::from_le_bytes(read(dib, 0)?) as usize;
    if ![12, 16, 40, 52, 56, 64, 108, 124].contains(&header) || dib.len() < header {
        return Err("unsupported or truncated DIB header".into());
    }
    let (width, height, top_down) = dimensions(dib)?;
    let pixels = (width as usize)
        .checked_mul(height as usize)
        .ok_or("bitmap dimensions overflow")?;
    if pixels == 0 || pixels > 16 * 1024 * 1024 {
        return Err("bitmap dimensions exceed editor limits".into());
    }
    let depth = u16::from_le_bytes(read(dib, if header == 12 { 10 } else { 14 })?);
    let compression = if header >= 20 {
        u32::from_le_bytes(read(dib, 16)?)
    } else {
        0
    };
    let masks = match (header, compression) {
        (40, 3) => 12,
        (40, 6) => 16,
        _ => 0,
    };
    let palette_count = match depth {
        1 | 2 | 4 | 8 => {
            let stored = if header >= 36 {
                u32::from_le_bytes(read(dib, 32)?) as usize
            } else {
                0
            };
            if stored > (1 << depth) {
                return Err("invalid bitmap palette size".into());
            }
            if stored == 0 { 1 << depth } else { stored }
        }
        16 | 24 | 32 => {
            if header >= 36 {
                u32::from_le_bytes(read(dib, 32)?) as usize
            } else {
                0
            }
        }
        _ => return Err("unsupported bitmap depth".into()),
    };
    let palette_stride = if header == 12 { 3 } else { 4 };
    let palette_bytes = palette_count
        .checked_mul(palette_stride)
        .ok_or("palette size overflow")?;
    let palette_offset = header + masks;
    let pixel_offset = palette_offset
        .checked_add(palette_bytes)
        .ok_or("pixel offset overflow")?;
    let palette_bytes = dib
        .get(palette_offset..pixel_offset)
        .ok_or("truncated bitmap palette")?;
    let palette: Vec<_> = palette_bytes
        .chunks_exact(palette_stride)
        .map(|rgb| rgba([rgb[2], rgb[1], rgb[0]]))
        .collect();
    let data = dib.get(pixel_offset..).ok_or("missing pixel data")?;
    let mut bitmap = Bitmap {
        width,
        height,
        pixels: vec![0; pixels * 4],
    };
    match compression {
        1 if depth == 8 => rle(&mut bitmap, data, &palette, 8, top_down)?,
        2 if depth == 4 => rle(&mut bitmap, data, &palette, 4, top_down)?,
        4 if header == 64 && depth == 24 => rle(&mut bitmap, data, &palette, 24, top_down)?,
        3 if header == 64 && depth == 1 => huffman(&mut bitmap, data)?,
        0 | 3 | 6 if !(header == 64 && compression == 3) => {
            let masks = if compression == 0 {
                if depth == 16 {
                    [0x7c00, 0x03e0, 0x001f]
                } else {
                    [0xff0000, 0x00ff00, 0x0000ff]
                }
            } else {
                [40, 44, 48]
                    .map(|offset| read(dib, offset).map(u32::from_le_bytes))
                    .into_iter()
                    .collect::<Result<Vec<_>>>()?
                    .try_into()
                    .expect("three masks")
            };
            let masks = if depth > 8 {
                Some([
                    Mask::new(masks[0], depth)?,
                    Mask::new(masks[1], depth)?,
                    Mask::new(masks[2], depth)?,
                ])
            } else {
                None
            };
            let stride = (width as usize * usize::from(depth)).div_ceil(32) * 4;
            for (y, row) in bitmap
                .pixels
                .chunks_exact_mut(width as usize * 4)
                .enumerate()
            {
                let source_y = if top_down { y } else { height as usize - y - 1 };
                let start = source_y * stride;
                let pixel_bytes = (width as usize * usize::from(depth)).div_ceil(8);
                let line = data
                    .get(range(start, pixel_bytes)?)
                    .ok_or("truncated bitmap line")?;
                for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let color = if let Some(masks) = masks {
                        let step = usize::from(depth / 8);
                        let mut value = [0; 4];
                        value[..step].copy_from_slice(&line[x * step..(x + 1) * step]);
                        rgba(masks.map(|mask| mask.color(u32::from_le_bytes(value))))
                    } else {
                        let bit = x * usize::from(depth);
                        let index = usize::from(
                            (line[bit / 8] >> (8 - usize::from(depth) - bit % 8))
                                & ((1u16 << depth) - 1) as u8,
                        );
                        palette.get(index).copied().unwrap_or([0; 4])
                    };
                    pixel.copy_from_slice(&color);
                }
            }
        }
        _ => return Err("unsupported DIB compression".into()),
    }
    Ok(bitmap)
}

fn rle(
    bitmap: &mut Bitmap,
    data: &[u8],
    palette: &[[u8; 4]],
    depth: u16,
    top_down: bool,
) -> Result<()> {
    let mut cursor = 0;
    let (mut x, mut y) = (0usize, 0usize);
    let (width, height) = (bitmap.width as usize, bitmap.height as usize);
    let bytes_per = if depth == 24 { 3 } else { 1 };
    while cursor < data.len() && y < height {
        let count = usize::from(read::<1>(data, cursor)?[0]);
        let value = read::<1>(data, cursor + 1)?[0];
        cursor += 2;
        if count == 0 {
            match value {
                0 => {
                    x = 0;
                    y += 1;
                    continue;
                }
                1 => return Ok(()),
                2 => {
                    let [dx, dy] = read(data, cursor)?;
                    cursor += 2;
                    x += usize::from(dx);
                    y += usize::from(dy);
                    if x > width || y > height {
                        return Err("RLE delta outside bitmap".into());
                    }
                    continue;
                }
                _ => {}
            }
        }
        let run = if count == 0 {
            usize::from(value)
        } else {
            count
        };
        if x + run > width || y >= height {
            return Err("RLE run outside bitmap".into());
        }
        let raw_count = if count != 0 {
            bytes_per
        } else if depth == 4 {
            run.div_ceil(2)
        } else {
            run * bytes_per
        };
        let start = if count == 0 { cursor } else { cursor - 1 };
        let source = data
            .get(range(start, raw_count)?)
            .ok_or("truncated RLE run")?;
        cursor = if count == 0 {
            cursor + raw_count.next_multiple_of(2)
        } else {
            cursor + bytes_per - 1
        };
        for index in 0..run {
            let position = if count == 0 { index } else { 0 };
            let color = if depth == 24 {
                let bgr = &source[position * 3..][..3];
                rgba([bgr[2], bgr[1], bgr[0]])
            } else {
                let id = if depth == 4 {
                    let value = source[position / 2];
                    if index % 2 == 0 {
                        value >> 4
                    } else {
                        value & 15
                    }
                } else {
                    source[position]
                };
                palette.get(usize::from(id)).copied().unwrap_or([0; 4])
            };
            let dest_y = if top_down { y } else { height - y - 1 };
            let dest = (dest_y * width + x + index) * 4;
            bitmap.pixels[dest..dest + 4].copy_from_slice(&color);
        }
        x += run;
    }
    Ok(())
}

fn huffman(bitmap: &mut Bitmap, data: &[u8]) -> Result<()> {
    let mut bit = 0;
    let width = bitmap.width as usize;
    let mut first = true;
    for row in bitmap.pixels.chunks_exact_mut(width * 4).rev() {
        let mut x = 0;
        let mut white = true;
        loop {
            let table = if white {
                crate::fax_codes::WHITE
            } else {
                crate::fax_codes::BLACK
            };
            let mut prefix = 0;
            let mut run = None;
            for bits in 1..=13 {
                let Some(&byte) = data.get(bit / 8) else {
                    return Ok(());
                };
                prefix = (prefix << 1) | u16::from((byte >> (7 - bit % 8)) & 1);
                bit += 1;
                if let Some(&(_, _, count)) = table
                    .iter()
                    .find(|&&(len, value, _)| len == bits && value == prefix)
                {
                    run = Some(count);
                    break;
                }
            }
            let Some(run) = run else {
                return Err("invalid Huffman bitmap code".into());
            };
            if run < 0 {
                if first {
                    first = false;
                    continue;
                }
                break;
            }
            first = false;
            let end = x + run as usize;
            if end > width {
                return Err("Huffman bitmap run outside scanline".into());
            }
            if white {
                row[x * 4..end * 4].fill(255);
            }
            x = end;
            if run < 64 {
                white = !white;
            }
        }
    }
    Ok(())
}
