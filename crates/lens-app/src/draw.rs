//! Choice of the overlay element kinds to draw.

/// Which overlay element kinds the viewer draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct DrawToggles {
    /// Draw boxes.
    pub boxes: bool,
    /// Draw masks (polygons and bitmaps).
    pub masks: bool,
    /// Draw points.
    pub points: bool,
    /// Draw the text lines (OCR).
    pub text: bool,
    /// Draw relations as lines.
    pub relations: bool,
    /// Show the reasoning as a note.
    pub reasoning: bool,
    /// Show the scene attributes as notes.
    pub scene: bool,
    /// Show the form answers as notes.
    pub form: bool,
}

impl Default for DrawToggles {
    /// Draw every element kind.
    fn default() -> Self {
        Self {
            boxes: true,
            masks: true,
            points: true,
            text: true,
            relations: true,
            reasoning: true,
            scene: true,
            form: true,
        }
    }
}

/// Reach one toggle of a `DrawToggles`.
pub type Accessor = fn(&mut DrawToggles) -> &mut bool;

/// The label and the accessor of each toggle, in panel order.
pub const DRAW_ROWS: [(&str, Accessor); 8] = [
    ("Boxes", |d| &mut d.boxes),
    ("Masks", |d| &mut d.masks),
    ("Points", |d| &mut d.points),
    ("Text lines", |d| &mut d.text),
    ("Relations", |d| &mut d.relations),
    ("Reasoning note", |d| &mut d.reasoning),
    ("Scene notes", |d| &mut d.scene),
    ("Form answers", |d| &mut d.form),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_draws_every_kind() {
        let mut toggles = DrawToggles::default();
        assert!(DRAW_ROWS.iter().all(|(_, access)| *access(&mut toggles)));
    }

    #[test]
    fn each_row_reaches_its_own_toggle() {
        for (index, (_, access)) in DRAW_ROWS.iter().enumerate() {
            let mut toggles = DrawToggles::default();
            *access(&mut toggles) = false;
            let mut off = 0;
            for (_, other) in &DRAW_ROWS {
                off += usize::from(!*other(&mut toggles));
            }
            assert_eq!(off, 1, "row {index} must change one toggle");
        }
    }
}
