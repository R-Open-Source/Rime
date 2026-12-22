import SwiftUI
import ImageIO

struct ReadingView: View {
    @ObservedObject var store: BookStore
    let reading: Reading
    @AppStorage("fontSize") private var fontSize = 20.0
    @AppStorage("comicFitWidth") private var fitWidth = false
    private var page: Page { reading.page }

    var body: some View {
        VStack(spacing: 10) {
            if let other = reading.book.conflict {
                VStack(alignment: .leading, spacing: 10) {
                    Text("两台设备的续读位置不同").font(.headline)
                    HStack {
                        Button("本机 \(page.position.description)") { store.resolve(local: true) }
                        Button("云端 \(other.description)") { store.resolve(local: false) }
                    }.buttonStyle(.bordered)
                }
            }
            GeometryReader { frame in
                let columns = UInt32(max(6, min(180, frame.size.width / (fontSize * 0.56))))
                let rows = UInt32(max(1, min(100, (frame.size.height - 74) / (fontSize * 1.75))))
                let dimensions = Layout(columns: columns, rows: rows)
                Group {
                    if let path = page.image {
                        ComicPage(path: path, fitWidth: fitWidth)
                    } else {
                        ScrollView {
                            VStack(alignment: .leading, spacing: 16) {
                                Text(page.label)
                                    .font(.system(size: page.position.offset == 0 ? fontSize + 3 : 15,
                                                  weight: .semibold, design: .serif))
                                Text(page.body).font(.system(size: fontSize, design: .serif))
                                    .lineSpacing(fontSize * 0.45).textSelection(.enabled)
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.vertical, 12)
                        }
                    }
                }
                .frame(width: frame.size.width, height: frame.size.height)
                .id(page.position)
                .onChange(of: dimensions, initial: true) { _, value in store.resize(value) }
            }
            .frame(maxWidth: 800)
            ProgressView(value: page.fraction)
            HStack {
                Button("上一页") { turn(page.prev) }.disabled(page.prev == nil)
                Spacer()
                if page.image == nil {
                    Button("A−") { fontSize = max(15, fontSize - 1) }.accessibilityLabel("减小字号")
                    Text(page.fraction, format: .percent.precision(.fractionLength(0)))
                        .font(.footnote).monospacedDigit().foregroundStyle(.secondary)
                    Button("A+") { fontSize = min(36, fontSize + 1) }.accessibilityLabel("放大字号")
                } else {
                    Text("\(page.position.number) / \(reading.book.parts)").font(.footnote).monospacedDigit()
                    Button(fitWidth ? "整页" : "适宽") { fitWidth.toggle() }
                }
                Spacer()
                Button("下一页") { turn(page.next) }.disabled(page.next == nil)
            }
            .frame(minHeight: 44)
        }
        .padding(.horizontal, 20)
        .simultaneousGesture(DragGesture(minimumDistance: 45).onEnded { gesture in
            let width = gesture.translation.width
            guard abs(width) > 1.8 * abs(gesture.translation.height) else { return }
            turn(width < 0 ? page.next : page.prev)
        })
    }

    private func turn(_ position: Anchor?) {
        if let position { store.open(reading.book, at: position) }
    }
}

private struct ComicPage: View {
    let path: String
    let fitWidth: Bool
    @State private var image: CGImage?
    @State private var failed = false

    var body: some View {
        Group {
            if let image {
                let content = Image(decorative: image, scale: 1).resizable().scaledToFit()
                if fitWidth {
                    ScrollView { content.frame(maxWidth: .infinity) }
                } else { content }
            } else if failed {
                Text("无法解码这张图片")
            } else { ProgressView() }
        }
        .task(id: path) {
            let value = await Task.detached(priority: .userInitiated) { () -> CGImage? in
                let url = URL(fileURLWithPath: path)
                guard let source = CGImageSourceCreateWithURL(url as CFURL, nil) else { return nil }
                return thumbnail(source, pixels: 3200)
            }.value
            guard !Task.isCancelled else { return }
            image = value
            failed = value == nil
        }
    }
}
