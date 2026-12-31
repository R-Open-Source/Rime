# 用 Reign 同步 Rime 个人书库

只有 Online 版包含账号和同步。无论使用哪一版，导入、阅读、书签和本地进度都不需要登录。Rime 不提供书源或公共书库。

## 宿主兼容性

| Reign 宿主 | 可用的入口 | 安装方式 |
| --- | --- | --- |
| [0.5.1-pre.2](https://github.com/R-Open-Source/Reign/releases/tag/v0.5.1-pre.2) 与 0.5.1-pre.1 | 通用码、设备专属码、完整链接、手填地址和配对文件 | 安装 Rime 0.3 的 v3 服务包 |
| 0.5.0-pre.3 | 手填地址和配对文件 | 使用同一份 v3 服务包 |
| 0.4 | 旧版浏览器登录 | 先[离线迁移](#从-reign-04-升级)，再安装 v3 服务包并重新登录 |

Rime 0.3.0 Preview 1 固定使用 0.5.1-pre.1 SDK。服务使用认证后的账号与空间，不申请 0.5.1-pre.2 新增的 [QUIC 来源地址权限](https://github.com/R-Open-Source/Reign/blob/v0.5.1-pre.2/docs/integration.md#可选的-udp-来源)。从 pre.1 升级到 pre.2 时保留原书库和配对配置，无需重新打包 Rime。

## 管理员安装

1. 按 [Reign 0.5.1-pre.2 部署说明](https://github.com/R-Open-Source/Reign/blob/v0.5.1-pre.2/docs/deployment.md)准备 PostgreSQL 17 或 18、S3 兼容存储、Route 入口和账号。新实例先在管理入口完成首次管理员设置。Rime 使用宿主分配的数据库和文件接口，无需另开业务端口或把数据库凭据交给客户端。已有 0.4 数据时直接按下方说明迁移，跳过首次设置，勿先初始化新库。
2. 在 [Rime 预览发布页](https://github.com/R-Open-Source/Rime/releases) 选择与 **Reign 服务进程** 相同的平台。Docker 用 `linux-amd64` 或 `linux-arm64`，即使 Docker 宿主是 Mac。`macos-arm64` 仅用于按同一标签从源码构建的 Mac 原生 Reign 主机。核对发布页 `SHA256SUMS` 和可信渠道保存的发布者公钥。
3. Rime 和 Remote 共用同一 Reign 发布者。已信任这个公钥的实例无需再添加。首次部署在 Reign 的 `REIGN_PUBLISHERS` 列表中加入下方公钥，多项使用英文逗号连接。保留其它已获准的发布者，按 Reign 部署说明使变更生效。
4. 以管理员身份打开本机 Portal 的「服务中心」，导入 `rime-server-<版本>-<平台>.reign`。核对服务 ID `rime`、发布者、版本、读写权限和四个客户端，确认安装。看到「运行中」之后再登录。其它设备安装 Online 阅读器并准备好自己的账号入口。

公开的 [publisher.pub](../server/publisher.pub) 应与首次信任时保存的公钥一致。发布者私钥只用于签包，不进入部署主机、CI 或客户端。

~~~text
LbJTVI0KrXA-8andsTTRv1SEl88T_n5j09bBAjDYIGk
~~~

## 读者连接

桌面侧栏点「登录 Reign」，Android 或 PICO 点「登录」，iPhone 或 iPad 点云朵。账号入口在 Rime 内。管理员仍可用 Portal 管理服务，读者无需在每台设备运行 Portal。

![Online 版登录面板](previews/reign.png)

### 扫码或粘贴链接

管理员在 [Reign 0.5.1-pre.1 的「连接客户端」](https://github.com/R-Open-Source/Reign/blob/v0.5.1-pre.1/docs/native-login.md#扫码与粘贴链接)选好内网或公网地址。读者用 Android 手机或受支持的 iPhone、iPad 扫描管理员展示的二维码，也可以将**完整链接**粘贴到任一 Online 客户端。请保留 `#` 后面的内容。

- **通用码**在「服务器直连」里使用。桌面端将链接粘贴到服务器地址框，点「核对链接」。
- **设备专属码**在「设备配对」里使用。先把本机公钥给管理员，再扫码或粘贴为这台设备单独签发的链接。桌面可将链接贴到配对内容框，PICO 使用系统剪贴板。
- 先核对来源、目标地址或设备 ID 和指纹。点「确认并查看授权」后才连接。来历不明、指纹不符或签发给其他设备的码请勿使用。二维码没有账号密码，也不会替你开启同步。
- 如果相机不可用或不愿授权，仍可粘贴链接、手填地址，或导入配对 JSON。Reign 0.5.0-pre.3 仍可使用后两种方式。

### 服务器直连

1. 输入可达的 Route 地址，例如 `route://192.168.1.50:8788`。第一次核对需要 TCP 可达，默认端口是 8788。手机里的 `localhost` 只指手机本身。不要填浏览器管理页、用户名或密码。
2. 管理员可在可信终端运行 `docker compose exec -T reign /reign route-info --address 192.168.1.50:8788`，替换为实际地址。通过独立渠道向管理员取得完整的 SHA-256 指纹。点「查看服务器指纹」可对照，但不能把未经核实的探测结果当成凭据。
3. 输入 64 位指纹，按需勾选「在这台设备保持登录」或「仅使用 TCP」。点「查看授权」，确认应用、入口和权限，再输入账号密码并点「登录并授权」。核对失败时先联系管理员。Rime 不会改用浏览器或回调端口。

### 设备配对

选择「设备配对」会在系统凭据库创建本机密钥。把**公钥**交给管理员。按 [Reign 签发步骤](https://github.com/R-Open-Source/Reign/blob/v0.5.1-pre.1/docs/native-login.md#2-在服务端签发)为当前设备生成配对 JSON。导入文件内容（iOS 可直接选择文件），另行核对并输入 `Pairing SHA-256`，点「查看授权」。此处需要配对指纹，不能填直连用的根指纹。

配对成功后可留空沿用该入口。格式 1 使用签发的密文，到期或换地址时重新导入。格式 2 使用 `route://id/…` 和在线目录，服务器迁移时由管理员更新记录。应用在建立新连接前核对版本，目录不可达或记录回退时停止连接。换信任根或入口 ID 时，请先退出，确认后移除旧配对，再申请新文件。不要把 `.portal` 文件、设备私钥或配对内容贴到公开问题中。

### 开启、暂停与退出

登录后核对账号，选择「开启同步」才会将本机和个人空间的书库双向合并，包括今后导入的书籍。首次同步请预留足够空间。暂停后会保留本机文件和待同步修改。

保持登录默认关闭。临时登录不申请刷新权限，过期后重新登录。勾选后由系统凭据库保存授权及同步开关，暂停状态重启后仍然暂停。Linux 需要可用的 Secret Service。取消保持登录会移除本地授权记录。退出账号会请求撤销并清理凭据，断网退出后请在 Reign「我的账号」核查授权。设备配对密钥单独管理。

## 版本和存储

Rime 0.3 使用 [Reign SDK](https://github.com/R-Open-Source/Reign/tree/v0.5.1-pre.1) 和 [Route SDK 1.0.0-pre.3](route/UPSTREAM)。账号和同步都经 Route/1，默认自动选择传输，也可指定 TCP。保护模式为 `transport`，受信的 Reign 网关和存储服务能处理书籍、进度和笔记内容。请只连接信任的部署。

### 存储、配额与审计

[服务清单](../server/service.toml) 采用 [Reign 统一接入规范 v3](https://github.com/R-Open-Source/Reign/blob/v0.5.1-pre.1/docs/integration.md)。数据版本为 2，PostgreSQL 结构版本为 1。事务保存书目、进度、版本、书签、批注、上传偏移和防重复回执。原件按 1 MiB 分块存入受管 S3，按个人空间隔离。TXT 达到压缩收益才用 Zstandard，EPUB 和漫画保持原字节。每个空间最多 4 个并发业务请求，服务总计最多 12 个。

管理员在服务数据页调整两个参数。`read_only` 默认关闭，开启后允许读取，拒绝上传和修改。客户端的待上传改动留在本地。`max_book_mib` 限制新登记原件的大小，范围 1 至 16384 MiB，默认 16384。调低后不影响已登记原件的读取和续传。请监测数据库和对象存储剩余空间，单本限制不限制整个书库的容量。

Reign 记录调用与业务审计，可按请求 ID 关联。服务记录登记、导入、改名、移除、恢复、进度、书签及批注变更的类别与结果，不把书名、正文和笔记写入日志。默认日志策略为 14 天、32 MiB，审计保留由 Reign 管理。移入「最近删除」不会回收远端原件。新设备只接收已删除书籍的元数据，恢复后再取原件。

### 备份和恢复

升级或恢复前在 Reign 服务数据页创建备份。按[灾备手册](https://github.com/R-Open-Source/Reign/blob/v0.5.1-pre.2/docs/recovery.md)另外保全 PostgreSQL、对象存储、状态目录和部署配置。迁移和恢复前确认有足够的存储空间，保留完整可回退的副本。

从服务数据页恢复 Rime 后，Reign 会撤销旧授权。使用相同账号重新登录，核对目标书库后开启同步。第一次同步会重新核对目录，已存在的原件不会重复传输。已确认的书名、删除状态和进度按备份恢复，未提交的修改、本地新增原件、有效书签和笔记仍会参与合并。若希望原样查阅恢复点，先用空白设备或新的 `RIME_HOME` 目录检查，再决定是否合并其它设备。

## 从 Reign 0.4 升级

只用本地阅读的设备无需迁移。旧同步实例须由管理员安排停机，旧 v2 服务包无法在 v3 宿主运行。

1. 停止旧宿主和所有服务，保留旧镜像、完整旧卷（包括 WAL、`managed/`）、原 `issuer`、发布公钥和配置。按 [Reign 离线迁移手册](https://github.com/R-Open-Source/Reign/blob/v0.5.1-pre.2/docs/recovery.md#从-sqlite-离线迁移)在只读副本上运行 `migrate-sqlite.py`。
2. 用原 `issuer` 和发布者，在新的空 PostgreSQL 数据库与 S3 环境先执行 `reign import-legacy`，不要先运行 `init`。启动后在服务中心安装 Rime 0.3 的 v3 签名包。迁移会检查书库、原件分块、阅读位置、书签、笔记、最近删除和续传偏移。出现不认识的表或缺少原件时，保留导出数据并排查，勿手动改业务表。
3. 核对账号与书目。旧授权已失效，读者在新版 Online 中重新验证指纹、登录并开启同步。确认进度、批注、最近删除和原件完整后再处理旧卷。若要退回，先停新环境并保留新写入，再用原生产快照及旧版整体恢复。

## 旧书库

0.1.x 使用独立 HTTP 服务和共享令牌。0.2 不再解析 `sync.json` 或使用 `RIME_SERVER`、`RIME_TOKEN`、`RREAD_SERVER`、`RREAD_TOKEN`。也不会自动读取旧数据库或把旧资料传入某个账号。0.1.x 的[历史部署说明](https://github.com/R-Open-Source/Rime/blob/v0.1.5-preview.2/README.md#自托管同步)可用于备份和取回原件。

没有使用旧同步的本地图书可直接从 Online 开启同步。已有旧服务绑定或绑定另一账号的书库会拒绝跨空间上传，原书和阅读记录仍可在原目录打开。若要另建书库，先妥善备份旧数据，在桌面使用独立的 `RIME_HOME` 目录，登录目标账号后只导入希望同步的原件。此方式不会迁移旧服务上的书签和批注，请保留旧数据。不要直接编辑绑定记录。

## 可重复验证

需要 Python 3.11 以上、Rust、Docker、带 Zstandard 支持的 PostgreSQL 17 或 18 工具和支持 AWS SigV4 的 curl。以普通用户运行。脚本在临时目录启动独立 PostgreSQL 集群，并创建仅监听本机、用内存卷的 RustFS 容器。不要传入生产凭据。

~~~sh
# 指向单独检出的 Reign v0.5.1-pre.2 或 v0.5.1-pre.1 源码树
export REIGN_SOURCE="$PWD/../Reign"
cargo build --locked --manifest-path "$REIGN_SOURCE/Cargo.toml" -p reign -p reign-package -p reign-portal --bins
cargo build --locked -p rime-server
cargo test --locked -p rime-server
./scripts/reign-lab.sh
RIME_TEST_TCP=1 ./scripts/reign-lab.sh
~~~

如在 Python 环境安装 Pillow 和 zxing-cpp，可设置 `REIGN_DECODE_QR=1`，对管理员页面生成的两种二维码逐一解码并核对。默认也会检查配对、在线目录、链接、设备隔离和授权撤销。

升级演练使用 [旧版测试脚本](../scripts/test-reign-migration.py)。将 `RIME_OLD_REIGN` 指向 Reign v0.4.0-pre.1 源码，`RIME_OLD_SERVER` 指向 Rime v0.2.0-preview.1 的 `server` 目录，`RIME_OLD_BIN` 指向这两个版本构建出的 `reign`、`reign-pack`、`reign-portal` 和 `rime-server` 所在目录。执行 `./scripts/reign-lab.sh scripts/test-reign-migration.py`，全程使用生成的测试账号与书籍。

也可指定 `RIME_TEST_PACKAGE` 为与测试宿主架构相同的签名包绝对路径，同目录须有 `publisher.pub`。这会使用发布制品走安装、双账号传输、配置、审计、备份和恢复测试，不生成临时升级版本。宿主与 Portal 二进制目录可由 `REIGN_BIN` 覆盖。

[操作定义及错误处理](reign-api.md) · [Linux 双架构联调](../.github/workflows/sync.yml) · [本机签名步骤](preview.md)
