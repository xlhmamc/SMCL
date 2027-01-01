//! 设置页：浅蓝分类侧栏 + 白色选项组（BA 参考结构）。

use eframe::egui::{self, Align, Color32, Layout, Rect, ScrollArea, Sense, Ui, Vec2};

use crate::app::{App, Dialog};
use crate::services::{system, AppInfo};
use crate::theme::*;
use crate::widgets::{self, Btn, BtnKind, Icon};

pub fn ui(app: &mut App, ui: &mut Ui) {
    let rail_w = 176.0_f32;
    let (outer, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), ui.available_height().max(460.0)),
        Sense::hover(),
    );

    // 浅蓝侧栏 + 白色面板（.ba-options 结构）
    let p = ui.painter();
    p.rect(
        outer,
        egui::CornerRadius::same(3),
        Color32::WHITE,
        egui::Stroke::new(1.0, Color32::from_rgb(0xa9, 0xc3, 0xd2)),
        egui::StrokeKind::Inside,
    );
    let rail = Rect::from_min_size(outer.min, Vec2::new(rail_w, outer.height()));
    p.rect_filled(rail, egui::CornerRadius::ZERO, OPTIONS_RAIL);
    p.line_segment(
        [rail.right_top(), rail.right_bottom()],
        egui::Stroke::new(1.0, Color32::from_rgb(0x8c, 0xbd, 0xcd)),
    );

    // 侧栏项
    let mut y = outer.top();
    for (i, label) in ["全局游戏设置", "启动器设置", "网络与下载", "关于与更新"]
        .iter()
        .enumerate()
    {
        let item_rect = Rect::from_min_size(
            egui::Pos2::new(rail.left(), y),
            Vec2::new(rail.width(), 64.0),
        );
        let resp = ui.interact(
            item_rect,
            egui::Id::new(("settings_rail", i)),
            Sense::click(),
        );
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        let selected = app.settings_tab == i;
        if selected {
            ui.painter()
                .rect_filled(item_rect, egui::CornerRadius::ZERO, Color32::WHITE);
        } else if resp.hovered() {
            ui.painter().rect_filled(
                item_rect,
                egui::CornerRadius::ZERO,
                Color32::from_white_alpha(110),
            );
        }
        ui.painter().line_segment(
            [
                egui::Pos2::new(item_rect.left() + 10.0, item_rect.bottom()),
                egui::Pos2::new(item_rect.right() - 10.0, item_rect.bottom()),
            ],
            egui::Stroke::new(1.0, Color32::from_rgba_unmultiplied(0x8c, 0xbd, 0xcd, 0x66)),
        );
        ui.painter().text(
            item_rect.center(),
            egui::Align2::CENTER_CENTER,
            label,
            font(if selected { F_HEAD } else { F_SMALL + 2.0 }),
            if selected { INK } else { RAIL_TEXT },
        );
        if resp.clicked() {
            app.settings_tab = i;
        }
        y += 64.0;
    }
    // 侧栏底部四个小图案
    let motif_rect = Rect::from_min_size(
        egui::Pos2::new(rail.left() + 14.0, outer.bottom() - 24.0),
        Vec2::new(76.0, 16.0),
    );
    crate::paint::motif_quartet(ui.painter(), motif_rect);

    // 内容区
    let pane = Rect::from_min_max(
        egui::Pos2::new(rail.right() + 10.0, outer.top() + 10.0),
        egui::Pos2::new(outer.right() - 10.0, outer.bottom() - 10.0),
    );
    ui.painter().rect_filled(
        pane,
        egui::CornerRadius::same(2),
        Color32::from_rgb(0xee, 0xee, 0xee),
    );

    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(pane.shrink(8.0))
            .layout(Layout::top_down(Align::LEFT)),
        |ui| {
            ui.set_width(pane.width() - 16.0);
            ScrollArea::vertical()
                .id_salt("settings_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    match app.settings_tab {
                        0 => global_game(app, ui),
                        1 => launcher(app, ui),
                        2 => network(app, ui),
                        _ => about(app, ui),
                    }
                });
        },
    );
}

/// 白色选项组（组标题前窄青竖线 + 虚线分隔）。
fn group(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    let frame = egui::Frame::new()
        .fill(Color32::WHITE)
        .inner_margin(Vec2::new(16.0, 14.0));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::new(3.0, 17.0), Sense::hover());
            ui.painter()
                .rect_filled(r, egui::CornerRadius::same(2), Color32::from_rgb(0x75, 0xd1, 0xe6));
            ui.add_space(6.0);
            widgets::galley(ui, title, F_HEAD, INK, false, f32::INFINITY);
        });
        ui.add_space(6.0);
        // 虚线
        let y = ui.cursor().top();
        let rect = Rect::from_min_size(
            egui::Pos2::new(ui.max_rect().left(), y),
            Vec2::new(ui.available_width(), 1.0),
        );
        dashed_line(ui.painter(), rect, Color32::from_rgb(0xd5, 0xdb, 0xde));
        ui.add_space(8.0);
        add(ui);
    });
    ui.add_space(8.0);
}

fn dashed_line(painter: &egui::Painter, rect: Rect, color: Color32) {
    let mut x = rect.left();
    while x < rect.right() {
        let end = (x + 5.0).min(rect.right());
        painter.line_segment(
            [egui::Pos2::new(x, rect.top()), egui::Pos2::new(end, rect.top())],
            egui::Stroke::new(1.0, color),
        );
        x += 9.0;
    }
}

fn global_game(app: &mut App, ui: &mut Ui) {
    group(ui, "版本隔离", |ui| {
        widgets::hint_wrapped(
            ui,
            "启用后每个版本拥有独立的 mods、存档与配置；关闭则全部共用 .minecraft 根目录。",
        );
        ui.add_space(4.0);
        let current = app.cfg.version_isolation_index == 0;
        if widgets::radio(ui, current, "是（推荐：各版本独立 mods 与存档）", 420.0) && !current {
            app.cfg.version_isolation_index = 0;
            app.mark_dirty();
        }
        if widgets::radio(ui, !current, "否（共享同一个 .minecraft 根目录）", 420.0) && current {
            app.cfg.version_isolation_index = 1;
            app.mark_dirty();
        }
    });

    group(ui, "实例列表", |ui| {
        let mut hide = app.cfg.hide_inherited_vanilla;
        if widgets::checkbox(ui, &mut hide, "隐藏被加载器依赖的原版实例") {
            app.cfg.hide_inherited_vanilla = hide;
            app.mark_dirty();
            app.refresh_versions();
        }
        widgets::hint_wrapped(ui, "例如装了 Fabric 之后不再显示其依赖的原版目录，列表更清爽。");
    });

    group(ui, "游戏根目录", |ui| {
        widgets::hint_wrapped(
            ui,
            "可以登记多个 .minecraft 目录，并在这里切换。切换只改变当前使用的目录，不会删除或移动任何游戏文件。",
        );
        ui.add_space(6.0);

        let roots = app.cfg.minecraft_roots.clone();
        let mut current = app.cfg.minecraft_root.clone();
        if roots.is_empty() {
            widgets::galley(ui, &current, F_SMALL, INK, true, ui.available_width());
        } else if widgets::combo(
            ui,
            "game_root_select",
            &mut current,
            &roots,
            |root| root.clone(),
            ui.available_width(),
        ) && current != app.cfg.minecraft_root
        {
            app.switch_game_root(current);
        }

        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, Btn::new("添加目录...", BtnKind::Accent).h(34.0)) {
                app.dialog = Dialog::AddGameRoot(app.cfg.minecraft_root.clone());
            }
            if widgets::button(ui, Btn::new("打开目录", BtnKind::Ghost).h(34.0)) {
                system::open_path(std::path::Path::new(&app.cfg.minecraft_root));
            }
            if widgets::button(ui, Btn::new("重新扫描", BtnKind::Secondary).h(34.0)) {
                app.refresh_versions();
                app.refresh_java();
                app.toast("已重新扫描游戏版本与 Java");
            }
            if roots.len() > 1
                && widgets::button(ui, Btn::new("移除当前目录", BtnKind::Secondary).h(34.0))
            {
                let root = app.cfg.minecraft_root.clone();
                app.remove_game_root(&root);
            }
        });
        widgets::hint_wrapped(
            ui,
            &format!(
                "已添加 {} 个目录；移除只会从 SMCL 列表中移除，目录本身和游戏文件不会受到影响。",
                roots.len()
            ),
        );
    });

    group(ui, "内存与 JVM", |ui| {
        let mut mem = app.cfg.memory_mb() as i32;
        let before = mem;
        widgets::slider_row(ui, "最大分配内存", &mut mem, 512, 32768, " M");
        if mem != before {
            app.cfg.max_memory = mem.to_string();
            app.mark_dirty();
        }
        ui.horizontal(|ui| {
            if widgets::button(ui, Btn::new("自动建议", BtnKind::Secondary).h(30.0).small()) {
                let total = system::total_memory_gib().unwrap_or(8.0);
                let suggested = ((total * 0.5).clamp(1.0, 16.0) * 1024.0) as i32;
                app.cfg.max_memory = suggested.to_string();
                app.mark_dirty();
                app.toast(format!("已设为 {suggested} MB（系统内存 {total:.1} GiB 的一半）"));
            }
            widgets::galley(
                ui,
                &format!(
                    "系统内存 {:.1} GiB",
                    system::total_memory_gib().unwrap_or(0.0)
                ),
                F_CAPTION,
                MUTED_SOFT,
                false,
                f32::INFINITY,
            );
        });
        widgets::hint_wrapped(ui, "建议留出 2GB 以上给系统；该值会被实例独立设置覆盖。");
        ui.add_space(6.0);
        let mut jvm = app.cfg.jvm_args.clone();
        let resp = widgets::field(
            ui,
            "全局 JVM 参数",
            &mut jvm,
            "-XX:+UseG1GC -XX:+UnlockExperimentalVMOptions",
        );
        if resp.changed() {
            app.cfg.jvm_args = jvm;
            app.mark_dirty();
        }
    });

    group(ui, "Java 运行时", |ui| {
        let mut auto = app.cfg.auto_select_java;
        if widgets::checkbox(ui, &mut auto, "切换实例时按推荐版本自动选择 Java") {
            app.cfg.auto_select_java = auto;
            app.mark_dirty();
            if auto {
                if let Some(inst) = app.selected_version.clone() {
                    app.auto_pick_java(&inst);
                }
            }
        }
        widgets::hint_wrapped(
            ui,
            "开启后，当所选 Java 不满足实例的推荐区间（例如 1.20.5+ 需要 Java 21）时，会自动换成本机已安装的合适版本。",
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if widgets::button(ui, Btn::new("重新扫描 Java", BtnKind::Secondary).h(32.0).small()) {
                app.refresh_java();
                app.toast("正在重新扫描 Java 运行时");
            }
            if widgets::button(ui, Btn::new("打开 runtime 目录", BtnKind::Ghost).h(32.0).small()) {
                system::open_path(&crate::services::config::base_dir().join("runtime"));
            }
        });
    });

    group(ui, "启动命令", |ui| {
        widgets::hint_wrapped(
            ui,
            "查看当前实例将要执行的完整命令（JVM 参数、classpath、游戏参数），便于排查或写脚本。",
        );
        ui.add_space(6.0);
        if widgets::button(
            ui,
            Btn::new("预览启动命令", BtnKind::Secondary)
                .h(34.0)
                .icon(Icon::Info),
        ) {
            app.preview_launch_command();
        }
    });
}

fn launcher(app: &mut App, ui: &mut Ui) {
    group(ui, "启动行为", |ui| {
        let behaviors = ["保持启动器窗口开启", "游戏启动后自动隐藏启动器", "游戏启动后完全退出启动器"];
        for (i, label) in behaviors.iter().enumerate() {
            let selected = app.cfg.game_launch_behavior_index as usize == i;
            if widgets::radio(ui, selected, label, 460.0) && !selected {
                app.cfg.game_launch_behavior_index = i as i32;
                app.mark_dirty();
            }
        }
        ui.add_space(6.0);
        let mut auto_console = app.cfg.auto_open_console;
        if widgets::checkbox(ui, &mut auto_console, "启动游戏时回到主页控制台") {
            app.cfg.auto_open_console = auto_console;
            app.mark_dirty();
        }
        let mut simple = app.cfg.is_simplified_log_enabled;
        if widgets::checkbox(ui, &mut simple, "精简日志（仅显示游戏输出）") {
            app.cfg.is_simplified_log_enabled = simple;
            app.simple_log = simple;
            app.mark_dirty();
        }
    });

    group(ui, "界面", |ui| {
        widgets::galley(ui, "界面缩放", F_CAPTION, MUTED_SOFT, false, f32::INFINITY);
        let scales = [0.8_f32, 0.9, 1.0, 1.1, 1.25, 1.5];
        let labels = ["80%", "90%", "100%", "110%", "125%", "150%"];
        let mut current = scales
            .iter()
            .position(|s| (s - app.cfg.ui_scale).abs() < 0.01)
            .unwrap_or(2);
        if widgets::segmented(ui, "ui_scale", &labels, &mut current, 396.0) {
            app.cfg.ui_scale = scales[current];
            app.mark_dirty();
            ui.ctx().set_zoom_factor(app.cfg.ui_scale);
            app.toast(format!("界面缩放已设为 {}", labels[current]));
        }
        widgets::hint_wrapped(
            ui,
            "高 DPI 屏幕或分辨率较小的设备可以放大或缩小整个界面；只影响启动器，不影响游戏。",
        );

        ui.add_space(8.0);
        let mut click_fx = app.cfg.click_effect;
        if widgets::checkbox(ui, &mut click_fx, "点击光效（窗口内任意位置）") {
            app.cfg.click_effect = click_fx;
            app.mark_dirty();
            if !click_fx {
                app.fx.clear();
            }
        }
        widgets::hint_wrapped(
            ui,
            "蓝盘 + 双弧环 + 四枚三角碎片，以及跟随指针的 300 ms 拖尾；\
             参数取自 ba-click-fx，关闭后立即清空。",
        );
        ui.add_space(4.0);
        let mut reduce = app.cfg.reduce_motion;
        if widgets::checkbox(ui, &mut reduce, "减少动态效果（关闭背景呼吸、弹窗入场与点击光效）") {
            app.cfg.reduce_motion = reduce;
            app.mark_dirty();
            if reduce {
                app.fx.clear();
            }
        }
        widgets::hint_wrapped(
            ui,
            "背景几何层的透明度在 0.2 ~ 0.5 之间往返（1.25 秒单程），只影响背景，不影响正文。",
        );
    });

    group(ui, "控制台与日志", |ui| {
        let mut lines = app.cfg.log_lines;
        let before = lines;
        widgets::slider_row(ui, "控制台保留行数", &mut lines, 200, 10_000, " 行");
        if lines != before {
            app.cfg.log_lines = lines;
            app.mark_dirty();
        }
        widgets::hint_wrapped(
            ui,
            "只影响界面显示的日志条数（内存中的缓冲），日志文件仍完整写入。",
        );

        ui.add_space(8.0);
        widgets::galley(ui, "日志文件保留", F_CAPTION, MUTED_SOFT, false, f32::INFINITY);
        let days = [0_i32, 3, 7, 30];
        let labels = ["永久", "3 天", "7 天", "30 天"];
        let mut current = days
            .iter()
            .position(|d| *d == app.cfg.log_retention_days)
            .unwrap_or(2);
        if widgets::segmented(ui, "log_retention", &labels, &mut current, 300.0) {
            app.cfg.log_retention_days = days[current];
            app.mark_dirty();
            app.purge_old_logs();
            app.toast("日志保留策略已更新");
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if widgets::button(ui, Btn::new("立即清理", BtnKind::Secondary).h(30.0).small()) {
                app.purge_old_logs();
                app.toast("已按保留策略清理日志");
            }
            if widgets::button(ui, Btn::new("打开日志目录", BtnKind::Ghost).h(30.0).small()) {
                system::open_path(&crate::services::config::log_dir());
            }
        });
    });

    group(ui, "其它", |ui| {
        let mut auto_update = app.cfg.auto_check_updates;
        if widgets::checkbox(ui, &mut auto_update, "启动时预取版本清单（下载页列表）") {
            app.cfg.auto_check_updates = auto_update;
            app.mark_dirty();
        }
    });
}

fn network(app: &mut App, ui: &mut Ui) {
    group(ui, "下载源", |ui| {
        widgets::hint_wrapped(
            ui,
            "中国大陆用户建议使用 BMCLAPI；官方源在部分网络下会较慢，可先用下方测速挑选。",
        );
        ui.add_space(4.0);
        let sources = [
            "BMCLAPI（推荐中国大陆用户）",
            "MCBBS 镜像源（备用，多已失效）",
            "Mojang 官方源",
        ];
        for (i, label) in sources.iter().enumerate() {
            let selected = app.cfg.download_source_index as usize == i;
            if widgets::radio(ui, selected, label, 460.0) && !selected {
                app.cfg.download_source_index = i as i32;
                app.mark_dirty();
                app.docker.mc.clear();
                app.load_manifest();
            }
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if widgets::button(
                ui,
                Btn::new(
                    if app.speed_testing {
                        "测速中..."
                    } else {
                        "下载源测速"
                    },
                    BtnKind::Secondary,
                )
                .h(32.0)
                .small()
                .icon(Icon::Refresh)
                .enabled(!app.speed_testing),
            ) {
                app.run_speed_test();
            }
            let names = ["BMCLAPI", "MCBBS", "官方"];
            for (i, name) in names.iter().enumerate() {
                let text = match app.speed_results.get(i).and_then(|v| *v) {
                    Some(ms) if ms < 900 => format!("{name} {ms} ms"),
                    Some(ms) if ms < 2500 => format!("{name} {ms} ms（一般）"),
                    Some(ms) => format!("{name} {ms} ms（慢）"),
                    None => format!("{name} —"),
                };
                let tone = match app.speed_results.get(i).and_then(|v| *v) {
                    Some(ms) if ms < 900 => OK_TEXT,
                    Some(_) => Color32::from_rgb(0xa4, 0x76, 0x1a),
                    None => MUTED_SOFT,
                };
                widgets::badge(ui, &text, CHIP_BG, tone);
                if app.speed_results.get(i).and_then(|v| *v).is_some()
                    && widgets::clickable_text(ui, "用这个", Color32::from_rgb(0x16, 0x8d, 0xc3))
                {
                    app.cfg.download_source_index = i as i32;
                    app.mark_dirty();
                    app.docker.mc.clear();
                    app.load_manifest();
                    app.toast(format!("下载源已切换为 {name}"));
                }
            }
        });
    });

    group(ui, "版本清单来源", |ui| {
        let follow = app.cfg.manifest_source_index < 0;
        if widgets::radio(ui, follow, "跟随下载源（默认）", 460.0) && !follow {
            app.cfg.manifest_source_index = -1;
            app.mark_dirty();
            app.docker.mc.clear();
            app.load_manifest();
        }
        let labels = ["BMCLAPI", "MCBBS 镜像", "Mojang 官方"];
        for (i, label) in labels.iter().enumerate() {
            let selected = app.cfg.manifest_source_index == i as i32;
            if widgets::radio(ui, selected, label, 460.0) && !selected {
                app.cfg.manifest_source_index = i as i32;
                app.mark_dirty();
                app.docker.mc.clear();
                app.load_manifest();
            }
        }
        widgets::hint_wrapped(
            ui,
            "只影响版本清单（Minecraft 版本列表）的获取地址，依赖库与资源仍按「下载源」下载。",
        );
    });

    group(ui, "Modrinth 源", |ui| {
        widgets::hint_wrapped(
            ui,
            "Modrinth 官方接口在部分网络下不稳定；MCIM 镜像（mod.mcimirror.top）缓存了模组元数据，但文件下载仍会跳回官方 CDN。",
        );
        ui.add_space(4.0);
        let options = [
            "自动（官方优先，失败后暂用 MCIM 镜像）",
            "仅官方",
            "镜像优先（MCIM，中国大陆推荐）",
        ];
        for (i, label) in options.iter().enumerate() {
            let selected = app.cfg.modrinth_source_index == i as i32;
            if widgets::radio(ui, selected, label, 520.0) && !selected {
                app.cfg.modrinth_source_index = i as i32;
                app.mark_dirty();
                crate::services::modrinth::configure(
                    app.cfg.modrinth_source_index,
                    &app.cfg.modrinth_cdn_prefix,
                );
                app.toast(format!("Modrinth 接口源已切换为 {label}"));
            }
        }
        ui.add_space(8.0);
        let mut prefix = app.cfg.modrinth_cdn_prefix.clone();
        let resp = widgets::field(ui, "自定义文件加速前缀", &mut prefix, "https://你的反代地址");
        if resp.changed() {
            app.cfg.modrinth_cdn_prefix = prefix.clone();
            app.mark_dirty();
            crate::services::modrinth::configure(app.cfg.modrinth_source_index, &prefix);
        }
        widgets::hint_wrapped(
            ui,
            "可选：替换文件链接中的 https://cdn.modrinth.com（如自建 Cloudflare Worker / nginx 反代）；留空则直连官方 CDN。大文件自动多连接分片下载。",
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if widgets::button(
                ui,
                Btn::new(
                    if app.modrinth_speed_testing {
                        "测速中..."
                    } else {
                        "Modrinth 测速"
                    },
                    BtnKind::Secondary,
                )
                .h(32.0)
                .small()
                .icon(Icon::Refresh)
                .enabled(!app.modrinth_speed_testing),
            ) {
                app.run_modrinth_speed_test();
            }
            let names = ["官方", "MCIM"];
            for (i, name) in names.iter().enumerate() {
                let text = match app.modrinth_speed_results.get(i).and_then(|v| *v) {
                    Some(ms) if ms < 900 => format!("{name} {ms} ms"),
                    Some(ms) if ms < 2500 => format!("{name} {ms} ms（一般）"),
                    Some(ms) => format!("{name} {ms} ms（慢）"),
                    None => format!("{name} —"),
                };
                let tone = match app.modrinth_speed_results.get(i).and_then(|v| *v) {
                    Some(ms) if ms < 900 => OK_TEXT,
                    Some(_) => Color32::from_rgb(0xa4, 0x76, 0x1a),
                    None => MUTED_SOFT,
                };
                widgets::badge(ui, &text, CHIP_BG, tone);
                if app.modrinth_speed_results.get(i).and_then(|v| *v).is_some()
                    && widgets::clickable_text(ui, "用这个", Color32::from_rgb(0x16, 0x8d, 0xc3))
                {
                    app.cfg.modrinth_source_index = if i == 0 {
                        crate::services::modrinth::SOURCE_AUTO
                    } else {
                        crate::services::modrinth::SOURCE_MIRROR
                    };
                    app.mark_dirty();
                    crate::services::modrinth::configure(
                        app.cfg.modrinth_source_index,
                        &app.cfg.modrinth_cdn_prefix,
                    );
                    app.toast(format!("Modrinth 源已切换为 {name}"));
                }
            }
        });
    });

    group(ui, "并发与限速", |ui| {
        let mut threads = app.cfg.max_download_threads;
        let before = threads;
        widgets::slider_row(ui, "最大并发下载数", &mut threads, 1, 64, "");
        if threads != before {
            app.cfg.max_download_threads = threads;
            crate::services::http::set_range_chunks(
                crate::app::chunk_count_for_threads(threads as usize),
            );
            app.mark_dirty();
        }
        ui.horizontal(|ui| {
            if widgets::button(ui, Btn::new("自动（按 CPU 核数）", BtnKind::Secondary).h(30.0).small()) {
                let cpu = std::thread::available_parallelism()
                    .map(|n| n.get())
                    .unwrap_or(4);
                app.cfg.max_download_threads = (cpu * 2).clamp(4, 32) as i32;
                crate::services::http::set_range_chunks(
                    crate::app::chunk_count_for_threads(app.cfg.max_download_threads as usize),
                );
                app.mark_dirty();
                app.toast(format!("已设为 {} 个线程", app.cfg.max_download_threads));
            }
            widgets::galley(
                ui,
                &format!("CPU {} 线程", std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0)),
                F_CAPTION,
                MUTED_SOFT,
                false,
                f32::INFINITY,
            );
        });

        ui.add_space(8.0);
        let mut limit = app.cfg.download_speed_limit;
        let before = limit;
        widgets::slider_row(ui, "下载限速 (KB/s)", &mut limit, 0, 20480, "");
        if limit != before {
            app.cfg.download_speed_limit = limit;
            app.mark_dirty();
            crate::services::http::configure(&app.cfg.proxy_url, limit);
            app.toast(if limit == 0 {
                "已关闭下载限速".to_owned()
            } else {
                format!("下载限速 {limit} KB/s")
            });
        }
        widgets::hint_wrapped(ui, "0 表示不限速；限速对版本、依赖库、资源与模组下载同时生效。");
    });

    group(ui, "网络代理", |ui| {
        let mut proxy = app.cfg.proxy_url.clone();
        let resp = widgets::field(ui, "HTTP 代理", &mut proxy, "http://127.0.0.1:7890");
        if resp.changed() {
            app.cfg.proxy_url = proxy.clone();
            app.mark_dirty();
        }
        ui.horizontal(|ui| {
            if widgets::button(ui, Btn::new("应用代理", BtnKind::Primary).h(32.0).small()) {
                crate::services::http::configure(&app.cfg.proxy_url, app.cfg.download_speed_limit);
                app.toast(if app.cfg.proxy_url.trim().is_empty() {
                    "已关闭代理".to_owned()
                } else {
                    "代理已应用".to_owned()
                });
            }
            if widgets::button(ui, Btn::new("清空", BtnKind::Ghost).h(32.0).small()) {
                app.cfg.proxy_url.clear();
                app.mark_dirty();
                crate::services::http::configure("", app.cfg.download_speed_limit);
                app.toast("已关闭代理");
            }
        });
        widgets::hint_wrapped(
            ui,
            "留空表示不使用代理；支持 http://host:port 与 socks5://host:port。修改后点「应用代理」立即生效。",
        );
    });
}

fn about(app: &mut App, ui: &mut Ui) {
    group(ui, "版本与更新", |ui| {
        ui.horizontal(|ui| {
            widgets::badge(ui, "SMCL", NAVY, Color32::WHITE);
            ui.add_space(6.0);
            widgets::galley(ui, AppInfo::VERSION, F_BODY, INK, true, f32::INFINITY);
        });
        ui.add_space(6.0);
        widgets::galley(
            ui,
            "Schale Minecraft Launcher · Rust + egui 重写版 · GPL-3.0",
            F_SMALL,
            MUTED,
            false,
            ui.available_width(),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if widgets::button(
                ui,
                Btn::new(
                    if app.update_checking {
                        "检查中..."
                    } else {
                        "检查更新"
                    },
                    BtnKind::Primary,
                )
                .h(34.0)
                .small()
                .icon(Icon::Refresh)
                .enabled(!app.update_checking),
            ) {
                app.update_checked = false;
                app.check_update();
            }
            if widgets::button(ui, Btn::new("打开 Release 页面", BtnKind::Secondary).h(34.0).small()) {
                system::open_url("https://github.com/xlhmamc/SMCL/releases/latest");
            }
            if widgets::button(ui, Btn::new("项目主页", BtnKind::Ghost).h(34.0).small()) {
                system::open_url(AppInfo::REPOSITORY);
            }
        });
        if let Some(info) = &app.update_info {
            ui.add_space(8.0);
            let frame = egui::Frame::new()
                .fill(Color32::from_rgb(0xd6, 0xef, 0xfc))
                .stroke(egui::Stroke::new(1.0, Color32::from_rgb(0xb7, 0xd3, 0xdf)))
                .corner_radius(egui::CornerRadius::same(3))
                .inner_margin(Vec2::new(10.0, 8.0));
            frame.show(ui, |ui| {
                widgets::galley(
                    ui,
                    &format!("发现新版本 v{}（{}），点击右侧按钮下载", info.version, info.published),
                    F_SMALL,
                    INK,
                    true,
                    ui.available_width(),
                );
                ui.add_space(4.0);
                if widgets::button(
                    ui,
                    Btn::new("前往下载", BtnKind::Accent).h(32.0).small(),
                ) {
                    system::open_url(&info.url);
                }
            });
        } else if app.update_checked && !app.update_checking {
            ui.add_space(6.0);
            widgets::galley(
                ui,
                "当前已是最新版本。",
                F_CAPTION,
                OK_TEXT,
                false,
                ui.available_width(),
            );
        }
        let mut auto = app.cfg.check_launcher_update;
        if widgets::checkbox(ui, &mut auto, "启动时检查启动器更新") {
            app.cfg.check_launcher_update = auto;
            app.mark_dirty();
        }
    });

    group(ui, "目录", |ui| {
        ui.add_space(2.0);
        widgets::galley(
            ui,
            &format!("配置：{}", crate::services::config::config_path().display()),
            F_CAPTION,
            MUTED_SOFT,
            false,
            ui.available_width(),
        );
        widgets::galley(
            ui,
            &format!(
                "主日志：{}",
                crate::services::config::base_dir().join("smcl-latest.log").display()
            ),
            F_CAPTION,
            MUTED_SOFT,
            false,
            ui.available_width(),
        );
        widgets::galley(
            ui,
            &format!(
                "安装日志：{}",
                crate::services::config::service_log_path().display()
            ),
            F_CAPTION,
            MUTED_SOFT,
            false,
            ui.available_width(),
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if widgets::button(ui, Btn::new("打开配置目录", BtnKind::Secondary).h(32.0).small()) {
                system::open_path(&crate::services::config::base_dir());
            }
            if widgets::button(ui, Btn::new("打开日志目录", BtnKind::Ghost).h(32.0).small()) {
                system::open_path(&crate::services::config::log_dir());
            }
        });
    });

    group(ui, "许可与致谢", |ui| {
        widgets::hint_wrapped(
            ui,
            "代码以 GPL-3.0-or-later 分发；主标题标志基于 nulla2011/bluearchive-logo（MIT）；中文子集来自文泉驿微米黑。界面素材为程序化绘制，不包含游戏原始资源。",
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if widgets::button(ui, Btn::new("查看许可证", BtnKind::Secondary).h(32.0).small()) {
                system::open_path(&crate::services::config::base_dir().join("LICENSE"));
            }
            if widgets::button(ui, Btn::new("反馈问题", BtnKind::Ghost).h(32.0).small()) {
                system::open_url("https://github.com/xlhmamc/SMCL/issues");
            }
        });
    });
}
