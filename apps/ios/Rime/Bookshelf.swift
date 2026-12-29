import SwiftUI
import ImageIO

private enum Cover {
    static let backgrounds = [Color(rgb: 0x0C2B45), Color(rgb: 0x752819), Color(rgb: 0x123B37)]

    static func number(_ title: String) -> Int {
        return Int(title.utf8.reduce(UInt64(7)) { ($0 &* 31) &+ UInt64($1) } % 3)
    }

    static let pictures: [CGImage] = {
        guard let url = Bundle.main.url(forResource: "landscapes", withExtension: "png"),
              let source = CGImageSourceCreateWithURL(url as CFURL, nil),
              let image = CGImageSourceCreateImageAtIndex(source, 0, nil) else { return [] }
        let width = image.width / 3
        return (0..<3).compactMap { column in
            image.cropping(to: CGRect(x: column * width + 3, y: 0, width: width - 6, height: image.height))
        }
    }()

    @ViewBuilder
    static func stock(_ number: Int) -> some View {
        if pictures.indices.contains(number) {
            Image(decorative: pictures[number], scale: 1).resizable().scaledToFill()
        } else {
            backgrounds[number]
        }
    }
}

func thumbnail(_ source: CGImageSource, pixels: Int) -> CGImage? {
    let options: [CFString: Any] = [
        kCGImageSourceCreateThumbnailFromImageAlways: true,
        kCGImageSourceCreateThumbnailWithTransform: true,
        kCGImageSourceShouldCacheImmediately: true,
        kCGImageSourceThumbnailMaxPixelSize: pixels
    ]
    return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
}

struct Bookshelf: View {
    @ObservedObject var store: BookStore
    let onImport: () -> Void
    @State private var editing: Book?
    @State private var removing: Book?
    @Environment(\.scenePhase) private var scenePhase
    #if os(iOS)
    @Environment(\.horizontalSizeClass) private var widthClass
    private var wide: Bool { widthClass == .regular }
    #else
    private let wide = false
    #endif
    private var grid: [GridItem] {
        [GridItem(.adaptive(minimum: wide ? 152 : 100, maximum: wide ? 194 : 175), spacing: wide ? 24 : 16)]
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                if store.books.isEmpty && !store.busy {
                    welcome
                } else if !store.books.isEmpty {
                    let shelf = store.shelf
                    if store.filter != .trash, let active = shelf.first(where: \.started) ?? shelf.first {
                        ZStack(alignment: .topTrailing) {
                            Button { store.open(active) } label: { latest(active) }
                                .accessibilityLabel("\(active.title)，\(active.status)，\(active.started ? "继续阅读" : "开始阅读")")
                                .accessibilityIdentifier("resume")
                                .contextMenu { actions(for: active) }
                            options(active, hero: true).padding(6)
                        }
                    }
                    filters
                    if store.filter == .trash {
                        recycleList(shelf)
                    } else {
                        if shelf.isEmpty { Text("这个分类里还没有书").foregroundStyle(.secondary) }
                        LazyVGrid(columns: grid, alignment: .leading, spacing: 22) {
                            ForEach(shelf) { book in
                                let status = book.conflict != nil ? "选择进度" :
                                    book.started ? "\(Int((book.progress * 100).rounded()))%" : "未读"
                                ZStack(alignment: .bottomTrailing) {
                                    Button { store.open(book) } label: {
                                        Jacket(title: book.title, caption: "\(book.format.uppercased()) · \(status)",
                                               book: book, db: store.library)
                                    }
                                    .contextMenu { actions(for: book) }
                                    options(book, hero: false)
                                }
                            }
                        }
                    }
                }
            }
            .padding(.horizontal, wide ? 30 : 18).padding(.bottom, 30)
            .buttonStyle(.plain)
        }
        #if !RIME_OFFLINE
        .onChange(of: scenePhase) { _, phase in
            if phase == .active, store.connected, !store.busy, !store.syncing,
               !store.accountSheet, editing == nil, removing == nil {
                store.sync()
            }
        }
        #endif
        .sheet(item: $editing) { book in
            RenameBook(book: book) { store.rename(book, to: $0) }
        }
        .alert("移至最近删除？", isPresented: Binding(
            get: { removing != nil }, set: { if !$0 { removing = nil } }
        ), presenting: removing) { book in
            Button("取消", role: .cancel) {}
            Button("移至最近删除", role: .destructive) { store.setTrashed(book, true) }
        } message: { book in
            Text("“\(book.title)”将移至最近删除。书签和进度会保留，可在「最近删除」中恢复。源文件不受影响。")
        }
    }

    private var filters: some View {
        HStack(spacing: wide ? 8 : 2) {
            ForEach(ShelfFilter.allCases) { filter in
                let selected = filter == store.filter
                Button { store.filter = filter } label: {
                    Text(filter.rawValue)
                        .font(.subheadline.weight(selected ? .semibold : .regular))
                        .lineLimit(1).minimumScaleFactor(0.78)
                        .foregroundStyle(selected ? Color.accentColor : Color.primary)
                        .frame(minWidth: filter == .trash ? 72 : 44, maxWidth: .infinity, minHeight: 36)
                        .background(selected ? Color.accentColor.opacity(0.15) : .clear,
                                    in: RoundedRectangle(cornerRadius: 11))
                        .padding(.vertical, 4)
                        .contentShape(Rectangle())
                }
                .accessibilityIdentifier(filter == .trash ? "filter-trash" : "filter-\(filter.id)")
                .accessibilityAddTraits(selected ? .isSelected : [])
            }
        }
        .frame(maxWidth: wide ? 520 : .infinity)
    }

    @ViewBuilder
    private func actions(for book: Book) -> some View {
        Button { editing = book } label: { Label("重命名", systemImage: "pencil") }
            .accessibilityIdentifier("rename-book")
        Button(role: .destructive) { removing = book } label: { Label("删除", systemImage: "trash") }
            .accessibilityIdentifier("delete-book")
    }

    private func options(_ book: Book, hero: Bool) -> some View {
        Menu {
            actions(for: book)
        } label: {
            Image(systemName: "ellipsis").font(.body.bold())
                .foregroundStyle(hero ? Color.white : Color.secondary)
                .frame(width: 30, height: 30)
                .background(hero ? Color.black.opacity(0.38) : Color.clear, in: Circle())
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
        }
        .accessibilityLabel("管理 \(book.title)")
        .accessibilityIdentifier(hero ? "resume-more" : "more-\(book.id)")
        .disabled(store.busy)
    }

    @ViewBuilder
    private func recycleList(_ entries: [Book]) -> some View {
        Text(entries.isEmpty ? "最近删除为空" : "恢复后可继续阅读，进度和书签会保留。")
            .font(.subheadline).foregroundStyle(.secondary)
        LazyVStack(spacing: 20) {
            ForEach(entries) { book in
                HStack(spacing: 14) {
                    Cover.stock(Cover.number(book.title))
                        .frame(width: 42, height: 60).clipped().cornerRadius(4)
                        .allowsHitTesting(false)
                    VStack(alignment: .leading, spacing: 5) {
                        Text(book.title).font(.headline).lineLimit(2)
                        Text(book.cloudOnly ? "恢复时下载原件" : "\(book.format.uppercased()) · \(book.markCount) 个书签")
                            .font(.caption).foregroundStyle(.secondary)
                    }
                    Spacer()
                    Button { store.setTrashed(book, false) } label: {
                        Text("恢复").frame(minWidth: 44, minHeight: 32).contentShape(Rectangle())
                    }
                    .buttonStyle(.bordered).accessibilityIdentifier("restore-book")
                }
            }
        }
    }

    private var welcome: some View {
        VStack(spacing: 14) {
            HStack(spacing: 12) {
                ForEach([1, 0, 2], id: \.self) { i in
                    let width: CGFloat = (i == 0 ? 104 : 81) * (wide ? 1.45 : 1)
                    Cover.stock(i)
                        .frame(width: width, height: width * 1.46)
                        .clipShape(RoundedRectangle(cornerRadius: 5))
                        .shadow(color: .black.opacity(0.18), radius: 8, y: 5)
                }
            }
            .accessibilityHidden(true)
            .padding(.bottom, 16)
            Text("把想读的书带进来").font(.title2.bold())
            Text("从「文件」选择 TXT、EPUB、CBZ 或图片 ZIP。导入后，离线也能读。")
                .foregroundStyle(.secondary)
                .frame(maxWidth: 330)
            Button(action: onImport) { Label("选择文件", systemImage: "folder") }
                .buttonStyle(.borderedProminent).controlSize(.large)
                .padding(.top, 8).accessibilityIdentifier("import-first")
        }
        .multilineTextAlignment(.center)
        .frame(maxWidth: .infinity)
        .padding(.top, wide ? 148 : 72)
    }

    private func latest(_ book: Book) -> some View {
        let number = Cover.number(book.title)
        let base = Cover.backgrounds[number]
        return ZStack(alignment: .leading) {
            GeometryReader { bounds in
                Cover.stock(number)
                    .frame(width: bounds.size.width * 0.67, height: bounds.size.height)
                    .clipped().frame(maxWidth: .infinity, alignment: .trailing)
                LinearGradient(stops: [.init(color: base, location: 0.38),
                                       .init(color: base.opacity(0), location: 0.94)],
                               startPoint: .leading, endPoint: .trailing)
            }
            .allowsHitTesting(false)
            VStack(alignment: .leading, spacing: 7) {
                Text(book.started ? "上次阅读" : "最近添加").font(.caption)
                Text(book.title).font(wide ? .largeTitle.bold() : .title2.bold()).lineLimit(1)
                Text(book.status).font(.footnote).lineLimit(1)
                Label(book.started ? "继续阅读" : "开始阅读", systemImage: "arrow.right")
                    .font(.subheadline.bold()).padding(.top, 8)
            }.padding(.horizontal, 20).foregroundStyle(.white)
        }
        .frame(height: wide ? 232 : 168).background(base).clipShape(RoundedRectangle(cornerRadius: 18))
        // The scaled artwork can extend beyond the clip. Keep the banner's
        // actual hit area out of the adjacent row of filters.
        .contentShape(RoundedRectangle(cornerRadius: 18))
    }
}

private struct Jacket: View {
    let title: String
    let caption: String
    let book: Book
    let db: MobileLibrary
    @State private var cover: CGImage?

    var body: some View {
        VStack(alignment: .leading, spacing: 5) {
            Color.clear.aspectRatio(0.69, contentMode: .fit)
                .overlay(alignment: .topLeading) {
                    if let cover {
                        Image(decorative: cover, scale: 1).resizable().scaledToFill()
                    } else {
                        Cover.stock(Cover.number(title))
                            .overlay(alignment: .topLeading) {
                                Text(title).font(.system(.headline, design: .serif)).lineLimit(3)
                                    .foregroundStyle(.white).padding(10)
                            }
                    }
                }
                .clipShape(RoundedRectangle(cornerRadius: 6))
                .shadow(color: .black.opacity(0.16), radius: 6, y: 4)
            Text(title).lineLimit(1).font(.subheadline.bold()).padding(.top, 5).padding(.trailing, 30)
            Text(caption).lineLimit(1).font(.caption).foregroundStyle(.secondary).padding(.trailing, 30)
        }
        .multilineTextAlignment(.leading)
        .contentShape(Rectangle())
        .task(id: book.id) {
            guard book.format != "txt" else { return }
            let db = self.db
            let value = await Task.detached(priority: .utility) { () -> CGImage? in
                guard let data = try? db.cover(id: book.id),
                      let src = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
                return thumbnail(src, pixels: 600)
            }.value
            if !Task.isCancelled { cover = value }
        }
    }
}


private struct RenameBook: View {
    let book: Book
    let save: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var title: String
    @FocusState private var focused: Bool

    init(book: Book, save: @escaping (String) -> Void) {
        self.book = book
        self.save = save
        _title = State(initialValue: book.title)
    }

    private var trimmed: String { title.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var isValid: Bool {
        (1...250).contains(trimmed.unicodeScalars.count) && trimmed.rangeOfCharacter(from: .controlCharacters) == nil
    }
    private var extracted: String? {
        guard let start = book.title.firstIndex(of: "《"),
              let end = book.title[start...].firstIndex(of: "》") else { return nil }
        let name = book.title[book.title.index(after: start)..<end].trimmingCharacters(in: .whitespaces)
        return !name.isEmpty && name != trimmed ? name : nil
    }
    private func commit() {
        guard isValid else { return }
        save(trimmed)
        dismiss()
    }
    var body: some View {
        NavigationStack {
            Form {
                Section {
                    HStack {
                        TextField("请输入书名", text: $title)
                            .autocorrectionDisabled()
                            .focused($focused).onSubmit(commit).accessibilityIdentifier("title-field")
                        if !title.isEmpty {
                            Button { title = ""; focused = true } label: {
                                Image(systemName: "xmark.circle.fill").foregroundStyle(.secondary)
                            }.buttonStyle(.plain).accessibilityLabel("清空书名").accessibilityIdentifier("clear-title")
                        }
                    }
                    if let extracted {
                        Button("提取书名「\(extracted)」") { title = extracted }
                    }
                } footer: {
                    Text(isValid ? "原文件名不变。" : "请输入 1 至 250 个字符。")
                }
            }
            .navigationTitle("修改书名")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("取消") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("保存", action: commit).disabled(!isValid).accessibilityIdentifier("save-title")
                }
            }
            .onAppear { focused = true }
        }
        .presentationDetents([.medium, .large])
    }
}
