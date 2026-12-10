//! GPU timestamps around the glass passes (plan §8: every rendering package reports p50/p99 GPU
//! time from timestamp queries).

/// Records labelled timestamps into one query set per frame and reads them back.
pub struct GpuTimer {
    set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    read: wgpu::Buffer,
    labels: Vec<&'static str>,
    capacity: u32,
    period_ns: f32,
}

/// Timestamp features the device needs for [`GpuTimer`].
pub const TIMER_FEATURES: wgpu::Features =
    wgpu::Features::TIMESTAMP_QUERY.union(wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS);

impl GpuTimer {
    /// `None` when the device was created without [`TIMER_FEATURES`].
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, capacity: u32) -> Option<Self> {
        if !device.features().contains(TIMER_FEATURES) || capacity == 0 {
            return None;
        }
        let bytes = u64::from(capacity) * 8;
        let set = device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("glass timer"),
            ty: wgpu::QueryType::Timestamp,
            count: capacity,
        });
        let resolve = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("glass timer resolve"),
            size: bytes,
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let read = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("glass timer read"),
            size: bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Some(Self {
            set,
            resolve,
            read,
            labels: Vec::new(),
            capacity,
            period_ns: queue.get_timestamp_period(),
        })
    }

    /// Starts a new frame of stamps.
    pub fn reset(&mut self) {
        self.labels.clear();
    }

    /// Writes a timestamp labelled `label` (the time *up to* this point belongs to it).
    pub fn stamp(&mut self, encoder: &mut wgpu::CommandEncoder, label: &'static str) {
        let index = self.labels.len() as u32;
        if index >= self.capacity {
            return;
        }
        encoder.write_timestamp(&self.set, index);
        self.labels.push(label);
    }

    /// Resolves the frame's stamps; call once after the last stamp, before submitting.
    pub fn resolve(&self, encoder: &mut wgpu::CommandEncoder) {
        let n = self.labels.len() as u32;
        if n == 0 {
            return;
        }
        encoder.resolve_query_set(&self.set, 0..n, &self.resolve, 0);
        encoder.copy_buffer_to_buffer(&self.resolve, 0, &self.read, 0, u64::from(n) * 8);
    }

    /// Waits for the submitted frame and returns `(label, ms since the previous stamp)` for every
    /// stamp after the first. Blocking: for benches and the lab, not for the browser's frame loop.
    pub fn read(&self, device: &wgpu::Device) -> Vec<(&'static str, f64)> {
        let n = self.labels.len();
        if n < 2 {
            return Vec::new();
        }
        let bytes = n as u64 * 8;
        self.read.map_async(wgpu::MapMode::Read, 0..bytes, |_| {});
        if device.poll(wgpu::PollType::wait_indefinitely()).is_err() {
            return Vec::new();
        }
        let ticks: Vec<u64> = match self.read.get_mapped_range(0..bytes) {
            Ok(view) => bytemuck::pod_collect_to_vec::<u8, u64>(&view),
            Err(_) => Vec::new(),
        };
        self.read.unmap();
        let period = f64::from(self.period_ns);
        ticks
            .windows(2)
            .zip(&self.labels[1..])
            .map(|(w, label)| (*label, w[1].wrapping_sub(w[0]) as f64 * period / 1e6))
            .collect()
    }
}
