# Rime

原 rRead 已更名为 Rime。升级时保留原应用标识和已有书库。桌面端和同步服务仍识别原有的 `RREAD_HOME`、`RREAD_DATA`、`RREAD_BIND` 及 `RREAD_TOKEN`。桌面端使用环境变量同步时，请使用同一前缀的一对地址和令牌。

把本地小说或漫画导入书架，在自己的服务器上同步整本书、书名、阅读位置、书签、划线、批注和删除状态。已经下载的书可以离线阅读。换了屏幕或字号，小说按正文位置续读，漫画按原件页序续读。

![Rime 桌面书架，左侧为资料库与最近阅读，主区直接显示书籍和进度](docs/previews/shelf.png)

[夜间阅读预览](docs/previews/contents-dark.png) · [选区工具](docs/previews/copy-menu.png) · [调整排版](docs/previews/format.png) · [窄窗口](docs/previews/narrow-night.png) · [专注阅读](docs/previews/focus.png) · [客户端构建](docs/clients.md) · [自托管同步](#自托管同步) · [App Store 准备](docs/app-store.md) · [客户端更新](docs/updates.md) · [开发计划](ROADMAP.md)

## 开发预览版

从 [GitHub Releases](https://github.com/R-Open-Source/Rime/releases) 下载安装。Mac 选择对应芯片的 **DMG**，打开后将 Rime 拖入「应用程序」。Windows x64 运行 **Setup.exe**，也可下载便携 ZIP。Linux 请下载对应架构的 ZIP。

**0.1.4 及更早版本需要手动升级一次。Intel Mac 请安装 0.1.5 Preview 2 或更新版本。** 从 0.1.5 起，桌面端在书架侧栏点击圆形下载图标，或按 **⌘⇧U / Ctrl+Shift+U** 打开[软件更新](docs/updates.md)。默认每天检查，点「下载更新」后可继续阅读，准备好再点「重启更新」。可单独开启后台自动下载。Android 和 PICO 直装版在书架点「更新」，由系统确认安装。iPhone 和 iPad 使用 App Store 更新。

| 平台 | 当前验证范围 |
| --- | --- |
| macOS | Apple Silicon 上运行 GPUI 书架、小说、漫画、目录、书签和同步，已检查浅色与夜间模式 |
| Linux | Ubuntu 上完成编译、链接与测试，使用 Xvfb 启动客户端并导入样书 |
| Windows | 完成编译、链接与测试，尚未操作实体桌面窗口 |
| iOS | SwiftUI 应用通过无签名设备构建，iPhone 与 iPad 模拟器通过文件导入、加书签、重启及覆盖升级测试 |
| Android | ARM64 模拟器通过文件导入、跳章、书签、界面重建及自托管同步测试 |
| PICO Space Pro | 已在 PICO 模拟器启动默认空间大屏。沉浸入口和退出逻辑已实现，真机视觉、输入与性能待验证 |

客户端共用 Rust 核心，使用 SQLite 存放本机索引和离线进度。同步服务运行 PostgreSQL，原件放在独立的数据卷。各客户端通过同一套 HTTP API 同步，不需要挂载 NAS。

## 本机阅读

使用当前稳定版 Rust 和系统原生构建工具。在仓库根目录运行

~~~sh
cargo run --locked -p rime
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
| 跳转进度 | 点击或拖动底栏第一行，松开跳转。拖动时按 Esc 取消 |
| 目录与书签列表 | T 或点底栏左边的章节名，中央两个箭头可切换章节 |
| 添加或移除书签 | B |
| 日间与夜间切换 | N |
| 逐层返回 | Esc 先收起选区菜单或退出专注阅读，再依次取消选区、收起目录、返回书架 |

桌面窗口最小可缩至 320 × 360，窄窗口会把侧栏改为浮动抽屉。底栏上方是独立的进度条，下方从左到右依次是目录和章节名、上一章和下一章、排版、日夜模式。顶栏保留搜索、书签和专注阅读。

小说的 **Aa** 面板可选宋体、黑体或楷体，调节字号、左右留白、行距、首行缩进和段落间距。字体随系统安装情况回退。翻页方式可选连续滚动、上下翻页、左右翻页。后两种支持滚轮、方向键及点击两侧空白。漫画可调节整页、适宽和翻页方向。外观设置仅保存在本机。

书内搜索在本机进行，英文 ASCII 字母忽略大小写，每次最多显示前 200 处。查询可直接搜索选中文字，Mac 另可使用系统词典。支持的 Mac 可用系统翻译和分享面板，其他环境提供确认后打开网页翻译、复制摘录和另存文本。

专注阅读会收起顶栏、底部进度和目录，退出后恢复之前的目录状态。仍可滚动、翻页和选取文字。选区存在时，单击空白处先取消选择。复制 TXT 或 EPUB 会保留原文分段，排版产生的自动换行不会复制到剪贴板。漫画图片不支持文字选取。

桌面小说支持跨章滚动，指针在目录上时可单独滚动目录。包含书名页和书内目录的常见 EPUB 会把这些页面归到「卷首」。新书首次打开从正文开始，已读图书和书签保留原始位置。漫画整页模式可用滚轮翻页，适宽时先滚动当前页。

在 macOS 上执行 <code>./scripts/macos.sh</code> 生成本机架构的 <code>target/release/Rime.app</code>。这是本地临时签名的开发构建，未经过 Apple 公证。自定义独立书库可设置 <code>RIME_HOME</code>。

## 管理书架

点「⋯」可[重命名](docs/previews/rename.png)或删除书籍。手机也可以长按封面。如果文件名是《末班渡船》校订本，选择「提取书名」会填入“末班渡船”，保存后更新书架和阅读器中的书名。原文件名与书内文字保持不变。

点「删除」后需要再次确认。误操作可直接「撤销」，以后也能进[最近删除](docs/previews/trash.png)点「恢复」。原书、书签、划线、批注和进度都会保留。目前没有自动清空期限，移除书籍不会释放已用空间。

**跨端使用需将同步服务和各端升级至 0.1.3 或更新版本。** 同一书库的设备会在下次同步时应用改名、删除和恢复。离线操作先保存在本机。全新设备只接收已删除书籍的基本信息，恢复时再下载原件。

## 自托管同步

**划线与批注同步需 0.1.4 及以上版本的服务端。** 旧服务不支持时标记会先留在本机，升级后重试即可。此版本在桌面端提供标记的创建、查看和编辑。移动端仍使用原来的阅读界面。


单个部署对应一个私人书库。所有接入的设备持有相同的读写权限。首次启动时服务自动执行数据库迁移。

### 使用 Docker Compose

在仓库根目录执行以下命令。需要 Python 3 和带 Compose 的 Docker。把示例域名换成自己的 HTTPS 地址。只在同一台电脑试用时，省略地址即可使用本机回环地址。

~~~sh
python3 scripts/init-sync.py https://reader.example.org
docker compose up -d --build --wait
curl --fail http://127.0.0.1:8686/health
~~~

从旧部署升级时，继续使用原有的 `.env`、Compose 项目名和数据卷。默认项目名仍为 `rread`。原先自定义过项目名的部署需要继续用 `-p` 指定该名称。

初始化只执行一次。服务端的 <code>.env</code> 包含数据库密码和令牌。将 <code>sync.json</code> 通过私密渠道传给自己的客户端，在书架选择连接并确认目标地址。程序会把本机书架中的**全部在架原件**发给对应服务。首次上传前已经移入「最近删除」的本地书会留在本机。重启服务时复用原有文件，日常更新可重复执行第二条命令。

默认只在宿主机回环地址暴露 API，PostgreSQL 没有对外映射端口。多设备使用时，请为服务配置 HTTPS 反向代理。请求体限制应允许至少 1 MiB 的二进制分块。数据库和原件分别保存在 <code>database</code> 与 <code>originals</code> 两个卷中，迁移、备份和恢复时需要一起保留。

### 直接运行服务

也可以使用自己的 PostgreSQL 空库。创建独立的数据库用户，在可信的本地终端配置下列环境变量。

~~~sh
export DATABASE_URL='postgresql://localhost/rread'
export RIME_DATA="$HOME/rime-data"
export RIME_TOKEN="$(openssl rand -hex 32)"
cargo run --locked -p rime-server
~~~

请保管本次生成的令牌，后续重启复用它。默认只监听 <code>127.0.0.1:8686</code>。跨机器连接需要在服务前配置 HTTPS。不要将数据库或明文 API 直接暴露到公网。

连接文件格式如下。配置仅在本次运行期间有效。桌面端也可以用 <code>RIME_SERVER</code> 和 <code>RIME_TOKEN</code> 环境变量启动，启动时将直接连接该库。

~~~json
{
  "server": "https://reader.example.org",
  "token": "替换成服务端实际的随机令牌"
}
~~~

下载和上传按 1 MiB 分块，验证原件 SHA-256。TXT 在压缩收益足够时使用 Zstandard，已压缩的图片和 EPUB 默认原样传输。完整副本需要相应的磁盘空间。设备离线时进度保存在本地，重新联网后可在书架执行“同步书库”。两端进度冲突时打开书籍选择要保留的续读点。

[同步协议和恢复说明](docs/sync.md) · [架构设计及试验记录](DESIGN.md) · [隐私政策](docs/privacy.md) · [使用帮助](docs/support.md)

## 当前限制

EPUB 支持基本 XHTML 正文阅读和书内顺序，暂未实现完整 CSS、固定版式、DRM 与插图排版。漫画先支持 JPEG、PNG、WebP 单页阅读。服务端当前面向个人使用，不含多账号管理、在线书源或端到端加密。书签的移除也会同步，且不进入「最近删除」。请单独备份原件及数据库。

## 预发布包

在 [Releases](https://github.com/R-Open-Source/Rime/releases) 选择标有 Pre-release 的版本。桌面阅读器用 `Rime-` 开头，同步服务端用 `rime-server-` 开头。请按系统和处理器架构下载，并用同一版本的 `SHA256SUMS` 校验。

维护者可以在 [Build & publish Preview](.github/workflows/preview.yml) 从主分支手动构建，或推送与工作区版本匹配的 `vX.Y.Z-preview.N` 标签。默认发布 GitHub Pre-release，不更新 Latest 或正式更新源。打包、校验及附加移动安装包的步骤见[发布说明](docs/preview.md)。

## 测试与许可证

~~~sh
cargo test --locked --workspace
~~~

网络集成测试需要专用的空测试库，详见 [同步测试](docs/sync.md)。仓库提供可手动运行的[桌面验证](.github/workflows/desktop.yml)、[iOS 界面测试](.github/workflows/ios.yml)和[容器恢复测试](.github/workflows/sync.yml)。界面预览由 GPUI 离屏渲染生成，使用随仓库发布的样书和[封面素材](apps/desktop/assets/README.md)。

Copyright © 2026 AyasukaRan。项目源码采用 [GNU AGPL v3.0](LICENSE) (AGPL-3.0-only)。第三方组件与开发工具遵循各自许可。

应用图标为非官方同人绘制，制作与参考信息见[图标说明](apps/ios/Artwork.md)。
