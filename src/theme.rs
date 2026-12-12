//! Blue Archive 主题层：配色、字体、间距与 egui 全局样式。
//!
//! 色值取自 ba-frontend-style 技能的序列化 tint 基线，按钮填充只允许
//! 青蓝 / 浅蓝 / 白 / 黄四种；藏青、深蓝与灰色只用于文字、描边与结构。

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle,
    Vec2,
};
use std::sync::Arc;

// ---------- 颜色 ----------
pub const NAVY: Color32 = Color32::from_rgb(0x2d, 0x4c, 0x72); // 深蓝结构
pub const INK: Color32 = Color32::from_rgb(0x2d, 0x46, 0x64); // 藏青内容/文字
pub const ICON_BLUE: Color32 = Color32::from_rgb(0x46, 0x63, 0x97); // 蓝灰图标
pub const CYAN: Color32 = Color32::from_rgb(0x72, 0xda, 0xff); // 青色装饰/主操作面
pub const BTN_CYAN: Color32 = Color32::from_rgb(0x72, 0xda, 0xff);
pub const BTN_PALE: Color32 = Color32::from_rgb(0xea, 0xf4, 0xff);
pub const BTN_WHITE: Color32 = Color32::from_rgb(0xff, 0xff, 0xff);
pub const BTN_YELLOW: Color32 = Color32::from_rgb(0xff, 0xd3, 0x40);
pub const YELLOW_LINE: Color32 = Color32::from_rgb(0xff, 0xee, 0x00); // 标题细线
pub const PAPER: Color32 = Color32::from_rgb(0xff, 0xff, 0xff);
pub const POPUP: Color32 = Color32::from_rgb(0xf0, 0xf0, 0xf0);
pub const POPUP_HEADER: Color32 = Color32::from_rgb(0xee, 0xf3, 0xf4);
pub const OPTIONS_RAIL: Color32 = Color32::from_rgb(0xc5, 0xea, 0xfb); // 浅蓝分类栏
pub const RAIL_TEXT: Color32 = Color32::from_rgb(0x24, 0x57, 0x6d);
pub const MUTED: Color32 = Color32::from_rgb(0x4c, 0x58, 0x66);
pub const MUTED_SOFT: Color32 = Color32::from_rgb(0x78, 0x85, 0x90);
pub const LINE: Color32 = Color32::from_rgb(0xd4, 0xe2, 0xeb);
pub const LINE_SOFT: Color32 = Color32::from_rgb(0xdd, 0xe7, 0xee);
pub const FIELD_BG: Color32 = Color32::from_rgb(0xf3, 0xf8, 0xfc);
pub const FIELD_BORDER: Color32 = Color32::from_rgb(0xa6, 0xbf, 0xd1);
pub const DANGER_TEXT: Color32 = Color32::from_rgb(0x91, 0x33, 0x33); // 仅文字/描边
pub const DISABLED_FILL: Color32 = Color32::from_rgb(0xdc, 0xe3, 0xe9);
pub const DISABLED_TEXT: Color32 = Color32::from_rgb(0x61, 0x73, 0x86);
pub const SKY_TOP: Color32 = Color32::from_rgb(0x8f, 0xd2, 0xf2);
pub const SKY_BOTTOM: Color32 = Color32::from_rgb(0xd8, 0xef, 0xfb);

// ---------- 半径 / 间距 ----------
pub const R_SM: u8 = 4;
pub const R_MD: u8 = 7;
pub const R_LG: u8 = 12;

pub const PAD_X: f32 = 22.0;
pub const PAD_Y: f32 = 16.0;
pub const ROW_GAP: f32 = 8.0;

// ---------- 字号 ----------
pub const F_BRAND: f32 = 20.0;
pub const F_TITLE: f32 = 21.0;
pub const F_HEAD: f32 = 17.0;
pub const F_BODY: f32 = 14.0;
pub const F_SMALL: f32 = 12.5;
pub const F_CAPTION: f32 = 11.0;
pub const F_MONO: f32 = 12.0;

// ---------- 交互与层次 ----------
pub const ROW_HOVER: Color32 = Color32::from_rgb(0xf6, 0xfb, 0xff);
pub const ROW_SELECTED: Color32 = Color32::from_rgb(0xe8, 0xf7, 0xff);
pub const SHADOW_SOFT: Color32 = Color32::from_rgb(0xe4, 0xec, 0xf2);
pub const CHIP_BG: Color32 = Color32::from_rgb(0xf1, 0xf7, 0xfc);
pub const OK_TEXT: Color32 = Color32::from_rgb(0x1f, 0x6f, 0x49);

/// 全局「减少动态效果」开关（由 App 每帧同步）；控件据此跳过过渡动画。
pub static REDUCE_MOTION: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub fn reduce_motion() -> bool {
    REDUCE_MOTION.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn alpha(c: Color32, a: f32) -> Color32 {
    let a = (a.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        f(a.r(), b.r()),
        f(a.g(), b.g()),
        f(a.b(), b.b()),
        f(a.a(), b.a()),
    )
}

// ---------- 字体 ----------
/// 内嵌的中文子集（文泉驿微米黑，TrueType/glyf，覆盖 GB2312 + 拉丁 + 常用符号）。
/// 体积 1.3MB，用 `pyftsubset` 生成；完整版权说明见 assets/fonts/LICENSE.txt。
const EMBEDDED_SANS: &[u8] = include_bytes!("../assets/fonts/smcl-sans.ttf");

fn sfnt_has_glyf(data: &[u8]) -> bool {
    // 只接受带 glyf 表的 TrueType 轮廓字体：CFF (Noto Sans CJK .ttc) 在 ab_glyph 中无法栅格化。
    if data.len() < 12 {
        return false;
    }
    let tag = &data[0..4];
    if tag == b"ttcf" {
        // 字体集合：取第一个 face 的偏移
        if data.len() < 16 {
            return false;
        }
        let off = u32::from_be_bytes([data[12], data[13], data[14], data[15]]) as usize;
        return face_has_glyf(data, off);
    }
    face_has_glyf(data, 0)
}

fn face_has_glyf(data: &[u8], base: usize) -> bool {
    if data.len() < base + 12 {
        return false;
    }
    let num_tables = u16::from_be_bytes([data[base + 4], data[base + 5]]) as usize;
    for i in 0..num_tables {
        let rec = base + 12 + i * 16;
        if rec + 4 > data.len() {
            return false;
        }
        if &data[rec..rec + 4] == b"glyf" {
            return true;
        }
    }
    false
}

fn system_cjk_candidates() -> Vec<&'static str> {
    if cfg!(target_os = "windows") {
        vec![
            "C:/Windows/Fonts/msyh.ttc",
            "C:/Windows/Fonts/msyh.ttf",
            "C:/Windows/Fonts/simhei.ttf",
            "C:/Windows/Fonts/Deng.ttf",
        ]
    } else if cfg!(target_os = "macos") {
        vec![
            "/System/Library/Fonts/PingFang.ttc",
            "/System/Library/Fonts/Hiragino Sans GB.ttc",
            "/Library/Fonts/Arial Unicode.ttf",
        ]
    } else {
        vec![
            "/usr/share/fonts/truetype/msyh.ttc",
            "/usr/share/fonts/wenquanyi/wqy-microhei/wqy-microhei.ttc",
            "/usr/share/fonts/wenquanyi/wqy-zenhei/wqy-zenhei.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
            "/usr/share/fonts/wqy-microhei/wqy-microhei.ttc",
            "/usr/share/fonts/google-droid/DroidSansFallback.ttf",
            "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
        ]
    }
}

/// 安装字体：系统 TrueType 中文字体优先（字形更全），内嵌子集兜底。
pub fn install_fonts(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();

    defs.font_data.insert(
        "smcl-embed".to_owned(),
        Arc::new(FontData::from_static(EMBEDDED_SANS)),
    );

    let mut family_order: Vec<String> = Vec::new();
    for path in system_cjk_candidates() {
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        if !sfnt_has_glyf(&bytes) {
            continue;
        }
        let name = format!("sys:{}", path);
        defs.font_data
            .insert(name.clone(), Arc::new(FontData::from_owned(bytes)));
        family_order.push(name);
        break;
    }
    family_order.push("smcl-embed".to_owned());

    let prop = defs
        .families
        .entry(FontFamily::Proportional)
        .or_default();
    for (i, name) in family_order.iter().enumerate() {
        prop.insert(i, name.clone());
    }

    // 等宽族：默认 Hack 负责 ASCII 对齐，中文回落到内嵌字体。
    let mono = defs.families.entry(FontFamily::Monospace).or_default();
    let mut idx = 0;
    for name in &family_order {
        mono.insert(idx, name.clone());
        idx += 1;
    }

    ctx.set_fonts(defs);
}

/// 全局 egui 样式（输入框、下拉、滚动条、滑杆等内建控件的 BA 化）。
pub fn configure_style(ctx: &egui::Context) {
    let mut style = egui::Style::default();

    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.spacing.interact_size = Vec2::new(44.0, 34.0);
    style.animation_time = 0.167;
    style.spacing.scroll.bar_width = 9.0;
    style.spacing.scroll.floating = false;
    style.spacing.scroll.foreground_color = false;
    style.spacing.scroll.bar_inner_margin = 6.0;
    style.spacing.scroll.bar_outer_margin = 2.0;
    style.spacing.scroll.handle_min_length = 28.0;

    style.text_styles = [
        (TextStyle::Heading, font(F_HEAD)),
        (TextStyle::Body, font(F_BODY)),
        (TextStyle::Button, font(F_BODY)),
        (TextStyle::Small, font(F_CAPTION)),
        (TextStyle::Monospace, FontId::new(F_MONO, FontFamily::Monospace)),
    ]
    .into();

    let mut v = egui::Visuals::light();
    v.override_text_color = Some(INK);
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = POPUP;
    v.window_stroke = Stroke::new(1.0, LINE);
    v.window_corner_radius = CornerRadius::same(R_LG);
    v.menu_corner_radius = CornerRadius::same(R_SM);
    v.extreme_bg_color = FIELD_BG;
    v.faint_bg_color = Color32::from_rgb(0xf6, 0xfa, 0xfd);
    v.hyperlink_color = Color32::from_rgb(0x16, 0x8d, 0xc3);
    v.selection.bg_fill = Color32::from_rgb(0xbd, 0xeb, 0xff);
    v.selection.stroke = Stroke::new(1.0, INK);
    v.text_cursor.stroke = Stroke::new(1.6, INK);

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = PAPER;
    w.noninteractive.weak_bg_fill = PAPER;
    w.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    w.noninteractive.fg_stroke = Stroke::new(1.0, INK);
    w.noninteractive.corner_radius = CornerRadius::same(R_SM);

    w.inactive.bg_fill = BTN_PALE;
    w.inactive.weak_bg_fill = BTN_PALE;
    w.inactive.bg_stroke = Stroke::new(1.0, FIELD_BORDER);
    w.inactive.fg_stroke = Stroke::new(1.0, INK);
    w.inactive.corner_radius = CornerRadius::same(R_SM);

    w.hovered.bg_fill = Color32::from_rgb(0xf4, 0xfb, 0xff);
    w.hovered.weak_bg_fill = Color32::from_rgb(0xf4, 0xfb, 0xff);
    w.hovered.bg_stroke = Stroke::new(1.0, CYAN);
    w.hovered.fg_stroke = Stroke::new(1.4, INK);
    w.hovered.corner_radius = CornerRadius::same(R_SM);

    w.active.bg_fill = Color32::from_rgb(0xe2, 0xf4, 0xfd);
    w.active.weak_bg_fill = Color32::from_rgb(0xe2, 0xf4, 0xfd);
    w.active.bg_stroke = Stroke::new(1.0, ICON_BLUE);
    w.active.fg_stroke = Stroke::new(1.4, NAVY);
    w.active.corner_radius = CornerRadius::same(R_SM);

    w.open.bg_fill = Color32::from_rgb(0xef, 0xf9, 0xff);
    w.open.weak_bg_fill = Color32::from_rgb(0xef, 0xf9, 0xff);
    w.open.bg_stroke = Stroke::new(1.0, FIELD_BORDER);
    w.open.fg_stroke = Stroke::new(1.0, INK);
    w.open.corner_radius = CornerRadius::same(R_SM);

    style.visuals = v;
    ctx.all_styles_mut(|target| {
        *target = style.clone();
    });
}
