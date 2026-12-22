import Foundation

struct Anchor: Codable, Sendable, Hashable {
    let part: UInt32
    let offset: UInt32

    var number: Int { Int(part) + 1 }
    var description: String { "\(number) · \(offset)" }
}

struct Book: Identifiable, Decodable, Sendable {
    let id: String
    let title: String
    let trashed: Bool
    let cloudOnly: Bool
    let format: String
    let parts: Int
    let position: Anchor
    let revision: Int64
    let dirty: Bool
    let markCount: Int
    let section: String
    let conflict: Anchor?
    let progress: Double
    var comic: Bool { format == "cbz" || format == "zip" }
    var started: Bool { dirty || revision > 0 }
    var status: String {
        if conflict != nil { return "有两处阅读进度" }
        if !started { return "未读" }
        return comic ? "第 \(position.number) / \(parts) 页" : section
    }
}

struct Bookmark: Decodable, Identifiable, Sendable {
    let id: String
    let position: Anchor
    let label: String
}

struct Chapter: Identifiable, Decodable, Sendable {
    let id: UInt32
    let front: Bool
    let label: String
    var position: Anchor { .init(part: id, offset: 0) }

    init(from decoder: Decoder) throws {
        var pair = try decoder.unkeyedContainer()
        id = try pair.decode(UInt32.self)
        label = try pair.decode(String.self)
        front = pair.isAtEnd ? false : try pair.decode(Bool.self)
    }
}

struct Page: Decodable, Sendable {
    let label: String
    let text: String
    let position: Anchor
    let prev: Anchor?
    let next: Anchor?
    let fraction: Double
    let image: String?

    var body: String {
        let parts = text.split(separator: "\n", maxSplits: 1, omittingEmptySubsequences: false)
        if position.offset == 0, parts.first?.trimmingCharacters(in: .whitespaces) == label {
            return parts.count > 1 ? String(parts[1]) : ""
        }
        return text
    }
}

struct Reading: Sendable {
    var book: Book
    var page: Page
    var marks: [Bookmark]
    let chapters: [Chapter]
    var currentChapter: UInt32? { chapters.last { $0.id <= page.position.part }?.id }
    var pageBookmark: Bookmark? {
        marks.first { mark in
            let at = mark.position
            guard at.part == page.position.part, at.offset >= page.position.offset else { return false }
            if let next = page.next, next.part == at.part { return at.offset < next.offset }
            return true
        }
    }
    var marked: Bool { pageBookmark != nil }
}

struct Layout: Hashable, Sendable {
    let columns: UInt32
    let rows: UInt32
}

struct Server: Decodable, Sendable {
    let server: String
    let token: String

    static func read(from url: URL) throws -> Server {
        let stream = try FileHandle(forReadingFrom: url)
        defer { try? stream.close() }
        let data = try stream.read(upToCount: 16385) ?? Data()
        guard data.count <= 16384,
              let connection = try? JSONDecoder().decode(Server.self, from: data),
              connection.server.count <= 260,
              connection.token.utf8.count >= 32, connection.token.utf8.allSatisfy({ 33...126 ~= $0 }),
              let address = URLComponents(string: connection.server),
              let host = address.host, !host.isEmpty, address.user == nil, address.password == nil,
              address.fragment == nil, address.query == nil,
              address.scheme == "https" ||
                (address.scheme == "http" && ["localhost", "127.0.0.1", "[::1]"].contains(host))
        else { throw InputError.invalidServer }
        return connection
    }
}

enum InputError: LocalizedError {
    case invalidServer
    case notEnoughSpace
    var errorDescription: String? {
        switch self {
        case .invalidServer: return "请选择包含 HTTPS 服务地址 server 和有效 token 的 JSON。"
        case .notEnoughSpace: return "本机空间不足，无法保存这份文件。请腾出空间后重试。"
        }
    }
}

struct Transfer: Decodable, Sendable {
    let uploaded: Int
    let downloaded: Int
    let conflicts: Int
    let shelfConflicts: Int
    var summary: String {
        if shelfConflicts > 0 { return "书架有冲突，已保留服务器上的较新修改" }
        if conflicts > 0 { return "\(conflicts) 本书需要选择续读位置" }
        return "已同步 · 上传 \(uploaded) 本，下载 \(downloaded) 本"
    }
}

extension MobileLibrary {
    private func decode<T: Decodable>(_ type: T.Type, _ string: String) throws -> T {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        return try decoder.decode(type, from: Data(string.utf8))
    }

    func importDocument(_ url: URL) throws {
        // Only query the destination volume and the file selected by the user.
        if let bytes = try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize,
           let space = try? URL.applicationSupportDirectory.resourceValues(
               forKeys: [.volumeAvailableCapacityForImportantUsageKey]).volumeAvailableCapacityForImportantUsage,
           Int64(bytes) > space {
            throw InputError.notEnoughSpace
        }
        _ = try importBook(path: url.path)
    }

    func books() throws -> [Book] { try decode([Book].self, listShelf()) }
    func marks(_ book: Book) throws -> [Bookmark] { try decode([Bookmark].self, bookmarks(id: book.id)) }
    func open(_ book: Book, at anchor: Anchor?, layout: Layout, previous: Reading?) throws -> Reading {
        let current = try decode(Page.self, page(id: book.id, part: anchor?.part, offset: anchor?.offset ?? 0,
                                                columns: layout.columns, rows: layout.rows))
        if var last = previous, last.book.id == book.id {
            last.page = current
            return last
        }
        return try Reading(book: book, page: current, marks: marks(book),
                           chapters: decode([Chapter].self, contents(id: book.id)))
    }
    func transfer(to connection: Server) throws -> Transfer {
        try decode(Transfer.self, syncLibrary(server: connection.server, token: connection.token))
    }
}
