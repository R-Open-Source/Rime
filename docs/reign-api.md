# Rime 与 Reign 的同步接口

[服务清单](../server/service.toml)使用 Reign 原生服务规范 v3。Route 线协议和 Rime 的 API 主版本都为 1。以下是 Online 客户端与受管服务之间的约定，数据结构见 [rime-protocol](../crates/protocol/src/lib.rs) 和 [Route 消息](../crates/protocol/src/reign.rs)。

## 登录与授权

[客户端清单](../server/clients.toml)为 `rime-desktop`、`rime-ios`、`rime-android`、`rime-pico` 分别开启 `native_login`。四端均使用 [Route 原生登录](https://github.com/R-Open-Source/Reign/blob/v0.5.1-pre.1/docs/native-login.md)。扫码与粘贴共用 SDK 的 `ConnectionLink`，通用码展开为直连目标，设备专属码转换成格式 1 的配对文件，均需确认目标与指纹。裸地址直连需要独立提供并校验根指纹。设备配对用设备私钥打开邀请，固定配对指纹和永久 ID。在线目录下每次新建连接会校验并持久化版本，拒绝回退、同版本冲突及绕过目录的地址替换。

获取授权页时请求 `profile rime:read rime:write`，仅在勾选保持登录时额外请求 `offline_access`。确认与取消都会消耗当前登录请求。通过 `core/1` 的 `identity.get`、`services.list` 和 `spaces.list` 核对签发者、可用服务、操作及个人空间。只登录不传书。续期由单个任务完成。遇到响应不明确的刷新不得复用旧凭据。

业务请求发给 `rime/1`，模式为 `unary`，保护为 `transport`，最长 60 秒。Reign 网关将本次身份和唯一操作权限放入服务上下文。服务端核对应用、客户端、操作、权限、版本、编码及保护级别。隔离键为 `SHA-256(JSON([issuer, sub, space_id]))`，使用无空白 UTF-8 编码和小写十六进制。账号、命名空间、权限和服务端文件路径不能由业务请求指定。

## 操作

大小单位是字节，列中前一个数是请求上限，后一个是响应上限。读权限对应 `rime:read`，写权限对应 `rime:write`。除了两个 `block` 操作采用字节载荷，其他操作均为 JSON。所有 ID、位置、文件长度都要经过接收端验证。

| 操作 | 权限 | 请求 | 响应 | 请求 / 响应上限 |
| --- | --- | --- | --- | --- |
| `catalog.list` | 读 | 非负整数，首轮 `0`，其后为最后一条 `cursor` | `Catalog` | 512 / 524288 |
| `book.begin` | 写 | `Meta` | `Upload` | 8192 / 512 |
| `block.get` | 读 | `Block` 的 JSON 字节 | 头部、换行与数据 | 512 / 1052672 |
| `block.put` | 写 | 头部、换行与数据 | `Upload` 的 JSON 字节 | 1052672 / 512 |
| `shelf.edit` | 写 | `Change<ShelfEdit>` | `{shelf, conflict}` | 8192 / 8192 |
| `progress.put` | 写 | `Change<Progress>` | `{head, conflict}` | 2048 / 1024 |
| `marks.list` | 读 | `Change<String>` | `Mark[]` | 512 / 262144 |
| `marks.put` | 写 | `Change<Mark[]>` | `null` | 262144 / 128 |
| `notes.list` | 读 | `Change<String>` | `Annotation[]` | 512 / 1572864 |
| `notes.put` | 写 | `Change<Annotation[]>` | `null` | 1572864 / 128 |

### 目录和原件

- `Meta` 为 `{id, title, format, bytes, parts}`。`id` 是原件完整 SHA-256 的 64 位小写十六进制。格式为 `txt`、`epub`、`cbz` 或 `zip`。原件为 1 字节至 16 GiB，受管理员设置进一步限制。`parts` 是 1 至 200000 个文本分段或漫画页。
- `Catalog` 为 `{server, snapshot, shelf_edits, annotations, items}`。`server` 是稳定的书库 UUID，`snapshot` 是备份恢复后更新的 UUID。客户端先用 `9223372036854775807` 获取不带条目的元数据，核对绑定和快照。每个 `items` 元素为 `{meta, head, shelf, ready, cursor}`。按个人空间内的递增游标读最新状态，每次最多 50 本。被移除的书仍有目录项，下载标记为假。
- `Upload` 为 `{offset, ready}`。偏移以未压缩字节计。先登记原件，未完成时从已确认偏移续传。相同内容的完整原件无需再次上传。
- `Block` 为 `{book, number}`，序号从 0 起。数据包头为 `{block, codec, sha256}`，序列化成小于 4096 字节的单行 JSON，附一个 LF 和非空二进制。每块原始长度 1 MiB，末块按实际大小。校验值针对原始字节。
- 默认使用 `identity`。大于 8192 字节的 TXT 分块尝试 Zstandard 级别 3，结果最多为原始大小的 95% 时使用 `zstd`。EPUB 与漫画保持原字节。发送端和接收端均检查完整文件。反复提交同一块前先查询 `book.begin`，避免重复写入。

### 进度、书架和批注

`Change<T>` 为 `{book, value}`。`book` 是原件 ID，`value` 是各操作的负载。以下为进度请求的完整结构，示意 ID 仅用于说明格式。

~~~json
{
  "book": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
  "value": {
    "device": "d237e510-8a21-4d07-8661-a735aea5f056",
    "seq": 24,
    "op": "7b832780-c103-4f84-9470-a4926116be6c",
    "base": 8,
    "position": { "part": 3, "offset": 17 }
  }
}
~~~

`part` 和 `offset` 从 0 起。小说使用导入分段和段内 UTF-16 偏移，漫画使用页序号和零偏移。`head` 为 `{revision, position}`。`base` 为客户端最后确认的修订，`seq` 为单设备同一本书的递增正整数。Route 的 `idempotency_key` 必须等于 `op`。只有进度使用 `keyed` 重试。服务在同一事务内保存进度与 24 小时回执。同一操作收到不同内容时拒绝。设备序号与修订检查独立于回执，冲突时保留本机和远端位置，由读者选择。

`shelf` 含 `title`、`title_version`、`trashed` 和 `trash_version`。改名使用 `{"action":"rename","base":0,"title":"新名字"}`，移入最近删除使用 `{"action":"trash","base":0,"trashed":true}`，恢复时将删除标志设为 `false`。基础版本分别取对应字段。书名最长 250 个字符。冲突时返回当前书架值，客户端显示提示。

书签和笔记按 UUID 字符串升序分页。首次查询的 `value` 是空字符串，下一页用上一页末尾的记录 ID。写入每批 1 至 50 条，任一条无效则整批回滚。`Mark` 为 `{id, position, label, deleted}`，标签最长 512 字节。`Annotation` 为 `{id, range, underline, note, deleted}`，`range` 有 `start` 和不包含的 `end`，仅支持小说，笔记最长 4096 字节。编辑创建新 ID，同时移除旧 ID。删除标记保留，旧设备重发不会让已删除 ID 复活。

## 异常与验收

读操作标记为 `safe`。除进度外的写操作均标记为 `never`，不在传输层盲目重放。断线、超时或审计回执丢失时，写入可能已经提交。客户端保留本地变更，下一次使用上传偏移、操作 ID、版本或记录 ID 核对。进度和书架的普通业务冲突用 `conflict` 返回，区别于错误参数、权限拒绝、找不到原件、超限、服务繁忙或同一操作键的内容冲突。

[服务单元测试](../server/src/tests.rs)检查清单一致性、越权、配额、升级、降级、损坏输入和事务回滚。[端到端用例](../crates/core/src/reign/integration.rs)与[宿主测试](../scripts/test-reign.py)使用两个账号、四个平台 ID、两个传输模式及测试原件，验证传输、恢复、权限撤销、审计与日志。运行方法见[同步部署](sync.md#可重复验证)。
