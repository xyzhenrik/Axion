//! Shared page frames on systems without dma-buf: the GPU frame path is Linux only for now
//! (Windows needs DXGI shared textures, see the status log in docs/roadmap.md). Every import
//! reports "unsupported", so the engine falls back to CPU paint (`on_paint`).

use cef::AcceleratedPaintInfo;

#[derive(Debug, thiserror::Error)]
pub(super) enum ImportError {
    #[error("shared GPU frames are not implemented on this system")]
    Unsupported,
}

#[derive(Default)]
pub(super) struct ImportCache;

impl ImportCache {
    /// # Safety
    /// Mirrors the Linux signature; this version never touches `info`.
    pub unsafe fn texture(
        &mut self,
        _device: &wgpu::Device,
        _info: &AcceleratedPaintInfo,
    ) -> Result<wgpu::Texture, ImportError> {
        Err(ImportError::Unsupported)
    }

    pub fn clear(&mut self) {}

    pub fn len(&self) -> usize {
        0
    }
}

pub(super) fn copy_commands(
    _device: &wgpu::Device,
    _source: &wgpu::Texture,
    _region: (wgpu::Origin3d, wgpu::Extent3d),
    _dest: &wgpu::Texture,
    _extra: impl FnOnce(&mut wgpu::CommandEncoder),
) -> Option<[wgpu::CommandBuffer; 3]> {
    None
}
