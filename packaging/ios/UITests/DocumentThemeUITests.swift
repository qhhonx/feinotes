import XCTest

final class DocumentThemeUITests: XCTestCase {
    func testChooseAndResetTheme() {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments += ["-AppleLanguages", "(en)"]
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        let pad = UIDevice.current.userInterfaceIdiom == .pad
        XCUIDevice.shared.orientation = pad ? .landscapeLeft : .portrait
        app.launch()
        let create = app.buttons["fei.new"].firstMatch
        XCTAssertTrue(create.waitForExistence(timeout: 20))
        create.tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 8))
        app.typeText("Weekend reading\nA document with its own theme.")
        let more = app.buttons["fei.more"].firstMatch
        func openThemes() {
            XCTAssertTrue(more.waitForExistence(timeout: 8))
            more.tap()
            let menu = app.buttons.matching(NSPredicate(format: "label IN %@", ["Document theme", "文档主题"])).firstMatch
            XCTAssertTrue(menu.waitForExistence(timeout: 6), app.debugDescription)
            menu.tap()
            XCTAssertTrue(app.buttons["Obsidian"].waitForExistence(timeout: 5))
        }
        func capture(_ name: String) {
            let image = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
            image.name = (pad ? "iPad-" : "iPhone-") + name
            image.lifetime = .keepAlways
            add(image)
        }
        openThemes()
        capture("theme-menu")
        app.buttons["Obsidian"].tap()
        XCTAssertFalse(app.buttons["Obsidian"].exists)
        capture("obsidian")
        openThemes()
        XCTAssertTrue(app.buttons["Obsidian"].isSelected)
        app.buttons.matching(NSPredicate(format: "label IN %@", ["Use default", "跟随默认"])).firstMatch.tap()
        openThemes()
        XCTAssertFalse(app.buttons["Obsidian"].isSelected)
    }
}
