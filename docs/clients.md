# 本地构建与试读

## 桌面

安装稳定版 Rust、C/C++ 编译工具链及对应平台的原生依赖。Windows 使用 MSVC 工具链，Linux 的系统依赖和 X11 无头启动测试见[桌面验证任务](../.github/workflows/desktop.yml)。从仓库根目录执行

~~~sh
cargo build --locked --release -p rime
~~~

macOS 需可用的 Swift 编译器和 macOS SDK。可以改用 `./scripts/macos.sh`，它会生成临时签名的应用。Linux 和 Windows 可执行文件分别为 `target/release/rime` 和 `target/release/rime.exe`。命令行可接受多个文件路径，也可以直接在应用中导入。

在支持 GPUI 离屏渲染的 Mac 上，下面的命令会使用临时样书库生成空书架、书架、阅读页和滚动过程的预览，同时检查「⋯」菜单、右键、中文输入、重命名、撤销、恢复、分栏渐变、鼠标滚轮、触控板、独立目录、跨章往返及书签续读。窄窗口测试会从样书生成临时 EPUB，验证跨行拖选、复制、批注的增删改、中文输入和换行、书内查找、字号重排、专注阅读和目录恢复。320 × 360 窗口还会检查双行底栏、拖动进度的预览与取消、日夜模式、抽屉和排版面板。剪贴板测试使用 GPUI 的测试平台。macOS 和 Linux 的离屏测试还会检查标题栏拖动区域是否避开搜索框、导入和阅读按钮。测试还验证了软件更新入口、面板遮罩、下载开关和窄窗口键盘操作。验证窗口实际移动时，需在桌面上拖动书架顶栏、阅读页书名和专注模式的顶部留白。不会连接个人同步服务。测试依赖通过可选特性引入，常规构建不需要它们。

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

安装包输出到 `apps/<android 或 psp>/app/build/outputs/apk/debug/app-debug.apk`。这是开发构建。仓库不包含 PICO SDK、模拟器映像、个人凭据和发布签名。

在只连接专用空白 Android 测试设备的环境中，可用以下命令验证导入测试文稿、翻页、书签、长按菜单、提取书名、删除确认、撤销和界面重建后恢复。已登录的个人设备不要用于这个测试。可选的网络测试要求设备私有缓存中有单独的 `integration.json`，并预先在专用测试服务导入《末班渡船》和名为 `test` 的漫画。缺少配置时自动跳过。

~~~sh
./scripts/gradle.sh android :app:connectedDebugAndroidTest
./scripts/gradle.sh psp :app:testDebugUnitTest
~~~

## iPhone 和 iPad

工程支持 iOS 17 及以上，需要完整的 Xcode 和 iOS SDK。真机使用 ARM64。模拟器按主机架构生成静态库，Intel Mac 请把下方的 `aarch64-apple-ios-sim` 换成 `x86_64-apple-ios`。

~~~sh
rustup target add aarch64-apple-ios-sim aarch64-apple-ios
./scripts/ios.sh
open apps/ios/Rime.xcodeproj
~~~

选择 `Rime` scheme 和模拟器即可运行。真机运行时在 Xcode 中选择自己的开发团队并使用可用的 Bundle ID。无签名构建与界面回归可参考 [iOS 验证任务](../.github/workflows/ios.yml)。修改 Rust 移动接口后重新执行相应的构建脚本。自动生成的 Swift、Kotlin、头文件和本地库均在 `apps/generated` 下。

## 连接同一书库

桌面点击侧栏底部的连接按钮，手机和 PSP 点击“同步”，iOS 点击云朵图标。选择[私密连接文件](../README.md#自托管同步)，核对服务器后确认。原件、书名、书签、划线、批注、进度和书籍删除或恢复状态都将同步到该实例，切勿将配置提交到仓库或发到公开讨论区。

读书时只推送当前书的阅读进度、书签和标记，避免其他设备的进度突然改变当前页面。返回书架时同步所有变更。已连接的应用从后台回到书架时也会刷新，正在编辑书名或阅读时不会切换当前内容。断网时先记到本地，下次连接后再重试。界面主题、字号和适宽模式属于设备设置，不计入书库同步。
