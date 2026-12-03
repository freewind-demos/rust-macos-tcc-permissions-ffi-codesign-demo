//! macOS TCC 里两项权限的查询、请求与「跳转系统设置」：屏幕录制、辅助功能。
//!
//! 这一层只跟系统 API 打交道，不认识 UI，方便单独读。
//!
//! 两条完全不同的路径，正好说明 TCC 没有统一入口：
//!
//! - 屏幕录制：CoreGraphics 有现成封装，`CGPreflightScreenCaptureAccess` 只读检查，
//!   `CGRequestScreenCaptureAccess` 才会拉起系统弹窗。
//! - 辅助功能：只有 ApplicationServices 里的 C 符号，没有 objc2 封装，得自己声明。
//!
//! 共同的大坑：TCC 认的是「Bundle ID + 代码签名身份」，裸二进制和 ad-hoc 签名每次重编
//! 都换 CDHash，等于换了个新程序，所以授权会反复失效（详见 README）。

use std::ffi::c_void;

use objc2_app_kit::NSWorkspace;
use objc2_core_foundation::{CFBoolean, CFDictionary, CFRetained, CFString, kCFBooleanTrue};
use objc2_core_graphics::{CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess};
use objc2_foundation::{NSString, NSURL};

/// 系统设置 › 隐私与安全性里两个面板的锚点名。
///
/// 完整 URL 形如 `x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture`。
/// 这个 scheme 只有系统设置自己认，纯靠拼字符串，没有公开常量可用。
pub const SCREEN_CAPTURE_ANCHOR: &str = "Privacy_ScreenCapture";
pub const ACCESSIBILITY_ANCHOR: &str = "Privacy_Accessibility";

// ---------------------------------------------------------------------------
// 屏幕录制：直接用 objc2-core-graphics 的封装
// ---------------------------------------------------------------------------

/// 只读检查，不弹窗、不改任何状态。可以在每帧轮询里放心调用。
pub fn screen_capture_granted() -> bool {
    // 签名是 `extern "C-unwind" fn() -> bool`，objc2 已经把它包成安全函数；
    // 但返回值在 C 里其实是 Boolean（unsigned char），objc2 内部按 bool 解释，
    // Apple 只会返回 0/1，所以这里直接用。
    CGPreflightScreenCaptureAccess()
}

/// 主动申请：第一次调用会弹出系统对话框，把进程登记进「屏幕录制」列表。
///
/// 注意返回值只是「当前是否已授权」，用户在弹窗里点「打开系统设置」之后不会马上变成 true，
/// 需要用户去面板里勾选、重启本 App 才生效。所以调用方要按「请求已发出」而不是「请求成功」处理。
pub fn request_screen_capture() -> bool {
    CGRequestScreenCaptureAccess()
}

// ---------------------------------------------------------------------------
// 辅助功能：手写 ApplicationServices FFI
// ---------------------------------------------------------------------------

// 为什么不用 `extern "C"` 而是 `unsafe extern "C"`：Rust 2024 edition 要求外部块显式标 unsafe，
// 这样「块里所有符号都得在 unsafe 里调」是写在声明上的，不会被遗忘。
//
// 为什么返回值用 u8 而不是 bool：C 里 Boolean 就是 `unsigned char`。若声明成 bool，
// 一旦系统返回 0/1 之外的值就是 UB（Rust 的 bool 只允许 0/1 两个位模式）。用 u8 再比 != 0
// 是绝对安全的写法。
//
// 为什么 link ApplicationServices：AXIsProcessTrusted 在 HIServices 子框架里，
// 而 HIServices 是 ApplicationServices umbrella framework 的一部分，直接链 umbrella 即可，
// 不必显式 `-framework HIServices`。
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    /// 静默查询：不弹窗，纯读。
    fn AXIsProcessTrusted() -> u8;

    /// 带选项的查询/申请：参数是 CFDictionary，`CFDictionaryRef` 在 ABI 上就是 `void *`，
    /// 所以这里声明成 `*const c_void`，不用为它找一个具体的泛型类型。
    fn AXIsProcessTrustedWithOptions(options: *const c_void) -> u8;

    /// 全局的 CFStringRef 常量，值就是选项字典的 key `"AXTrustedCheckOptionPrompt"`。
    /// 注意它本身是个指针变量：Rust 里 `static x: *const c_void` 表示「该符号处的内存是一个指针」，
    /// 读它就得到 CFStringRef；直接用它当 key 比手拼字符串更不容易拼错。
    static kAXTrustedCheckOptionPrompt: *const c_void;
}

/// 辅助功能权限的静默查询。
pub fn accessibility_granted() -> bool {
    // SAFETY: AXIsProcessTrusted 无参数、无副作用，任何线程任何时刻都能调。
    unsafe { AXIsProcessTrusted() != 0 }
}

/// 辅助功能权限的申请：把 `kAXTrustedCheckOptionPrompt: true` 塞进选项字典。
/// 系统发现未授权会主动弹「XXX 想要控制您的电脑」的窗（并把 App 加进列表）。
///
/// 这是辅助功能唯一能主动弹窗的入口：没有 `AXRequestAccess()` 这种函数，
/// 全靠这个选项开关。静默查询用 `accessibility_granted`（不带这个 key）。
pub fn accessibility_granted_with_prompt() -> bool {
    // SAFETY: 该常量由 ApplicationServices 在进程生命周期内保持有效，转成 &CFString 只是为了
    // 满足 CFDictionary 的泛型参数，不会被释放，也不会被写。
    let key: &CFString = unsafe { &*kAXTrustedCheckOptionPrompt.cast::<CFString>() };
    // kCFBooleanTrue 是 `Option<&'static CFBoolean>`：CoreFoundation 里 true 是单例对象。
    // 读全局常量本身也是 unsafe：extern static 的数据不受 Rust 类型系统保护。
    let Some(yes): Option<&CFBoolean> = (unsafe { kCFBooleanTrue }) else {
        // 理论上到不了这里；真到了就退化成静默查询，不 panic。
        return accessibility_granted();
    };

    // CFDictionary::from_slices 内部用 kCFTypeDictionaryKeyCallBacks/ValueCallBacks 建字典，
    // 键值都会被 retain，所以字典活着的期间两个常量也不会被回收。
    let options: CFRetained<CFDictionary<CFString, CFBoolean>> =
        CFDictionary::from_slices(&[key], &[yes]);

    // SAFETY: AXIsProcessTrustedWithOptions 只读这个字典；字典在本次调用期间一直存活
    // （options 在后面才 drop），指针非空。
    unsafe { AXIsProcessTrustedWithOptions(CFRetained::as_ptr(&options).as_ptr().cast::<c_void>()) != 0 }
}

// ---------------------------------------------------------------------------
// 跳转系统设置面板
// ---------------------------------------------------------------------------

/// 用 NSWorkspace 打开系统设置的指定隐私面板，返回系统是否受理。
///
/// 这个方案能成的前提是「App 已经出现在 TCC 列表里」：进程从没申请过某项权限时，
/// 面板里根本没有它的条目，跳过去也是空列表。所以 UI 上让「请求」按钮先按一下，
/// 再让「设置」按钮跳转。
///
/// 为什么不用 rune 的 `Tx::open_url`：rune 只放行 http/https/mailto，
/// `x-apple.systempreferences:` 属于自定义 scheme，会被它直接拒掉，必须自己调 NSWorkspace。
pub fn open_privacy_pane(anchor: &str) -> bool {
    let url_text = format!("x-apple.systempreferences:com.apple.preference.security?{anchor}");
    let Some(url) = NSURL::URLWithString(&NSString::from_str(&url_text)) else {
        // 字符串里出现非法字符时 URLWithString 返回 nil；这里的锚点是常量，实际不会发生。
        return false;
    };
    // NSWorkspace 属于 AppKit：必须在主线程调用。rune 的点击回调就跑在主线程上，
    // 所以这里不额外做 dispatch；若哪天从后台线程调，需要先 dispatch 到 main queue。
    NSWorkspace::sharedWorkspace().openURL(&url)
}
