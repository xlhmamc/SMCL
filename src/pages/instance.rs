//! 实例页：实例配置（内存/JVM/游戏参数）与模组管理。

use eframe::egui::{self, Align, Color32, Layout, Rect, ScrollArea, Sense, Ui, Vec2};

use crate::app::{App, ConfirmAction, Dialog};
use crate::services::{config, mods, system};
use crate::theme::*;
use crate::widgets::{self, Btn, BtnKind};

pub fn ui(app: &mut App, ui: &mut Ui) {
    let instance = app
        .selected_version
        .clone()
        .unwrap_or_else(|| "未选择实例".to_owned());

    ui.horizontal(|ui| {
        // 实例标识块：白底圆角 + 青色方块，与账户头像同一视觉家族
        let (tile, _) = ui.allocate_exact_size(Vec2::splat(46.0), Sense::hover());
        ui.painter().rect(
            tile,
            egui::CornerRadius::same(11),
            Color32::WHITE,
            egui::Stroke::new(1.0, LINE),
            egui::StrokeKind::Inside,
        );
        widgets::nav_icon(
            ui.painter(),
            tile.shrink(9.0),
            widgets::NavIcon::Instance,
            true,
        );
        ui.add_space(10.0);
        ui.vertical(|ui| {
            widgets::galley(ui, &instance, 22.0, NAVY, true, 420.0);
            widgets::galley(
                ui,
                &format!(
                    "工作目录：{}",
                    app.cfg.game_dir(&instance).display().to_string()
                ),
                F_CAPTION,
                MUTED_SOFT,
                false,
                620.0,
            );
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if widgets::button(ui, Btn::new("打开目录", BtnKind::Secondary).h(38.0)) {
                system::open_path(&app.cfg.game_dir(&instance));
            }
            if widgets::button(ui, Btn::new("重命名实例", BtnKind::Secondary).h(38.0)) {
                app.dialog = Dialog::RenameInstance(instance.clone());
            }
            if widgets::button(ui, Btn::new("刷新", BtnKind::Primary).h(38.0)) {
                app.refresh_mods();
                app.load_resource_packs();
                app.toast("已刷新实例信息");
            }
        });
    });
    ui.add_space(10.0);

    let mut tab = app.inst.tab;
    if widgets::tabs(ui, &["游戏配置", "模组管理"], &mut tab, 116.0) {
        app.inst.tab = tab;
        if tab == 1 {
            app.refresh_mods();
        }
    }
    ui.add_space(10.0);

    if app.inst.tab == 0 {
        game_config(app, ui);
    } else {
        mod_manager(app, ui);
    }
}

fn game_config(app: &mut App, ui: &mut Ui) {
    ScrollArea::vertical()
        .id_salt("inst_cfg")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::panel(ui, |ui| {
                ui.horizontal(|ui| {
                    widgets::section_title(ui, "实例独立设置");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let mut on = app.inst.cfg.use_custom_settings;
                        if widgets::switch(ui, &mut on) {
                            app.inst.cfg.use_custom_settings = on;
                            save_instance(app);
                        }
                        widgets::galley(
                            ui,
                            if app.inst.cfg.use_custom_settings {
                                "已启用"
                            } else {
                                "跟随全局"
                            },
                            F_CAPTION,
                            MUTED,
                            false,
                            f32::INFINITY,
                        );
                    });
                });
                ui.add_space(8.0);
                widgets::hint_wrapped(
                    ui,
                    "启用后该实例使用自己的内存与参数；关闭则沿用「设置 → 全局游戏设置」。配置文件位于实例目录的 instance_settings.json。",
                );
                ui.add_space(10.0);

                let enabled = app.inst.cfg.use_custom_settings;
                ui.add_enabled_ui(enabled, |ui| {
                    widgets::slider_row(
                        ui,
                        "最大内存 (MB)",
                        &mut app.inst.cfg.custom_memory,
                        512,
                        32768,
                        " M",
                    );
                    ui.add_space(6.0);
                    let mut jvm = app.inst.cfg.custom_jvm_args.clone();
                    let resp = widgets::field(
                        ui,
                        "JVM 附加参数",
                        &mut jvm,
                        "-XX:+UseG1GC -XX:+UnlockExperimentalVMOptions",
                    );
                    if resp.changed() {
                        app.inst.cfg.custom_jvm_args = jvm;
                        save_instance(app);
                    }
                    let mut mc = app.inst.cfg.custom_mc_args.clone();
                    let resp = widgets::field(ui, "游戏附加参数", &mut mc, "--width 1280 --height 720");
                    if resp.changed() {
                        app.inst.cfg.custom_mc_args = mc;
                        save_instance(app);
                    }
                });
            });
            ui.add_space(10.0);

            widgets::panel(ui, |ui| {
                widgets::section_title(ui, "实例信息");
                ui.add_space(8.0);
                let instance = app.inst.name.clone();
                let root = app.cfg.minecraft_root.clone();
                let json = std::path::Path::new(&root)
                    .join("versions")
                    .join(&instance)
                    .join(format!("{instance}.json"));
                let main_class = std::fs::read_to_string(&json)
                    .ok()
                    .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                    .and_then(|v| {
                        v.get("mainClass")
                            .and_then(|x| x.as_str())
                            .map(|s| s.to_owned())
                    })
                    .unwrap_or_else(|| "（缺少版本 JSON）".to_owned());
                widgets::galley(
                    ui,
                    &format!("主类：{main_class}"),
                    F_SMALL,
                    INK,
                    false,
                    ui.available_width(),
                );
                let base = system::base_version_of(&root, &instance).unwrap_or_default();
                widgets::galley(
                    ui,
                    &format!("基础版本：{base}"),
                    F_SMALL,
                    MUTED,
                    false,
                    ui.available_width(),
                );
                let (min, max, rec) = crate::services::java::java_range(&root, &instance);
                widgets::galley(
                    ui,
                    &format!("Java 建议区间：{min} ~ {max}（推荐 {rec}）"),
                    F_SMALL,
                    MUTED,
                    false,
                    ui.available_width(),
                );
                if app.inst.compat.is_fabric {
                    let loader = app.inst.compat.loader_version.clone().unwrap_or_default();
                    let ok = app.inst.compat.compatible();
                    widgets::galley(
                        ui,
                        &format!(
                            "Fabric Loader {loader} · 模组兼容性：{}",
                            if ok { "通过" } else { "存在不兼容模组" }
                        ),
                        F_SMALL,
                        if ok { MUTED } else { DANGER_TEXT },
                        !ok,
                        ui.available_width(),
                    );
                    for issue in &app.inst.compat.issues {
                        widgets::galley(
                            ui,
                            &format!(
                                " · {} {} 需要 Loader {}",
                                issue.mod_name, issue.mod_version, issue.constraint
                            ),
                            F_CAPTION,
                            DANGER_TEXT,
                            false,
                            ui.available_width(),
                        );
                    }
                }
            });
            ui.add_space(10.0);

            widgets::panel(ui, |ui| {
                widgets::section_title(ui, "快捷目录");
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    let dirs = [
                        ("实例目录", app.cfg.game_dir(&app.inst.name)),
                        ("mods", app.cfg.mods_dir(&app.inst.name)),
                        ("存档 saves", app.cfg.game_dir(&app.inst.name).join("saves")),
                        (
                            "日志 logs",
                            app.cfg.game_dir(&app.inst.name).join("logs"),
                        ),
                    ];
                    for (label, path) in dirs {
                        if widgets::button(ui, Btn::new(label, BtnKind::Secondary).h(36.0).angle(10.0)) {
                            system::open_path(&path);
                        }
                    }
                });
            });
        });
}

fn save_instance(app: &mut App) {
    // 拖动滑杆时先标记，帧末指针抬起后再落盘，避免每帧写文件
    app.inst_dirty = true;
}

fn mod_manager(app: &mut App, ui: &mut Ui) {
    let mods_dir = app.cfg.mods_dir(&app.inst.name);
    widgets::panel(ui, |ui| {
        ui.horizontal(|ui| {
            widgets::galley(
                ui,
                &format!("已安装模组（{}）", app.inst.mods.len()),
                F_HEAD,
                NAVY,
                true,
                f32::INFINITY,
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::button(ui, Btn::new("打开 mods", BtnKind::Secondary).h(32.0).small()) {
                    system::open_path(&mods_dir);
                }
                if widgets::button(ui, Btn::new("刷新", BtnKind::Ghost).h(32.0).small()) {
                    app.refresh_mods();
                }
            });
        });
        if !app.inst.status.is_empty() {
            widgets::galley(
                ui,
                &app.inst.status,
                F_CAPTION,
                if app.inst.status_error {
                    DANGER_TEXT
                } else {
                    MUTED
                },
                false,
                ui.available_width(),
            );
        }
        ui.add_space(6.0);

        let rows: Vec<(String, std::path::PathBuf, bool, u64, String)> = app
            .inst
            .mods
            .iter()
            .map(|m| {
                (
                    m.file_name.clone(),
                    m.path.clone(),
                    m.enabled,
                    m.size,
                    m.project_id.clone(),
                )
            })
            .collect();

        if rows.is_empty() {
            widgets::note(
                ui,
                "该实例还没有模组。可在「下载 → 模组」页安装，或把 jar 放进 mods 目录后刷新。",
            );
            return;
        }

        ScrollArea::vertical()
            .id_salt("mod_manager_list")
            .max_height(430.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                for (file_name, path, enabled, size, project_id) in rows {
                    let row_w = ui.available_width();
                    let name_w = (row_w - 38.0 - 10.0 - 170.0).max(160.0);
                    let (_, _) = widgets::list_row(ui, 64.0, enabled, |ui| {
                        // 图标
                        let (icon_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(38.0), Sense::hover());
                        ui.painter().rect(
                            icon_rect,
                            egui::CornerRadius::same(5),
                            Color32::from_rgb(0xe6, 0xf0, 0xf7),
                            egui::Stroke::NONE,
                            egui::StrokeKind::Inside,
                        );
                        let key = if project_id.is_empty() {
                            None
                        } else {
                            Some(format!("mod:{project_id}"))
                        };
                        match key.as_ref().and_then(|k| app.texture(k)) {
                            Some(tex) => {
                                ui.painter().image(
                                    tex.id(),
                                    icon_rect.shrink(2.0),
                                    Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)),
                                    Color32::WHITE,
                                );
                            }
                            None => {
                                // 无图标时画一个 BA 风格的小方块占位
                                let inner = icon_rect.shrink(9.0);
                                ui.painter().rect(
                                    inner,
                                    egui::CornerRadius::same(2),
                                    Color32::WHITE,
                                    egui::Stroke::new(1.2, crate::theme::ICON_BLUE),
                                    egui::StrokeKind::Inside,
                                );
                                ui.painter().line_segment(
                                    [
                                        egui::Pos2::new(inner.left() + 2.0, inner.center().y),
                                        egui::Pos2::new(inner.right() - 2.0, inner.center().y),
                                    ],
                                    egui::Stroke::new(1.2, crate::theme::CYAN),
                                );
                            }
                        }
                        ui.add_space(10.0);
                        widgets::block(ui, name_w, 38.0, |ui| {
                            widgets::galley(
                                ui,
                                &file_name,
                                F_SMALL + 0.5,
                                if enabled { INK } else { MUTED_SOFT },
                                true,
                                name_w,
                            );
                            widgets::galley(
                                ui,
                                &format!(
                                    "{}　·　{}",
                                    if enabled { "已启用" } else { "已禁用" },
                                    humans(size)
                                ),
                                F_CAPTION,
                                MUTED_SOFT,
                                false,
                                name_w,
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::button(
                                ui,
                                Btn::new("删除", BtnKind::White).h(30.0).small(),
                            ) {
                                app.confirm_action = Some(ConfirmAction::DeleteMod(path.clone()));
                                app.dialog = Dialog::Confirm {
                                    title: "删除模组".to_owned(),
                                    text: format!("确定要删除 {file_name} 吗？此操作不可撤销。"),
                                    action: ConfirmAction::DeleteMod(path.clone()),
                                };
                            }
                            let mut on = enabled;
                            if widgets::switch(ui, &mut on) {
                                match mods::toggle(&path, on) {
                                    Ok(_) => {
                                        app.inst.status = format!(
                                            "{file_name} 已{}",
                                            if on { "启用" } else { "禁用" }
                                        );
                                        app.inst.status_error = false;
                                        app.refresh_mods();
                                    }
                                    Err(e) => {
                                        app.inst.status = e;
                                        app.inst.status_error = true;
                                    }
                                }
                            }
                        });
                    });
                    ui.add_space(4.0);
                }
            });
    });
}

fn humans(size: u64) -> String {
    if size >= 1_048_576 {
        format!("{:.1} MB", size as f64 / 1_048_576.0)
    } else if size >= 1024 {
        format!("{:.0} KB", size as f64 / 1024.0)
    } else {
        format!("{size} B")
    }
}
