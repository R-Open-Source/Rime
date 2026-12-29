import SwiftUI
import UniformTypeIdentifiers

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
    @State private var issuer = "http://localhost:8780"

    var body: some View {
        NavigationStack {
            Form {
                if let account = store.account {
                    Section("个人空间") {
                        Label(account.name(), systemImage: "person.crop.circle")
                        Text(account.issuer()).foregroundStyle(.secondary)
                    }
                    Section {
                        Toggle("在这台设备保持登录", isOn: Binding(get: { store.remembered }, set: {
                            store.preferences(remember: $0, enable: store.connected)
                        })).disabled(store.syncing || store.savingAccount)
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
                } else if store.pending != nil {
                    Section {
                        ProgressView("在浏览器中确认登录，完成后回到 Rime。")
                        Button("取消登录") { store.cancelLogin() }
                    }
                } else {
                    Section {
                        TextField("Reign 入口地址", text: $issuer)
                            .textInputAutocapitalization(.never).autocorrectionDisabled()
                            .keyboardType(.URL).accessibilityIdentifier("reign-issuer")
                        Button("在浏览器登录") { store.login(issuer) }
                            .disabled(issuer.trimmingCharacters(in: .whitespaces).isEmpty)
                    } header: {
                        Text("账号入口")
                    } footer: {
                        Text("填写本机 Reign Portal 或 HTTPS 账号地址。登录后可单独开启书库同步。")
                    }
                }
                if !store.loginError.isEmpty { Text(store.loginError).foregroundStyle(.secondary) }
            }
            .navigationTitle("Reign")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                Button("完成") { store.accountSheet = false }.accessibilityIdentifier("reign-done")
            }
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
