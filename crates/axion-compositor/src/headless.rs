//! A GPU without a window, for captures, benches and tests. `AXION_GPU=high|low|<part of the
//! adapter name>` picks the adapter (`low` = the integrated GPU budget case), else wgpu's
//! default. Timestamp features are enabled when the adapter has them.

/// Adapter, device and queue.
pub struct HeadlessGpu {
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl HeadlessGpu {
    /// `None` without a usable adapter.
    pub fn new() -> Option<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let choice = std::env::var("AXION_GPU").unwrap_or_default().to_lowercase();
        let chosen = if choice.is_empty() {
            None
        } else {
            let listed = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()));
            listed.into_iter().find(|a| {
                let info = a.get_info();
                match choice.as_str() {
                    "high" => info.device_type == wgpu::DeviceType::DiscreteGpu,
                    "low" => info.device_type == wgpu::DeviceType::IntegratedGpu,
                    name => info.name.to_lowercase().contains(name),
                }
            })
        };
        let adapter = match chosen {
            Some(a) => a,
            None => {
                pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?
            }
        };
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("axion headless"),
            required_features: adapter.features() & axion_glass::TIMER_FEATURES,
            ..Default::default()
        }))
        .ok()?;
        Some(Self { adapter, device, queue })
    }

    /// The adapter's name and backend, for logs.
    pub fn name(&self) -> String {
        let info = self.adapter.get_info();
        format!("{} ({:?})", info.name, info.backend)
    }
}
