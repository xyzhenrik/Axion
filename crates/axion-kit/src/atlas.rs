//! A CPU-side alpha atlas with shelf packing. The kit rasterises icons into it
//! ([`crate::icons::IconCache`]); the compositor mirrors it into one `R8Unorm` texture and uploads
//! only the rows that changed ([`MaskAtlas::take_dirty`]).
//!
//! When an allocation does not fit, the atlas first grows (doubling up to `max_side`), then
//! starts over empty: every slot handed out before is invalid from then on, which
//! [`MaskAtlas::generation`] tells the owner.

use axion_glass::Rect;

/// Gap between slots (px), so bilinear sampling never bleeds into a neighbour.
const PADDING: u32 = 1;

/// A rectangle of the atlas in texels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct AtlasSlot {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl AtlasSlot {
    /// The slot in 0–1 texture coordinates of an atlas `size` texels large.
    pub fn uv(&self, size: [u32; 2]) -> Rect {
        let (w, h) = (size[0].max(1) as f32, size[1].max(1) as f32);
        Rect::new(self.x as f32 / w, self.y as f32 / h, self.w as f32 / w, self.h as f32 / h)
    }
}

#[derive(Clone, Copy, Debug)]
struct Shelf {
    y: u32,
    height: u32,
    /// Next free x.
    x: u32,
}

/// Single-channel (coverage) atlas.
#[derive(Clone, Debug)]
pub struct MaskAtlas {
    size: [u32; 2],
    max_side: u32,
    pixels: Vec<u8>,
    shelves: Vec<Shelf>,
    /// Rows `[start, end)` written since the last [`MaskAtlas::take_dirty`].
    dirty: Option<(u32, u32)>,
    generation: u64,
    /// The texture must be recreated (size changed) and filled completely.
    resized: bool,
}

impl MaskAtlas {
    /// An empty atlas of `side`² texels that may grow to `max_side`².
    pub fn new(side: u32, max_side: u32) -> Self {
        let side = side.max(16);
        Self {
            size: [side, side],
            max_side: max_side.max(side),
            pixels: vec![0; (side * side) as usize],
            shelves: Vec::new(),
            dirty: None,
            generation: 0,
            resized: true,
        }
    }

    pub fn size(&self) -> [u32; 2] {
        self.size
    }

    /// The texels, row by row (`size[0]` bytes per row).
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Changes whenever the atlas starts over: slots from an older generation are invalid.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Forgets every slot (and bumps the generation).
    pub fn clear(&mut self) {
        self.shelves.clear();
        self.pixels.fill(0);
        self.generation += 1;
        self.dirty = Some((0, self.size[1]));
    }

    /// Finds room for a `w` × `h` image; `None` only when it can never fit.
    pub fn allocate(&mut self, w: u32, h: u32) -> Option<AtlasSlot> {
        if w == 0 || h == 0 || w + PADDING > self.max_side || h + PADDING > self.max_side {
            return None;
        }
        if let Some(slot) = self.try_allocate(w, h) {
            return Some(slot);
        }
        // Grow while allowed (keeps every slot), else start over.
        while self.size[0] < self.max_side || self.size[1] < self.max_side {
            self.grow();
            if let Some(slot) = self.try_allocate(w, h) {
                return Some(slot);
            }
        }
        self.clear();
        self.try_allocate(w, h)
    }

    fn try_allocate(&mut self, w: u32, h: u32) -> Option<AtlasSlot> {
        let (pw, ph) = (w + PADDING, h + PADDING);
        // The lowest shelf that fits, wasting the least height.
        let best = self
            .shelves
            .iter()
            .enumerate()
            .filter(|(_, s)| s.height >= ph && s.x + pw <= self.size[0] && s.height <= ph * 2)
            .min_by_key(|(_, s)| s.height)
            .map(|(i, _)| i);
        let index = match best {
            Some(i) => i,
            None => {
                let y = self.shelves.last().map_or(0, |s| s.y + s.height);
                if y + ph > self.size[1] || pw > self.size[0] {
                    return None;
                }
                self.shelves.push(Shelf { y, height: ph, x: 0 });
                self.shelves.len() - 1
            }
        };
        let shelf = &mut self.shelves[index];
        let slot = AtlasSlot { x: shelf.x, y: shelf.y, w, h };
        shelf.x += pw;
        Some(slot)
    }

    fn grow(&mut self) {
        let [w, h] = self.size;
        // Grow the shorter side first, so the atlas stays square-ish.
        let (nw, nh) = if h <= w { (w, (h * 2).min(self.max_side)) } else { ((w * 2).min(self.max_side), h) };
        let mut pixels = vec![0; (nw * nh) as usize];
        for y in 0..h as usize {
            pixels[y * nw as usize..y * nw as usize + w as usize]
                .copy_from_slice(&self.pixels[y * w as usize..(y + 1) * w as usize]);
        }
        self.pixels = pixels;
        self.size = [nw, nh];
        self.resized = true;
        self.dirty = Some((0, nh));
    }

    /// Copies `data` (`slot.w` × `slot.h` coverage values) into the slot.
    pub fn write(&mut self, slot: AtlasSlot, data: &[u8]) {
        let width = self.size[0] as usize;
        for row in 0..slot.h as usize {
            let src = &data[row * slot.w as usize..(row + 1) * slot.w as usize];
            let start = (slot.y as usize + row) * width + slot.x as usize;
            if let Some(dst) = self.pixels.get_mut(start..start + slot.w as usize) {
                dst.copy_from_slice(src);
            }
        }
        let (a, b) = (slot.y, slot.y + slot.h);
        self.dirty = Some(match self.dirty {
            Some((s, e)) => (s.min(a), e.max(b)),
            None => (a, b),
        });
    }

    /// The rows to upload since the last call, and whether the texture must be recreated at
    /// [`MaskAtlas::size`] first. `None` when nothing changed.
    pub fn take_dirty(&mut self) -> Option<(bool, u32, u32)> {
        let resized = std::mem::take(&mut self.resized);
        let rows = self.dirty.take();
        match (resized, rows) {
            (true, _) => Some((true, 0, self.size[1])),
            (false, Some((s, e))) => Some((false, s, e)),
            (false, None) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_never_overlap() {
        let mut atlas = MaskAtlas::new(64, 64);
        let mut slots = Vec::new();
        for i in 0..20 {
            let side = 6 + (i % 5) * 2;
            slots.push(atlas.allocate(side, side).unwrap());
        }
        assert_eq!(atlas.generation(), 0);
        for (i, a) in slots.iter().enumerate() {
            assert!(a.x + a.w <= 64 && a.y + a.h <= 64);
            for b in &slots[i + 1..] {
                let apart = a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y;
                assert!(apart, "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn grows_then_starts_over() {
        let mut atlas = MaskAtlas::new(32, 64);
        assert!(atlas.take_dirty().is_some_and(|d| d.0));
        let first = atlas.allocate(30, 30).unwrap();
        atlas.write(first, &[255; 900]);
        assert_eq!(atlas.take_dirty(), Some((false, 0, 30)));
        assert!(atlas.take_dirty().is_none());
        atlas.allocate(30, 30).unwrap();
        assert_eq!(atlas.size(), [32, 64]);
        assert!(atlas.take_dirty().is_some_and(|d| d.0));
        // Kept its pixels while growing.
        assert_eq!(atlas.pixels()[0], 255);
        atlas.allocate(60, 60).unwrap();
        assert_eq!(atlas.size(), [64, 64]);
        assert_eq!(atlas.generation(), 1);
        assert!(atlas.allocate(64, 64).is_none());
    }
}
