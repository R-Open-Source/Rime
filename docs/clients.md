# 本地构建与试读

## 桌面

安装稳定版 Rust、C/C++ 编译工具链及对应平台的原生依赖。Windows 使用 MSVC 工具链，Linux 的系统依赖和 X11 无头启动测试见[桌面验证任务](../.github/workflows/desktop.yml)。从仓库根目录执行

~~~sh
cargo build --locked --release -p rime --no-default-features  # Offline
cargo build --locked --release -p rime --features online      # Online
~~~

两个命令写入同一个输出路径。先复制需要保留的上一版再切换，或使用不同 `CARGO_TARGET_DIR`。可执行文件加 `--edition` 显示当前版本类型。Offline 排除 Reign 和 Route，Online 通过锁定的 Reign SDK 拉取官方运行库，参考[版本与校验](https://github.com/R-Open-Source/Reign/blob/v0.5.1-pre.1/docs/route-sdk.md)。

macOS 需可用的 Swift 编译器和 macOS SDK。使用 `RIME_EDITION=online ./scripts/macos.sh` 或 `RIME_EDITION=offline ./scripts/macos.sh`，它会生成临时签名的应用。Linux 和 Windows 可执行文件分别为 `target/release/rime` 和 `target/release/rime.exe`。命令行可接受多个文件路径，也可以直接在应用中导入。

在支持 GPUI 离屏渲染的 Mac 上，下面的命令会使用临时样书库生成空书架、书架、阅读页和滚动过程的预览，同时检查「⋯」菜单、右键、中文输入、重命名、撤销、恢复、分栏渐变、鼠标滚轮、触控板、独立目录、跨章往返及书签续读。

- 1444 × 760 窗口用 15 像素字号和 1.5 倍行距复现宽屏排版，检查正文宽度、行尾拖选复制、停靠目录、手动留白和恢复自动。测试会在阅读中反复缩放窗口，核对选区及正文位置。
- 720 像素宽的窗口从样书生成临时 EPUB，验证跨行拖选、复制、批注的增删改、中文输入和换行、书内查找、字号重排、专注阅读和目录恢复。
- 320 × 360 窗口还会检查章节小字与各个底栏按钮、拖动进度的预览与取消、日夜模式、抽屉和排版面板。

剪贴板测试使用 GPUI 的测试平台。macOS 和 Linux 的离屏测试还会检查标题栏拖动区域是否避开搜索框、导入和阅读按钮。测试还验证了软件更新入口、面板遮罩、下载开关和窄窗口键盘操作。验证窗口实际移动时，需在桌面上拖动书架顶栏、阅读页书名和专注模式的顶部留白。不会连接个人同步服务。测试依赖通过可选特性引入，常规构建不需要它们。

~~~sh
cargo run --locked -p rime --features visual-tests -- --check-appearance target/previews
~~~

## Android 与 PICO Space Pro

两个独立应用共用 Rust 数据层、Kotlin 状态管理和排版代码。Android 手机用 Compose，PICO 使用 Spatial UI 的原生组件。编译手机端无需安装 PICO SDK。两个 Gradle 工程共用 `apps/psp/gradlew` 启动器，使用 `-p` 选择对应工程。

在 macOS 或 Linux 安装 JDK 17、Android SDK 35、Build Tools 35 和 NDK 29.0.14206865，设置 `ANDROID_HOME`。其他 NDK 路径可设 `ANDROID_NDK_HOME`。当前生成 arm64-v8a 设备包。

如 Android Studio 与 Gradle 需要不同的 Java 版本，指定 `RIME_GRADLE_JAVA_HOME` 即可只修改本项目的构建进程。在 macOS 上，默认 Java 版本不匹配时，脚本也会自动查找 Homebrew 的 OpenJDK 17。

~~~sh
rustup target add aarch64-linux-android
./scripts/android.sh android
~~~

如已配置 PICO Spatial SDK 6.3 开发环境，可另行执行

~~~sh
./scripts/android.sh psp
pico-cli doctor --project "$PWD/apps/psp" --workspace-root "$PWD" --agent-tool codex
pico-cli emulator list
~~~

应用依赖 PICO Spatial BOM 6.3.4。默认使用共享空间中的 1120 × 760 dp 窗口。“沉浸阅读”会为原窗口打开独立的 Full Space Stage，退出时销毁该背景。书籍、书签、目录和阅读位置由原窗口管理。空间环境使用同一张程序生成的渐变纹理作为天空和环境光源，无需摄像头权限。

每个工程一次生成两份调试 APK。以 Android 为例，输出为 `apps/android/app/build/outputs/apk/online/debug/app-online-debug.apk` 和 `apps/android/app/build/outputs/apk/offline/debug/app-offline-debug.apk`。同一平台两个版本共用应用标识，覆盖安装可以保留本机数据。应用签名必须匹配。仓库不包含 PICO SDK、模拟器映像、个人凭据和发布私钥。

在只连接专用空白 Android 测试设备的环境中，可执行下列命令验证本机阅读、长按菜单、重命名、最近删除、撤销、界面重建和账号入口。该测试会重置测试应用数据。使用 x86_64 模拟器时先添加 `x86_64-linux-android` Rust 目标，生成绑定和运行 Gradle 前均设 `RIME_ANDROID_TEST_ABI=x86_64`。自动化环境见[Android 验证](../.github/workflows/android.yml)。

~~~sh
./scripts/gradle.sh android :app:connectedOfflineDebugAndroidTest :app:connectedOnlineDebugAndroidTest
./scripts/gradle.sh psp :app:testOnlineDebugUnitTest :app:testOfflineDebugUnitTest
~~~

[Android 验证任务](../.github/workflows/android.yml)还会在同一个临时模拟器上按 Online → Offline → Online 顺序覆盖安装。首次安装时导入测试文稿、改名、读至第三章、添加书签并执行删除和恢复。随后两次安装均不重新导入，检查原件标识、书名、章节、书签、账号入口及软件更新面板。测试界面截图保存在任务的 `Android-editions` 产物中，保留 3 天。

## iPhone 和 iPad

工程支持 iOS 17 及以上，需要完整的 Xcode 和 iOS SDK。真机使用 ARM64。模拟器按主机架构生成静态库，Intel Mac 请把下方的 `aarch64-apple-ios-sim` 换成 `x86_64-apple-ios`。

~~~sh
rustup target add aarch64-apple-ios-sim aarch64-apple-ios
export RIME_EDITION=online
./scripts/ios.sh
open apps/ios/Rime.xcodeproj
~~~

切换到 Offline 时设 `export RIME_EDITION=offline` 并重新执行 `./scripts/ios.sh`。归档和模拟器脚本会按环境加入 `RIME_OFFLINE` 编译条件。在 Xcode 中手动构建 Offline 时也要在当前配置的 Active Compilation Conditions 中加入该条件，切回 Online 时移除并重新生成绑定。

选择 `Rime` scheme 和模拟器即可运行。真机运行时在 Xcode 中选择自己的开发团队并使用可用的 Bundle ID。无签名构建与界面回归可参考 [iOS 验证任务](../.github/workflows/ios.yml)。修改 Rust 移动接口后重新执行相应的构建脚本。自动生成的 Swift、Kotlin、头文件和本地库均在 `apps/generated` 下。

## 连接同一书库

先按[部署文档](sync.md)准备 Reign 0.5.1-pre.1、签名服务包和可核对指纹的 Route 入口。Online 版桌面点「登录 Reign」，Android 和 PSP 点「登录」，iOS 点云朵。用同一账号完成授权后，逐台开启书库同步。保持登录选项默认关闭。手机可扫描通用码和设备专属码，桌面与 PICO 可粘贴完整链接。手机相机不可用时可改用粘贴。两个版本都可不登录直接导入文件阅读。

读书时只推送当前书的阅读进度、书签和标记，避免其他设备的进度突然改变当前页面。返回书架时同步所有变更。已连接的应用从后台回到书架时也会刷新，正在编辑书名或阅读时不会切换当前内容。断网时先记到本地，下次连接后再重试。界面主题、字号和适宽模式属于设备设置，不计入书库同步。
