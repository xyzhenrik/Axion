//! Text-field editing helpers on `Ui`.

use super::*;

impl Ui {
    // ---- text fields ----

    pub fn field_text(&self, node: NodeId) -> Option<&str> {
        match &self.widget(node)?.kind {
            WidgetKind::TextField(f) => Some(f.editor.text()),
            _ => None,
        }
    }

    /// Makes a field show bullets instead of its text and refuse copy/cut (passwords).
    pub fn set_secure(&mut self, node: NodeId, secure: bool) {
        let family = self.theme.font_family().to_owned();
        if let Some(Widget { kind: WidgetKind::TextField(field), .. }) = self.tree.get_node_context_mut(node)
        {
            field.secure = secure;
            let text = field.display_text();
            set_buffer_text(
                &mut field.buffer,
                self.fonts.get_mut(),
                &family,
                &text,
                field.style,
                Align::Start,
            );
        }
    }

    pub fn set_field_text(&mut self, node: NodeId, text: &str) {
        self.edit_field(node, |e| e.set_text(text));
    }

    /// Replaces a field's text and selects `selected` (byte range), caret at its end - an
    /// inline completion that the next keystroke replaces.
    pub fn set_field_text_selecting(&mut self, node: NodeId, text: &str, selected: std::ops::Range<usize>) {
        self.edit_field(node, |e| {
            e.set_text(text);
            e.move_to(selected.start, false);
            e.move_to(selected.end, true);
        });
    }

    /// A field's caret (byte index) and selection.
    pub fn field_caret(&self, node: NodeId) -> Option<(usize, Option<std::ops::Range<usize>>)> {
        match &self.widget(node)?.kind {
            WidgetKind::TextField(f) => Some((f.editor.cursor(), f.editor.selection())),
            _ => None,
        }
    }

    pub fn focused(&self) -> Option<NodeId> {
        self.focus
    }

    /// Focuses a text field and selects its content (like clicking the address bar).
    pub fn focus(&mut self, node: NodeId) -> Vec<UiEvent> {
        if !self.widget(node).is_some_and(Widget::is_focusable) {
            return Vec::new();
        }
        self.edit_field(node, Editor::select_all);
        if self.focus == Some(node) {
            return Vec::new();
        }
        self.focus = Some(node);
        self.caret_epoch = Instant::now();
        vec![UiEvent::FocusChanged { node: Some(node) }]
    }

    pub fn blur(&mut self) -> Vec<UiEvent> {
        if self.focus.take().is_some() { vec![UiEvent::FocusChanged { node: None }] } else { Vec::new() }
    }

    /// The text field at `p`, if one is the topmost thing there.
    pub fn text_field_at(&self, p: Vec2) -> Option<NodeId> {
        let hit = self.hit(p)?;
        matches!(self.widget(hit)?.kind, WidgetKind::TextField(_)).then_some(hit)
    }

    /// What a field's edit menu needs: whether it has a selection, whether it is empty, and
    /// whether it is a password field (which never gives its text away).
    pub fn field_edit_state(&self, node: NodeId) -> Option<FieldEditState> {
        match &self.widget(node)?.kind {
            WidgetKind::TextField(f) => Some(FieldEditState {
                has_selection: f.editor.selected_text().is_some_and(|s| !s.is_empty()),
                empty: f.editor.text().is_empty(),
                secure: f.secure,
            }),
            _ => None,
        }
    }

    /// The selected text of a field (none for a password field), for a menu's Copy.
    pub fn field_selected_text(&self, node: NodeId) -> Option<String> {
        match &self.widget(node)?.kind {
            WidgetKind::TextField(f) if !f.secure => f.editor.selected_text().map(str::to_owned),
            _ => None,
        }
    }

    /// Deletes a field's selection and returns it (a menu's Cut); none for a password field.
    pub fn field_cut(&mut self, node: NodeId) -> Option<String> {
        let text = self.field_selected_text(node).filter(|t| !t.is_empty())?;
        self.edit_field(node, Editor::backspace);
        Some(text)
    }

    pub fn field_select_all(&mut self, node: NodeId) {
        self.edit_field(node, Editor::select_all);
    }

    /// Inserts `text` into field `node` (replacing its selection), focused or not.
    pub fn field_insert(&mut self, node: NodeId, text: &str) {
        self.edit_field(node, |e| e.insert(text));
    }

    /// Inserts clipboard text into the focused field.
    pub fn paste(&mut self, text: &str) {
        if let Some(node) = self.focus {
            self.edit_field(node, |e| e.insert(text));
        }
    }

    pub(crate) fn edit_field(&mut self, node: NodeId, edit: impl FnOnce(&mut Editor)) {
        let family = self.theme.font_family().to_owned();
        let Some(Widget { kind: WidgetKind::TextField(field), .. }) = self.tree.get_node_context_mut(node)
        else {
            return;
        };
        let before = field.editor.text().to_owned();
        edit(&mut field.editor);
        if field.editor.text() != before {
            let text = field.display_text();
            set_buffer_text(
                &mut field.buffer,
                self.fonts.get_mut(),
                &family,
                &text,
                field.style,
                Align::Start,
            );
        }
        self.caret_epoch = Instant::now();
        self.needs_layout = true;
    }
}
