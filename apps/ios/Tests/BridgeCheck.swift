import Foundation

@main
struct BridgeCheck {
    static func main() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: folder) }
        let client = MobileLibrary(root: folder.path)
        #if !RIME_OFFLINE
        let invalid = try? ReignLogin(address: "http://localhost:8780", pin: String(repeating: "0", count: 64), platform: "ios", remember: false, tcpOnly: false)
        precondition(invalid == nil)
        let pin = String(repeating: "ab", count: 32)
        let link = try inspectReignLink(value: "route://example.org#sha256=" + pin, pin: "", paired: false)
        precondition(link.address == "route://example.org:8788" && link.fingerprint == pin && link.offer.isEmpty)
        #endif
        do {
            let id = try client.importBook(path: CommandLine.arguments[1])
            let books = try client.books()
            precondition(books.count == 1 && books[0].id == id)
            let book = try client.open(books[0], at: nil, layout: .init(columns: 60, rows: 15), previous: nil)
            precondition(book.chapters.count == 3 && !book.page.body.hasPrefix(book.page.label))
            let at = book.chapters[1].position
            let next = try client.open(book.book, at: at, layout: .init(columns: 60, rows: 15), previous: book)
            precondition(next.page.position == at)
            try client.toggleBookmark(id: id, part: at.part, offset: at.offset, label: "渡船")
            let reopened = MobileLibrary(root: folder.path)
            let restored = try reopened.books()[0]
            let marked = try reopened.marks(restored)
            precondition(restored.position == at && restored.markCount == 1 && marked.first?.position == at)
            try reopened.renameBook(id: id, title: "  渡船与月亮🌙  ")
            try reopened.setTrashed(id: id, trashed: true)
            let bin = try MobileLibrary(root: folder.path).books()
            precondition(bin.count == 1 && bin[0].title == "渡船与月亮🌙" && bin[0].trashed && !bin[0].cloudOnly)
            try reopened.setTrashed(id: id, trashed: false)
            let result = try reopened.books()[0]
            precondition(!result.trashed && result.position == at && result.markCount == 1 && result.id == id)
            print("Swift import, chapter, mark, rename, trash, restart and restore passed.")
        }
    }
}
