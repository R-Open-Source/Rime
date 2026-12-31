# Rime 的本地阅读和跨端同步

当前版本从客户端导入自己的 TXT、可重排 EPUB、CBZ 和图片 ZIP。即使从未安装 Reign，也能使用全部本地阅读功能。详细操作及当前支持范围见 [README](README.md)。

## 六个平台共用的边界

| 组件 | 职责 |
| --- | --- |
| macOS、Linux 和 Windows | GPUI 书架、文本选择与排版、滚动和窗口交互。按平台接入文件选择器、凭据库和软件更新 |
| iPhone、iPad | SwiftUI、系统文件选择与钥匙串。通过 VisionKit 本地扫码，也可粘贴或选择配对文件 |
| Android | Kotlin 与 Compose。手机 Online 使用 ZXing 在本机识别连接码。设备密钥由 Android Keystore 管理，加密记录写入不参与备份的目录 |
| PICO Space Pro | 与 Android 复用 Kotlin 状态和 Rust 绑定。默认共享空间大屏，主动切换沉浸 Stage，沿用同一阅读会话。登录复用手机端的 Route 授权流程 |
| [Rust 核心](crates/core/src/lib.rs) | 文件导入、索引、排版位置、正文搜索、阅读状态和可选同步。移动端通过 [UniFFI](crates/bridge) 调用 |
| [Reign 受管服务](server/service.toml) | 按个人空间保存书目、原件、进度、书签、划线、笔记和最近删除，接入配置、业务审计、备份和恢复 |
| [预览版更新](docs/updates.md) | 桌面和 Android 系直装版从同一发布页获取对应版本类型的文件。iOS 不下载替换程序 |

Offline 构建不链接 Reign 和 Route，也没有登录入口。Online 启动同样直接进入书架，用户登录后还需主动开启同步。首次将账号授权保存到系统凭据库需要明确勾选。暂停同步后，保持登录的设备下次仍然暂停。相同平台的两种版本共用应用标识和数据目录。切换到 Offline 时不会读取凭据，未下载的远端回收站条目暂时不可见。

## 本地数据与位置

应用保留导入原件的独立副本，完整 SHA-256 标识文件。同一文件重复导入不会创建不同版本。修改显示书名不改原件。每台设备独立维护 [SQLite 本地库](crates/core/src/schema.sql)，保存分段、页序、视图位置、书架变更、阅读进度、书签、笔记、冲突和待确认操作。WAL 与 FULL 同步级别用于本机数据库。原件和可重建的数据分开存放。

阅读位置采用 `part` 和 `offset`。小说用导入时固定分段与段内 UTF-16 偏移，漫画用零起始的原页序号。字号、分栏、段间距、左右边距、窗口尺寸和翻页模式留在本机。排版重算时保留文本锚点，避免把另一屏幕的页面起始位置当作刚刚读到的新位置。

## 同步一次会发生什么

1. 四个客户端通过 [Route 原生登录](crates/core/src/reign.rs)获取账号身份、服务目录与个人空间。直连先核对管理员提供的根指纹。使用[设备配对](crates/core/src/reign/device.rs)时，私钥、邀请和最新版本归同一个设备凭据管理。支持离线加密入口和在线目录。详见[同步设置](docs/sync.md)。
2. 开启同步后，客户端用个人空间标识和服务库 UUID 核对本机绑定。设备文件锁串行化同一书库的同步，另一把锁保护登录刷新。切换到别的账号或实例不会自动转移原件。
3. 只有未上传或有本地修改的书需要逐本处理。先登记元数据，优先提交进度、书签、笔记与书架变更，再补齐原件。正在阅读时只提交本书的小记录。回到书架后再处理书库合并。
4. 服务按个人空间维护递增游标和每本书的最新版本。客户端每次最多读取 50 个条目，下载并校验完成后才确认相应位置。未完成上传的书在原件就绪时产生新游标。新设备只接收已删除书籍的元数据，用户恢复后再取原件。
5. 修改书名和移入最近删除各用独立版本号。书签和笔记按不可变 ID 合并，删除记录防止旧设备把已删除的内容带回。笔记编辑同时创建新 ID 并退役旧 ID，并行编辑可以保留不同内容。
6. 阅读进度使用设备序号、基础修订和操作 UUID。进度提交与回执一起落库。设备失去回复后重发同一操作，再提交离线期间的新位置。不同设备各自读到了不同位置时，保留两处位置并由读者选择。回读前文同样有效。

完整请求、响应、大小上限和重试策略见 [Rime 接口](docs/reign-api.md)。

## 原件与压缩

每个传输块包含不超过 1 MiB 的原始数据。大于 8 KiB 的 TXT 块试用 Zstandard 级别 3，节省至少 5% 才发送压缩数据。EPUB、CBZ、ZIP 保持原字节，不进行图像转码。客户端和服务端分别做块校验和整文件校验。完整原件在新设备校验通过后可离线阅读。当前版本尚不提供只取漫画单页的流式阅读。

[受管文件区](server/src/files.rs)以派生空间和内容摘要加块号寻址。每个上传先校验并原子写入受管文件，再提交 PostgreSQL 偏移。写文件后意外停止时，续传会覆盖同一未确认位置，完成前不会提供下载。整书校验失败会重置偏移并清理坏块。已确认的原件无需重写。进程最多保留 64 个上传校验状态，重启或被替换后按需重读已确认前缀。文件解码和压缩在阻塞工作线程上进行，避免在写事务中等待文件或网络。

## Reign v3 服务

服务通过 [reign-service 0.5.1-pre.1](https://github.com/R-Open-Source/Reign/blob/v0.5.1-pre.1/docs/integration.md) 取得独立 PostgreSQL 库和受管 S3 文件接口。服务进程不直接读取 Reign 账号库，不监听应用公开端口。SDK 在启动时执行带校验和的模式迁移。服务在注册前核对表结构和书库身份。每次调用都核对网关下发的上下文，按签发者、用户与空间派生隔离键。每个空间最多同时处理 4 次调用，服务总计 12 次。

[书库表](server/migrations/0001_library.sql)维护修改顺序、每本书的当前状态、分块偏移、每设备序号和笔记记录。[数据迁移](server/src/migrate.rs)读取宿主导出的 SQLite 记录，在一个 PostgreSQL 事务内校验原件、恢复快照标识和回执、消费暂存行。每个空间用事务级咨询锁排序写入。更新增量游标、写入业务记录和确认回执在同一事务中完成。业务审计按请求 ID 关联宿主日志。审计未确认时，即使数据库提交已完成，调用也不会报告成功。

Reign 升级时可复用未变化的原件。手动备份需要额外磁盘空间。管理员从服务备份恢复时，服务保留书库身份、更新快照标识，宿主撤销旧授权。设备重新登录并开启同步后，先分页核对恢复点中的书单，再更新本地游标、传输记录与待确认操作。已有原件可复用，本机新增文件和未确认的操作仍会参与合并。详见[恢复约定](docs/sync.md#备份和恢复)。

传输使用 Route 的 `transport` 保护。服务端和受信任的网关能处理内容。应限制宿主和备份的访问。客户端不保存账号密码。服务端记录操作类别和结果，不记录书名、摘录、笔记和令牌。

## 验收范围

[发布检查](docs/preview.md)覆盖两个版本的构建与安装。[联调](scripts/test-reign.py)创建独立 Reign 实例，用两个账号和四个客户端 ID 验证指纹核对、授权与撤销、配对和在线目录、断线续传、跨账号拒绝、读写冲突、恢复、审计和 QUIC 与 TCP 两条传输路径。该测试在单机上运行客户端核心，手机和头显的真实网络、输入和性能仍需在对应设备上测量。

## 早期设计实验

### 设计阶段的小样验证

下表保留 0.1.x 前后的独立原型试验。早期独立 HTTP 服务已经停用。当前服务由 Reign v3 管理 PostgreSQL 和 S3。试验值不能直接代表各客户端的运行开销。

| 实验 | 观察结果 |
| --- | --- |
| libjpeg-turbo 分别解码三张 2160 × 3240 的合成灰度 JPEG，输出 RGBA 并同时保留，每种尺寸独立启动 9 次 | 原尺寸像素缓冲 80.09 MiB，宽高各减半后 20.02 MiB。测试进程峰值 RSS 中位数分别为 84.36 和 24.27 MiB。UI 框架、纹理和 GPU 开销未计入 |
| 三张合成图循环组成 200 页、215.89 MiB 的无额外压缩 CBZ，本机 HTTP 服务直接打开第 100 页 | 响应正文 1.02 MiB，约为整卷的 0.47%。校验首尾页、越界请求和重复请求的 304。不同图源的比例会变化 |
| Rust + rusqlite 0.44.0，内置 SQLite 3.55.0，WAL 和同步级别 FULL。子进程在两次写入之间、两次写完但未提交、刚提交三个时刻分别直接退出 20 次 | 重新打开 60 次，进度与待上传记录始终一致。40 次未提交的数据均回滚，20 次提交均保留，完整性检查通过。未模拟突然断电或介质损坏 |
| PostgreSQL 18.7，两条连接从相同修订提交不同进度，重复 100 轮 | 每次保留两台设备的位置，默认位置只更新一次。另测回读、重复操作、乱序请求、用户隔离、延迟提交、事务回滚和游标顺序 |
| PostgreSQL 逻辑备份并恢复到独立空库 | 账号计数、默认位置、设备位置、操作回执及变更记录共 5 张表，恢复后逐行比对一致。未覆盖书籍文件快照或按时间点恢复 |

### 无损传输试验

将原文件按 1 MiB 划块，最后一块按实际长度处理，逐块使用 Zstandard 1.6.0 的级别 3 独立压缩。下表对比强制压缩的结果，只统计数据体，不计网络协议和块级元数据。两部小说使用 Project Gutenberg 的原始下载文件，两个 CBZ 各包含 16 张不同的合成灰度测试图，ZIP 条目采用存储模式。

| 样本 | 原始字节 | 压缩后字节 | 节省 | 按 5% 阈值的选择 |
| --- | ---: | ---: | ---: | --- |
| [三國志演義](https://www.gutenberg.org/ebooks/23950) TXT | 1,863,656 | 813,255 | 56.36% | 压缩 |
| [紅樓夢](https://www.gutenberg.org/ebooks/24264) TXT | 2,663,455 | 1,145,656 | 56.99% | 压缩 |
| 三國志演義 EPUB | 931,350 | 917,190 | 1.52% | 原样 |
| 紅樓夢 EPUB | 1,228,855 | 1,216,418 | 1.01% | 原样 |
| JPEG 漫画 CBZ | 11,806,533 | 11,806,613 | 增加 80 字节 | 原样 |
| PNG 漫画 CBZ | 35,366,819 | 35,367,935 | 增加 1,116 字节 | 原样 |

本机模拟接收时，每份样本都注入一个受损块。6 份均拒绝坏块并在重传后通过整文件 SHA-256 比对。5 份多块文件还测试了关闭再打开临时文件、按已确认偏移继续写入。不同作品、编码和打包方式会改变压缩率。

### 参考资料

- [GPUI 平台说明](https://docs.rs/gpui/latest/gpui/)和 [UniFFI 语言支持](https://mozilla.github.io/uniffi-rs/latest/)用于核对桌面和移动端边界。
- [Apple TextKit 2](https://developer.apple.com/videos/play/wwdc2021/10061/)、[Android 大图解码](https://developer.android.com/topic/performance/graphics/load-bitmap)和 [Compose 与 View 互操作](https://developer.android.com/develop/ui/compose/migrate/interoperability-apis/views-in-compose)用于核对排版和图片方案。[Flutter 性能分析](https://docs.flutter.dev/perf/ui-performance)及 [Compose Multiplatform 支持范围](https://kotlinlang.org/docs/multiplatform/supported-platforms.html)供比较。
- [Readium Locator](https://readium.org/architecture/models/locators/)提供资源内位置和上下文的设计参考。[EPUB 3.3](https://www.w3.org/TR/epub-33/)定义资源与阅读顺序。
- [SQLite 适用场景](https://www.sqlite.org/whentouse.html)、[WAL 注意事项](https://www.sqlite.org/wal.html)、[同步级别](https://www.sqlite.org/pragma.html#pragma_synchronous)、[rusqlite](https://github.com/rusqlite/rusqlite)和 [redb](https://github.com/cberner/redb)用于核对本地数据库选择。
- [PostgreSQL 行锁](https://www.postgresql.org/docs/current/explicit-locking.html)、[序列行为](https://www.postgresql.org/docs/current/functions-sequence.html)、[逻辑备份](https://www.postgresql.org/docs/current/backup-dump.html)及[时间点恢复](https://www.postgresql.org/docs/current/continuous-archiving.html)用于核对并发和运维策略。
- [Zstandard 帧格式](https://www.rfc-editor.org/rfc/rfc8878.html)、[HTTP 压缩](https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/Compression)、[HTTP 范围请求](https://www.rfc-editor.org/rfc/rfc9110.html#section-14)与 [OWASP 文件上传指南](https://cheatsheetseries.owasp.org/cheatsheets/File_Upload_Cheat_Sheet.html)用于核对传输和导入边界。
