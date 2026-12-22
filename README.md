# rRead

一个支持离线阅读的小说和漫画阅读器，可以用自己的服务器同步原书、书签和阅读位置。

**开发预览版**　已在 Apple Silicon Mac 上运行 GPUI 客户端，用两个独立书库验证了 Rust 服务端与 PostgreSQL 的同步流程。Windows 和 Linux 共用桌面源码，尚未在对应系统验证。移动端与 PICO Space Pro 的计划见 [ROADMAP](ROADMAP.md)。

## 本机试读

使用当前稳定版 Rust 和系统原生构建工具。在仓库根目录运行

~~~sh
cargo run --locked -p rread -- examples/last-ferry.txt
~~~

空书架可以点选《末班渡船》《风过芦原》《山线来信》试读，也可以拖入 TXT、可重排 EPUB、CBZ 或图片 ZIP。支持多文件导入，文件内容相同会去重。原件复制进本地数据目录，导入不会改写源文件。

| 操作 | 快捷键 |
| --- | --- |
| 聚焦书架搜索 | ⌘ F 或 Ctrl F |
| 选择文件 | ⌘ O 或 Ctrl O |
| 上一页、下一页 | ← 和 →，或 Page Up 和 Page Down |
| 目录与书签列表 | T |
| 添加或移除书签 | B |
| 日间与夜间切换 | N |
| 收起目录或回到书架 | Esc |

书架支持按书名搜索、按小说或漫画筛选、快速查看带书签的书，以及在封面和列表之间切换。阅读时可以从顶栏切换目录、书签和夜间模式，小说可调字号与行距，漫画可切换适宽显示及左右翻页方向。

在 macOS 上执行 <code>./scripts/macos.sh</code> 生成本机架构的 <code>target/release/rRead.app</code>。这是本地临时签名的开发构建，未经过 Apple 公证。自定义独立书库可设置 <code>RREAD_HOME</code>。

## 自托管同步

单个服务对应一个私人书库。准备 PostgreSQL 空库，为服务建立独立数据库用户，在可信的本地终端配置下列环境变量。首次启动会自动执行迁移。

~~~sh
export DATABASE_URL='postgresql://localhost/rread'
export RREAD_DATA="$HOME/rread-data"
export RREAD_TOKEN="$(openssl rand -hex 32)"
cargo run --locked -p rread-server
~~~

请保管本次生成的令牌，后续重启复用它。默认只监听 <code>127.0.0.1:8686</code>。跨机器连接需要在服务前配置 HTTPS。不要将数据库或明文 API 直接暴露到公网。

在另一台设备选择“连接同步服务器”，打开含有以下字段的本机私密 JSON 文件。确认后会将书库里的全部原件发送到对应服务器，配置仅在此次运行生效。也可以用 <code>RREAD_SERVER</code> 和 <code>RREAD_TOKEN</code> 环境变量启动客户端。

~~~json
{
  "server": "https://reader.example.org",
  "token": "替换成服务端实际的随机令牌"
}
~~~

下载和上传按 1 MiB 分块，验证原件 SHA-256。TXT 在压缩收益足够时使用 Zstandard，已压缩的图片和 EPUB 默认原样传输。完整副本需要相应的磁盘空间。设备离线时进度保存在本地，重新联网后可在书架执行“同步书库”。两端进度冲突时打开书籍选择要保留的续读点。

[同步协议和恢复说明](docs/sync.md) · [架构设计及试验记录](DESIGN.md) · [开发计划](ROADMAP.md)

## 当前限制

EPUB 支持基本 XHTML 正文阅读和书内顺序，暂未实现完整 CSS、固定版式、DRM 与插图排版。漫画先支持 JPEG、PNG、WebP 单页阅读。服务端当前面向个人使用，不含多账号管理、在线书源或端到端加密。同步也会传播书签删除，应单独备份原件及数据库。

## 测试与许可证

~~~sh
cargo test --locked --workspace
~~~

网络集成测试需要专用的空测试库，详见 [同步测试](docs/sync.md)。示例文字随项目一起发布。Copyright © 2026 AyasukaRan，采用 [GNU AGPL v3.0](LICENSE) (AGPL-3.0-only)。
