//! 全局任务进度：后台下载/安装线程上报，UI 每帧读取快照显示。
//!
//! 一个任务（`begin` 返回的 `Guard`）拥有若干阶段（`stage_*`），每个阶段有
//! 自己的绝对进度区间 `[start, end]`（0..1）。阶段内可以按字节或文件数推进；
//! 未提供总数时保持「不确定」状态，由界面显示流动动画。

use std::sync::{Mutex, OnceLock};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// 没有可计算的进度（例如外部安装器运行中）
    Indeterminate,
    /// 按文件数推进
    Counts,
    /// 按字节推进
    Bytes,
}

struct State {
    generation: u64,
    active: bool,
    title: String,
    detail: String,
    start: f32,
    end: f32,
    fraction: f32,
    mode: Mode,
    count_done: u64,
    count_total: u64,
    bytes_done: u64,
    bytes_total: u64,
}

impl Default for State {
    fn default() -> Self {
        Self {
            generation: 0,
            active: false,
            title: String::new(),
            detail: String::new(),
            start: 0.0,
            end: 1.0,
            fraction: 0.0,
            mode: Mode::Indeterminate,
            count_done: 0,
            count_total: 0,
            bytes_done: 0,
            bytes_total: 0,
        }
    }
}

/// 某一时刻的进度快照（供 UI 读取）。
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub title: String,
    pub detail: String,
    pub fraction: f32,
    pub indeterminate: bool,
}

fn state() -> &'static Mutex<State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(State::default()))
}

fn lock() -> std::sync::MutexGuard<'static, State> {
    match state().lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// 任务守卫：创建新任务，Drop 时结束（只结束自己这一代任务）。
pub struct Guard {
    generation: u64,
}

/// 开始一个用户可见的任务，返回的守卫在作用域结束时自动关闭任务。
pub fn begin(title: &str) -> Guard {
    let mut s = lock();
    s.generation = s.generation.wrapping_add(1);
    s.active = true;
    s.title = title.to_owned();
    s.detail.clear();
    s.start = 0.0;
    s.end = 1.0;
    s.fraction = 0.0;
    s.mode = Mode::Indeterminate;
    s.count_done = 0;
    s.count_total = 0;
    s.bytes_done = 0;
    s.bytes_total = 0;
    Guard {
        generation: s.generation,
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        let mut s = lock();
        if s.generation == self.generation {
            s.active = false;
        }
    }
}

/// 当前是否有进行中的任务。
pub fn active() -> bool {
    lock().active
}

/// 读取当前任务快照；没有任务时返回 `None`。
pub fn snapshot() -> Option<Snapshot> {
    let s = lock();
    if !s.active {
        return None;
    }
    Some(Snapshot {
        title: s.title.clone(),
        detail: s.detail.clone(),
        fraction: s.fraction.clamp(0.0, 1.0),
        indeterminate: s.mode == Mode::Indeterminate
            || (s.mode == Mode::Bytes && s.bytes_total == 0),
    })
}

/// 当前阶段区间（没有活动任务时返回 0..1）。
pub fn current_range() -> (f32, f32) {
    let s = lock();
    if s.active { (s.start, s.end) } else { (0.0, 1.0) }
}

fn recompute(s: &mut State) {
    let span = (s.end - s.start).max(0.0);
    let within = match s.mode {
        Mode::Counts if s.count_total > 0 => s.count_done as f32 / s.count_total as f32,
        Mode::Bytes if s.bytes_total > 0 => s.bytes_done as f32 / s.bytes_total as f32,
        _ => 0.0,
    }
    .clamp(0.0, 1.0);
    s.fraction = s.start + span * within;
}

/// 设置一个「不确定进度」阶段。
pub fn stage(start: f32, end: f32, label: &str) {
    let mut s = lock();
    if !s.active {
        return;
    }
    s.start = start.clamp(0.0, 1.0);
    s.end = end.clamp(s.start, 1.0);
    s.fraction = s.start;
    s.mode = Mode::Indeterminate;
    s.detail = label.to_owned();
    s.count_done = 0;
    s.count_total = 0;
    s.bytes_done = 0;
    s.bytes_total = 0;
}

/// 设置一个按文件数推进的阶段。
pub fn stage_counts(start: f32, end: f32, label: &str, total: usize) {
    let mut s = lock();
    if !s.active {
        return;
    }
    s.start = start.clamp(0.0, 1.0);
    s.end = end.clamp(s.start, 1.0);
    s.fraction = s.start;
    s.mode = if total > 0 { Mode::Counts } else { Mode::Indeterminate };
    s.detail = label.to_owned();
    s.count_done = 0;
    s.count_total = total as u64;
    s.bytes_done = 0;
    s.bytes_total = 0;
}

/// 设置一个按字节推进的阶段；`total` 为 0 时先显示不确定动画，
/// 等 HTTP 响应头给出长度后自动转为确定进度。
pub fn stage_bytes(start: f32, end: f32, label: &str, total: u64) {
    let mut s = lock();
    if !s.active {
        return;
    }
    s.start = start.clamp(0.0, 1.0);
    s.end = end.clamp(s.start, 1.0);
    s.fraction = s.start;
    s.mode = Mode::Bytes;
    s.detail = label.to_owned();
    s.count_done = 0;
    s.count_total = 0;
    s.bytes_done = 0;
    s.bytes_total = total;
}

/// 把当前阶段切换为字节模式（保留当前区间）；用于下载单个文件前。
pub fn use_bytes(total: u64) {
    let mut s = lock();
    if !s.active {
        return;
    }
    s.mode = Mode::Bytes;
    s.bytes_done = 0;
    s.bytes_total = total;
    s.fraction = s.start;
}

/// 更新当前阶段的说明文字。
pub fn set_detail(detail: &str) {
    let mut s = lock();
    if !s.active {
        return;
    }
    s.detail = detail.to_owned();
}

/// 按字节推进。
pub fn bytes_add(n: u64) {
    if n == 0 {
        return;
    }
    let mut s = lock();
    if !s.active || s.mode != Mode::Bytes {
        return;
    }
    s.bytes_done = s.bytes_done.saturating_add(n);
    if s.bytes_total > 0 {
        recompute(&mut s);
    }
}

/// 回退已上报的字节数（重试或分片失败时避免重复计数）。
pub fn bytes_sub(n: u64) {
    if n == 0 {
        return;
    }
    let mut s = lock();
    if !s.active || s.mode != Mode::Bytes {
        return;
    }
    s.bytes_done = s.bytes_done.saturating_sub(n);
    if s.bytes_total > 0 {
        recompute(&mut s);
    }
}

/// 重置当前阶段的字节计数（切换候选源或分片回退时使用）。
pub fn bytes_reset() {
    let mut s = lock();
    if !s.active || s.mode != Mode::Bytes {
        return;
    }
    s.bytes_done = 0;
    s.fraction = s.start;
}

/// 未知总长度时，用响应头 Content-Length 补齐总字节数。
pub fn bytes_set_total(total: u64) {
    if total == 0 {
        return;
    }
    let mut s = lock();
    if !s.active || s.mode != Mode::Bytes || s.bytes_total > 0 {
        return;
    }
    s.bytes_total = total;
    recompute(&mut s);
}

/// 按文件数推进。
pub fn count_set(done: usize, total: usize, detail: &str) {
    let mut s = lock();
    if !s.active || s.mode != Mode::Counts {
        return;
    }
    s.count_done = done as u64;
    if total > 0 {
        s.count_total = total as u64;
    }
    s.detail = detail.to_owned();
    recompute(&mut s);
}

/// 桥接旧的 `Event::Progress(done, total, text)` 回调：只更新说明文字，
/// 若当前阶段尚未设置总数（不确定模式）则忽略比例，保持流动动画。
pub fn event(done: usize, total: usize, text: &str) {
    let mut s = lock();
    if !s.active {
        return;
    }
    s.detail = text.to_owned();
    // 阶段按文件数推进但尚未给出总数时，用回调的 total 补上
    if s.mode == Mode::Counts && s.count_total == 0 && total > 0 {
        s.count_done = done as u64;
        s.count_total = total as u64;
        recompute(&mut s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stages_bytes_counts_and_guard() {
        let guard = begin("测试任务");
        assert!(active());
        stage_bytes(0.0, 0.5, "下载", 1000);
        bytes_add(250);
        let s = snapshot().expect("任务应处于活动状态");
        assert!((s.fraction - 0.125).abs() < 1e-4, "fraction={}", s.fraction);
        assert!(!s.indeterminate);
        // 未知总长度时先用响应头补齐
        stage_bytes(0.0, 0.5, "未知大小", 0);
        assert!(snapshot().unwrap().indeterminate);
        bytes_add(100);
        bytes_set_total(400);
        let s = snapshot().unwrap();
        assert!(!s.indeterminate);
        assert!((s.fraction - 0.125).abs() < 1e-4);
        // 文件数阶段
        stage_counts(0.5, 1.0, "写入", 4);
        count_set(2, 4, "2/4");
        let s = snapshot().unwrap();
        assert!((s.fraction - 0.75).abs() < 1e-4);
        drop(guard);
        assert!(!active());
        assert!(snapshot().is_none());
    }
}
