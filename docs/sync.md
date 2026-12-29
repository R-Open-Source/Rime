# 用 Reign 同步 Rime 个人书库

只有 Online 版包含账号和同步。无论使用哪一版，导入、阅读、书签和本地进度都不需要登录。Rime 不提供书源或公共书库。

## 管理员安装

1. 准备 [Reign 0.4.0-pre.1](https://github.com/R-Open-Source/Reign/releases/tag/v0.4.0-pre.1) 或兼容原生服务清单 v2 的更新版本。按 [Reign 部署说明](https://github.com/R-Open-Source/Reign/blob/v0.4.0-pre.1/docs/deployment.md) 初始化账号和私有入口。Rime 不需要单独改 Compose、开放业务端口或部署 PostgreSQL。
2. 在 [Rime 预览发布页](https://github.com/R-Open-Source/Rime/releases) 选择与 **Reign 服务进程** 相同的平台。Docker 用 `linux-amd64` 或 `linux-arm64`，即使 Docker 宿主是 Mac。`macos-arm64` 仅用于按同一标签从源码构建的 Mac 原生 Reign 主机。Reign 0.4 的官方 macOS 下载包提供入口和发布工具，不包含服务端宿主。核对发布页 `SHA256SUMS` 和可信渠道保存的发布者公钥。
3. Rime 和 Remote 共用同一 Reign 发布者。已信任这个公钥的实例无需再添加。首次部署在 Reign 的 `REIGN_PUBLISHERS` 列表中加入下方公钥，多项使用英文逗号连接。保留其它已获准的发布者，按 Reign 部署说明使变更生效。
4. 以管理员身份打开本机 Portal 的「服务中心」，导入 `rime-server-<版本>-<平台>.reign`。核对服务 ID `rime`、发布者、版本、读写权限和四个客户端，确认安装。看到「运行中」之后再登录。其它设备安装 Online 阅读器并准备好自己的账号入口。

公开的 [publisher.pub](../server/publisher.pub) 应与首次信任时保存的公钥一致。发布者私钥只用于签包，不进入部署主机、CI 或客户端。

~~~text
LbJTVI0KrXA-8andsTTRv1SEl88T_n5j09bBAjDYIGk
~~~

## 读者连接

**先检查入口。** 默认私有部署会向每台登录设备分配独立的 [Reign Portal](https://github.com/R-Open-Source/Reign/blob/v0.4.0-pre.1/docs/deployment.md#从另一台设备连接)。普通用户应使用不带管理权限的入口。桌面上先运行 `reign-portal --profile <设备文件>`，在同一设备的浏览器检查账号页能否打开。不要将含设备密钥的 Portal 文件交给阅读器。手机或头显如果没有可用 Portal，且部署方没有提供兼容的 HTTPS 账号入口，请先使用本地阅读。将电脑上的回环地址照搬到手机无法访问电脑。

![Online 版登录面板](previews/reign.png)


- 桌面侧栏点「登录 Reign」，Android 或 PICO 点「登录」，iPhone 或 iPad 点云朵。输入当前设备上已启动的 Reign Portal 根地址，默认 `http://localhost:8780`。也可以使用可访问的 HTTPS 账号根地址。不接受远程明文 HTTP、路径、用户名、密码、查询参数或片段。
- `localhost` 是正在运行阅读器的设备。登录页面和 OAuth 端点与 Route 业务端口用途不同。默认 `8788` 是 Route，不填入账号入口。Rime 不导入管理员的 `.portal` 文件，移动端也不内置 Portal。移动端需要可到达的账号入口和服务发现返回的 Route 地址。
- 桌面、iOS 和 Android 使用系统浏览器与 PKCE。PICO 在窗口显示受信验证地址与设备码，在连接同一 Reign 的设备上登录、核对并确认。使用设备码也要求头显能够访问账号入口。
- 登录后核对账号。选择「开启同步」才会将本机和个人空间的书库双向合并，包括今后导入的书籍。首次同步请预留足够磁盘空间。可以在账号面板暂停，阅读中的页面不会被另一设备强制切走。
- 「在这台设备保持登录」默认关闭。开启后，系统凭据库保存登录授权和同步偏好。暂停状态下重启仍保持暂停。Linux 需要可用的 Secret Service。系统存储不可用时可以继续本次会话。关闭保持登录不清除当前会话，退出账号会请求撤销并清除本地凭据。网络失败时请在 Reign「我的账号」核查并撤销授权。

## 版本和存储

Rime 0.2 采用 [Reign 公开 SDK](https://github.com/R-Open-Source/Reign/tree/v0.4.0-pre.1) 与 [Route SDK 1.0.0-pre.2](route/UPSTREAM)。客户端身份、服务发现和业务全部经 Route/1。使用 QUIC 或 TCP 加 TLS，受管服务反向连接使用双向 TLS。保护模式为 `transport`，受信的 Reign 网关和存储服务具备处理书籍、进度和笔记明文的能力。不要把不受信的部署当成端到端私密存储。

### 存储、配额与审计

[服务清单](../server/service.toml) 采用 [Reign 统一接入规范 v2](https://github.com/R-Open-Source/Reign/blob/v0.4.0-pre.1/docs/integration.md)。服务通过 `Bootstrap.database` 和 `Bootstrap.files` 使用宿主分配的资源。SQLite 结构版本为 2，事务保存书目、进度、版本、书签、批注、上传偏移和防重复回执。原件以 1 MiB 为单位写入持久文件区，按用户和个人空间隔离。无需数据库地址、NAS 或新端口。每个空间最多 4 个并发业务请求，服务总计最多 12 个。

管理员在服务数据页调整两个参数。`read_only` 默认关闭，开启后允许读取，拒绝上传和修改。客户端的待上传改动留在本地。`max_book_mib` 限制新登记原件的大小，范围 1 至 16384 MiB，默认 16384。调低后不影响已登记原件的读取和续传。请自行监测数据卷剩余空间，单本限制不限制整个书库的容量。

Reign 记录调用与业务审计，可按请求 ID 关联。服务记录登记、导入、改名、移除、恢复、进度、书签及批注变更的类别与结果，不把书名、正文和笔记写入日志。默认日志策略为 14 天、32 MiB，审计保留由 Reign 管理。移入「最近删除」不会回收远端原件。新设备只接收已删除书籍的元数据，恢复后再取原件。

### 备份和恢复

升级或恢复前在 Reign 服务数据页创建备份，另按[灾备手册](https://github.com/R-Open-Source/Reign/blob/v0.4.0-pre.1/docs/recovery.md)备份完整数据卷和部署配置。请勿只拷 SQLite 文件。升级时宿主可复用未变化的原件，手动备份另占存储空间。结构迁移前要求备份，服务拒绝降级打开较新的库。

从服务数据页恢复 Rime 后，Reign 会撤销旧授权。使用相同账号重新登录，核对目标书库后开启同步。第一次同步会重新核对目录，已存在的原件不会重复传输。已确认的书名、删除状态和进度按备份恢复，未提交的修改、本地新增原件、有效书签和笔记仍会参与合并。若希望原样查阅恢复点，先用空白设备或新的 `RIME_HOME` 目录检查，再决定是否合并其它设备。

## 旧书库

0.1.x 使用独立 HTTP 服务和共享令牌。0.2 不再解析 `sync.json` 或使用 `RIME_SERVER`、`RIME_TOKEN`、`RREAD_SERVER`、`RREAD_TOKEN`。也不会自动读取旧数据库或把旧资料传入某个账号。0.1.x 的[历史部署说明](https://github.com/R-Open-Source/Rime/blob/v0.1.5-preview.2/README.md#自托管同步)可用于备份和取回原件。

没有使用旧同步的本地图书可直接从 Online 开启同步。已有旧服务绑定或绑定另一账号的书库会拒绝跨空间上传，原书和阅读记录仍可在原目录打开。若要另建书库，先妥善备份旧数据，在桌面使用独立的 `RIME_HOME` 目录，登录目标账号后只导入希望同步的原件。此方式不会迁移旧服务上的书签和批注，请保留旧数据。不要直接编辑绑定记录。

## 可重复验证

需要 Python 3.11 或以上、Rust 和与本仓库锁定版本一致的 Reign 源码。测试在随机回环端口和临时目录创建账号，只生成临时测试密钥和样书，不连接现有实例。服务端包的 Linux 验收使用对应架构的静态 musl 程序。Mac 本地开发可用原生程序。

~~~sh
# REIGN_SOURCE 指向单独检出的 Reign v0.4.0-pre.1 源码树
export REIGN_SOURCE="$PWD/../Reign"
cargo build --locked --manifest-path "$REIGN_SOURCE/Cargo.toml" -p reign -p reign-package -p reign-portal --bins
cargo build --locked -p rime-server
cargo test --locked -p rime-server
python3 -B scripts/test-reign.py
RIME_TEST_TCP=1 python3 -B scripts/test-reign.py
~~~

也可指定 `RIME_TEST_PACKAGE` 为与测试宿主架构相同的签名包绝对路径，同目录须有 `publisher.pub`。这会使用发布制品走安装、双账号传输、配置、审计、备份和恢复测试，不生成临时升级版本。宿主与 Portal 二进制目录可由 `REIGN_BIN` 覆盖。

[操作定义及错误处理](reign-api.md) · [Linux 双架构联调](../.github/workflows/sync.yml) · [本机签名步骤](preview.md)
