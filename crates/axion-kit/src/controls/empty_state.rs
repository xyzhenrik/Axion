//! The empty state of a list: a centred glyph, a title and one line of explanation
//! (`controls.empty_state`).
//!
//! ```ignore
//! ui.empty_state("none", Icon::Globe, tr("No Website Data"), tr("Sites you visit store cookies here."));
//! ```

use crate::key::IntoKey;
use crate::node::{PaintOp, TextAlign};
use crate::response::{Builder, Container};
use crate::theme::{ColorRole, TextRole};
use crate::ui::Ui;
use crate::{Icon, Weight};

impl<M> Ui<M> {
    /// A centred glyph, `title` and a line of `detail` (a column that takes the free width).
    pub fn empty_state(
        &mut self,
        key: impl IntoKey,
        icon: Icon,
        title: &str,
        detail: &str,
    ) -> Builder<'_, M, Container> {
        let t = self.theme().theme.controls.empty_state.clone();
        self.column(key, |ui| {
            let n = ui.element("glyph").width(t.glyph).height(t.glyph).node();
            ui.paint(
                n,
                PaintOp::Icon {
                    icon,
                    weight: Weight::Regular,
                    size: t.glyph,
                    color: ColorRole::TertiaryLabel.into(),
                },
            );
            ui.label(title).text_role(TextRole::Headline).emphasized();
            ui.label(detail)
                .secondary()
                .text_role(TextRole::Subheadline)
                .max_width(t.text_width)
                .align_text(TextAlign::Center);
        })
        .fill_width()
        .gap(t.gap)
        .padding_y(t.padding_y)
        .align(crate::Align::Center)
    }
}
