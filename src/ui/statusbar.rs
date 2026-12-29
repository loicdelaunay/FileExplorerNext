//! Status bar: item counts, selection size, index state, view toggles.

use crate::app::{Cmd, Shell};
use crate::i18n::t;
use crate::model::{Location, ViewMode};
use crate::ui::icons::{self, Icon};
use crate::ui::theme::u;
use crate::ui::widgets;
use crate::util;
use gpui_kit::prelude::*;
use gpui_kit::{div, AnyElement, Context, Window};

pub const HEIGHT: f32 = 30.0;

pub fn render(app: &mut Shell, _window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    let p = app.pal;
    let tab = app.tab();
    let browsing = !matches!(tab.loc, Location::Home | Location::ThisPc);
    let mode = tab.mode;
    let mut texts = Vec::new();
    if browsing {
        let n = tab.view.len();
        let mut txt = format!("{} {}", util::format_count(n as u64), if n == 1 { t("item") } else { t("items") });
        if tab.loading && (tab.loc.is_search() || matches!(tab.loc, Location::Gallery)) {
            txt = format!("{txt} · {}", t("Searching..."));
        } else if tab.from_index {
            txt = format!("{txt} · {}", t("from index"));
        }
        texts.push(txt);
        if tab.sel_count > 0 {
            let sum = tab.sel_summary();
            let label = if tab.sel_count == 1 { t("item selected") } else { t("items selected") };
            let mut s = format!("{} {label}", util::format_count(tab.sel_count as u64));
            if sum.files > 0 {
                s = format!("{s}  {}", util::format_size(sum.size));
            }
            texts.push(s);
        }
    } else if matches!(tab.loc, Location::ThisPc) {
        let n = app.drives.len() + crate::fs::known::known_folders().len();
        texts.push(format!("{n} {}", t("items")));
    }
    let st = crate::index::status();
    let index = (st.total > 0 && st.crawling.is_none()).then(|| format!("{} · {} {}", t("Index ready"), util::format_count(st.total as u64), t("files indexed")));

    let toggle = |id: &'static str, i: Icon, label: &str, m: ViewMode| {
        widgets::icon_button_sized(id, i, 26.0, 16.0, label, browsing, mode == m).when(browsing, |b| b.on_click(cx.listener(move |app, _, _, cx| app.run(Cmd::SetView(m), cx))))
    };
    div()
        .flex_none()
        .w_full()
        .h(u(HEIGHT))
        .px(u(16.0))
        .flex()
        .items_center()
        .gap(u(14.0))
        .bg(p.bg)
        .text_size(u(12.0))
        .text_color(p.on_surface_variant)
        .whitespace_nowrap()
        .children(texts.into_iter().map(|s| div().flex_none().child(s)))
        .child(div().flex_1())
        .children(index.map(|s| widgets::elided(s).text_size(u(11.0)).text_color(p.on_surface_variant.opacity(0.8))))
        .child(
            div()
                .flex_none()
                .flex()
                .gap(u(2.0))
                .child(toggle("view-details", icons::ICON_VIEW_HEADLINE, t("Details"), ViewMode::Details))
                .child(toggle("view-icons", icons::ICON_GRID_VIEW, t("Large icons"), ViewMode::LargeIcons)),
        )
        .into_any_element()
}
