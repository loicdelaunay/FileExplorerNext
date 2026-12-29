//! Panel above search results: "Search deeper" (every sub-folder), the
//! "Search file contents too" switch, and for deep searches a progress bar,
//! statistics and the folders / files the threads are working on.

use crate::app::{Cmd, Shell};
use crate::deepsearch::Progress;
use crate::i18n::t;
use crate::model::Location;
use crate::ui::icons::{self, icon};
use crate::ui::theme::{u, SEMIBOLD};
use crate::ui::widgets::{self, TipExt as _, Variant};
use crate::util;
use gpui_kit::prelude::*;
use gpui_kit::{div, px, AnyElement, Context, Div, Window};

const MAX_CURRENT: usize = 4;

#[derive(Default)]
pub struct SearchUi {}

/// Height of the panel (the same while a deep search runs: no jitter as
/// threads come and go), more if a narrow window puts the controls below.
fn height(deep: bool, progress: Option<&Progress>) -> f32 {
    match progress {
        _ if !deep => 48.0,
        Some(p) if !p.finished => 48.0 + 16.0 + 22.0 + 22.0 * MAX_CURRENT as f32 + 16.0,
        _ => 48.0 + 24.0,
    }
}

/// "Search file contents too" and "Whole PC" switches, plus the "Search
/// deeper" button (also used by the empty states).
pub fn deep_controls(app: &mut Shell, _window: &mut Window, cx: &mut Context<Shell>, query: &str, show_deeper: bool) -> AnyElement {
    let (content, pc) = (app.s.search_content, app.s.search_whole_pc);
    let query = query.to_string();
    let labeled = |id: &'static str, label: &'static str, on: bool, value: fn(&mut Shell) -> &mut bool| {
        let query = query.clone();
        div()
            .id(id)
            .flex_none()
            .flex()
            .items_center()
            .gap(u(8.0))
            .whitespace_nowrap()
            .child(widgets::switch("switch", on))
            .child(label)
            .on_click(cx.listener(move |app, _, _, cx| {
                let v = value(app);
                *v = !*v;
                app.mark_settings_dirty();
                let deep_now = matches!(&app.tab().loc, Location::Search { mode, .. } if mode.deep);
                if !show_deeper && deep_now {
                    // Already a deep search: run it again with the new settings.
                    app.run(deep_search(app, &query), cx);
                }
                cx.notify();
            }))
    };
    let contents = labeled("search-contents", t("Search file contents too"), content, |app| &mut app.s.search_content);
    let whole = labeled("search-whole-pc", t("Whole PC"), pc, |app| &mut app.s.search_whole_pc);
    let deeper = show_deeper.then(|| {
        widgets::pill_button("search-deeper", Some(icons::ICON_TRAVEL_EXPLORE), t("Search deeper"), false, true, Variant::Filled)
            .tip(t("Searches every sub-folder and file (without the index)"))
            .on_click(cx.listener(move |app, _, _, cx| app.run(deep_search(app, &query), cx)))
    });
    div()
        .max_w_full()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(u(18.0))
        .gap_y(u(4.0))
        .text_size(u(13.5))
        .text_color(app.pal.on_surface)
        .child(contents)
        .child(whole)
        .children(deeper)
        .into_any_element()
}

fn deep_search(app: &Shell, query: &str) -> Cmd {
    Cmd::DeepSearch { query: query.to_string(), content: app.s.search_content, pc: app.s.search_whole_pc }
}

pub fn render(app: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> Option<AnyElement> {
    let p = app.pal;
    let tab = app.tab();
    let Location::Search { query, mode, root } = &tab.loc else { return None };
    let (query, mode) = (query.clone(), *mode);
    let root_title = if mode.pc { t("This PC").to_string() } else { root.title() };
    let progress = tab.search_progress.clone().filter(|_| mode.deep);
    let loading = tab.loading;

    // Row 1: title, switches, deeper / stop.
    let glyph = if mode.content {
        icons::ICON_MANAGE_SEARCH
    } else if mode.deep {
        icons::ICON_TRAVEL_EXPLORE
    } else {
        icons::ICON_SEARCH
    };
    let title = if mode.deep { format!("{} « {query} » · {root_title}", t("Deep search for")) } else { format!("« {query} » · {root_title}") };
    let controls = deep_controls(app, window, cx, &query, !mode.deep);
    let stop = (mode.deep && loading).then(|| {
        widgets::pill_button("search-stop", Some(icons::ICON_STOP), t("Stop"), false, true, Variant::Outlined)
            .ml(u(8.0))
            .on_click(cx.listener(|app, _, _, cx| app.run(Cmd::StopSearch, cx)))
    });
    let head = div()
        .flex_none()
        .min_h(u(36.0))
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(u(8.0))
        .gap_y(u(4.0))
        .child(icon(glyph, 20.0, p.primary))
        .child(widgets::elided(title).flex_grow(1.0).flex_basis(u(100.0)).text_size(u(13.5)).font_weight(SEMIBOLD).text_color(p.on_surface))
        .child(controls)
        .children(stop);

    let height = height(mode.deep, progress.as_ref());
    let mut panel = div().flex_none().relative().w_full().min_h(u(height)).px(u(14.0)).py(u(6.0)).flex().flex_col().child(head);
    if let Some(pr) = &progress {
        panel = progress_rows(panel, pr, &p);
    }
    Some(panel.child(div().absolute().left(u(12.0)).right(u(12.0)).bottom_0().h(px(1.0)).bg(p.outline_variant)).into_any_element())
}

/// Progress bar, statistics, and what the threads are doing.
fn progress_rows(mut panel: Div, pr: &Progress, p: &crate::ui::theme::Palette) -> Div {
    if !pr.finished {
        let fraction = (pr.dirs_found > 1).then(|| pr.fraction());
        panel = panel.child(div().flex_none().mt(u(10.0)).mb(u(4.0)).child(widgets::progress_bar("search-progress", fraction, 6.0, p.primary, p.surface_highest)));
    }
    let small = |size: f32| div().flex_none().w_full().h(u(18.0)).mt(u(6.0)).flex().items_center().text_size(u(size)).text_color(p.on_surface_variant);
    panel = panel.child(small(12.0).child(widgets::elided(statistics(pr))));
    if !pr.finished {
        for path in pr.current.iter().take(MAX_CURRENT) {
            let is_dir = crate::fs::probe::kind(std::path::Path::new(path)) == Some(crate::fs::probe::Kind::Dir);
            let (glyph, color) = if is_dir { (icons::ICON_FOLDER_OPEN, p.folder) } else { (icons::ICON_DESCRIPTION, p.on_surface_variant) };
            panel = panel.child(small(11.5).gap(u(7.0)).pl(u(1.0)).child(icon(glyph, 14.0, color)).child(widgets::elided(path.clone()).flex_1()));
        }
    }
    panel
}

fn statistics(pr: &Progress) -> String {
    let count = util::format_count;
    let mut parts = vec![
        format!("{} / {} {}", count(pr.dirs_done), count(pr.dirs_found), t("folders explored")),
        format!("{} {}", count(pr.files), t("files")),
    ];
    if pr.content {
        parts.push(format!("{} {} · {} / {}", count(pr.files_read), t("files read"), util::format_size(pr.bytes_read), util::format_size(pr.bytes_queued)));
    }
    parts.push(format!("{} {}", count(pr.matches), if pr.matches == 1 { t("result") } else { t("results") }));
    if !pr.finished {
        parts.push(format!("{} {}", pr.threads, t("threads")));
    }
    parts.push(format!("{:.1} s", pr.elapsed.as_secs_f32()));
    let text = parts.join(" · ");
    match (pr.finished, pr.stopped) {
        (false, _) => text,
        (true, true) => format!("{} · {text}", t("Search stopped")),
        (true, false) => format!("{} · {text}", t("Search complete")),
    }
}
