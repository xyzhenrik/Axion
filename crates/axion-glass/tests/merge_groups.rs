//! Merge v2: glass shapes only connect when they were declared one group.
//!
//! * two glass buttons 2 px apart, no group: the pixels between them are the bare backdrop
//!   (nothing flows across the gap, not even a hint of a neck);
//! * the same buttons in one group: the gap is glass;
//! * buttons in different groups never connect, and a bridge joins only its own group.
//!
//! `cargo test -p axion-glass --release --test merge_groups -- --nocapture`
//! (`AXION_GPU=low` picks the integrated GPU; the test passes silently without any GPU).

use axion_glass::{GlassFrame, GlassParams, GlassRenderer, GlassRole, GlassShape, MergeGroup};
use glam::Vec2;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const SIZE: (u32, u32) = (400, 200);

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
}

fn gpu() -> Option<Gpu> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let power_preference = match std::env::var("AXION_GPU").as_deref() {
        Ok("low") => wgpu::PowerPreference::LowPower,
        _ => wgpu::PowerPreference::HighPerformance,
    };
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference,
        compatible_surface: None,
        force_fallback_adapter: false,
        apply_limit_buckets: false,
    }))
    .ok()?;
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()?;
    Some(Gpu { device, queue })
}

/// Diagonal stripes in two colours: any glass over it is obviously different from the bare
/// backdrop (tint, refraction and blur all change it).
fn backdrop_pixels() -> Vec<u8> {
    let mut out = Vec::new();
    for y in 0..SIZE.1 {
        for x in 0..SIZE.0 {
            let on = ((x + y) / 7) % 2 == 0;
            out.extend_from_slice(if on { &[230, 60, 40, 255] } else { &[30, 90, 220, 255] });
        }
    }
    out
}

fn texture(gpu: &Gpu, pixels: Option<&[u8]>) -> wgpu::Texture {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("t"),
        size: wgpu::Extent3d { width: SIZE.0, height: SIZE.1, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    if let Some(pixels) = pixels {
        gpu.queue.write_texture(
            texture.as_image_copy(),
            pixels,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(SIZE.0 * 4), rows_per_image: None },
            wgpu::Extent3d { width: SIZE.0, height: SIZE.1, depth_or_array_layers: 1 },
        );
    }
    texture
}

fn render(gpu: &Gpu, shapes: &[GlassShape], params: &GlassParams) -> Vec<u8> {
    let source = texture(gpu, Some(&backdrop_pixels()));
    let target = texture(gpu, None);
    let mut renderer = GlassRenderer::new(&gpu.device, FORMAT);
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    renderer.render(
        &gpu.device,
        &mut encoder,
        GlassFrame {
            backdrop: &source.create_view(&Default::default()),
            backdrop_size: SIZE,
            target: &target.create_view(&Default::default()),
            shapes,
            params,
        },
    );
    gpu.queue.submit([encoder.finish()]);

    let row = (4 * SIZE.0).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("read"),
        size: (row * SIZE.1) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None },
        },
        wgpu::Extent3d { width: SIZE.0, height: SIZE.1, depth_or_array_layers: 1 },
    );
    gpu.queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |r| assert!(r.is_ok()));
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    let data = slice.get_mapped_range().expect("mapped");
    let mut out = Vec::new();
    for y in 0..SIZE.1 as usize {
        out.extend_from_slice(&data[y * row as usize..y * row as usize + (4 * SIZE.0) as usize]);
    }
    out
}

fn px(img: &[u8], x: u32, y: u32) -> [u8; 4] {
    let i = ((y * SIZE.0 + x) * 4) as usize;
    [img[i], img[i + 1], img[i + 2], img[i + 3]]
}

/// No shadow (it would darken the gap on its own) and no refraction beyond the edges.
fn params() -> GlassParams {
    GlassParams { shadow: 0.0, ..GlassParams::default() }
}

const GAP: f32 = 2.0;
const R: f32 = 20.0;
const CY: f32 = 100.0;

/// Two circles `GAP` px apart, centred on x = 200 (so the gap's middle is pixel column 200).
fn pair() -> [GlassShape; 2] {
    let half = GAP / 2.0 + R;
    [GlassShape::circle(Vec2::new(200.0 - half, CY), R), GlassShape::circle(Vec2::new(200.0 + half, CY), R)]
}

/// The bare-backdrop pixels in the gap (a 1 px column wide band, the rows around the axis).
fn gap_pixels(img: &[u8]) -> Vec<[u8; 4]> {
    (CY as u32 - 6..CY as u32 + 6)
        .flat_map(|y| (199..201).map(move |x| (x, y)))
        .map(|(x, y)| px(img, x, y))
        .collect()
}

#[test]
fn buttons_two_pixels_apart_never_merge() {
    let Some(gpu) = gpu() else {
        eprintln!("no GPU adapter: skipped");
        return;
    };
    let backdrop = backdrop_pixels();
    let img = render(&gpu, &pair(), &params());
    let bare: Vec<_> = (CY as u32 - 6..CY as u32 + 6)
        .flat_map(|y| (199..201).map(move |x| (x, y)))
        .map(|(x, y)| px(&backdrop, x, y))
        .collect();
    assert_eq!(gap_pixels(&img), bare, "an ungrouped pair must leave the gap untouched");
    // Sanity: the buttons themselves are glass (differ from the backdrop).
    assert_ne!(px(&img, 180, CY as u32), px(&backdrop, 180, CY as u32));
}

#[test]
fn a_declared_group_merges() {
    let Some(gpu) = gpu() else {
        eprintln!("no GPU adapter: skipped");
        return;
    };
    let backdrop = backdrop_pixels();
    let group = Some(MergeGroup { id: 7, fillet: 14.0 });
    let mut shapes = pair();
    for s in &mut shapes {
        s.group = group;
    }
    let img = render(&gpu, &shapes, &params());
    let bare: Vec<_> = (CY as u32 - 6..CY as u32 + 6)
        .flat_map(|y| (199..201).map(move |x| (x, y)))
        .map(|(x, y)| px(&backdrop, x, y))
        .collect();
    assert_ne!(gap_pixels(&img), bare, "a declared group must connect across the gap");
}

#[test]
fn different_groups_and_lone_members_never_merge() {
    let Some(gpu) = gpu() else {
        eprintln!("no GPU adapter: skipped");
        return;
    };
    let backdrop = backdrop_pixels();
    let bare: Vec<_> = (CY as u32 - 6..CY as u32 + 6)
        .flat_map(|y| (199..201).map(move |x| (x, y)))
        .map(|(x, y)| px(&backdrop, x, y))
        .collect();
    // Each in a group of its own (groups of one member are plain drops) …
    let mut shapes = pair();
    shapes[0].group = Some(MergeGroup { id: 1, fillet: 30.0 });
    shapes[1].group = Some(MergeGroup { id: 2, fillet: 30.0 });
    assert_eq!(gap_pixels(&render(&gpu, &shapes, &params())), bare, "different groups connected");
    // … one grouped, the other not …
    let mut shapes = pair();
    shapes[0].group = Some(MergeGroup { id: 1, fillet: 30.0 });
    assert_eq!(gap_pixels(&render(&gpu, &shapes, &params())), bare, "group and solo connected");
    // … two groups of two: the pairs connect inside, the groups do not connect each other.
    let mut four = vec![
        GlassShape::circle(Vec2::new(60.0, CY), R),
        GlassShape::circle(Vec2::new(90.0, CY), R),
        GlassShape::circle(Vec2::new(111.0, CY), R),
        GlassShape::circle(Vec2::new(141.0, CY), R),
    ];
    four[0].group = Some(MergeGroup { id: 1, fillet: 14.0 });
    four[1].group = Some(MergeGroup { id: 1, fillet: 14.0 });
    four[2].group = Some(MergeGroup { id: 2, fillet: 14.0 });
    four[3].group = Some(MergeGroup { id: 2, fillet: 14.0 });
    let img = render(&gpu, &four, &params());
    // Group 1 ends at x = 110, group 2 starts at x = 91 + ... overlapping boxes stay separate
    // fields: the pixel above the seam where they would blob (y = CY - R - 1) is backdrop.
    let above = px(&img, 100, CY as u32 - R as u32 - 1);
    assert_eq!(above, px(&backdrop_pixels(), 100, CY as u32 - R as u32 - 1));
}

#[test]
fn a_bridge_joins_its_group_only() {
    let Some(gpu) = gpu() else {
        eprintln!("no GPU adapter: skipped");
        return;
    };
    let group = Some(MergeGroup { id: 3, fillet: 30.0 });
    let mut shapes = pair().to_vec();
    // The bridge spans the gap; in the group it fills the gap, outside it does not exist for
    // the pair (it is a bridge of another group nobody else is in).
    let mut bridge = GlassShape::rounded_rect(Vec2::new(200.0, CY), Vec2::new(10.0, 6.0), 3.0);
    bridge.role = GlassRole::Bridge;
    bridge.group = group;
    shapes.push(bridge);
    let backdrop = backdrop_pixels();
    let img = render(&gpu, &shapes, &params());
    // Pair ungrouped, bridge alone in its group (a lone member is a plain drop): it still
    // draws its own shape, so the gap is covered by the bridge itself …
    assert_ne!(px(&img, 200, CY as u32), px(&backdrop, 200, CY as u32));
    // … but the pair's outer edges are untouched.
    assert_eq!(px(&img, 200, CY as u32 - 12), px(&backdrop, 200, CY as u32 - 12));
}
