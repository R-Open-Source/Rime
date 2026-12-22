import XCTest

final class ReaderUITests: XCTestCase {
    func testReadBookmarkAndRestart() {
        let app = XCUIApplication()
        app.launch()
        let sample = app.buttons["sample-0"]
        if sample.waitForExistence(timeout: 4) { sample.tap() }
        tap("resume", in: app)
        tap("contents", in: app)
        tap("chapter-1", in: app)
        XCTAssertTrue(app.staticTexts["第二章  钥匙"].waitForExistence(timeout: 8))
        if app.buttons["mark"].waitForExistence(timeout: 2) { tap("mark", in: app) }
        XCTAssertTrue(app.buttons["unmark"].waitForExistence(timeout: 8))
        tap("shelf", in: app)
        XCTAssertTrue(app.buttons["resume"].waitForExistence(timeout: 8))
        app.terminate()
        app.launch()
        tap("resume", in: app)
        XCTAssertTrue(app.staticTexts["第二章  钥匙"].waitForExistence(timeout: 8))
        XCTAssertTrue(app.buttons["unmark"].waitForExistence(timeout: 8))
    }

    private func tap(_ name: String, in app: XCUIApplication) {
        let item = app.buttons[name]
        XCTAssertTrue(item.waitForExistence(timeout: 10), "Missing \(name)")
        item.tap()
    }
}
