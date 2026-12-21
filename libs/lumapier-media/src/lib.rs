//! One decoded-frame inbox per remote session. UI toolkits, native textures and
//! codec reference frames stay outside this boundary.
#![forbid(unsafe_code)]

use std::{collections::BTreeMap, mem, sync::Mutex};

pub const MAX_DISPLAYS: usize = 64;
// Bound both the number of slots and allocated storage, including spare Vec
// capacity. Enough for two simultaneous 8K outputs of tightly packed BGRA.
pub const MAX_PENDING_BYTES: usize = 256 * 1024 * 1024;

/// Obtain before asynchronous decoding starts; never re-tag a late callback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ticket {
    pub display: usize,
    pub generation: u64,
    pub sequence: u64,
}

/// Tightly packed BGRA, row-major, top to bottom. No borrowed decoder memory.
pub struct Frame {
    pub ticket: Ticket,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Byte order in memory, independent of libyuv's register naming convention.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelOrder {
    Bgra,
    Rgba,
}

/// Borrow decoder scratch space for a single handoff. The decoder must
/// overwrite the scratch contents before the next use, even on rejection.
pub struct DecodedPixels<'a> {
    pub width: usize,
    pub height: usize,
    pub alignment: usize,
    pub order: PixelOrder,
    pub scratch: &'a mut Vec<u8>,
}

impl DecodedPixels<'_> {
    fn pack(&mut self, ticket: Ticket) -> Option<Frame> {
        let width = u32::try_from(self.width).ok()?;
        let height = u32::try_from(self.height).ok()?;
        if width == 0
            || height == 0
            || !self.alignment.is_power_of_two()
            || self.scratch.capacity() > MAX_PENDING_BYTES
        {
            return None;
        }
        let row = self.width.checked_mul(4)?;
        let mask = self.alignment - 1;
        let stride = row.checked_add(mask)? & !mask;
        if stride.checked_mul(self.height)? != self.scratch.len() {
            return None;
        }
        if stride != row {
            for y in 1..self.height {
                let start = y * stride;
                self.scratch.copy_within(start..start + row, y * row);
            }
            self.scratch.truncate(row * self.height);
        }
        if self.order == PixelOrder::Rgba {
            for px in self.scratch.chunks_exact_mut(4) {
                px.swap(0, 2);
            }
        }
        Some(Frame {
            ticket,
            width,
            height,
            pixels: mem::take(self.scratch),
        })
    }
}

impl Frame {
    fn valid(&self) -> bool {
        self.width != 0
            && self.height != 0
            && (self.width as usize)
                .checked_mul(self.height as usize)
                .and_then(|px| px.checked_mul(4))
                == Some(self.pixels.len())
    }
}

struct Slot {
    sequence: u64,
    pending: Option<Frame>,
}

#[derive(Default)]
struct State {
    generation: u64,
    closed: bool,
    slots: BTreeMap<usize, Slot>,
    pending_bytes: usize,
}

impl State {
    fn accepts(&self, ticket: Ticket) -> bool {
        !self.closed && ticket.display < MAX_DISPLAYS && self.generation == ticket.generation
    }
}

#[derive(Default)]
pub struct Inbox {
    state: Mutex<State>,
}

impl Inbox {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn ticket(&self, display: usize, sequence: u64) -> Ticket {
        Ticket {
            display,
            generation: self.state.lock().unwrap().generation,
            sequence,
        }
    }

    /// Check again after any asynchronous work between take and presentation.
    pub fn is_current(&self, ticket: Ticket) -> bool {
        let state = self.state.lock().unwrap();
        state.accepts(ticket)
            && state
                .slots
                .get(&ticket.display)
                .map_or(true, |slot| slot.sequence <= ticket.sequence)
    }

    pub fn submit(&self, frame: Frame) -> bool {
        self.exchange(frame).is_ok()
    }

    /// Pack only when needed, outside the queue lock. Recycle the previous
    /// pending buffer if the renderer has not taken it yet.
    pub fn submit_decoded(&self, ticket: Ticket, mut image: DecodedPixels<'_>) -> bool {
        // Avoid touching every pixel of a late frame after a display change.
        // Tightly packed BGRA already has an O(1) handoff. Don't lock twice
        // there. exchange still validates under the lock after conversion.
        if image.order == PixelOrder::Rgba || image.alignment > 4 {
            let state = self.state.lock().unwrap();
            if !state.accepts(ticket)
                || state
                    .slots
                    .get(&ticket.display)
                    .is_some_and(|slot| slot.sequence >= ticket.sequence)
            {
                return false;
            }
        }
        let Some(frame) = image.pack(ticket) else {
            return false;
        };
        match self.exchange(frame) {
            Ok(previous) => {
                *image.scratch = previous.unwrap_or_default();
                true
            }
            Err(rejected) => {
                *image.scratch = rejected.pixels;
                false
            }
        }
    }

    /// Transfer a buffer without copying it. On success return any superseded
    /// pixels for decoder reuse. Rejected submissions retain their own buffer.
    pub fn exchange(&self, frame: Frame) -> Result<Option<Vec<u8>>, Frame> {
        self.exchange_with_limit(frame, MAX_PENDING_BYTES)
    }

    fn exchange_with_limit(&self, frame: Frame, limit: usize) -> Result<Option<Vec<u8>>, Frame> {
        if !frame.valid() {
            return Err(frame);
        }
        let ticket = frame.ticket;
        let mut state = self.state.lock().unwrap();
        if !state.accepts(ticket) {
            return Err(frame);
        }
        let mut retained = state.pending_bytes;
        if let Some(slot) = state.slots.get(&ticket.display) {
            if slot.sequence >= ticket.sequence {
                return Err(frame);
            }
            if let Some(old) = &slot.pending {
                retained -= old.pixels.capacity();
            }
        }
        if frame.pixels.capacity() > limit.saturating_sub(retained) {
            return Err(frame);
        }
        state.pending_bytes = retained + frame.pixels.capacity();
        let old = state.slots.insert(
            ticket.display,
            Slot {
                sequence: ticket.sequence,
                pending: Some(frame),
            },
        );
        Ok(old.and_then(|slot| slot.pending).map(|frame| frame.pixels))
    }

    pub fn take(&self, display: usize) -> Option<Frame> {
        let mut state = self.state.lock().unwrap();
        let frame = state.slots.get_mut(&display)?.pending.take()?;
        state.pending_bytes -= frame.pixels.capacity();
        Some(frame)
    }

    /// On a layout change, indices may be reused by different physical outputs.
    pub fn invalidate(&self) {
        self.reset(false);
    }

    /// Permanently stop accepting callbacks, including from cloned producers.
    pub fn close(&self) {
        self.reset(true);
    }

    fn reset(&self, close: bool) {
        let mut state = self.state.lock().unwrap();
        state.closed |= close || state.generation == u64::MAX;
        state.generation = state.generation.saturating_add(1);
        state.pending_bytes = 0;
        let old = mem::take(&mut state.slots);
        drop(state);
        drop(old);
    }
}

#[cfg(test)]
mod tests;
