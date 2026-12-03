#!/usr/bin/env bash
# 把 cargo 产物打成一个 .app：固定 Bundle ID + 固定签名身份。
#
# 为什么必须打包而不是直接跑 target/release/tcc-permissions-demo：
#   TCC 把授权记录挂在「Bundle ID + 代码签名身份」上。裸二进制没有 Bundle ID，
#   用 ad-hoc 签名（codesign -s -）时 designated requirement 退化成 CDHash，
#   每次重编译 CDHash 都变，系统就当成了新程序，于是「明明勾过了还是没权限」。
#   用固定证书签名后，DR 里是证书指纹（不变），重编不影响已有授权。
set -euo pipefail

DEMO_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$DEMO_DIR"

APP_NAME="TCC Permissions"
APP_BUNDLE_ID="com.freewind-demos.tcc-permissions-demo"
EXE_NAME="tcc-permissions-demo"
APP_PATH="$DEMO_DIR/dist/$APP_NAME.app"

# 签名身份不按项目各建一个，统一用 swift skill 里那一个固定身份。
# 重新生成证书会让指纹变化，所有已授权项目都要重新勾选，所以这里只做「确保已导入」，不生成。
CODESIGN_SKILL_SCRIPT="$HOME/.agents/skills/swift/scripts/ensure-macos-codesign.sh"
SIGN_IDENTITY="FreewindDev Local Dev"

if [[ ! -x "$CODESIGN_SKILL_SCRIPT" ]]; then
    echo "error: 缺少签名脚本 $CODESIGN_SKILL_SCRIPT（见 swift skill）" >&2
    exit 1
fi

# 身份已存在时该脚本无输出并返回 0；只读，不会重新生成证书。
"$CODESIGN_SKILL_SCRIPT"

# 用 release 构建：.app 是交付形态，debug 二进制带着调试符号，容易在权限排查里制造噪音。
cargo build --release -j 4

# 每次从零组装 bundle，避免上一次的残留（尤其是旧的 _CodeSignature）混进来。
rm -rf "$APP_PATH"
mkdir -p "$APP_PATH/Contents/MacOS"

cp "$DEMO_DIR/target/release/$EXE_NAME" "$APP_PATH/Contents/MacOS/$EXE_NAME"
cp "$DEMO_DIR/bundle/Info.plist" "$APP_PATH/Contents/Info.plist"

# --force：覆盖上一次的签名（bundle 里可能已有 _CodeSignature）。
# --timestamp=none：本地自签名不需要可信时间戳，也连不上公共时间戳服务。
# 不加 --deep：结构就一层，没有嵌套的 framework/helper。
# 不加 --options runtime：hardened runtime 是公证流程的要求，本地自签名开了反而可能起不来。
codesign --force \
    --sign "$SIGN_IDENTITY" \
    --identifier "$APP_BUNDLE_ID" \
    --timestamp=none \
    "$APP_PATH"

# --strict：把「结构不对/签名不完整」当错误，而不只是警告。
codesign --verify --strict --verbose=2 "$APP_PATH"

echo
echo "签名信息（Authority 是固定证书名，CDHash 每次重编都会变，但 TCC 认的是前者）："
codesign -d --verbose=4 "$APP_PATH" 2>&1 | grep -E '^(Identifier|Authority|TeamIdentifier|CDHash|Executable)=' || true

echo
echo "已生成：$APP_PATH"
echo "手动验证权限：open \"$APP_PATH\"，在窗口里点 Request，再去系统设置里勾选，然后回到窗口看状态是否变 Granted。"
