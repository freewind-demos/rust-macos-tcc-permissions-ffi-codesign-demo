//! 一个窗口，两行：屏幕录制、辅助功能的 TCC 授权状态。
//!
//! 打开就看到当前状态；每行两个按钮 —— 「Request」主动向系统申请（会弹系统对话框），
//! 「Settings」跳到系统设置里对应的隐私面板。
//!
//! 状态是轮询来的：用户去系统设置里勾选完回到本窗口，一秒内会自动变绿，不用重启。
//!
//! 界面文字一律用英文，原因见 README：rune 内置字体没有中文字形。

// 权限查询/申请/跳转全部集中在 tcc 模块，这里只管把它们摆到界面上。
mod tcc;

use rune::tok::{self, type_};
use rune::{AppSpec, Color, Cx, El, Tx, col, el, oklch, row, text};

/// 轮询间隔（秒）。太密没必要：TCC 状态只在用户手动勾选时变化，而且每次查询都要走系统 IPC。
const POLL_INTERVAL: f64 = 1.0;

/// 已授权的状态点用绿色。rune 的主题 token 里没有语义化的「成功色」，
/// 所以这里直接给一个固定的绿色，深浅色模式共用同一个（对两种背景都够亮）。
/// 写成函数而不是 `const`：`oklch` 不是 const fn，只能在运行时求值。
fn granted_green() -> Color {
    oklch(0.70, 0.16, 152.0)
}

struct State {
    screen_capture: bool,
    accessibility: bool,
    /// 上次向系统查询的时刻（rune 的帧时钟，秒），用来把「每帧都调 poll」节流到每秒一次。
    /// 置成 `-inf` 表示「下一次 poll 立刻查」，用户点完请求按钮后用这个值。
    checked_at: f64,
}

impl State {
    /// 启动时先查一次：界面第一帧就要有真实状态，不能等第一次轮询。
    fn new() -> State {
        State {
            screen_capture: tcc::screen_capture_granted(),
            accessibility: tcc::accessibility_granted(),
            // 不从 `-inf` 起步：首帧就轮询会把 `--scene` 预设的状态覆盖回真实值，
            // 那样无头出图就看不到「已授权」的样式了。
            checked_at: 0.0,
        }
    }
}

/// 每帧开始前调用，返回 true 表示状态变了、需要重绘。
///
/// 用 rune 的 `poll` 而不是自己起后台线程：TCC 查询是同步的轻量 IPC，
/// 起线程还要处理 waker 唤醒，得不偿失。
fn poll(s: &mut State, now: f64, _tx: &mut Tx) -> bool {
    if now - s.checked_at < POLL_INTERVAL {
        return false;
    }
    s.checked_at = now;
    let screen_capture = tcc::screen_capture_granted();
    let accessibility = tcc::accessibility_granted();
    let changed = screen_capture != s.screen_capture || accessibility != s.accessibility;
    s.screen_capture = screen_capture;
    s.accessibility = accessibility;
    changed
}

/// 小号文字按钮。刻意不做 hover/按下动效：这个 demo 的重点是权限状态，不是控件质感。
fn button(label: &str, fill: Color, ink: Color) -> El {
    el()
        .role("button")
        .focusable(true)
        .center()
        .px(10.0)
        .py(5.0)
        .radius(7.0)
        .fill(fill)
        .child(text(label).font(type_::LABEL).color(ink))
}

/// 一行权限：状态点 + 名称 + 状态文字 + 两个按钮。
///
/// 按钮由调用方传进来（已经挂好各自的 handler），这里只管布局：
/// 两行长得一样，但点下去改的是 State 里不同的字段，把 handler 留在 view 里最不容易搞混。
fn perm_row(t: &tok::Theme, name: &str, granted: bool, request: El, settings: El) -> El {
    let (dot, status_ink) = if granted {
        (granted_green(), t.text)
    } else {
        (t.control_off, t.text_secondary)
    };
    row()
        .w_full()
        .items_center()
        .gap(10.0)
        .px(12.0)
        .py(9.0)
        .child(el().size(8.0, 8.0).radius(4.0).fill(dot))
        .child(text(name).font(type_::BODY).color(t.text).grow(1.0))
        .child(text(if granted { "Granted" } else { "Denied" }).font(type_::LABEL).color(status_ink))
        .child(request)
        .child(settings)
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let t = tok::theme(cx.system_dark());
    let card = col()
        .w(460.0)
        .padding(6.0)
        .gap(1.0)
        .radius(12.0)
        .fill(t.card)
        .child(perm_row(
            &t,
            "Screen Recording",
            s.screen_capture,
            button("Request", tok::accent(0, true), t.knob).on_press(|s: &mut State| {
                // 返回值就是「此刻是否已授权」：之前授过的话这里立刻变 true，
                // 从没授过则会拉起系统对话框，返回 false。
                s.screen_capture = tcc::request_screen_capture();
                // 让下一帧马上重新查一次，别等节流窗口。
                s.checked_at = f64::NEG_INFINITY;
            }),
            button("Settings", t.control_off, t.text).on_press(|_s: &mut State| {
                let _ = tcc::open_privacy_pane(tcc::SCREEN_CAPTURE_ANCHOR);
            }),
        ))
        .child(perm_row(
            &t,
            "Accessibility",
            s.accessibility,
            button("Request", tok::accent(0, true), t.knob).on_press(|s: &mut State| {
                s.accessibility = tcc::accessibility_granted_with_prompt();
                s.checked_at = f64::NEG_INFINITY;
            }),
            button("Settings", t.control_off, t.text).on_press(|_s: &mut State| {
                let _ = tcc::open_privacy_pane(tcc::ACCESSIBILITY_ANCHOR);
            }),
        ));
    col()
        .w_full()
        .h_full()
        .center()
        .gap(14.0)
        .fill(t.bg)
        .child(text("TCC").font(type_::SECTION).color(t.text_secondary))
        .child(card)
}

fn main() {
    rune::run(AppSpec::<State> {
        // `--snap out.png --scene granted` 时强制两项都为已授权，
        // 好在没有真实权限的机器上验证「已授权」那套配色也画得出来。
        scenes: &[("granted", |s: &mut State| {
            s.screen_capture = true;
            s.accessibility = true;
        })],
        poll: Some(poll),
        ..AppSpec::new("TCC Permissions", (560.0, 300.0), State::new, view)
    });
}
