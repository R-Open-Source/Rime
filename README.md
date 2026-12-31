# Rime

本地小说和漫画阅读器，支持 macOS、Windows、Linux、iPhone、iPad、Android 和 PICO Space Pro。导入自己的 TXT、可重排 EPUB、CBZ 或图片 ZIP，打开就能读。应用不提供书源或公共图书资源。

[下载预览版](https://github.com/R-Open-Source/Rime/releases) · [使用帮助](docs/support.md) · [部署同步服务](docs/sync.md)

| 版本 | 本机阅读、进度、书签和笔记 | GitHub 直装版软件更新 | Reign 账号与书库同步 |
| --- | --- | --- | --- |
| Offline | 支持 | 支持 | 不包含 |
| Online | 支持 | 支持 | 默认关闭，登录后仍需主动开启 |

两个版本都可以不登录、不配服务器。两版共用应用标识，手动覆盖安装即可切换。iPhone 和 iPad 目前提供源码与构建说明，商店版由 App Store 更新。桌面沿用 rRead 的应用标识及旧版书库路径，可用 `RIME_HOME` 独立指定目录。

![Rime 桌面书架，左侧为资料库与最近阅读，主区直接显示书籍和进度](docs/previews/shelf.png)

[宽屏夜读](docs/previews/wide-night.png) · [日间阅读](docs/previews/wide-day.png) · [目录与书签](docs/previews/contents-dark.png) · [选区工具](docs/previews/copy-menu.png) · [调整排版](docs/previews/format.png) · [窄窗口](docs/previews/narrow-night.png) · [专注阅读](docs/previews/focus.png) · [客户端构建](docs/clients.md) · [自托管同步](#自托管同步) · [App Store 准备](docs/app-store.md) · [客户端更新](docs/updates.md) · [开发计划](ROADMAP.md)

## 开发预览版

从 [GitHub Releases](https://github.com/R-Open-Source/Rime/releases) 下载安装。Online 的 ZIP 和 APK 沿用旧文件名，Offline 的文件名带 `Offline-`。Mac 选择对应芯片的 **DMG**，打开后将 Rime 拖入「应用程序」。Windows x64 运行 **Setup.exe**，也可下载便携 ZIP。Linux 请下载对应架构的 ZIP。

**首次安装请按平台和版本类型选包。** 从 0.1.5 起，桌面端在书架侧栏点击圆形下载图标，或按 **⌘⇧U / Ctrl+Shift+U** 打开[软件更新](docs/updates.md)。默认每天检查，点「下载更新」后可继续阅读，准备好再点「重启更新」。可单独开启后台自动下载。Android 和 PICO 直装版在书架点「更新」，由系统确认安装。iPhone 和 iPad 使用 App Store 更新。

| 平台 | 当前验证范围 |
| --- | --- |
| macOS | Apple Silicon 上运行 GPUI 书架、小说、漫画、目录、书签和同步，已检查浅色与夜间模式 |
| Linux | Ubuntu 上完成编译、链接与测试，使用 Xvfb 启动客户端并导入样书 |
| Windows | 完成编译、链接与测试，尚未操作实体桌面窗口 |
| iOS | SwiftUI 应用通过无签名设备构建，iPhone 与 iPad 模拟器通过文件导入、加书签、重启及覆盖升级测试 |
| Android | 手机和 PICO 生成独立的 ARM64 安装包。Android 模拟器验证导入、跳章、书签和界面重建 |
| PICO Space Pro | 已在 PICO 模拟器启动默认空间大屏。沉浸入口和退出逻辑已实现，真机视觉、输入与性能待验证 |

客户端共用 Rust 核心，SQLite 保存本机索引和离线进度。Online 通过 Route 登录，使用 [Reign 0.5.1-pre.2](https://github.com/R-Open-Source/Reign/releases/tag/v0.5.1-pre.2) 的受管 PostgreSQL 和 S3 同步个人书库。管理员在服务中心安装签名包，读者无需安装 Portal。

## 本机阅读

使用当前稳定版 Rust 和系统原生构建工具。在仓库根目录运行

~~~sh
cargo run --locked -p rime --no-default-features  # Offline
cargo run --locked -p rime                        # Online
~~~

应用不提供图书或书源。可以直接拖入 TXT、可重排 EPUB、CBZ 或图片 ZIP。支持多文件导入，文件内容相同会去重。原件复制进本地数据目录，导入不会改写源文件。

| 操作 | 快捷键 |
| --- | --- |
| 搜索 | ⌘ F 或 Ctrl F，书架中按书名筛选，小说中搜索正文 |
| 下一处匹配 | 搜索框内按回车，或在正文按 ⌘ G / Ctrl G。按住 Shift 反向查找 |
| 管理书籍 | 点书籍旁的「⋯」，或在封面、列表行、最近阅读上右键 |
| 重命名 | 指针移到书上按 F2，回车保存，Esc 取消 |
| 移至最近删除 | 指针移到书上按 ⌘ ⌫ 或 Delete，再确认 |
| 选择文件 | ⌘ O 或 Ctrl O |
| 选取小说正文 | 拖动选取，按住 Shift 点击可扩展选区。双击按字词选择，三击选取段落 |
| 选区操作 | 选中后或在正文上右键，可复制、划线、查询、翻译、批注和分享。复制也可按 ⌘ C / Ctrl C |
| 批注 | 回车插入新行，⌘ 回车或 Ctrl 回车保存。点击标记或打开目录旁的「笔记」管理 |
| 全选当前章节 | ⌘ A 或 Ctrl A |
| 移动桌面窗口 | 拖动顶栏空白处、书名或侧栏顶部。专注阅读时拖动窗口上沿的留白 |
| 专注阅读 | 按 Tab、点顶栏最右侧的四角按钮、点小说空白处或单击漫画。按 Tab 或 Esc 恢复界面 |
| 连续阅读小说 | 鼠标滚轮或触控板上下滑动，↑ ↓ 逐行滚动 |
| 上一屏、下一屏 | ← → 或 Page Up、Page Down，空格向下翻屏 |
| 跳转进度 | 点击或拖动底部进度条，松开跳转。拖动时按 Esc 取消 |
| 目录与书签列表 | T、点底栏「目录」或进度条上方的章节名。进度条两端的箭头可切换章节 |
| 添加或移除书签 | B |
| 日间与夜间切换 | N |
| 逐层返回 | Esc 先收起选区菜单或退出专注阅读，再依次取消选区、收起目录、返回书架 |

小说正文随窗口宽度和目录开合重新换行。自动模式下，两侧各留约 6% 的空白，每侧最多 56 像素。手动调过边距后，点 **Aa → 左右留白 → 自动** 即可恢复，字号和行距保持原值。

桌面窗口最小可缩至 320 × 360，窄窗口会把侧栏改为浮动抽屉。顶栏提供返回书架、书名、书签和专注阅读。章节和百分比以小字居中显示在进度条上方。小说的底栏从左到右是目录、笔记、日夜模式、排版和搜索。窄窗口会收起按钮文字，把指针移到图标上可查看名称。

小说的 **Aa** 面板可选宋体、黑体或楷体，调节字号、左右留白、行距、首行缩进和段落间距。字体随系统安装情况回退。翻页方式可选连续滚动、上下翻页、左右翻页。后两种支持滚轮、方向键及点击两侧空白。漫画可调节整页、适宽和翻页方向。外观设置仅保存在本机。

书内搜索在本机进行，英文 ASCII 字母忽略大小写，每次最多显示前 200 处。查询可直接搜索选中文字，Mac 另可使用系统词典。支持的 Mac 可用系统翻译和分享面板，其他环境提供确认后打开网页翻译、复制摘录和另存文本。

专注阅读会收起顶栏、底部进度和目录，退出后恢复之前的目录状态。仍可滚动、翻页和选取文字。选区存在时，单击空白处先取消选择。复制 TXT 或 EPUB 会保留原文分段，排版产生的自动换行不会复制到剪贴板。漫画图片不支持文字选取。

桌面小说支持跨章滚动，指针在目录上时可单独滚动目录。包含书名页和书内目录的常见 EPUB 会把这些页面归到「卷首」。新书首次打开从正文开始，已读图书和书签保留原始位置。漫画整页模式可用滚轮翻页，适宽时先滚动当前页。

在 macOS 上执行 <code>./scripts/macos.sh</code> 生成本机架构的 <code>target/release/Rime.app</code>。这是本地临时签名的开发构建，未经过 Apple 公证。自定义独立书库可设置 <code>RIME_HOME</code>。

## 管理书架

点「⋯」可[重命名](docs/previews/rename.png)或删除书籍。手机也可以长按封面。如果文件名是《末班渡船》校订本，选择「提取书名」会填入“末班渡船”，保存后更新书架和阅读器中的书名。原文件名与书内文字保持不变。

点「删除」后需要再次确认。误操作可直接「撤销」，以后也能进[最近删除](docs/previews/trash.png)点「恢复」。原书、书签、划线、批注和进度都会保留。目前没有自动清空期限，移除书籍不会释放已用空间。

开启同步后，同一账号的设备会在下次同步时应用改名、删除和恢复。离线操作先保存在本机。全新设备只接收已删除书籍的基本信息，恢复时再下载原件。

## 自托管同步

[0.3.0 Preview 1](https://github.com/R-Open-Source/Rime/releases/tag/v0.3.0-preview.1) 已验证兼容 Reign 0.5.1-pre.2。已有该版本 Rime 的设备可以继续使用，详见[宿主兼容性](docs/sync.md#宿主兼容性)。

1. 管理员按[安装说明](docs/sync.md)在 Reign 服务中心导入对应服务器架构的 <code>.reign</code> 包。其他读者只需安装 Online 客户端。
2. 在桌面侧栏点「登录 Reign」，Android 和 PICO 点「登录」，iOS 点云朵。在[账号入口](docs/previews/reign.png)粘贴管理员提供的连接链接，手机也可扫码。核对地址或设备 ID 和指纹，再查看权限并在 Rime 内登录。保留手动填写地址与指纹的方式。
3. 核对账号后再点「开启同步」。这会双向合并整个个人书库，包含原件、书名、阅读位置、书签、划线、批注及最近删除。只想本地阅读时，保留默认设置即可。
4. 「在这台设备保持登录」默认关闭。开启后由系统凭据库保护授权，重启会记住同步开关。可以暂停同步、取消保持登录或退出账号，三者都会保留本机书籍。

**从 Reign 0.4 升级**时，请先备份，按[迁移步骤](docs/sync.md#从-reign-04-升级)导出旧卷并在新实例导入，再安装 v3 服务包。旧版浏览器授权和设备码不能直接续用。只在本机阅读无需迁移。

从 0.1.x 升级时，旧版地址、共享令牌和 JSON 连接文件不再生效。已经绑定旧服务器的书库会拒绝直接上传到新空间，请先看[旧书库说明](docs/sync.md#旧书库)。

[同步协议和恢复说明](docs/sync.md) · [架构设计及试验记录](DESIGN.md) · [隐私政策](docs/privacy.md) · [使用帮助](docs/support.md)

## 当前限制

EPUB 支持基本 XHTML 正文阅读和书内顺序，暂未实现完整 CSS、固定版式、DRM 与插图排版。漫画先支持 JPEG、PNG、WebP 单页阅读。每个 Reign 账号对应独立个人空间。传输使用 Route 加密，受信的 Reign 网关与 Rime 服务能读取同步内容。书签的移除也会同步，且不进入「最近删除」。请单独备份原件及数据库。

## 预发布包

在 [Releases](https://github.com/R-Open-Source/Rime/releases) 选择标有 Pre-release 的版本。阅读器文件以 <code>Rime-</code> 开头。仅服务器管理员需要 <code>rime-server-*.reign</code> 和发布公钥。请按系统和处理器架构下载，并用同一版本的 `SHA256SUMS` 校验。

维护者可以在 [Build & publish Preview](.github/workflows/preview.yml) 从主分支手动构建，或推送与工作区版本匹配的 `vX.Y.Z-preview.N` 标签。默认发布 GitHub Pre-release，不更新 Latest 或正式更新源。打包、校验及附加移动安装包的步骤见[发布说明](docs/preview.md)。

## 测试与许可证

~~~sh
cargo test --locked --workspace
~~~

网络集成测试自动创建临时账号和独立书库，详见 [同步测试](docs/sync.md)。仓库提供可手动运行的[桌面验证](.github/workflows/desktop.yml)、[iOS 界面测试](.github/workflows/ios.yml)和[Reign 安装、回滚及双传输测试](.github/workflows/sync.yml)。界面预览由 GPUI 离屏渲染生成，使用随仓库发布的样书和[封面素材](apps/desktop/assets/README.md)。

Copyright © 2026 AyasukaRan。项目源码采用 [GNU AGPL v3.0](LICENSE) (AGPL-3.0-only)。Online 和 Rime 服务包使用官方 Route 运行库，适用与 Reign 一致的 [Route 链接例外](ROUTE-EXCEPTION)。详见[运行库版本](docs/route/UPSTREAM)、[二进制许可](docs/route/BINARY-LICENSE)和[第三方声明](docs/route/THIRD-PARTY-NOTICES)。Offline 不链接 Route。

应用图标为非官方同人绘制，制作与参考信息见[图标说明](apps/ios/Artwork.md)。
