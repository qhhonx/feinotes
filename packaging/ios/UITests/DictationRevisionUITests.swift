import XCTest

#if targetEnvironment(simulator)
final class DictationRevisionUITests: XCTestCase {
    func testSecondSentenceRevisionPreservesCaretAndSuffix() {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        app.launchEnvironment["FEI_QA_DICTATION_REVISION"] = "1"
        app.launch()
        let create = app.buttons["fei.new"]
        XCTAssertTrue(create.waitForExistence(timeout: 20))
        create.tap()
        XCTAssertTrue(app.buttons["fei.more"].waitForExistence(timeout: 10))
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.30, dy: 0.28)).tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 10))
        app.typeText("Q")

        let input = app.otherElements["fei.editor.surface"].firstMatch.textViews.firstMatch
        let expected = "Q😀" + String(repeating: "甲", count: 13) + "、" + String(repeating: "乙", count: 15) + "。"
        let revised = XCTNSPredicateExpectation(predicate: NSPredicate(format: "label == %@", "32,32,33,33"), object: input)
        XCTAssertEqual(XCTWaiter.wait(for: [revised], timeout: 8), .completed, "UTF-16 carets: " + input.label)
        XCTAssertEqual(input.value as? String, expected)
        app.typeText("X")
        XCTAssertEqual(input.value as? String, expected + "X")
        app.typeText(XCUIKeyboardKey.delete.rawValue)
        XCTAssertEqual(input.value as? String, expected)
    }
}
#endif
