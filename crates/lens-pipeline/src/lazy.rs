//! A source that connects on the first read, on the thread that reads.

use crate::frame::Frame;
use crate::source::{FrameSource, SourceError};

/// A `FrameSource` that runs `connect` at its first `next_frame`, not when it is made.
///
/// The source thread calls `next_frame`, so the connect runs on that thread. The window thread
/// never waits for it. A connect error is the error of every read.
#[derive(Debug)]
pub struct LazySource<S, C> {
    connect: Option<C>,
    source: Result<S, SourceError>,
}

impl<S, C> LazySource<S, C>
where
    S: FrameSource,
    C: FnOnce() -> Result<S, SourceError>,
{
    /// Make a source. `connect` has not run yet.
    pub fn new(connect: C) -> Self {
        Self {
            connect: Some(connect),
            source: Err(SourceError::Disconnected),
        }
    }
}

impl<S, C> FrameSource for LazySource<S, C>
where
    S: FrameSource,
    C: FnOnce() -> Result<S, SourceError>,
{
    fn next_frame(&mut self) -> Result<Option<Frame>, SourceError> {
        if let Some(connect) = self.connect.take() {
            self.source = connect();
        }
        self.source
            .as_mut()
            .map_or_else(|error| Err(error.clone()), S::next_frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::{FakeSource, generated_frame};
    use std::sync::{Arc, Mutex};
    use std::thread::{self, ThreadId};

    #[test]
    fn it_does_not_connect_before_the_first_read() {
        let calls = Arc::new(Mutex::new(0));
        let counter = Arc::clone(&calls);
        let source = LazySource::new(move || {
            *counter.lock().unwrap() += 1;
            Ok(FakeSource::new(vec![]))
        });
        assert_eq!(*calls.lock().unwrap(), 0);
        drop(source);
        assert_eq!(*calls.lock().unwrap(), 0);
    }

    #[test]
    fn it_connects_once_on_the_thread_that_reads() {
        let seen: Arc<Mutex<Vec<ThreadId>>> = Arc::default();
        let log = Arc::clone(&seen);
        let items = vec![
            Ok(Some(generated_frame(1, 4, 4))),
            Ok(Some(generated_frame(2, 4, 4))),
        ];
        let mut source = LazySource::new(move || {
            log.lock().unwrap().push(thread::current().id());
            Ok(FakeSource::new(items))
        });
        let reader = thread::spawn(move || {
            let ids: Vec<u64> = (0..2)
                .map(|_| source.next_frame().unwrap().unwrap().id)
                .collect();
            (thread::current().id(), ids)
        });
        let (reader_id, ids) = reader.join().unwrap();
        assert_eq!(ids, vec![1, 2]);
        assert_eq!(*seen.lock().unwrap(), vec![reader_id]);
        assert_ne!(reader_id, thread::current().id());
    }

    #[test]
    fn a_connect_error_is_the_error_of_each_read() {
        let mut source =
            LazySource::new(|| -> Result<FakeSource, _> { Err(SourceError::AuthRejected) });
        assert_eq!(source.next_frame(), Err(SourceError::AuthRejected));
        assert_eq!(source.next_frame(), Err(SourceError::AuthRejected));
    }
}
