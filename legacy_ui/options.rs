//! Options dialog, organized in tabs like Windows "Folder Options"
//! (General / View / Search) plus Navigation, Copy, Appearance and Advanced.
//! Changes apply live; "Restore defaults" resets the current tab and
//! "Revert" restores the settings as they were when the dialog opened.

use crate::app::{App, Cmd};
use crate::i18n::{t, Lang};
use crate::model::ViewMode;
use crate::settings::{Accent, CopyEngine, OptCat, StartPage, ThemePref, ACCENTS};
use crate::ui::icons::{self, Icon};
use crate::ui::{theme, widgets};
use crate::util;
use egui::{Id, pos2, vec2, Color32, Sense, Stroke, Ui};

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

/// Material radio button row.
fn radio(ui: &mut Ui, selected: bool, label: &str, enabled: bool) -> bool {
    let p = widgets::pal();
    let w = ui.available_width();
    let (r, resp) = ui.allocate_exact_size(vec2(w, 32.0), if enabled { Sense::click() } else { Sense::hover() });
    if enabled && resp.hovered() {
        ui.painter().rect_filled(r, 8, p.hover());
    }
    let c = pos2(r.min.x + 16.0, r.center().y);
    let col = if !enabled { p.on_surface.gamma_multiply(0.38) } else if selected { p.primary } else { p.on_surface_variant };
    ui.painter().circle_stroke(c, 8.0, Stroke::new(2.0, col));
    if selected {
        ui.painter().circle_filled(c, 4.5, col);
    }
    let fg = if enabled { p.on_surface } else { p.on_surface.gamma_multiply(0.38) };
    let g = widgets::elided(ui, label, theme::body(13.5), fg, w - 44.0, 2);
    ui.painter().galley(pos2(r.min.x + 34.0, r.center().y - g.size().y / 2.0), g, fg);
    enabled && resp.clicked()
}

/// Switch row; `invert` shows the opposite of the stored value (Windows
/// wording such as "Hide extensions for known file types").
fn switch(ui: &mut Ui, label: &str, value: &mut bool, invert: bool) {
    let mut v = if invert { !*value } else { *value };
    if widgets::switch_row(ui, label, &mut v) {
        *value = if invert { !v } else { v };
    }
}

fn group(ui: &mut Ui, title: &str) {
    ui.add_space(8.0);
    widgets::section_title(ui, title);
    ui.add_space(2.0);
}

fn note(ui: &mut Ui, text: &str) {
    let p = widgets::pal();
    // Word wrap (paths use `path_note`).
    let g = widgets::elided(ui, text, theme::body(12.0), p.on_surface_variant, ui.available_width(), 4);
    let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
    ui.painter().galley(r.min, g, p.on_surface_variant);
}

fn path_note(ui: &mut Ui, text: &str) {
    let p = widgets::pal();
    let g = widgets::wrapped(ui, text, theme::body(12.0), p.on_surface_variant, ui.available_width(), 4);
    let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
    ui.painter().galley(r.min, g, p.on_surface_variant);
}

fn segmented<T: PartialEq + Copy>(ui: &mut Ui, label: &str, value: &mut T, choices: &[(T, &str)]) {
    ui.horizontal(|ui| {
        ui.set_min_height(36.0);
        ui.label(label);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            for (v, l) in choices.iter().rev() {
                let sel = *value == *v;
                let variant = if sel { widgets::Variant::Tonal } else { widgets::Variant::Text };
                if widgets::pill_button(ui, None, l, false, true, variant).clicked() {
                    *value = *v;
                }
            }
        });
    });
}

pub fn show(app: &mut App, ui: &mut Ui) -> bool {
    let p = app.pal;
    let mut close = false;
    ui.set_width(780.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(icons::ICON_TUNE.codepoint).font(icons::font(icons::ICON_TUNE, 24.0)).color(p.primary));
        ui.label(egui::RichText::new(t("Options")).font(theme::semibold(20.0)).color(p.on_surface));
    });
    ui.add_space(8.0);

    // Tabs.
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
    ui.painter().hline(bar.x_range(), bar.max.y - 0.5, Stroke::new(1.0, p.outline_variant));
    let n = OptCat::ALL.len() as f32;
    let tw = bar.width() / n;
    for (i, c) in OptCat::ALL.iter().enumerate() {
        let r = egui::Rect::from_min_size(pos2(bar.min.x + tw * i as f32, bar.min.y), vec2(tw, bar.height()));
        let resp = ui.interact(r, egui::Id::unique(("opt-tab", i)), Sense::click());
        let active = app.options_tab == *c;
        if resp.hovered() {
            ui.painter().rect_filled(r.shrink2(vec2(2.0, 2.0)), 8, p.hover());
        }
        let (label, icon) = cat_label(*c);
        let fg = if active { p.primary } else { p.on_surface_variant };
        icons::paint(ui.painter(), pos2(r.center().x, r.min.y + 13.0), icon, 18.0, fg);
        let g = widgets::elided_centered(ui, label, if active { theme::semibold(12.0) } else { theme::body(12.0) }, fg, tw - 4.0, 1);
        ui.painter().galley(pos2(widgets::center_x(&g, r.center().x), r.min.y + 24.0), g, fg);
        if active {
            let ind = egui::Rect::from_min_max(pos2(r.center().x - 24.0, r.max.y - 3.0), pos2(r.center().x + 24.0, r.max.y));
            ui.painter().rect_filled(ind, 2, p.primary);
        }
        if resp.clicked() {
            app.options_tab = *c;
        }
    }
    ui.add_space(6.0);

    let before = app.s.clone();
    const BODY_H: f32 = 470.0;
    // Same height for every tab, so the dialog doesn't jump when switching.
    ui.allocate_ui(vec2(ui.available_width(), BODY_H), |ui| {
        ui.set_min_height(BODY_H);
        egui::ScrollArea::vertical()
            .id_salt(("options-scroll", app.options_tab as u8))
            .max_height(BODY_H)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.set_max_width(ui.available_width() - 14.0);
                match app.options_tab {
                    OptCat::General => general(app, ui),
                    OptCat::View => view(app, ui),
                    OptCat::Navigation => navigation(app, ui),
                    OptCat::Search => search(app, ui),
                    OptCat::Copy => copy(app, ui),
                    OptCat::Appearance => appearance(app, ui),
                    OptCat::Advanced => advanced(app, ui),
                }
                ui.add_space(8.0);
            });
    });
    if app.s != before {
        app.settings_changed(&before);
    }

    // Footer: defaults (current tab), revert (everything since opening), close.
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let can_default = true;
        let r = widgets::pill_button(ui, Some(icons::ICON_RESTART_ALT), t("Restore defaults"), false, can_default, widgets::Variant::Outlined)
            .on_hover_text(t("Restores the default values of this tab"));
        if r.clicked() {
            let old = app.s.clone();
            app.s.reset_category(app.options_tab);
            app.settings_changed(&old);
        }
        let can_revert = app.options_snapshot.as_ref().is_some_and(|snap| *snap != app.s);
        let r = widgets::pill_button(ui, Some(icons::ICON_UNDO), t("Revert"), false, can_revert, widgets::Variant::Outlined)
            .on_hover_text(t("Cancels every change made since this window was opened"));
        if r.clicked() {
            if let Some(snap) = app.options_snapshot.clone() {
                let old = std::mem::replace(&mut app.s, snap);
                app.settings_changed(&old);
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if widgets::filled_button(ui, t("Close")).clicked() {
                close = true;
            }
        });
    });
    !close
}

fn general(app: &mut App, ui: &mut Ui) {
    let s = &mut app.s;
    group(ui, t("Open File Explorer to"));
    if radio(ui, s.start_page == StartPage::Home, t("Home"), true) {
        s.start_page = StartPage::Home;
    }
    if radio(ui, s.start_page == StartPage::ThisPc, t("This PC"), true) {
        s.start_page = StartPage::ThisPc;
    }
    group(ui, t("Browse folders"));
    if radio(ui, !s.open_folders_new_window, t("Open each folder in the same window"), true) {
        s.open_folders_new_window = false;
    }
    if radio(ui, s.open_folders_new_window, t("Open each folder in its own window"), true) {
        s.open_folders_new_window = true;
    }
    group(ui, t("Click items as follows"));
    if radio(ui, s.single_click, t("Single-click to open an item (point to select)"), true) {
        s.single_click = true;
    }
    if radio(ui, !s.single_click, t("Double-click to open an item (single-click to select)"), true) {
        s.single_click = false;
    }
    group(ui, t("Privacy"));
    switch(ui, t("Show recently used files"), &mut s.show_recent, false);
    ui.horizontal(|ui| {
        ui.label(t("Clear File Explorer history"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if widgets::outlined_button(ui, t("Clear")).clicked() {
                app.cmds.push(Cmd::ClearRecent);
                app.toast(t("History cleared"));
            }
        });
    });
    let s = &mut app.s;
    group(ui, t("Startup"));
    switch(ui, t("Restore previous tabs at startup"), &mut s.restore_tabs, false);
    switch(ui, t("Keep running in the background when closed (instant opening)"), &mut s.keep_running, false);
    // Launch at startup: the system's own setting is the source of truth.
    let id = Id::unique("startup-state");
    let now = ui.input(|i| i.time);
    let cached: Option<(f64, bool)> = ui.ctx().data(|d| d.get_temp(id));
    let mut at_startup = match cached {
        Some((at, v)) if now - at < 1.0 => v,
        _ => {
            let v = crate::platform::launch_at_startup_exe().is_some();
            ui.ctx().data_mut(|d| d.insert_temp(id, (now, v)));
            v
        }
    };
    if widgets::switch_row(ui, t("Launch at startup (in the background)"), &mut at_startup) {
        app.cmds.push(Cmd::LaunchAtStartup(at_startup));
        ui.ctx().data_mut(|d| d.remove::<(f64, bool)>(id));
    }
    let s = &mut app.s;
    group(ui, t("Delete"));
    switch(ui, t("Display delete confirmation dialog"), &mut s.confirm_delete, false);
    group(ui, t("Quick access"));
    note(ui, t("Pinned folders go to Quick access, pinned files to the favorites bar."));
    ui.add_space(4.0);
    let r = widgets::pill_button(ui, Some(icons::ICON_PUSH_PIN), t("Import pinned items from Windows Explorer"), false, cfg!(windows), widgets::Variant::Outlined);
    if r.clicked() {
        app.cmds.push(Cmd::ImportExplorerPins);
    }
    if !cfg!(windows) {
        r.on_disabled_hover_text(t("Only available on Windows"));
    }
    default_file_manager(app, ui);
}

/// Replace Windows Explorer (folders, drives, Win+E, "Show in folder") or
/// give them back; per user, or for every user with administrator rights.
fn default_file_manager(app: &mut App, ui: &mut Ui) {
    use crate::platform::DefaultScope;
    let p = app.pal;
    let can = crate::platform::can_be_default_file_manager();
    group(ui, t("Default file manager"));
    // Reading the registry is cheap, but not every frame: cache for a second.
    let id = Id::unique("dfm-state");
    let now = ui.input(|i| i.time);
    let state: Option<(f64, Option<bool>)> = ui.ctx().data(|d| d.get_temp(id));
    let scope: Option<bool> = match state {
        Some((at, v)) if now - at < 1.0 => v,
        _ => {
            let v = crate::platform::default_file_manager().map(|(_, sc)| sc == DefaultScope::Machine);
            ui.ctx().data_mut(|d| d.insert_temp(id, (now, v)));
            v
        }
    };
    let is_default = scope.is_some();
    let (icon, status) = match scope {
        Some(false) => (icons::ICON_CHECK_CIRCLE, t("File Explorer Next opens folders, drives, Win+E and \"Show in folder\" (your account).")),
        Some(true) => (icons::ICON_CHECK_CIRCLE, t("File Explorer Next opens folders, drives, Win+E and \"Show in folder\" for every user.")),
        None => (icons::ICON_INFO, t("Windows Explorer opens folders, drives and Win+E.")),
    };
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(icon.codepoint).font(icons::font(icon, 18.0)).color(if is_default { p.primary } else { p.on_surface_variant }));
        let g = widgets::elided(ui, status, theme::body(13.5), p.on_surface, ui.available_width(), 2);
        let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
        ui.painter().galley(r.min, g, p.on_surface);
    });
    ui.add_space(4.0);
    let mut clicked: Option<(bool, bool)> = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        // Split button: main part = for my account, arrow = choose the scope.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 1.0;
            let r = widgets::pill_button(ui, Some(icons::ICON_FOLDER_OPEN), t("Use File Explorer Next by default"), false, can, widgets::Variant::Filled);
            if r.clicked() {
                clicked = Some((true, false));
            }
            if !can {
                r.on_disabled_hover_text(t("Only available on Windows"));
            }
            let arrow = widgets::pill_button(ui, Some(icons::ICON_ARROW_DROP_DOWN), "", false, can, widgets::Variant::Filled)
                .on_hover_text(t("Choose: your account only, or every user (administrator)"));
            egui::Popup::menu(&arrow).show(|ui| {
                widgets::menu_frame(ui, 320.0);
                if widgets::menu_item(ui, Some(icons::ICON_PERSON), t("For my account (no administrator rights)"), None, true).clicked() {
                    clicked = Some((true, false));
                }
                if widgets::menu_item(ui, Some(icons::ICON_ADMIN_PANEL_SETTINGS), t("For every user (administrator)..."), None, true).clicked() {
                    clicked = Some((true, true));
                }
            });
        });
        let r2 = widgets::pill_button(ui, Some(icons::ICON_UNDO), t("Restore Windows Explorer"), false, can && is_default, widgets::Variant::Outlined);
        if r2.clicked() {
            clicked = Some((false, false));
        }
    });
    if let Some((set, machine)) = clicked {
        app.cmds.push(Cmd::DefaultFileManager { set, machine });
        ui.ctx().data_mut(|d| d.remove::<(f64, Option<bool>)>(id));
    }
    note(
        ui,
        t("Your account: no administrator rights needed; also opens \"Show in folder\" from Chrome and other apps. Every user: asks for administrator rights. Keep the exe where it is (updates keep its place); restore Windows Explorer before deleting it."),
    );
}

fn view(app: &mut App, ui: &mut Ui) {
    let s = &mut app.s;
    group(ui, t("Folder views"));
    ui.horizontal(|ui| {
        ui.set_min_height(36.0);
        ui.label(t("Default view for folders"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            egui::ComboBox::from_id_salt("default-view")
                .selected_text(s.default_view.label())
                .width(200.0)
                .show_ui(ui, |ui| {
                    for m in ViewMode::ALL {
                        ui.selectable_value(&mut s.default_view, m, m.label());
                    }
                });
        });
    });
    switch(ui, t("Sort files and folders together (folders are not grouped first)"), &mut s.folders_first, true);
    group(ui, t("Files and folders"));
    switch(ui, t("Show hidden files, folders and drives"), &mut s.show_hidden, false);
    switch(ui, t("Hide protected operating system files"), &mut s.show_protected_os, true);
    switch(ui, t("Hide extensions for known file types"), &mut s.show_extensions, true);
    switch(ui, t("Use check boxes to select items"), &mut s.checkboxes, false);
    switch(ui, t("Decrease space between items (compact view)"), &mut s.compact, false);
    switch(ui, t("Always show icons, never thumbnails"), &mut s.thumbnails, true);
    switch(ui, t("Display file icon on thumbnails"), &mut s.file_icon_on_thumbs, false);
    switch(ui, t("Show previews of pictures in folder icons"), &mut s.folder_previews, false);
    if cfg!(windows) {
        switch(ui, t("Use system file icons"), &mut s.system_icons, false);
    }
    switch(ui, t("Display the full path in the title bar"), &mut s.full_path_in_title, false);
    switch(ui, t("Show drive letters"), &mut s.show_drive_letters, false);
    switch(ui, t("Hide empty drives"), &mut s.hide_empty_drives, false);
    switch(ui, t("Show pop-up description for folder and desktop items"), &mut s.show_tooltips, false);
    switch(ui, t("Show preview handlers in preview pane"), &mut s.preview_handlers, false);
    segmented(
        ui,
        t("PDF preview quality"),
        &mut s.pdf_quality,
        &[(0, t("Fast")), (1, t("Normal")), (2, t("High")), (3, t("Maximum"))],
    );
    switch(ui, t("Show status bar"), &mut s.show_status_bar, false);
    switch(ui, t("Show encrypted or compressed NTFS files in color"), &mut s.color_compressed, false);
    group(ui, t("When typing into list view"));
    if radio(ui, !s.typing_selects, t("Automatically type into the Search Box"), true) {
        s.typing_selects = false;
    }
    if radio(ui, s.typing_selects, t("Select the typed item in the view"), true) {
        s.typing_selects = true;
    }
}

fn navigation(app: &mut App, ui: &mut Ui) {
    let s = &mut app.s;
    group(ui, t("Navigation pane"));
    switch(ui, t("Show the navigation pane"), &mut s.nav_pane, false);
    switch(ui, t("Show favorites at the top"), &mut s.fav_bar, false);
    switch(ui, t("Expand to open folder"), &mut s.expand_to_open_folder, false);
    note(ui, t("Favorites are added with a right-click on a file or folder > Add to favorites."));
}

fn search(app: &mut App, ui: &mut Ui) {
    let p = app.pal;
    {
        let s = &mut app.s;
        group(ui, t("How to search"));
        switch(ui, t("Don't use the index when searching for system files"), &mut s.search_use_index, true);
        group(ui, t("When searching non-indexed locations"));
        switch(ui, t("Include system directories"), &mut s.search_system_dirs, false);
    }
    group(ui, t("Search index"));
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
    ui.label(egui::RichText::new(status).color(p.on_surface_variant));
    if st.limited {
        ui.label(
            egui::RichText::new(t("Size limit reached: some locations are only partly indexed (searches there walk the disk)."))
                .font(theme::body(12.0))
                .color(p.error),
        );
    }
    ui.add_space(4.0);
    index_limit(app, ui);
    ui.add_space(6.0);
    ui.label(t("Indexed locations"));
    let mut remove = None;
    for (i, r) in app.s.index_roots.iter().enumerate() {
        ui.horizontal(|ui| {
            icons::paint(ui.painter(), ui.cursor().min + vec2(10.0, 12.0), icons::filled(icons::ICON_FOLDER), 18.0, p.folder);
            ui.add_space(24.0);
            let g = widgets::elided(ui, &r.to_string_lossy(), theme::body(13.5), p.on_surface, ui.available_width() - 40.0, 1);
            let (rr, _) = ui.allocate_exact_size(g.size(), Sense::hover());
            ui.painter().galley(rr.min, g, p.on_surface);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::icon_button_sized(ui, icons::ICON_CLOSE, 28.0, 16.0, t("Remove"), true, false).clicked() {
                    remove = Some(i);
                }
            });
        });
    }
    if let Some(i) = remove {
        app.s.index_roots.remove(i);
    }
    if app.s.index_roots.is_empty() {
        note(ui, t("No indexed location: searches walk the disk."));
    }
    ui.add_space(4.0);
    add_index_folder(app, ui);
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        if let Some(cur) = app.tab().loc.path().map(|x| x.to_path_buf()) {
            if widgets::outlined_button(ui, t("Add current folder")).clicked() {
                let msg = add_index_root(app, cur);
                ui.ctx().data_mut(|d| d.insert_temp(Id::unique("index-add-msg"), msg));
            }
        }
        if widgets::outlined_button(ui, t("Rebuild index")).clicked() {
            crate::index::rebuild();
        }
    });
}

/// Adds a folder to the indexed locations; returns an error message if refused.
pub fn add_index_root(app: &mut App, path: std::path::PathBuf) -> Option<String> {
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

/// Typed path / Browse... / drives.
fn add_index_folder(app: &mut App, ui: &mut Ui) {
    let p = app.pal;
    let text_id = Id::unique("index-add-text");
    let msg_id = Id::unique("index-add-msg");
    let mut text: String = ui.ctx().data(|d| d.get_temp(text_id)).unwrap_or_default();
    let mut msg: Option<String> = ui.ctx().data(|d| d.get_temp(msg_id)).unwrap_or_default();
    let mut add: Option<std::path::PathBuf> = None;
    ui.horizontal(|ui| {
        let browse = crate::platform::has_folder_picker();
        let w = ui.available_width() - if browse { 230.0 } else { 110.0 };
        let resp = ui.add(
            egui::TextEdit::singleline(&mut text)
                .desired_width(w)
                .hint_text(if cfg!(windows) { "D:\\Projets" } else { "~/Projets" }),
        );
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if widgets::filled_button_enabled(ui, t("Add"), !text.trim().is_empty()).clicked() || (enter && !text.trim().is_empty()) {
            add = Some(util::expand_user_path(text.trim()));
        }
        if browse && widgets::outlined_button(ui, t("Browse...")).clicked() {
            if let Some(dir) = crate::platform::pick_folder(t("Folder to index")) {
                add = Some(dir);
            }
        }
    });
    // Whole drives.
    let drives: Vec<std::path::PathBuf> = crate::deepsearch::whole_pc_roots()
        .into_iter()
        .filter(|d| !app.s.index_roots.iter().any(|r| util::paths_equal(r, d)))
        .collect();
    if !drives.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new(t("Whole drive:")).font(theme::body(12.0)).color(p.on_surface_variant));
            for d in drives {
                let label = format!("+ {}", d.display());
                if widgets::pill_button(ui, Some(icons::ICON_HARD_DRIVE), &label, false, true, widgets::Variant::Text).clicked() {
                    add = Some(d);
                }
            }
        });
    }
    if let Some(path) = add {
        msg = add_index_root(app, path);
        if msg.is_none() {
            text.clear();
        }
    }
    if let Some(m) = &msg {
        ui.label(egui::RichText::new(m).font(theme::body(12.0)).color(p.error));
    }
    ui.ctx().data_mut(|d| {
        d.insert_temp(text_id, text);
        d.insert_temp(msg_id, msg);
    });
}

/// Maximum size of the index, typed in MB.
fn index_limit(app: &mut App, ui: &mut Ui) {
    let p = app.pal;
    let mut limited = app.s.index_max_mb > 0;
    if widgets::switch_row(ui, t("Limit the size of the index"), &mut limited) {
        app.s.index_max_mb = if limited { 256 } else { 0 };
    }
    if app.s.index_max_mb == 0 {
        return;
    }
    let id = Id::unique("index-max-mb");
    let mut text: String = ui
        .ctx()
        .data(|d| d.get_temp::<String>(id))
        .unwrap_or_else(|| app.s.index_max_mb.to_string());
    let mut invalid = false;
    ui.horizontal(|ui| {
        ui.set_min_height(34.0);
        ui.label(t("Maximum size"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(t("MB"));
            let resp = ui.add(egui::TextEdit::singleline(&mut text).desired_width(90.0).align(egui::Align2::RIGHT_CENTER));
            let commit = resp.lost_focus() || (resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
            match text.trim().replace([' ', '\u{a0}'], "").parse::<u64>() {
                Ok(v) if (8..=1_048_576).contains(&v) => {
                    if commit && v != app.s.index_max_mb {
                        app.s.index_max_mb = v;
                    }
                }
                _ => invalid = !text.trim().is_empty(),
            }
            if !resp.has_focus() && !invalid {
                text = app.s.index_max_mb.to_string();
            }
        });
    });
    if invalid {
        ui.label(egui::RichText::new(t("Enter a number of MB between 8 and 1048576.")).font(theme::body(12.0)).color(p.error));
    }
    let entries = app.s.index_max_mb * 1_000_000 / 70;
    note(
        ui,
        &format!(
            "{} {} {}. {}",
            t("Approximately"),
            util::format_count(entries),
            t("files and folders"),
            t("The index is rebuilt when the limit changes.")
        ),
    );
    ui.ctx().data_mut(|d| d.insert_temp(id, text));
}

fn copy(app: &mut App, ui: &mut Ui) {
    let win = crate::platform::has_shell_transfer();
    let s = &mut app.s;
    group(ui, t("Copy engine"));
    if radio(ui, s.copy_engine == CopyEngine::Builtin, t("Built-in engine (pause, resume, verify, retry failed files)"), true) {
        s.copy_engine = CopyEngine::Builtin;
    }
    if radio(ui, s.copy_engine == CopyEngine::Windows, t("Windows engine (same dialogs as File Explorer)"), win) {
        s.copy_engine = CopyEngine::Windows;
    }
    if !win {
        note(ui, t("The Windows engine is only available on Windows."));
    }
    let builtin = s.copy_engine == CopyEngine::Builtin;
    group(ui, t("Built-in engine"));
    ui.add_enabled_ui(builtin, |ui| {
        switch(ui, t("Verify files after copying (CRC32)"), &mut s.copy_verify, false);
        switch(ui, t("On error, skip the file and continue (retry at the end)"), &mut s.copy_skip_errors, false);
        switch(ui, t("Queue transfers (one at a time)"), &mut s.copy_queue, false);
        switch(ui, t("Keep modification dates"), &mut s.copy_keep_dates, false);
        switch(ui, t("Resume interrupted transfers at next start"), &mut s.copy_resume, false);
        segmented(
            ui,
            t("Buffer size"),
            &mut s.copy_buffer_kb,
            &[(1024, "1 Mo"), (4096, "4 Mo"), (16384, "16 Mo"), (65536, "64 Mo")],
        );
    });
    note(ui, t("During a transfer: pause / resume, skip the current file, cancel, and see the list of files. Failed files can be retried at the end."));

    let cores = crate::ui::compressdlg::cores();
    group(ui, t("Parallel copy"));
    ui.add_enabled_ui(builtin, |ui| {
        switch(ui, t("Copy several files of the same transfer at the same time"), &mut s.copy_parallel, false);
        ui.add_enabled_ui(s.copy_parallel, |ui| {
            slider_row(ui, t("Files copied at the same time"), &mut s.copy_parallel_threads, 2..=(cores * 2).clamp(8, 64));
        });
    });
    note(ui, t("Faster with many small files, SSDs and network drives. On a single hard disk (HDD), one file at a time is often faster. Moves stay sequential."));

    group(ui, t("Compression"));
    let mut all = s.compress_threads == 0;
    if widgets::switch_row(ui, t("Use all processor cores"), &mut all) {
        s.compress_threads = if all { 0 } else { (cores / 2).max(1) };
    }
    if !all {
        slider_row(ui, t("Processor cores used"), &mut s.compress_threads, 1..=cores.max(1));
    }
    note(ui, t("ZIP compresses the files of an archive in parallel, one per thread; 7z splits the data into LZMA2 blocks compressed in parallel. Can also be changed in the Compress dialog."));

    group(ui, t("Deletion"));
    switch(ui, t("Built-in delete engine (faster than Windows)"), &mut s.delete_fast, false);
    note(ui, t("Recycle Bin: items go straight into the Recycle Bin of their drive, instantly even for a huge folder (Windows first goes through all the content). Permanent delete and emptying the Recycle Bin: several threads, no counting first. Network or removable drives go through Windows. File in use: the error names the program that keeps it open."));
}

fn slider_row(ui: &mut Ui, label: &str, value: &mut usize, range: std::ops::RangeInclusive<usize>) {
    *value = (*value).clamp(*range.start(), *range.end());
    ui.horizontal(|ui| {
        ui.set_min_height(36.0);
        ui.label(label);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().slider_width = 200.0;
            ui.add(egui::Slider::new(value, range).show_value(true));
        });
    });
}

fn appearance(app: &mut App, ui: &mut Ui) {
    let p = app.pal;
    let s = &mut app.s;
    group(ui, t("Appearance"));
    segmented(
        ui,
        t("Theme"),
        &mut s.theme,
        &[(ThemePref::System, t("System default")), (ThemePref::Light, t("Light")), (ThemePref::Dark, t("Dark"))],
    );
    ui.horizontal(|ui| {
        ui.set_min_height(36.0);
        ui.label(t("Accent color"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for &(r, g, b) in ACCENTS.iter().rev() {
                let sel = s.accent == Accent::Rgb(r, g, b);
                let (rect, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                ui.painter().circle_filled(rect.center(), 12.0, Color32::from_rgb(r, g, b));
                if sel {
                    ui.painter().circle_stroke(rect.center(), 12.5, Stroke::new(2.5, p.on_surface));
                }
                if resp.clicked() {
                    s.accent = Accent::Rgb(r, g, b);
                }
            }
            if cfg!(windows) {
                let sel = s.accent == Accent::System;
                let v = if sel { widgets::Variant::Tonal } else { widgets::Variant::Text };
                if widgets::pill_button(ui, Some(icons::ICON_PALETTE), "Windows", false, true, v).clicked() {
                    s.accent = Accent::System;
                }
            }
        });
    });
    segmented(
        ui,
        t("Language"),
        &mut s.lang,
        &[(None, t("Automatic")), (Some(Lang::En), "English"), (Some(Lang::Fr), "Français")],
    );
    segmented(ui, t("UI scale"), &mut s.ui_scale, &[(0.9, "90%"), (1.0, "100%"), (1.1, "110%"), (1.25, "125%")]);
    text_rendering(app, ui);
}

fn advanced(app: &mut App, ui: &mut Ui) {
    let p = app.pal;
    updates(app, ui);
    graphics(app, ui);
    group(ui, t("Database"));
    let db_path = crate::db::path().map(|p| p.display().to_string()).unwrap_or_default();
    path_note(ui, &format!("{} ({})", db_path, util::format_size(crate::db::db_file_size())));
    group(ui, t("Cache"));
    ui.label(egui::RichText::new(format!("{} {}", util::format_count(app.thumb_count.max(0) as u64), t("thumbnails cached"))).color(p.on_surface_variant));
    ui.add_space(4.0);
    if widgets::outlined_button(ui, t("Clear thumbnail cache")).clicked() {
        crate::db::send(crate::db::DbCmd::ClearThumbs);
        crate::thumbs::clear_memory();
        app.thumb_count = 0;
    }
    group(ui, t("Error log"));
    let path = crate::crash::log_path().unwrap_or_default();
    // Read again now and then, not at every frame.
    let id = Id::unique("crash-count");
    let now = ui.input(|i| i.time);
    let count = match ui.ctx().data(|d| d.get_temp::<(f64, usize)>(id)) {
        Some((at, n)) if now - at < 2.0 => n,
        _ => {
            let n = crate::crash::entries().len();
            ui.ctx().data_mut(|d| d.insert_temp(id, (now, n)));
            n
        }
    };
    if count == 0 {
        note(ui, t("No internal error recorded."));
    } else {
        path_note(ui, &format!("{} ({count})", path.display()));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if widgets::outlined_button(ui, t("Open the log")).clicked() {
                app.open_file(&path);
            }
            ui.add_space(6.0);
            if widgets::outlined_button(ui, t("Clear the log")).clicked() {
                let _ = std::fs::remove_file(&path);
                ui.ctx().data_mut(|d| d.insert_temp(id, (now, 0usize)));
            }
        });
    }
    group(ui, t("About"));
    note(ui, &format!("File Explorer Next {}", env!("CARGO_PKG_VERSION")));
}

/// Graphics card used to draw the window (applies after a restart).
fn graphics(app: &mut App, ui: &mut Ui) {
    use crate::gpu::Kind;
    use crate::settings::GpuMode;
    let p = app.pal;
    group(ui, t("Graphics card"));
    if !cfg!(feature = "wgpu") {
        note(ui, t("This build draws with OpenGL: the graphics card is chosen by the system."));
        return;
    }
    let adapters = crate::gpu::adapters();
    let s = &mut app.s;
    let modes = [
        (GpuMode::Auto, t("Automatic (chosen by the system)")),
        (GpuMode::LowPower, t("Power saving (integrated graphics card)")),
        (GpuMode::HighPerformance, t("High performance (dedicated graphics card)")),
    ];
    for (mode, label) in modes {
        if radio(ui, s.gpu_mode == mode, label, true) {
            s.gpu_mode = mode;
        }
    }
    for g in &adapters {
        let kind = match g.kind {
            Kind::Dedicated => t("dedicated"),
            Kind::Integrated => t("integrated"),
            Kind::Software => t("software, without graphics card"),
            Kind::Virtual => t("virtual"),
            Kind::Other => "",
        };
        let mut label = g.name.clone();
        if !kind.is_empty() {
            label = format!("{label} · {kind}");
        }
        label = format!("{label} · {}", g.backends.join(", "));
        if radio(ui, s.gpu_mode == GpuMode::Named && s.gpu_name == g.name, &label, true) {
            s.gpu_mode = GpuMode::Named;
            s.gpu_name = g.name.clone();
        }
    }
    if s.gpu_mode == GpuMode::Named && !adapters.iter().any(|g| g.name == s.gpu_name) {
        // Chosen card no longer there (driver, removed eGPU): automatic.
        radio(ui, true, &format!("{} · {}", s.gpu_name, t("not found, automatic choice")), false);
    }
    if let Some((name, backend)) = crate::gpu::in_use() {
        note(ui, &format!("{} {name} ({backend})", t("In use:")));
    }
    note(ui, t("Automatic follows the system's choice (Windows: Settings > System > Display > Graphics). Takes effect after a restart."));
    if crate::gpu::needs_restart(s.gpu_mode, &s.gpu_name) {
        let busy = crate::fs::ops::active().iter().any(|o| !o.lock().finished);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(t("Restart to use this graphics card.")).color(p.primary));
            ui.add_space(8.0);
            let resp = widgets::pill_button(ui, Some(icons::ICON_RESTART_ALT), t("Restart now"), false, !busy, widgets::Variant::Tonal);
            let resp = if busy { resp.on_disabled_hover_text(t("Wait for the transfers in progress to finish.")) } else { resp };
            if resp.clicked() {
                app.cmds.push(Cmd::Restart);
            }
        });
    }
}

/// Updates from the GitHub releases.
fn updates(app: &mut App, ui: &mut Ui) {
    use crate::updater::{self, State};
    let p = app.pal;
    group(ui, t("Updates"));
    note(ui, &format!("{} {} · github.com/{}", t("Current version"), updater::current_version(), updater::REPO));
    ui.add_space(4.0);
    switch(ui, t("Check for updates automatically"), &mut app.s.update_check, false);
    switch(ui, t("Include pre-releases"), &mut app.s.update_prereleases, false);
    ui.add_space(2.0);
    let st = updater::state();
    ui.horizontal(|ui| {
        let busy = matches!(st, State::Checking { .. } | State::Downloading { .. } | State::Ready { .. });
        if widgets::pill_button(ui, Some(icons::ICON_UPDATE), t("Check for updates"), false, !busy, widgets::Variant::Outlined).clicked() {
            app.s.update_last_check = util::now_unix();
            app.mark_settings_dirty();
            updater::check(true, app.s.update_prereleases, std::time::Duration::ZERO);
        }
        ui.add_space(6.0);
        match &st {
            State::Checking { .. } => {
                ui.add(egui::Spinner::new().size(16.0));
                ui.label(egui::RichText::new(t("Checking...")).color(p.on_surface_variant));
            }
            State::UpToDate => {
                ui.label(egui::RichText::new(t("You have the latest version.")).color(p.on_surface_variant));
            }
            State::Error(e) => {
                let g = widgets::elided(ui, e, theme::body(12.5), p.error, ui.available_width(), 2);
                let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
                ui.painter().galley(r.min, g, p.error);
            }
            State::Available { release, .. } => {
                ui.label(egui::RichText::new(format!("{} {}", t("Version available:"), release.version)).color(p.primary));
                if widgets::filled_button(ui, t("Details...")).clicked() {
                    app.cmds.push(Cmd::ShowUpdate);
                }
            }
            State::Downloading { done, total, .. } => {
                ui.label(egui::RichText::new(format!("{} {} / {}", t("Downloading"), util::format_size(*done), util::format_size(*total))).color(p.on_surface_variant));
            }
            State::Ready { .. } | State::Idle => {}
        }
    });
}

fn text_rendering(app: &mut App, ui: &mut Ui) {
    use crate::ui::textrender::TextRendering;
    let p = app.pal;
    group(ui, t("Text rendering"));
    for r in TextRendering::ALL {
        let (label, sub) = match r {
            TextRendering::System => (t("System (Windows settings)"), t("ClearType when it is enabled in Windows, with its contrast")),
            TextRendering::ClearType => ("ClearType", t("Crisp, aligned on pixels, slightly darker")),
            TextRendering::Smooth => (t("Smooth"), t("Softer shapes, sub-pixel positioning")),
            TextRendering::Sharp => (t("Sharp (pixel perfect)"), t("Strongest pixel alignment, like font smoothing off")),
            TextRendering::Unhinted => (t("Unhinted"), t("Shapes exactly as designed, no pixel alignment")),
        };
        if radio(ui, app.s.text_rendering == r, &format!("{label} \u{2014} {sub}"), true) {
            app.s.text_rendering = r;
        }
    }
    // Sample in the current rendering.
    ui.add_space(4.0);
    egui::Frame::new().fill(p.surface_lowest).corner_radius(10).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(egui::RichText::new("Explorateur de fichiers — Documents  ·  Téléchargements  ·  1 234 Ko").font(theme::body(13.0)).color(p.on_surface));
        ui.label(egui::RichText::new("The quick brown fox jumps over the lazy dog 0123456789").font(theme::body(11.5)).color(p.on_surface_variant));
    });
}
