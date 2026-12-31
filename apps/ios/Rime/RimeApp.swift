import SwiftUI
import UniformTypeIdentifiers
#if !RIME_OFFLINE
import AVFoundation
import VisionKit
#endif

@main
struct ReaderApp: App {
    @StateObject private var store = BookStore()
    @AppStorage("night") private var night = false

    var body: some Scene {
        WindowGroup {
            RootView(store: store, night: $night)
                .preferredColorScheme(night ? .dark : .light)
        }
    }
}

private struct RootView: View {
    @ObservedObject var store: BookStore
    @Binding var night: Bool
    @State private var choosing = false
    @State private var panel = false
    @State private var about = false

    private var background: Color {
        if store.reading == nil { return night ? Color(rgb: 0x1C1E25) : Color(rgb: 0xFCFDFF) }
        return night ? Color(rgb: 0x1D2025) : Color(rgb: 0xFBFAF7)
    }

    var body: some View {
        ZStack(alignment: .top) {
            background.ignoresSafeArea()
            LinearGradient(
                colors: night ? [Color(rgb: 0x1B2A42), Color(rgb: 0x292137), background]
                              : [Color(rgb: 0xDCEAFB), Color(rgb: 0xEBE5F9), background],
                startPoint: .leading, endPoint: .trailing
            )
            .mask(LinearGradient(colors: [.black, .clear], startPoint: .top, endPoint: .bottom))
            .frame(height: 300).ignoresSafeArea()
            VStack(spacing: 12) {
                toolbar.padding(.horizontal, 18).padding(.top, 8)
                if !store.notice.isEmpty {
                    HStack {
                        Text(store.notice).font(.callout).foregroundStyle(.secondary)
                        Spacer()
                        if let book = store.recentlyRemoved {
                            Button("撤销") { store.setTrashed(book, false) }
                                .accessibilityIdentifier("undo-trash")
                        }
                        Button("关闭") { store.notice = ""; store.recentlyRemoved = nil }
                    }
                    .padding(.horizontal, 20)
                }
                if let reading = store.reading {
                    ReadingView(store: store, reading: reading)
                } else {
                    Bookshelf(store: store) { choosing = true }
                }
            }
            if store.busy { ProgressView().accessibilityLabel("正在载入") }
        }
        .tint(night ? Color(rgb: 0xB7C7FF) : Color(rgb: 0x3456BB))
        .fileImporter(isPresented: $choosing, allowedContentTypes: [.data]) { result in
            switch result {
            case .success(let url): store.choose(url)
            case .failure(let error): store.notice = error.localizedDescription
            }
        }
        #if !RIME_OFFLINE
        .sheet(isPresented: $store.accountSheet, onDismiss: store.cancelLogin) {
            AccountSheet(store: store)
        }
        #endif
        .sheet(isPresented: $about) { AboutReader() }
        .sheet(isPresented: $panel) {
            if let reading = store.reading { contents(reading) }
        }
    }

    private var toolbar: some View {
        HStack(spacing: 14) {
            if let reading = store.reading {
                Button { store.home() } label: { Label("书架", systemImage: "chevron.left") }
                    .labelStyle(.iconOnly).accessibilityIdentifier("shelf")
                Text(reading.book.title).font(.headline).lineLimit(1)
                Spacer(minLength: 4)
                Button { panel = true } label: { Label("目录", systemImage: "list.bullet") }
                    .labelStyle(.iconOnly).accessibilityIdentifier("contents")
                Button { store.mark() } label: {
                    Label(reading.marked ? "移除书签" : "添加书签",
                          systemImage: reading.marked ? "bookmark.fill" : "bookmark")
                }.labelStyle(.iconOnly).accessibilityIdentifier(reading.marked ? "unmark" : "mark")
            } else {
                Text("我的书架").font(.title2.bold()).lineLimit(1)
                Spacer(minLength: 4)
                Button { about = true } label: {
                    Label("帮助与隐私", systemImage: "info.circle")
                }.labelStyle(.iconOnly).accessibilityIdentifier("about")
                #if !RIME_OFFLINE
                Button { store.accountSheet = true } label: {
                    Label("Reign 账号与同步", systemImage: store.connected ? "icloud.fill" : "icloud")
                }.labelStyle(.iconOnly).accessibilityIdentifier("connect").disabled(store.savingAccount)
                #endif
            }
            Button { night.toggle() } label: {
                Label(night ? "日间" : "夜间", systemImage: night ? "sun.max" : "moon")
            }.labelStyle(.iconOnly)
            if store.reading == nil {
                Button { choosing = true } label: {
                    Label("导入", systemImage: "plus")
                }.buttonStyle(.borderedProminent).labelStyle(.iconOnly).accessibilityIdentifier("import")
            }
        }.font(.title3).frame(minHeight: 48)
    }

    private func chapterLink(_ chapter: Chapter, _ book: Book, _ selected: UInt32?) -> some View {
        Button {
            panel = false
            store.open(book, at: chapter.position)
        } label: {
            HStack {
                Text(book.comic ? "第 \(chapter.id + 1) 页" : chapter.label)
                if chapter.id == selected { Image(systemName: "checkmark") }
            }
        }.accessibilityIdentifier("chapter-\(chapter.id)")
    }

    private func contents(_ reading: Reading) -> some View {
        let front = reading.chapters.prefix(while: \.front)
        let selected = reading.currentChapter
        return NavigationStack {
            List {
                Section("书签") {
                    if reading.marks.isEmpty { Text("暂无书签").foregroundStyle(.secondary) }
                    ForEach(reading.marks) { mark in
                        Button(mark.label) { panel = false; store.open(reading.book, at: mark.position) }
                    }
                }
                Section("目录") {
                    if !front.isEmpty {
                        DisclosureGroup("卷首") {
                            ForEach(front) { chapter in
                                chapterLink(chapter, reading.book, selected)
                            }
                        }
                    }
                    ForEach(reading.chapters.dropFirst(front.count)) { chapter in
                        chapterLink(chapter, reading.book, selected)
                    }
                }
            }
            .navigationTitle(reading.book.title)
            .toolbar { Button("完成") { panel = false } }
        }
    }
}

private struct AboutReader: View {
    @Environment(\.dismiss) private var dismiss
    private let project = "https://github.com/R-Open-Source/Rime"

    var body: some View {
        NavigationStack {
            List {
                Section("开始阅读") {
                    Text("点书架右上角的加号，从「文件」导入自己的 TXT、可重排 EPUB、CBZ 或图片 ZIP。Rime 不提供书源或公共书库。")
                    Text("点书籍旁的更多按钮或长按封面，可修改书名或删除。删除后可在「最近删除」中恢复。这些操作不改写导入时选择的文件。")
                    Text("阅读时左右滑动翻页。点目录跳转章节或书签，点书签图标保存或移除当前位置。")
                }
                Section("隐私与数据") {
                    Text("书籍、阅读进度和书签默认保存在本机。无广告、跟踪或第三方统计。系统备份由设备设置决定。")
                    #if !RIME_OFFLINE
                    Text("登录 Reign 和同步书库均为可选功能。开启同步后，书籍原件、书名、进度、书签、划线、批注和删除状态会与个人空间同步。")
                    Text("点云朵可暂停同步或退出登录。勾选保持登录后，授权保存在本机钥匙串。退出不会删除本机或个人空间的书籍。")
                    #endif
                    Link("完整隐私政策", destination: URL(string: "\(project)/blob/main/docs/privacy.md")!)
                }
                Section("关于 Rime") {
                    #if RIME_OFFLINE
                    LabeledContent("版本类型", value: "Offline")
                    #else
                    LabeledContent("版本类型", value: "Online")
                    #endif
                    LabeledContent("版本", value: Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "–")
                    Link("使用帮助与反馈", destination: URL(string: "\(project)/blob/main/docs/support.md")!)
                    Link("源代码与 AGPL-3.0 许可", destination: URL(string: project)!)
                }
            }
            .navigationTitle("帮助与隐私")
            .toolbar { Button("完成") { dismiss() }.accessibilityIdentifier("about-done") }
        }
    }
}

#if !RIME_OFFLINE
private struct AccountSheet: View {
    @ObservedObject var store: BookStore
    @State private var address = ""
    @State private var pin = ""
    @State private var fingerprint = ""
    @State private var remember = false
    @State private var tcpOnly = false
    @State private var probing = false
    @State private var username = ""
    @State private var password = ""
    @State private var device: ReignDevice?
    @State private var review: ReignLink?
    @State private var scanning = false
    private var hasLink: Bool { address.contains("#") }
    @State private var publicKey = ""
    @State private var pairedAddress = ""
    @State private var offer = ""
    @State private var importing = false
    @State private var confirmRemoval = false
    @State private var token = UUID()

    var body: some View {
        NavigationStack {
            Form {
                if let account = store.account {
                    Section("个人空间") {
                        Label(account.name(), systemImage: "person.crop.circle")
                        Text(account.address()).foregroundStyle(.secondary)
                    }
                    Section {
                        if account.renewable() {
                            Toggle("在这台设备保持登录", isOn: Binding(get: { store.remembered }, set: {
                                store.preferences(remember: $0, enable: store.connected)
                            })).disabled(store.syncing || store.savingAccount)
                        } else {
                            Text("临时登录。需要保持登录时，请重新登录并勾选。").font(.footnote)
                        }
                        Toggle("同步书库", isOn: Binding(get: { store.connected }, set: {
                            store.preferences(remember: store.remembered, enable: $0)
                        }))
                            .disabled(store.syncing || store.savingAccount)
                        if store.connected {
                            Button(store.syncing ? "正在同步…" : "立即同步") {
                                store.accountSheet = false
                                store.sync()
                            }.disabled(store.syncing || store.savingAccount)
                        }
                    } footer: {
                        Text("开启后会合并个人书库，上传和下载原书、进度、书签、划线和批注。改名、移入最近删除和恢复也会同步。")
                    }
                    Button("退出登录", role: .destructive) { store.logout() }.disabled(store.syncing || store.savingAccount)
                } else if store.authorizing || probing {
                    ProgressView("正在连接 Reign…")
                } else if let link = review {
                    Section(link.offer.isEmpty ? "核对服务器" : "核对设备入口") {
                        Text(link.address).textSelection(.enabled)
                        Text("链接中的 SHA-256 指纹").foregroundStyle(.secondary)
                        Text(link.fingerprint).font(.footnote.monospaced()).textSelection(.enabled)
                    }
                    Section {
                        Button("确认并查看授权") {
                            review = nil
                            store.beginLogin(address: link.address, pin: link.fingerprint,
                                remember: remember, tcpOnly: tcpOnly, device: device, offer: link.offer)
                        }
                        Button("返回") { review = nil }
                    } footer: {
                        Text("请确认这是管理员提供的链接，并独立核对指纹。确认后才会连接 Reign。")
                    }
                } else if let login = store.pending {
                    Section("授权给 \(login.app())") {
                        Text(login.address()).foregroundStyle(.secondary)
                        ForEach(login.permissions(), id: \.self) { permission in
                            Label(permission, systemImage: "checkmark.circle").font(.footnote)
                        }
                    }
                    Section {
                        TextField("账号", text: $username)
                            .textContentType(.username).textInputAutocapitalization(.never)
                            .autocorrectionDisabled().accessibilityIdentifier("reign-username")
                        SecureField("密码", text: $password).textContentType(.password)
                            .accessibilityIdentifier("reign-password")
                        Button("登录并授权") {
                            store.approveLogin(username: username, password: password)
                            password = ""
                            username = ""
                        }.disabled(username.trimmingCharacters(in: .whitespaces).isEmpty || password.isEmpty)
                        Button("返回") { password = ""; username = ""; store.cancelLogin() }
                    } footer: {
                        Text("授权后仍需单独开启书库同步。")
                    }
                } else {
                    entry
                }
                if !store.loginError.isEmpty { Text(store.loginError).foregroundStyle(.secondary) }
            }
            .navigationTitle("Reign")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                Button("完成") { store.accountSheet = false }.accessibilityIdentifier("reign-done")
            }
            .onChange(of: store.pending != nil) { _, active in
                guard active else { return }
                if device != nil { pairedAddress = store.pending?.address() ?? ""; address = "" }
                pin = ""
                offer = ""
            }
            .onDisappear { token = UUID(); password = ""; username = "" }
        }
        .sheet(isPresented: $scanning) {
            NavigationStack {
                ReignScanner { value in
                    scanning = false
                    if let value { inspectLink(value) }
                    else { store.loginError = "无法识别连接码，请粘贴管理员提供的链接" }
                }
                .navigationTitle("扫描 Reign 连接码")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("取消") { scanning = false }
                    }
                }
            }
        }
        .fileImporter(isPresented: $importing, allowedContentTypes: [.json]) { result in
            do {
                let url = try result.get()
                let scoped = url.startAccessingSecurityScopedResource()
                defer { if scoped { url.stopAccessingSecurityScopedResource() } }
                let input = try FileHandle(forReadingFrom: url)
                defer { try? input.close() }
                let data = try input.read(upToCount: 16385) ?? Data()
                guard data.count <= 16384, let json = String(data: data, encoding: .utf8) else {
                    store.loginError = "请使用不超过 16 KiB 的配对文件"
                    return
                }
                offer = json
                store.loginError = ""
            } catch { store.loginError = "无法读取配对文件" }
        }
        .confirmationDialog("移除设备密钥后需向管理员申请新的配对文件。", isPresented: $confirmRemoval, titleVisibility: .visible) {
            Button("移除设备配对", role: .destructive) { removeDevice() }
            Button("取消", role: .cancel) {}
        }
    }

    @ViewBuilder private var entry: some View {
        Section {
            Picker("连接方式", selection: Binding(get: { device != nil }, set: { pair in
                if pair { loadDevice() } else { useDirect() }
            })) {
                Text("服务器直连").tag(false)
                Text("设备配对").tag(true)
            }.pickerStyle(.segmented)
            HStack {
                Button { scan() } label: {
                    Label("扫码", systemImage: "qrcode.viewfinder")
                }
                .buttonStyle(.borderless)
                .accessibilityIdentifier("reign-scan")
                Spacer()
                PasteButton(payloadType: String.self) { values in
                    if let value = values.first { inspectLink(value) }
                }
                .accessibilityIdentifier("reign-paste")
            }
        }
        if device != nil {
            Section {
                Text(publicKey).font(.footnote.monospaced()).textSelection(.enabled)
                Button("复制公钥") { UIPasteboard.general.string = publicKey }
                if !pairedAddress.isEmpty {
                    Text(pairedAddress).font(.footnote.monospaced()).textSelection(.enabled)
                    Text("留空可继续使用已配对的入口。")
                }
                Button(offer.isEmpty ? "选择配对文件" : "已选择配对文件，点此更换") { importing = true }
                if !offer.isEmpty { Button("取消使用此文件") { offer = "" } }
                TextField("设备链接、永久 ID 或加密地址", text: $address)
                    .textInputAutocapitalization(.never).autocorrectionDisabled()
                TextField("管理员提供的配对指纹", text: $pin)
                    .textInputAutocapitalization(.never).autocorrectionDisabled()
                Button("移除设备配对", role: .destructive) { confirmRemoval = true }
            } header: {
                Text("设备公钥")
            } footer: {
                Text("将公钥交给管理员，导入 JSON 或粘贴设备链接，从另一渠道核对配对指纹。设备私钥保存在本机钥匙串。")
            }
        } else {
            Section {
                TextField("Route 地址或连接链接", text: $address)
                    .textInputAutocapitalization(.never).autocorrectionDisabled()
                    .keyboardType(.URL).accessibilityIdentifier("reign-issuer")
                    .onChange(of: address) { _, _ in fingerprint = "" }
                Button("查看服务器指纹") { probe() }.disabled(address.isEmpty)
                if !fingerprint.isEmpty {
                    Text(fingerprint).font(.footnote.monospaced()).foregroundStyle(.secondary)
                }
                TextField("管理员提供的 64 位指纹", text: $pin)
                    .textInputAutocapitalization(.never).autocorrectionDisabled()
                    .accessibilityIdentifier("reign-pin")
            } header: {
                Text("账号入口")
            } footer: {
                Text("请使用管理员通过独立渠道提供的 SHA-256 指纹。核对成功后才会要求输入账号和密码。")
            }
        }
        Section {
            Toggle("在这台设备保持登录", isOn: $remember)
            Toggle("仅使用 TCP", isOn: $tcpOnly)
            Button(hasLink ? "核对链接" : "查看授权") {
                if hasLink { inspectLink() }
                else {
                    store.beginLogin(address: address, pin: pin, remember: remember,
                                     tcpOnly: tcpOnly, device: device, offer: offer)
                }
            }.disabled(!hasLink && (device == nil ? address.isEmpty || pin.isEmpty : pairedAddress.isEmpty && offer.isEmpty))
        } footer: {
            Text("登录和书库同步均可选。")
        }
    }

    private func useDirect() {
        device = nil
        publicKey = ""
        pairedAddress = ""
        address = ""
        pin = ""
        fingerprint = ""
        offer = ""
        store.loginError = ""
    }

    private func perform<T: Sendable>(_ work: @escaping @Sendable () throws -> T, apply: @escaping (T) -> Void) {
        let current = UUID()
        token = current
        probing = true
        store.loginError = ""
        Task {
            do {
                let value = try await Task.detached { try work() }.value
                if current == token { apply(value) }
            } catch {
                if current == token { store.loginError = error.localizedDescription }
            }
            if current == token { probing = false }
        }
    }

    private func scan() {
        guard DataScannerViewController.isSupported else {
            store.loginError = "此设备暂不支持扫码，请粘贴连接链接"
            return
        }
        store.loginError = ""
        Task { @MainActor in
            guard await AVCaptureDevice.requestAccess(for: .video),
                  DataScannerViewController.isAvailable else {
                store.loginError = "未能使用相机，可粘贴 Reign 链接或在系统设置中允许相机访问"
                return
            }
            if store.accountSheet && !store.authorizing { scanning = true }
        }
    }

    private func inspectLink(_ value: String? = nil) {
        guard offer.isEmpty else {
            store.loginError = "连接链接不能与配对文件混用"
            return
        }
        let target = value ?? address, supplied = pin, paired = device != nil
        perform({ try inspectReignLink(value: target, pin: supplied, paired: paired) }) { review = $0 }
    }

    private func probe() {
        if hasLink { inspectLink(); return }
        let current = address
        perform({ try reignFingerprint(address: current) }) { fingerprint = $0 }
    }

    private func loadDevice() {
        let db = store.library
        perform({
            let key = try ReignDevice(library: db, platform: "ios", vault: DeviceVault())
            return (key, try key.publicKey(), try key.address())
        }) { value in
            useDirect()
            device = value.0
            publicKey = value.1
            pairedAddress = value.2
        }
    }

    private func removeDevice() {
        guard let key = device else { return }
        perform({ try key.unpair() }) { _ in useDirect() }
    }
}

// VisionKit runs locally. Return a single QR payload to the explicit review
// step shared with the paste button. No scanned URL is opened by the system.
@MainActor
private struct ReignScanner: UIViewControllerRepresentable {
    let finish: (String?) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(finish: finish) }

    func makeUIViewController(context: Context) -> DataScannerViewController {
        let scanner = DataScannerViewController(
            recognizedDataTypes: [.barcode(symbologies: [.qr])],
            qualityLevel: .accurate, recognizesMultipleItems: false,
            isHighFrameRateTrackingEnabled: false, isHighlightingEnabled: true)
        let coordinator = context.coordinator
        scanner.delegate = coordinator
        Task { @MainActor in
            guard scanner.delegate != nil else { return }
            do { try scanner.startScanning() }
            catch { coordinator.complete(scanner, value: nil) }
        }
        return scanner
    }

    func updateUIViewController(_ scanner: DataScannerViewController, context: Context) {}

    static func dismantleUIViewController(_ scanner: DataScannerViewController, coordinator: Coordinator) {
        scanner.delegate = nil
        scanner.stopScanning()
    }

    @MainActor
    final class Coordinator: NSObject, DataScannerViewControllerDelegate {
        private var finish: ((String?) -> Void)?
        init(finish: @escaping (String?) -> Void) { self.finish = finish }

        func complete(_ scanner: DataScannerViewController, value: String?) {
            guard let action = finish else { return }
            finish = nil
            scanner.stopScanning()
            action(value)
        }

        func dataScanner(_ dataScanner: DataScannerViewController, didAdd addedItems: [RecognizedItem],
                         allItems: [RecognizedItem]) {
            for case let .barcode(code) in addedItems {
                if let value = code.payloadStringValue {
                    complete(dataScanner, value: value)
                    return
                }
            }
        }

        func dataScanner(_ dataScanner: DataScannerViewController,
                         becameUnavailableWithError error: DataScannerViewController.ScanningUnavailable) {
            complete(dataScanner, value: nil)
        }
    }
}
#endif

extension Color {
    init(rgb: Int) {
        self.init(.sRGB, red: Double(rgb >> 16 & 255) / 255,
                  green: Double(rgb >> 8 & 255) / 255, blue: Double(rgb & 255) / 255)
    }
}
