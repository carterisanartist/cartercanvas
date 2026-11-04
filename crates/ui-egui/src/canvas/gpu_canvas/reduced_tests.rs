//! Reduced composites (Move drag frames zoomed out, [`GpuCanvas::composite_level`]): the level
//! they draw holds the full composite sampled at each block's middle, the coarser levels follow
//! it, the canvas samples no finer level meanwhile, and the next full-resolution refresh redraws
//! what they left stale, whatever its own damage. Synthetic pixels, several tiles, edge tiles
//! whose size isn't a multiple of the block.

use super::*;
use photocraft_color::{Color, ColorMode, PixelFormat, SampleType};
use photocraft_doc::{Document, Layer, LayerContent, Size};
use photocraft_geom::Rect;

const TILE: u32 = 256;
const TOL: f32 = 2.5 / 255.0;

/// Mip `level` of document `key`'s texture, assembled from its tiles: width, height, texels.
fn read_level(gpu: &GpuCanvas, key: u64, level: u32) -> (usize, usize, Vec<[f32; 4]>) {
    let renderer = gpu.rs.renderer.read();
    let doc = &renderer.callback_resources.get::<Resources>().unwrap().docs[&key];
    let (device, queue) = (&gpu.rs.device, &gpu.rs.queue);
    let bpp = texel_bytes(doc.format) as usize;
    let lsize = |t: u32| (t >> level).max(1) as usize;
    let s = 1usize << level;
    let full = |n: u32| (n as usize - (n as usize - 1) / TILE as usize * TILE as usize).max(1);
    let w = (doc.size[0] as usize - full(doc.size[0])) / s + lsize(full(doc.size[0]) as u32);
    let h = (doc.size[1] as usize - full(doc.size[1])) / s + lsize(full(doc.size[1]) as u32);
    let mut out = vec![[f32::NAN; 4]; w * h];
    for t in &doc.tiles {
        let [tx, ty, tw, th] = t.rect;
        let (lw, lh) = (lsize(tw), lsize(th));
        let row = (lw * bpp).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("reduced_test_readback"),
            size: (row * lh) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: &t.texture, mip_level: level, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row as u32), rows_per_image: Some(lh as u32) },
            },
            wgpu::Extent3d { width: lw as u32, height: lh as u32, depth_or_array_layers: 1 },
        );
        queue.submit([encoder.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |result| result.unwrap());
        assert!(gpu.health.wait(device, None));
        let data = buffer.slice(..).get_mapped_range().unwrap();
        let (ox, oy) = (tx as usize / s, ty as usize / s);
        for y in 0..lh {
            for x in 0..lw {
                let o = y * row + x * bpp;
                out[(oy + y) * w + ox + x] = texel_to_f32(doc.format, &data[o..o + bpp]);
            }
        }
    }
    (w, h, out)
}

/// An opaque-in-places raster layer over `r` with a pattern that changes every pixel.
fn pattern_layer(r: Rect) -> Layer {
    let mut s = photocraft_raster::Surface::new(PixelFormat::RGBA8);
    let mut px = Vec::with_capacity(r.width() as usize * r.height() as usize * 4);
    for y in 0..r.height() {
        for x in 0..r.width() {
            let a = if (x / 13 + y / 7) % 3 == 0 { 0.4 } else { 1.0 };
            px.extend([((x * 7 + y * 3) % 256) as f32 / 255.0, ((x ^ y) % 256) as f32 / 255.0, ((x * y) % 251) as f32 / 251.0, a]);
        }
    }
    s.write_region(r, &px);
    Layer::new("pattern", LayerContent::Raster(s))
}

fn close(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= TOL)
}

/// Level 2 after a drag frame drew it inside `stale`: the full composite `cpu` sampled at each
/// block's middle there, what it was (`before`) elsewhere.
fn assert_level2(gpu: &GpuCanvas, key: u64, before: &[[f32; 4]], cpu: &photocraft_compose::Buffer, stale: Rect, [w, h]: [usize; 2]) {
    let s = 4usize;
    let at = |x: usize, y: usize| cpu.px[y.min(h - 1) * w + x.min(w - 1)];
    let (lw, lh, level2) = read_level(gpu, key, 2);
    for y in 0..lh {
        for x in 0..lw {
            let inside = (x * s) as i32 >= stale.x0 && ((x + 1) * s) as i32 <= stale.x1 && (y * s) as i32 >= stale.y0 && ((y + 1) * s) as i32 <= stale.y1;
            let got = level2[y * lw + x];
            let want = if inside { at(x * s + s / 2, y * s + s / 2) } else { before[y * lw + x] };
            assert!(close(got, want), "level 2 texel ({x}, {y}) inside {inside}: {got:?} != {want:?}");
        }
    }
}

/// Level 3 follows level 2 (a 2×2 box) inside `stale`, in whole tiles (an edge tile's odd-size
/// levels don't halve exactly).
fn assert_level3_follows(gpu: &GpuCanvas, key: u64, stale: Rect, [w, h]: [u32; 2]) {
    let (lw, lh, level2) = read_level(gpu, key, 2);
    let (l3w, l3h, level3) = read_level(gpu, key, 3);
    let whole = |n: u32| (n / TILE * TILE) as usize;
    let block = |x: usize, y: usize| Rect::new((x * 8) as i32, (y * 8) as i32, ((x + 1) * 8) as i32, ((y + 1) * 8) as i32);
    for y in 0..l3h {
        for x in 0..l3w {
            if (x + 1) * 8 > whole(w) || (y + 1) * 8 > whole(h) || !stale.contains_rect(&block(x, y)) {
                continue;
            }
            let mut want = [0.0f32; 4];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let p = level2[(2 * y + dy).min(lh - 1) * lw + (2 * x + dx).min(lw - 1)];
                for (w, p) in want.iter_mut().zip(p) {
                    *w += p / 4.0;
                }
            }
            assert!(close(level3[y * l3w + x], want), "level 3 texel ({x}, {y}): {:?} != {want:?}", level3[y * l3w + x]);
        }
    }
}

/// Every level of `key` matches a full refresh of the same document under a fresh key, and
/// level 0 matches the CPU composite.
fn assert_full_resolution(gpu: &GpuCanvas, key: u64, doc: &Document, cpu: &photocraft_compose::Buffer) {
    let mut fresh = doc.clone();
    fresh.id = photocraft_doc::DocId::fresh();
    assert_eq!(gpu.refresh(fresh.id.0, &fresh, None, None).kind, "gpu-full");
    for l in 0..=3 {
        let (a, b) = (read_level(gpu, key, l), read_level(gpu, fresh.id.0, l));
        let bad = a.2.iter().zip(&b.2).position(|(a, b)| !close(*a, *b));
        assert_eq!(bad, None, "level {l} matches a full refresh");
    }
    let (_, _, level0) = read_level(gpu, key, 0);
    let bad = level0.iter().zip(&cpu.px).position(|(got, want)| !close(*got, *want));
    assert_eq!(bad, None, "level 0 matches the CPU composite");
}

#[test]
fn reduced_drag_frames_draw_one_level_and_the_next_full_refresh_restores_every_level() {
    let _gpu = photocraft_testkit::gpu_lock();
    let rs = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| egui_kittest::wgpu::create_render_state(wgpu_setup(), Default::default())));
    let Ok(rs) = rs else {
        eprintln!("skipping reduced composites: no GPU adapter");
        return;
    };
    let gpu = GpuCanvas::with_tile(&rs, Some(TILE));
    let (w, h) = (701u32, 531u32);
    let mut doc = Document::with_background("t", Size::new(w, h), ColorMode::Rgb, SampleType::U8, Color::rgba(0.3, 0.6, 0.2, 1.0));
    doc.layers.push(pattern_layer(Rect::new(40, 30, 600, 470)));
    let key = doc.id.0;
    let r = gpu.refresh(key, &doc, None, None);
    assert_eq!(r.kind, "gpu-full", "{:?}", r.fallback);
    assert_eq!((gpu.reduced_level(key), gpu.reduced_stale(key)), (0, None));

    // A drag frame at level 2: the layer moved 37 px right and 11 up.
    let mut moved = doc.clone();
    moved.layers[1] = pattern_layer(Rect::new(77, 19, 637, 459));
    let before: Vec<_> = (0..=3).map(|l| read_level(&gpu, key, l).2).collect();
    let r = gpu.refresh_at(key, &moved, Some(Rect::new(40, 19, 637, 470)), None, false, 2);
    assert_eq!(r.kind, "gpu-rect", "{:?}", r.fallback);
    assert_eq!(gpu.reduced_level(key), 2);
    let stale = Rect::new(40, 16, 640, 472);
    assert_eq!(gpu.reduced_stale(key), Some(stale), "the damage widened to whole 4×4 blocks");
    let cpu = photocraft_compose::render(&moved, moved.bounds());
    assert_level2(&gpu, key, &before[2], &cpu, stale, [w as usize, h as usize]);
    assert_level3_follows(&gpu, key, stale, [w, h]);
    // Levels 0 and 1 weren't touched: the display samples none of them meanwhile.
    for l in [0, 1] {
        assert_eq!(read_level(&gpu, key, l).2.iter().zip(&before[l as usize]).filter(|(a, b)| !close(**a, **b)).count(), 0, "level {l} untouched");
    }
    assert_eq!(filter_mode_from(1.0, 2), (0.0, 2.0), "100% samples level 2 until the release");
    assert_eq!(filter_mode_from(0.125, 2), (0.0, 3.0), "coarser levels as usual");
    assert_eq!(filter_mode_from(1.5, 0), filter_mode(1.5));

    // A second frame asked for at level 1 (zoomed in mid-drag) stays at level 2.
    let damage2 = Rect::new(300, 200, 333, 251);
    assert_eq!(gpu.refresh_at(key, &moved, Some(damage2), None, false, 1).kind, "gpu-rect");
    assert_eq!(gpu.reduced_level(key), 2);
    assert_eq!(gpu.reduced_stale(key), Some(stale));

    // The release's refresh, damage elsewhere: it redraws the stale rect at full resolution.
    let r = gpu.refresh(key, &moved, Some(Rect::new(690, 520, 701, 531)), None);
    assert_eq!(r.kind, "gpu-rect");
    assert!(r.px >= stale.width() as u64 * stale.height() as u64, "{} px", r.px);
    assert_eq!((gpu.reduced_level(key), gpu.reduced_stale(key)), (0, None));
    assert_full_resolution(&gpu, key, &moved, &cpu);
    assert!(gpu.health.is_ok(), "{:?}", gpu.fault());
}

#[test]
fn cpu_uploads_that_cover_a_reduced_frame_end_it() {
    let _gpu = photocraft_testkit::gpu_lock();
    let rs = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| egui_kittest::wgpu::create_render_state(wgpu_setup(), Default::default())));
    let Ok(rs) = rs else {
        eprintln!("skipping reduced composites: no GPU adapter");
        return;
    };
    let gpu = GpuCanvas::with_tile(&rs, Some(TILE));
    let mut doc = Document::with_background("t", Size::new(600, 400), ColorMode::Rgb, SampleType::U8, Color::rgba(0.3, 0.6, 0.2, 1.0));
    doc.layers.push(pattern_layer(Rect::new(40, 30, 500, 370)));
    let key = doc.id.0;
    assert_eq!(gpu.refresh(key, &doc, None, None).kind, "gpu-full");
    let cpu = photocraft_compose::render(&doc, doc.bounds());
    let damage = Rect::new(300, 200, 333, 251);
    // A whole-canvas upload.
    assert_eq!(gpu.refresh_at(key, &doc, Some(damage), None, false, 3).kind, "gpu-rect");
    assert_eq!(gpu.reduced_level(key), 3);
    gpu.upload_buffer_full(key, &cpu, SampleType::U8);
    assert_eq!((gpu.reduced_level(key), gpu.reduced_stale(key)), (0, None));
    // A rect upload that covers the stale blocks, and not one that doesn't.
    assert_eq!(gpu.refresh_at(key, &doc, Some(damage), None, false, 2).kind, "gpu-rect");
    let block = Rect::new(300, 200, 336, 252);
    assert_eq!(gpu.reduced_stale(key), Some(block));
    assert!(gpu.upload_buffer_rect(key, &photocraft_compose::render(&doc, Rect::new(300, 200, 310, 210))));
    assert_eq!(gpu.reduced_level(key), 2);
    assert!(gpu.upload_buffer_rect(key, &photocraft_compose::render(&doc, block)));
    assert_eq!(gpu.reduced_level(key), 0);
    assert!(gpu.health.is_ok(), "{:?}", gpu.fault());
}
