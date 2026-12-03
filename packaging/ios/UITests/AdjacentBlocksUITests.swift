import XCTest

final class AdjacentBlocksUITests: XCTestCase {
    private let app = XCUIApplication()
    private let title = "QA Adjacent " + UUID().uuidString.prefix(6)
    private var surface: XCUIElement { app.otherElements["fei.editor.surface"] }
    private var blockMenu: XCUIElement { app.tables["fei.block.controls"] }
    private var keyboard: XCUIElement { app.keyboards.firstMatch }

    private struct Row: Decodable { let kind: String; let text: String; let rect: [Double] }
    private struct Probe: Decodable { let blocks: [Row] }

    private var probe: Probe? {
        guard surface.exists, let value = surface.value as? String else { return nil }
        return try? JSONDecoder().decode(Probe.self,from: Data(value.utf8))
    }

    private var shape: [String] {
        probe?.blocks.compactMap { row in
            if row.kind.hasPrefix("Image {") { return "<image>" }
            return row.text.isEmpty ? nil : row.text
        } ?? []
    }

    private func wait(_ reason: String, _ condition: @escaping () -> Bool, file: StaticString = #filePath, line: UInt = #line) {
        let pending = XCTNSPredicateExpectation(predicate: NSPredicate { _,_ in condition() },object: nil)
        XCTAssertEqual(XCTWaiter.wait(for: [pending],timeout: 12),.completed,reason,file: file,line: line)
    }

    private func button(_ id: String) -> XCUIElement? {
        app.buttons.matching(identifier: id).allElementsBoundByIndex.first { $0.isHittable && $0.isEnabled }
    }

    private func press(_ id: String, file: StaticString = #filePath, line: UInt = #line) throws {
        wait(id, { self.button(id) != nil },file: file,line: line)
        try XCTUnwrap(button(id),file: file,line: line).tap()
    }

    private func tapRow(_ text: String, x: Double = 8) throws {
        wait("Visible row \(text)") { self.probe?.blocks.contains { $0.text == text } == true }
        let row = try XCTUnwrap(probe?.blocks.first { $0.text == text })
        surface.coordinate(withNormalizedOffset: .zero)
            .withOffset(CGVector(dx: row.rect[0]+x,dy: row.rect[1]+row.rect[3]/2)).tap()
        if let welcome = button("Continue") { welcome.tap() }
    }

    private func seed() throws -> URL {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let samples = root.appendingPathComponent("samples")
        try FileManager.default.createDirectory(at: samples,withIntermediateDirectories: true)
        let picture = UIGraphicsImageRenderer(size: CGSize(width: 144,height: 60)).pngData { context in
            UIColor.systemBlue.setFill(); context.fill(CGRect(x: 0,y: 0,width: 144,height: 60))
        }
        try picture.write(to: samples.appendingPathComponent("image.png"))
        try """
        <title>\(title)</title><p>Before selection</p><h2>Selected heading</h2><p>Selected paragraph</p><ul><li>List parent<ul><li>List child one</li><li>List child two</li></ul></li></ul><img path="@image.png@" width="144"/><p>After selection</p>
        """.write(to: root.appendingPathComponent("blocks.xml"),atomically: true,encoding: .utf8)
        app.launchEnvironment["FEI_MOBILE_QA_FIXTURES"] = root.path
        return root
    }

    private func openNote() {
        let list = app.tables["fei.notes.list"].firstMatch
        XCTAssertTrue(list.waitForExistence(timeout: 25))
        let note = list.cells.containing(.staticText,identifier: title).firstMatch
        if !note.isHittable || note.frame.maxY > list.frame.maxY-5 {
            list.swipeDown()
            let search = app.searchFields["fei.notes.search-field"].firstMatch
            XCTAssertTrue(search.waitForExistence(timeout: 8))
            search.tap()
            search.typeText(title)
            if app.keyboards.buttons["Search"].exists { app.keyboards.buttons["Search"].tap() }
            wait("The synthetic document is available") { note.isHittable }
        }
        note.tap()
        XCTAssertTrue(surface.waitForExistence(timeout: 10))
        wait("The synthetic document has opened") { self.shape.contains("Selected heading") }
    }

    private func tapMenu(_ title: String) {
        let item = app.descendants(matching: .any).matching(identifier: title).firstMatch
        XCTAssertTrue(item.waitForExistence(timeout: 10),title)
        item.tap()
    }

    private func tapImage() throws {
        let image = try XCTUnwrap(probe?.blocks.first { $0.kind.hasPrefix("Image {") })
        surface.coordinate(withNormalizedOffset: .zero)
            .withOffset(CGVector(dx: image.rect[0]+image.rect[2]/2,dy: image.rect[1]+image.rect[3]/2)).tap()
    }

    private func shot(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    func testPhoneAdjacentBlocks() throws { try exercise(pad: false) }
    func testPadAdjacentBlocks() throws { try exercise(pad: true) }

    func testPhoneRangeToolbarAfterRotation() throws {
        continueAfterFailure = false
        XCUIDevice.shared.orientation = .portrait
        defer { XCUIDevice.shared.orientation = .portrait }
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        let fixture = try seed()
        defer { try? FileManager.default.removeItem(at: fixture) }
        app.launchArguments += ["-AppleLanguages","(en)","-AppleLocale","en_US"]
        app.launch()
        if !shape.contains("Selected heading") { openNote() }
        let before = ["Before selection","Selected heading","Selected paragraph","List parent",
            "List child one","List child two","<image>","After selection"]
        let moved = ["Before selection","After selection"] + before.dropFirst().dropLast()
        wait("Original document order") { self.shape == before }

        try press("fei.more")
        tapMenu("Editing and formatting")
        tapMenu("Select blocks")
        try tapRow("Selected heading")
        try tapImage()
        let status = app.staticTexts["fei.edit.block-range-status"]
        wait("Four blocks selected") { status.label == "4 blocks selected" }

        let portraitWidth = surface.frame.width
        XCUIDevice.shared.orientation = .landscapeLeft
        wait("The wider editor keeps the same selection and visible toolbar") {
            self.surface.frame.width > portraitWidth + 80 && status.label == "4 blocks selected"
                && self.button("fei.edit.block-range-done") != nil && !self.blockMenu.exists
        }
        shot("08-landscape-range-toolbar")
        try press("fei.edit.block-range-down")
        wait("The selected group reaches the document boundary") {
            status.label == "4 blocks selected" && self.button("fei.edit.block-range-down") == nil
        }
        try press("fei.edit.block-range-done")
        wait("Finishing range picking removes the range toolbar") { !status.exists && !self.keyboard.exists }
        shot("09-landscape-range-finished")
        XCUIDevice.shared.orientation = .portrait
        wait("The moved blocks remain in portrait") { self.surface.frame.width < portraitWidth + 10 && self.shape == moved }
        try press("fei.edit.undo")
        wait("One undo restores the complete original order") { self.shape == before }
        shot("10-rotation-undone")
    }

    private func exercise(pad: Bool) throws {
        continueAfterFailure = false
        XCUIDevice.shared.orientation = pad ? .landscapeLeft : .portrait
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        let fixture = try seed()
        defer { try? FileManager.default.removeItem(at: fixture) }
        app.launchArguments += ["-AppleLanguages","(en)","-AppleLocale","en_US"]
        app.launch()
        if !shape.contains("Selected heading") { openNote() }
        let before = ["Before selection","Selected heading","Selected paragraph","List parent",
            "List child one","List child two","<image>","After selection"]
        let moved = ["Before selection","After selection"] + before.dropFirst().dropLast()
        wait("All blocks are visible in their original order") { self.shape == before }
        shot("01-original-document")
        try tapRow("Selected heading")
        XCTAssertTrue(keyboard.waitForExistence(timeout: 10))
        try press("fei.edit.block-actions")
        XCTAssertTrue(blockMenu.waitForExistence(timeout: 8))
        try press("fei.block.done")
        wait("Closing the single-block panel restores the same editing session") { !self.blockMenu.exists && self.keyboard.isHittable }

        shot("01a-caret-and-select-block")
        try press("fei.context.select-current-block")
        let status = app.staticTexts["fei.edit.block-range-status"]
        wait("The first paragraph becomes the anchor only after choosing Select block") {
            status.label == "Tap the last block" && !self.blockMenu.exists && self.shape == before
        }
        try tapImage()
        wait("The image tap includes four whole blocks") {
            status.label == "4 blocks selected" && !self.blockMenu.exists && self.shape == before
        }
        shot("02-four-block-selection")
        try press("fei.edit.block-range-down")
        wait("The group moves in view and the document boundary disables another down move") {
            status.label == "4 blocks selected" && self.button("fei.edit.block-range-down") == nil && self.shape == moved
        }
        shot("03-moved-range-at-document-end")
        try press("fei.edit.block-range-done")
        wait("Finishing selection returns to the visible document") { !status.exists && !self.keyboard.exists && self.shape == moved }
        shot("04-moved-document")
        try press("fei.edit.undo")
        wait("One undo restores the exact document") { self.shape == before }
        shot("05-undone-document")

        let undo = try XCTUnwrap(button("fei.edit.undo"))
        undo.press(forDuration: 0.8)
        let redo = app.descendants(matching: .any).matching(identifier: "Redo").firstMatch
        XCTAssertTrue(redo.waitForExistence(timeout: 10))
        redo.tap()
        wait("Redo restores the exact moved document") { self.shape == moved }

        app.switchToReadingMode()
        try tapRow("Selected paragraph")
        wait("Reading mode excludes the block command") { self.button("fei.edit.block-actions") == nil && !self.keyboard.exists }
        try press("fei.more")
        XCTAssertFalse(app.descendants(matching: .any).matching(identifier: "Select blocks").firstMatch.exists)
        surface.coordinate(withNormalizedOffset: CGVector(dx: 0.85,dy: 0.7)).tap()
        XCTAssertEqual(shape,moved)
        shot("06-reading-mode")
        app.terminate()
        app.launchEnvironment.removeValue(forKey: "FEI_MOBILE_QA_FIXTURES")
        app.launch()
        if !shape.contains("Selected heading") { openNote() }
        wait("Reopening preserves the move, list children and image") { self.shape == moved }

        app.switchToEditingMode()
        try tapRow("Selected paragraph",x: 55)
        wait("Editing focuses the keyboard") { self.keyboard.isHittable }
        try press("fei.edit.styles")
        try press("fei.edit.full-format")
        let styles = app.tables["fei.format.controls"]
        XCTAssertTrue(styles.waitForExistence(timeout: 8))
        styles.buttons["fei.format.quick.heading3"].tap()
        try press("fei.format.done")
        wait("Finishing format restores the original keyboard") { self.keyboard.isHittable }
        let key = keyboard.keys.matching(NSPredicate(format: "label IN %@",["z","Z"])).firstMatch
        XCTAssertTrue(key.isHittable)
        key.tap()
        wait("Typing after formatting stays in the same paragraph") {
            self.probe?.blocks.contains { $0.kind.hasPrefix("Heading { level: 3")
                && $0.text.filter { $0.lowercased() != "z" } == "Selected paragraph"
                && $0.text.count == "Selected paragraph".count + 1 } == true
        }
        shot("07-format-and-resume-typing")
    }
}
