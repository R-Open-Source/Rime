import UIKit
import XCTest

final class ReaderUITests: XCTestCase {
    func testReadBookmarkAndRestart() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["-AppleLanguages", "(zh-Hans)", "-AppleLocale", "zh_CN"]
        app.launch()
        let empty = app.buttons["import-first"]
        if empty.waitForExistence(timeout: 5) {
            XCTAssertFalse(app.buttons["resume"].exists)
            tap("about", in: app)
            tap("about-done", in: app)
            XCTAssertTrue(empty.waitForExistence(timeout: 5))
            app.terminate()
        } else {
            XCTAssertTrue(app.buttons["resume"].waitForExistence(timeout: 5))
            app.terminate()
        }
        let docs = try [("风过芦原", "reeds"), ("山线来信", "mountain-line"), ("末班渡船", "last-ferry")].map { title, file in
            let path = try XCTUnwrap(Bundle(for: ReaderUITests.self).url(forResource: file, withExtension: "txt"))
            return [title, try Data(contentsOf: path).base64EncodedString()]
        }
        app.launchEnvironment["RREAD_UI_DOCUMENTS"] = String(decoding: try JSONEncoder().encode(docs), as: UTF8.self)
        app.launch()
        tap("resume", in: app)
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
        XCTAssertTrue(app.buttons["resume"].waitForExistence(timeout: 8))
        capture("shelf")
        tap("resume-more", in: app)
        menuItem("rename-book", label: "重命名", in: app)
        tap("clear-title", in: app)
        let field = app.textFields["title-field"]
        XCTAssertTrue(field.waitForExistence(timeout: 8))
        field.tap()
        field.typeText("Ferry")
        tap("save-title", in: app)
        let renamed = app.buttons.matching(NSPredicate(format: "label CONTAINS[c] %@", "Ferry")).firstMatch
        XCTAssertTrue(renamed.waitForExistence(timeout: 8))
        tap("resume-more", in: app)
        menuItem("delete-book", label: "删除", in: app)
        let confirm = app.alerts.buttons["移至最近删除"]
        XCTAssertTrue(confirm.waitForExistence(timeout: 8))
        confirm.tap()
        XCTAssertTrue(app.buttons["undo-trash"].waitForExistence(timeout: 8))
        let trash = app.segmentedControls.buttons["最近删除"]
        XCTAssertTrue(trash.waitForExistence(timeout: 8))
        trash.tap()
        tap("restore-book", in: app)
        XCTAssertTrue(renamed.waitForExistence(timeout: 8))
        app.terminate()
        app.launchEnvironment.removeValue(forKey: "RREAD_UI_DOCUMENTS")
        app.launch()
        tap("resume", in: app)
        XCTAssertTrue(app.staticTexts["第二章  钥匙"].waitForExistence(timeout: 8))
        XCTAssertTrue(app.buttons["unmark"].waitForExistence(timeout: 8))
    }

    private func menuItem(_ identifier: String, label: String, in app: XCUIApplication) {
        let item = app.descendants(matching: .any).matching(
            NSPredicate(format: "identifier == %@ OR label == %@", identifier, label)
        ).firstMatch
        XCTAssertTrue(item.waitForExistence(timeout: 8))
        item.tap()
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
        attachment.name = "rRead-\(name)"
        attachment.lifetime = .keepAlways
        add(attachment)
    }
}
