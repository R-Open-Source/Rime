import Foundation
#if !RIME_OFFLINE
import Security

final class DeviceVault: AccountVault {
    private func query(_ id: String) -> [String: Any] {
        [kSecClass as String: kSecClassGenericPassword,
         kSecAttrService as String: "io.github.ayasukaran.rread.reign",
         kSecAttrAccount as String: id,
         kSecAttrSynchronizable as String: false]
    }

    func load(key: String) -> Data? {
        var parameters = query(key)
        parameters[kSecReturnData as String] = true
        parameters[kSecMatchLimit as String] = kSecMatchLimitOne
        var data: CFTypeRef?
        guard SecItemCopyMatching(parameters as CFDictionary, &data) == errSecSuccess else { return nil }
        return data as? Data
    }

    func save(key: String, data: Data) -> Bool {
        var parameters = query(key)
        let values: [String: Any] = [kSecValueData as String: data,
            kSecAttrAccessible as String: kSecAttrAccessibleWhenUnlockedThisDeviceOnly]
        let status = SecItemUpdate(parameters as CFDictionary, values as CFDictionary)
        guard status == errSecItemNotFound else { return status == errSecSuccess }
        parameters.merge(values) { _, next in next }
        return SecItemAdd(parameters as CFDictionary, nil) == errSecSuccess
    }

    func erase(key: String) -> Bool {
        let status = SecItemDelete(query(key) as CFDictionary)
        return status == errSecSuccess || status == errSecItemNotFound
    }
}
#endif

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

enum InputError: LocalizedError {
    case notEnoughSpace
    var errorDescription: String? {
        switch self {
        case .notEnoughSpace: return "本机空间不足，无法保存这份文件。请腾出空间后重试。"
        }
    }
}

#if !RIME_OFFLINE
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

#endif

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
    #if !RIME_OFFLINE
    func transfer(to account: ReignAccount) throws -> Transfer {
        try decode(Transfer.self, account.syncLibrary(library: self))
    }
    #endif
}
