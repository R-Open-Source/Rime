import Foundation

@main
struct BridgeCheck {
    static func main() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: folder) }
        let client = MobileLibrary(root: folder.path)
        let env = ProcessInfo.processInfo.environment
        if let url = env["RREAD_TEST_SERVER"], let token = env["RREAD_TEST_TOKEN"] {
            let connection = Server(server: url, token: token)
            let report = try client.transfer(to: connection)
            let books = try client.books()
            let ferry = books.first { $0.title == "末班渡船" }!
            let book = try client.open(ferry, at: nil, layout: .init(columns: 35, rows: 17), previous: nil)
            precondition(!ferry.trashed && ferry.markCount == 1)
            precondition(book.page.position.part == 1)
            precondition(book.page.body.contains("船到河心"))
            let comic = books.first { $0.title == "test" && $0.comic }!
            let cover = try client.cover(id: comic.id)
            precondition((cover?.count ?? 0) > 500)
            print("Swift received \(report.downloaded) originals and restored the phone position.")
        } else {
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
