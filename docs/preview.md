# 发布 Rime Preview

[主构建](../.github/workflows/preview.yml)按同一提交构建 Offline 与 Online。预览版标为 Pre-release，`make_latest` 为 `false`，不更新正式更新源。版本由 Cargo 工作区和 `crates/core/PREVIEW` 决定。预览标签为 `vX.Y.Z-preview.N`。

| 目标 | 同一次预览中包含的制品 | 核对方式 |
| --- | --- | --- |
| macOS Apple 芯片、Intel | 每种架构 2 个 ZIP、2 个 DMG | 应用标识、架构、版本、版本类型、签名、拖放布局与复制 |
| Windows x64 | 2 个 ZIP、2 个 Setup.exe | 安装、覆盖安装、启动、快捷方式、卸载与保留用户文件 |
| Linux x64、ARM64 | 每种架构 2 个 ZIP | 原生测试、更新器解压和可执行文件核对 |
| Android、PICO Space Pro | 各 2 个 ARM64 APK | 本地签名、应用 ID、版本、架构、对齐、证书与更新目标 |
| Reign 0.5 · 清单 v3 | Linux amd64 / arm64、macOS arm64 共 3 个签名服务包和一个 `publisher.pub` | 分别验签，核对目标、可执行文件、清单和发布者 |
| iOS | [独立工作流](../.github/workflows/ios.yml)按版本类型归档和验证 | iPhone、iPad 模拟器与未签名设备归档，不发布 IPA |

完整发布有 24 个制品和一份 `SHA256SUMS`。Online 的更新 ZIP 与 APK 沿用旧文件名，Offline 加 `Offline-` 前缀。手动安装用的 DMG 与 Setup 文件名显式标示 `Online` 或 `Offline`。相同平台的两种版本共用数据目录和应用 ID。

## 准备源代码和构建

1. 更新工作区与锁文件、完整预览标签、应用版本、构建号及 `server/service.toml`。有服务改动时增加服务版本。同一应用的后续 Android 与 PICO 更新也要递增 `versionCode`。变更摘要写在 `docs/releases/<完整标签>.md`。
2. 用 Python 3.11 或更新版本运行 `python3 -B scripts/test-preview.py`。检查两个功能组合的测试，运行 Android 和 iOS 工作流。核对 [Reign 的固定依赖](../Cargo.lock)、[Route 运行库许可](route/BINARY-LICENSE)和[链接例外](../ROUTE-EXCEPTION)。
3. 运行 [Reign service verification](../.github/workflows/sync.yml)。两个原生 Linux 任务分别构建 musl 静态程序，用隔离的 PostgreSQL 18 与 RustFS 验收安装、升级、回滚、恢复、权限与双传输。只用核对了源码和工作流的成功构建。Mac 原生服务在 Apple 芯片的发布机上构建。
4. 只有发布时才使用本机签名身份。通用构建和测试使用一次性密钥。现有的 Reign 发布者、移动 Preview 证书与 Mac 正式更新密钥互相独立。发布凭据不进仓库、命令输出或 Actions。

## 在本机签名

以下命令从仓库根目录运行。先准备[客户端工具链](clients.md)、GitHub CLI 和对应 Reign 版本的可信 `reign-pack`。设置 `SERVICE_RUN` 为成功的服务构建 ID。设置 `REIGN_PACK`、`RIME_REIGN_PUBLISHER`、`RIME_PREVIEW_STORE`、`RIME_PREVIEW_PASSWORD`，通过受保护的本机渠道注入密码。发布者私钥保留在仓库外，只允许当前用户访问。使用已信任的发布者，客户端签名使用各自的证书。

~~~sh
export RIME_RELEASE_TAG="$(cat crates/core/PREVIEW)"
stage="$(mktemp -d)"
gh run view "$SERVICE_RUN" --json headSha,conclusion
gh run download "$SERVICE_RUN" --pattern 'service-linux-*' --dir "$stage/build"
cargo build --locked --release -p rime-server
mkdir -p "$stage/build/service-macos-arm64"
cp "${CARGO_TARGET_DIR:-target}/release/rime-server" "$stage/build/service-macos-arm64/"
"$REIGN_PACK" check --dir server
./scripts/sign-reign.sh "$stage/build" "$stage/publish"

./scripts/android.sh all
for project in android psp; do
    ./scripts/gradle.sh "$project" :app:assembleOnlineRelease :app:assembleOfflineRelease
done
./scripts/sign-preview-apks.sh "$stage/publish"
unset RIME_PREVIEW_PASSWORD
~~~

[签服务包脚本](../scripts/sign-reign.sh)将打包结果交给固定版本的 Reign 验证器，逐字节比对输入程序。[签 APK 脚本](../scripts/sign-preview-apks.sh)核对四个包的签名、应用信息、库、许可证和标签。检查 `$stage/publish` 只有上述 8 个文件。正式公开前在隔离环境对实际签名包执行[安装及恢复验收](sync.md#可重复验证)。私钥不会发给安装者。

## 发布

以合入后的主分支提交创建预发布草稿。确认它和所有签名制品的源码一致。使用下面的草稿方式时不要再推送同名标签。

~~~sh
tag="$(cat crates/core/PREVIEW)"
gh release create "$tag" --target "$(git rev-parse HEAD)" --draft --prerelease --latest=false \
  --title "Rime ${tag#v}" --notes "正在核对安装包和签名" \
  "$stage/publish/"*.apk "$stage/publish/"*.reign "$stage/publish/publisher.pub"
gh workflow run preview.yml --ref main -f publish=true -f require_mobile=true -f require_service=true
~~~

主构建默认同时打包两种桌面版。只测构建时设 `publish=false`。Apple 芯片版可在 Intel Mac 上交叉编译、链接测试并核对架构。如需原生 Apple 芯片运行可选择 `macos-26` 或 `macos-15`。独立的[安装包工作流](../.github/workflows/installers.yml)也能读取已有双版本预览的 ZIP 并验证，不修改已公开的附件。

不带移动版或服务时，可取消对应的必备选项。草稿中只要出现其中任何一个附件，同组就必须完整。也可以由同版本标签推送触发，适合只发桌面版的情况。发布任务会拒绝正式标签、已公开的版本、不同提交的草稿和重复但内容不同的文件。

## 复核

工作流用上传前的摘要核对草稿附件，全部通过才公开。网络中断后可以在原运行中重试失败任务。公开后核对标签提交、Pre-release 标记、下载表、两版更新目标和全部 SHA-256，再清理本次临时目录。发现公开版本有误时递增预览序号。Mac 的正式签名、公证和差分更新见[客户端更新](updates.md)。
