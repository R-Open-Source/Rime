# 客户端更新

书籍传输和软件更新彼此独立。自托管服务器只保存私人书库，不提供可执行文件、安装指令或应用更新源。应用数据目录在安装包之外，升级时保留原件、位置、书签和显示设置。跨设备合并规则见[同步协议](sync.md)。

## macOS 直接分发

普通本地构建使用临时签名，未配置发布公钥时只提供“在 GitHub 查看发布版本”。点击后由浏览器打开 Releases。程序启动不会请求更新服务。已有的无更新框架版本需要手动安装首个带更新功能的正式版本。

配置发布公钥和 HTTPS 更新地址后，应用菜单提供“检查更新”。项目使用 [Sparkle](https://sparkle-project.org/documentation/) 并要求签名的更新目录、匹配的应用标识符以及解压前验证。安装由用户确认。匹配旧版本时优先使用[差分包](https://sparkle-project.org/documentation/delta-updates/)，仍须保留完整安装包作为回退。发布源不会读取私人书库的访问令牌。

### 本地演练

在安装 Apple 开发工具、Python 3 和 Rust 的 Mac 上运行以下脚本。可以提供另一个版本的可执行文件来测量真实二进制差异。脚本仅用于验证包和差分，模拟的旧包不代表已安装的旧版能自行升级。

~~~sh
./scripts/test-macos-updates.sh
~~~

脚本从官方来源下载固定版本的 Sparkle 并校验 SHA-256，用一次性密钥构造两个本地测试包，检查更新目录、补丁和完整包的签名，验证被截断或修改的文件被拒绝。演练还会比较还原包的文件内容、权限及符号链接，并检查原子替换和拒绝降级。测试使用本地临时签名，Sparkle 可能提示两个测试包的签名身份不匹配。正式发布需要同一有效的 Developer ID、签名和公证。演练不会修改登录钥匙串或上传安装包。

### 发布准备

正式发行时才由维护者完成以下操作。

1. 在受控 Mac 上运行 `"$(./scripts/sparkle.sh)/bin/generate_keys" --account io.github.ayasukaran.rread`。妥善保存钥匙串中的签名密钥和独立的安全备份。只将工具给出的公钥作为构建输入。
2. 设置 `RREAD_MAC_FEED` 为长期维护的 HTTPS appcast.xml 地址，`RREAD_MAC_PUBLIC_KEY` 为对应公钥，`RREAD_MAC_IDENTITY` 为 Developer ID Application 签名身份，`RREAD_BUILD_NUMBER` 为递增的正整数。运行 `./scripts/macos.sh`。各架构需使用独立更新地址，或始终使用通用二进制。
3. 验证签名、完整公证和装订，在干净的 Mac 上进行首次安装测试。签名后的包不得再改写内容。用 `ditto -c -k --keepParent` 将应用打包为 rRead-版本号.zip。将同一渠道的旧版和新版归档放入专用目录，不要把个人文件放在这里。
4. 运行 `./scripts/macos-feed.sh 归档目录 https://downloads.example.org/rRead/`，把示例地址改为真实的下载目录。脚本使用指定钥匙串账户对更新目录、完整包和补丁签名。若改用外部签名文件，需通过 `RREAD_MAC_PRIVATE_KEY_FILE` 指定仅本人可读、位于项目和发布目录之外的文件。脚本不上传文件。
5. 在独立环境从上一正式版验收实际下载、用户确认、安装、重启和数据保留。核对每个资源的地址、版本及签名。先发布所有包和补丁，最后发布签名后的 appcast.xml。

## iPhone 与 iPad

使用原生 SwiftUI 客户端。正式分发和更新通过 App Store，客户端不会下载补丁替换自身代码。测试任务在同一模拟器覆盖安装同一 Bundle ID 的下一构建，核对原件摘要、正文位置和书签。网络传输的实际更新包大小由 Apple 分发流程决定。

## 其他客户端

Android 和 PICO 的本地 APK 使用同一包名和原签名升级，并递增版本号。开发签名和商店签名需要分开管理。Linux 和 Windows 当前提供源码构建，未接入在线二进制更新。
