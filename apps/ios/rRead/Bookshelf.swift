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
                    if let active = shelf.first(where: \.started) ?? shelf.first {
                        Button { store.open(active) } label: { latest(active) }.accessibilityIdentifier("resume")
                    }
                    Picker("分类", selection: $store.filter) {
                        ForEach(ShelfFilter.allCases) { Text($0.rawValue).tag($0) }
                    }.pickerStyle(.segmented)
                    if shelf.isEmpty { Text("这个分类里还没有书").foregroundStyle(.secondary) }
                    LazyVGrid(columns: grid, alignment: .leading, spacing: 22) {
                        ForEach(shelf) { book in
                            let status = book.conflict != nil ? "选择进度" :
                                book.started ? "\(Int((book.progress * 100).rounded()))%" : "未读"
                            Button { store.open(book) } label: {
                                Jacket(title: book.title, caption: "\(book.format.uppercased()) · \(status)",
                                       book: book, db: store.library)
                            }
                        }
                    }
                }
            }
            .padding(.horizontal, wide ? 30 : 18).padding(.bottom, 30)
            .buttonStyle(.plain)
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
            VStack(alignment: .leading, spacing: 7) {
                Text(book.started ? "上次阅读" : "最近添加").font(.caption)
                Text(book.title).font(wide ? .largeTitle.bold() : .title2.bold()).lineLimit(1)
                Text(book.status).font(.footnote).lineLimit(1)
                Label(book.started ? "继续阅读" : "开始阅读", systemImage: "arrow.right")
                    .font(.subheadline.bold()).padding(.top, 8)
            }.padding(.horizontal, 20).foregroundStyle(.white)
        }
        .frame(height: wide ? 232 : 168).background(base).clipShape(RoundedRectangle(cornerRadius: 18))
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
            Text(title).lineLimit(1).font(.subheadline.bold()).padding(.top, 5)
            Text(caption).lineLimit(1).font(.caption).foregroundStyle(.secondary)
        }
        .multilineTextAlignment(.leading)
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
