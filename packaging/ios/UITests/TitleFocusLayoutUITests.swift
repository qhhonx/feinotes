import XCTest

final class TitleFocusLayoutUITests: XCTestCase {
    func testTitleFocusDoesNotMoveTheDocument() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        let title = "Title layout " + UUID().uuidString.prefix(6)
        let body = "Body position reference"
        let fixtures = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: fixtures, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: fixtures) }
        try "<title>\(title)</title><p>\(body)</p>".write(
            to: fixtures.appendingPathComponent("title.xml"), atomically: true, encoding: .utf8)
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        app.launchEnvironment["FEI_MOBILE_QA_FIXTURES"] = fixtures.path
        app.launchEnvironment["FEI_QA_WINDOW_CONTINUITY"] = "1"
        app.launchArguments += ["-AppleLanguages", "(en)", "-AppleLocale", "en_US"]
        XCUIDevice.shared.orientation = .portrait
        app.launch()

        let surface = app.otherElements["fei.editor.surface"].firstMatch
        let list = app.tables["fei.notes.list"].firstMatch
        if surface.exists && !list.isHittable { app.navigationBars.buttons["BackButton"].firstMatch.tap() }
        let row = list.cells.containing(.staticText, identifier: String(title)).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 20), app.debugDescription)
        row.tap()
        XCTAssertTrue(surface.waitForExistence(timeout: 10))
        func probe() -> [String: Any] {
            guard let value = surface.value as? String else { return [:] }
            return (try? JSONSerialization.jsonObject(with: Data(value.utf8))) as? [String: Any] ?? [:]
        }
        func bodyRect() -> [CGFloat]? {
            let blocks = probe()["blocks"] as? [[String: Any]]
            return blocks?.first { ($0["text"] as? String) == body }?["rect"] as? [CGFloat]
        }
        func head() -> [String: Any]? {
            (probe()["selection"] as? [String: Any])?["head"] as? [String: Any]
        }
        func wait(_ message: String, _ condition: @escaping () -> Bool) {
            let expectation = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in condition() }, object: nil)
            XCTAssertEqual(XCTWaiter.wait(for: [expectation], timeout: 8), .completed, message)
        }
        func tap(_ x: CGFloat, _ y: CGFloat) {
            surface.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: x, dy: y)).tap()
        }
        wait("Document geometry is available") { bodyRect()?.count == 4 }
        let initial = try XCTUnwrap(bodyRect())
        tap(initial[0] + 14, initial[1] + initial[3] / 2)
        let welcome = app.buttons["Continue"].firstMatch
        if welcome.exists && welcome.isHittable {
            welcome.tap()
            tap(initial[0] + 14, initial[1] + initial[3] / 2)
        }
        let keyboard = app.keyboards.firstMatch
        wait("Body selected with keyboard") { (head()?["block"] as? Int ?? 0) != 0 && keyboard.isHittable }
        let before = try XCTUnwrap(bodyRect())
        tap(before[0] + 14, before[1] - 32)
        wait("Title selected") { head()?["block"] as? Int == 0 }
        let focused = try XCTUnwrap(bodyRect())
        XCTAssertEqual(focused[1], before[1], accuracy: 2, "Title focus must not add a row above the document")
        let oldOffset = try XCTUnwrap(head()?["offset"] as? Int)
        keyboard.keys["x"].tap()
        wait("A key is inserted into the title") { head()?["block"] as? Int == 0 && head()?["offset"] as? Int == oldOffset + 1 }
        let typed = try XCTUnwrap(bodyRect())
        XCTAssertEqual(typed[1], before[1], accuracy: 2, "Typing a single-line title keeps the body in place")
        tap(typed[0] + 14, typed[1] + typed[3] / 2)
        wait("Focus returns to the body") { (head()?["block"] as? Int ?? 0) != 0 }
        XCTAssertEqual(try XCTUnwrap(bodyRect())[1], before[1], accuracy: 2)
        print("TITLE_FOCUS_BODY_Y=\(before[1]),\(focused[1]),\(typed[1])")
    }
}
