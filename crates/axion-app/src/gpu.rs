//! GPU setup for the window.

use std::sync::Arc;

use anyhow::{Context as _, Result};
use winit::event_loop::ActiveEventLoop;
use winit::window::Window;

use crate::hardware::{self, AdapterChoice};

/// The GPU objects the browser's windows share.
pub type Gpu = (wgpu::Instance, wgpu::Surface<'static>, wgpu::Adapter, wgpu::Device, wgpu::Queue);

/// Creates the surface and a device ([`backends`]: Vulkan on Linux, DX12 on Windows). Picks the card `hardware.gpu` (or `AXION_GPU`)
/// asks for, else the discrete GPU, and enables zero-copy frame import from Chromium when the
/// driver supports it.
pub fn init(event_loop: &ActiveEventLoop, window: &Arc<Window>, choice: &AdapterChoice) -> Result<Gpu> {
    crate::logging::stage("creating the wgpu instance");
    tracing::info!(backends = ?backends(), choice = ?choice, "GPU: creating the instance");
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: backends(),
        ..wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(
            event_loop.owned_display_handle(),
        ))
    });
    crate::nwtrace::mark("gpu.instance");
    crate::logging::stage("creating the window surface");
    let surface = instance
        .create_surface(window.clone())
        .with_context(|| format!("creating the GPU surface of the window (backends {:?})", backends()))?;
    crate::nwtrace::mark("gpu.surface");
    crate::logging::stage("listing the GPU adapters");
    let listed = pollster::block_on(instance.enumerate_adapters(backends()));
    if listed.is_empty() {
        tracing::error!(backends = ?backends(), "GPU: no adapter found at all (missing or broken graphics driver?)");
    }
    for (i, a) in listed.iter().enumerate() {
        log_adapter(&format!("GPU: adapter {}", i + 1), a, a.is_surface_supported(&surface));
    }
    let summaries: Vec<(String, wgpu::DeviceType)> = listed
        .iter()
        .map(|a| {
            let info = a.get_info();
            (info.name, info.device_type)
        })
        .collect();
    crate::nwtrace::mark("gpu.adapters_listed");
    let picked = hardware::pick_adapter(&summaries, choice)
        .and_then(|i| listed.get(i))
        .filter(|a| a.is_surface_supported(&surface))
        .cloned();
    if picked.is_none() && *choice != AdapterChoice::Auto {
        tracing::warn!(?choice, "no matching graphics card; letting wgpu choose");
    }
    let adapter = match picked {
        Some(adapter) => adapter,
        None => {
            crate::logging::stage("requesting a GPU adapter");
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: hardware::power_preference(choice),
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            }))
            .with_context(|| {
                format!(
                    "no GPU adapter can draw to the window (backends {:?}, {} adapter(s) listed; see the GPU lines above)",
                    backends(),
                    listed.len()
                )
            })?
        }
    };
    crate::nwtrace::mark("gpu.adapter_picked");
    let info = adapter.get_info();
    tracing::info!(adapter = %info.name, driver = %info.driver, "using GPU");
    log_adapter("GPU: chosen adapter", &adapter, true);
    let caps = surface.get_capabilities(&adapter);
    tracing::info!(
        formats = ?caps.formats,
        present_modes = ?caps.present_modes,
        alpha_modes = ?caps.alpha_modes,
        "GPU: surface capabilities"
    );
    crate::logging::stage("requesting the GPU device");
    let mut wanted = axion_engine::cef::required_features();
    // `AXION_PERF_LOG`: GPU time of the window's passes (see `perf_log`).
    if std::env::var_os("AXION_PERF_LOG").is_some() {
        wanted |= wgpu::Features::TIMESTAMP_QUERY;
    }
    let features = adapter.features() & wanted;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("axion"),
        required_features: features,
        ..Default::default()
    }))
    .with_context(|| {
        format!("creating the GPU device on {} ({}, driver {})", info.name, info.backend, info.driver_info)
    })?;
    tracing::info!(features = ?features, "GPU: device created");
    crate::logging::stage("GPU device created");
    // wgpu's default handler panics on the first GPU error (a validation error in one frame, an
    // out-of-memory); a panic in the render path kills the browser with every open tab. Log it
    // instead: the frame is wrong at worst, and the next one is drawn again.
    device.on_uncaptured_error(Arc::new(|error: wgpu::Error| {
        tracing::error!(%error, "GPU error (frame skipped or wrong; not fatal)");
    }));
    device.set_device_lost_callback(|reason, message| {
        tracing::error!(?reason, %message, "GPU device lost: the window can no longer draw");
    });
    Ok((instance, surface, adapter, device, queue))
}

/// The wgpu backends the window uses. Linux: Vulkan only (CEF's frame sharing needs Vulkan
/// external memory). Windows: DirectX 12 (WARP in VMs without a GPU driver); `WGPU_BACKEND`
/// (e.g. `vulkan`) overrides it there.
pub fn backends() -> wgpu::Backends {
    #[cfg(windows)]
    {
        wgpu::Backends::from_env().unwrap_or(wgpu::Backends::DX12)
    }
    #[cfg(not(windows))]
    {
        wgpu::Backends::VULKAN
    }
}

/// Every adapter of [`backends`] on this machine.
pub fn adapters(instance: &wgpu::Instance) -> Vec<hardware::AdapterLine> {
    pollster::block_on(instance.enumerate_adapters(backends()))
        .iter()
        .map(|a| hardware::AdapterLine::of(&a.get_info()))
        .collect()
}

/// One adapter in the log: everything a graphics problem report needs.
fn log_adapter(prefix: &str, adapter: &wgpu::Adapter, surface_ok: bool) {
    let info = adapter.get_info();
    tracing::info!(
        "{prefix}: {} | backend {:?} | type {:?} | vendor 0x{:04X} device 0x{:04X} | driver {:?} {:?} | can draw to the window: {surface_ok}",
        info.name,
        info.backend,
        info.device_type,
        info.vendor,
        info.device,
        info.driver,
        info.driver_info,
    );
}
