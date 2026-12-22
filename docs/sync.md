# 自托管同步 v1

首版以一个部署对应一个私人书库。所有设备持有同一个访问令牌，读取和写入权限相同。客户端只向配置的服务器发起请求，设备不直接连接 PostgreSQL。私密的连接 JSON 应仅允许本人读取，不能放进仓库。切换服务器请另建本机数据目录。

## 接口

健康检查为 GET /health。其余接口均要求 Authorization Bearer 令牌。

| 方法 | 路径 | 语义 |
| --- | --- | --- |
| GET | /v1/books?after=0 | 返回服务实例 ID 和不超过 50 本变更过的书。按 cursor 升序拉取 |
| POST | /v1/books | 注册 SHA-256、标题、格式、原始字节数和分段数，返回已收偏移及是否完成 |
| PUT / GET | /v1/books/{id}/blocks/{n} | 从零开始编号，x-codec 标明 identity 或 zstd，x-sha256 对应未压缩字节 |
| PUT | /v1/books/{id}/progress | 提交设备序号、操作 ID、基准修订、段或页及 UTF-16 偏移。冲突返回 HTTP 409 |
| PUT / GET | /v1/books/{id}/marks | 同步具有独立 ID 的书签，删除使用不可逆的标记，再次添加会用新 ID |

## 恢复原则

从已校验原件计算内容标识。重复导入相同内容会复用同一本书。启动时先确认服务身份。客户端上传分块被中断时重新登记，服务端丢弃未完成的尾块。下载先写私有临时文件，长度和摘要均匹配后才可进入书架。服务只应运行一个写入原件目录的实例。

书籍、位置和书签由 PostgreSQL 短事务串行分配书库游标。设备在本地 SQLite 原子保存续读点和待上传状态，在网络请求前冻结本次操作。响应丢失可以使用同一操作 ID 重试。冲突时保留本机位置和远端候选，避免依赖设备时钟。请在更新或迁移之前一起备份 PostgreSQL 和 RREAD_DATA 原件目录，恢复后核对书库 ID 和原件摘要。

## 网络测试

先用一个全新临时数据库和独立原件目录启动服务，确保无人使用该书库。客户端测试读取 RREAD_TEST_SERVER 和 RREAD_TEST_TOKEN 两个环境变量。测试会写入合成小说、进度和书签，请勿使用个人书库。

~~~sh
RREAD_TEST_SERVER=http://127.0.0.1:8686 RREAD_TEST_TOKEN="$RREAD_TOKEN" \
  cargo test --locked -p rread-core --test sync -- --ignored --nocapture
~~~

预期包括拒绝错误摘要、从第一个块之后续传、书签删除、回读冲突在进程重开后仍保留，以及重复同步没有原件传输。
