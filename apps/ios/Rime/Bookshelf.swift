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
    private enum BookSheet: Identifiable {
        case rename(Book)
        case remove(Book)

        var id: String {
            switch self {
            case .rename(let book): return "rename-\(book.id)"
            case .remove(let book): return "remove-\(book.id)"
            }
        }
    }
    private enum ShelfChange {
        case rename(Book, String)
        case remove(Book)
    }
    @State private var sheet: BookSheet?
    @State private var confirmedChange: ShelfChange?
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
                                    .accessibilityLabel("\(book.title)，\(book.status)，\(book.started ? "继续阅读" : "开始阅读")")
                                    .accessibilityIdentifier("book-\(book.id)")
                                    .contextMenu { actions(for: book) }
                                    options(book)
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
               !store.accountSheet, sheet == nil, confirmedChange == nil {
                store.sync()
            }
        }
        #endif
        // Use one presentation host for menu actions. A second modal alert
        // can otherwise contend with dismissal of the context menu on iPhone.
        .sheet(item: $sheet, onDismiss: applyConfirmedChange) { item in
            switch item {
            case .rename(let book):
                RenameBook(book: book) { confirmedChange = .rename(book, $0) }
            case .remove(let book):
                ConfirmRemoval(book: book) { confirmedChange = .remove(book) }
            }
        }
    }

    // Keep the source cell and its menu alive until the sheet is gone.
    // A swipe or Cancel dismisses the sheet without queuing a change.
    private func applyConfirmedChange() {
        guard let change = confirmedChange else { return }
        confirmedChange = nil
        switch change {
        case .rename(let book, let title): store.rename(book, to: title)
        case .remove(let book): store.setTrashed(book, true)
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
        Button { sheet = .rename(book) } label: { Label("重命名", systemImage: "pencil") }
            .accessibilityIdentifier("rename-book")
        Button(role: .destructive) { sheet = .remove(book) } label: { Label("删除", systemImage: "trash") }
            .accessibilityIdentifier("delete-book")
    }

    private func options(_ book: Book) -> some View {
        Menu {
            actions(for: book)
        } label: {
            Image(systemName: "ellipsis").font(.body.bold())
                .foregroundStyle(Color.secondary)
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
        }
        .accessibilityLabel("管理 \(book.title)")
        .accessibilityIdentifier("more-\(book.id)")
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

private struct ConfirmRemoval: View {
    let book: Book
    let remove: () -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(spacing: 16) {
            ScrollView {
                VStack(spacing: 10) {
                    Text("移至最近删除？").font(.title3.bold()).accessibilityAddTraits(.isHeader)
                    Text(book.title).font(.headline).lineLimit(3)
                        .accessibilityIdentifier("trash-book-title")
                    #if RIME_OFFLINE
                    Text("书签和进度会保留，可在「最近删除」中恢复。源文件不受影响。")
                    #else
                    Text("书签和进度会保留，开启同步后其他设备也会移除这本书。可在「最近删除」中恢复，源文件不受影响。")
                    #endif
                }
                .frame(maxWidth: .infinity)
                .multilineTextAlignment(.center)
                .font(.subheadline)
            }
            .scrollBounceBehavior(.basedOnSize)
            VStack(spacing: 8) {
                Button(role: .destructive) {
                    remove()
                    dismiss()
                } label: {
                    Text("移至最近删除").frame(maxWidth: .infinity)
                }
                .buttonStyle(.borderedProminent).tint(.red)
                .accessibilityIdentifier("confirm-trash")
                Button("取消", role: .cancel) { dismiss() }
                    .frame(maxWidth: .infinity)
                    .accessibilityIdentifier("cancel-trash")
            }
            .controlSize(.large)
        }
        .padding(.horizontal, 24).padding(.top, 30).padding(.bottom, 10)
        .presentationDetents([.height(320), .large])
        .presentationDragIndicator(.visible)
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
