//! Section meshes in one big vertex buffer and another for indices: each terrain layer goes out in a
//! single indirect draw (`multi_draw_indexed_indirect`), instead of switching buffers and drawing section by section.

use std::collections::BTreeMap;

/// Piece of a big buffer, in elements (vertices or indices).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slice {
    pub start: u32,
    pub len: u32,
}

/// Free space by first-fit, with free neighbors merged; the used end (`top`) pulls back when the last
/// piece returns. Just arithmetic, no GPU.
#[derive(Default, Debug)]
pub struct Alloc {
    /// start -> size of the free holes below `top`.
    free: BTreeMap<u32, u32>,
    top: u32,
}

impl Alloc {
    pub fn alloc(&mut self, len: u32) -> Slice {
        if let Some((&start, &size)) = self.free.iter().find(|(_, &size)| size >= len) {
            self.free.remove(&start);
            if size > len {
                self.free.insert(start + len, size - len);
            }
            return Slice { start, len };
        }
        let start = self.top;
        self.top += len;
        Slice { start, len }
    }

    pub fn release(&mut self, s: Slice) {
        let (mut start, mut len) = (s.start, s.len);
        if let Some((&ps, &pl)) = self.free.range(..start).next_back() {
            if ps + pl == start {
                self.free.remove(&ps);
                start = ps;
                len += pl;
            }
        }
        if let Some(nl) = self.free.remove(&(start + len)) {
            len += nl;
        }
        if start + len == self.top {
            self.top = start;
        } else {
            self.free.insert(start, len);
        }
    }

    pub fn top(&self) -> u32 {
        self.top
    }
}

/// GPU buffer that grows (copy on the GPU itself) with an `Alloc` on top.
pub struct Pool {
    pub buf: wgpu::Buffer,
    cap: u32,
    elem: u64,
    usage: wgpu::BufferUsages,
    label: &'static str,
    max: u32,
    alloc: Alloc,
}

impl Pool {
    pub fn new(device: &wgpu::Device, label: &'static str, elem: u64, usage: wgpu::BufferUsages, cap: u32, max_bytes: u64) -> Self {
        let usage = usage | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC;
        let max = (max_bytes / elem).min(u32::MAX as u64) as u32;
        let cap = cap.min(max);
        let buf = device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: cap as u64 * elem, usage, mapped_at_creation: false });
        Self { buf, cap, elem, usage, label, max, alloc: Alloc::default() }
    }

    /// Copies `data` into a new piece; `None` if not even the buffer at maximum size holds it.
    pub fn put(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, data: &[u8]) -> Option<Slice> {
        let len = (data.len() as u64 / self.elem) as u32;
        let s = self.alloc.alloc(len);
        if self.alloc.top() > self.max {
            self.alloc.release(s);
            return None;
        }
        if self.alloc.top() > self.cap {
            self.grow(device, queue, self.alloc.top());
        }
        queue.write_buffer(&self.buf, s.start as u64 * self.elem, data);
        Some(s)
    }

    pub fn release(&mut self, s: Slice) {
        self.alloc.release(s);
    }

    /// Doubles the buffer and copies the contents on the GPU. Pending writes to the old buffer go in before the copy
    /// (the queue applies the `write_buffer`s at the start of the next submit).
    fn grow(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, need: u32) {
        let cap = need.max(self.cap.saturating_mul(2)).min(self.max);
        let buf = device.create_buffer(&wgpu::BufferDescriptor { label: Some(self.label), size: cap as u64 * self.elem, usage: self.usage, mapped_at_creation: false });
        let mut enc = device.create_command_encoder(&Default::default());
        enc.copy_buffer_to_buffer(&self.buf, 0, &buf, 0, self.cap as u64 * self.elem);
        queue.submit([enc.finish()]);
        self.buf = buf;
        self.cap = cap;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reaproveita_buracos_e_funde_vizinhos() {
        let mut a = Alloc::default();
        let x = a.alloc(10);
        let y = a.alloc(5);
        let z = a.alloc(7);
        assert_eq!((x.start, y.start, z.start, a.top()), (0, 10, 15, 22));
        a.release(x);
        // Fits in the hole at the start.
        let w = a.alloc(4);
        assert_eq!(w.start, 0);
        a.release(y);
        // 4..10 and 10..15 become a single hole of 11.
        let v = a.alloc(11);
        assert_eq!(v.start, 4);
        // The last one returns and the end pulls back.
        a.release(z);
        assert_eq!(a.top(), 15);
        a.release(v);
        a.release(w);
        assert_eq!(a.top(), 0);
    }
}
