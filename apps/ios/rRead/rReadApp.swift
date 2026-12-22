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
    @State private var config = false
    @State private var panel = false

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
                        Button("关闭") { store.notice = "" }
                    }
                    .padding(.horizontal, 20)
                }
                if let reading = store.reading {
                    ReadingView(store: store, reading: reading)
                } else {
                    Bookshelf(store: store)
                }
            }
            if store.busy { ProgressView().accessibilityLabel("正在载入") }
        }
        .tint(night ? Color(rgb: 0xB7C7FF) : Color(rgb: 0x3456BB))
        .fileImporter(isPresented: $choosing, allowedContentTypes: config ? [.json] : [.data]) { result in
            switch result {
            case .success(let url): store.choose(url, config: config)
            case .failure(let error): store.notice = error.localizedDescription
            }
        }
        .alert("同步整个书库", isPresented: Binding(
            get: { store.pendingServer != nil },
            set: { if !$0 { store.confirm(false) } }
        )) {
            Button("取消", role: .cancel) { store.confirm(false) }
            Button("确认同步") { store.confirm(true) }
        } message: {
            Text("将上传原件、书签与阅读位置，并下载此服务器上的书籍。连接仅在本次使用期间保留。\n\(store.pendingServer ?? "")")
        }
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
                if store.connected {
                    Menu {
                        Button("同步书库") { store.sync() }
                        Button("断开连接") { store.disconnect() }
                    } label: {
                        Label("同步", systemImage: "arrow.triangle.2.circlepath")
                    }.labelStyle(.iconOnly).disabled(store.syncing)
                } else {
                    Button { config = true; choosing = true } label: {
                        Label("连接同步服务器", systemImage: "icloud")
                    }.labelStyle(.iconOnly)
                }
            }
            Button { night.toggle() } label: {
                Label(night ? "日间" : "夜间", systemImage: night ? "sun.max" : "moon")
            }.labelStyle(.iconOnly)
            if store.reading == nil {
                Button { config = false; choosing = true } label: {
                    Label("导入", systemImage: "plus")
                }.buttonStyle(.borderedProminent)
            }
        }.font(.title3).frame(minHeight: 48)
    }

    private func contents(_ reading: Reading) -> some View {
        NavigationStack {
            List {
                Section("书签") {
                    if reading.marks.isEmpty { Text("暂无书签").foregroundStyle(.secondary) }
                    ForEach(reading.marks) { mark in
                        Button(mark.label) { panel = false; store.open(reading.book, at: mark.position) }
                    }
                }
                Section("目录") {
                    ForEach(reading.chapters) { chapter in
                        Button {
                            panel = false
                            store.open(reading.book, at: chapter.position)
                        } label: {
                            HStack {
                                Text(chapter.label)
                                if chapter.id == reading.page.position.part { Image(systemName: "checkmark") }
                            }
                        }.accessibilityIdentifier("chapter-\(chapter.id)")
                    }
                }
            }
            .navigationTitle(reading.book.title)
            .toolbar { Button("完成") { panel = false } }
        }
    }
}

extension Color {
    init(rgb: Int) {
        self.init(.sRGB, red: Double(rgb >> 16 & 255) / 255,
                  green: Double(rgb >> 8 & 255) / 255, blue: Double(rgb & 255) / 255)
    }
}
