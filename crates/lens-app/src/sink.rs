//! Send the request of the panel to the inference worker.

use lens_pipeline::RequestCell;

use crate::PanelModel;

/// Writes the request of a `PanelModel` to the `RequestCell` of the worker.
#[derive(Debug, Clone)]
pub struct RequestSink {
    cell: RequestCell,
}

impl RequestSink {
    /// Make a sink for a cell.
    pub fn new(cell: RequestCell) -> Self {
        Self { cell }
    }

    /// Send the request of the model.
    ///
    /// A valid request replaces the old request and clears the error text of the model. An
    /// invalid request keeps the old request and puts the error text in the model.
    pub fn apply(&self, model: &mut PanelModel) {
        match model.to_request() {
            Ok(request) => {
                self.cell.set(request);
                model.clear_error();
            }
            Err(error) => model.set_error(error.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lens_core::task::{Preset, TaskOptions};

    #[test]
    fn a_valid_request_reaches_the_cell() {
        let cell = RequestCell::default();
        let sink = RequestSink::new(cell.clone());
        let mut model = PanelModel::default();
        model.set_error("old".to_owned());
        sink.apply(&mut model);
        assert_eq!(cell.get().options, TaskOptions::preset(Preset::Objects));
        assert_eq!(model.error(), None);
    }

    #[test]
    fn an_invalid_request_keeps_the_old_request_and_shows_the_error() {
        let cell = RequestCell::default();
        let sink = RequestSink::new(cell.clone());
        let mut model = PanelModel::default();
        sink.apply(&mut model);
        let old = cell.get();
        model.conf = Some(2.0);
        sink.apply(&mut model);
        assert_eq!(cell.get(), old);
        assert!(model.error().is_some_and(|text| text.contains("conf")));
    }
}
