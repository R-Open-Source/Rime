import Foundation
import SwiftUI

enum ShelfFilter: String, CaseIterable, Identifiable {
    case all = "全部", novels = "小说", comics = "漫画", marked = "书签", trash = "最近删除"
    var id: String { rawValue }
    func includes(_ book: Book) -> Bool {
        if book.trashed { return self == .trash }
        switch self {
        case .trash: return false
        case .all: return true
        case .novels: return !book.comic
        case .comics: return book.comic
        case .marked: return book.markCount > 0
        }
    }
}

@MainActor
final class BookStore: ObservableObject {
    let library: MobileLibrary
    @Published var books: [Book] = []
    @Published var filter: ShelfFilter = .all
    @Published var reading: Reading?
    @Published var busy = false
    @Published var syncing = false
    @Published var notice = ""
    @Published var recentlyRemoved: Book?
    #if !RIME_OFFLINE
    @Published var accountSheet = false
    @Published private(set) var connected = false
    @Published private(set) var remembered = false
    @Published private(set) var savingAccount = false
    @Published private(set) var account: ReignAccount?
    @Published private(set) var pending: ReignLogin?
    @Published var loginError = ""
    @Published private(set) var authorizing = false
    private var attempt = UUID()
    private var deferred: Task<Void, Never>?
    private var queued = false
    #endif
    private var resized = false
    private var layout = Layout(columns: 36, rows: 16)
    var shelf: [Book] { books.filter(filter.includes) }

    init() {
        // Keep the on-device library directory stable when upgrading from rRead.
        let folder = URL.applicationSupportDirectory.appendingPathComponent("rRead", isDirectory: true)
        library = MobileLibrary(root: folder.path)
        #if DEBUG && targetEnvironment(simulator)
        if let documents = ProcessInfo.processInfo.environment["RIME_UI_DOCUMENTS"] {
            importTestDocuments(documents)
            return
        }
        #endif
        home()
        #if !RIME_OFFLINE
        restoreLogin()
        #endif
    }

    private func work<T: Sendable>(_ job: @escaping @Sendable (MobileLibrary) throws -> T,
                                   apply: @escaping (T) -> Void) {
        guard !busy else { return }
        busy = true
        recentlyRemoved = nil
        notice = ""
        Task {
            do {
                let db = library
                let result = try await Task.detached(priority: .userInitiated) { try job(db) }.value
                apply(result)
            } catch {
                notice = error.localizedDescription
            }
            busy = false
            if resized {
                resized = false
                if let current = reading { open(current.book) }
            }
        }
    }

    func home() {
        work({ try $0.books() }) { books in
            self.reading = nil
            self.books = books
            self.schedule()
        }
    }

    #if DEBUG && targetEnvironment(simulator)
    // The XCTest runner owns its test resources. No example text ships in the app.
    private func importTestDocuments(_ documents: String) {
        work({ db in
            let files = try JSONDecoder().decode([[String]].self, from: Data(documents.utf8))
            let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            defer { try? FileManager.default.removeItem(at: dir) }
            for file in files where file.count == 2 {
                guard !file[0].isEmpty, (file[0] as NSString).lastPathComponent == file[0],
                      let data = Data(base64Encoded: file[1]) else { throw CocoaError(.fileReadCorruptFile) }
                let url = dir.appendingPathComponent(file[0]).appendingPathExtension("txt")
                try data.write(to: url)
                try db.importDocument(url)
            }
            return try db.books()
        }, apply: imported)
    }
    #endif

    private func imported(_ list: [Book]) {
        filter = .all
        books = list
        schedule()
    }

    func choose(_ url: URL) {
        work({ db in
            let scoped = url.startAccessingSecurityScopedResource()
            defer { if scoped { url.stopAccessingSecurityScopedResource() } }
            try db.importDocument(url)
            return try db.books()
        }, apply: imported)
    }

    #if !RIME_OFFLINE
    func beginLogin(address: String, pin: String, remember: Bool, tcpOnly: Bool,
                    device: ReignDevice?, offer: String) {
        guard !authorizing && pending == nil && account == nil else { return }
        loginError = ""
        authorizing = true
        let ticket = UUID()
        attempt = ticket
        Task {
            do {
                let auth = try await Task.detached { () throws -> ReignLogin in
                    if let device {
                        return try device.begin(offer: offer, pin: pin, address: address,
                                                remember: remember, tcpOnly: tcpOnly)
                    }
                    return try ReignLogin(address: address, pin: pin, platform: "ios",
                                          remember: remember, tcpOnly: tcpOnly)
                }.value
                guard ticket == attempt else {
                    Task.detached { auth.cancel() }
                    return
                }
                pending = auth
            } catch {
                if ticket == attempt { loginError = error.localizedDescription }
            }
            if ticket == attempt { authorizing = false }
        }
    }

    func approveLogin(username: String, password: String) {
        guard !authorizing, let auth = pending else { return }
        authorizing = true
        pending = nil
        let ticket = attempt
        let db = library
        loginError = ""
        Task {
            do {
                let session = try await Task.detached {
                    let session = try auth.approve(username: username, password: password)
                    if session.renewable() {
                        do {
                            try session.remember(library: db, vault: DeviceVault(), enabled: false)
                        } catch {
                            try? session.logout()
                            throw error
                        }
                    }
                    return session
                }.value
                guard ticket == attempt else {
                    Task.detached { try? session.logout() }
                    return
                }
                remembered = session.renewable()
                account = session
            } catch {
                if ticket == attempt { loginError = error.localizedDescription }
            }
            if ticket == attempt { authorizing = false }
        }
    }

    func cancelLogin() {
        attempt = UUID()
        if let auth = pending { Task.detached { auth.cancel() } }
        pending = nil
        authorizing = false
        loginError = ""
    }

    private func restoreLogin() {
        savingAccount = true
        let db = library
        Task {
            do {
                let restored = try await Task.detached {
                    try restoreAccount(library: db, platform: "ios", vault: DeviceVault())
                }.value
                if let restored {
                    account = restored.account
                    remembered = true
                    connected = restored.enabled
                }
            } catch { notice = error.localizedDescription }
            savingAccount = false
            if connected { schedule() }
        }
    }

    func preferences(remember: Bool, enable: Bool) {
        guard !savingAccount, !syncing, let account else { return }
        let db = library
        savingAccount = true
        loginError = ""
        deferred?.cancel()
        queued = false
        Task {
            do {
                try await Task.detached {
                    if remember { try account.remember(library: db, vault: DeviceVault(), enabled: enable) }
                    else { try account.forget() }
                }.value
                let start = !connected && enable
                remembered = remember
                connected = enable
                if start { accountSheet = false }
            } catch {
                loginError = error.localizedDescription
                if !accountSheet { notice = loginError }
            }
            savingAccount = false
            if connected && !accountSheet { schedule() }
        }
    }

    func logout() {
        guard !syncing, !savingAccount, let old = account else { return }
        deferred?.cancel()
        queued = false
        connected = false
        remembered = false
        account = nil
        accountSheet = false
        Task {
            do {
                try await Task.detached { try old.logout() }.value
                notice = "已退出 Reign，本机书库已保留"
            } catch { notice = error.localizedDescription }
        }
    }
    #endif

    func rename(_ book: Book, to title: String) {
        work({ db in
            try db.renameBook(id: book.id, title: title)
            return try db.books()
        }) { books in
            self.books = books
            self.schedule()
        }
    }

    func setTrashed(_ book: Book, _ trash: Bool) {
        work({ db in
            try db.setTrashed(id: book.id, trashed: trash)
            return try db.books()
        }) { books in
            self.books = books
            self.recentlyRemoved = trash ? book : nil
            if trash {
                self.notice = "已移至最近删除"
            } else if book.cloudOnly {
                self.notice = "已请求恢复，连接原同步服务器后下载"
            } else {
                self.filter = .all
                self.notice = "已恢复到书架"
            }
            self.schedule()
        }
    }

    func open(_ book: Book, at anchor: Anchor? = nil) {
        guard !book.trashed else { return }
        let previous = reading
        let dimensions = layout
        work({ try $0.open(book, at: anchor, layout: dimensions, previous: previous) }) { page in
            self.reading = page
            if previous == nil || anchor != nil { self.schedule() }
        }
    }

    func resize(_ next: Layout) {
        guard next != layout else { return }
        layout = next
        guard let current = reading, !current.book.comic else { return }
        if busy { resized = true } else { open(current.book) }
    }

    func mark() {
        guard let current = reading else { return }
        let at = current.pageBookmark?.position ?? current.page.position
        let name = current.book.comic ? "第 \(at.number) 页" : String(current.page.body.prefix(36))
        work({ db in
            try db.toggleBookmark(id: current.book.id, part: at.part, offset: at.offset, label: name)
            return try db.marks(current.book)
        }) { marks in
            self.reading?.marks = marks
            self.schedule()
        }
    }

    func resolve(local: Bool) {
        guard let id = reading?.book.id else { return }
        work({ db in
            try db.resolve(id: id, useLocal: local)
            return try db.books()
        }) { list in
            self.reading = nil
            self.imported(list)
        }
    }

    #if RIME_OFFLINE
    private func schedule() {}
    #else
    private func schedule() {
        guard connected else { return }
        deferred?.cancel()
        deferred = Task {
            if reading != nil { try? await Task.sleep(for: .milliseconds(1400)) }
            guard !Task.isCancelled else { return }
            sync()
        }
    }

    func sync() {
        guard connected, !savingAccount, let account else { return }
        if syncing { queued = true; return }
        syncing = true
        let db = library
        let id = reading?.book.id
        Task {
            do {
                let (newBooks, message) = try await Task.detached(priority: .utility) {
                    var status = ""
                    if let id {
                        try account.sendReading(library: db, id: id)
                    } else {
                        status = try db.transfer(to: account).summary
                    }
                    return (try db.books(), status)
                }.value
                if !busy && !queued {
                    if filter == .trash, books.contains(where: { $0.cloudOnly }),
                       !newBooks.contains(where: { $0.trashed }) { filter = .all }
                    books = newBooks
                    if let current = reading, let book = books.first(where: { $0.id == current.book.id }) {
                        reading?.book = book
                    }
                    if let old = recentlyRemoved, !books.contains(where: { $0.id == old.id && $0.trashed }) {
                        recentlyRemoved = nil
                    }
                    if !message.isEmpty && recentlyRemoved == nil { notice = message }
                }
            } catch {
                notice = "待同步 · \(error.localizedDescription)"
            }
            syncing = false
            if queued { queued = false; sync() }
        }
    }
    #endif
}
