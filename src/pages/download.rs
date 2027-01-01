//! 下载页：Minecraft 版本安装（原版/Fabric/Forge）、资源下载（模组/资源包/光影）、整合包、Java。

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use eframe::egui::{self, Align, Color32, Layout, Rect, ScrollArea, Sense, Ui, Vec2};

use crate::app::{App, DetailState, Dialog, DlTab, Event};
use crate::services::config::LauncherConfig;
use crate::services::download::{self, Downloader};
use crate::services::{loader, modrinth, mods, system};
use crate::theme::*;
use crate::widgets::{self, Btn, BtnKind, Icon};

pub fn ui(app: &mut App, ui: &mut Ui) {
    ui.horizontal(|ui| {
        let labels = ["Minecraft", "资源", "整合包", "Java"];
        let mut current = match app.dl_tab {
            DlTab::Minecraft => 0,
            DlTab::Mods => 1,
            DlTab::Modpack => 2,
            DlTab::Java => 3,
        };
        if widgets::tabs(ui, &labels, &mut current, 108.0) {
            let next = match current {
                0 => DlTab::Minecraft,
                1 => DlTab::Mods,
                2 => DlTab::Modpack,
                _ => DlTab::Java,
            };
            if next != app.dl_tab {
                app.browser.invalidate_search();
                app.dl_tab = next;
            }
            match app.dl_tab {
                DlTab::Minecraft => {
                    if app.docker.mc.is_empty() {
                        app.load_manifest();
                    }
                }
                DlTab::Mods | DlTab::Modpack => {}
                DlTab::Java => {
                    if app.java_list.is_empty() {
                        app.refresh_java();
                    }
                }
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if !app.docker.status.is_empty() {
                let color = if app.docker.status_error {
                    DANGER_TEXT
                } else {
                    MUTED
                };
                widgets::galley(ui, &app.docker.status, F_CAPTION, color, false, 420.0);
            }
        });
    });
    ui.add_space(10.0);

    // 资源/整合包页签的安装任务在页面顶部显示带标签的进度条
    if matches!(app.dl_tab, DlTab::Mods | DlTab::Modpack)
        && (app.docker.installing || app.busy)
    {
        widgets::progress_labelled_ex(
            ui,
            app.docker.progress,
            &app.docker.status,
            app.docker.progress_indeterminate,
        );
        ui.add_space(10.0);
    }

    match app.dl_tab {
        DlTab::Minecraft => minecraft(app, ui),
        DlTab::Mods => resource_browser(app, ui),
        DlTab::Modpack => modpack_browser(app, ui),
        DlTab::Java => java_tab(app, ui),
    }
}

// ---------------------------------------------------------------- Minecraft

fn minecraft(app: &mut App, ui: &mut Ui) {
    let cols = widgets::columns_rects(ui, 372.0, 18.0);
    if cols.stacked {
        widgets::column(ui, cols.full, |ui| {
            version_list(app, ui);
            ui.add_space(10.0);
            install_config(app, ui);
        });
    } else {
        widgets::column(ui, cols.left, |ui| version_list(app, ui));
        widgets::column(ui, cols.right, |ui| install_config(app, ui));
        ui.allocate_rect(cols.full, Sense::hover());
    }
}

fn version_list(app: &mut App, ui: &mut Ui) {
    let page_h = ui.available_height();
    widgets::panel(ui, |ui| {
        ui.set_min_height((page_h - 36.0).max(340.0));
        ui.horizontal(|ui| {
            widgets::galley(ui, "Minecraft 正式版", F_HEAD, NAVY, true, f32::INFINITY);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::button(ui, Btn::new("刷新", BtnKind::Ghost).h(30.0).small()) {
                    app.docker.mc.clear();
                    app.load_manifest();
                }
            });
        });
        ui.add_space(6.0);
        let mut filter = app.docker.mc_filter.clone();
        let resp = widgets::field(ui, "", &mut filter, "搜索版本号，例如 1.20.1");
        if resp.changed() {
            app.docker.mc_filter = filter.clone();
        }
        ui.add_space(6.0);

        // 筛选 chip：全部 / 未安装
        ui.horizontal(|ui| {
            if widgets::chip(ui, "全部版本", app.docker.only_installed_filter == 0) {
                app.docker.only_installed_filter = 0;
            }
            if widgets::chip(ui, "仅未安装", app.docker.only_installed_filter == 1) {
                app.docker.only_installed_filter = 1;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                widgets::galley(
                    ui,
                    &format!("{} 个实例", app.versions.len()),
                    F_CAPTION,
                    MUTED_SOFT,
                    false,
                    f32::INFINITY,
                );
            });
        });
        ui.add_space(6.0);

        let needle = app.docker.mc_filter.trim().to_lowercase();
        let installed: Vec<String> = app.versions.clone();
        let items: Vec<(String, String, bool)> = app
            .docker
            .mc
            .iter()
            .filter(|v| needle.is_empty() || v.id.to_lowercase().contains(&needle))
            .filter(|v| {
                app.docker.only_installed_filter == 0
                    || !installed.iter().any(|i| i == &v.id)
            })
            .take(400)
            .map(|v| {
                let present = installed.iter().any(|i| i == &v.id);
                (v.id.clone(), v.release_time.clone(), present)
            })
            .collect();

        if items.is_empty() {
            ui.add_space(8.0);
            widgets::note(ui, "版本清单尚未就绪，或没有匹配的版本。可点击「刷新」重新获取。");
            return;
        }

        let list_h = (ui.available_height() - 40.0).max(260.0);
        ScrollArea::vertical()
            .id_salt("mc_version_list")
            .max_height(list_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                for (id, time, present) in items {
                    let selected = app.docker.mc_selected.as_deref() == Some(id.as_str());
                    let (resp, _) = widgets::list_row(ui, 46.0, selected, |ui| {
                        widgets::galley(ui, &id, 15.0, NAVY, true, 150.0);
                        ui.add_space(8.0);
                        widgets::galley(ui, &short_date(&time), F_CAPTION, MUTED_SOFT, false, 80.0);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if selected {
                                widgets::badge(ui, "已选中", CYAN, NAVY);
                            } else if present {
                                widgets::badge(ui, "已安装", Color32::from_rgb(0xe3, 0xf6, 0xea), OK_TEXT);
                            }
                        });
                    });
                    if resp.clicked() {
                        app.docker.mc_selected = Some(id);
                    }
                    ui.add_space(4.0);
                }
            });
    });
}

fn short_date(time: &str) -> String {
    time.split('T').next().unwrap_or(time).to_owned()
}

fn install_config(app: &mut App, ui: &mut Ui) {
    widgets::panel(ui, |ui| {
        widgets::section_title(ui, "安装配置");
        ui.add_space(10.0);
        match &app.docker.mc_selected {
            Some(id) => {
                widgets::galley(
                    ui,
                    &format!("目标版本：{id}"),
                    F_SMALL,
                    INK,
                    true,
                    ui.available_width(),
                );
            }
            None => {
                widgets::note(ui, "在左侧选择要安装的 Minecraft 版本。");
                return;
            }
        }
        ui.add_space(10.0);

        // 加载器选择卡（带说明的模式选择）
        widgets::galley(ui, "模组加载器", F_CAPTION, MUTED_SOFT, false, f32::INFINITY);
        ui.add_space(4.0);
        let loaders = [
            ("原版", "无修改的官方客户端"),
            ("Fabric", "轻量、更新快的现代加载器"),
            ("Forge", "传统大型模组生态（1.20.1 及以下主选）"),
            ("NeoForge", "Forge 分支，1.20.2+ 新模组主流"),
            ("Quilt", "Fabric 兼容的新一代加载器"),
        ];
        for (i, (name, desc)) in loaders.iter().enumerate() {
            let selected = app.docker.loader == i;
            let (resp, _) = widgets::list_row(ui, 52.0, selected, |ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        widgets::galley(ui, name, F_BODY, if selected { NAVY } else { INK }, true, 120.0);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if selected {
                                widgets::badge(ui, "当前", CYAN, NAVY);
                            }
                        });
                    });
                    widgets::galley(ui, desc, F_CAPTION, MUTED_SOFT, false, 240.0);
                });
            });
            if resp.clicked() && app.docker.loader != i {
                app.docker.loader = i;
                app.docker.loader_versions.clear();
                app.docker.loader_selected = None;
                if i > 0 {
                    if let Some(id) = app.docker.mc_selected.clone() {
                        fetch_loader_versions(app, i, &id);
                    }
                }
            }
            ui.add_space(5.0);
        }

        if app.docker.loader > 0 {
            ui.add_space(6.0);
            widgets::galley(
                ui,
                "加载器版本",
                F_CAPTION,
                MUTED_SOFT,
                false,
                f32::INFINITY,
            );
            let versions = app.docker.loader_versions.clone();
            if versions.is_empty() {
                widgets::galley(
                    ui,
                    "正在获取可用版本...",
                    F_CAPTION,
                    MUTED_SOFT,
                    false,
                    f32::INFINITY,
                );
            } else {
                let mut current = app
                    .docker
                    .loader_selected
                    .clone()
                    .unwrap_or_else(|| versions[0].clone());
                if widgets::combo(
                    ui,
                    "loader_version",
                    &mut current,
                    &versions,
                    |v| v.clone(),
                    ui.available_width(),
                ) {
                    app.docker.loader_selected = Some(current.clone());
                }
            }
            if app.docker.loader == 1 {
                let mut api = app.docker.fabric_api;
                if widgets::checkbox(ui, &mut api, "自动安装 Fabric API 前置") {
                    app.docker.fabric_api = api;
                }
            }
        }

        ui.add_space(10.0);
        widgets::field(
            ui,
            "实例名称（可选）",
            &mut app.docker.custom_name,
            "留空使用默认名称",
        );
        widgets::hint_wrapped(
            ui,
            "名称不能与基础版本相同；Fabric/Quilt/Forge 实例会以此名称创建独立目录。",
        );

        ui.add_space(12.0);
        let can_install = !app.docker.installing
            && app.docker.mc_selected.is_some()
            && (app.docker.loader == 0 || app.docker.loader_selected.is_some());
        if widgets::button(
            ui,
            Btn::new(
                if app.docker.installing {
                    "安装中..."
                } else {
                    "开始安装"
                },
                BtnKind::Accent,
            )
            .h(50.0)
            .w(ui.available_width())
            .angle(10.0)
            .large()
            .enabled(can_install),
        ) {
            start_install(app);
        }
        if app.docker.installing || app.busy {
            ui.add_space(6.0);
            widgets::progress_labelled_ex(
                ui,
                app.docker.progress,
                &app.docker.status,
                app.docker.progress_indeterminate,
            );
        } else if !app.docker.status.is_empty() {
            widgets::error_text(
                ui,
                if app.docker.status_error {
                    &app.docker.status
                } else {
                    ""
                },
            );
            if !app.docker.status_error {
                widgets::galley(
                    ui,
                    &app.docker.status,
                    F_CAPTION,
                    MUTED,
                    false,
                    ui.available_width(),
                );
            }
        }
    });
}

fn fetch_loader_versions(app: &mut App, loader_index: usize, mc: &str) {
    let mc = mc.to_owned();
    let tx = app.tx.clone();
    app.docker.status = "正在获取加载器版本...".to_owned();
    app.docker.status_error = false;
    std::thread::spawn(move || {
        let (label, result) = match loader_index {
            1 => (
                "Fabric",
                download::fetch_fabric_loader_versions(&mc).map(|list| {
                    list.into_iter()
                        .map(|v| download::LoaderVersion {
                            version: v,
                            build: 0,
                            installer: None,
                        })
                        .collect::<Vec<_>>()
                }),
            ),
            3 => ("NeoForge", download::fetch_neoforge_loader_versions(&mc)),
            4 => (
                "Quilt",
                download::fetch_quilt_loader_versions(&mc).map(|list| {
                    list.into_iter()
                        .map(|v| download::LoaderVersion {
                            version: v,
                            build: 0,
                            installer: None,
                        })
                        .collect::<Vec<_>>()
                }),
            ),
            _ => ("Forge", download::fetch_forge_loader_versions(&mc)),
        };
        match result {
            Ok(list) => {
                crate::app::emit(&tx, Event::LoaderVersions(list));
            }
            Err(e) => {
                crate::app::emit(
                    &tx,
                    Event::Log(crate::services::log::LogLine::error(format!(
                        "获取 {label} 版本失败：{e}"
                    ))),
                );
                crate::app::emit(&tx, Event::LoaderVersions(Vec::new()));
            }
        }
    });
}

fn start_install(app: &mut App) {
    let Some(mc_id) = app.docker.mc_selected.clone() else {
        return;
    };
    let Some(entry) = app.docker.mc.iter().find(|v| v.id == mc_id).cloned() else {
        return;
    };
    let loader_index = app.docker.loader;
    let loader_version = app.docker.loader_selected.clone();
    if loader_index > 0 && loader_version.is_none() {
        app.docker.status = "请选择加载器版本".to_owned();
        app.docker.status_error = true;
        return;
    }
    let custom_name = app.docker.custom_name.trim().to_owned();
    let cfg = app.cfg.clone();
    let java = cfg
        .selected_java_path
        .clone()
        .unwrap_or_else(|| "java".to_owned());
    let fabric_api = app.docker.fabric_api;
    let build = app
        .docker
        .loader_selected
        .as_ref()
        .and_then(|v| {
            app.docker
                .loader_versions
                .iter()
                .position(|x| x == v)
                .and_then(|i| app.docker.loader_builds.get(i).copied())
        });
    // NeoForge 的安装器直链来自 BMCLAPI 列表接口（可能为 None，安装器会自行回退）
    let installer_hint = app
        .docker
        .loader_selected
        .as_ref()
        .and_then(|v| {
            app.docker
                .loader_versions
                .iter()
                .position(|x| x == v)
                .and_then(|i| app.docker.loader_installers.get(i).cloned().flatten())
        });
    let tx = app.tx.clone();
    let cancel = Arc::new(AtomicBool::new(false));

    app.docker.installing = true;
    app.docker.progress = 0.0;
    app.docker.status = "准备安装...".to_owned();
    app.docker.status_error = false;
    app.busy = true;

    let progress: download::ProgressFn = {
        let tx = tx.clone();
        Arc::new(move |done, total, text: &str| {
            crate::app::emit(&tx, Event::Progress(done, total, text.to_owned()));
        })
    };
    let log: download::LogFn = {
        let tx = tx.clone();
        Arc::new(move |message: &str, level| {
            crate::app::emit(&tx, Event::Log(crate::services::log::LogLine::new(
                message.to_owned(),
                "@.launcher.install",
                level,
                false,
            )));
        })
    };

    std::thread::spawn(move || {
        let _task = crate::services::progress::begin(&format!("安装 Minecraft {mc_id}"));
        let has_loader = loader_index > 0;
        let vanilla_end = if has_loader { 0.55_f32 } else { 0.98_f32 };
        let loader_start = 0.55_f32;
        let loader_end = 0.98_f32;
        let root = std::path::PathBuf::from(&cfg.minecraft_root);
        let versions_root = root.join("versions");
        let dl = Downloader::new(
            cfg.download_source_index,
            cfg.threads(),
            cancel,
            progress.clone(),
            log.clone(),
        );
        let mut installed_name: Option<String> = None;
        let result = (|| -> Result<String, String> {
            let loader_kind = match loader_index {
                1 => system::LoaderKind::Fabric,
                2 => system::LoaderKind::Forge,
                3 => system::LoaderKind::NeoForge,
                4 => system::LoaderKind::Quilt,
                _ => system::LoaderKind::Vanilla,
            };
            let default_name = match loader_index {
                1 => format!(
                    "fabric-loader-{}-{mc_id}",
                    loader_version.clone().unwrap_or_default()
                ),
                3 => format!("neoforge-{}", loader_version.clone().unwrap_or_default()),
                4 => format!(
                    "quilt-loader-{}-{mc_id}",
                    loader_version.clone().unwrap_or_default()
                ),
                _ => mc_id.clone(),
            };
            // 名称预校验（Forge 的最终名称由安装器决定）
            let resolved = system::resolve_instance_name(
                &custom_name,
                &default_name,
                &mc_id,
                &versions_root,
                loader_kind,
            )?;

            crate::services::progress::stage(0.0, vanilla_end, "安装基础版本");
            download::install_version(&root, &mc_id, &entry.url, &dl)?;

            match loader_index {
                1 => {
                    let lv = loader_version.clone().unwrap_or_default();
                    installed_name = Some(resolved.clone());
                    let fabric_end = if fabric_api { 0.88 } else { loader_end };
                    crate::services::progress::stage(loader_start, fabric_end, "安装 Fabric");
                    loader::install_fabric(&root, &mc_id, &lv, &resolved, &dl)?;
                    let mut note = String::new();
                    if fabric_api {
                        crate::services::progress::stage(0.88, loader_end, "安装 Fabric API");
                        let mods_dir = if cfg.isolated() {
                            versions_root.join(&resolved).join("mods")
                        } else {
                            root.join("mods")
                        };
                        match mods::ensure_fabric_api(&mc_id, &lv, &mods_dir, &dl) {
                            Ok(m) => {
                                note = format!("（Fabric API {} 已就绪）", m.version_number);
                            }
                            Err(e) => {
                                note = format!("（警告：Fabric API 自动安装失败：{e}）");
                            }
                        }
                    }
                    Ok(format!("实例 {resolved} 安装完成{note}"))
                }
                2 => {
                    let lv = loader_version.clone().unwrap_or_default();
                    crate::services::progress::stage(loader_start, loader_end, "安装 Forge");
                    let res = loader::install_forge(
                        &root,
                        &mc_id,
                        &lv,
                        build,
                        cfg.download_source_index,
                        &java,
                        if custom_name.is_empty() {
                            None
                        } else {
                            Some(resolved.as_str())
                        },
                        &dl,
                    )?;
                    installed_name = Some(res.version_name.clone());
                    if res.verified {
                        Ok(format!("实例 {} 安装完成（校验通过）", res.version_name))
                    } else {
                        Ok(format!(
                            "实例 {} 安装完成（校验警告：{}）",
                            res.version_name, res.summary
                        ))
                    }
                }
                3 => {
                    let lv = loader_version.clone().unwrap_or_default();
                    crate::services::progress::stage(loader_start, loader_end, "安装 NeoForge");
                    let res = loader::install_neoforge_with_hint(
                        &root,
                        &mc_id,
                        &lv,
                        cfg.download_source_index,
                        &java,
                        if custom_name.is_empty() {
                            None
                        } else {
                            Some(resolved.as_str())
                        },
                        installer_hint.as_deref(),
                        &dl,
                    )?;
                    installed_name = Some(res.version_name.clone());
                    if res.verified {
                        Ok(format!("实例 {} 安装完成（校验通过）", res.version_name))
                    } else {
                        Ok(format!(
                            "实例 {} 安装完成（校验警告：{}）",
                            res.version_name, res.summary
                        ))
                    }
                }
                4 => {
                    let lv = loader_version.clone().unwrap_or_default();
                    installed_name = Some(resolved.clone());
                    crate::services::progress::stage(loader_start, loader_end, "安装 Quilt");
                    loader::install_quilt(&root, &mc_id, &lv, &resolved, &dl)?;
                    Ok(format!("实例 {resolved} 安装完成（Quilt {lv}）"))
                }
                _ => {
                    installed_name = Some(resolved.clone());
                    crate::services::progress::stage(0.98, 1.0, "创建实例");
                    if resolved != mc_id {
                        system::create_vanilla_alias(&versions_root, &mc_id, &resolved)?;
                        Ok(format!("实例 {resolved} 安装完成（复用原版文件）"))
                    } else {
                        Ok(format!("原版 {mc_id} 安装完成"))
                    }
                }
            }
        })();
        crate::app::emit(&tx, Event::Install(installed_name, result));
    });
}

// ---------------------------------------------------------------- 模组

/// 「资源」页：模组 / 资源包 / 光影共用一套检索与安装面板。
fn resource_browser(app: &mut App, ui: &mut Ui) {
    widgets::panel(ui, |ui| {
        let full = ui.available_width();
        ui.horizontal(|ui| {
            widgets::galley(ui, "目标实例", F_CAPTION, MUTED_SOFT, false, 60.0);
            let instances = app.versions.clone();
            let mut sel = app.selected_version.clone().unwrap_or_default();
            if widgets::combo(ui, "res_instance", &mut sel, &instances, |v| v.clone(), 220.0) {
                if Some(&sel) != app.selected_version.as_ref() {
                    app.select_version(Some(sel.clone()));
                }
            }
            if app.browser.kind != 0 {
                ui.add_space(6.0);
                widgets::badge(
                    ui,
                    if app.browser.kind == 1 {
                        "安装到 resourcepacks/"
                    } else {
                        "安装到 shaderpacks/"
                    },
                    CHIP_BG,
                    MUTED,
                );
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::button(ui, Btn::new("打开目录", BtnKind::Ghost).h(28.0).small()) {
                    let dir = match app.browser.kind {
                        1 => app.cfg.game_dir(&app.inst.name).join("resourcepacks"),
                        2 => app.cfg.game_dir(&app.inst.name).join("shaderpacks"),
                        _ => app.cfg.mods_dir(&app.inst.name),
                    };
                    system::open_path(&dir);
                }
            });
            let _ = full;
        });
        ui.add_space(8.0);

        // 资源类型选择卡（带说明的模式选择）
        let mut kind = app.browser.kind.min(2);
        let cards = [
            widgets::ChoiceCard {
                icon: Icon::Download,
                title: "模组",
                subtitle: "安装到 mods/，自动补前置",
            },
            widgets::ChoiceCard {
                icon: Icon::Folder,
                title: "资源包",
                subtitle: "安装到 resourcepacks/",
            },
            widgets::ChoiceCard {
                icon: Icon::Sparkle,
                title: "光影",
                subtitle: "shaderpacks/，需 Iris 或 OptiFine",
            },
        ];
        if widgets::choice_cards(ui, "res_kind", &cards, &mut kind) {
            app.browser.kind = kind;
            app.browser.invalidate_search();
        }

        ui.add_space(8.0);
        let full = ui.available_width();
        ui.horizontal(|ui| {
            let mut query = app.browser.query.clone();
            let hint = match app.browser.kind {
                1 => "搜索资源包（支持中英文）",
                2 => "搜索光影（支持中英文）",
                _ => "搜索模组（支持中英文）",
            };
            let search_w = (full - 200.0).max(160.0);
            let resp = widgets::field_sized(ui, "", &mut query, hint, search_w);
            if resp.changed() {
                app.browser.query = query;
            }
            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                search_mods_page(app, 1);
            }
            if widgets::button(ui, Btn::new("搜索", BtnKind::Primary).h(36.0).w(78.0)) {
                search_mods_page(app, 1);
            }
            if widgets::button(ui, Btn::new("推荐", BtnKind::Secondary).h(36.0).w(78.0)) {
                app.browser.query.clear();
                search_mods_page(app, 1);
            }
        });
    });
    ui.add_space(10.0);
    results_panel(app, ui);
}

/// 「整合包」页：检索 Modrinth 整合包，安装时创建新实例；也支持导入本地 .mrpack。
fn modpack_browser(app: &mut App, ui: &mut Ui) {
    widgets::panel(ui, |ui| {
        widgets::panel_header(ui, "整合包（Modrinth）", |ui| {
            if widgets::button(
                ui,
                Btn::new("导入本地 .mrpack", BtnKind::Primary)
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
            if widgets::button(ui, Btn::new("打开 modpacks", BtnKind::Secondary).h(32.0).small()) {
                system::open_path(&crate::services::config::base_dir().join("modpacks"));
            }
        });
        ui.add_space(4.0);
        widgets::hint_wrapped(
            ui,
            "安装整合包会创建一个独立实例：自动安装清单要求的 Minecraft 版本与加载器，再下载模组与覆盖文件。整合包之间互不影响。",
        );
        ui.add_space(8.0);
        let full = ui.available_width();
        ui.horizontal(|ui| {
            let mut query = app.browser.query.clone();
            let search_w = (full - 200.0).max(160.0);
            let resp = widgets::field_sized(ui, "", &mut query, "搜索整合包（支持中英文）", search_w);
            if resp.changed() {
                app.browser.query = query;
            }
            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                search_mods_page(app, 1);
            }
            if widgets::button(ui, Btn::new("搜索", BtnKind::Primary).h(36.0).w(78.0)) {
                search_mods_page(app, 1);
            }
            if widgets::button(ui, Btn::new("推荐", BtnKind::Secondary).h(36.0).w(78.0)) {
                app.browser.query.clear();
                search_mods_page(app, 1);
            }
        });
    });
    ui.add_space(10.0);
    results_panel(app, ui);
}

/// 结果面板：排序、分页、列表与空状态。
fn results_panel(app: &mut App, ui: &mut Ui) {
    // 在实例选择框和类型卡片之后统一触发；目录扫描结束前不发无目标请求。
    if !app.browser.auto_started {
        search_mods_page(app, 1);
    }
    let noun = match app.dl_tab {
        DlTab::Modpack => "整合包",
        _ => match app.browser.kind {
            1 => "资源包",
            2 => "光影",
            _ => "模组",
        },
    };
    widgets::panel(ui, |ui| {
        let mut sort = app.browser.sort;
        if widgets::segmented(ui, "res_sort", &["下载量", "最近更新"], &mut sort, 170.0) {
            app.browser.sort = sort;
            search_mods_page(app, 1);
        }
        let pages = app.browser.pages;
        let page = app.browser.page;
        ui.add_space(6.0);
        widgets::panel_header(ui, &format!("Modrinth · {noun}"), |ui| {
            let next_ok = page < pages && !app.browser.loading;
            if widgets::button(
                ui,
                Btn::new("下一页", BtnKind::Secondary)
                    .h(30.0)
                    .w(80.0)
                    .small()
                    .enabled(next_ok),
            ) {
                search_mods_page(app, page + 1);
            }
            widgets::galley(
                ui,
                &format!("{page}/{pages}"),
                F_CAPTION,
                MUTED,
                false,
                52.0,
            );
            if widgets::button(
                ui,
                Btn::new("上一页", BtnKind::Secondary)
                    .h(30.0)
                    .w(80.0)
                    .small()
                    .enabled(page > 1 && !app.browser.loading),
            ) {
                search_mods_page(app, page - 1);
            }
        });
        if !app.browser.status.is_empty() {
            ui.horizontal(|ui| {
                if app.browser.loading {
                    widgets::spinner(ui, 14.0, MUTED);
                }
                widgets::galley(
                    ui,
                    &app.browser.status,
                    F_CAPTION,
                    MUTED,
                    false,
                    ui.available_width() - 22.0,
                );
            });
        }
        ui.add_space(6.0);

        // 列表填满剩余高度：矮窗口自动变短，不留溢出
        let list_h = (ui.available_height() - 26.0).max(150.0);
        ScrollArea::vertical()
            .id_salt("res_results")
            .max_height(list_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let hits: Vec<(String, String, String, String, i64, Option<String>)> = app
                    .browser
                    .hits
                    .iter()
                    .map(|h| {
                        (
                            h.hit.project_id.clone(),
                            h.hit.title.clone(),
                            h.hit.description.clone(),
                            h.hit.author.clone(),
                            h.hit.downloads,
                            h.icon.clone(),
                        )
                    })
                    .collect();
                if hits.is_empty() && app.browser.total == Some(0) {
                    ui.add_space(18.0);
                    let (r, _) = ui.allocate_exact_size(Vec2::new(320.0, 22.0), Sense::hover());
                    crate::paint::motif_quartet(ui.painter(), r);
                    ui.add_space(8.0);
                    widgets::galley(
                        ui,
                        &format!("暂无{noun}。可点击「推荐」浏览热门项目，或换个关键词。"),
                        F_SMALL,
                        MUTED_SOFT,
                        false,
                        460.0,
                    );
                }
                for (pid, title, desc, author, downloads, icon) in hits {
                    let row_w = ui.available_width();
                    let installed = app.browser.installed.contains(&pid);
                    let is_modpack = app.dl_tab == DlTab::Modpack;
                    // 行高按当前字体实际行高计算，避免长简介/大行高字体把作者行挤出卡片
                    let title_h = widgets::line_height(ui, F_BODY);
                    let desc_h = widgets::line_height(ui, F_CAPTION);
                    let meta_h = widgets::line_height(ui, F_CAPTION);
                    let block_h = title_h + desc_h + meta_h + 4.0;
                    let row_h = (block_h + 16.0).max(70.0);
                    let (resp, _) = widgets::list_row(ui, row_h, false, |ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(46.0), Sense::hover());
                        ui.painter().rect(
                            r,
                            egui::CornerRadius::same(6),
                            Color32::from_rgb(0xe6, 0xf0, 0xf7),
                            egui::Stroke::NONE,
                            egui::StrokeKind::Inside,
                        );
                        if let Some(tex) = app.texture(&pid) {
                            ui.painter().image(
                                tex.id(),
                                r.shrink(2.0),
                                Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)),
                                Color32::WHITE,
                            );
                        }
                        let _ = icon;
                        ui.add_space(12.0);
                        let text_w = (row_w - 46.0 - 12.0 - 168.0).max(140.0);
                        widgets::block(ui, text_w, block_h, |ui| {
                            widgets::ellipsized(ui, &title, F_BODY, NAVY, true, text_w);
                            widgets::ellipsized(ui, &desc, F_CAPTION, MUTED, false, text_w);
                            widgets::ellipsized(
                                ui,
                                &format!(
                                    "作者 {author}　·　下载量 {}{}",
                                    human_count(downloads),
                                    if is_modpack { "　·　安装后创建新实例" } else { "" }
                                ),
                                F_CAPTION,
                                MUTED_SOFT,
                                false,
                                text_w,
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::button(
                                ui,
                                Btn::new(
                                    if is_modpack { "查看 →" } else { "查看 →" },
                                    BtnKind::Secondary,
                                )
                                .h(32.0)
                                .small(),
                            ) {
                                open_detail(app, &pid);
                            }
                            if is_modpack {
                                widgets::badge(
                                    ui,
                                    "整合包",
                                    Color32::from_rgb(0xff, 0xf3, 0xcf),
                                    Color32::from_rgb(0x8a, 0x63, 0x0a),
                                );
                            } else if installed
                                && app.dl_tab == DlTab::Mods
                                && app.browser.kind == 0
                            {
                                widgets::badge(
                                    ui,
                                    "已安装",
                                    Color32::from_rgb(0xe3, 0xf6, 0xea),
                                    OK_TEXT,
                                );
                            }
                        });
                    });
                    if resp.clicked() {
                        open_detail(app, &pid);
                    }
                    ui.add_space(4.0);
                }
            });
    });
}

fn human_count(n: i64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}K", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

fn search_mods_page(app: &mut App, page: i32) {
    // 整合包页签不依赖当前实例；其余类型需要实例来限定游戏版本与加载器
    let is_modpack = app.dl_tab == DlTab::Modpack;
    let instance = app.selected_version.clone().unwrap_or_default();
    if !is_modpack && instance.is_empty() {
        app.browser.invalidate_search();
        app.browser.auto_started = true;
        app.browser.status = "请先选择一个游戏实例".to_owned();
        return;
    }
    let (mc, loader) = if is_modpack {
        (String::new(), "vanilla")
    } else {
        system::resource_target(&app.cfg.minecraft_root, &instance)
    };
    let project_type = if is_modpack {
        "modpack"
    } else {
        match app.browser.kind {
            1 => "resourcepack",
            2 => "shader",
            _ => "mod",
        }
    };
    if !is_modpack && loader == "vanilla" && project_type == "mod" {
        app.browser.invalidate_search();
        app.browser.auto_started = true;
        app.browser.status = "未识别到模组加载器，请选择已安装加载器的实例".to_owned();
        return;
    }
    let query = app.browser.query.clone();
    let sort = app.browser.sort;
    let offset = (page - 1) * 20;
    let id = app.browser.begin_search(page);
    let tx = app.tx.clone();
    std::thread::spawn(move || {
        let result = modrinth::search_typed(&query, &mc, loader, offset, 20, sort, project_type)
            .map(|p| (p.hits, p.total));
        crate::app::emit(&tx, Event::Search(id, result));
    });
}

/// 打开模组详情（详情弹窗状态由 `app.mod_detail` 持有）。
pub fn open_detail_by_id(
    app: &mut App,
    project_id: &str,
    title: &str,
    description: &str,
    icon: Option<String>,
) {
    let mc = app
        .selected_version
        .as_ref()
        .and_then(|v| system::base_version_of(&app.cfg.minecraft_root, v))
        .unwrap_or_default();
    app.mod_detail = Some(DetailState {
        project_id: project_id.to_owned(),
        mc: mc.clone(),
        title: title.to_owned(),
        description: description.to_owned(),
        icon,
        groups: Vec::new(),
        expanded: Vec::new(),
        selected: None,
        loading: true,
        installing: false,
        status: String::new(),
    });

    let pid = project_id.to_owned();
    let tx = app.tx.clone();
    std::thread::spawn(move || {
        let groups = modrinth::grouped_versions(&pid, &mc);
        crate::app::emit(&tx, Event::ModGroups(pid, groups));
    });
}

fn open_detail(app: &mut App, project_id: &str) {
    let Some(hit) = app
        .browser
        .hits
        .iter()
        .find(|h| h.hit.project_id == project_id)
    else {
        return;
    };
    let title = hit.hit.title.clone();
    let description = hit.hit.description.clone();
    let icon = hit.icon.clone();
    open_detail_by_id(app, project_id, &title, &description, icon);
}

/// 模组详情里的安装动作
pub fn install_selected_mod(app: &mut App) {
    let (version, mc) = {
        let Some(detail) = &mut app.mod_detail else {
            return;
        };
        let Some(version) = detail.selected.clone() else {
            detail.status = "请选择一个版本".to_owned();
            return;
        };
        detail.installing = true;
        detail.status = "正在下载并解析依赖...".to_owned();
        (version, detail.mc.clone())
    };
    let Some(instance) = app.selected_version.clone() else {
        return;
    };
    let loader = system::loader_of_instance(&app.cfg.minecraft_root, &instance);
    let kind = app.browser.kind;
    let is_modpack = app.dl_tab == DlTab::Modpack;
    // 目标目录随资源类型变化：模组 / 资源包 / 光影（整合包走导入流程）
    let (mods_dir, is_mod) = match kind {
        1 => (app.cfg.game_dir(&instance).join("resourcepacks"), false),
        2 => (app.cfg.game_dir(&instance).join("shaderpacks"), false),
        _ => (app.cfg.mods_dir(&instance), true),
    };
    let cfg: LauncherConfig = app.cfg.clone();
    let tx = app.tx.clone();
    let tx2 = tx.clone();
    app.busy = true;

    let progress: download::ProgressFn = {
        let tx = tx.clone();
        Arc::new(move |done, total, text: &str| {
            crate::app::emit(&tx, Event::Progress(done, total, text.to_owned()));
        })
    };
    let log: download::LogFn = {
        let tx = tx.clone();
        Arc::new(move |message: &str, level| {
            crate::app::emit(&tx, Event::Log(crate::services::log::LogLine::new(
                message.to_owned(),
                "@.launcher.mods",
                level,
                false,
            )));
        })
    };

    std::thread::spawn(move || {
        let _task = crate::services::progress::begin(&format!("安装 {}", version.name));
        let cancel = Arc::new(AtomicBool::new(false));
        let dl = Downloader::new(
            cfg.download_source_index,
            cfg.threads(),
            cancel,
            progress,
            log,
        );
        let result = (|| -> Result<String, String> {
            if is_modpack {
                // 整合包：先下载 .mrpack，再交给导入流程
                crate::services::progress::stage(
                    0.0,
                    0.10,
                    &format!("下载整合包 {}", version.file_name),
                );
                (dl.progress)(0, 1, &format!("下载整合包 {}", version.file_name));
                let data = crate::services::mods::download_version_file(&version)?;
                let dir = crate::services::config::base_dir().join("modpacks");
                std::fs::create_dir_all(&dir).map_err(|e| format!("创建目录失败: {e}"))?;
                let path = dir.join(&version.file_name);
                std::fs::write(&path, &data).map_err(|e| format!("写入整合包失败: {e}"))?;
                crate::services::progress::stage(0.10, 1.0, "导入整合包...");
                let cfg = crate::services::config::load();
                let root = std::path::PathBuf::from(&cfg.minecraft_root);
                let java = cfg
                    .selected_java_path
                    .clone()
                    .unwrap_or_else(|| "java".to_owned());
                let log2: crate::services::download::LogFn = {
                    let tx = tx2.clone();
                    Arc::new(move |message: &str, level| {
                        crate::app::emit(
                            &tx,
                            Event::Log(crate::services::log::LogLine::new(
                                message.to_owned(),
                                "@.launcher.modpack",
                                level,
                                false,
                            )),
                        );
                    })
                };
                let progress2: crate::services::download::ProgressFn = {
                    let tx = tx2.clone();
                    Arc::new(move |done, total, text: &str| {
                        crate::app::emit(&tx, Event::Progress(done, total, text.to_owned()));
                    })
                };
                let outcome = crate::services::modpack::import(
                    &path,
                    &root,
                    cfg.download_source_index,
                    cfg.threads(),
                    Arc::new(AtomicBool::new(false)),
                    &java,
                    None,
                    progress2,
                    log2,
                )?;
                return Ok(format!(
                    "整合包已导入：{}（{} 个文件）",
                    outcome.instance, outcome.files
                ));
            }
            let _ = std::fs::create_dir_all(&mods_dir);
            if !is_mod {
                // 资源包 / 光影：单文件直接落盘，不解析依赖
                crate::services::progress::stage(0.0, 1.0, &format!("下载 {}", version.file_name));
                (dl.progress)(0, 1, &format!("下载 {}", version.file_name));
                let data = crate::services::mods::download_version_file(&version)?;
                let path = mods_dir.join(&version.file_name);
                std::fs::write(&path, &data).map_err(|e| format!("写入失败: {e}"))?;
                (dl.progress)(1, 1, &format!("已保存 {}", version.file_name));
                return Ok(format!("{}（{}）已安装", version.name, version.version_number));
            }
            crate::services::progress::stage(0.0, 1.0, "解析依赖并下载...");
            // 本地已安装项目，避免重复下载前置
            let mut hashes = Vec::new();
            for entry in mods::list(&mods_dir) {
                if let Some(h) = mods::jar_sha1(&entry.path) {
                    hashes.push(h);
                }
            }
            let installed = modrinth::local_project_ids(&mods_dir, &hashes);
            let mut downloaded = std::collections::HashSet::new();
            let count = mods::install_with_dependencies(
                &version,
                &mods_dir,
                &mc,
                loader,
                &dl,
                &installed,
                &mut downloaded,
            )?;
            Ok(format!("{} ({})：写入 {count} 个文件", version.name, version.version_number))
        })();
        crate::app::emit(&tx, Event::ModInstalled(result));
    });
}

// ---------------------------------------------------------------- Java

fn java_tab(app: &mut App, ui: &mut Ui) {
    // 在线获取 Java 运行时
    widgets::panel(ui, |ui| {
        widgets::panel_header(ui, "获取 Java 运行时", |ui| {
            widgets::badge(ui, "Adoptium Temurin", CHIP_BG, MUTED);
        });
        ui.add_space(4.0);
        widgets::hint_wrapped(
            ui,
            "按游戏版本选择主版本下载官方 Temurin JDK，安装到启动器目录的 runtime/ 并自动设为当前 Java。",
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let labels = ["Java 8", "Java 17", "Java 21", "Java 25"];
            let mut idx = app.java_dl_feature.min(3);
            if widgets::segmented(ui, "java_feature", &labels, &mut idx, 360.0) {
                app.java_dl_feature = idx;
            }
            ui.add_space(8.0);
            let base = app
                .selected_version
                .as_ref()
                .and_then(|v| system::base_version_of(&app.cfg.minecraft_root, v))
                .unwrap_or_else(|| "1.20.1".to_owned());
            let rec = crate::services::java_dl::recommended_feature(&base);
            widgets::galley(
                ui,
                &format!("当前实例推荐 Java {rec}"),
                F_CAPTION,
                MUTED_SOFT,
                false,
                f32::INFINITY,
            );
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if widgets::button(
                ui,
                Btn::new(
                    if app.java_dl_busy {
                        "下载中..."
                    } else {
                        "下载并安装"
                    },
                    BtnKind::Primary,
                )
                .h(38.0)
                .w(150.0)
                .icon(Icon::Download)
                .enabled(!app.java_dl_busy),
            ) {
                let feature = [8, 17, 21, 25][app.java_dl_feature.min(3)];
                app.install_java(feature);
            }
            if widgets::button(ui, Btn::new("打开 runtime 目录", BtnKind::Secondary).h(38.0)) {
                system::open_path(&crate::services::config::base_dir().join("runtime"));
            }
            if !app.java_dl_status.is_empty() {
                widgets::galley(
                    ui,
                    &app.java_dl_status,
                    F_CAPTION,
                    if app.java_dl_busy { MUTED } else { OK_TEXT },
                    false,
                    ui.available_width() - 20.0,
                );
            }
        });
        if app.java_dl_busy {
            ui.add_space(6.0);
            let label = if app.docker.status.is_empty() {
                "正在下载 Java 运行时..."
            } else {
                app.docker.status.as_str()
            };
            widgets::progress_labelled_ex(
                ui,
                app.docker.progress,
                label,
                app.docker.progress_indeterminate,
            );
        }
    });
    ui.add_space(10.0);

    widgets::panel(ui, |ui| {
        ui.horizontal(|ui| {
            widgets::galley(ui, "本地 Java 运行时", F_HEAD, NAVY, true, f32::INFINITY);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::button(ui, Btn::new("重新扫描", BtnKind::Secondary).h(32.0).small()) {
                    app.refresh_java();
                }
            });
        });
        widgets::hint_wrapped(
            ui,
            "启动器会扫描 PATH、JAVA_HOME、常见 JDK 目录与各启动器自带的 runtime，仅使用本机已安装的运行时。",
        );
        ui.add_space(8.0);
        let javas = app.java_list.clone();
        if javas.is_empty() {
            widgets::note(ui, "未检测到 Java。请安装 JDK（8/17/21）后重新扫描。");
            return;
        }
        ScrollArea::vertical()
            .id_salt("java_list")
            .max_height(430.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                for j in javas {
                    let selected = app
                        .cfg
                        .selected_java_path
                        .as_ref()
                        .map(|p| p == &j.path)
                        .unwrap_or(false);
                    let (resp, _) = widgets::list_row(ui, 58.0, selected, |ui| {
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                widgets::galley(ui, &format!("Java {}", j.version), F_BODY, NAVY, true, 200.0);
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if selected {
                                        widgets::badge(ui, "当前使用", CYAN, NAVY);
                                    }
                                });
                            });
                            widgets::galley(ui, &j.path, F_CAPTION, MUTED, false, 520.0);
                        });
                    });
                    if resp.clicked() {
                        app.cfg.selected_java_path = Some(j.path.clone());
                        app.java_input = j.path.clone();
                        app.mark_dirty();
                        app.toast(format!("已选择 Java {}", j.version));
                    }
                    ui.add_space(4.0);
                }
            });
    });
}

