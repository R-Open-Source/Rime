# iOS 上架准备

Rime 是个人文件阅读器。用户在「文件」中选择自己的文稿，可离线阅读。应用没有书店、公共书库、订阅、书源搜索、分享广场和在线内容目录。Online 可在用户主动登录 Reign 并开启同步后，双向传输原件和阅读记录。Offline 不含账号与同步功能。商店提交前应选择一种发行配置，使用同一次构建的截图、隐私说明和审核材料。

## 验证构建

当前应用标识为 `io.github.ayasukaran.rread`，支持 iPhone 和 iPad，最低 iOS 17。提交前需在开发团队中确认此标识可用。应用记录、签名和后续版本使用相同标识，构建号递增。

使用带 iOS 26 或更新 SDK 的完整 Xcode，并在仓库根目录执行下列命令。[Apple 构建要求](https://developer.apple.com/support/upcoming-requirements/)

~~~sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
export RIME_EDITION=online  # 验证 Offline 时设为 offline
./scripts/ios.sh
mkdir -p dist
./scripts/ios-archive.sh "$PWD/dist/Rime-check.xcarchive"
~~~

无签名归档仅供检查。脚本验证 ARM64、标识符、启动图标、隐私清单、装饰图片、网络说明和应用内没有测试文稿。每次选一个新的归档路径。

[手动验证任务](../.github/workflows/ios.yml)使用两个独立模拟器。测试程序导入三份原创测试文稿，再进入章节、添加书签、退出重开并安装下一构建。核对数据库、正文位置、书签和所有原件的 SHA-256。文稿由测试目标提供。上架截图来自阅读器的真实界面。

如果 XCTest 在任何用例开始前因系统辅助功能初始化超时而失败，任务将保留首次错误日志，重启同一台临时模拟器并再尝试一次。用例开始后的超时、断言、编译或数据检查失败都会直接报错。

模拟器默认选择机器上最新的可用 iOS。兼容性复测可选 `macos-15-intel` 和 `simulator_runtime=18`。设备归档仍用 iOS 26 SDK。指定的模拟器缺失时任务会报错，避免悄悄切换到其他系统。

界面测试关闭系统自动录屏，仅使用测试用例主动生成的三张截图。两个版本的截图产物分别为 `Rime-screens-online` 和 `Rime-screens-offline`，每份分为 iphone 和 ipad 两个目录，均含 shelf、reading、contents 三张 JPEG。按[截图规格](https://developer.apple.com/help/app-store-connect/reference/app-information/screenshot-specifications/)复核截图与提交版本一致，无私人文件、网址或测试状态提示。不得暗示图中的文稿会随应用提供。

## 正式签名与提交前检查

- [ ] 加入 [Apple Developer Program](https://developer.apple.com/programs/enroll/) 或取得已有团队的授权。由账户持有人完成身份核验和协议确认。
- [ ] 在开发者后台注册或核实应用标识，在 App Store Connect 建立应用记录。确认名称可用，按真实功能填写类别和年龄分级。确认署名、支持联系方式、发行地区和定价。
- [ ] 在代码权利人和依赖许可允许的范围内分发。当前仓库为 [AGPL-3.0-only](../LICENSE)。正式提交前复核所有贡献、依赖、图标和测试文稿的分发权，核对商店条款、最终用户许可与开源义务，必要时取得额外授权。参见 [Apple 用户许可设置](https://developer.apple.com/help/app-store-connect/manage-app-information/provide-a-custom-license-agreement/)。
- [ ] 在实际网络环境核对[隐私标签](https://developer.apple.com/app-store/app-privacy-details/)、[隐私政策](privacy.md)和[清单](../apps/ios/Rime/PrivacyInfo.xcprivacy)。当前维护者不经营同步服务，无广告、分析 SDK 或跟踪。若运营或委托运营同步端、代理、诊断服务，需重评数据收集、保留和删除范围。
- [ ] 检查 Xcode 生成的隐私报告，包括 Rust 静态库。清单目前说明本机偏好、应用目录和用户选中的文件元数据、导入时的空间检查、超时与计时用途。按最终依赖逐项核实[所需理由](https://developer.apple.com/documentation/bundleresources/app-privacy-configuration/nsprivacyaccessedapitypes/nsprivacyaccessedapitypereasons)。
- [ ] 依据[出口合规说明](https://developer.apple.com/help/app-store-connect/manage-app-information/overview-of-export-compliance/)完成问卷。Online 使用 Route 原生授权和 TLS，并支持设备配对，项目没有预填豁免结论。
- [ ] [支持页面](support.md)目前指向公开问题跟踪器。上架前添加获授权公开的实际支持联系方式，核对[支持网址和联系资料要求](https://developer.apple.com/help/app-store-connect/reference/app-information/platform-version-information/)。勿直接使用内部邮箱、签名账户或私人电话。
- [ ] 核对 Online 的相机用途说明和真机扫码，在支持的设备上分别扫描管理员通用码与设备专属码。检查拒绝权限或取消扫描后仍能粘贴、返回及离线读书。Offline 的归档中不得包含相机用途说明。
- [ ] Online 使用独立空白书库、审核专用 Reign 账号和审核设备上确实可用的账号入口。请在外部真机上完成授权与双向同步预演。Offline 移除同步说明及测试账号。仅经审核专用渠道提供。不得提交个人书库、真实同步凭据或私人书名。审核完成后撤销该凭据。
- [ ] 用真机验证首次启动、导入、横竖屏、弱网、拒绝局域网权限、隐私入口、离线阅读、同步冲突、低磁盘空间和升级保留。确认外部链接可打开。参照 [App Review 指南](https://developer.apple.com/cn/app-store/review/guidelines/) 完成核对。

有完整 Xcode、授权团队和已配置的证书后，可在本机设置 `RIME_SIGNING_TEAM` 及新的 `RIME_BUILD_NUMBER`，再运行归档脚本并选择新的路径。脚本不创建证书、下载描述文件、上传归档或提交审核。通过 Xcode Organizer 验证归档后，由获授权的发布人选择 TestFlight 或 App Store 分发。

## 地区与分类

App Store 的可下载范围依据[购买账户设置的国家或地区](https://developer.apple.com/cn/help/app-store-connect/manage-your-apps-availability/manage-availability-for-your-app-on-the-app-store/)。请按实际用户群和支持能力选择，默认不替维护者指定地区。香港区商店元数据支持繁体中文和英式英语，新加坡区支持英式英语和简体中文，美国区可以提供美式英语和中文。[商店本地化列表](https://developer.apple.com/help/app-store-connect/reference/app-information/app-store-localizations/)

中国大陆的[商店合规说明](https://developer.apple.com/cn/help/app-store-connect/reference/app-information/app-and-compliance-information/)对图书和报刊杂志 App 列有出版许可要求。是否涵盖仅处理个人文件、按需访问自托管书库的工具，应按实际功能向 Apple 确认。[《网络出版服务管理规定》第二条](https://www.nppa.gov.cn/xxgk/fdzdgknr/zcfg_210/bmgz_213/202112/P020221115748304315015.pdf)描述了向公众提供网络出版物的活动。[工信部 APP 备案通知](https://www.miit.gov.cn/zwgk/zcwj/wjfb/tz/art/2023/art_920db564162e4312916a01bed6540ad8.html)针对在境内从事互联网信息服务的 APP 主办者。两者适用条件分别核实。准备在中国大陆分发前，向主管部门确认实际服务与备案范围。请勿通过改分类、隐藏联网功能或更改名称规避材料审查。

### 可供咨询 Apple 的问题草稿

> Rime 由用户通过系统文件选择器导入自己持有的 TXT、EPUB、CBZ 或图片 ZIP 文件。安装包没有内置图书，也没有公共内容目录、书店、下载源或公开分享功能。无需登录即可在设备上使用。用户可选择自己的私人服务器，主动登录并开启后通过加密的 Route 连接同步个人书库原件、阅读进度和书签。开发者不托管该服务。请问在中国大陆分发时，这类个人文件阅读工具会被列为需要提交网络出版服务许可证的图书 App 吗？在 App Store Connect 中需要提供哪些证明文件？

## 供填写的资料

- 隐私政策使用 [docs/privacy.md](https://github.com/R-Open-Source/Rime/blob/main/docs/privacy.md)。
- 支持网址候选为 [docs/support.md](https://github.com/R-Open-Source/Rime/blob/main/docs/support.md)，公开联系方式待确认。
- [简体中文文案](store/zh-Hans.md) · [繁體中文文案](store/zh-Hant.md) · [English copy](store/en.md) · [审核备注](store/review.md)

三个版本是商店文案草稿。应用内的界面语言以实测版本为准。审核联系资料、隐私和出口声明、版权以及供应范围须由发布人最终确认。
