# 发布 Rime Preview

[Build & publish Preview](../.github/workflows/preview.yml) 从同一个提交构建 macOS Apple 芯片、macOS Intel、Windows x64、Linux x64 和 Linux ARM64。每个平台产出一个阅读器 ZIP 和一个服务端 ZIP。Mac 同时发布两种架构的 DMG，Windows 发布 x64 Setup。Android 和 PICO 安装包在维护者本地签名，按需随同一版本发布。iOS 在[另一个任务](../.github/workflows/ios.yml)验证，Preview 不包含 IPA。

## 从主分支发布

1. 更新 Cargo 工作区版本、锁文件和 `crates/core/PREVIEW` 中的完整标签，核对各端的版本号与构建号。更新内容可写入 `docs/releases/vX.Y.Z-preview.N.md`，工作流会自动附上下载表。
2. 推送主分支。在 Actions 选择 **Build & publish Preview**，从主分支运行。默认采用仓库中的预览标签，需要覆盖时再填写预览序号 `number`，从 1 开始。默认勾选 `publish`，发布后标为 Pre-release，`make_latest` 固定为 `false`。仅验证构建时取消勾选，文件保留三天。Apple 芯片版默认由 Intel Mac 交叉编译，单独链接测试程序并检查应用和服务端架构。Intel Mac 任务实际运行测试。需要 Apple 芯片原生测试时，可手动将 `apple_runner` 设为 `macos-26` 或 `macos-15`。
3. 也可以推送指向该提交的 `vX.Y.Z-preview.N` 标签触发同一流程。只选一种触发方式。流水线会拒绝错误版本号、正式版标签和覆盖已公开版本。

## 桌面安装包

[安装包任务](../.github/workflows/installers.yml) 使用同一批 ZIP。macOS 挂载 DMG，检查 Finder 拖拽布局，将应用复制到临时目录并核对文件、签名、版本和架构。Windows 在 GitHub 的临时主机上以当前用户安装、覆盖安装和卸载，检查程序、快捷方式、卸载记录和用户文件。两种安装包保留客户端原有的更新方式。

若需要补做已有 Preview 的安装包，可单独运行 **Build desktop installers** 并输入已公开标签。任务核对原 ZIP 的 GitHub 摘要和内嵌标签，只生成经过测试的 Actions 产物，不修改已发布的附件。

## 同时提供移动端安装包

沿用上一次 Preview 的开发证书，在本地给两个非调试 ARM64 APK 签名。先执行 `apksigner verify --print-certs` 和 `zipalign -c -P 16 4`，核对证书、版本、包名与对齐。请在仓库根目录使用已推送的源代码提交。例如准备 0.1.5 的第二版预览时，可在运行构建任务前创建草稿。

~~~sh
gh release create v0.1.5-preview.2 --target "$(git rev-parse HEAD)" \
  --draft --prerelease --latest=false --title "Rime 0.1.5 Preview 2" \
  --notes "等待跨平台构建和校验" \
  dist/Rime-Android-arm64.apk dist/Rime-PICO-Space-Pro-arm64.apk
gh workflow run preview.yml --ref main -f number=2 -f publish=true -f require_mobile=true
~~~

构建前将环境变量 RIME_RELEASE_TAG 设为此次完整标签，例如 v0.1.5-preview.2，然后运行 [Android 绑定生成和打包](clients.md)。同一版本发布新的预览序号时也要递增两个 Gradle 工程的 versionCode。GitHub 工作流会为桌面构建自动注入同一标签。

两个 APK 必须同时提供。工作流读取同一标签、同一提交的预发布草稿，核对 Android 包名、版本、构建号、原生库预览标签、ARM64 架构、调试标记和签名证书指纹。签名密钥保留在本机。没有提供 APK 时可单独发布桌面和服务端，下载表会按实际附件生成。

## 核验和重试

工作流运行测试，核对阅读器 ZIP 的标签注释、内容与完整性。原生任务还会用客户端更新器实际解压并检查对应压缩包。Mac 构建会检查 Swift 运行库路径，再在同架构主机上启动应用包中的程序并核对版本输出。最后生成 `SHA256SUMS`。只有全部附件上传完成且 GitHub 返回的文件名、字节数及 SHA-256 与本地结果相符才公开草稿。上传意外中断时，在同一次运行中重试失败的任务可复用校验一致的文件。遇到同名内容不一致的文件会停止。请核对草稿和提交，已公开的版本用新序号修正。

本地执行 `python3 scripts/test-preview.py` 可离线验证发布保护规则，需要 Python 3.11 或更新版本。正式签名、Apple 公证及增量更新源独立管理，见[客户端更新](updates.md)。
