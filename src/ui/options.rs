//! Options dialog, organized in tabs like Windows "Folder Options"
//! (General / View / Search) plus Navigation, Copy, Appearance and Advanced.
//! Changes apply live; "Restore defaults" resets the current tab and
//! "Revert" restores the settings as they were when the dialog opened.

use crate::app::{Cmd, Shell};
use crate::i18n::{t, Lang};
use crate::model::ViewMode;
use crate::settings::{Accent, CopyEngine, GpuMode, OptCat, Settings, StartPage, TextRendering, ThemePref, ACCENTS};
use crate::ui::field::Field;
use crate::ui::icons::{self, icon, Icon};
use crate::ui::menu::{self, Entry, Mark};
use crate::ui::theme::{u, SEMIBOLD};
use crate::ui::widgets::{self, pal, TipExt as _, Variant};
use crate::util;
use gpui_kit::component::input::InputEvent;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::prelude::*;
use gpui_kit::{canvas, div, px, AnyElement, Bounds, Context, Div, Hsla, MouseDownEvent, Pixels, ScrollHandle, SharedString, TextAlign, Window};
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct OptionsUi {
    /// Scroll position of each tab.
    scroll: [ScrollHandle; OptCat::ALL.len()],
    /// Folder to index, typed.
    index_path: Option<Field>,
    index_error: Option<String>,
    /// The system's folder picker is open.
    picking: bool,
    /// Maximum size of the index, typed, and the setting it shows.
    index_mb: Option<(Field, u64)>,
    at_startup: Cached<bool>,
    /// Default file manager: for every user?
    default_manager: Cached<Option<bool>>,
    errors: Cached<usize>,
}

/// State kept by the system, read again when it is displayed more than a
/// moment later.
struct Cached<T>(Option<(Instant, T)>);

impl<T> Default for Cached<T> {
    fn default() -> Self {
        Cached(None)
    }
}

impl<T: Copy> Cached<T> {
    fn get(&mut self, max_age: Duration, read: impl FnOnce() -> T) -> T {
        match self.0 {
            Some((at, v)) if at.elapsed() < max_age => v,
            _ => {
                let v = read();
                self.0 = Some((Instant::now(), v));
                v
            }
        }
    }
}

/// Adds a folder to the indexed locations; returns an error message if refused.
pub fn add_index_root(app: &mut Shell, path: PathBuf) -> Option<String> {
    if !path.is_dir() {
        return Some(format!("{} : {}", t("This folder doesn't exist"), path.display()));
    }
    if let Some(r) = app.s.index_roots.iter().find(|r| util::path_starts_with(&path, r)) {
        return Some(format!("{} ({})", t("Already indexed"), r.display()));
    }
    // A parent folder replaces the folders it contains.
    app.s.index_roots.retain(|r| !util::path_starts_with(r, &path));
    app.s.index_roots.push(path);
    None
}

/// Changes settings and applies them.
fn change(app: &mut Shell, cx: &mut Context<Shell>, f: impl FnOnce(&mut Settings)) {
    let old = app.s.clone();
    f(&mut app.s);
    if app.s != old {
        app.settings_changed(&old);
    }
    cx.notify();
}

/// Tab names whose usual translation would be a verb ("Afficher", "Copier").
fn fr_or(en: &'static str, fr: &'static str) -> &'static str {
    if crate::i18n::lang() == Lang::Fr {
        fr
    } else {
        en
    }
}

fn cat_label(c: OptCat) -> (&'static str, Icon) {
    match c {
        OptCat::General => (t("General"), icons::ICON_TUNE),
        OptCat::View => (fr_or("View", "Affichage"), icons::ICON_VISIBILITY),
        OptCat::Navigation => (t("Navigation"), icons::ICON_VIEW_SIDEBAR),
        OptCat::Search => (fr_or("Search", "Recherche"), icons::ICON_SEARCH),
        OptCat::Copy => (fr_or("Copy", "Copie"), icons::ICON_FILE_COPY),
        OptCat::Appearance => (t("Appearance"), icons::ICON_PALETTE),
        OptCat::Advanced => (t("Advanced"), icons::ICON_SETTINGS),
    }
}

// ---------------------------------------------------------------------------
// Rows

/// Title of a group of options.
fn group(title: &'static str) -> Div {
    widgets::section_title(title).flex_none().pt(u(8.0)).pb(u(2.0))
}

/// Explanation in small characters.
fn note(text: impl Into<SharedString>) -> Div {
    small(text, pal().on_surface_variant)
}

fn small(text: impl Into<SharedString>, color: Hsla) -> Div {
    div().flex_none().w_full().text_size(u(12.0)).text_color(color).child(text.into())
}

/// Label on the left, controls on the right.
fn row(label: &'static str) -> Div {
    div().flex_none().w_full().min_h(u(36.0)).flex().items_center().gap(u(12.0)).child(div().flex_1().min_w_0().child(label))
}

/// Buttons one after the other.
fn buttons() -> Div {
    div().flex_none().w_full().flex().flex_wrap().items_center().gap_x(u(8.0)).gap_y(u(6.0))
}

/// Radio button row.
fn radio(label: impl Into<SharedString>, selected: bool, cx: &mut Context<Shell>, set: impl Fn(&mut Settings) + 'static) -> AnyElement {
    let label: SharedString = label.into();
    let hover = pal().hover();
    div()
        .id(label.clone())
        .flex_none()
        .w_full()
        .min_h(u(32.0))
        .py(u(3.0))
        .pl(u(6.0))
        .pr(u(10.0))
        .rounded(u(8.0))
        .flex()
        .items_center()
        .gap(u(8.0))
        .hover(move |s| s.bg(hover))
        .child(widgets::radio_mark(selected, true))
        .child(div().flex_1().min_w_0().child(label))
        .on_click(cx.listener(move |app, _, _, cx| change(app, cx, &set)))
        .into_any_element()
}

/// Switch row; `set` gets the new state.
fn switch(label: &'static str, on: bool, cx: &mut Context<Shell>, set: impl Fn(&mut Settings, bool) + 'static) -> AnyElement {
    row(label).child(widgets::switch(label, on).on_click(cx.listener(move |app, _, _, cx| change(app, cx, |s| set(s, !on))))).into_any_element()
}

/// One value among a few.
fn segmented<T: PartialEq + Copy + 'static>(label: &'static str, value: T, choices: &[(T, SharedString)], cx: &mut Context<Shell>, set: fn(&mut Settings, T)) -> AnyElement {
    let choices = choices.iter().enumerate().map(|(i, (v, l))| {
        let v = *v;
        let variant = if v == value { Variant::Tonal } else { Variant::Text };
        widgets::pill_button((label, i), None, l.clone(), false, true, variant).on_click(cx.listener(move |app, _, _, cx| change(app, cx, |s| set(s, v))))
    });
    let choices: Vec<_> = choices.collect();
    row(label).child(div().flex_none().flex().items_center().gap(u(8.0)).children(choices)).into_any_element()
}

/// Whole number between two bounds.
fn slider_row(label: &'static str, value: usize, range: std::ops::RangeInclusive<usize>, cx: &mut Context<Shell>, set: fn(&mut Settings, usize)) -> AnyElement {
    let (min, max) = (*range.start(), *range.end());
    let value = value.clamp(min, max);
    let span = (max - min).max(1) as f32;
    let slider = widgets::slider(label, (value - min) as f32 / span, 200.0, cx, move |app, f, cx| {
        let v = min + (f * span).round() as usize;
        if v != value {
            change(app, cx, |s| set(s, v.min(max)));
        }
    });
    let shown = div().flex_none().w(u(44.0)).h(u(30.0)).flex().items_center().justify_center().rounded(u(10.0)).bg(pal().surface_high).child(value.to_string());
    row(label).child(div().flex_none().flex().items_center().gap(u(8.0)).child(slider).child(shown)).into_any_element()
}

/// Options that can be greyed out together.
fn section(enabled: bool) -> Div {
    let d = div().relative().flex_none().w_full().flex().flex_col().gap(u(6.0));
    if enabled {
        d
    } else {
        d.opacity(0.5)
    }
}

/// Covers what a disabled [`section`] contains (add it last).
fn shield(enabled: bool) -> Option<Div> {
    (!enabled).then(|| div().absolute().inset_0().block_mouse_except_scroll())
}

/// Text field in its box.
fn text_box(field: &Field, align: TextAlign) -> Div {
    let p = pal();
    div()
        .h(u(30.0))
        .px(u(8.0))
        .flex()
        .items_center()
        .rounded(u(10.0))
        .bg(p.surface_highest)
        .child(field.input().appearance(false).text_size(u(13.5)).px_0().text_align(align).text_color(p.on_surface))
}

/// Where the button is on screen, to open its menu under it.
#[derive(Clone, Default)]
struct Spot(Rc<Cell<Bounds<Pixels>>>);

impl Spot {
    fn probe(&self) -> impl IntoElement {
        let spot = self.0.clone();
        canvas(move |b, _, _| spot.set(b), |_, _, _, _| {}).absolute().inset_0()
    }

    fn below(&self) -> gpui_kit::Point<Pixels> {
        let b = self.0.get();
        gpui_kit::point(b.left(), b.bottom() + u(4.0))
    }
}

// ---------------------------------------------------------------------------
// Dialog

/// Content of the Options dialog.
pub fn body(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let tab = app.options_tab;
    let index = OptCat::ALL.iter().position(|c| *c == tab).unwrap_or(0);
    let page = div().w_full().flex().flex_col().gap(u(6.0)).pb(u(8.0));
    let page = match tab {
        OptCat::General => general(app, page, cx),
        OptCat::View => view(app, page, cx),
        OptCat::Navigation => navigation(app, page, cx),
        OptCat::Search => search(app, page, window, cx),
        OptCat::Copy => copy(app, page, cx),
        OptCat::Appearance => appearance(app, page, cx),
        OptCat::Advanced => advanced(app, page, cx),
    };
    let scroll = &app.ui_options.scroll[index];
    let can_revert = app.options_snapshot.as_ref().is_some_and(|snap| *snap != app.s);
    div()
        .w(u(780.0))
        .max_w_full()
        .min_h_0()
        .flex()
        .flex_col()
        // A click outside of a text field leaves it, and validates it.
        .capture_any_mouse_down(cx.listener(|app, _: &MouseDownEvent, window, cx| {
            let ui = &app.ui_options;
            if ui.index_path.iter().chain(ui.index_mb.iter().map(|(f, _)| f)).any(|f| f.is_focused(window, cx)) {
                app.focus.focus(window, cx);
            }
        }))
        .child(crate::ui::dialogs::title(Some(icons::ICON_TUNE), t("Options")))
        .child(tabs(tab, cx))
        .child(
            // Same height for every tab, so the dialog doesn't jump when switching.
            div()
                .relative()
                .mt(u(12.0))
                .h(u(470.0))
                .min_h_0()
                .flex_shrink(1.0)
                .child(div().id(("options-page", index)).size_full().overflow_y_scroll().track_scroll(scroll).pr(u(14.0)).child(page.flex_none()))
                .vertical_scrollbar(scroll),
        )
        .child(
            // Defaults (current tab), revert (everything since opening), close.
            div()
                .flex_none()
                .pt(u(16.0))
                .flex()
                .items_center()
                .gap(u(8.0))
                .child(
                    widgets::pill_button("options-defaults", Some(icons::ICON_RESTART_ALT), t("Restore defaults"), false, true, Variant::Outlined)
                        .tip(t("Restores the default values of this tab"))
                        .on_click(cx.listener(|app, _, _, cx| {
                            let tab = app.options_tab;
                            change(app, cx, |s| s.reset_category(tab));
                        })),
                )
                .child(
                    widgets::pill_button("options-revert", Some(icons::ICON_UNDO), t("Revert"), false, can_revert, Variant::Outlined)
                        .tip(t("Cancels every change made since this window was opened"))
                        .on_click(cx.listener(|app, _, _, cx| {
                            if let Some(snap) = app.options_snapshot.clone() {
                                change(app, cx, |s| *s = snap);
                            }
                        })),
                )
                .child(div().flex_1())
                .child(widgets::filled_button("options-close", t("Close")).on_click(cx.listener(|app, _, window, cx| {
                    app.dialog = None;
                    app.focus.focus(window, cx);
                    cx.notify();
                }))),
        )
        .into_any_element()
}

fn tabs(current: OptCat, cx: &mut Context<Shell>) -> impl IntoElement {
    let p = pal();
    let hover = p.hover();
    let tabs = OptCat::ALL.into_iter().enumerate().map(|(i, c)| {
        let active = c == current;
        let (label, glyph) = cat_label(c);
        let fg = if active { p.primary } else { p.on_surface_variant };
        div()
            .id(("options-tab", i))
            .group("options-tab")
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .pt(u(4.0))
            .flex()
            .flex_col()
            .items_center()
            .child(div().absolute().inset(u(2.0)).rounded(u(8.0)).group_hover("options-tab", move |s| s.bg(hover)))
            .child(icon(glyph, 18.0, fg))
            .child(
                widgets::elided(label)
                    .mt(u(2.0))
                    .max_w_full()
                    .px(u(2.0))
                    .text_size(u(12.0))
                    .text_color(fg)
                    .when(active, |d| d.font_weight(SEMIBOLD)),
            )
            .when(active, |d| {
                d.child(div().absolute().bottom_0().left_0().right_0().flex().justify_center().child(div().w(u(48.0)).h(u(3.0)).rounded(u(2.0)).bg(p.primary)))
            })
            .on_click(cx.listener(move |app, _, _, cx| {
                app.options_tab = c;
                cx.notify();
            }))
    });
    let tabs: Vec<_> = tabs.collect();
    div().flex_none().w_full().h(u(44.0)).flex().border_b(px(1.0)).border_color(p.outline_variant).children(tabs)
}

// ---------------------------------------------------------------------------
// General

fn general(app: &mut Shell, page: Div, cx: &mut Context<Shell>) -> Div {
    let at_startup = app.ui_options.at_startup.get(Duration::from_secs(1), || crate::platform::launch_at_startup_exe().is_some());
    let startup_label = if cfg!(windows) { t("Launch at startup (in the background)") } else { t("Launch at login (in the background)") };
    let s = &app.s;
    let page = page
        .child(group(t("Open File Explorer to")))
        .child(radio(t("Home"), s.start_page == StartPage::Home, cx, |s| s.start_page = StartPage::Home))
        .child(radio(t("This PC"), s.start_page == StartPage::ThisPc, cx, |s| s.start_page = StartPage::ThisPc))
        .child(group(t("Browse folders")))
        .child(radio(t("Open each folder in the same window"), !s.open_folders_new_window, cx, |s| s.open_folders_new_window = false))
        .child(radio(t("Open each folder in its own window"), s.open_folders_new_window, cx, |s| s.open_folders_new_window = true))
        .child(group(t("Click items as follows")))
        .child(radio(t("Single-click to open an item (point to select)"), s.single_click, cx, |s| s.single_click = true))
        .child(radio(t("Double-click to open an item (single-click to select)"), !s.single_click, cx, |s| s.single_click = false))
        .child(group(t("Privacy")))
        .child(switch(t("Show recently used files"), s.show_recent, cx, |s, on| s.show_recent = on))
        .child(row(t("Clear File Explorer history")).child(widgets::outlined_button("clear-history", t("Clear")).on_click(cx.listener(|app, _, _, cx| {
            app.run(Cmd::ClearRecent, cx);
            app.run(Cmd::Toast(t("History cleared").into()), cx);
        }))))
        .child(group(t("Startup")))
        .child(switch(t("Restore previous tabs at startup"), s.restore_tabs, cx, |s, on| s.restore_tabs = on))
        .child(switch(t("Keep running in the background when closed (instant opening)"), s.keep_running, cx, |s, on| s.keep_running = on))
        // The system's own setting is the source of truth.
        .child(row(startup_label).child(widgets::switch("at-startup", at_startup).on_click(cx.listener(move |app, _, _, cx| {
            app.ui_options.at_startup = Cached::default();
            app.run(Cmd::LaunchAtStartup(!at_startup), cx);
        }))))
        .child(group(t("Delete")))
        .child(switch(t("Display delete confirmation dialog"), s.confirm_delete, cx, |s, on| s.confirm_delete = on));
    let page = if cfg!(windows) {
        page.child(group(t("Quick access"))).child(note(t("Pinned folders go to Quick access, pinned files to the favorites bar."))).child(
            buttons().mt(u(4.0)).child(
                widgets::pill_button("import-pins", Some(icons::ICON_PUSH_PIN), t("Import pinned items from Windows Explorer"), false, true, Variant::Outlined)
                    .on_click(cx.listener(|app, _, _, cx| app.run(Cmd::ImportExplorerPins, cx))),
            ),
        )
    } else {
        page
    };
    if crate::platform::can_be_default_file_manager() {
        default_file_manager(app, page, cx)
    } else {
        page
    }
}

/// Replace Windows Explorer (folders, drives, Win+E, "Show in folder") or
/// give them back; per user, or for every user with administrator rights.
fn default_file_manager(app: &mut Shell, page: Div, cx: &mut Context<Shell>) -> Div {
    use crate::platform::DefaultScope;
    let p = app.pal;
    let scope = app
        .ui_options
        .default_manager
        .get(Duration::from_secs(1), || crate::platform::default_file_manager().map(|(_, scope)| scope == DefaultScope::Machine));
    let is_default = scope.is_some();
    let (glyph, status) = match scope {
        Some(false) => (icons::ICON_CHECK_CIRCLE, t("File Explorer Next opens folders, drives, Win+E and \"Show in folder\" (your account).")),
        Some(true) => (icons::ICON_CHECK_CIRCLE, t("File Explorer Next opens folders, drives, Win+E and \"Show in folder\" for every user.")),
        None => (icons::ICON_INFO, t("Windows Explorer opens folders, drives and Win+E.")),
    };
    fn register(app: &mut Shell, set: bool, machine: bool, cx: &mut Context<Shell>) {
        app.ui_options.default_manager = Cached::default();
        app.run(Cmd::DefaultFileManager { set, machine }, cx);
    }
    let spot = Spot::default();
    // Main part = for my account, arrow = choose the scope.
    let split = div()
        .flex_none()
        .flex()
        .gap(px(1.0))
        .child(
            widgets::pill_button("default-manager", Some(icons::ICON_FOLDER_OPEN), t("Use File Explorer Next by default"), false, true, Variant::Filled)
                .on_click(cx.listener(|app, _, _, cx| register(app, true, false, cx))),
        )
        .child(
            widgets::pill_button("default-manager-scope", Some(icons::ICON_ARROW_DROP_DOWN), "", false, true, Variant::Filled)
                .relative()
                .child(spot.probe())
                .tip(t("Choose: your account only, or every user (administrator)"))
                .on_click(cx.listener(move |app, _, _, cx| {
                    menu::open(app, spot.below(), 320.0, |_, _| {
                        let line = |i, label, machine| Entry::act(Mark::Icon(i), label, None, true, move |app, _, cx| register(app, true, machine, cx));
                        vec![
                            line(icons::ICON_PERSON, t("For my account (no administrator rights)"), false),
                            line(icons::ICON_ADMIN_PANEL_SETTINGS, t("For every user (administrator)..."), true),
                        ]
                    });
                    cx.notify();
                })),
        );
    page.child(group(t("Default file manager")))
        .child(
            div()
                .flex_none()
                .w_full()
                .min_h(u(30.0))
                .flex()
                .items_center()
                .gap(u(8.0))
                .child(icon(glyph, 18.0, if is_default { p.primary } else { p.on_surface_variant }))
                .child(div().flex_1().min_w_0().child(status)),
        )
        .child(buttons().mt(u(4.0)).child(split).child(
            widgets::pill_button("restore-explorer", Some(icons::ICON_UNDO), t("Restore Windows Explorer"), false, is_default, Variant::Outlined).when(is_default, |b| {
                b.on_click(cx.listener(|app, _, _, cx| register(app, false, false, cx)))
            }),
        ))
        .child(note(t("Your account: no administrator rights needed; also opens \"Show in folder\" from Chrome and other apps. Every user: asks for administrator rights. Keep the exe where it is (updates keep its place); restore Windows Explorer before deleting it.")))
}

// ---------------------------------------------------------------------------
// View, navigation

fn view(app: &mut Shell, page: Div, cx: &mut Context<Shell>) -> Div {
    let p = app.pal;
    let s = &app.s;
    let spot = Spot::default();
    let hover = crate::ui::theme::blend(p.surface_high, p.on_surface, 0.08);
    let default_view = div()
        .id("default-view")
        .relative()
        .flex_none()
        .w(u(200.0))
        .h(u(30.0))
        .px(u(12.0))
        .rounded(u(10.0))
        .bg(p.surface_high)
        .hover(move |s| s.bg(hover))
        .flex()
        .items_center()
        .child(widgets::elided(s.default_view.label()).flex_1())
        .child(icon(icons::ICON_ARROW_DROP_DOWN, 18.0, p.on_surface))
        .child(spot.probe())
        .on_click(cx.listener(move |app, _, _, cx| {
            menu::open(app, spot.below(), 200.0, |app, _| {
                let current = app.s.default_view;
                let line = |m: ViewMode| Entry::act(Mark::Check(m == current), m.label(), None, true, move |app, _, cx| change(app, cx, |s| s.default_view = m));
                ViewMode::ALL.into_iter().map(line).collect()
            });
            cx.notify();
        }));
    let quality = [t("Fast"), t("Normal"), t("High"), t("Maximum")];
    let quality: Vec<(u8, SharedString)> = quality.into_iter().zip(0..).map(|(l, i)| (i, l.into())).collect();
    page.child(group(t("Folder views")))
        .child(row(t("Default view for folders")).child(default_view))
        .child(switch(t("Sort files and folders together (folders are not grouped first)"), !s.folders_first, cx, |s, on| s.folders_first = !on))
        .child(group(t("Files and folders")))
        .child(switch(t("Show hidden files, folders and drives"), s.show_hidden, cx, |s, on| s.show_hidden = on))
        // "System" attribute.
        .when(cfg!(windows), |d| d.child(switch(t("Hide protected operating system files"), !s.show_protected_os, cx, |s, on| s.show_protected_os = !on)))
        .child(switch(t("Hide extensions for known file types"), !s.show_extensions, cx, |s, on| s.show_extensions = !on))
        .child(switch(t("Use check boxes to select items"), s.checkboxes, cx, |s, on| s.checkboxes = on))
        .child(switch(t("Decrease space between items (compact view)"), s.compact, cx, |s, on| s.compact = on))
        .child(switch(t("Always show icons, never thumbnails"), !s.thumbnails, cx, |s, on| s.thumbnails = !on))
        .child(switch(t("Display file icon on thumbnails"), s.file_icon_on_thumbs, cx, |s, on| s.file_icon_on_thumbs = on))
        .child(switch(t("Show previews of pictures in folder icons"), s.folder_previews, cx, |s, on| s.folder_previews = on))
        .when(crate::platform::supports_shell_images(), |d| d.child(switch(t("Use system file icons"), s.system_icons, cx, |s, on| s.system_icons = on)))
        .child(switch(t("Display the full path in the title bar"), s.full_path_in_title, cx, |s, on| s.full_path_in_title = on))
        .child(switch(
            if cfg!(windows) { t("Show drive letters") } else { t("Show where drives are mounted") },
            s.show_drive_letters,
            cx,
            |s, on| s.show_drive_letters = on,
        ))
        // Elsewhere, a drive without a disk is not listed.
        .when(cfg!(windows), |d| d.child(switch(t("Hide empty drives"), s.hide_empty_drives, cx, |s, on| s.hide_empty_drives = on)))
        .child(switch(t("Show pop-up description for folder and desktop items"), s.show_tooltips, cx, |s, on| s.show_tooltips = on))
        .child(switch(
            if cfg!(windows) { t("Show preview handlers in preview pane") } else { t("Show the content of files in the preview pane") },
            s.preview_handlers,
            cx,
            |s, on| s.preview_handlers = on,
        ))
        .child(segmented(t("PDF preview quality"), s.pdf_quality, &quality, cx, |s, v| s.pdf_quality = v))
        .child(switch(t("Show status bar"), s.show_status_bar, cx, |s, on| s.show_status_bar = on))
        .when(cfg!(windows), |d| d.child(switch(t("Show encrypted or compressed NTFS files in color"), s.color_compressed, cx, |s, on| s.color_compressed = on)))
        .child(group(t("When typing into list view")))
        .child(radio(t("Automatically type into the Search Box"), !s.typing_selects, cx, |s| s.typing_selects = false))
        .child(radio(t("Select the typed item in the view"), s.typing_selects, cx, |s| s.typing_selects = true))
}

fn navigation(app: &mut Shell, page: Div, cx: &mut Context<Shell>) -> Div {
    let s = &app.s;
    page.child(group(t("Navigation pane")))
        .child(switch(t("Show the navigation pane"), s.nav_pane, cx, |s, on| s.nav_pane = on))
        .child(switch(t("Show favorites at the top"), s.fav_bar, cx, |s, on| s.fav_bar = on))
        .child(switch(t("Expand to open folder"), s.expand_to_open_folder, cx, |s, on| s.expand_to_open_folder = on))
        .child(note(t("Favorites are added with a right-click on a file or folder > Add to favorites.")))
}

// ---------------------------------------------------------------------------
// Search

fn search(app: &mut Shell, page: Div, window: &mut Window, cx: &mut Context<Shell>) -> Div {
    let p = app.pal;
    let st = crate::index::status();
    let status = if let Some(r) = &st.crawling {
        format!("{} {} · {}", t("Indexing"), r.display(), util::format_count(st.crawled as u64))
    } else {
        format!(
            "{} · {} {} · {} {}",
            t("Index ready"),
            util::format_count(st.total as u64),
            t("files indexed"),
            util::format_size(crate::index::memory_size()),
            t("in memory")
        )
    };
    let page = page
        .child(group(t("How to search")))
        .child(switch(t("Don't use the index when searching for system files"), !app.s.search_use_index, cx, |s, on| s.search_use_index = !on))
        .child(group(t("When searching non-indexed locations")))
        .child(switch(t("Include system directories"), app.s.search_system_dirs, cx, |s, on| s.search_system_dirs = on))
        .child(group(t("Search index")))
        .child(div().flex_none().w_full().text_color(p.on_surface_variant).child(status))
        .when(st.limited, |d| d.child(small(t("Size limit reached: some locations are only partly indexed (searches there walk the disk)."), p.error)))
        .child(index_limit(app, window, cx).mt(u(4.0)));
    let roots: Vec<_> = app.s.index_roots.iter().enumerate().map(|(i, r)| {
        let path = r.clone();
        div()
            .flex_none()
            .w_full()
            .h(u(30.0))
            .pl(u(1.0))
            .flex()
            .items_center()
            .gap(u(8.0))
            .child(icon(icons::ICON_FOLDER, 18.0, p.folder))
            .child(widgets::elided(r.to_string_lossy().into_owned()).flex_1())
            .child(
                widgets::icon_button_sized(("index-remove", i), icons::ICON_CLOSE, 28.0, 16.0, t("Remove"), true, false)
                    .on_click(cx.listener(move |app, _, _, cx| change(app, cx, |s| s.index_roots.retain(|r| *r != path)))),
            )
    }).collect();
    let current = app.tab().loc.path().map(|x| x.to_path_buf());
    page.child(div().flex_none().mt(u(6.0)).child(t("Indexed locations")))
        .children(roots)
        .when(app.s.index_roots.is_empty(), |d| d.child(note(t("No indexed location: searches walk the disk."))))
        .child(add_index_folder(app, window, cx).mt(u(4.0)))
        .child(
            buttons()
                .mt(u(4.0))
                .when_some(current, |d, dir| {
                    d.child(widgets::outlined_button("index-add-current", t("Add current folder")).on_click(cx.listener(move |app, _, window, cx| index_folder(app, dir.clone(), window, cx))))
                })
                .child(widgets::outlined_button("index-rebuild", t("Rebuild index")).on_click(|_, _, _| crate::index::rebuild())),
        )
}

/// Adds a folder to the index, or shows why not.
fn index_folder(app: &mut Shell, path: PathBuf, window: &mut Window, cx: &mut Context<Shell>) {
    let old = app.s.clone();
    let error = add_index_root(app, path);
    if error.is_none() {
        app.settings_changed(&old);
        if let Some(f) = &app.ui_options.index_path {
            f.set("", window, cx);
        }
    } else if let Some(i) = OptCat::ALL.iter().position(|c| *c == OptCat::Search) {
        // The message is at the end of the page.
        app.ui_options.scroll[i].scroll_to_bottom();
    }
    app.ui_options.index_error = error;
    cx.notify();
}

fn index_typed_folder(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
    let text = app.ui_options.index_path.as_ref().map(|f| f.text(cx)).unwrap_or_default();
    if !text.trim().is_empty() {
        index_folder(app, util::expand_user_path(text.trim()), window, cx);
    }
}

/// Typed path / Browse... / drives.
fn add_index_folder(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> Div {
    let p = app.pal;
    let field = app.ui_options.index_path.get_or_insert_with(|| {
        Field::new("", if cfg!(windows) { "D:\\Projets" } else { "~/Projets" }, window, cx, |app, ev, _, window, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                index_typed_folder(app, window, cx);
            }
        })
    });
    let filled = !field.text(cx).trim().is_empty();
    let line = div()
        .flex_none()
        .w_full()
        .flex()
        .items_center()
        .gap(u(8.0))
        .child(text_box(field, TextAlign::Left).flex_1().min_w_0())
        .child(widgets::pill_button("index-add", None, t("Add"), false, filled, Variant::Filled).on_click(cx.listener(|app, _, window, cx| index_typed_folder(app, window, cx))))
        .when(crate::platform::has_folder_picker(), |d| {
            d.child(widgets::outlined_button("index-browse", t("Browse...")).on_click(cx.listener(|app, _, window, cx| browse(app, window, cx))))
        });
    // Whole drives.
    let drives: Vec<PathBuf> = crate::deepsearch::whole_pc_roots().into_iter().filter(|d| !app.s.index_roots.iter().any(|r| util::paths_equal(r, d))).collect();
    let drives = (!drives.is_empty()).then(|| {
        let add = drives.into_iter().enumerate().map(|(i, d)| {
            widgets::pill_button(("index-drive", i), Some(icons::ICON_HARD_DRIVE), format!("+ {}", d.display()), false, true, Variant::Text)
                .on_click(cx.listener(move |app, _, window, cx| index_folder(app, d.clone(), window, cx)))
        });
        let add: Vec<_> = add.collect();
        buttons().child(small(t("Whole drive:"), p.on_surface_variant).w_auto()).children(add)
    });
    section(true).child(line).children(app.ui_options.index_error.clone().map(|m| small(m, p.error))).children(drives)
}

/// Chooses the folder in the system's dialog.
fn browse(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
    if std::mem::replace(&mut app.ui_options.picking, true) {
        return;
    }
    let title = t("Folder to index");
    // Outside of this update: it lasts as long as the dialog.
    cx.spawn_in(window, async move |this, cx| {
        let dir = if cfg!(windows) {
            crate::platform::pick_folder(title)
        } else {
            cx.background_executor().spawn(async move { crate::platform::pick_folder(title) }).await
        };
        let _ = this.update_in(cx, |app, window, cx| {
            app.ui_options.picking = false;
            if let Some(dir) = dir {
                index_folder(app, dir, window, cx);
            }
        });
    })
    .detach();
}

/// Size of the index typed in MB, if it makes sense.
fn parse_mb(text: &str) -> Option<u64> {
    text.replace([' ', '\u{a0}', '\u{202f}'], "").parse().ok().filter(|v| (8..=1_048_576).contains(v))
}

/// Maximum size of the index, typed in MB.
fn index_limit(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> Div {
    let p = app.pal;
    let max = app.s.index_max_mb;
    let block = section(true).child(switch(t("Limit the size of the index"), max > 0, cx, |s, on| s.index_max_mb = if on { 256 } else { 0 }));
    if max == 0 {
        app.ui_options.index_mb = None;
        return block;
    }
    let (field, shown) = app.ui_options.index_mb.get_or_insert_with(|| {
        let field = Field::new(&max.to_string(), "", window, cx, |app, ev, text, _, cx| {
            if !matches!(ev, InputEvent::PressEnter { .. } | InputEvent::Blur) || app.s.index_max_mb == 0 {
                return;
            }
            match parse_mb(&text) {
                Some(v) => change(app, cx, |s| s.index_max_mb = v),
                // Emptied: back to the setting.
                None if text.trim().is_empty() => app.ui_options.index_mb = None,
                None => {}
            }
        });
        (field, max)
    });
    // The setting changed (typed, defaults, revert).
    if *shown != max {
        *shown = max;
        field.set(&max.to_string(), window, cx);
    }
    let text = field.text(cx);
    let invalid = !text.trim().is_empty() && parse_mb(&text).is_none();
    let entries = max * 1_000_000 / 70;
    block
        .child(row(t("Maximum size")).min_h(u(34.0)).child(div().flex_none().flex().items_center().gap(u(8.0)).child(text_box(field, TextAlign::Right).w(u(106.0))).child(t("MB"))))
        .when(invalid, |d| d.child(small(t("Enter a number of MB between 8 and 1048576."), p.error)))
        .child(note(format!(
            "{} {} {}. {}",
            t("Approximately"),
            util::format_count(entries),
            t("files and folders"),
            t("The index is rebuilt when the limit changes.")
        )))
}

// ---------------------------------------------------------------------------
// Copy

fn copy(app: &mut Shell, page: Div, cx: &mut Context<Shell>) -> Div {
    let s = &app.s;
    let shell = crate::platform::has_shell_transfer();
    let builtin = !shell || s.copy_engine == CopyEngine::Builtin;
    let cores = crate::ui::compressdlg::cores();
    let all_cores = s.compress_threads == 0;
    let sizes = [1024, 4096, 16384, 65536].map(|kb| (kb, SharedString::from(format!("{} {}", kb / 1024, t("MB")))));
    page.when(shell, |d| {
        d.child(group(t("Copy engine")))
            .child(radio(t("Built-in engine (pause, resume, verify, retry failed files)"), builtin, cx, |s| s.copy_engine = CopyEngine::Builtin))
            .child(radio(t("Windows engine (same dialogs as File Explorer)"), !builtin, cx, |s| s.copy_engine = CopyEngine::Windows))
    })
    .child(group(if shell { t("Built-in engine") } else { t("Copy engine") }))
    .child(
        section(builtin)
            .child(switch(t("Verify files after copying (CRC32)"), s.copy_verify, cx, |s, on| s.copy_verify = on))
            .child(switch(t("On error, skip the file and continue (retry at the end)"), s.copy_skip_errors, cx, |s, on| s.copy_skip_errors = on))
            .child(switch(t("Queue transfers (one at a time)"), s.copy_queue, cx, |s, on| s.copy_queue = on))
            .child(switch(t("Keep modification dates"), s.copy_keep_dates, cx, |s, on| s.copy_keep_dates = on))
            .child(switch(t("Resume interrupted transfers at next start"), s.copy_resume, cx, |s, on| s.copy_resume = on))
            .child(segmented(t("Buffer size"), s.copy_buffer_kb, &sizes, cx, |s, v| s.copy_buffer_kb = v))
            .children(shield(builtin)),
    )
    .child(note(t("During a transfer: pause / resume, skip the current file, cancel, and see the list of files. Failed files can be retried at the end.")))
    .child(group(t("Parallel copy")))
    .child(
        section(builtin)
            .child(switch(t("Copy several files of the same transfer at the same time"), s.copy_parallel, cx, |s, on| s.copy_parallel = on))
            .child(
                section(s.copy_parallel || !builtin)
                    .child(slider_row(t("Files copied at the same time"), s.copy_parallel_threads, 2..=(cores * 2).clamp(8, 64), cx, |s, v| s.copy_parallel_threads = v))
                    .children(shield(s.copy_parallel)),
            )
            .children(shield(builtin)),
    )
    .child(note(t("Faster with many small files, SSDs and network drives. On a single hard disk (HDD), one file at a time is often faster. Moves stay sequential.")))
    .child(group(t("Compression")))
    .child(switch(t("Use all processor cores"), all_cores, cx, move |s, on| s.compress_threads = if on { 0 } else { (cores / 2).max(1) }))
    .when(!all_cores, |d| d.child(slider_row(t("Processor cores used"), s.compress_threads, 1..=cores.max(1), cx, |s, v| s.compress_threads = v)))
    .child(note(t("ZIP compresses the files of an archive in parallel, one per thread; 7z splits the data into LZMA2 blocks compressed in parallel. Can also be changed in the Compress dialog.")))
    .child(group(t("Deletion")))
    .child(switch(
        if cfg!(windows) { t("Built-in delete engine (faster than Windows)") } else { t("Fast permanent delete (several threads)") },
        s.delete_fast,
        cx,
        |s, on| s.delete_fast = on,
    ))
    .child(note(if cfg!(windows) {
        t("Recycle Bin: items go straight into the Recycle Bin of their drive, instantly even for a huge folder (Windows first goes through all the content). Permanent delete and emptying the Recycle Bin: several threads, no counting first. Network or removable drives go through Windows. File in use: the error names the program that keeps it open.")
    } else {
        t("Permanent delete and emptying the Recycle Bin: several threads, no counting first.")
    }))
}

// ---------------------------------------------------------------------------
// Appearance

fn appearance(app: &mut Shell, page: Div, cx: &mut Context<Shell>) -> Div {
    let p = app.pal;
    let s = &app.s;
    let swatches: Vec<_> = ACCENTS
        .iter()
        .enumerate()
        .map(|(i, &(r, g, b))| {
            let on = s.accent == Accent::Rgb(r, g, b);
            div()
                .id(("accent", i))
                .relative()
                .size(u(26.0))
                .flex()
                .items_center()
                .justify_center()
                .child(div().size(u(24.0)).rounded_full().bg(crate::ui::theme::rgb(r, g, b)))
                .when(on, |d| d.child(div().absolute().inset(u(-0.75)).rounded_full().border(u(2.5)).border_color(p.on_surface)))
                .on_click(cx.listener(move |app, _, _, cx| change(app, cx, |s| s.accent = Accent::Rgb(r, g, b))))
        })
        .collect();
    // The accent color chosen in the system's settings.
    let system = if cfg!(windows) { Some("Windows") } else { cfg!(target_os = "macos").then_some("macOS") };
    let system = system.map(|name| {
        let variant = if s.accent == Accent::System { Variant::Tonal } else { Variant::Text };
        widgets::pill_button("accent-system", Some(icons::ICON_PALETTE), name, false, true, variant).on_click(cx.listener(|app, _, _, cx| change(app, cx, |s| s.accent = Accent::System)))
    });
    let themes = [(ThemePref::System, t("System default").into()), (ThemePref::Light, t("Light").into()), (ThemePref::Dark, t("Dark").into())];
    let langs = [(None, t("Automatic").into()), (Some(Lang::En), "English".into()), (Some(Lang::Fr), "Français".into())];
    let scales = [(0.9, "90%".into()), (1.0, "100%".into()), (1.1, "110%".into()), (1.25, "125%".into())];
    let page = page
        .child(group(t("Appearance")))
        .child(segmented(t("Theme"), s.theme, &themes, cx, |s, v| s.theme = v))
        .child(row(t("Accent color")).child(div().flex_none().flex().items_center().gap(u(6.0)).children(system).children(swatches)))
        .child(segmented(t("Language"), s.lang, &langs, cx, |s, v| s.lang = v))
        .child(segmented(t("UI scale"), s.ui_scale, &scales, cx, |s, v| s.ui_scale = v));
    text_rendering(app, page, cx)
}

fn text_rendering(app: &mut Shell, page: Div, cx: &mut Context<Shell>) -> Div {
    let p = app.pal;
    let choices = TextRendering::ALL.map(|r| {
        let (label, sub) = match r {
            TextRendering::System if cfg!(windows) => (t("System (Windows settings)"), t("ClearType when it is enabled in Windows, with its contrast")),
            TextRendering::System => (t("Automatic"), t("chosen by the system")),
            TextRendering::ClearType => (if cfg!(windows) { "ClearType" } else { t("Sub-pixel") }, t("Crisper on LCD screens, uses their colored sub-pixels")),
            TextRendering::Smooth => (t("Smooth"), t("Grayscale, without colored fringes")),
        };
        radio(format!("{label} \u{2014} {sub}"), app.s.text_rendering == r, cx, move |s| s.text_rendering = r)
    });
    page.child(group(t("Text rendering")))
        .children(choices)
        .when(cfg!(target_os = "macos"), |d| d.child(note(t("macOS always draws text in grayscale: these choices look the same there."))))
        // Sample in the current rendering.
        .child(
            div()
                .flex_none()
                .w_full()
                .mt(u(4.0))
                .p(u(10.0))
                .rounded(u(10.0))
                .bg(p.surface_lowest)
                .flex()
                .flex_col()
                .gap(u(6.0))
                .child(widgets::elided("Explorateur de fichiers — Documents  ·  Téléchargements  ·  1 234 Ko").text_size(u(13.0)))
                .child(widgets::elided("The quick brown fox jumps over the lazy dog 0123456789").text_size(u(11.5)).text_color(p.on_surface_variant)),
        )
}

// ---------------------------------------------------------------------------
// Advanced

fn advanced(app: &mut Shell, page: Div, cx: &mut Context<Shell>) -> Div {
    let p = app.pal;
    let page = updates(app, page, cx);
    let page = if crate::gpu::available() { graphics(app, page, cx) } else { page };
    let db_path = crate::db::path().map(|p| p.display().to_string()).unwrap_or_default();
    let page = page
        .child(group(t("Database")))
        .child(note(format!("{} ({})", db_path, util::format_size(crate::db::db_file_size()))))
        .child(group(t("Cache")))
        .child(div().flex_none().text_color(p.on_surface_variant).child(format!("{} {}", util::format_count(app.thumb_count.max(0) as u64), t("thumbnails cached"))))
        .child(buttons().mt(u(4.0)).child(widgets::outlined_button("clear-thumbs", t("Clear thumbnail cache")).on_click(cx.listener(|app, _, _, cx| {
            crate::db::send(crate::db::DbCmd::ClearThumbs);
            crate::thumbs::clear_memory();
            app.thumb_count = 0;
            cx.notify();
        }))))
        .child(group(t("Error log")));
    let count = app.ui_options.errors.get(Duration::from_secs(2), || crate::crash::entries().len());
    let path = crate::crash::log_path().unwrap_or_default();
    let page = if count == 0 {
        page.child(note(t("No internal error recorded.")))
    } else {
        let log = path.clone();
        page.child(note(format!("{} ({count})", path.display()))).child(
            buttons()
                .mt(u(4.0))
                .child(widgets::outlined_button("open-log", t("Open the log")).on_click(cx.listener(move |app, _, _, _| app.open_file(&path))))
                .child(widgets::outlined_button("clear-log", t("Clear the log")).on_click(cx.listener(move |app, _, _, cx| {
                    let _ = std::fs::remove_file(&log);
                    app.ui_options.errors = Cached::default();
                    cx.notify();
                }))),
        )
    };
    page.child(group(t("About"))).child(note(format!("File Explorer Next {}", env!("CARGO_PKG_VERSION"))))
}

/// Graphics card used to draw the window (applies after a restart).
fn graphics(app: &mut Shell, page: Div, cx: &mut Context<Shell>) -> Div {
    let p = app.pal;
    let mode = app.s.gpu_mode;
    let modes = [
        (GpuMode::Auto, t("Automatic (chosen by the system)")),
        (GpuMode::LowPower, t("Power saving (integrated graphics card)")),
        (GpuMode::HighPerformance, t("High performance (dedicated graphics card)")),
    ];
    let modes = modes.map(|(m, label)| radio(label, mode == m, cx, move |s| s.gpu_mode = m));
    let page = page
        .child(group(t("Graphics card")))
        .children(modes)
        .child(note(t("Same setting as Windows Settings > System > Display > Graphics for this application. Takes effect after a restart.")));
    if !crate::gpu::needs_restart(mode) {
        return page;
    }
    let busy = crate::fs::ops::active().iter().any(|o| !o.lock().finished);
    page.child(
        buttons().mt(u(4.0)).child(div().text_color(p.primary).child(t("Restart to use this graphics card."))).child(
            widgets::pill_button("restart-now", Some(icons::ICON_RESTART_ALT), t("Restart now"), false, !busy, Variant::Tonal)
                .when(busy, |b| b.tip(t("Wait for the transfers in progress to finish.")))
                .when(!busy, |b| b.on_click(cx.listener(|app, _, _, cx| app.run(Cmd::Restart, cx)))),
        ),
    )
}

/// Updates from the GitHub releases.
fn updates(app: &mut Shell, page: Div, cx: &mut Context<Shell>) -> Div {
    use crate::updater::{self, State};
    let p = app.pal;
    let st = updater::state();
    let busy = matches!(st, State::Checking { .. } | State::Downloading { .. } | State::Ready { .. });
    let text = |s: String, color: Hsla| div().flex_1().min_w_0().line_clamp(2).text_color(color).child(s);
    let line = div()
        .flex_none()
        .w_full()
        .mt(u(2.0))
        .flex()
        .items_center()
        .gap(u(12.0))
        .child(
            widgets::pill_button("check-updates", Some(icons::ICON_UPDATE), t("Check for updates"), false, !busy, Variant::Outlined).when(!busy, |b| {
                b.on_click(cx.listener(|app, _, _, cx| {
                    app.s.update_last_check = util::now_unix();
                    app.mark_settings_dirty();
                    updater::check(true, app.s.update_prereleases, Duration::ZERO);
                    cx.notify();
                }))
            }),
        );
    let line = match &st {
        State::Checking { .. } => line.child(widgets::spinner("checking", 16.0)).child(text(t("Checking...").into(), p.on_surface_variant)),
        State::UpToDate => line.child(text(t("You have the latest version.").into(), p.on_surface_variant)),
        State::Error(e) => line.child(text(e.clone(), p.error).text_size(u(12.5))),
        State::Available { release, .. } => line
            .child(div().text_color(p.primary).child(format!("{} {}", t("Version available:"), release.version)))
            .child(widgets::filled_button("update-details", t("Details...")).on_click(cx.listener(|app, _, _, cx| app.run(Cmd::ShowUpdate, cx)))),
        State::Downloading { done, total, .. } => {
            line.child(text(format!("{} {} / {}", t("Downloading"), util::format_size(*done), util::format_size(*total)), p.on_surface_variant))
        }
        State::Ready { .. } | State::Idle => line,
    };
    page.child(group(t("Updates")))
        .child(note(format!("{} {} · github.com/{}", t("Current version"), updater::current_version(), updater::REPO)))
        .child(switch(t("Check for updates automatically"), app.s.update_check, cx, |s, on| s.update_check = on))
        .child(switch(t("Include pre-releases"), app.s.update_prereleases, cx, |s, on| s.update_prereleases = on))
        .child(line)
}

#[cfg(test)]
mod tests {
    use super::parse_mb;

    #[test]
    fn index_size_typed() {
        assert_eq!(parse_mb("256"), Some(256));
        assert_eq!(parse_mb(" 1 024 "), Some(1024));
        assert_eq!(parse_mb("7"), None);
        assert_eq!(parse_mb("1048577"), None);
        assert_eq!(parse_mb("abc"), None);
    }
}
