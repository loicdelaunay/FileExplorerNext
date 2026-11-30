//! Fonts: the system UI font (Segoe UI on Windows) is loaded synchronously
//! (one small file); large CJK / symbol fallbacks are read on a background
//! thread and added when ready, so startup stays instant.

use crate::ui::theme::FONT_SEMIBOLD;
use egui::{FontData, FontDefinitions, FontFamily, FontInsert, InsertFontFamily};
use std::sync::Arc;

fn read_first(cands: Vec<std::path::PathBuf>) -> Option<Vec<u8>> {
    cands.into_iter().find_map(|p| std::fs::read(p).ok())
}

pub fn install(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();
    let mut prop = defs
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    if let Some(bytes) = read_first(crate::platform::ui_font_candidates()) {
        defs.font_data.insert("ui".into(), Arc::new(FontData::from_owned(bytes)));
        prop.insert(0, "ui".into());
    }
    let mut semi = prop.clone();
    if let Some(bytes) = read_first(crate::platform::semibold_font_candidates()) {
        defs.font_data
            .insert("ui-semibold".into(), Arc::new(FontData::from_owned(bytes)));
        semi.insert(0, "ui-semibold".into());
    }
    defs.families.insert(FontFamily::Proportional, prop);
    defs.families
        .insert(FontFamily::Name(FONT_SEMIBOLD.into()), semi);
    ctx.set_fonts(defs);
    egui_material_icons::initialize(ctx);

    std::thread::Builder::new()
        .name("fonts".into())
        .spawn(|| {
            let mut list = Vec::new();
            for (i, (path, index)) in crate::platform::fallback_font_candidates().into_iter().enumerate() {
                if let Ok(bytes) = std::fs::read(&path) {
                    list.push((format!("fallback-{i}"), bytes, index));
                }
            }
            if !list.is_empty() {
                crate::events::emit(crate::events::AppEvent::Fonts(list));
            }
        })
        .ok();
}

pub fn add_fallbacks(ctx: &egui::Context, list: Vec<(String, Vec<u8>, u32)>) {
    for (name, bytes, index) in list {
        let mut data = FontData::from_owned(bytes);
        data.index = index;
        ctx.add_font(FontInsert::new(
            &name,
            data,
            vec![
                InsertFontFamily {
                    family: FontFamily::Proportional,
                    priority: egui::FontPriority::Lowest,
                },
                InsertFontFamily {
                    family: FontFamily::Name(FONT_SEMIBOLD.into()),
                    priority: egui::FontPriority::Lowest,
                },
            ],
        ));
    }
}
