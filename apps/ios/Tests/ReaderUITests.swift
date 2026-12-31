import UIKit
import XCTest

final class ReaderUITests: XCTestCase {
    func testReadBookmarkAndRestart() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        addTeardownBlock { [weak self] in
            guard (self?.testRun?.failureCount ?? 0) > 0, app.state == .runningForeground else { return }
            // Inspect a single immutable snapshot. Fetching a live element at
            // each index can time out again while a menu or sheet disappears.
            guard let root = try? app.snapshot() else { return }
            var pending = [root]
            var controls: [String] = []
            while controls.count < 35, let node = pending.popLast() {
                if node.elementType == .keyboard { continue }
                if node.elementType == .button || node.elementType == .menuItem {
                    controls.append("\(node.identifier) [\(node.label.prefix(40))]")
                }
                pending.append(contentsOf: node.children.reversed())
            }
            print("Rime controls", controls)
        }
        app.launchArguments = ["-AppleLanguages", "(zh-Hans)", "-AppleLocale", "zh_CN"]
        app.launch()
        // Cold launches can spend time in the loading state. Select a branch
        // only after observing one of the two actual shelf actions.
        let shelfAction = app.buttons.matching(NSPredicate(
            format: "identifier == %@ OR identifier BEGINSWITH %@", "import-first", "book-"
        )).firstMatch
        waitForTapTarget(shelfAction, name: "书架", timeout: 60)
        if shelfAction.identifier == "import-first" {
            XCTAssertFalse(app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH %@", "book-")).firstMatch.exists)
            #if RIME_OFFLINE
            XCTAssertFalse(app.buttons["connect"].exists)
            #else
            tap("connect", in: app)
            XCTAssertTrue(app.textFields["reign-issuer"].waitForExistence(timeout: 8))
            XCTAssertTrue(app.textFields["reign-pin"].exists)
            XCTAssertTrue(app.buttons["reign-scan"].exists)
            XCTAssertFalse(app.secureTextFields["reign-password"].exists)
            tap("reign-done", in: app)
            #endif
            tap("about", in: app)
            tap("about-done", in: app)
            waitForTapTarget(app.buttons["import-first"], name: "选择文件")
        } else {
            XCTAssertTrue(shelfAction.identifier.hasPrefix("book-"))
        }
        app.terminate()
        let docs = try [("风过芦原", "reeds"), ("山线来信", "mountain-line"), ("末班渡船", "last-ferry")].map { title, file in
            let path = try XCTUnwrap(Bundle(for: ReaderUITests.self).url(forResource: file, withExtension: "txt"))
            return [title, try Data(contentsOf: path).base64EncodedString()]
        }
        app.launchEnvironment["RIME_UI_DOCUMENTS"] = String(decoding: try JSONEncoder().encode(docs), as: UTF8.self)
        app.launch()
        openFromShelf(title: "末班渡船", in: app)
        tap("contents", in: app)
        tap("chapter-1", in: app)
        XCTAssertTrue(app.staticTexts["第二章  钥匙"].waitForExistence(timeout: 8))
        if app.buttons["mark"].waitForExistence(timeout: 2) { tap("mark", in: app) }
        XCTAssertTrue(app.buttons["unmark"].waitForExistence(timeout: 8))
        capture("reading")
        tap("contents", in: app)
        XCTAssertTrue(app.buttons["chapter-1"].waitForExistence(timeout: 8))
        capture("contents")
        tap("chapter-1", in: app)
        tap("shelf", in: app)
        let current = bookButton("末班渡船", in: app)
        waitForTapTarget(current, name: "末班渡船")
        let bookID = current.identifier
        let more = "more-" + String(bookID.dropFirst("book-".count))
        XCTAssertFalse(app.buttons["resume"].exists)
        capture("shelf")
        control(more, in: app).tap()
        control("rename-book", label: "重命名", in: app).tap()
        tap("clear-title", in: app)
        let field = app.textFields["title-field"]
        XCTAssertTrue(field.waitForExistence(timeout: 8))
        field.tap()
        field.typeText("Ferry")
        tap("save-title", in: app)
        let renamed = app.buttons.matching(NSPredicate(
            format: "identifier == %@ AND label CONTAINS[c] %@", bookID, "Ferry"
        )).firstMatch
        waitForTapTarget(renamed, name: "改名后的书")
        func showRemoval() {
            let menu = control(more, in: app)
            waitForTapTarget(menu, name: more)
            menu.tap()
            control("delete-book", label: "删除", in: app).tap()
            waitForTapTarget(app.buttons["confirm-trash"], name: "移至最近删除")
            XCTAssertEqual(app.staticTexts["trash-book-title"].label, "Ferry")
        }
        showRemoval()
        tap("cancel-trash", in: app)
        waitForTapTarget(renamed, name: "取消后原书可读")
        XCTAssertFalse(app.buttons["undo-trash"].exists)
        showRemoval()
        app.buttons["confirm-trash"].tap()
        waitForTapTarget(app.buttons["undo-trash"], name: "撤销删除")
        XCTAssertFalse(renamed.exists)
        let trash = app.buttons["filter-trash"]
        waitForTapTarget(trash, name: "最近删除")
        trash.tap()
        tap("restore-book", in: app)
        waitForTapTarget(renamed, name: "已恢复的书")
        app.terminate()
        app.launchEnvironment.removeValue(forKey: "RIME_UI_DOCUMENTS")
        app.launch()
        openFromShelf(title: "Ferry", in: app)
        XCTAssertTrue(app.staticTexts["第二章  钥匙"].waitForExistence(timeout: 8))
        XCTAssertTrue(app.buttons["unmark"].waitForExistence(timeout: 8))
    }

    private func waitForTapTarget(_ element: XCUIElement, name: String, timeout: TimeInterval = 25) {
        // The accessibility tree can contain the button before the new window
        // or menu transition has finished. Wait for a real hit target.
        let ready = XCTNSPredicateExpectation(predicate: NSPredicate { value, _ in
            guard let button = value as? XCUIElement else { return false }
            return button.exists && button.isEnabled && button.isHittable
        }, object: element)
        #if targetEnvironment(simulator) && arch(x86_64)
        // A single AX snapshot on the Intel simulator can consume the
        // 25-second polling budget. Leave time for a fresh, hittable snapshot.
        let start = Date()
        let result = XCTWaiter.wait(for: [ready], timeout: max(75, timeout))
        let elapsed = Date().timeIntervalSince(start)
        if elapsed >= 8 {
            print("Rime slow UI query \(name) after \(Int(elapsed))s, completed \(result == .completed)")
        }
        #else
        let result = XCTWaiter.wait(for: [ready], timeout: timeout)
        #endif
        XCTAssertEqual(result, .completed, "Control did not become tappable: \(name)")
    }

    private func bookButton(_ title: String, in app: XCUIApplication) -> XCUIElement {
        app.buttons.matching(NSPredicate(
            format: "identifier BEGINSWITH %@ AND label CONTAINS[c] %@", "book-", title
        )).firstMatch
    }

    private func openFromShelf(title: String, in app: XCUIApplication) {
        let book = bookButton(title, in: app)
        waitForTapTarget(book, name: title)
        book.tap()
        XCTAssertTrue(app.buttons["shelf"].waitForExistence(timeout: 20),
                      "The reader did not open after selecting \(title)")
        waitForTapTarget(app.buttons["contents"], name: "目录")
    }

    // SwiftUI menus can use different element types on iPhone and iPad.
    private func control(_ identifier: String, label: String? = nil, in app: XCUIApplication) -> XCUIElement {
        let item = app.descendants(matching: .any).matching(
            NSPredicate(format: "identifier == %@ OR label == %@", identifier, label ?? identifier)
        ).firstMatch
        XCTAssertTrue(item.waitForExistence(timeout: 12), "Missing control \(identifier)")
        return item
    }

    private func tap(_ name: String, in app: XCUIApplication) {
        let item = app.buttons[name]
        XCTAssertTrue(item.waitForExistence(timeout: 12), "Missing \(name)")
        item.tap()
    }

    private func capture(_ name: String) {
        guard let jpeg = XCUIScreen.main.screenshot().image.jpegData(compressionQuality: 0.98) else {
            return XCTFail("Screenshot encoding failed")
        }
        let attachment = XCTAttachment(data: jpeg, uniformTypeIdentifier: "public.jpeg")
        attachment.name = "Rime-\(name)"
        attachment.lifetime = .keepAlways
        add(attachment)
    }
}
