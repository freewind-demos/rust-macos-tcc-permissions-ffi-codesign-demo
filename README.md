# rust-macos-tcc-permissions-ffi-codesign-demo

## 简介

一个窗口，两行：macOS「屏幕录制」和「辅助功能」两项 TCC 权限的当前授权状态。每行两个按钮：`Request` 向系统申请（会弹系统对话框），`Settings` 跳到系统设置里对应的隐私面板。

状态每秒轮询一次，去系统设置勾选完回到窗口，一秒内自动变绿，不用重启。

这个 demo 只验证一件事：**纯 Rust 检测与请求 TCC 权限，并用固定签名证书打包，让重编译后权限不再反复失效**。

两项权限的获取路径完全不同，正好暴露了 TCC 的真实形态：

- 屏幕录制有 CoreGraphics 的现成封装：`CGPreflightScreenCaptureAccess`（只读检查）、`CGRequestScreenCaptureAccess`（申请并弹窗）。
- 辅助功能没有任何 objc2 封装，只有 ApplicationServices 里的 C 符号，必须自己写 `extern` 声明、自己拼 `CFDictionary` 才能拉起系统弹窗。

界面用 rune 画，权限逻辑全部在 `src/tcc.rs`，二者不混。

## 快速开始

### 环境要求

- macOS 14 或更新，Rust 1.85+（edition 2024）。
- 本机需要代码签名身份 `FreewindDev Local Dev`。它由 `~/.agents/skills/swift/scripts/ensure-macos-codesign.sh` 从固定证书导入钥匙串，幂等且只读，重复调用无副作用；`scripts/package-app.sh` 会先调用它，缺身份时会直接报错而不是悄悄退回 ad-hoc 签名。
- 首次构建要拉 rune 全量依赖，耐心等几分钟。

### 运行

看界面最快的方式是裸跑：

```bash
cargo run
```

但请记住：这样跑起来的是 `target/debug/tcc-permissions-demo`，没有 bundle、没有固定签名，**权限申请会成功、授权却不会稳定保留**（原因见「注意事项」第一条）。裸跑只适合看界面。

要真正验证权限，得打包成 `.app`：

```bash
bash scripts/package-app.sh
open "dist/TCC Permissions.app"
```

脚本依次做：构建 release 二进制 → 组装 `dist/TCC Permissions.app`（`Contents/MacOS/tcc-permissions-demo` + `bundle/Info.plist`）→ 用固定身份签名 → `codesign --verify --strict` 校验 → 打印签名信息。

手动验证权限的完整流程：

1. `open "dist/TCC Permissions.app"`，窗口里两行都是 `Denied`。
2. 点第一行 `Request`，系统弹出「"TCC Permissions" would like to record this computer's screen」。
3. 弹窗里选 `Open System Settings`（或点 `Settings` 按钮），在「隐私与安全性 › 屏幕录制」里把 `TCC Permissions` 打开，按系统要求重启这个 App。
4. 重新 `open` 之后第一行变成绿色的 `Granted`——不需要再点任何东西。
5. 第二行 `Accessibility` 同理，点 `Request` 后系统会弹「想要控制您的电脑」，到「隐私与安全性 › 辅助功能」里勾上即可。
6. 想回头再试一遍，用 `tccutil reset ScreenCapture com.freewind-demos.tcc-permissions-demo`（辅助功能把 `ScreenCapture` 换成 `Accessibility`）清掉本 App 的授权记录再重来。

没有屏幕录制权限的机器上也能验证界面：无头出图不碰权限弹窗，只做只读检查。

```bash
cargo run -- --snap /tmp/tcc.png --scale 2 --size 560x300
cargo run -- --snap /tmp/tcc-granted.png --scale 2 --size 560x300 --scene granted
```

第二张用 `granted` 场景强制两行都显示 `Granted`，用来确认绿点 + `Granted` 那套配色也画得出来。

## 注意事项

**一、TCC 认的是「Bundle ID + 代码签名身份」，不是可执行文件路径**

这是这个 demo 存在的唯一理由。TCC 在数据库里给每个 App 存一条 designated requirement（DR），之后每次启动都拿当前进程的签名去比对。

用固定证书签名时，DR 长这样：

```
designated => identifier "com.freewind-demos.tcc-permissions-demo" and certificate root = H"d2000eed…"
```

里面只有 Bundle ID 和证书指纹。改代码、重编译、CDHash 变了，这个 DR 一个字都不变，所以授权继续有效。

而裸跑 `target/debug/...` 或者用 `codesign --sign -`（ad-hoc）时，DR 退化成这样：

```
designated => cdhash H"a039054a953782042319dda5d13d0e99f76bff49"
```

只有 CDHash。每次 `cargo build` 出来的二进制都不同，CDHash 就不同，系统认为这是一个全新程序，于是「明明在系统设置里打勾了却依然没权限」，而且列表里会堆出一串同名条目。

所以：裸跑只能看界面；要验证权限必须 `bash scripts/package-app.sh` 打包后 `open`，而且签名身份绝不能换。同理，构建命令里不要加 `CODE_SIGNING_ALLOWED=NO` 之类的开关，那等于自废签名。

**二、`CGRequestScreenCaptureAccess` 的返回值不是最终结果**

第一次调用会弹系统对话框，返回 `false`。用户在弹窗里点「打开系统设置」、在面板里勾选之后，也**不会**立刻变成 `true`——屏幕录制权限要重启进程才真正生效。所以 UI 里把它当成「当前是否已授权」用，别当成「申请成功」。

**三、跳系统设置面板要求 App 已经在 TCC 列表里**

`Settings` 按钮打开的是 `x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture`（辅助功能换成 `Privacy_Accessibility`）。如果这个 App 从来没申请过该项权限，面板里根本没有它的条目，跳过去也是空列表。所以先用 `Request` 让系统把条目创建出来，再跳转才有意义。

**四、rune 的 `Tx::open_url` 打不开这个 URL**

rune 只放行 `http`、`https`、`mailto` 三种 scheme，`x-apple.systempreferences:` 属于自定义 scheme，会被它在执行前直接拒掉。必须自己调 `NSWorkspace::openURL`。另外 NSWorkspace 是 AppKit，只能在主线程调用；rune 的点击回调就跑在主线程上，所以这里不用额外 dispatch。

**五、辅助功能没有「请求」函数**

没有 `AXRequestAccess()` 这种东西。唯一能弹系统窗的入口是 `AXIsProcessTrustedWithOptions`，并且要把选项字典里的 `kAXTrustedCheckOptionPrompt` 设成 `true`；不带这个 key 时它就是个静默查询。

**六、C 的 `Boolean` 是 `unsigned char`，不要声明成 `bool`**

手写 `extern` 声明时把返回值写成 `bool` 会踩 UB：Rust 的 `bool` 只允许 0/1 两个位模式，一旦系统返回别的值就是未定义行为。声明成 `u8` 再判断 `!= 0` 才是安全写法。（objc2 生成的封装内部已经处理好了，直接用它的就行。）

**七、`kAXTrustedCheckOptionPrompt` 本身是个指针变量**

它是全局的 `CFStringRef`，不是字符串字面量。所以 Rust 里要声明成 `static kAXTrustedCheckOptionPrompt: *const c_void`（「该符号处的内存是一个指针」），读它才拿到 CFStringRef。另外它属于 HIServices，而 HIServices 是 ApplicationServices umbrella framework 的一部分，直接 `#[link(name = "ApplicationServices", kind = "framework")]` 就能链到，不必单独链 HIServices。

**八、rune 内置字体没有中文字形**

默认字体是 Inter，只有拉丁字形，界面里写中文会渲染成豆腐块。所以 UI 文字全部是英文短标签，中文只出现在注释和 README 里。

**九、签名时的几个反面选项**

- 不加 `--options runtime`（hardened runtime）：那是公证流程的要求，本地自签名 app 开了反而可能起不来。
- 不加 `--deep`：这个 bundle 只有一层，没有嵌套的 framework 或 helper，`--deep` 只会掩盖真正的结构问题。
- 不要每次重建都换 `--identifier`，它就是 TCC 认的 Bundle ID。

## 教程

### 为什么不能只调一个「请求权限」的 API

macOS 没有一个统一的权限入口。屏幕录制走 CoreGraphics，辅助功能走 ApplicationServices 的 C 接口，通知又走 UserNotifications，权限状态也没有统一的查询函数。所以这个 demo 里两个权限走的是两套完全不同的实现，`src/tcc.rs` 按这两条路径分成上下两半。

### 屏幕录制：objc2 有现成封装，直接用

```rust
pub fn screen_capture_granted() -> bool {
    CGPreflightScreenCaptureAccess()
}

pub fn request_screen_capture() -> bool {
    CGRequestScreenCaptureAccess()
}
```

关键在于区分这两个函数：`Preflight` 只读、不弹窗、不改任何状态，可以放进每秒的轮询里放心调用；`Request` 才会弹窗。objc2 的绑定已经把它们包成了安全函数，`unsafe` 都不用写。

Cargo 里要打开 `CGWindow` 特性，这两个符号就挂在这个 feature 下（`objc2-core-graphics = { version = "0.3", features = ["CGWindow"] }`），少这个特性会报「找不到符号」，而且报错信息不会告诉你缺 feature。

### 辅助功能：从 C 符号到手写 extern

objc2 没有封辅助功能的权限检查，所以自己声明：

```rust
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(options: *const c_void) -> u8;
    static kAXTrustedCheckOptionPrompt: *const c_void;
}
```

三处刻意的写法：

- `unsafe extern "C"`：Rust 2024 要求外部块显式标 `unsafe`，标了之后「块里的符号必须在 unsafe 里调」就写在声明上，不会被忘掉。
- 返回 `u8` 而不是 `bool`：理由见「注意事项」第六条。
- `options: *const c_void`：C 里的 `CFDictionaryRef` 在 ABI 上就是 `void *`，声明成裸指针就不用为它找一个具体的泛型类型，调用时把字典的地址转过去即可。

申请的时候要构造一个 `{ kAXTrustedCheckOptionPrompt: true }` 的字典：

```rust
let key: &CFString = unsafe { &*kAXTrustedCheckOptionPrompt.cast::<CFString>() };
let Some(yes): Option<&CFBoolean> = unsafe { kCFBooleanTrue } else { /* 退化成静默查询 */ };
let options = CFDictionary::from_slices(&[key], &[yes]);
unsafe { AXIsProcessTrustedWithOptions(CFRetained::as_ptr(&options).as_ptr().cast()) }
```

`kCFBooleanTrue` 在 CoreFoundation 里是单例对象（objc2 里是 `Option<&'static CFBoolean>`），`CFDictionary::from_slices` 会用 `kCFTypeDictionaryKeyCallBacks` 建字典，键值都会被 retain，所以字典活着的期间这两个常量一定有效。还要注意读 `kCFBooleanTrue` 这个 extern static 本身也要包在 `unsafe` 里——extern static 的数据不受 Rust 类型系统保护。

Cargo 里对应要开 `CFDictionary`、`CFString`、`CFNumber` 三个特性，`kCFBooleanTrue` 挂在 `CFNumber` 下。

### 跳转系统设置：自定义 scheme + NSWorkspace

```rust
let url = NSURL::URLWithString(&NSString::from_str(
    "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture",
))?;
NSWorkspace::sharedWorkspace().openURL(&url);
```

这个 scheme 没有公开常量，锚点名（`Privacy_ScreenCapture`、`Privacy_Accessibility`）只能硬编码，写错了系统设置就停在首页。`URLWithString` 遇到非法字符返回 nil，所以返回 `Option`，要处理。

### 界面：两行卡片 + 每秒轮询

`src/main.rs` 里每行是「状态点 + 名称 + Granted/Denied + 两个按钮」。状态点已授权是绿色圆点，未授权是主题里的 `control_off` 灰；rune 的主题 token 没有语义化的成功色，所以那个绿是直接 `oklch(0.70, 0.16, 152.0)` 写死的，深浅色模式共用一个。

状态刷新用 rune 的 `poll` 钩子，它每帧都会调，所以自己节流到一秒一次：

```rust
fn poll(s: &mut State, now: f64, _tx: &mut Tx) -> bool {
    if now - s.checked_at < POLL_INTERVAL { return false; }
    s.checked_at = now;
    // 重新查两项，变了就返回 true 触发重绘
}
```

用 `poll` 而不是自己起后台线程：TCC 查询是同步的轻量 IPC，起线程还要处理 waker 唤醒，不划算。启动时 `State::new()` 先查一次，保证第一帧就是真实状态，不用等第一个轮询窗口。

`Request` 按钮把「请求」的返回值直接写回 state，并把 `checked_at` 置成 `-inf`，下一次轮询必定超过节流窗口、下一帧就重查，用户不用等一秒。

### 打包：固定 Bundle ID + 固定身份

`bundle/Info.plist` 里 `CFBundleIdentifier` 是 `com.freewind-demos.tcc-permissions-demo`，`CFBundleExecutable` 是 `tcc-permissions-demo`——后者必须和 `Contents/MacOS/` 里的文件名一致，改了一方而忘了另一方，app 双击没反应而且没有任何提示。Cargo 里用 `[[bin]] name = "tcc-permissions-demo"` 把二进制名改短，就是为了对上它。

`scripts/package-app.sh` 的签名参数只有三个是有意义的：

```bash
codesign --force --sign "FreewindDev Local Dev" \
    --identifier com.freewind-demos.tcc-permissions-demo \
    --timestamp=none "$APP_PATH"
```

`--force` 覆盖上一次的 `_CodeSignature`，`--identifier` 显式钉死 Bundle ID（虽然也会从 Info.plist 读，但显式写出来不会有歧义），`--timestamp=none` 因为本地自签名连不上公共时间戳服务也不需要。为什么不开 hardened runtime、不用 `--deep`，见「注意事项」第九条。

签完立刻 `codesign --verify --strict`，再 `codesign -d --verbose=4` 把 `Authority`、`CDHash` 打出来。看到 `Authority=FreewindDev Local Dev` 就说明用的是固定证书——这一项是「重编后权限还在」的全部依据。
