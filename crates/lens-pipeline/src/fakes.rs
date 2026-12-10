//! Fakes for tests: a settable clock, a scripted source and generated frames.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::clock::Clock;
use crate::frame::Frame;
use crate::source::{FrameSource, SourceError};

/// Clock that tests set by hand.
#[derive(Debug, Default)]
pub struct FakeClock {
    now: AtomicU64,
}

impl FakeClock {
    /// Make a clock at `start_ms`.
    pub fn new(start_ms: u64) -> Self {
        Self {
            now: AtomicU64::new(start_ms),
        }
    }

    /// Set the time.
    pub fn set(&self, ms: u64) {
        self.now.store(ms, Ordering::SeqCst);
    }

    /// Move the time forward.
    pub fn advance(&self, ms: u64) {
        self.now.fetch_add(ms, Ordering::SeqCst);
    }
}

impl Clock for FakeClock {
    fn now_ms(&self) -> u64 {
        self.now.load(Ordering::SeqCst)
    }
}

/// Source that yields a given list of frames and errors. Then it ends.
#[derive(Debug)]
pub struct FakeSource {
    items: VecDeque<Result<Option<Frame>, SourceError>>,
}

impl FakeSource {
    /// Make a source. Each item is the result of one `next_frame` call.
    pub fn new(items: Vec<Result<Option<Frame>, SourceError>>) -> Self {
        Self {
            items: items.into(),
        }
    }
}

impl FrameSource for FakeSource {
    fn next_frame(&mut self) -> Result<Option<Frame>, SourceError> {
        self.items.pop_front().unwrap_or(Ok(None))
    }
}

/// Colour of the pixel at (`x`, `y`). Red is a horizontal gradient. Green is a vertical one.
/// Blue is a bar that moves right by 4 pixels with each frame id.
fn pixel(id: u64, x: u32, y: u32, width: u32, height: u32) -> [u8; 3] {
    let channel = |pos: u32, size: u32| {
        u8::try_from(u64::from(pos) * 255 / u64::from(size)).unwrap_or(u8::MAX)
    };
    let size = u64::from(width);
    let bar_start = id.wrapping_mul(4) % size;
    let bar_width = (size / 8).max(1);
    let in_bar = (u64::from(x) + size - bar_start) % size < bar_width;
    [
        channel(x, width),
        channel(y, height),
        u8::from(in_bar) * u8::MAX,
    ]
}

/// Make a deterministic test frame: a gradient with a moving bar. It is not a photo.
pub fn generated_frame(id: u64, width: u32, height: u32) -> Frame {
    let rgb: Vec<u8> = (0..height)
        .flat_map(|y| (0..width).flat_map(move |x| pixel(id, x, y, width, height)))
        .collect();
    Frame {
        id,
        width,
        height,
        rgb: rgb.into(),
        captured_ms: id.saturating_mul(33),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fake_clock_can_be_set_and_advanced() {
        let clock = FakeClock::new(10);
        assert_eq!(clock.now_ms(), 10);
        clock.advance(5);
        assert_eq!(clock.now_ms(), 15);
        clock.set(2);
        assert_eq!(clock.now_ms(), 2);
        assert_eq!(FakeClock::default().now_ms(), 0);
    }

    #[test]
    fn fake_source_yields_items_then_ends() {
        let mut source = FakeSource::new(vec![
            Ok(Some(generated_frame(1, 2, 2))),
            Err(SourceError::AuthRejected),
        ]);
        assert_eq!(source.next_frame(), Ok(Some(generated_frame(1, 2, 2))));
        assert_eq!(source.next_frame(), Err(SourceError::AuthRejected));
        assert_eq!(source.next_frame(), Ok(None));
        assert_eq!(source.next_frame(), Ok(None));
    }

    #[test]
    fn generated_frame_has_right_size_and_is_deterministic() {
        let frame = generated_frame(3, 16, 8);
        assert_eq!(frame.rgb.len(), 16 * 8 * 3);
        assert_eq!(frame, generated_frame(3, 16, 8));
        assert_eq!(frame.captured_ms, 99);
        assert!(Frame::new(3, 16, 8, frame.rgb.clone(), 99).is_ok());
    }

    #[test]
    fn generated_frame_bar_moves_with_the_id() {
        // Width 16: bar is 2 pixels wide and starts at 4 * id.
        let blue_columns = |id| -> Vec<u32> {
            let frame = generated_frame(id, 16, 1);
            (0..16)
                .filter(|x| frame.rgb[*x as usize * 3 + 2] == 255)
                .collect()
        };
        assert_eq!(blue_columns(0), vec![0, 1]);
        assert_eq!(blue_columns(1), vec![4, 5]);
        assert_eq!(blue_columns(4), vec![0, 1]);
    }

    #[test]
    fn generated_frame_gradients_grow_with_position() {
        let frame = generated_frame(0, 4, 4);
        let at = |x: usize, y: usize| &frame.rgb[(y * 4 + x) * 3..(y * 4 + x) * 3 + 2];
        assert_eq!(at(0, 0), [0, 0]);
        assert_eq!(at(3, 0), [191, 0]);
        assert_eq!(at(0, 3), [0, 191]);
    }

    #[test]
    fn generated_frame_may_be_empty() {
        assert!(generated_frame(1, 0, 0).rgb.is_empty());
    }
}
