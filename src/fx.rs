//! 点击光效：按 ba-click-fx 1.3.9 的合成结构重绘（蓝盘 + 双弧环 + 三角碎片）。
//!
//! 这是原生近似实现：沿用上游的寿命、曲线关键帧、颜色与 HDR 强度量级，
//! 用 egui 的三角/弧线/渐变网格绘制，不重放 Unity 的 mesh UV、溶解 shader 与随机序列。
//! 参数换算基准为 1920×1080 参考画面，运行时按窗口高度缩放。

use eframe::egui::{
    self, Color32, Id, LayerId, Mesh, Order, Painter, Pos2, Shape, Stroke, Vec2,
};

use crate::theme::{alpha, mix};

// ---------------- 上游常量（换算到参考像素） ----------------
const REFERENCE_HEIGHT: f32 = 1080.0;
const WORLD_TO_REF: f32 = REFERENCE_HEIGHT / 2.0; // 540
const SHARD_SCALE: f32 = 0.307_882_4;
const SHARD_UNIT: f32 = WORLD_TO_REF * SHARD_SCALE; // ≈166.3
const RING_MESH_OUTER: f32 = 1.063_668_4;

const DISK_MS: f64 = 200.0;
const DISK_RADIUS: f32 = 0.12 * 2.0 * 0.5 * WORLD_TO_REF; // 64.8
const RING_MS: f64 = 600.0;
const RING_RADIUS_MIN: f32 = 0.12 * WORLD_TO_REF * RING_MESH_OUTER;
const RING_RADIUS_MAX: f32 = 0.14 * WORLD_TO_REF * RING_MESH_OUTER;
const RING_BAND: f32 = 0.059_857_377;
const RING_ANGULAR_MULT: f32 = 11.170_107;
const SHARD_COUNT: usize = 4;
const SHARD_LIFE_MIN: f64 = 600.0;
const SHARD_LIFE_MAX: f64 = 700.0;
const SHARD_RADIUS: f32 = 0.3 * SHARD_UNIT;

// 整体尺寸系数：上游按 1080p 全屏游戏画面给的半径，桌面窗口里偏大，统一缩到 70%
const SIZE_SCALE: f32 = 0.70;

// 拖尾（TrailRenderer）：300 ms、几何带宽 2.7px、最小顶点间距 5.4px、外发光 9px
const TRAIL_MS: f64 = 300.0;
const TRAIL_WIDTH: f32 = 2.7;
const TRAIL_MIN_DIST: f32 = 5.4;
const TRAIL_GLOW: f32 = 9.0;
const SHARD_SPEED_MIN: f32 = 0.3 * SHARD_UNIT;
const SHARD_SPEED_MAX: f32 = 0.4 * SHARD_UNIT;
const SHARD_SIZE_MIN: f32 = 0.1 * SHARD_UNIT;
const SHARD_SIZE_MAX: f32 = 0.2 * SHARD_UNIT;
const MAX_BURSTS: usize = 16;

// 上游主题色 #4ca7ff 与各层终点色（HDR 颜色归一化到 0..1）
const THEME: Color32 = Color32::from_rgb(0x4c, 0xa7, 0xff);

/// 关键帧插值：keys = [(t, value)]，按 t 升序。
fn key_lerp(keys: &[(f32, f32)], t: f32) -> f32 {
    if keys.is_empty() {
        return 0.0;
    }
    if t <= keys[0].0 {
        return keys[0].1;
    }
    for w in keys.windows(2) {
        let (t0, v0) = w[0];
        let (t1, v1) = w[1];
        if t <= t1 {
            let span = (t1 - t0).max(1e-6);
            return v0 + (v1 - v0) * ((t - t0) / span);
        }
    }
    keys[keys.len() - 1].1
}

/// 关键帧插值（颜色）。
fn key_color(keys: &[(f32, Color32)], t: f32) -> Color32 {
    if keys.is_empty() {
        return Color32::WHITE;
    }
    if t <= keys[0].0 {
        return keys[0].1;
    }
    for w in keys.windows(2) {
        let (t0, c0) = w[0];
        let (t1, c1) = w[1];
        if t <= t1 {
            let span = (t1 - t0).max(1e-6);
            return mix(c0, c1, (t - t0) / span);
        }
    }
    keys[keys.len() - 1].1
}

/// 伪随机（每次点击固定种子，同一击的所有帧取同一组样本）。
struct Rng(u32);

impl Rng {
    fn new(seed: u32) -> Self {
        Self(seed.wrapping_mul(747_796_405).wrapping_add(2_891_336_453) | 1)
    }
    fn next(&mut self) -> f32 {
        // xorshift32
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x & 0xffff) as f32 / 65535.0
    }
    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.next()
    }
}

struct Ring {
    base_radius: f32,
    phase: f32,
    angular_velocity: f32,
    direction: f32,
}

struct Shard {
    angle: f32,
    radius: f32,
    speed: f32,
    size: f32,
    life: f64,
    flipped: bool,
    phase: f32,
}

struct Burst {
    origin: Pos2,
    born: f64,
    rings: [Ring; 2],
    shards: Vec<Shard>,
}

/// 世界尺寸换算系数：按窗口高度缩放后再乘整体尺寸系数。
pub fn ui_scale(screen_h: f32) -> f32 {
    (screen_h / REFERENCE_HEIGHT).clamp(0.6, 1.15) * SIZE_SCALE
}

/// 鼠标拖尾：按 TrailRenderer 的参数保存 300 ms 内的轨迹点。
#[derive(Default)]
pub struct Trail {
    points: Vec<(f64, Pos2)>,
}

impl Trail {
    /// 仅在移动超过 `minVertexDistance` 时记录新点（对应 TrailRenderer 的抽点规则）。
    pub fn push(&mut self, time: f64, pos: Pos2, min_dist: f32) {
        let add = match self.points.last() {
            Some((_, p)) => p.distance(pos) >= min_dist,
            None => true,
        };
        if add {
            self.points.push((time, pos));
        }
    }

    pub fn tick(&mut self, time: f64) {
        let life = TRAIL_MS / 1000.0;
        self.points.retain(|(t, _)| time - t < life);
        if self.points.len() > 256 {
            let drop = self.points.len() - 256;
            self.points.drain(0..drop);
        }
    }

    pub fn is_alive(&self, time: f64) -> bool {
        self.points
            .last()
            .is_some_and(|(t, _)| time - t < TRAIL_MS / 1000.0)
    }

    pub fn clear(&mut self) {
        self.points.clear();
    }

    fn draw(&self, painter: &Painter, time: f64, scale: f32, strength: f32) {
        if self.points.len() < 2 {
            return;
        }
        // s = 0 最旧 → 1 最新；顺序反过来画（旧点在先）
        let life = TRAIL_MS / 1000.0;
        let pts: Vec<(f32, Pos2)> = self
            .points
            .iter()
            .map(|(t, p)| ((1.0 - (time - t) / life) as f32, *p))
            .filter(|(s, _)| *s > 0.02) // 已完全透明的旧点不必再构造几何
            .collect();
        if pts.len() < 2 {
            return;
        }
        // 桌面窗口下 2.7px 会缩到 1px 出头，自定义 mesh 没有 AA 会显得断续，
        // 这里给一个最小可见宽度并用多层软边过渡。
        let w = (TRAIL_WIDTH * scale).max(2.6);
        // 外发光（outerGlowWidth 9px 的 Bloom 近似）先画，再叠亮芯
        let half = |s: f32| w * 0.5 * (0.30 + 0.70 * smoothstep(0.35, 1.0, s));
        let strength = strength.clamp(0.0, 1.0);
        let paint = |k: f32, a: f32, white: bool| {
            let mesh = ribbon_aa(&pts, |s| half(s) * k, |s| {
                let c = if white {
                    Color32::from_rgb(0xdc, 0xf2, 255)
                } else {
                    trail_color(s)
                };
                alpha(c, trail_alpha(s) * a * strength)
            });
            painter.add(Shape::mesh(mesh));
        };
        // outerGlowWidth 9px 的 Bloom 近似 → 主带 → 白色亮芯
        paint(TRAIL_GLOW / TRAIL_WIDTH, 0.14, false);
        paint(2.4, 0.22, false);
        paint(1.0, 0.92, false);
        paint(0.34, 0.45, true);
    }
}

/// 纵向覆盖包络（coverageLongitudinalKeys + textureLongitudinalKeys 的合并近似）：
/// 最旧的 25% 完全透明，之后 smootherstep 升到满强度。
fn trail_alpha(s: f32) -> f32 {
    if s <= 0.2485 {
        return 0.0;
    }
    let t = ((s - 0.2485) / (0.81 - 0.2485)).clamp(0.0, 1.0);
    let e = t * t * t * (t * (t * 6.0 - 15.0) + 10.0); // smootherstep
    e
}

/// 颜色渐变：旧端近透明黑蓝 → 新端 #00A8FF（上游 gradient 的线性值转 sRGB）
fn trail_color(s: f32) -> Color32 {
    let keys: [(f32, (f32, f32, f32)); 3] = [
        (0.0, (0x0a as f32, 0x2a as f32, 0x45 as f32)),
        (0.58, (0x1f as f32, 0x6f as f32, 0xa8 as f32)),
        (0.98, (0x00 as f32, 0xa8 as f32, 0xff as f32)),
    ];
    if s <= keys[0].0 {
        let (r, g, b) = keys[0].1;
        return Color32::from_rgb(r as u8, g as u8, b as u8);
    }
    for w in keys.windows(2) {
        let (t0, c0) = w[0];
        let (t1, c1) = w[1];
        if s <= t1 {
            let k = ((s - t0) / (t1 - t0)).clamp(0.0, 1.0);
            return Color32::from_rgb(
                (c0.0 + (c1.0 - c0.0) * k) as u8,
                (c0.1 + (c1.1 - c0.1) * k) as u8,
                (c0.2 + (c1.2 - c0.2) * k) as u8,
            );
        }
    }
    let (r, g, b) = keys[2].1;
    Color32::from_rgb(r as u8, g as u8, b as u8)
}

/// 带 1px 羽化边的 ribbon：每点 4 个顶点（外左 / 左 / 右 / 外右），
/// 外侧 alpha 为 0，中间为实体，从而在自绘 mesh 上获得抗锯齿边缘。
fn ribbon_aa(
    pts: &[(f32, Pos2)],
    half_at: impl Fn(f32) -> f32,
    color_at: impl Fn(f32) -> Color32,
) -> Mesh {
    let mut mesh = Mesh::default();
    let n = pts.len();
    const FEATHER: f32 = 1.4;
    let mut lanes: Vec<[Pos2; 4]> = Vec::with_capacity(n);
    for i in 0..n {
        let prev = pts[i.saturating_sub(1)].1;
        let next = pts[(i + 1).min(n - 1)].1;
        let dir = (next - prev).normalized();
        let nrm = Vec2::new(-dir.y, dir.x);
        let h = half_at(pts[i].0).max(0.35);
        let p = pts[i].1;
        lanes.push([
            p + nrm * (h + FEATHER),
            p + nrm * h,
            p - nrm * h,
            p - nrm * (h + FEATHER),
        ]);
    }
    for (i, lane) in lanes.iter().enumerate() {
        let c = color_at(pts[i].0);
        let clear = alpha(c, 0.0);
        mesh.colored_vertex(lane[0], clear);
        mesh.colored_vertex(lane[1], c);
        mesh.colored_vertex(lane[2], c);
        mesh.colored_vertex(lane[3], clear);
    }
    for i in 0..n.saturating_sub(1) {
        let a = (i * 4) as u32;
        for k in 0..3u32 {
            mesh.add_triangle(a + k, a + k + 1, a + 4 + k);
            mesh.add_triangle(a + k + 1, a + 5 + k, a + 4 + k);
        }
    }
    mesh
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// 全局点击光效状态。挂在 App 中，绘制在 Tooltip 图层（位于所有弹窗之上）。
#[derive(Default)]
pub struct ClickFx {
    bursts: Vec<Burst>,
    trail: Trail,
    /// 拖尾强度：按住左键时 1.0，仅悬停移动时 0.5
    trail_strength: f32,
}

impl ClickFx {
    pub fn spawn(&mut self, pos: Pos2, time: f64, seed: u32) {
        if self.bursts.len() >= MAX_BURSTS {
            self.bursts.remove(0);
        }
        let mut rng = Rng::new(seed ^ 0x9e37_79b9);
        let dir = if rng.next() > 0.5 { 1.0 } else { -1.0 };
        // 上游 two rings 是两颗粒子：半径、相位、角速度各自独立随机
        let ring_pair = [0, 1].map(|_| {
            let radius = rng.range(RING_RADIUS_MIN, RING_RADIUS_MAX);
            Ring {
                base_radius: radius,
                phase: rng.range(0.0, std::f32::consts::TAU),
                angular_velocity: rng.range(0.149_039_03, 0.158_653_84) * RING_ANGULAR_MULT,
                direction: dir,
            }
        });
        let rings = ring_pair;

        let mut shards = Vec::with_capacity(SHARD_COUNT);
        for _ in 0..SHARD_COUNT {
            shards.push(Shard {
                angle: rng.range(0.0, std::f32::consts::TAU),
                radius: SHARD_RADIUS * rng.range(0.85, 1.15),
                speed: rng.range(SHARD_SPEED_MIN, SHARD_SPEED_MAX),
                size: rng.range(SHARD_SIZE_MIN, SHARD_SIZE_MAX),
                life: rng.range(SHARD_LIFE_MIN as f32, SHARD_LIFE_MAX as f32) as f64,
                flipped: rng.next() > 0.5,
                phase: rng.range(0.0, 1.0),
            });
        }

        self.bursts.push(Burst {
            origin: pos,
            born: time,
            rings,
            shards,
        });
    }

    /// 拖尾：移动时逐点累积；按紧左键时更亮。
    pub fn trail_push(&mut self, time: f64, pos: Pos2, scale: f32, pressed: bool) {
        self.trail_strength = if pressed { 1.0 } else { 0.5 };
        self.trail.push(time, pos, TRAIL_MIN_DIST * scale);
    }

    pub fn trail_tick(&mut self, time: f64) {
        self.trail.tick(time);
    }

    pub fn is_alive(&self, time: f64) -> bool {
        self.trail.is_alive(time)
            || self
                .bursts
                .iter()
                .any(|b| time - b.born < (SHARD_LIFE_MAX + 50.0) / 1000.0)
    }

    pub fn clear(&mut self) {
        self.bursts.clear();
        self.trail.clear();
    }

    pub fn tick(&mut self, time: f64) {
        self.bursts
            .retain(|b| time - b.born < (SHARD_LIFE_MAX + 50.0) / 1000.0);
        self.trail.tick(time);
    }

    pub fn draw(&self, ctx: &egui::Context, time: f64, screen_h: f32) {
        if self.bursts.is_empty() && self.trail.points.is_empty() {
            return;
        }
        let scale = ui_scale(screen_h);
        let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::new("ba_click_fx")));
        self.trail.draw(&painter, time, scale, self.trail_strength.max(0.5));
        for burst in &self.bursts {
            let age = time - burst.born;
            draw_disk(&painter, burst, age, scale);
            draw_rings(&painter, burst, age, scale);
            draw_shards(&painter, burst, age, scale);
        }
    }
}

/// 蓝盘：白→蓝，实心到 0.84R 后在 0.92R 处陡降到 0（Circle_01 的径向能量）。
fn draw_disk(painter: &Painter, burst: &Burst, age: f64, scale: f32) {
    let t = age / (DISK_MS / 1000.0);
    if !(0.0..=1.0).contains(&t) {
        return;
    }
    let tf = t as f32;
    let size = key_lerp(&[(0.0, 0.325_835_82), (0.213_928_22, 0.715_977_3), (1.0, 1.0)], tf);
    let radius = DISK_RADIUS * scale * size;
    let color = key_color(
        &[
            (0.0, Color32::WHITE),
            (0.120_592_1, Color32::from_rgb(61, 100, 255)),
        ],
        tf,
    );
    let a = key_lerp(&[(0.0, 1.0), (0.108_827_3, 1.0), (1.0, 0.0)], tf);

    let segs = 32usize;
    let mut mesh = Mesh::default();
    // 单次径向衰减：中心接近实心，向外平滑过渡到 1.2R 归零（软边 + 柔光）
    // 上游 textureRadialEnergyKeys：0.84R 之前满强度，0.92R 处归零；
    // 这里保留满强度区并补一段外扩柔光，避免出现生硬描边。
    let rings: [(f32, f32); 6] = [
        (0.0, 0.86),
        (0.50, 0.86),
        (0.82, 0.83),
        (0.90, 0.38),
        (1.00, 0.12),
        (1.22, 0.0),
    ];
    let mut ring_starts: Vec<(u32, usize)> = Vec::new();
    for (rf, af) in rings {
        let start = mesh.vertices.len() as u32;
        let count = if rf <= 0.001 { 1 } else { segs };
        for i in 0..count {
            let ang = i as f32 / segs as f32 * std::f32::consts::TAU;
            let p = burst.origin + Vec2::angled(ang) * (radius * rf);
            mesh.colored_vertex(p, alpha(color, a * af));
        }
        ring_starts.push((start, count));
    }
    for i in 0..segs {
        let r1 = ring_starts[1].0;
        let next = r1 + ((i as u32 + 1) % segs as u32);
        mesh.add_triangle(ring_starts[0].0, r1 + i as u32, next);
    }
    for w in 1..ring_starts.len() - 1 {
        let r1 = ring_starts[w].0;
        let r2 = ring_starts[w + 1].0;
        for i in 0..segs {
            let n = (i as u32 + 1) % segs as u32;
            mesh.add_triangle(r1 + i as u32, r1 + n, r2 + i as u32);
            mesh.add_triangle(r1 + n, r2 + n, r2 + i as u32);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// 双环：半径按 sizeKeys 扩张，dissolve 关键帧驱动可见弧长（环"画入"的过程），
/// 断口随角速度逆时针旋转，外加深色 HDR 亮芯与柔光。
fn draw_rings(painter: &Painter, burst: &Burst, age: f64, scale: f32) {
    let t = age / (RING_MS / 1000.0);
    if !(0.0..=1.0).contains(&t) {
        return;
    }
    let tf = t as f32;
    let size = key_lerp(&[(0.007_209_778, 0.420_508_98), (0.213_928_22, 0.715_977_3), (1.0, 1.0)], tf);
    let color = key_color(
        &[
            (0.111_772_3, Color32::WHITE),
            (0.500_007_6, Color32::from_rgb(76, 167, 255)),
        ],
        tf,
    );
    // dissolveKeys: [0,1] → [0.2,0] → [1,1]，映射成可见弧长的占比
    let coverage = key_lerp(&[(0.0, 1.0), (0.2, 0.0), (1.0, 1.0)], tf).clamp(0.0, 1.0);

    const GAP: f32 = 0.34; // 环的固定缺口（弧度）
    let tau = std::f32::consts::TAU;
    for ring in &burst.rings {
        let radius = ring.base_radius * scale * size;
        let width = (radius * RING_BAND).max(1.3);
        let spin = ring.phase + ring.angular_velocity * age as f32 * ring.direction;

        // 单段扫掠弧：dissolve 直接控制可见弧长，缺口固定，看起来像环在"画入"
        let span = tau - GAP;
        let sweep = (span * coverage).max(0.0);
        if sweep <= 0.01 {
            continue;
        }
        let start_ang = spin;
        let steps = 48;
        let mut pts = Vec::with_capacity(steps + 1);
        for k in 0..=steps {
            let ang = start_ang + sweep * (k as f32 / steps as f32);
            pts.push(burst.origin + Vec2::angled(ang) * radius);
        }
        // 柔光（bloom 近似）
        painter.add(Shape::line(
            pts.clone(),
            Stroke::new(width * 3.4, alpha(color, 0.10)),
        ));
        painter.add(Shape::line(
            pts.clone(),
            Stroke::new(width * 1.9, alpha(color, 0.22)),
        ));
        painter.add(Shape::line(pts.clone(), Stroke::new(width, alpha(color, 0.90))));
        // 亮芯：与主带同心，白色能量更高
        painter.add(Shape::line(
            pts,
            Stroke::new(width * 0.34, alpha(Color32::WHITE, 0.60)),
        ));
    }
}

/// 三角碎片：随机出生角/半径/速度/大小/正反，alpha 按关键帧多次闪烁。
fn draw_shards(painter: &Painter, burst: &Burst, age: f64, scale: f32) {
    let color_keys: [(f32, Color32); 7] = [
        (0.0, Color32::WHITE),
        (0.182_360_6, Color32::WHITE),
        (0.282_353, Color32::from_rgb(95, 197, 255)),
        (0.461_768_5, Color32::from_rgb(95, 197, 255)),
        (0.661_768_5, Color32::from_rgb(90, 186, 241)),
        (0.826_474_4, Color32::from_rgb(95, 197, 255)),
        (1.0, Color32::from_rgb(95, 197, 255)),
    ];
    let alpha_keys: [(f32, f32); 9] = [
        (0.0, 1.0),
        (0.288_242_9, 1.0),
        (0.364_705_9, 0.0),
        (0.470_588_2, 1.0),
        (0.573_525_6, 0.0),
        (0.667_643_2, 1.0),
        (0.755_886_2, 0.0),
        (0.852_948_8, 1.0),
        (1.0, 1.0),
    ];
    let size_keys: [(f32, f32); 3] = [(0.0, 0.0), (0.154_45, 1.0), (1.0, 0.0)];

    for shard in &burst.shards {
        let t = age / (shard.life / 1000.0);
        if !(0.0..=1.0).contains(&t) {
            continue;
        }
        let tf = t as f32;
        let dist = shard.radius * scale + shard.speed * scale * age as f32;
        let pos = burst.origin + Vec2::angled(shard.angle) * dist;
        let size = shard.size * scale * key_lerp(&size_keys, tf);
        if size <= 0.3 {
            continue;
        }
        let color = key_color(&color_keys, tf);
        let a = key_lerp(&alpha_keys, tf);
        let flip = if shard.flipped { -1.0 } else { 1.0 }; // 垂直翻转（上/下三角帧）
        // 轻微朝向抖动，避免所有碎片完全同向
        let tilt = (shard.phase - 0.5) * 0.5;

        let unit = |x: f32, y: f32| {
            let v = Vec2::new(x, y * flip);
            Vec2::new(
                v.x * tilt.cos() - v.y * tilt.sin(),
                v.x * tilt.sin() + v.y * tilt.cos(),
            )
        };
        let tri = vec![
            pos + unit(-0.48, 0.36) * size,
            pos + unit(0.48, 0.36) * size,
            pos + unit(0.0, -0.46) * size,
        ];
        // 外发光（HDR 强度 5.99 的近似：两圈逐渐变淡的放大三角形）
        for (k, ga) in [(1.9_f32, 0.12_f32), (1.35, 0.20)] {
            let glow: Vec<Pos2> = tri
                .iter()
                .map(|p| pos + (*p - pos) * k)
                .collect();
            painter.add(Shape::convex_polygon(
                glow,
                alpha(color, a * ga),
                Stroke::NONE,
            ));
        }
        painter.add(Shape::convex_polygon(
            tri,
            alpha(color, a * 0.95),
            Stroke::NONE,
        ));
    }
}
