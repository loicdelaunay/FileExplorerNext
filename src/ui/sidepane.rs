//! Preview and details pane.

use crate::app::Shell;
use crate::i18n::t;
use gpui_kit::prelude::*;
use gpui_kit::{div, AnyElement, Context, Window};

#[derive(Default)]
pub struct SideUi {}

pub fn render(_app: &mut Shell, _window: &mut Window, _cx: &mut Context<Shell>) -> AnyElement {
    div().into_any_element()
}

/// Saves the edited text; asks before overwriting a file changed on disk.
pub fn save_editor(app: &mut Shell, force: bool) {
    let Some(doc) = app.editor.as_mut() else { return };
    match crate::textedit::save(doc, force) {
        Ok(note) => {
            let (path, text) = (doc.path.clone(), doc.text.clone());
            if let Some(n) = note {
                app.toast(n);
            }
            // The preview shows the saved text once the editor closes.
            if app.preview.path.as_ref() == Some(&path) {
                app.preview.text = Some(text);
            }
        }
        Err(crate::textedit::SaveError::Changed) => app.dialog = Some(crate::app::Dialog::EditConflict),
        Err(crate::textedit::SaveError::Io(m)) => {
            app.dialog = Some(crate::app::Dialog::Error { title: t("Save").to_string(), message: m });
        }
    }
}
