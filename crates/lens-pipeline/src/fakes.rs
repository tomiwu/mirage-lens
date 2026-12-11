//! Fakes for tests: a settable clock, a scripted source, a scripted model and generated frames.

use std::collections::VecDeque;
use std::iter::Cycle;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, ThreadId};
use std::time::Duration;
use std::vec::IntoIter;

use lens_core::task::TaskRequest;

use crate::clock::{Clock, Pause};
use crate::frame::Frame;
use crate::infer::{InferError, Inferer};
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

impl Pause for FakeClock {
    fn pause_ms(&self, ms: u64) {
        self.advance(ms);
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

/// Record of the calls to a `FakeInferer`. Clones share the same record.
#[derive(Debug, Clone, Default)]
pub struct CallLog {
    calls: Arc<Mutex<Vec<(ThreadId, u64)>>>,
}

impl CallLog {
    fn guard(&self) -> MutexGuard<'_, Vec<(ThreadId, u64)>> {
        self.calls.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn record(&self, frame_id: u64) {
        self.guard().push((thread::current().id(), frame_id));
    }

    /// The thread id of each call, in order.
    pub fn thread_ids(&self) -> Vec<ThreadId> {
        self.guard().iter().map(|(thread, _)| *thread).collect()
    }

    /// The frame id of each call, in order.
    pub fn frame_ids(&self) -> Vec<u64> {
        self.guard().iter().map(|(_, frame)| *frame).collect()
    }
}

/// A gate that holds each call of a `FakeInferer` until the test lets it go.
#[derive(Debug)]
struct Gate {
    entered: Sender<u64>,
    release: Receiver<()>,
}

/// How long a gated call waits for the test to release it.
const GATE_LIMIT: Duration = Duration::from_secs(5);

/// Model that returns scripted raw outputs in order and cycles at the end.
///
/// Each call records the thread id, takes its time through a `Pause`, and may wait at a gate.
#[derive(Debug)]
pub struct FakeInferer {
    script: Cycle<IntoIter<Result<String, InferError>>>,
    pause: Arc<dyn Pause>,
    ms_per_call: u64,
    log: CallLog,
    gate: Option<Gate>,
}

impl FakeInferer {
    /// Make a fake. Each call pauses for `ms_per_call` on `pause`.
    pub fn new<P: Pause + 'static>(
        script: Vec<Result<String, InferError>>,
        pause: Arc<P>,
        ms_per_call: u64,
    ) -> Self {
        Self {
            script: script.into_iter().cycle(),
            pause,
            ms_per_call,
            log: CallLog::default(),
            gate: None,
        }
    }

    /// Make a fake whose every call returns the same raw output.
    pub fn repeating<P: Pause + 'static>(raw: &str, pause: Arc<P>, ms_per_call: u64) -> Self {
        Self::new(vec![Ok(raw.to_string())], pause, ms_per_call)
    }

    /// Hold each call at a gate. A call sends its frame id on `entered`. Then it waits for a
    /// message on `release`.
    #[must_use]
    pub fn gated(mut self, entered: Sender<u64>, release: Receiver<()>) -> Self {
        self.gate = Some(Gate { entered, release });
        self
    }

    /// The record of the calls. It stays valid after the fake moves to another thread.
    pub fn log(&self) -> CallLog {
        self.log.clone()
    }

    fn wait_at_gate(&self, frame_id: u64) {
        if let Some(gate) = &self.gate {
            // A closed channel or a timeout ends the wait. The test then fails on its checks.
            let _ = gate.entered.send(frame_id);
            let _ = gate.release.recv_timeout(GATE_LIMIT);
        }
    }

    fn next_scripted(&mut self) -> Result<String, InferError> {
        self.script
            .next()
            .unwrap_or_else(|| Err(InferError::Engine("empty script".to_string())))
    }
}

impl Inferer for FakeInferer {
    fn infer(&mut self, frame: &Frame, _request: &TaskRequest) -> Result<String, InferError> {
        self.log.record(frame.id);
        self.wait_at_gate(frame.id);
        self.pause.pause_ms(self.ms_per_call);
        self.next_scripted()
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

    fn call(fake: &mut FakeInferer, id: u64) -> Result<String, InferError> {
        fake.infer(&generated_frame(id, 1, 1), &TaskRequest::default())
    }

    #[test]
    fn fake_inferer_cycles_through_its_script_and_advances_the_clock() {
        let clock = Arc::new(FakeClock::new(5));
        let script = vec![Ok("a".to_string()), Err(InferError::NotReady)];
        let mut fake = FakeInferer::new(script, Arc::clone(&clock), 7);
        assert_eq!(call(&mut fake, 1), Ok("a".to_string()));
        assert_eq!(call(&mut fake, 2), Err(InferError::NotReady));
        assert_eq!(call(&mut fake, 3), Ok("a".to_string()));
        assert_eq!(clock.now_ms(), 5 + 3 * 7);
    }

    #[test]
    fn fake_inferer_with_empty_script_returns_an_engine_error() {
        let mut fake = FakeInferer::new(Vec::new(), Arc::new(FakeClock::new(0)), 1);
        assert_eq!(
            call(&mut fake, 1),
            Err(InferError::Engine("empty script".to_string()))
        );
    }

    #[test]
    fn fake_inferer_logs_thread_and_frame_of_each_call() {
        let mut fake = FakeInferer::repeating("{}", Arc::new(FakeClock::new(0)), 1);
        let log = fake.log();
        assert_eq!(call(&mut fake, 4), Ok("{}".to_string()));
        assert_eq!(call(&mut fake, 9), Ok("{}".to_string()));
        assert_eq!(log.frame_ids(), vec![4, 9]);
        assert_eq!(log.thread_ids(), vec![thread::current().id(); 2]);
    }

    #[test]
    fn fake_inferer_gate_reports_entry_and_waits_for_release() {
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        release_tx.send(()).unwrap();
        let mut fake = FakeInferer::repeating("{}", Arc::new(FakeClock::new(0)), 1)
            .gated(entered_tx, release_rx);
        assert_eq!(call(&mut fake, 3), Ok("{}".to_string()));
        assert_eq!(entered_rx.try_recv(), Ok(3));
    }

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
