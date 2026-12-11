//! A network call that the stop flag can end.

use std::future::Future;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use futures_util::future::{Either, select};

use crate::classify::Failure;
use crate::wait::SLICE_MS;

/// The text of the failure that a stop makes. It is a lost connection, so the driver backs off.
const STOPPED: &str = "stopped";

/// Resolve when the flag is set. It looks at the flag first, then once for each slice.
async fn flag_set(stop: &AtomicBool) {
    while !stop.load(Ordering::Acquire) {
        tokio::time::sleep(Duration::from_millis(SLICE_MS)).await;
    }
}

/// Run `call`. When `stop` is set before `call` ends, drop `call` and return a failure.
pub async fn or_stopped<T>(
    stop: &AtomicBool,
    call: impl Future<Output = Result<T, Failure>>,
) -> Result<T, Failure> {
    match select(pin!(call), pin!(flag_set(stop))).await {
        Either::Left((result, _)) => result,
        Either::Right(((), _)) => Err(Failure::from_status(None, STOPPED)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classify::SourceErrorKind;
    use tokio::runtime::Builder;

    fn block_on<T>(future: impl Future<Output = T>) -> T {
        let runtime = Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(future)
    }

    #[test]
    fn a_call_that_ends_gives_its_result() {
        let stop = AtomicBool::new(false);
        assert_eq!(block_on(or_stopped(&stop, async { Ok(5) })), Ok(5));
    }

    #[test]
    fn a_call_that_waits_ends_when_the_flag_is_set() {
        let stop = AtomicBool::new(true);
        let failure =
            block_on(or_stopped(&stop, std::future::pending::<Result<(), _>>())).unwrap_err();
        assert_eq!(failure.kind, SourceErrorKind::Disconnected);
        assert_eq!(failure.text, STOPPED);
    }
}
