//! 实例页：游戏配置、模组管理（含更新）、存档、崩溃诊断、实例维护。

use std::path::PathBuf;

use eframe::egui::{self, Align, Color32, Layout, Rect, ScrollArea, Sense, Stroke, Ui, Vec2};

use crate::app::{App, ConfirmAction, Dialog};
use crate::services::{launch, mods, script, system, worlds};
use crate::theme::*;
use crate::widgets::{self, Btn, BtnKind, Icon};

pub fn ui(app: &mut App, ui: &mut Ui) {
    let instance = app
        .selected_version
        .clone()
        .unwrap_or_else(|| "未选择实例".to_owned());

    ui.horizontal(|ui| {
        // 实例标识块：优先使用实例目录里的 icon.png
        let icon_key = format!("inst:{instance}");
        if app.texture(&icon_key).is_none() {
            if let Some(bytes) = system::instance_icon(&app.cfg.game_dir(&instance)) {
                app.ensure_icon(ui.ctx(), &icon_key, &bytes);
            }
        }
        let (tile, _) = ui.allocate_exact_size(Vec2::splat(46.0), Sense::hover());
        ui.painter().rect(
            tile,
            egui::CornerRadius::same(11),
            Color32::WHITE,
            egui::Stroke::new(1.0, LINE),
            egui::StrokeKind::Inside,
        );
        match app.texture(&icon_key) {
            Some(tex) => {
                ui.painter().image(
                    tex.id(),
                    tile.shrink(2.0),
                    Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            None => {
                widgets::nav_icon(
                    ui.painter(),
                    tile.shrink(9.0),
                    widgets::NavIcon::Instance,
                    true,
                );
            }
        }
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
                app.load_instance_resources();
                app.load_worlds();
                app.analyze_crash();
                app.toast("已刷新实例信息");
            }
        });
    });
    ui.add_space(10.0);

    let mut tab = app.inst.tab;
    if widgets::tabs(ui, &["游戏配置", "模组管理", "资源包", "存档", "诊断"], &mut tab, 98.0) {
        app.inst.tab = tab;
        match tab {
            1 => app.refresh_mods(),
            2 => app.load_instance_resources(),
            3 => {
                if !app.inst.worlds_loaded {
                    app.load_worlds();
                }
            }
            4 => {
                if !app.inst.crash_checked {
                    app.analyze_crash();
                }
            }
            _ => {}
        }
    }
    ui.add_space(10.0);

    match app.inst.tab {
        0 => game_config(app, ui),
        1 => mod_manager(app, ui),
        2 => resources_view(app, ui),
        3 => world_list(app, ui),
        _ => crash_view(app, ui),
    }
}

// ---------------------------------------------------------------- 游戏配置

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

                    ui.add_space(8.0);
                    widgets::galley(ui, "JVM 参数预设", F_CAPTION, MUTED_SOFT, false, f32::INFINITY);
                    let presets = ["g1", "zgc", "vanilla", "custom"];
                    let labels = ["G1GC 推荐", "ZGC 低停顿", "仅默认", "自定义"];
                    let mut current = presets
                        .iter()
                        .position(|p| *p == app.inst.cfg.jvm_preset)
                        .unwrap_or(0);
                    if widgets::segmented(ui, "jvm_preset", &labels, &mut current, 392.0) {
                        app.inst.cfg.jvm_preset = presets[current].to_owned();
                        save_instance(app);
                    }
                    widgets::hint_wrapped(
                        ui,
                        match presets[current] {
                            "g1" => "G1GC：G1 堆分区 + 20% 预留，适合大多数整合包（推荐）。",
                            "zgc" => "ZGC：低停顿垃圾回收，适合大内存与高刷环境（需要 Java 15+）。",
                            "vanilla" => "仅默认：除 -Xmx 外不追加任何 GC 参数。",
                            _ => "自定义：只在下方「JVM 附加参数」里填写的内容会生效。",
                        },
                    );

                    ui.add_space(8.0);
                    widgets::galley(ui, "游戏窗口", F_CAPTION, MUTED_SOFT, false, f32::INFINITY);
                    // 预设尺寸：快速套用常见分辨率，避免手动输入
                    ui.horizontal(|ui| {
                        let presets = [
                            ("跟随游戏内设置", 0, 0),
                            ("854×480", 854, 480),
                            ("1280×720", 1280, 720),
                            ("1920×1080", 1920, 1080),
                        ];
                        for (label, w, h) in presets {
                            let selected = app.inst.cfg.window_width == w
                                && app.inst.cfg.window_height == h;
                            if widgets::chip(ui, label, selected)
                                && !selected
                            {
                                app.inst.cfg.window_width = w;
                                app.inst.cfg.window_height = h;
                                save_instance(app);
                            }
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let mut w_str = app.inst.cfg.window_width.to_string();
                        let mut h_str = app.inst.cfg.window_height.to_string();
                        let mut fs = app.inst.cfg.fullscreen;
                        // 两个输入框使用固定宽高，保证尺寸与基线一致
                        let r1 = widgets::field_fixed(ui, "宽", &mut w_str, "854", 120.0, 58.0);
                        let r2 = widgets::field_fixed(ui, "高", &mut h_str, "480", 120.0, 58.0);
                        if r1.changed() {
                            if let Ok(v) = w_str.trim().parse::<i32>() {
                                app.inst.cfg.window_width = v.clamp(0, 7680);
                                save_instance(app);
                            }
                        }
                        if r2.changed() {
                            if let Ok(v) = h_str.trim().parse::<i32>() {
                                app.inst.cfg.window_height = v.clamp(0, 4320);
                                save_instance(app);
                            }
                        }
                        if widgets::checkbox(ui, &mut fs, "全屏启动") {
                            app.inst.cfg.fullscreen = fs;
                            save_instance(app);
                        }
                    });
                    widgets::hint_wrapped(ui, "宽高留 0 表示沿用游戏内视频设置；全屏时忽略宽高。");
                });
            });
            ui.add_space(10.0);

            maintenance(app, ui);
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
                if let Some((kind, ver)) =
                    system::loader_version_of_instance(&root, &instance)
                {
                    widgets::galley(
                        ui,
                        &format!("加载器：{kind} {ver}"),
                        F_SMALL,
                        MUTED,
                        false,
                        ui.available_width(),
                    );
                }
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
                        (
                            "崩溃报告",
                            app.cfg.game_dir(&app.inst.name).join("crash-reports"),
                        ),
                        ("备份 backups", app.cfg.game_dir(&app.inst.name).join("backups")),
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

/// 实例维护：完整性检查/修复 + 导出启动脚本。
fn maintenance(app: &mut App, ui: &mut Ui) {
    widgets::panel(ui, |ui| {
        widgets::panel_header(ui, "实例维护", |ui| {
            if widgets::button(
                ui,
                Btn::new(
                    if app.inst.integrity_busy {
                        "检查中..."
                    } else {
                        "完整性检查"
                    },
                    BtnKind::Primary,
                )
                .h(32.0)
                .small()
                .enabled(!app.inst.integrity_busy),
            ) {
                app.check_integrity();
            }
            let can_repair = app
                .inst
                .integrity
                .as_ref()
                .map(|r| !r.missing.is_empty())
                .unwrap_or(false)
                && !app.inst.integrity_busy;
            if widgets::button(
                ui,
                Btn::new("修复缺失", BtnKind::Secondary)
                    .h(32.0)
                    .small()
                    .enabled(can_repair),
            ) {
                app.repair_integrity();
            }
            if widgets::button(
                ui,
                Btn::new("导出启动脚本", BtnKind::Secondary)
                    .h(32.0)
                    .small()
                    .icon(Icon::Download),
            ) {
                export_script(app);
            }
        });
        ui.add_space(6.0);
        widgets::hint_wrapped(
            ui,
            "核对客户端 Jar、依赖库、资源索引与资源对象（只读本地，不联网）；缺失项可一键补齐。启动脚本会用当前参数生成 .sh / .bat。",
        );

        ui.add_space(8.0);
        // 第二行：整合包与实例操作
        ui.horizontal(|ui| {
            if widgets::button(
                ui,
                Btn::new("导入整合包", BtnKind::Secondary)
                    .h(32.0)
                    .small()
                    .icon(Icon::Plus),
            ) {
                app.dialog = Dialog::ImportPack {
                    dir: crate::services::config::base_dir()
                        .join("modpacks")
                        .display()
                        .to_string(),
                    path: String::new(),
                    error: String::new(),
                    busy: false,
                };
            }
            if widgets::button(
                ui,
                Btn::new("导出整合包", BtnKind::Secondary)
                    .h(32.0)
                    .small()
                    .icon(Icon::Download),
            ) {
                app.export_modpack();
            }
            if widgets::button(ui, Btn::new("复制实例", BtnKind::Secondary).h(32.0).small()) {
                app.duplicate_instance(app.inst.name.clone());
            }
            if widgets::button(ui, Btn::new("删除实例", BtnKind::White).h(32.0).small()) {
                let name = app.inst.name.clone();
                app.confirm_action = Some(ConfirmAction::DeleteInstance(name.clone()));
                app.dialog = Dialog::Confirm {
                    title: "删除实例".to_owned(),
                    text: format!(
                        "确定删除实例「{name}」吗？存档、模组与配置会一起删除，且不可恢复（可先备份存档或导出整合包）。"
                    ),
                    action: ConfirmAction::DeleteInstance(name),
                };
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !app.docker.status.is_empty() && app.busy {
                    widgets::galley(
                        ui,
                        &app.docker.status,
                        F_CAPTION,
                        MUTED,
                        false,
                        ui.available_width() - 10.0,
                    );
                }
            });
        });

        if app.inst.integrity_busy {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                widgets::spinner(ui, 16.0, MUTED);
                widgets::galley(
                    ui,
                    "正在核对本地文件...",
                    F_CAPTION,
                    MUTED,
                    false,
                    ui.available_width() - 24.0,
                );
            });
            return;
        }

        let Some(report) = app.inst.integrity.clone() else {
            return;
        };
        ui.add_space(8.0);
        if report.is_ok() {
            ui.horizontal(|ui| {
                let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                widgets::glyph(ui.painter(), icon_rect, Icon::Check, OK_TEXT);
                widgets::galley(
                    ui,
                    &format!("通过：已核对 {} 个文件，未发现缺失", report.checked),
                    F_SMALL,
                    OK_TEXT,
                    true,
                    ui.available_width() - 24.0,
                );
            });
        } else {
            let mut line = format!("已核对 {} 个文件，缺失 {}", report.checked, report.missing.len());
            for (kind, count) in report.summary() {
                line.push_str(&format!("　·　{kind} {count}"));
            }
            widgets::galley(
                ui,
                &line,
                F_SMALL,
                if report.missing.is_empty() { MUTED } else { DANGER_TEXT },
                true,
                ui.available_width(),
            );
            for note in &report.notes {
                widgets::galley(ui, &format!("· {note}"), F_CAPTION, MUTED, false, ui.available_width());
            }
            ui.add_space(4.0);
            ScrollArea::vertical()
                .id_salt("integrity_list")
                .max_height(150.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    for item in report.missing.iter().take(40) {
                        ui.horizontal(|ui| {
                            widgets::badge(ui, item.kind, CHIP_BG, MUTED);
                            widgets::galley(ui, &item.label, F_CAPTION, INK, false, ui.available_width() - 80.0);
                        });
                    }
                    if report.missing.len() > 40 {
                        widgets::galley(
                            ui,
                            &format!("… 另有 {} 个文件", report.missing.len() - 40),
                            F_CAPTION,
                            MUTED_SOFT,
                            false,
                            f32::INFINITY,
                        );
                    }
                });
            app.progress_bar(ui);
        }
    });
}

fn export_script(app: &mut App) {
    let Some(java) = app.cfg.selected_java_path.clone() else {
        app.toast("请先选择 Java 运行时");
        return;
    };
    let Some(account) = app.cfg.selected_account().cloned() else {
        app.toast("请先选择游戏账户");
        return;
    };
    let instance = app.inst.name.clone();
    let req = launch::LaunchRequest {
        cfg: app.cfg.clone(),
        instance_cfg: app.inst.cfg.clone(),
        account,
        instance: instance.clone(),
        java,
    };
    let mut lines = Vec::new();
    match launch::build(req, &mut lines) {
        Ok(plan) => {
            let dir = app.cfg.game_dir(&instance);
            match script::export(&plan, &dir, &instance) {
                Ok(path) => {
                    app.toast(format!("已导出：{}", path.file_name().unwrap_or_default().to_string_lossy()));
                    app.log(format!("启动脚本已导出到 {}", path.display()));
                }
                Err(e) => {
                    app.toast(format!("导出失败：{e}"));
                    app.log_error(format!("导出启动脚本失败：{e}"));
                }
            }
        }
        Err(e) => {
            app.toast(format!("无法生成启动参数：{e}"));
            app.log_error(format!("导出脚本失败：{e}"));
        }
    }
}

fn save_instance(app: &mut App) {
    // 拖动滑杆时先标记，帧末指针抬起后再落盘，避免每帧写文件
    app.inst_dirty = true;
}

// ---------------------------------------------------------------- 模组管理

fn mod_manager(app: &mut App, ui: &mut Ui) {
    let mods_dir = app.cfg.mods_dir(&app.inst.name);
    let panel_h = ui.available_height().max(340.0);
    widgets::panel_fill(ui, panel_h, |ui| {
        widgets::panel_header(
            ui,
            &format!("已安装模组（{}）", app.inst.mods.len()),
            |ui| {
                if widgets::button(
                    ui,
                    Btn::new(
                        if app.inst.updates_busy {
                            "检查中..."
                        } else {
                            "检查更新"
                        },
                        BtnKind::Primary,
                    )
                    .h(32.0)
                    .small()
                    .icon(Icon::Refresh)
                    .enabled(!app.inst.updates_busy),
                ) {
                    app.check_mod_updates();
                }
                if widgets::button(ui, Btn::new("打开 mods", BtnKind::Secondary).h(32.0).small()) {
                    system::open_path(&mods_dir);
                }
                if widgets::icon_button(ui, Icon::Refresh, BtnKind::Ghost, 32.0) {
                    app.refresh_mods();
                }
            },
        );

        if !app.inst.updates.is_empty() && !app.inst.updates_busy {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                widgets::badge(
                    ui,
                    &format!("{} 个可更新", app.inst.updates.len()),
                    Color32::from_rgb(0xff, 0xf3, 0xcf),
                    Color32::from_rgb(0x8a, 0x63, 0x0a),
                );
                if widgets::button(ui, Btn::new("全部更新", BtnKind::Accent).h(30.0).small()) {
                    app.apply_all_updates();
                }
                widgets::galley(
                    ui,
                    "逐条点击右侧「更新」可保留禁用状态",
                    F_CAPTION,
                    MUTED_SOFT,
                    false,
                    f32::INFINITY,
                );
            });
        }
        if app.inst.updates_busy {
            ui.add_space(6.0);
            if app.busy {
                let label = if app.docker.status.is_empty() {
                    "正在与 Modrinth 比对版本...".to_owned()
                } else {
                    app.docker.status.clone()
                };
                widgets::progress_labelled_ex(
                    ui,
                    app.docker.progress,
                    &label,
                    app.docker.progress_indeterminate,
                );
            } else {
                ui.horizontal(|ui| {
                    widgets::spinner(ui, 14.0, MUTED);
                    widgets::galley(
                        ui,
                        "正在与 Modrinth 比对版本...",
                        F_CAPTION,
                        MUTED,
                        false,
                        ui.available_width() - 22.0,
                    );
                });
            }
        }
        if app.inst.updates_checked && !app.inst.updates_busy && app.inst.updates_skipped > 0 {
            ui.add_space(4.0);
            widgets::galley(
                ui,
                &format!(
                    "已跳过 {} 个未收录于 Modrinth 的模组",
                    app.inst.updates_skipped
                ),
                F_CAPTION,
                MUTED_SOFT,
                false,
                ui.available_width(),
            );
        }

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

        let rows: Vec<(String, PathBuf, bool, u64, String)> = app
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
        let updates = app.inst.updates.clone();

        if rows.is_empty() {
            widgets::note(
                ui,
                "该实例还没有模组。可在「下载 → 资源」页安装，或把 jar 放进 mods 目录后刷新。",
            );
            return;
        }

        // 列表占满面板剩余空间；模组很多时在这块区域内部滚动，
        // 模组较少时也不会把白色面板缩成一小块。
        let list_h = ui.available_height().max(180.0);
        ScrollArea::vertical()
            .id_salt("mod_manager_list")
            .max_height(list_h)
            .min_scrolled_height(list_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                for (file_name, path, enabled, size, project_id) in rows {
                    let row_w = ui.available_width();
                    let name_w = (row_w - 38.0 - 10.0 - 250.0).max(160.0);
                    let update = updates.iter().find(|u| u.path == path).cloned();
                    let block_h = widgets::line_height(ui, F_SMALL + 0.5)
                        + widgets::line_height(ui, F_CAPTION)
                        + 3.0;
                    let row_h = (block_h + 18.0).max(62.0);
                    let (_, _) = widgets::list_row_styled(ui, row_h, false, enabled, |ui| {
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
                                let inner = icon_rect.shrink(9.0);
                                ui.painter().rect(
                                    inner,
                                    egui::CornerRadius::same(2),
                                    Color32::WHITE,
                                    egui::Stroke::new(1.2, ICON_BLUE),
                                    egui::StrokeKind::Inside,
                                );
                                ui.painter().line_segment(
                                    [
                                        egui::Pos2::new(inner.left() + 2.0, inner.center().y),
                                        egui::Pos2::new(inner.right() - 2.0, inner.center().y),
                                    ],
                                    egui::Stroke::new(1.2, CYAN),
                                );
                            }
                        }
                        ui.add_space(10.0);
                        widgets::block(ui, name_w, block_h, |ui| {
                            widgets::ellipsized(
                                ui,
                                &file_name,
                                F_SMALL + 0.5,
                                if enabled { INK } else { MUTED_SOFT },
                                true,
                                name_w,
                            );
                            widgets::ellipsized(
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
                            if let Some(update) = &update {
                                if widgets::button(
                                    ui,
                                    Btn::new("更新", BtnKind::Accent).h(30.0).small(),
                                ) {
                                    app.apply_mod_update(update.clone());
                                }
                                widgets::badge(
                                    ui,
                                    &format!("→ {}", update.latest_version),
                                    Color32::from_rgb(0xff, 0xf3, 0xcf),
                                    Color32::from_rgb(0x8a, 0x63, 0x0a),
                                );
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

// ---------------------------------------------------------------- 资源包 / 光影

fn resources_view(app: &mut App, ui: &mut Ui) {
    let game_dir = app.cfg.game_dir(&app.inst.name);
    ScrollArea::vertical()
        .id_salt("inst_resources")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            resource_section(
                app,
                ui,
                "资源包",
                "resourcepacks",
                true,
            );
            ui.add_space(10.0);
            resource_section(app, ui, "光影包", "shaderpacks", false);
            let _ = game_dir;
        });
}

fn resource_section(app: &mut App, ui: &mut Ui, title: &str, folder: &str, is_pack: bool) {
    let dir = app.cfg.game_dir(&app.inst.name).join(folder);
    let entries = if is_pack {
        app.inst.resourcepacks.clone()
    } else {
        app.inst.shaderpacks.clone()
    };
    widgets::panel(ui, |ui| {
        widgets::panel_header(ui, &format!("{title}（{}）", entries.len()), |ui| {
            if widgets::button(ui, Btn::new("打开目录", BtnKind::Secondary).h(32.0).small()) {
                system::open_path(&dir);
            }
            if widgets::icon_button(ui, Icon::Refresh, BtnKind::Ghost, 32.0) {
                app.load_instance_resources();
            }
        });
        ui.add_space(4.0);
        if entries.is_empty() {
            widgets::note(
                ui,
                &format!("{folder}/ 目录为空。可在「下载 → 资源」页把类型切到{}后安装。",
                    if is_pack { "资源包" } else { "光影" }),
            );
            return;
        }
        ScrollArea::vertical()
            .id_salt(if is_pack { "rp_list" } else { "sh_list" })
            .max_height(300.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                for entry in entries {
                    let row_w = ui.available_width();
                    let name_w = (row_w - 250.0).max(160.0);
                    let block_h = widgets::line_height(ui, F_SMALL + 0.5)
                        + widgets::line_height(ui, F_CAPTION)
                        + 3.0;
                    let row_h = (block_h + 18.0).max(52.0);
                    let (_, _) = widgets::list_row(ui, row_h, entry.enabled, |ui| {
                        widgets::block(ui, name_w, block_h, |ui| {
                            widgets::ellipsized(
                                ui,
                                &entry.file_name,
                                F_SMALL + 0.5,
                                if entry.enabled { INK } else { MUTED_SOFT },
                                true,
                                name_w,
                            );
                            widgets::ellipsized(
                                ui,
                                &format!(
                                    "{}　·　{}",
                                    if entry.enabled { "已启用" } else { "已禁用" },
                                    humans(entry.size)
                                ),
                                F_CAPTION,
                                MUTED_SOFT,
                                false,
                                name_w,
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::button(ui, Btn::new("删除", BtnKind::White).h(30.0).small()) {
                                app.confirm_action = Some(ConfirmAction::DeleteMod(entry.path.clone()));
                                app.dialog = Dialog::Confirm {
                                    title: format!("删除{title}"),
                                    text: format!("确定删除 {} 吗？", entry.file_name),
                                    action: ConfirmAction::DeleteMod(entry.path.clone()),
                                };
                            }
                            let mut on = entry.enabled;
                            if widgets::switch(ui, &mut on) {
                                match mods::toggle(&entry.path, on) {
                                    Ok(_) => {
                                        app.load_instance_resources();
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
        widgets::hint_wrapped(
            ui,
            "启用/禁用通过重命名 `.disabled` 实现；游戏内「选项 → 资源包」里仍可调整顺序与最终启用状态。",
        );
    });
}

// ---------------------------------------------------------------- 存档

fn world_list(app: &mut App, ui: &mut Ui) {
    widgets::panel(ui, |ui| {
        widgets::panel_header(
            ui,
            &format!("存档（{}）", app.inst.worlds.len()),
            |ui| {
                if widgets::button(ui, Btn::new("备份全部", BtnKind::Primary).h(32.0).small()) {
                    backup_all(app);
                }
                if widgets::button(ui, Btn::new("打开 saves", BtnKind::Secondary).h(32.0).small()) {
                    system::open_path(&app.cfg.game_dir(&app.inst.name).join("saves"));
                }
                if widgets::icon_button(ui, Icon::Refresh, BtnKind::Ghost, 32.0) {
                    app.load_worlds();
                }
            },
        );
        ui.add_space(4.0);
        if !app.inst.worlds_loaded {
            ui.horizontal(|ui| {
                widgets::spinner(ui, 14.0, MUTED);
                widgets::galley(
                    ui,
                    "正在读取存档...",
                    F_CAPTION,
                    MUTED,
                    false,
                    ui.available_width() - 22.0,
                );
            });
            return;
        }
        if app.inst.worlds.is_empty() {
            widgets::note(
                ui,
                "该实例还没有存档。进入游戏创建世界后点击刷新即可在这里备份。",
            );
            return;
        }

        let list = app.inst.worlds.clone();
        ScrollArea::vertical()
            .id_salt("world_list")
            .max_height(430.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                for world in list {
                    let row_w = ui.available_width();
                    let text_w = (row_w - 46.0 - 12.0 - 220.0).max(160.0);
                    let block_h = widgets::line_height(ui, F_SMALL + 1.0)
                        + widgets::line_height(ui, F_CAPTION)
                        + 3.0;
                    let row_h = (block_h + 20.0).max(64.0);
                    let (_, _) = widgets::list_row(ui, row_h, false, |ui| {
                        let (icon_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
                        ui.painter().rect(
                            icon_rect,
                            egui::CornerRadius::same(6),
                            Color32::from_rgb(0xe6, 0xf0, 0xf7),
                            egui::Stroke::new(1.0, LINE_SOFT),
                            egui::StrokeKind::Inside,
                        );
                        let key = format!("world:{}", world.folder);
                        match app.texture(&key) {
                            Some(tex) => {
                                ui.painter().image(
                                    tex.id(),
                                    icon_rect.shrink(1.0),
                                    Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)),
                                    Color32::WHITE,
                                );
                            }
                            None => {
                                widgets::glyph(
                                    ui.painter(),
                                    icon_rect.shrink(12.0),
                                    Icon::Folder,
                                    ICON_BLUE,
                                );
                            }
                        }
                        ui.add_space(12.0);
                        widgets::block(ui, text_w, block_h, |ui| {
                            ui.horizontal(|ui| {
                                let name_w = if world.locked { text_w - 70.0 } else { text_w };
                                widgets::ellipsized(
                                    ui,
                                    &world.name,
                                    F_SMALL + 1.0,
                                    NAVY,
                                    true,
                                    name_w.max(60.0),
                                );
                                if world.locked {
                                    widgets::badge(
                                        ui,
                                        "锁定中",
                                        Color32::from_rgb(0xff, 0xe8, 0xe8),
                                        DANGER_TEXT,
                                    );
                                }
                            });
                            widgets::ellipsized(
                                ui,
                                &format!(
                                    "{}　·　{}　·　{}　·　{}",
                                    if world.version.is_empty() {
                                        "未知版本"
                                    } else {
                                        &world.version
                                    },
                                    world.game_mode,
                                    worlds::format_last_played(world.last_played),
                                    worlds::human_size(world.size)
                                ),
                                F_CAPTION,
                                MUTED_SOFT,
                                false,
                                text_w,
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::button(ui, Btn::new("删除", BtnKind::White).h(30.0).small()) {
                                app.confirm_action = Some(ConfirmAction::DeleteWorld(
                                    world.dir.clone(),
                                ));
                                app.dialog = Dialog::Confirm {
                                    title: "删除存档".to_owned(),
                                    text: format!(
                                        "确定删除存档「{}」吗？建议先备份。",
                                        world.name
                                    ),
                                    action: ConfirmAction::DeleteWorld(world.dir.clone()),
                                };
                            }
                            if widgets::button(
                                ui,
                                Btn::new("备份", BtnKind::Secondary).h(30.0).small(),
                            ) {
                                backup_one(app, world.clone());
                            }
                        });
                    });
                    ui.add_space(4.0);
                }
            });
        widgets::hint_wrapped(
            ui,
            "备份以 zip 写入实例目录的 backups/，文件名带时间戳，可直接复制到其他实例使用。",
        );
    });
}

fn backup_one(app: &mut App, world: worlds::WorldInfo) {
    let game_dir = app.cfg.game_dir(&app.inst.name);
    match worlds::backup(&world, &game_dir) {
        Ok(path) => {
            app.toast(format!(
                "已备份：{}",
                path.file_name().unwrap_or_default().to_string_lossy()
            ));
            app.log(format!("存档备份完成：{}", path.display()));
        }
        Err(e) => {
            app.toast(format!("备份失败：{e}"));
            app.log_error(format!("存档备份失败：{e}"));
        }
    }
}

fn backup_all(app: &mut App) {
    let game_dir = app.cfg.game_dir(&app.inst.name);
    let list = app.inst.worlds.clone();
    let mut ok = 0;
    let mut err = 0;
    for world in &list {
        match worlds::backup(world, &game_dir) {
            Ok(path) => {
                ok += 1;
                app.log(format!("存档备份完成：{}", path.display()));
            }
            Err(e) => {
                err += 1;
                app.log_error(format!("备份「{}」失败：{e}", world.name));
            }
        }
    }
    app.toast(format!("备份完成：成功 {ok} 个，失败 {err} 个"));
}

// ---------------------------------------------------------------- 诊断

fn crash_view(app: &mut App, ui: &mut Ui) {
    widgets::panel(ui, |ui| {
        widgets::panel_header(ui, "崩溃诊断", |ui| {
            if widgets::button(ui, Btn::new("重新分析", BtnKind::Primary).h(32.0).small()) {
                app.inst.crash_checked = false;
                app.analyze_crash();
            }
            if widgets::button(ui, Btn::new("打开崩溃报告", BtnKind::Secondary).h(32.0).small()) {
                system::open_path(&app.cfg.game_dir(&app.inst.name).join("crash-reports"));
            }
            if widgets::button(ui, Btn::new("打开日志", BtnKind::Secondary).h(32.0).small()) {
                system::open_path(&app.cfg.game_dir(&app.inst.name).join("logs"));
            }
        });
        ui.add_space(4.0);

        if !app.inst.crash_checked {
            ui.horizontal(|ui| {
                widgets::spinner(ui, 14.0, MUTED);
                widgets::galley(
                    ui,
                    "正在读取最近的崩溃报告...",
                    F_CAPTION,
                    MUTED,
                    false,
                    ui.available_width() - 22.0,
                );
            });
            return;
        }
        let Some(analysis) = app.inst.crash.clone() else {
            widgets::note(
                ui,
                "没有找到崩溃报告或游戏日志。启动一次游戏后再来查看，或直接打开日志目录手动分析。",
            );
            return;
        };

        ui.horizontal(|ui| {
            widgets::badge(ui, &analysis.modified, CHIP_BG, MUTED);
            ui.add_space(6.0);
            widgets::galley(
                ui,
                &analysis.source,
                F_CAPTION,
                MUTED_SOFT,
                false,
                ui.available_width() - 40.0,
            );
        });
        ui.add_space(8.0);

        ScrollArea::vertical()
            .id_salt("crash_findings")
            .max_height(420.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                for finding in &analysis.findings {
                    let frame = egui::Frame::new()
                        .fill(Color32::from_rgb(0xfb, 0xfd, 0xff))
                        .stroke(Stroke::new(1.0, LINE_SOFT))
                        .corner_radius(egui::CornerRadius::same(R_SM))
                        .inner_margin(Vec2::new(12.0, 10.0));
                    frame.show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let (icon_rect, _) =
                                ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                            widgets::glyph(
                                ui.painter(),
                                icon_rect,
                                Icon::Info,
                                Color32::from_rgb(0xa4, 0x76, 0x1a),
                            );
                            widgets::galley(ui, &finding.title, F_SMALL + 1.0, NAVY, true, 420.0);
                        });
                        ui.add_space(4.0);
                        widgets::galley(
                            ui,
                            &finding.advice,
                            F_SMALL,
                            INK,
                            false,
                            ui.available_width(),
                        );
                        if !finding.evidence.is_empty() {
                            ui.add_space(6.0);
                            let code = egui::Frame::new()
                                .fill(Color32::from_rgb(0xf1, 0xf6, 0xfa))
                                .corner_radius(egui::CornerRadius::same(3))
                                .inner_margin(Vec2::new(8.0, 6.0));
                            code.show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                for line in &finding.evidence {
                                    widgets::galley(
                                        ui,
                                        line,
                                        F_CAPTION,
                                        Color32::from_rgb(0x45, 0x53, 0x62),
                                        false,
                                        ui.available_width(),
                                    );
                                }
                            });
                        }
                    });
                    ui.add_space(6.0);
                }
                if !analysis.excerpt.is_empty() {
                    widgets::galley(
                        ui,
                        "报告摘录",
                        F_CAPTION,
                        MUTED_SOFT,
                        true,
                        f32::INFINITY,
                    );
                    let code = egui::Frame::new()
                        .fill(Color32::from_rgb(0xf3, 0xf8, 0xfc))
                        .stroke(Stroke::new(1.0, LINE_SOFT))
                        .corner_radius(egui::CornerRadius::same(R_SM))
                        .inner_margin(Vec2::new(10.0, 8.0));
                    code.show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        for line in &analysis.excerpt {
                            widgets::galley(
                                ui,
                                line,
                                F_MONO,
                                Color32::from_rgb(0x45, 0x53, 0x62),
                                false,
                                ui.available_width(),
                            );
                        }
                    });
                }
            });
        widgets::hint_wrapped(
            ui,
            "诊断基于本地崩溃报告与日志特征匹配，结论仅供参考；完整报告仍在 crash-reports/ 内。",
        );
    });
}
