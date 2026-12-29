//! Dialogs, progress cards of file operations, toasts.
//!
//! The buttons of a dialog are data ([`buttons`]): drawn in its footer, and
//! used by the keyboard (Tab, Enter, Escape).

use crate::app::{Cmd, Dialog, PropsState, Shell};
use crate::events::ConflictChoice;
use crate::fs::ops::{self, FileStatus, Op, OpHandle, OpKind};
use crate::i18n::t;
use crate::ui::compressdlg;
use crate::ui::icons::{self, icon, Icon};
use crate::ui::menu::{self, Entry, Mark};
use crate::ui::theme::{self, rgb, u, SEMIBOLD};
use crate::ui::widgets::{self, pal, TipExt as _, Variant};
use crate::{updater, util};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    canvas, div, px, AnyElement, Bounds, BoxShadow, ClickEvent, Context, Div, ElementId, FocusHandle, Hsla, KeyBinding, KeyDownEvent, Pixels, ScrollHandle, SharedString, Stateful, WeakFocusHandle, Window,
};
use parking_lot::Mutex;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::mem::Discriminant;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

gpui_kit::actions!(dialog, [NextStop, PreviousStop]);

const CONTEXT: &str = "Dialog";

#[derive(Default)]
pub struct DialogsUi {
    /// Focus of the dialog itself (its buttons); its text fields have theirs.
    focus: Option<FocusHandle>,
    /// What is displayed: the conflict question, or a dialog.
    shown: Option<Shown>,
    /// Where the keyboard was before the dialog.
    back_to: Option<WeakFocusHandle>,
    /// Button chosen with Tab.
    chosen: Option<usize>,
    content_scroll: ScrollHandle,
    /// List of the dialog.
    scroll: ScrollHandle,
    /// Threads asked for "Copy in multi-thread".
    parallel: Option<usize>,
    /// Last access of the item whose properties are displayed (read once, in
    /// the background).
    accessed: Option<(u64, Arc<Mutex<Option<i64>>>)>,
    pub compress: Option<compressdlg::Fields>,
    /// Progress cards showing their files, and the scroll of each list.
    details: HashSet<u64>,
    lists: HashMap<u64, ScrollHandle>,
}

#[derive(Clone, Copy, PartialEq)]
enum Shown {
    Conflict,
    Dialog(Discriminant<Dialog>),
}

type Action = fn(&mut Shell, &mut Window, &mut Context<Shell>);

struct Button {
    label: &'static str,
    variant: Variant,
    enabled: bool,
    /// Enter presses it.
    enter: bool,
    /// On the left of the dialog, away from the others.
    left: bool,
    action: Action,
}

impl Button {
    fn new(variant: Variant, label: &'static str, action: Action) -> Button {
        Button { label, variant, enabled: true, enter: false, left: false, action }
    }

    /// Main button, pressed by Enter.
    fn default(label: &'static str, action: Action) -> Button {
        Button { enter: true, ..Button::new(Variant::Filled, label, action) }
    }
}

pub fn render(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> Option<AnyElement> {
    follow_focus(app, window, cx);
    let conflict = conflict(app, window, cx);
    let dialog = dialog(app, window, cx);
    if conflict.is_none() && dialog.is_none() {
        return None;
    }
    // A dialog opened during a conflict comes above it.
    Some(div().absolute().inset_0().children(conflict).children(dialog).into_any_element())
}

/// The keyboard goes to the dialog when it opens, and back when it closes.
fn follow_focus(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
    let shown = match (&app.dialog, &app.conflict) {
        (Some(d), _) => Some(Shown::Dialog(std::mem::discriminant(d))),
        (None, Some(_)) => Some(Shown::Conflict),
        (None, None) => None,
    };
    if shown == app.ui_dialogs.shown {
        return;
    }
    let was_open = app.ui_dialogs.shown.is_some();
    if !was_open {
        app.ui_dialogs.back_to = window.focused(cx).map(|f| f.downgrade());
    }
    let d = &mut app.ui_dialogs;
    d.shown = shown;
    d.chosen = None;
    d.scroll = ScrollHandle::new();
    d.content_scroll = ScrollHandle::new();
    d.parallel = None;
    d.accessed = None;
    d.compress = None;
    // A field gone in the meantime would keep the keyboard for nobody.
    let back = if shown.is_none() { d.back_to.take().and_then(|f| f.upgrade()).filter(|f| f.is_rendered(window)) } else { None };
    let focus = if shown.is_some() { dialog_focus(app, cx) } else { back.unwrap_or_else(|| app.focus.clone()) };
    focus.focus(window, cx);
}

fn dialog_focus(app: &mut Shell, cx: &mut Context<Shell>) -> FocusHandle {
    app.ui_dialogs
        .focus
        .get_or_insert_with(|| {
            // The window has its own Tab key, which only knows text fields.
            cx.bind_keys([KeyBinding::new("tab", NextStop, Some(CONTEXT)), KeyBinding::new("shift-tab", PreviousStop, Some(CONTEXT))]);
            cx.focus_handle()
        })
        .clone()
}

/// The box takes the keyboard, and Tab goes through its buttons.
fn with_keys(dialog: Stateful<Div>, focus: &FocusHandle, cx: &mut Context<Shell>) -> Stateful<Div> {
    let tab = |back: bool| {
        move |app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
            if next_stop(app, back, window, cx) {
                cx.notify();
            } else {
                cx.propagate();
            }
        }
    };
    let (next, previous) = (tab(false), tab(true));
    dialog
        .track_focus(focus)
        .key_context(CONTEXT)
        .on_action(cx.listener(move |app, _: &NextStop, window, cx| next(app, window, cx)))
        .on_action(cx.listener(move |app, _: &PreviousStop, window, cx| previous(app, window, cx)))
}

fn dialog(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> Option<AnyElement> {
    let body = match app.dialog.as_ref()? {
        Dialog::Options => crate::ui::options::body(app, window, cx),
        Dialog::EditFavorite(i) => crate::ui::favbar::edit_body(app, *i, window, cx),
        Dialog::Compress => {
            let content = compressdlg::body(app, window, cx);
            sheet(app, 540.0, None, content, window, cx)
        }
        _ => {
            let Some((width, heading, content)) = simple(app, cx) else {
                // What it was about is over.
                app.dialog = None;
                follow_focus(app, window, cx);
                return None;
            };
            sheet(app, width, heading, content.into_any_element(), window, cx)
        }
    };
    let focus = dialog_focus(app, cx);
    let outside = cx.listener(|app, _, window, cx| dismiss(app, window, cx));
    Some(backdrop().on_click(outside).child(with_keys(frame(body), &focus, cx)).into_any_element())
}

/// The dialog box in the middle of the dimmed window; `body` sets its width.
pub fn modal(body: impl IntoElement) -> AnyElement {
    backdrop().child(frame(body)).into_any_element()
}

fn backdrop() -> Stateful<Div> {
    div().id("modal").absolute().inset_0().occlude().flex().items_center().justify_center().p(u(12.0)).bg(pal().scrim)
}

fn frame(body: impl IntoElement) -> Stateful<Div> {
    let p = pal();
    div()
        .id("dialog")
        .occlude()
        .max_h_full()
        .max_w_full()
        .flex()
        .flex_col()
        .p(u(24.0))
        .rounded(u(28.0))
        .bg(p.surface_container)
        .shadow(theme::dialog_shadow())
        .line_height(gpui_kit::relative(1.2))
        .child(body)
}

/// Heading of a dialog.
pub fn title(i: Option<Icon>, text: impl Into<SharedString>) -> AnyElement {
    let p = pal();
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(u(8.0))
        .pb(u(18.0))
        .children(i.map(|i| icon(i, 24.0, p.primary)))
        .child(div().min_w_0().text_size(u(20.0)).font_weight(SEMIBOLD).text_color(p.on_surface).child(text.into()))
        .into_any_element()
}

/// Heading, content and buttons. The content scrolls in a small window.
fn sheet(app: &Shell, width: f32, heading: Option<AnyElement>, content: AnyElement, window: &Window, cx: &mut Context<Shell>) -> AnyElement {
    let max = window.viewport_size().width - u(72.0);
    let scroll = app.ui_dialogs.content_scroll.clone();
    div()
        .flex()
        .flex_col()
        .min_h_0()
        .w(u(width).min(max))
        .children(heading)
        .child(
            div()
                .relative()
                .flex()
                .flex_col()
                .min_h_0()
                .child(div().id("dialog-content").min_h_0().overflow_y_scroll().track_scroll(&scroll).child(div().flex_none().w_full().child(content)))
                .vertical_scrollbar(&scroll),
        )
        .child(footer(app, cx))
        .into_any_element()
}

fn footer(app: &Shell, cx: &mut Context<Shell>) -> AnyElement {
    let chosen = app.ui_dialogs.chosen;
    let (mut left, mut right) = (div().flex_none().flex(), div().flex_1().flex().flex_wrap().justify_end().gap(u(8.0)));
    let mut any = false;
    for (i, b) in buttons(app).into_iter().enumerate() {
        any = true;
        let (enabled, action) = (b.enabled, b.action);
        let e = widgets::pill_button(("dialog-button", i), None, b.label, false, enabled, b.variant)
            .when(chosen == Some(i), |d| d.shadow(focus_ring(pal().surface_container)))
            .on_click(cx.listener(move |app, _, window, cx| {
                if enabled {
                    action(app, window, cx);
                    cx.notify();
                }
            }));
        if b.left {
            left = left.child(e);
        } else {
            right = right.child(e);
        }
    }
    div().flex_none().when(any, |d| d.pt(u(22.0))).flex().items_center().child(left).child(right).into_any_element()
}

/// Ring around the button chosen with the keyboard, on a `behind` surface.
fn focus_ring(behind: Hsla) -> Vec<BoxShadow> {
    let ring = |color, spread| BoxShadow { color, offset: gpui_kit::point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: u(spread), inset: false };
    vec![ring(pal().primary, 4.0), ring(behind, 2.0)]
}

/// Paragraph of a dialog.
fn para(text: impl Into<SharedString>) -> Div {
    div().text_color(pal().on_surface_variant).child(text.into())
}

/// Small print.
fn note(text: impl Into<SharedString>) -> Div {
    para(text).text_size(u(12.0))
}

/// List with a scroll bar, `max` points high at most.
fn scroll_list(id: impl Into<ElementId>, handle: &ScrollHandle, max: f32, content: impl IntoElement) -> AnyElement {
    div()
        .relative()
        .w_full()
        .child(div().id(id).w_full().max_h(u(max)).overflow_y_scroll().track_scroll(handle).child(div().flex_none().w_full().child(content)))
        .vertical_scrollbar(handle)
        .into_any_element()
}

fn count_or_name(paths: &[PathBuf]) -> String {
    match paths {
        [one] => util::file_name_of(one),
        many => format!("{} {}", many.len(), t("items")),
    }
}

/// The running copy `id`, if it is not over or cancelled.
fn running(id: u64) -> Option<OpHandle> {
    ops::active().into_iter().find(|o| {
        let s = o.lock();
        s.id == id && !s.finished && !s.cancel.load(Ordering::Relaxed)
    })
}

/// Width, heading and content of the current dialog; `None` when it has
/// nothing to say anymore.
fn simple(app: &mut Shell, cx: &mut Context<Shell>) -> Option<(f32, Option<AnyElement>, Div)> {
    let p = app.pal;
    let head = |i: Icon, text: &str| Some(title(Some(i), text.to_string()));
    let col = || div().flex().flex_col();
    let scroll = app.ui_dialogs.scroll.clone();
    Some(match app.dialog.as_ref()? {
        // Drawn by their module.
        Dialog::Options | Dialog::EditFavorite(_) | Dialog::Compress => return None,
        Dialog::ConfirmDelete { paths, permanent } => {
            let q = if paths.len() == 1 {
                t("Are you sure you want to permanently delete this item?")
            } else {
                t("Are you sure you want to permanently delete these items?")
            };
            let content = col()
                .gap(u(14.0))
                .child(para(q))
                .child(div().text_size(u(14.0)).font_weight(SEMIBOLD).text_color(p.on_surface).child(count_or_name(paths)));
            (420.0, head(icons::ICON_DELETE_FOREVER, if *permanent { t("Delete permanently") } else { t("Delete") }), content)
        }
        Dialog::ConfirmPurge { all } => {
            let q = if *all {
                t("Are you sure you want to permanently delete all items in the Recycle Bin?")
            } else {
                t("Are you sure you want to permanently delete these items?")
            };
            (460.0, head(icons::ICON_DELETE_FOREVER, if *all { t("Empty Recycle Bin") } else { t("Delete permanently") }), para(q))
        }
        Dialog::Error { title, message } => {
            (440.0, head(icons::ICON_ERROR, title), div().child(scroll_list("error-message", &scroll, 300.0, para(message.clone()))))
        }
        Dialog::Properties(ps) => (460.0, None, properties(ps, &mut app.ui_dialogs.accessed)),
        Dialog::Shortcuts => (520.0, head(icons::ICON_KEYBOARD, t("Keyboard shortcuts")), shortcuts()),
        Dialog::Update => (520.0, head(icons::ICON_SYSTEM_UPDATE, t("Update")), update(&scroll)),
        Dialog::ResumeJobs(jobs) => {
            let list = col().gap(u(12.0)).children(jobs.iter().map(|j| {
                let i = if j.is_move { icons::ICON_DRIVE_FILE_MOVE } else { icons::ICON_FILE_COPY };
                let verb = if j.is_move { t("Moving") } else { t("Copying") };
                div().flex().items_start().gap(u(8.0)).child(icon(i, 20.0, p.primary)).child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap(u(6.0))
                        .child(widgets::elided(format!("{verb} {}", count_or_name(&j.srcs))).text_size(u(13.0)).font_weight(SEMIBOLD))
                        .child(widgets::elided(format!("→ {}", j.dest.display())).text_size(u(12.0)).text_color(p.on_surface_variant)),
                )
            }));
            let text = t("These transfers were interrupted before they finished. Files already copied are kept; partially copied files continue where they stopped.");
            (480.0, head(icons::ICON_RESTORE, t("Resume interrupted transfers?")), col().gap(u(14.0)).child(para(text)).child(scroll_list("jobs", &scroll, 220.0, list)))
        }
        Dialog::CancelledCopy(made) => {
            let what = if made.len() == 1 { format!("\"{}\"", util::file_name_of(&made[0])) } else { count_or_name(made) };
            let list = col().gap(u(6.0)).children(
                made.iter().take(50).map(|m| widgets::elided(m.to_string_lossy().into_owned()).text_size(u(11.5)).text_color(p.on_surface_variant)),
            );
            let content = col()
                .gap(u(6.0))
                .child(para(format!("{} {what}", t("Some items were already copied:"))))
                .child(para(t("Delete them from the destination, or keep them?")).pb(u(4.0)))
                .child(scroll_list("copied", &scroll, 120.0, list));
            (460.0, head(icons::ICON_CANCEL, t("Copy cancelled")), content)
        }
        Dialog::UnsavedEdit { doc, .. } => {
            (440.0, head(icons::ICON_EDIT_DOCUMENT, t("Save changes?")), para(format!("\"{}\" {}", doc.name(), t("was modified in the preview pane."))))
        }
        Dialog::EditConflict => {
            let name = app.editor.as_ref().map(|d| d.name()).unwrap_or_default();
            let text = t("was modified by another program since it was opened. Replace it with your version?");
            (440.0, head(icons::ICON_WARNING, t("File changed on disk")), para(format!("\"{name}\" {text}")))
        }
        Dialog::ConfirmParallelCopy(id) => {
            running(*id)?;
            let (max, n) = parallel_threads(app);
            let slider = widgets::slider("parallel-threads", (n - 2) as f32 / (max - 2) as f32, 160.0, cx, move |app, f, _| {
                app.ui_dialogs.parallel = Some(2 + (f * (max - 2) as f32).round() as usize);
            });
            let content = col()
                .gap(u(10.0))
                .child(para(t("The files not copied yet will be copied several at a time, for this copy only (the option in Options > Copy does not change).")).pb(u(2.0)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(u(8.0))
                        .child(div().min_w_0().child(t("Files copied at the same time")))
                        .child(slider)
                        .child(value_box(n.to_string())),
                )
                .child(note(t("Faster with many small files, SSDs and network drives. On a single hard disk (HDD), one file at a time is often faster. Moves stay sequential.")));
            (460.0, head(icons::ICON_SPEED, t("Copy in multi-thread?")), content)
        }
        Dialog::ConfirmCopyZip(id) => {
            let op = running(*id)?;
            let (dest, items, scanning) = {
                let s = op.lock();
                (s.dest.clone(), s.total_items, s.scanning)
            };
            let text = if scanning {
                // Still counting the files: nothing copied yet.
                t("This copy will stop (nothing has been copied yet) and the selected items will be written as a single ZIP file in:").to_string()
            } else {
                format!(
                    "{} {} {}",
                    t("This copy will stop, the items it already copied will be deleted, and the"),
                    util::format_count(items),
                    t("items will be written as a single ZIP file in:")
                )
            };
            let dest = dest.map(|d| d.display().to_string()).unwrap_or_default();
            let content = col()
                .gap(u(8.0))
                .child(para(text))
                .child(div().text_size(u(12.5)).line_clamp(2).text_ellipsis().child(dest))
                .child(note(t("Much faster for thousands of small files on a USB or network drive. The files will have to be extracted from the ZIP to be used.")).pt(u(2.0)));
            (480.0, head(icons::ICON_FOLDER_ZIP, t("Copy as a ZIP file?")), content)
        }
    })
}

/// Number next to a slider.
pub fn value_box(text: String) -> Div {
    div().flex_none().min_w(u(40.0)).h(u(28.0)).px(u(8.0)).flex().items_center().justify_center().rounded(u(10.0)).bg(pal().surface_high).child(text)
}

/// Highest and chosen number of threads for "Copy in multi-thread".
fn parallel_threads(app: &Shell) -> (usize, usize) {
    let max = (compressdlg::cores() * 2).clamp(8, 64);
    (max, app.ui_dialogs.parallel.unwrap_or(app.s.copy_parallel_threads).clamp(2, max))
}

/// Buttons of the current dialog, from left to right.
fn buttons(app: &Shell) -> Vec<Button> {
    use Variant::{Filled, Outlined, Text};
    let Some(dialog) = &app.dialog else { return Vec::new() };
    let no = || Button::new(Outlined, t("No"), dismiss);
    match dialog {
        Dialog::Options | Dialog::EditFavorite(_) => Vec::new(),
        Dialog::ConfirmDelete { .. } => vec![
            no(),
            Button::default(t("Yes"), |app, _, cx| {
                if let Some(Dialog::ConfirmDelete { paths, permanent }) = app.dialog.take() {
                    app.run(Cmd::DoDelete { paths, permanent }, cx);
                }
            }),
        ],
        Dialog::ConfirmPurge { .. } => vec![
            no(),
            Button::default(t("Yes"), |app, _, cx| {
                if let Some(Dialog::ConfirmPurge { all }) = app.dialog.take() {
                    app.run(Cmd::DoPurge { all }, cx);
                }
            }),
        ],
        Dialog::Error { .. } | Dialog::Properties(_) => vec![Button::default(t("OK"), dismiss)],
        Dialog::Shortcuts => vec![Button::default(t("Close"), dismiss)],
        Dialog::Compress => {
            let enabled = app.compress_ui.as_ref().is_some_and(|c| !c.name.trim().is_empty());
            vec![Button::new(Outlined, t("Cancel"), dismiss), Button { enabled, ..Button::default(t("Compress"), compressdlg::start) }]
        }
        Dialog::ResumeJobs(_) => vec![
            Button::new(Text, t("Later"), dismiss),
            Button::new(Outlined, t("Discard"), |app, _, _| {
                if let Some(Dialog::ResumeJobs(jobs)) = app.dialog.take() {
                    jobs.iter().for_each(ops::discard_job);
                }
            }),
            Button::new(Filled, t("Resume all"), |app, _, _| {
                if let Some(Dialog::ResumeJobs(jobs)) = app.dialog.take() {
                    for j in jobs {
                        ops::start(Op::Resume { job: j.id, srcs: j.srcs, dest: j.dest, is_move: j.is_move });
                    }
                    crate::events::request_repaint();
                }
            }),
        ],
        Dialog::CancelledCopy(_) => vec![
            Button::new(Outlined, t("Keep"), dismiss),
            Button::new(Filled, t("Delete copied items"), |app, _, _| {
                if let Some(Dialog::CancelledCopy(paths)) = app.dialog.take() {
                    ops::start(Op::Delete { paths, permanent: true });
                    crate::events::request_repaint();
                }
            }),
        ],
        Dialog::UnsavedEdit { .. } => vec![
            Button::new(Text, t("Cancel"), dismiss),
            Button::new(Outlined, t("Don't save"), |app, _, cx| {
                if let Some(Dialog::UnsavedEdit { quit: true, .. }) = app.dialog.take() {
                    quit(app, cx);
                }
            }),
            Button::new(Filled, t("Save"), save_edit),
        ],
        Dialog::EditConflict => vec![
            Button::new(Outlined, t("Cancel"), dismiss),
            Button::new(Filled, t("Replace"), |app, _, _| {
                app.dialog = None;
                crate::ui::sidepane::save_editor(app, true);
            }),
        ],
        Dialog::ConfirmParallelCopy(_) => vec![
            Button::new(Outlined, t("Continue the copy"), dismiss),
            Button::new(Filled, t("Copy in multi-thread"), |app, _, _| {
                let (_, n) = parallel_threads(app);
                if let Some(Dialog::ConfirmParallelCopy(id)) = app.dialog.take() {
                    if let Some(op) = running(id) {
                        ops::switch_to_parallel(&op, n);
                    }
                }
            }),
        ],
        Dialog::ConfirmCopyZip(_) => vec![
            Button::new(Outlined, t("Continue the copy"), dismiss),
            Button::new(Filled, t("Copy as ZIP"), |app, _, _| {
                if let Some(Dialog::ConfirmCopyZip(id)) = app.dialog.take() {
                    if let Some(op) = running(id) {
                        ops::switch_to_zip(&op);
                    }
                }
            }),
        ],
        Dialog::Update => update_buttons(),
    }
}

/// Escape, click outside, or the button that changes nothing.
fn dismiss(app: &mut Shell, _: &mut Window, cx: &mut Context<Shell>) {
    if matches!(app.dialog, Some(Dialog::Update)) {
        if matches!(updater::state(), updater::State::Downloading { .. } | updater::State::Ready { .. }) {
            return; // can't be closed while installing
        }
        updater::dismiss();
    }
    match app.dialog.take() {
        Some(Dialog::Properties(ps)) => ps.cancel.store(true, Ordering::Relaxed),
        Some(Dialog::Compress) => app.compress_ui = None,
        Some(Dialog::UnsavedEdit { doc, quit }) => {
            // Back to the edited file.
            let path = doc.path.clone();
            app.editor = Some(*doc);
            if !quit && app.tab_mut().select_paths(std::slice::from_ref(&path)) {
                app.update_preview();
            }
        }
        _ => {}
    }
    cx.notify();
}

fn quit(app: &mut Shell, cx: &mut Context<Shell>) {
    app.quitting = true;
    app.close_window(cx);
}

fn save_edit(app: &mut Shell, _: &mut Window, cx: &mut Context<Shell>) {
    let Some(Dialog::UnsavedEdit { mut doc, quit: quitting }) = app.dialog.take() else { return };
    // The user asked for their version: written even if the file changed on
    // disk meanwhile.
    match crate::textedit::save(&mut doc, true) {
        Ok(note) => {
            if let Some(n) = note {
                app.toast(n);
                crate::events::request_repaint();
            }
            if quitting {
                quit(app, cx);
            }
        }
        Err(e) => {
            let message = match e {
                crate::textedit::SaveError::Io(m) => m,
                crate::textedit::SaveError::Changed => String::new(),
            };
            // Keep the text: back in the editor.
            app.editor = Some(*doc);
            app.error(t("Save"), message);
        }
    }
}

// ---------------------------------------------------------------------------
// Update

/// Release notes are Markdown: show them as readable plain text.
fn plain_notes(md: &str) -> String {
    md.lines()
        .map(|l| {
            let l = l.trim_end();
            let l = l.trim_start_matches('#').trim_start();
            let l = if let Some(rest) = l.strip_prefix("- ").or_else(|| l.strip_prefix("* ")) { format!("•  {rest}") } else { l.to_string() };
            l.replace("**", "").replace('`', "")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The app can replace itself by this release.
fn installable(release: &updater::Release) -> bool {
    updater::can_install() && release.exe_url.is_some() && release.sha_url.is_some()
}

/// Check status, new version with its notes, download progress.
fn update(scroll: &ScrollHandle) -> Div {
    use updater::State;
    let p = pal();
    let col = div().flex().flex_col();
    match updater::state() {
        State::Idle | State::Checking { .. } => {
            div().flex().items_center().gap(u(8.0)).child(widgets::spinner("checking", 18.0)).child(para(t("Checking for updates...")))
        }
        State::UpToDate => para(format!("{} ({})", t("You have the latest version."), updater::current_version())),
        State::Error(e) => div().text_color(p.error).child(e),
        State::Available { release, .. } => {
            let mut head = format!("{} {} · {} {}", t("Version"), release.version, t("current version"), updater::current_version());
            if release.prerelease {
                head.push_str(&format!(" · {}", t("pre-release")));
            }
            let remark = if !updater::can_install() {
                Some(t("Automatic installation is only available on Windows."))
            } else if !installable(&release) {
                Some(t("This release has no exe with a checksum: download it from GitHub."))
            } else if !ops::active().is_empty() {
                Some(t("Wait for the file transfers to finish before updating."))
            } else {
                None
            };
            let notes = (!release.notes.trim().is_empty()).then(|| {
                let text = div().text_size(u(12.5)).text_color(p.on_surface).child(plain_notes(&release.notes));
                div().mt(u(8.0)).mb(u(6.0)).p(u(10.0)).rounded(u(10.0)).bg(p.surface_lowest).child(scroll_list("notes", scroll, 240.0, text))
            });
            col.gap(u(6.0))
                .child(div().text_size(u(15.0)).font_weight(SEMIBOLD).child(release.name))
                .child(para(head))
                .children(notes)
                .children(remark.map(note))
        }
        State::Downloading { release, done, total } => col
            .gap(u(6.0))
            .child(div().child(format!("{} {}…", t("Downloading version"), release.version)))
            .child(div().pt(u(8.0)).pb(u(4.0)).child(widgets::progress_bar("download", (total > 0).then_some(done as f32 / total as f32), 6.0, p.primary, p.surface_highest)))
            .child(note(format!("{} / {}", util::format_size(done), util::format_size(total)))),
        State::Ready { version, .. } => div().child(format!("{} {}…", t("Restarting with version"), version)),
    }
}

fn update_buttons() -> Vec<Button> {
    use updater::State;
    use Variant::{Filled, Outlined, Text};
    match updater::state() {
        State::Idle | State::Checking { .. } => vec![Button::new(Outlined, t("Close"), dismiss)],
        State::UpToDate => vec![Button::default(t("OK"), dismiss)],
        State::Error(_) => vec![Button::new(Outlined, t("Close"), dismiss), Button::new(Filled, t("Retry"), |app, _, cx| app.run(Cmd::CheckUpdates, cx))],
        State::Available { release, .. } => {
            let mut v = vec![Button {
                left: true,
                ..Button::new(Text, t("Skip this version"), |app, window, cx| {
                    if let State::Available { release, .. } = updater::state() {
                        app.s.update_skipped = release.version;
                        app.mark_settings_dirty();
                        crate::events::request_repaint();
                    }
                    dismiss(app, window, cx);
                })
            }];
            let later = Button::new(Outlined, t("Later"), dismiss);
            if installable(&release) {
                v.push(Button::new(Text, t("Open on GitHub"), open_release));
                v.push(later);
                v.push(Button {
                    enabled: ops::active().is_empty(),
                    ..Button::new(Filled, t("Install and restart"), |_, _, _| {
                        if let State::Available { release, .. } = updater::state() {
                            updater::install(release);
                        }
                    })
                });
            } else {
                v.push(later);
                v.push(Button::new(Filled, t("Open on GitHub"), open_release));
            }
            v
        }
        State::Downloading { .. } | State::Ready { .. } => Vec::new(),
    }
}

fn open_release(_: &mut Shell, _: &mut Window, _: &mut Context<Shell>) {
    if let updater::State::Available { release, .. } = updater::state() {
        let _ = crate::platform::open_path(std::path::Path::new(&release.page_url));
    }
}

// ---------------------------------------------------------------------------
// Properties

fn kv(k: &'static str, v: impl Into<SharedString>) -> Option<Div> {
    let p = pal();
    let v = v.into();
    if v.is_empty() {
        return None;
    }
    Some(
        div()
            .flex()
            .items_start()
            .gap(u(8.0))
            .child(div().flex_none().w(u(130.0)).text_center().text_color(p.on_surface_variant).child(k))
            .child(div().flex_1().min_w_0().line_clamp(4).text_ellipsis().child(v)),
    )
}

fn properties(ps: &PropsState, accessed: &mut Option<(u64, Arc<Mutex<Option<i64>>>)>) -> Div {
    let p = pal();
    let (name, big_icon) = match &ps.entry {
        Some(e) => (e.name.to_string(), icons::entry_icon(e, 48.0, &p, 1.0)),
        None => (format!("{} {}", ps.paths.len(), t("items")), icon(icons::ICON_FOLDER_COPY, 40.0, p.folder).size(u(48.0)).into_any_element()),
    };
    let sep = || div().py(u(4.0)).child(widgets::hsep());
    let mut out = div()
        .flex()
        .flex_col()
        .gap(u(10.0))
        .pb(u(4.0))
        .child(
            div().pb(u(6.0)).flex().items_center().gap(u(16.0)).child(big_icon).child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(u(6.0))
                    .child(div().text_size(u(16.0)).font_weight(SEMIBOLD).line_clamp(3).text_ellipsis().child(name))
                    .child(para(t("Properties"))),
            ),
        )
        .child(sep());
    if let Some(e) = &ps.entry {
        let location = e
            .extra
            .as_ref()
            .map(|x| x.location.clone())
            .or_else(|| e.path.parent().map(|x| x.to_string_lossy().into_owned()))
            .unwrap_or_default();
        out = out.children(kv(t("Type"), e.type_name().to_string())).children(kv(t("Location"), location));
    }
    let calc = if ps.done { String::new() } else { format!(" — {}", t("Calculating...")) };
    out = out.children(kv(t("Size"), format!("{}{}", util::format_size_exact(ps.size), calc)));
    if ps.files + ps.dirs > 0 || ps.entry.as_ref().is_some_and(|e| e.is_dir) {
        let text = format!("{} {}, {} {}", util::format_count(ps.files), t("Files"), util::format_count(ps.dirs), t("Folders"));
        out = out.children(kv(t("Contains"), text));
    }
    if let Some((w, h)) = ps.dims {
        out = out.children(kv(t("Dimensions"), format!("{w} × {h}")));
    }
    let Some(e) = &ps.entry else { return out };
    out = out.child(sep());
    if let Some(x) = e.extra.as_ref().filter(|x| x.deleted > 0) {
        out = out.children(kv(t("Date deleted"), util::format_date_long(x.deleted)));
    }
    if accessed.as_ref().is_none_or(|(id, _)| *id != ps.id) {
        let cell = Arc::new(Mutex::new(None));
        *accessed = Some((ps.id, cell.clone()));
        let path = e.path.clone();
        std::thread::spawn(move || {
            if let Ok(at) = std::fs::metadata(&path).and_then(|m| m.accessed()) {
                *cell.lock() = Some(util::system_time_to_unix(at));
                crate::events::request_repaint();
            }
        });
    }
    let accessed = accessed.as_ref().and_then(|(_, c)| *c.lock());
    let attrs: Vec<&str> = [
        (e.attrs & crate::model::ATTR_READONLY != 0, "Read-only"),
        (e.is_hidden(), "Hidden"),
        (e.is_system(), "System"),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .map(|(_, s)| t(s))
    .collect();
    out.children(kv(t("Created"), util::format_date_long(e.created)))
        .children(kv(t("Modified"), util::format_date_long(e.modified)))
        .children(accessed.and_then(|a| kv(t("Accessed"), util::format_date_long(a))))
        .children(kv(t("Attributes"), attrs.join(", ")))
}

// ---------------------------------------------------------------------------
// Keyboard shortcuts

/// Keys (as on Windows, see [`widgets::shortcut`]), and what they do.
const SHORTCUTS: &[(&str, &[&str])] = &[
    ("Ctrl+T / Ctrl+W", &["New tab", "Close tab"]),
    ("Ctrl+Tab", &["Next tab"]),
    ("Ctrl+N", &["Open in new window"]),
    ("Alt+← / Alt+→ / Alt+↑", &["Back", "Forward", "Up"]),
    ("Backspace", &["Back"]),
    ("F5", &["Refresh"]),
    ("Ctrl+L, Alt+D, F4", &["Address bar"]),
    ("Ctrl+F, F3", &["Find in this folder"]),
    ("Ctrl+K, Ctrl+P", &["Quick search"]),
    ("Ctrl+Shift+P", &["Commands"]),
    ("Ctrl+Shift+N", &["New folder"]),
    ("F2", &["Rename"]),
    ("Del / Shift+Del", &["Delete", "Delete permanently"]),
    ("Ctrl+C / Ctrl+X / Ctrl+V", &["Copy", "Cut", "Paste"]),
    ("Ctrl+Shift+C", &["Copy as path"]),
    ("Ctrl+Z", &["Undo"]),
    ("Ctrl+A", &["Select all"]),
    ("Alt+Enter", &["Properties"]),
    ("Alt+P / Alt+Shift+P", &["Preview pane", "Details pane"]),
    ("Ctrl+Shift+1…8", &["View"]),
    ("Ctrl+Wheel", &["View"]),
];

/// The same on a Mac, where some keys differ (see `Shell::on_key`).
const MAC_SHORTCUTS: &[(&str, &[&str])] = &[
    ("⌘T / ⌘W", &["New tab", "Close tab"]),
    ("⌃⇥", &["Next tab"]),
    ("⌘N", &["Open in new window"]),
    ("⌘[ / ⌘] / ⌘↑", &["Back", "Forward", "Up"]),
    ("⌫", &["Back"]),
    ("↩, ⌘↓", &["Open"]),
    ("⌘R", &["Refresh"]),
    ("⌘L", &["Address bar"]),
    ("⌘F", &["Find in this folder"]),
    ("⌘K, ⌘P", &["Quick search"]),
    ("⇧⌘P", &["Commands"]),
    ("⇧⌘N", &["New folder"]),
    ("F2", &["Rename"]),
    ("⌘⌫ / ⌥⌘⌫", &["Delete", "Delete permanently"]),
    ("⌘C / ⌘X / ⌘V", &["Copy", "Cut", "Paste"]),
    ("⇧⌘C", &["Copy as path"]),
    ("⌘Z", &["Undo"]),
    ("⌘A", &["Select all"]),
    ("⌘I, ⌥↩", &["Properties"]),
    ("⌥P / ⌥⇧P", &["Preview pane", "Details pane"]),
    ("⌘1…8", &["View"]),
    ("⌘,", &["Options"]),
];

fn shortcuts() -> Div {
    let p = pal();
    let rows = if cfg!(target_os = "macos") { MAC_SHORTCUTS } else { SHORTCUTS };
    let line = || div().h(u(18.0)).flex().items_center().whitespace_nowrap();
    div()
        .flex()
        .gap(u(24.0))
        .child(
            div().flex_none().flex().flex_col().gap(u(6.0)).text_size(u(12.5)).font_weight(SEMIBOLD).text_color(p.primary).children(rows.iter().map(|(k, _)| line().child(*k))),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(u(6.0))
                .children(rows.iter().map(|(_, what)| line().child(widgets::elided(what.iter().map(|w| t(w)).collect::<Vec<_>>().join(" / "))))),
        )
}

// ---------------------------------------------------------------------------
// File conflict

/// Stops of the Tab key: the three choices, the switch, Cancel.
const CONFLICT_STOPS: usize = 5;

fn conflict(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> Option<AnyElement> {
    let c = app.conflict.as_ref()?;
    let p = app.pal;
    let chosen = app.ui_dialogs.chosen.filter(|_| app.dialog.is_none());
    let name = util::file_name_of(&c.req.dst);
    let dir = c.req.dst.parent().map(util::file_name_of).unwrap_or_default();
    let detail = |size, date| format!("{} · {}", util::format_size(size), util::format_date(date));
    let options = [
        (icons::ICON_SWAP_HORIZ, t("Replace"), detail(c.req.src_size, c.req.src_modified)),
        (icons::ICON_BLOCK, t("Skip"), detail(c.req.dst_size, c.req.dst_modified)),
        (icons::ICON_FILE_COPY, t("Keep both"), name.clone()),
    ];
    let stop = |i: usize| {
        move |app: &mut Shell, _: &ClickEvent, _: &mut Window, cx: &mut Context<Shell>| {
            press_conflict(app, i);
            cx.notify();
        }
    };
    let ring = |d: Stateful<Div>, i: usize| if chosen == Some(i) { d.shadow(focus_ring(p.surface_container)) } else { d };
    let mut list = div().flex().flex_col().gap(u(12.0));
    for (i, (ic, label, detail)) in options.into_iter().enumerate() {
        let row = div()
            .id(("conflict", i))
            .h(u(56.0))
            .px(u(15.0))
            .flex()
            .items_center()
            .gap(u(15.0))
            .rounded(u(14.0))
            .bg(p.surface_high)
            .hover(move |s| s.bg(p.secondary_container))
            .child(icon(ic, 22.0, p.primary))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(u(13.5)).font_weight(SEMIBOLD).pb(u(3.0)).child(label))
                    .child(widgets::elided(detail).text_size(u(11.5)).text_color(p.on_surface_variant)),
            )
            .on_click(cx.listener(stop(i)));
        list = list.child(ring(row, i));
    }
    let all = div()
        .id("conflict-all")
        .mt(u(18.0))
        .flex()
        .items_center()
        .gap(u(8.0))
        .child(ring(widgets::switch("switch", c.apply_all), 3))
        .child(t("Do this for all conflicts"))
        .on_click(cx.listener(stop(3)));
    let cancel = ring(widgets::outlined_button("conflict-cancel", t("Cancel")), 4).on_click(cx.listener(stop(4)));
    let has_keys = app.dialog.is_none();
    let focus = dialog_focus(app, cx);
    let max = window.viewport_size().width - u(72.0);
    let body = div()
        .flex()
        .flex_col()
        .w(u(480.0).min(max))
        .child(title(Some(icons::ICON_FILE_COPY), t("Replace or Skip Files")))
        .child(para(format!("{} \"{name}\" ({dir})", t("The destination already has a file named"))).pb(u(18.0)))
        .child(list)
        .child(all)
        .child(div().pt(u(22.0)).flex().justify_end().child(cancel));
    let body = frame(body);
    Some(backdrop().child(if has_keys { with_keys(body, &focus, cx) } else { body }).into_any_element())
}

fn press_conflict(app: &mut Shell, i: usize) {
    app.ui_dialogs.chosen = None;
    match i {
        0 => app.reply_conflict(ConflictChoice::Replace),
        1 => app.reply_conflict(ConflictChoice::Skip),
        2 => app.reply_conflict(ConflictChoice::KeepBoth),
        3 => {
            if let Some(c) = &mut app.conflict {
                c.apply_all = !c.apply_all;
            }
        }
        _ => app.reply_conflict(ConflictChoice::Cancel),
    }
}

// ---------------------------------------------------------------------------
// Keyboard

/// Keyboard while a dialog is open. Returns whether the key was used.
pub fn on_key(app: &mut Shell, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Shell>) -> bool {
    if app.dialog.is_none() && app.conflict.is_none() {
        return false;
    }
    let m = ev.keystroke.modifiers;
    let plain = !m.control && !m.alt && !m.platform;
    let key = ev.keystroke.key.as_str();
    // The keys go to a button, not to a text field.
    let on_buttons = app.ui_dialogs.focus.as_ref().is_some_and(|f| f.is_focused(window));
    if app.dialog.is_none() {
        return match key {
            "down" | "up" if plain => next_stop(app, key == "up", window, cx),
            "enter" | "space" if plain => {
                if let Some(i) = app.ui_dialogs.chosen.filter(|_| !ev.is_held) {
                    press_conflict(app, i);
                    if i == 3 {
                        app.ui_dialogs.chosen = Some(3);
                    }
                }
                true
            }
            _ => false,
        };
    }
    let list = buttons(app);
    match key {
        "escape" if plain => {
            dismiss(app, window, cx);
            true
        }
        "enter" | "space" if plain && (key == "enter" || on_buttons) => {
            // A key kept down since before the dialog opened answers nothing.
            if ev.is_held {
                return !list.is_empty();
            }
            let chosen = app.ui_dialogs.chosen.filter(|_| on_buttons);
            let b = match chosen {
                Some(i) => list.get(i),
                None if key == "enter" => list.iter().find(|b| b.enter),
                None => None,
            };
            if let Some(b) = b {
                (b.action)(app, window, cx);
            } else if key == "enter" && matches!(app.dialog, Some(Dialog::EditFavorite(_))) {
                dismiss(app, window, cx);
            }
            true
        }
        "c" if m.secondary(cx) && !m.alt && !m.shift => {
            // The text of an error, to paste it elsewhere.
            if let Some(Dialog::Error { title, message }) = &app.dialog {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(format!("{title}\n{message}")));
                return true;
            }
            false
        }
        _ => false,
    }
}

fn step(cur: Option<usize>, n: usize, back: bool) -> usize {
    match (cur, back) {
        (None, false) => 0,
        (None, true) => n - 1,
        (Some(c), false) => (c + 1) % n,
        (Some(c), true) => (c + n - 1) % n,
    }
}

/// Tab: from the fields of the dialog (if any) to its buttons, and around.
/// Returns whether there is somewhere to go.
fn next_stop(app: &mut Shell, back: bool, window: &mut Window, cx: &mut Context<Shell>) -> bool {
    let buttons = if app.dialog.is_some() { buttons(app).len() } else { CONFLICT_STOPS };
    if buttons == 0 {
        return false;
    }
    let focus = dialog_focus(app, cx);
    let ui = &mut app.ui_dialogs;
    let fields = ui.compress.as_ref().map_or(0, |f| f.all().len());
    let field = ui.compress.as_ref().and_then(|f| f.all().iter().position(|f| f.is_focused(window, cx)));
    let next = step(field.or(ui.chosen.map(|c| c + fields)), fields + buttons, back);
    match &ui.compress {
        Some(f) if next < fields => {
            ui.chosen = None;
            let field = f.all()[next];
            field.focus(window, cx);
            field.select_all(window, cx);
        }
        _ => {
            ui.chosen = Some(next - fields);
            focus.focus(window, cx);
        }
    }
    true
}

// ---------------------------------------------------------------------------
// Progress cards

fn fmt_duration(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    if s >= 3600 {
        format!("{} h {:02} min", s / 3600, (s % 3600) / 60)
    } else if s >= 60 {
        format!("{} min {:02} s", s / 60, s % 60)
    } else {
        format!("{s} s")
    }
}

/// Snapshot of an operation for one frame (the lock is not held while drawing).
struct OpView {
    id: u64,
    kind: OpKind,
    title: String,
    current: String,
    frac: Option<f32>,
    cur_frac: Option<f32>,
    scanning: bool,
    waiting: bool,
    verifying: bool,
    external: bool,
    finished: bool,
    paused: bool,
    elapsed: Duration,
    done_b: u64,
    total_b: u64,
    done_items: u64,
    total_items: u64,
    speed: f64,
    skipped: u64,
    verified: u64,
    files: Vec<ops::FileRec>,
    /// First failures (the list shows 200) and their total number.
    failed: Vec<(PathBuf, PathBuf, String)>,
    failed_n: usize,
    dest_external: bool,
    /// Parallel copy: configured threads and files being copied now.
    parallel: usize,
    active: usize,
    /// A plain copy (known sources and destination): "Copy as ZIP" possible.
    can_zip: bool,
    /// Pre-scan: duration and what it found so far.
    scan_secs: f64,
    scan_items: u64,
    scan_bytes: u64,
}

impl OpView {
    fn new(op: &OpHandle, details: &HashSet<u64>) -> OpView {
        let s = op.lock();
        let frac = if s.total_bytes > 0 {
            Some((s.done_bytes as f32 / s.total_bytes as f32).min(1.0))
        } else if s.total_items > 0 && !s.scanning && !matches!(s.kind, OpKind::Copy | OpKind::Move) {
            Some(s.done_items as f32 / s.total_items as f32)
        } else {
            None
        };
        OpView {
            id: s.id,
            kind: s.kind,
            title: s.title.clone(),
            current: s.current.clone(),
            frac,
            cur_frac: (s.cur_size > 0).then(|| (s.cur_done as f32 / s.cur_size as f32).min(1.0)),
            scanning: s.scanning,
            waiting: s.waiting,
            verifying: s.verifying,
            external: s.external,
            finished: s.finished,
            paused: s.paused.load(Ordering::Relaxed),
            elapsed: s.started.elapsed(),
            done_b: s.done_bytes,
            total_b: s.total_bytes,
            done_items: s.done_items,
            total_items: s.total_items,
            speed: s.speed(),
            skipped: s.skipped,
            verified: s.verified,
            files: if details.contains(&s.id) { s.files.iter().rev().take(300).cloned().collect() } else { Vec::new() },
            failed: s.failed.iter().take(200).cloned().collect(),
            failed_n: s.failed.len(),
            dest_external: s.dest_external,
            parallel: s.parallel.max(s.want_parallel),
            active: s.active,
            can_zip: !s.srcs.is_empty() && s.dest.is_some(),
            scan_secs: s.scan_since.map_or(0.0, |t| t.elapsed().as_secs_f64()),
            scan_items: s.scan_items,
            scan_bytes: s.scan_bytes,
        }
    }

    fn transfer(&self) -> bool {
        matches!(self.kind, OpKind::Copy | OpKind::Move)
    }

    /// Seconds left at the current speed.
    fn remaining(&self) -> f64 {
        if self.speed > 0.0 {
            self.total_b.saturating_sub(self.done_b) as f64 / self.speed
        } else {
            0.0
        }
    }

    /// Line under the main bar.
    fn status(&self) -> String {
        if self.external {
            t("Windows is handling this transfer").to_string()
        } else if self.waiting {
            t("Waiting in queue…").to_string()
        } else if self.scanning && self.scan_items > 0 {
            format!("{} {} {} · {}", t("Preparing..."), util::format_count(self.scan_items), t("items found"), util::format_size(self.scan_bytes))
        } else if self.scanning {
            t("Preparing...").to_string()
        } else if self.total_b > 0 {
            let pct = (self.frac.unwrap_or(0.0) * 100.0).round();
            let sizes = format!("{} / {}", util::format_size(self.done_b), util::format_size(self.total_b));
            if self.paused {
                format!("{} · {pct}% · {sizes}", t("Paused"))
            } else {
                format!("{pct}% · {sizes} · {}/s · {} {}", util::format_size(self.speed as u64), fmt_duration(self.remaining()), t("remaining"))
            }
        } else {
            self.current.clone()
        }
    }

    /// Offers of the card while files are copied: one ZIP, multi-thread.
    fn offers(&self) -> (bool, bool) {
        if self.kind != OpKind::Copy {
            return (false, false);
        }
        let secs = self.elapsed.as_secs();
        // Many files to a USB / network destination: one ZIP is much faster.
        let zip = self.can_zip && self.dest_external && self.total_items > 1000 && self.remaining() > 120.0 && secs >= 3;
        // Slow copy: copying several files at once is often faster.
        let mt = self.parallel <= 1 && self.remaining() > 180.0 && secs >= 5 && self.total_items.saturating_sub(self.done_items) >= 2;
        (zip, mt)
    }
}

/// Transfer cards (bottom-right): pause / resume, skip the current file,
/// cancel, per-file progress, speed, file list with status, and "Retry" for
/// failed files at the end.
pub fn progress(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> Option<AnyElement> {
    let ops = ops::active();
    if ops.is_empty() {
        app.ui_dialogs.details.clear();
        app.ui_dialogs.lists.clear();
        return None;
    }
    let size = window.viewport_size();
    let width = u(432.0).min(size.width - u(40.0));
    let mut cards = div().flex().flex_col().gap(u(14.0));
    let mut any = false;
    for op in ops {
        let v = OpView::new(&op, &app.ui_dialogs.details);
        // Quick operations don't flash a card.
        if v.elapsed.as_millis() < 400 && !v.finished {
            continue;
        }
        any = true;
        cards = cards.child(op_card(app, &op, &v, cx).w(width));
    }
    any.then(|| {
        // The margin leaves room for the shadows.
        div()
            .id("operations")
            .absolute()
            .right_0()
            .bottom_0()
            .max_h(size.height - u(crate::ui::titlebar::HEIGHT))
            .overflow_y_scroll()
            .child(div().flex_none().pt(u(40.0)).pl(u(40.0)).pr(u(20.0)).pb(u(58.0)).child(cards))
            .into_any_element()
    })
}

/// Hint and "Copy as ZIP" / "Multi-thread" buttons on a slow copy's card.
/// `scanning`: nothing copied yet (pre-scan), for the tooltip.
fn offer_row(id: u64, hint: &'static str, zip: bool, mt: bool, scanning: bool, cx: &mut Context<Shell>) -> Div {
    let p = pal();
    let zip_tip = if scanning {
        t("Stops this copy before it starts copying and writes everything as a single ZIP file to the destination: much faster for thousands of small files.")
    } else {
        t("Stops this copy, removes what it already copied, and writes everything as a single ZIP file to the destination: much faster for thousands of small files.")
    };
    let ask = |dialog: fn(u64) -> Dialog| {
        move |app: &mut Shell, _: &ClickEvent, _: &mut Window, cx: &mut Context<Shell>| {
            app.dialog = Some(dialog(id));
            cx.notify();
        }
    };
    let button = |id: &'static str, i, label: &'static str, tip: &'static str| widgets::pill_button(id, Some(i), label, false, true, Variant::Tonal).tip(tip);
    div()
        .pt(u(12.0))
        .flex()
        .items_center()
        .gap(u(6.0))
        .child(div().flex_1().min_w_0().line_clamp(2).text_ellipsis().text_size(u(11.5)).text_color(p.on_surface_variant).child(hint))
        .when(mt, |d| {
            d.child(
                button("offer-threads", icons::ICON_SPEED, t("Multi-thread"), t("Copies the remaining files several at a time (this copy only)."))
                    .on_click(cx.listener(ask(Dialog::ConfirmParallelCopy))),
            )
        })
        .when(zip, |d| d.child(button("offer-zip", icons::ICON_FOLDER_ZIP, t("Copy as ZIP"), zip_tip).on_click(cx.listener(ask(Dialog::ConfirmCopyZip)))))
}

/// "…" menu: force "Copy as ZIP" or multi-thread for this copy at any time.
fn more_menu(id: u64) -> Vec<Entry> {
    let Some(op) = running(id) else { return Vec::new() };
    let parallel = {
        let s = op.lock();
        s.parallel.max(s.want_parallel)
    };
    let ask = |i: Icon, label: &'static str, dialog: fn(u64) -> Dialog| Entry::act(Mark::Icon(i), label, None, true, move |app, _, _| app.dialog = Some(dialog(id)));
    vec![
        ask(icons::ICON_FOLDER_ZIP, t("Copy as ZIP"), Dialog::ConfirmCopyZip),
        if parallel > 1 {
            // Already parallel: show how many files at once.
            let label = format!("{} ({parallel} {})", t("Multi-thread"), t("files at the same time"));
            Entry::act(Mark::Icon(icons::ICON_SPEED), label, None, false, |_, _, _| {})
        } else {
            ask(icons::ICON_SPEED, t("Copy in multi-thread"), Dialog::ConfirmParallelCopy)
        },
    ]
}

fn op_card(app: &mut Shell, op: &OpHandle, v: &OpView, cx: &mut Context<Shell>) -> Stateful<Div> {
    let p = app.pal;
    let with_errors = v.finished && !v.failed.is_empty();
    let list = app.ui_dialogs.lists.entry(v.id).or_default().clone();
    let card = div()
        .id(("operation", v.id))
        .occlude()
        .flex_none()
        .p(u(16.0))
        .rounded(u(16.0))
        .bg(p.surface_high)
        .shadow(vec![BoxShadow { color: p.shadow, offset: gpui_kit::point(px(0.0), u(6.0)), blur_radius: u(24.0), spread_radius: px(0.0), inset: false }])
        .flex()
        .flex_col()
        .child(card_header(app, op, v, with_errors, cx));
    if with_errors {
        return card.child(card_errors(op, v, &list, cx));
    }
    let bar = if v.paused { p.outline } else { p.primary };
    let small = |text: String| widgets::elided(text).text_size(u(11.5)).text_color(p.on_surface_variant);
    let running = v.transfer() && !v.external && !v.scanning && !v.waiting && !v.current.is_empty();
    card.child(widgets::progress_bar("all", if v.waiting || v.external { None } else { v.frac }, 6.0, bar, p.surface_highest))
        .child(small(v.status()).pt(u(10.0)))
        // The pre-scan itself is long (many files): offer "Copy as ZIP" already.
        .when(v.kind == OpKind::Copy && v.can_zip && v.scanning && !v.waiting && !v.external && v.scan_secs >= 30.0, |d| {
            d.child(offer_row(v.id, t("Long analysis, many files:"), true, false, true, cx))
        })
        .when(running, |d| d.child(current_file(v, bar, cx)))
        .when(app.ui_dialogs.details.contains(&v.id) && v.transfer() && !v.external, |d| d.child(card_files(v, &list)))
}

/// Icon, title, and the buttons of the operation.
fn card_header(app: &Shell, op: &OpHandle, v: &OpView, with_errors: bool, cx: &mut Context<Shell>) -> Div {
    let p = app.pal;
    let (ic, color) = match v.kind {
        _ if with_errors => (icons::ICON_ERROR, p.error),
        OpKind::Copy => (icons::ICON_FILE_COPY, p.primary),
        OpKind::Move => (icons::ICON_DRIVE_FILE_MOVE, p.primary),
        OpKind::Delete | OpKind::Purge | OpKind::Recycle => (icons::ICON_DELETE, p.primary),
        OpKind::Restore => (icons::ICON_RESTORE_FROM_TRASH, p.primary),
        OpKind::Compress => (icons::ICON_FOLDER_ZIP, p.primary),
    };
    let title = if with_errors { t("Finished with errors").to_string() } else { v.title.clone() };
    let (id, transfer, detailed) = (v.id, v.transfer() && !v.external, app.ui_dialogs.details.contains(&v.id));
    let button = |id: &'static str, i, tip: &str, enabled, active| widgets::icon_button_sized(id, i, 28.0, 18.0, tip, enabled, active);
    // Buttons act on the operation itself.
    let on = |f: fn(&mut ops::OpState)| {
        let op = op.clone();
        move |_: &mut Shell, _: &ClickEvent, _: &mut Window, cx: &mut Context<Shell>| {
            f(&mut op.lock());
            crate::events::request_repaint();
            cx.notify();
        }
    };
    let mut row = div()
        .flex_none()
        .pb(u(12.0))
        .flex()
        .items_center()
        .gap(u(2.0))
        .child(icon(ic, 20.0, color))
        .child(widgets::elided(title).flex_1().pl(u(6.0)).pr(u(6.0)).text_size(u(13.0)).font_weight(SEMIBOLD));
    if v.kind == OpKind::Copy && v.can_zip && !v.external && !v.finished {
        let at = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let place = at.clone();
        row = row.child(
            button("more", icons::ICON_MORE_HORIZ, if app.menu.is_none() { t("More options") } else { "" }, true, false)
                .relative()
                .child(canvas(move |b, _, _| place.set(b), |_, _, _, _| {}).absolute().inset_0())
                .on_click(cx.listener(move |app, _, _, cx| {
                    let b = at.get();
                    menu::open(app, gpui_kit::point(b.left(), b.bottom() + u(4.0)), 330.0, move |_, _| more_menu(id));
                    cx.notify();
                })),
        );
    }
    if transfer && !with_errors {
        let i = if detailed { icons::ICON_EXPAND_LESS } else { icons::ICON_EXPAND_MORE };
        row = row.child(button("details", i, t("Details"), true, detailed).on_click(cx.listener(move |app, _, _, cx| {
            let d = &mut app.ui_dialogs.details;
            if !d.remove(&id) {
                d.insert(id);
            }
            cx.notify();
        })));
    }
    if transfer && !v.finished {
        // Two buttons: the tooltip follows.
        let (name, i, tip) = if v.paused { ("resume", icons::ICON_PLAY_ARROW, t("Resume")) } else { ("pause", icons::ICON_PAUSE, t("Pause")) };
        let pause = on(|s| s.paused.store(!s.paused.load(Ordering::Relaxed), Ordering::Relaxed));
        row = row.child(button(name, i, tip, true, v.paused).on_click(cx.listener(pause)));
        let can_skip = !v.scanning && !v.waiting;
        let skip = button("skip", icons::ICON_SKIP_NEXT, t("Skip current file"), can_skip, false);
        row = row.child(if can_skip { skip.on_click(cx.listener(on(|s| s.skip.store(true, Ordering::Relaxed)))) } else { skip });
    }
    if v.finished {
        row = row.child(button("close", icons::ICON_CLOSE, t("Close"), true, false).on_click(cx.listener(on(|s| s.dismissed = true))));
    } else if !v.external {
        let cancel = on(|s| {
            s.paused.store(false, Ordering::Relaxed);
            s.cancel.store(true, Ordering::Relaxed);
        });
        row = row.child(button("cancel", icons::ICON_CLOSE, t("Cancel"), true, false).on_click(cx.listener(cancel)));
    }
    row
}

/// Name of the file being copied, with its own bar, counters and offers.
fn current_file(v: &OpView, bar: Hsla, cx: &mut Context<Shell>) -> Div {
    let p = pal();
    let label = if v.parallel > 1 && v.active > 1 {
        format!("{} · {} {}", v.current, v.active, t("files at the same time"))
    } else if v.verifying {
        format!("{} {}", t("Verifying"), v.current)
    } else {
        v.current.clone()
    };
    let mut parts = vec![format!("{} / {} {}", util::format_count(v.done_items), util::format_count(v.total_items), t("items"))];
    if v.verified > 0 {
        parts.push(format!("{} {}", v.verified, t("verified")));
    }
    if v.skipped > 0 {
        parts.push(format!("{} {}", v.skipped, t("skipped")));
    }
    if v.failed_n > 0 {
        parts.push(format!("{} {}", v.failed_n, t("failed")));
    }
    parts.push(fmt_duration(v.elapsed.as_secs_f64()));
    let color = if v.verifying { p.tertiary } else { bar };
    let (zip, mt) = v.offers();
    div()
        .pt(u(12.0))
        .flex()
        .flex_col()
        .child(widgets::elided(label).text_size(u(12.0)).pb(u(9.0)))
        // Per-file bar (meaningless with several files at once).
        .when(v.parallel <= 1, |d| {
            d.child(div().pb(u(9.0)).child(widgets::progress_bar("file", if v.verifying { None } else { v.cur_frac }, 3.0, color, p.surface_highest)))
        })
        .child(div().text_size(u(11.0)).text_color(p.on_surface_variant).child(parts.join(" · ")))
        .when(zip || mt, |d| {
            let hint = if zip { t("Many small files to a slow device:") } else { t("Slow copy:") };
            d.child(offer_row(v.id, hint, zip, mt, false, cx))
        })
}

/// Recent files with their status (newest first).
fn card_files(v: &OpView, scroll: &ScrollHandle) -> Div {
    let p = pal();
    let mut list = div().flex().flex_col();
    for (i, f) in v.files.iter().enumerate() {
        let (ic, color, tip) = match f.status {
            FileStatus::Copied => (icons::ICON_CHECK, p.primary, t("Copied")),
            FileStatus::Verified => (icons::ICON_VERIFIED, p.tertiary, t("Verified")),
            FileStatus::Skipped => (icons::ICON_SKIP_NEXT, p.on_surface_variant, t("Skipped")),
            FileStatus::Failed => (icons::ICON_ERROR, p.error, t("Failed")),
        };
        let size = if f.size > 0 { util::format_size(f.size) } else { String::new() };
        list = list.child(
            div()
                .id(("file", i))
                .h(u(28.0))
                .flex()
                .items_center()
                .gap(u(7.0))
                .tip(tip)
                .child(icon(ic, 16.0, color))
                .child(widgets::elided(f.name.clone()).flex_1().text_size(u(12.0)))
                .child(div().flex_none().text_size(u(11.5)).text_color(p.on_surface_variant).child(size)),
        );
    }
    div()
        .pt(u(12.0))
        .flex()
        .flex_col()
        .child(widgets::hsep())
        .child(div().h(u(8.0)))
        .when(v.files.is_empty(), |d| d.child(note(t("No file copied yet"))))
        .when(!v.files.is_empty(), |d| d.child(scroll_list("files", scroll, 180.0, list)))
}

/// End of an operation with failures: what failed, and "Retry".
fn card_errors(op: &OpHandle, v: &OpView, scroll: &ScrollHandle, cx: &mut Context<Shell>) -> Div {
    let p = pal();
    let summary = format!("{} · {} {} · {} {}", util::format_size(v.done_b), v.failed_n, t("failed"), v.skipped, t("skipped"));
    let list = div().flex().flex_col().gap(u(9.0)).children(v.failed.iter().map(|(src, _, err)| {
        div()
            .flex()
            .flex_col()
            .gap(u(4.0))
            .child(widgets::elided(util::file_name_of(src)).text_size(u(12.5)))
            .child(div().line_clamp(2).text_ellipsis().text_size(u(11.5)).text_color(p.error).child(err.clone()))
    }));
    let (retry, close) = (op.clone(), op.clone());
    div()
        .flex()
        .flex_col()
        .child(note(summary).pb(u(10.0)))
        .child(scroll_list("failed", scroll, 140.0, list))
        .child(
            div()
                .pt(u(14.0))
                .flex()
                .justify_end()
                .gap(u(8.0))
                .child(widgets::outlined_button("close-errors", t("Close")).on_click(cx.listener(move |_, _, _, cx| {
                    close.lock().dismissed = true;
                    cx.notify();
                })))
                .child(widgets::filled_button("retry", t("Retry")).on_click(cx.listener(move |_, _, _, cx| {
                    let pairs = {
                        let mut s = retry.lock();
                        s.dismissed = true;
                        s.failed.iter().map(|(s, d, _)| (s.clone(), d.clone())).collect()
                    };
                    ops::start(Op::Retry(pairs));
                    crate::events::request_repaint();
                    cx.notify();
                }))),
        )
}

// ---------------------------------------------------------------------------
// Toasts

/// Short messages at the bottom of the window.
pub fn toasts(app: &mut Shell, window: &mut Window, _cx: &mut Context<Shell>) -> Option<AnyElement> {
    if app.toasts.is_empty() {
        return None;
    }
    let p = app.pal;
    let bg = if p.dark { p.on_surface } else { rgb(0x31, 0x30, 0x33) };
    let fg = if p.dark { p.surface } else { rgb(0xF4, 0xEF, 0xF4) };
    let max = window.viewport_size().width - u(48.0);
    let toast = |msg: &String| div().flex_none().max_w(max).px(u(16.0)).py(u(12.0)).rounded(u(8.0)).bg(bg).text_color(fg).child(msg.clone());
    Some(
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(u(54.0))
            .flex()
            .flex_col()
            .items_center()
            .gap(u(12.0))
            .children(app.toasts.iter().map(|(msg, _)| toast(msg)))
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations() {
        assert_eq!(fmt_duration(-3.0), "0 s");
        assert_eq!(fmt_duration(59.4), "59 s");
        assert_eq!(fmt_duration(61.0), "1 min 01 s");
        assert_eq!(fmt_duration(3700.0), "1 h 01 min");
    }

    #[test]
    fn release_notes_as_text() {
        assert_eq!(plain_notes("## Title\n- **Bold** `code`\n* two\nplain  "), "Title\n•  Bold code\n•  two\nplain");
    }

    #[test]
    fn tab_goes_around() {
        assert_eq!(step(None, 3, false), 0);
        assert_eq!(step(None, 3, true), 2);
        assert_eq!(step(Some(2), 3, false), 0);
        assert_eq!(step(Some(0), 3, true), 2);
    }
}
