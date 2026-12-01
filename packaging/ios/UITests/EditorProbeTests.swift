import XCTest

final class EditorProbeTests: XCTestCase {
    private func shot(_ name: String) {
        let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    private func gone(_ element: XCUIElement) {
        XCTAssertTrue(NSPredicate(format: "exists == false").evaluate(with: element) ||
            XCTWaiter.wait(for: [XCTNSPredicateExpectation(predicate: NSPredicate(format: "exists == false"), object: element)], timeout: 5) == .completed)
    }

    func testToolbarDocumentCommentPersistsAndReopens() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        XCUIDevice.shared.orientation = UIDevice.current.userInterfaceIdiom == .pad ? .landscapeLeft : .portrait
        app.launchArguments += ["-AppleLanguages", "(en)", "-AppleLocale", "en_US"]
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        let fixtures = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: fixtures, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: fixtures) }
        let title = "Comments QA " + String(UUID().uuidString.prefix(7))
        try "<title>\(title)</title><p>Synthetic document for review.</p>"
            .write(to: fixtures.appendingPathComponent("review.xml"), atomically: true, encoding: .utf8)
        app.launchEnvironment["FEI_MOBILE_QA_FIXTURES"] = fixtures.path
        let toolbar = app.buttons["fei.note.comments"].firstMatch
        func openDocument() {
            let row = app.tables["fei.notes.list"].firstMatch.cells.containing(.staticText, identifier: title).firstMatch
            XCTAssertTrue(row.waitForExistence(timeout: 15), app.debugDescription)
            row.tap()
            XCTAssertTrue(toolbar.waitForExistence(timeout: 8), app.debugDescription)
        }
        app.launch()
        openDocument()
        func showComments() {
            toolbar.tap()
            XCTAssertTrue(app.tables["fei.comments.list"].waitForExistence(timeout: 6), app.debugDescription)
        }
        let text = "Synthetic discussion"
        shot("comment-toolbar")
        let more = app.buttons["fei.more"]
        more.tap()
        let find = app.buttons.matching(NSPredicate(format: "label IN %@", ["Find in document", "文档内查找"])).firstMatch
        XCTAssertTrue(find.waitForExistence(timeout: 6), app.debugDescription)
        XCTAssertFalse(app.buttons["Comment on current content"].exists)
        shot("document-more")
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.35, dy: 0.88)).tap()
        gone(find)
        showComments()
        app.buttons["fei.comments.new"].tap()
        let field = app.textViews["fei.comments.input"]
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        XCTAssertTrue(app.navigationBars["Add document annotation"].exists)
        XCTAssertEqual(app.buttons["fei.comments.send"].label, "Add")
        field.typeText(text)
        shot("comments-compose")
        app.buttons["fei.comments.send"].tap()
        XCTAssertTrue(app.staticTexts[text].waitForExistence(timeout: 8), app.debugDescription)
        shot("comments-thread")
        let comment = app.tables["fei.comments.list"].cells.containing(.staticText, identifier: text).firstMatch
        XCTAssertFalse(app.buttons["fei.comments.edit"].exists)
        XCTAssertFalse(app.buttons["fei.comments.delete"].exists)
        comment.press(forDuration: 0.85)
        XCTAssertTrue(app.buttons["Edit"].firstMatch.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertTrue(app.buttons["Delete"].firstMatch.exists)
        shot("comments-context-menu")
        let resolve = app.buttons["Archive"].firstMatch
        XCTAssertTrue(resolve.waitForExistence(timeout: 5), app.debugDescription)
        resolve.tap()
        gone(app.staticTexts[text])
        let filter = app.segmentedControls["fei.comments.filter"]
        let resolved = filter.buttons.matching(NSPredicate(format: "label IN %@", ["Archived", "已归档"])).firstMatch
        resolved.tap()
        XCTAssertTrue(app.staticTexts[text].waitForExistence(timeout: 5))
        let done = app.navigationBars.buttons["fei.comments.close"].firstMatch
        done.tap()
        app.terminate()
        app.launch()
        openDocument()
        showComments()
        resolved.tap()
        XCTAssertTrue(app.staticTexts[text].waitForExistence(timeout: 6))
        shot("comments-reopened")
    }

    func testBoardAndTableCommentsUseNativeContext() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        XCUIDevice.shared.orientation = UIDevice.current.userInterfaceIdiom == .pad ? .landscapeLeft : .portrait
        app.launchArguments += ["-AppleLanguages", "(en)", "-AppleLocale", "en_US"]
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        let fixtures = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: fixtures, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: fixtures) }
        let token = String(UUID().uuidString.prefix(6))
        let boardTitle = "Board comments " + token
        let tableTitle = "Table comments " + token
        let board = """
        <title>\(boardTitle)</title>
        <whiteboard type="excalidraw" height="220">{"elements":[{"id":"item","type":"rectangle","x":0,"y":0,"width":180,"height":70,"strokeColor":"#1e1e1e","backgroundColor":"#a5d8ff","fillStyle":"solid","strokeWidth":2,"roughness":0,"opacity":100}],"files":{}}</whiteboard>
        <p>Product review board</p>
        """
        let table = """
        <title>\(tableTitle)</title>
        <table><tbody><tr><td><p>Owner</p></td><td><p>Open slot</p></td></tr><tr><td><p>Layout</p></td><td><p>Ready</p></td></tr></tbody></table>
        <p>Review next steps</p>
        """
        try board.write(to: fixtures.appendingPathComponent("board.xml"), atomically: true, encoding: .utf8)
        try table.write(to: fixtures.appendingPathComponent("table.xml"), atomically: true, encoding: .utf8)
        app.launchEnvironment["FEI_MOBILE_QA_FIXTURES"] = fixtures.path
        app.launch()

        let surface = app.otherElements["fei.editor.surface"].firstMatch
        let list = app.tables["fei.notes.list"].firstMatch
        func openNote(_ title: String) {
            let row = list.cells.containing(.staticText, identifier: title).firstMatch
            XCTAssertTrue(row.waitForExistence(timeout: 14), app.debugDescription)
            row.tap()
            XCTAssertTrue(surface.waitForExistence(timeout: 8))
        }
        func compose(_ target: String, _ text: String, _ image: String) {
            let field = app.textViews["fei.comments.input"]
            XCTAssertTrue(field.waitForExistence(timeout: 8), app.debugDescription)
            XCTAssertTrue(app.staticTexts[target].exists, app.debugDescription)
            field.typeText(text)
            shot(image + "-compose")
            app.buttons["fei.comments.send"].tap()
            XCTAssertTrue(app.staticTexts[text].waitForExistence(timeout: 8), app.debugDescription)
            shot(image + "-thread")
        }
        func closeComments() {
            let done = app.navigationBars.buttons["fei.comments.close"].firstMatch
            done.tap()
            gone(app.tables["fei.comments.list"])
        }
        func blockRect(_ matches: @escaping ([String: Any]) -> Bool) throws -> [CGFloat] {
            func find() -> [CGFloat]? {
                guard let value = surface.value as? String,
                      let probe = try? JSONSerialization.jsonObject(with: Data(value.utf8)) as? [String: Any],
                      let blocks = probe["blocks"] as? [[String: Any]] else { return nil }
                return blocks.first(where: matches)?["rect"] as? [CGFloat]
            }
            let ready = XCTNSPredicateExpectation(predicate: NSPredicate { _,_ in find() != nil }, object: nil)
            XCTAssertEqual(XCTWaiter.wait(for: [ready],timeout: 8), .completed)
            return try XCTUnwrap(find(), app.debugDescription)
        }
        func tapCell(_ text: String) throws {
            let rect = try blockRect { ($0["text"] as? String) == text }
            surface.coordinate(withNormalizedOffset: .zero)
                .withOffset(CGVector(dx: rect[0] + 8, dy: rect[1] + rect[3] / 2)).tap()
            let welcome = app.buttons["Continue"]
            if welcome.exists && welcome.isHittable { welcome.tap() }
        }

        func openMarker(_ rect: [CGFloat], text: String, image: String) {
            surface.coordinate(withNormalizedOffset: .zero)
                .withOffset(CGVector(dx: rect[0] + rect[2] + 6, dy: rect[1] + 14)).tap()
            let panel = app.tables["fei.comments.list"]
            XCTAssertTrue(app.buttons["fei.comments.all"].waitForExistence(timeout: 8), app.debugDescription)
            XCTAssertTrue(app.staticTexts[text].waitForExistence(timeout: 7), app.debugDescription)
            if UIDevice.current.userInterfaceIdiom == .pad {
                XCTAssertLessThan(panel.frame.width, 420)
                XCTAssertLessThan(panel.frame.height, 420)
            } else {
                XCTAssertGreaterThan(panel.frame.width, 330)
            }
            shot(image)
        }

        func swipeComment(_ cell: XCUIElement, left: Bool) {
            if UIDevice.current.userInterfaceIdiom != .pad {
                if left { cell.swipeLeft() } else { cell.swipeRight() }
                return
            }
            // XCTest's cell swipe rejects a visible cell in a popover. Drive the
            // actual finger gesture in window coordinates on the same row.
            let frame = cell.frame
            XCTAssertFalse(frame.isEmpty)
            let appFrame = app.frame
            let origin = app.coordinate(withNormalizedOffset: .zero)
            let a = origin.withOffset(CGVector(dx: frame.minX + 24 - appFrame.minX, dy: frame.midY - appFrame.minY))
            let b = origin.withOffset(CGVector(dx: frame.maxX - 24 - appFrame.minX, dy: frame.midY - appFrame.minY))
            (left ? b : a).press(forDuration: 0.05, thenDragTo: left ? a : b)
        }

        openNote(boardTitle)
        app.buttons["fei.note.comments"].tap()
        app.buttons["fei.comments.new"].tap()
        let documentMessage = "Review the whole document."
        app.textViews["fei.comments.input"].typeText(documentMessage)
        app.buttons["fei.comments.send"].tap()
        XCTAssertTrue(app.staticTexts[documentMessage].waitForExistence(timeout: 6))
        closeComments()
        let boardRect = try blockRect { ($0["kind"] as? String)?.hasPrefix("Board(") == true }
        surface.coordinate(withNormalizedOffset: .zero)
            .withOffset(CGVector(dx: boardRect[0] + boardRect[2] - 34, dy: boardRect[1] + 32)).tap()
        let boardComments = app.buttons["fei.board.comments"]
        XCTAssertTrue(boardComments.waitForExistence(timeout: 8), app.debugDescription)
        boardComments.tap()
        let addBoardComment = app.buttons["fei.comments.new"]
        XCTAssertTrue(addBoardComment.waitForExistence(timeout: 6), app.debugDescription)
        XCTAssertFalse(app.tables["fei.comments.list"].staticTexts[documentMessage].exists)
        addBoardComment.tap()
        compose("Board", "Check the review flow.", "board")
        closeComments()
        app.buttons["fei.board.done"].tap()
        shot("board-marker")
        let restoredBoardRect = try blockRect { ($0["kind"] as? String)?.hasPrefix("Board(") == true }
        openMarker(restoredBoardRect, text: "Check the review flow.", image: "board-context")
        let boardMessage = app.tables["fei.comments.list"].cells.containing(.staticText, identifier: "Check the review flow.").firstMatch
        swipeComment(boardMessage, left: false)
        let reply = app.buttons["Reply"].firstMatch
        XCTAssertTrue(reply.waitForExistence(timeout: 5), app.debugDescription)
        shot("board-swipe-reply")
        reply.tap()
        let replyField = app.textViews["fei.comments.input"]
        XCTAssertTrue(replyField.waitForExistence(timeout: 8))
        replyField.typeText("Direct reply.")
        app.buttons["fei.comments.send"].tap()
        XCTAssertTrue(app.staticTexts["Direct reply."].waitForExistence(timeout: 8))
        shot("board-replied")
        swipeComment(boardMessage, left: true)
        let resolveBoard = app.buttons["Archive"].firstMatch
        XCTAssertTrue(resolveBoard.waitForExistence(timeout: 5), app.debugDescription)
        XCTAssertTrue(app.buttons["Edit"].firstMatch.exists)
        XCTAssertTrue(app.buttons["Delete"].firstMatch.exists)
        shot("board-swipe-actions")
        resolveBoard.tap()
        gone(app.tables["fei.comments.list"])
        shot("board-resolved")

        app.terminate()
        app.launch()
        openNote(tableTitle)
        try tapCell("Open slot")
        let blockButton = app.buttons["fei.edit.block-actions"].firstMatch
        XCTAssertTrue(blockButton.waitForExistence(timeout: 8), app.debugDescription)
        blockButton.tap()
        let blockMenu = app.tables["fei.block.controls"]
        XCTAssertTrue(blockMenu.waitForExistence(timeout: 8))
        blockMenu.cells["fei.block.table"].tap()
        let controls = app.tables["fei.table.controls"]
        XCTAssertTrue(controls.waitForExistence(timeout: 8), app.debugDescription)
        let cellComment = controls.cells["fei.table.comment-cells"]
        if !cellComment.isHittable { controls.swipeUp() }
        cellComment.tap()
        compose("Table cells · B1", "Confirm this owner.", "table-cell")
        closeComments()
        try tapCell("Open slot")
        blockButton.tap()
        XCTAssertTrue(blockMenu.waitForExistence(timeout: 8))
        let wholeTable = blockMenu.cells["fei.block.comment-block"]
        if !wholeTable.isHittable { blockMenu.swipeUp() }
        wholeTable.tap()
        compose("Entire table", "Review the assignments together.", "table")
        closeComments()
        shot("table-markers")
        let tableRect = try blockRect { ($0["kind"] as? String)?.hasPrefix("Table(") == true }
        openMarker(tableRect, text: "Confirm this owner.", image: "table-cell-context")
        app.cells["fei.comments.preview"].firstMatch.tap()
        XCTAssertTrue(app.staticTexts["Review the assignments together."].waitForExistence(timeout: 6))
        shot("whole-table-context")
        app.buttons["fei.comments.all"].tap()
        XCTAssertTrue(app.segmentedControls["fei.comments.filter"].waitForExistence(timeout: 8))
        XCTAssertTrue(app.staticTexts["Review the assignments together."].waitForExistence(timeout: 5))
        if UIDevice.current.userInterfaceIdiom == .pad {
            XCTAssertGreaterThan(app.tables["fei.comments.list"].frame.width, 420)
        }
        shot("table-all-comments")
        closeComments()
        shot("table-context-dismissed")
    }

    func testNewFolderUsesNativeForm() {
        continueAfterFailure = false
        let app = XCUIApplication()
        XCUIDevice.shared.orientation = UIDevice.current.userInterfaceIdiom == .pad ? .landscapeLeft : .portrait
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        app.launch()
        let menu = app.buttons["fei.library-actions"].firstMatch
        XCTAssertTrue(menu.waitForExistence(timeout: 12))
        menu.tap()
        let newFolder = app.buttons.matching(NSPredicate(format: "label IN %@", ["新建文件夹", "New folder"])).firstMatch
        XCTAssertTrue(newFolder.waitForExistence(timeout: 5))
        newFolder.tap()
        let field = app.textFields["fei.rename.title"]
        let create = app.buttons["fei.rename.save"]
        XCTAssertTrue(field.waitForExistence(timeout: 8))
        XCTAssertFalse(create.isEnabled)
        let name = "QA folder " + String(UUID().uuidString.prefix(7))
        field.tap()
        field.typeText(name)
        XCTAssertTrue(create.isEnabled)
        shot("new-folder-native-form")
        create.tap()
        XCTAssertTrue(app.navigationBars[name].waitForExistence(timeout: 8))
    }

    func testNativeNavigationAndSharedEditor() {
        let stamp = Int(Date().timeIntervalSince1970)
        let titleText = "FEI-ACCEPT-\(stamp)"
        let folderText = "FEI-FOLDER-\(stamp)"
        let app = XCUIApplication()
        app.launchEnvironment["FEI_NOTES_MVP_MODE"] = "local"
        continueAfterFailure = false
        app.launch()
        XCTAssertTrue(app.buttons["fei.settings"].waitForExistence(timeout: 15))
        XCTAssertEqual(app.navigationBars.count, 1)
        shot("01-native-notes")
        app.buttons["fei.library-actions"].tap()
        app.sheets.buttons["新建文件夹"].tap()
        XCTAssertTrue(app.textFields["fei.rename.title"].waitForExistence(timeout: 3))
        app.textFields["fei.rename.title"].typeText(folderText)
        app.buttons["fei.rename.save"].tap()
        gone(app.textFields["fei.rename.title"])
        app.buttons["fei.new"].tap()
        XCTAssertTrue(app.buttons["fei.more"].waitForExistence(timeout: 5))
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.3, dy: 0.28)).tap()
        app.typeText("FEI_NATIVE_ACCEPT4 ")
        app.buttons["fei.more"].tap()
        XCTAssertTrue(app.sheets.firstMatch.waitForExistence(timeout: 5))
        shot("02-native-actions")
        app.sheets.buttons["重命名"].tap()
        XCTAssertTrue(app.textFields["fei.rename.title"].waitForExistence(timeout: 3))
        let title = app.textFields["fei.rename.title"]
        title.tap()
        let length = (title.value as? String)?.count ?? 20
        title.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: length * 2))
        title.typeText(titleText)
        XCTAssertEqual(title.value as? String, titleText)
        app.buttons["fei.rename.save"].tap()
        gone(app.textFields["fei.rename.title"])
        XCTAssertTrue(app.navigationBars[titleText].waitForExistence(timeout: 5))
        shot("03-native-editor")
        app.buttons["fei.more"].tap()
        app.sheets.buttons["文档选项"].tap()
        XCTAssertTrue(app.sheets.buttons["移动到"].waitForExistence(timeout: 5))
        app.sheets.buttons["移动到"].tap()
        XCTAssertTrue(app.cells.staticTexts[folderText].waitForExistence(timeout: 5))
        app.cells.staticTexts[folderText].tap()
        XCTAssertTrue(app.buttons["fei.more"].waitForExistence(timeout: 5))
        app.buttons["fei.more"].tap()
        app.buttons["导出文档"].tap()
        app.buttons["导出为 Markdown"].tap()
        XCTAssertTrue(app.buttons["仅文本"].waitForExistence(timeout: 5))
        app.buttons["仅文本"].tap()
        app.openDocumentExportInFiles()
        XCTAssertTrue(app.buttons["DOCPicker.actionButton"].waitForExistence(timeout: 10))
        shot("04-native-export")
        app.buttons["DOCPicker.actionButton"].tap()
        XCTAssertTrue(app.buttons["fei.more"].waitForExistence(timeout: 10))
        app.navigationBars.buttons.element(boundBy: 0).tap()
        XCTAssertTrue(app.buttons["fei.settings"].waitForExistence(timeout: 5))
        app.buttons["fei.library-actions"].tap()
        app.sheets.buttons["导出文档库备份"].tap()
        XCTAssertTrue(app.buttons["DOCPicker.actionButton"].waitForExistence(timeout: 10))
        shot("05-native-backup")
        app.buttons["DOCPicker.actionButton"].tap()
        XCTAssertTrue(app.buttons["fei.settings"].waitForExistence(timeout: 10))
        app.buttons["fei.settings"].tap()
        XCTAssertTrue(app.buttons["fei.done-settings"].waitForExistence(timeout: 5))
        shot("05-native-settings")
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.4, dy: 0.41)).tap()
        XCTAssertTrue(app.navigationBars["iCloud 同步"].waitForExistence(timeout: 5))
        shot("06-native-cloud")
        app.buttons["fei.done-settings"].tap()
        XCTAssertTrue(app.buttons["fei.settings"].waitForExistence(timeout: 5))
        shot("07-native-back")
        XCUIDevice.shared.orientation = .landscapeLeft
        XCTAssertTrue(app.buttons["fei.settings"].waitForExistence(timeout: 5))
        shot("08-native-landscape")
        XCUIDevice.shared.orientation = .portrait
    }

    func testBackupRestoreInsideExistingWindow() {
        continueAfterFailure = false
        let stamp = Int(Date().timeIntervalSince1970)
        let app = XCUIApplication()
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        app.launch()
        XCTAssertTrue(app.buttons["fei.settings"].waitForExistence(timeout: 15))
        func newNote(_ text: String) {
            app.buttons["fei.new"].tap()
            XCTAssertTrue(app.buttons["fei.more"].waitForExistence(timeout: 5))
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.3, dy: 0.28)).tap()
            app.typeText(text + " ")
            app.navigationBars.buttons.element(boundBy: 0).tap()
            XCTAssertTrue(app.buttons["fei.settings"].waitForExistence(timeout: 5))
        }
        newNote("FEI_RESTORE_KEEP_\(stamp)")
        app.buttons["fei.library-actions"].tap()
        app.sheets.buttons["导出文档库备份"].tap()
        XCTAssertTrue(app.buttons["DOCPicker.actionButton"].waitForExistence(timeout: 10))
        let name = app.textFields.firstMatch
        XCTAssertTrue(name.waitForExistence(timeout: 5), app.debugDescription)
        let filename = name.value as? String ?? ""
        XCTAssertTrue(filename.contains("Fei Notes"), app.debugDescription)
        let prefix = filename.replacingOccurrences(of: ".feinotesbackup", with: "")
        print("BACKUP_FIXTURE_NAME=\(filename)")
        app.buttons["DOCPicker.actionButton"].tap()
        XCTAssertTrue(app.buttons["fei.settings"].waitForExistence(timeout: 10))
        newNote("FEI_RESTORE_REMOVE_\(stamp)")
        app.buttons["fei.library-actions"].tap()
        app.sheets.buttons["从备份恢复"].tap()
        let file = app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", prefix)).firstMatch
        XCTAssertTrue(file.waitForExistence(timeout: 10), app.debugDescription)
        shot("restore-01-file-picker")
        file.tap()
        XCTAssertTrue(app.alerts.firstMatch.waitForExistence(timeout: 10), app.debugDescription)
        shot("restore-02-verified-confirmation")
        app.alerts.buttons["恢复"].firstMatch.tap()
        gone(app.alerts.firstMatch)
        XCTAssertTrue(app.buttons["fei.settings"].waitForExistence(timeout: 15), app.debugDescription)
        XCTAssertEqual(app.state, .runningForeground)
        shot("restore-03-reopened-library")
        newNote("FEI_AFTER_RESTORE_\(stamp)")
        print("RESTORE_STAMP=\(stamp)")
        shot("restore-04-editor-still-working")
    }

    func testTouchSelectionKeepsRichCopyAndUndo() {
        continueAfterFailure = false
        let stamp = Int(Date().timeIntervalSince1970)
        print("TOUCH_COPY_STAMP=\(stamp)")
        let app = XCUIApplication()
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        app.launch()
        XCTAssertTrue(app.buttons["fei.settings"].waitForExistence(timeout: 15))
        app.buttons["fei.new"].tap()
        XCTAssertTrue(app.buttons["fei.more"].waitForExistence(timeout: 5))
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.3,dy: 0.28)).tap()
        app.typeText("Alpha **Bravo** Charlie \(stamp)")
        app.buttons["fei.more"].tap()
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.05,dy: 0.8)).tap()
        shot("touch-01-rich-source")
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.24,dy: 0.28)).press(forDuration: 0.8)
        let copy = app.menuItems["复制"].firstMatch
        XCTAssertTrue(copy.waitForExistence(timeout: 5),app.debugDescription)
        shot("touch-02-native-edit-menu")
        copy.tap()
        app.navigationBars.buttons.element(boundBy: 0).tap()
        XCTAssertTrue(app.buttons["fei.settings"].waitForExistence(timeout: 5))
        app.buttons["fei.new"].tap()
        XCTAssertTrue(app.buttons["fei.more"].waitForExistence(timeout: 5))
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.3,dy: 0.28)).press(forDuration: 0.8)
        let paste = app.menuItems["粘贴"].firstMatch
        XCTAssertTrue(paste.waitForExistence(timeout: 5),app.debugDescription)
        paste.tap()
        shot("touch-03-rich-paste")
        app.buttons["fei.more"].tap()
        app.sheets.buttons["编辑和格式"].tap()
        app.sheets.buttons["撤销"].tap()
        RunLoop.current.run(until: Date().addingTimeInterval(0.4))
        shot("touch-04-paste-undo")
        app.buttons["fei.more"].tap()
        app.sheets.buttons["编辑和格式"].tap()
        app.sheets.buttons["重做"].tap()
        RunLoop.current.run(until: Date().addingTimeInterval(0.4))
        shot("touch-05-paste-redo")
        app.navigationBars.buttons.element(boundBy: 0).tap()
        XCTAssertTrue(app.buttons["fei.settings"].waitForExistence(timeout: 5))
    }

    func testTouchHandlesAndReadOnlySelectAll() {
        continueAfterFailure = false
        let stamp = Int(Date().timeIntervalSince1970)
        print("TOUCH_HANDLE_STAMP=\(stamp)")
        let app = XCUIApplication()
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        app.launch()
        XCTAssertTrue(app.buttons["fei.settings"].waitForExistence(timeout: 15))
        app.buttons["fei.new"].tap()
        XCTAssertTrue(app.buttons["fei.more"].waitForExistence(timeout: 5))
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.3,dy: 0.28)).tap()
        app.typeText("Alpha Bravo Charlie \(stamp)")
        app.buttons["fei.more"].tap()
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.05,dy: 0.8)).tap()
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.24,dy: 0.28)).press(forDuration: 0.8)
        XCTAssertTrue(app.menuItems["复制"].waitForExistence(timeout: 5))
        let handle = app.coordinate(withNormalizedOffset: CGVector(dx: 0.275,dy: 0.312))
        handle.press(forDuration: 0.05,thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.42,dy: 0.312)))
        XCTAssertTrue(app.menuItems["复制"].waitForExistence(timeout: 5))
        shot("touch-handle-01-expanded-selection")
        app.menuItems["复制"].tap()
        app.navigationBars.buttons.element(boundBy: 0).tap()
        XCTAssertTrue(app.buttons["fei.settings"].waitForExistence(timeout: 5))
        app.buttons["fei.new"].tap()
        XCTAssertTrue(app.buttons["fei.more"].waitForExistence(timeout: 5))
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.3,dy: 0.28)).press(forDuration: 0.8)
        XCTAssertTrue(app.menuItems["粘贴"].waitForExistence(timeout: 5))
        app.menuItems["粘贴"].tap()
        app.switchToReadingMode()
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.1,dy: 0.28)).press(forDuration: 0.8)
        XCTAssertTrue(app.menuItems["复制"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.menuItems["剪切"].exists)
        XCTAssertFalse(app.menuItems["粘贴"].exists)
        XCTAssertEqual(app.keyboards.count,0)
        app.menuItems["复制"].tap()
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.1,dy: 0.28)).press(forDuration: 0.8)
        XCTAssertTrue(app.menuItems["全选"].waitForExistence(timeout: 5))
        app.menuItems["全选"].tap()
        XCTAssertTrue(app.menuItems["复制"].waitForExistence(timeout: 5))
        shot("touch-handle-02-readonly-select-all")
        app.menuItems["复制"].tap()
        app.navigationBars.buttons.element(boundBy: 0).tap()
        XCTAssertTrue(app.buttons["fei.settings"].waitForExistence(timeout: 5))
        app.buttons["fei.new"].tap()
        XCTAssertTrue(app.buttons["fei.more"].waitForExistence(timeout: 5))
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.3,dy: 0.28)).press(forDuration: 0.8)
        XCTAssertTrue(app.menuItems["粘贴"].waitForExistence(timeout: 5))
        app.menuItems["粘贴"].tap()
        shot("touch-handle-03-readonly-copy-pasted")
        app.navigationBars.buttons.element(boundBy: 0).tap()
        XCTAssertTrue(app.buttons["fei.settings"].waitForExistence(timeout: 5))
    }

    func testSharedSessionSelectionRoundTrip() { checkSharedMenu(folder: false) }

    func testRemoteRevocationDismissesPermissionsAndRestoresSharedList() {
        checkRemoteRevocation(noteTitle: "FEI_SHARED_READONLY")
    }

    func testRemoteRevocationDismissesOwnerPermissionsAndRestoresSharedList() {
        checkRemoteRevocation(noteTitle: "FEI_SHARED_WRITABLE")
    }

    private func checkRemoteRevocation(noteTitle: String) {
        continueAfterFailure = false
        let app = XCUIApplication()
        XCUIDevice.shared.orientation = UIDevice.current.userInterfaceIdiom == .pad ? .landscapeLeft : .portrait
        app.launchArguments += ["-AppleLanguages","(en)"]
        app.launchEnvironment["FEI_NOTES_MODE"] = "cloud"
        app.launchEnvironment["FEI_NOTES_CLOUD_CHANNEL"] = "44ecb219-6dec-4b51-ae62-bcd575b86813"
        app.launchEnvironment["FEI_QA_SYNC_BADGE"] = "1"
        app.launchEnvironment["FEI_QA_PERSONAL_SYNC_STATE"] = "ready"
        app.launchEnvironment["FEI_QA_OFFLINE_INVITATION"] = "1"
        app.launchEnvironment["FEI_QA_REVOKE_OPEN_SHARE"] = "1"
        app.launch()

        let tab = app.segmentedControls["fei.notes.tabs"].buttons["Shared documents"]
        let list = app.tables["fei.notes.list"].firstMatch
        let note = list.staticTexts[noteTitle].firstMatch
        let folder = list.staticTexts["FEI_SHARED_FOLDER"]
        let editorTitle = app.navigationBars[noteTitle]
        let permissions = app.navigationBars["Document sharing access"]
        let done = app.buttons["fei.share.done"]
        XCTAssertTrue(tab.waitForExistence(timeout: 12))
        tab.tap()
        XCTAssertTrue(note.waitForExistence(timeout: 8))
        note.tap()
        XCTAssertTrue(editorTitle.waitForExistence(timeout: 8))
        app.buttons["fei.share"].tap()
        let openPermissions = app.buttons["fei.share.permissions"]
        if !permissions.exists && openPermissions.waitForExistence(timeout: 2) { openPermissions.tap() }
        XCTAssertTrue(permissions.waitForExistence(timeout: 5))
        XCTAssertTrue(done.waitForExistence(timeout: 2))
        shot("remote-revocation-before")

        let recovered = XCTNSPredicateExpectation(predicate: NSPredicate { _,_ in
            tab.exists && tab.isSelected && folder.isHittable && !note.exists &&
                !editorTitle.exists && !permissions.exists && !done.exists
        },object: nil)
        let result = XCTWaiter.wait(for: [recovered],timeout: 12)
        shot("remote-revocation-after")
        XCTAssertEqual(result,.completed,"Expected the shared list and no old permissions panel")
        let rebound = XCTNSPredicateExpectation(predicate: NSPredicate { _,_ in permissions.exists || done.exists },object: nil)
        rebound.isInverted = true
        XCTAssertEqual(XCTWaiter.wait(for: [rebound],timeout: 2),.completed)
        XCTAssertTrue(folder.isHittable)
    }

    func testSharedEditingHandoffRestoresKeyboardAndCaret() {
        continueAfterFailure = false
        let app = XCUIApplication()
        XCUIDevice.shared.orientation = UIDevice.current.userInterfaceIdiom == .pad ? .landscapeLeft : .portrait
        app.launchArguments += ["-AppleLanguages", "(en)"]
        app.launchEnvironment["FEI_NOTES_MODE"] = "cloud"
        app.launchEnvironment["FEI_NOTES_CLOUD_CHANNEL"] = "44ecb219-6dec-4b51-ae62-bcd575b86813"
        app.launchEnvironment["FEI_QA_SYNC_BADGE"] = "1"
        app.launchEnvironment["FEI_QA_OFFLINE_INVITATION"] = "1"
        app.launchEnvironment["FEI_QA_SHARED_HANDOFF_EDITING"] = "1"
        app.launchEnvironment["FEI_LIVE_CLOUD_PROBE"] = "1"
        app.launch()
        let shared = app.segmentedControls["fei.notes.tabs"].buttons["Shared documents"]
        XCTAssertTrue(shared.waitForExistence(timeout: 12))
        shared.tap()
        let note = app.tables["fei.notes.list"].staticTexts["FEI_SHARED_WRITABLE"].firstMatch
        XCTAssertTrue(note.waitForExistence(timeout: 12))
        note.tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 10), "Editing Handoff must open native input without a tap on the document")
        app.typeText("X")
        let editor = app.otherElements["fei.qa.editor-state"]
        let insertion = XCTNSPredicateExpectation(predicate: NSPredicate { _,_ in
            (editor.value as? String)?.contains("共X享正文") == true
        },object: editor)
        XCTAssertEqual(XCTWaiter.wait(for: [insertion],timeout: 6), .completed)
    }

    func testSharedSyncBadgeAndStableEditor() {
        continueAfterFailure = false
        let app = XCUIApplication()
        let pad = UIDevice.current.userInterfaceIdiom == .pad
        XCUIDevice.shared.orientation = pad ? .landscapeLeft : .portrait
        app.launchArguments += ["-AppleLanguages","(en)"]
        app.launchEnvironment["FEI_NOTES_MODE"] = "cloud"
        app.launchEnvironment["FEI_NOTES_CLOUD_CHANNEL"] = "44ecb219-6dec-4b51-ae62-bcd575b86813"
        app.launchEnvironment["FEI_QA_SYNC_BADGE"] = "1"
        app.launch()
        let shared = app.segmentedControls["fei.notes.tabs"].buttons["Shared documents"]
        XCTAssertTrue(shared.waitForExistence(timeout: 12)); shared.tap()
        let note = app.tables["fei.notes.list"].staticTexts["FEI_SHARED_READONLY"].firstMatch
        XCTAssertTrue(note.waitForExistence(timeout: 8)); note.tap()

        let more = app.buttons["fei.more"]
        let surface = app.otherElements["fei.editor.surface"].firstMatch
        XCTAssertTrue(more.waitForExistence(timeout: 5))
        let buttonFrame = more.frame
        let editorFrame = surface.exists ? surface.frame : nil
        let warning = "Sync needs attention"
        XCTAssertNotEqual(more.value as? String,warning)
        shot("sync-normal")
        let attention = XCTNSPredicateExpectation(predicate: NSPredicate(format: "value == %@",warning),object: more)
        XCTAssertEqual(XCTWaiter.wait(for: [attention],timeout: 17),.completed)
        XCTAssertEqual(more.frame,buttonFrame)
        if let editorFrame { XCTAssertEqual(surface.frame,editorFrame) }
        shot("sync-stalled")
        more.tap()
        let statusEntry = app.descendants(matching: .any).matching(NSPredicate(format: "label == %@", "Sync status")).firstMatch
        XCTAssertTrue(statusEntry.waitForExistence(timeout: 5)); statusEntry.tap()
        let status = app.cells["fei.shared-sync.status"]
        XCTAssertTrue(status.waitForExistence(timeout: 5))
        XCTAssertTrue(status.label.contains("Upload stalled") || status.staticTexts["Upload stalled"].exists)
        XCTAssertFalse(app.tables["fei.settings.list"].exists)
        shot("sync-detail")
        let recovered = XCTNSPredicateExpectation(predicate: NSPredicate { _,_ in
            status.label.contains("Up to date") || status.staticTexts["Up to date"].exists
        },object: status)
        XCTAssertEqual(XCTWaiter.wait(for: [recovered],timeout: 24),.completed)
        app.buttons["fei.shared-sync.done"].tap()
        XCTAssertEqual(more.frame,buttonFrame)
        XCTAssertNotEqual(more.value as? String,warning)
        if let editorFrame { XCTAssertEqual(surface.frame,editorFrame) }
        shot("sync-recovered")
    }

    func testFoldersFirstInMyDocuments() {
        continueAfterFailure = false
        let app = XCUIApplication()
        let pad = UIDevice.current.userInterfaceIdiom == .pad
        XCUIDevice.shared.orientation = pad ? .landscapeLeft : .portrait
        app.launchArguments += ["-AppleLanguages","(en)"]
        app.launchEnvironment["FEI_NOTES_MODE"] = "cloud"
        app.launchEnvironment["FEI_NOTES_CLOUD_CHANNEL"] = "44ecb219-6dec-4b51-ae62-bcd575b86813"
        app.launchEnvironment["FEI_QA_SYNC_BADGE"] = "1"
        app.launch()
        let folder = app.tables["fei.notes.list"].staticTexts["FEI_SHARED_FOLDER"].firstMatch
        let more = app.buttons["fei.library-actions"].firstMatch
        XCTAssertTrue(folder.waitForExistence(timeout: 12))
        let personal = app.tables["fei.notes.list"].staticTexts["FEI_PERSONAL_SESSION"].firstMatch
        XCTAssertTrue(personal.exists)
        func sortMenu() {
            more.tap()
            XCTAssertFalse(app.buttons["Reorder"].exists)
            app.buttons["Sort by"].tap()
        }
        sortMenu()
        app.buttons["Title ascending"].tap()
        sortMenu()
        let foldersFirst = app.buttons["Folders first"]
        XCTAssertTrue(foldersFirst.isEnabled)
        shot("sharing-sort-folders-first")
        foldersFirst.tap()
        XCTAssertTrue(XCTWaiter.wait(for: [XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in
            folder.frame.midY < personal.frame.midY
        }, object: nil)], timeout: 5) == .completed)
        sortMenu()
        app.buttons["Manual order"].tap()
        let done = app.buttons["fei.notes.reorder.done"]
        XCTAssertTrue(done.waitForExistence(timeout: 5))
        let cell = app.tables["fei.notes.list"].cells.containing(.staticText,identifier: "FEI_SHARED_FOLDER").firstMatch
        let handle = cell.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH %@", "Reorder")).firstMatch
        XCTAssertTrue(handle.exists,cell.debugDescription)
        shot("sharing-sort-shared-folder-handle")
        done.tap()
        sortMenu()
        XCTAssertFalse(foldersFirst.isEnabled)
        shot("sharing-sort-manual")
    }

    func testPhoneSinglePopStaysOnHomeWithEmojiFixture() {
        guard UIDevice.current.userInterfaceIdiom == .phone else { return }
        continueAfterFailure = false
        let app = XCUIApplication()
        XCUIDevice.shared.orientation = .portrait
        app.launchArguments += ["-AppleLanguages", "(en)"]
        app.launchEnvironment["FEI_NOTES_MODE"] = "cloud"
        app.launchEnvironment["FEI_NOTES_CLOUD_CHANNEL"] = "44ecb219-6dec-4b51-ae62-bcd575b86813"
        app.launchEnvironment["FEI_QA_SYNC_BADGE"] = "1"
        app.launchEnvironment["FEI_QA_STALE_POP_SNAPSHOT"] = "1"
        app.launch()

        let note = app.tables["fei.notes.list"].staticTexts["FEI_PERSONAL_SESSION"]
        XCTAssertTrue(note.waitForExistence(timeout: 12))
        note.tap()
        let more = app.buttons["fei.more"]
        XCTAssertTrue(more.waitForExistence(timeout: 8))
        shot("checklist-emoji")
        app.navigationBars.buttons.firstMatch.tap()
        let tabs = app.segmentedControls["fei.notes.tabs"]
        XCTAssertTrue(tabs.waitForExistence(timeout: 8))
        let reopened = XCTNSPredicateExpectation(predicate: NSPredicate(format: "exists == true"), object: more)
        reopened.isInverted = true
        XCTAssertEqual(XCTWaiter.wait(for: [reopened], timeout: 3), .completed)
        XCTAssertTrue(tabs.buttons["My documents"].isSelected)
        XCTAssertTrue(app.buttons["fei.new"].isHittable)
        shot("single-pop-home")
    }

    func testPhoneSharedReturnPreservesOriginAndCompose() {
        guard UIDevice.current.userInterfaceIdiom == .phone else { return }
        continueAfterFailure = false
        let app = XCUIApplication()
        XCUIDevice.shared.orientation = .portrait
        app.launchArguments += ["-AppleLanguages", "(en)"]
        app.launchEnvironment["FEI_NOTES_MODE"] = "cloud"
        app.launchEnvironment["FEI_NOTES_CLOUD_CHANNEL"] = "44ecb219-6dec-4b51-ae62-bcd575b86813"
        app.launchEnvironment["FEI_QA_SYNC_BADGE"] = "1"
        app.launchEnvironment["FEI_QA_STALE_POP_SNAPSHOT"] = "1"
        app.launch()

        let list = app.tables["fei.notes.list"].firstMatch
        let tabs = app.segmentedControls["fei.notes.tabs"]
        let settings = app.buttons["fei.settings"]
        let more = app.buttons["fei.more"]
        let compose = app.buttons["fei.new"]
        let search = app.searchFields["fei.notes.search-field"]
        let child = list.staticTexts["FEI_SHARED_FOLDER_DOCUMENT"]
        let favorite = tabs.buttons["All Favorites"]
        let personal = tabs.buttons["My documents"]
        let shared = tabs.buttons["Shared documents"]
        func returnFromPage() { app.navigationBars.buttons.firstMatch.tap() }

        XCTAssertTrue(personal.waitForExistence(timeout: 12))
        XCTAssertTrue(compose.isHittable)
        let homeFrame = search.frame
        let note = list.staticTexts["FEI_PERSONAL_SESSION"]
        for _ in 0..<2 {
            note.tap()
            XCTAssertTrue(more.waitForExistence(timeout: 8))
            returnFromPage()
            XCTAssertTrue(settings.waitForExistence(timeout: 8))
            XCTAssertTrue(personal.isSelected)
            XCTAssertTrue(compose.isHittable)
            XCTAssertEqual(search.frame, homeFrame)
            XCTAssertFalse(more.exists)
        }
        shot("pop-personal-home")

        favorite.tap()
        XCTAssertTrue(child.waitForExistence(timeout: 8))
        child.tap()
        XCTAssertTrue(more.waitForExistence(timeout: 8))
        returnFromPage()
        XCTAssertTrue(favorite.waitForExistence(timeout: 8))
        XCTAssertTrue(favorite.isSelected)
        XCTAssertTrue(settings.exists)
        XCTAssertTrue(child.exists)
        XCTAssertFalse(more.exists)
        XCTAssertFalse(compose.isHittable)
        shot("pop-favorite-home")

        shared.tap()
        list.staticTexts["FEI_SHARED_FOLDER"].tap()
        XCTAssertTrue(list.staticTexts["FEI_SHARED_CHILD_FOLDER"].waitForExistence(timeout: 8))
        list.staticTexts["FEI_SHARED_CHILD_FOLDER"].tap()
        XCTAssertTrue(child.waitForExistence(timeout: 8))
        child.tap()
        XCTAssertTrue(more.waitForExistence(timeout: 8))
        returnFromPage()
        XCTAssertTrue(child.waitForExistence(timeout: 8))
        XCTAssertFalse(tabs.exists)
        XCTAssertTrue(app.navigationBars["FEI_SHARED_CHILD_FOLDER"].exists)
        shot("pop-shared-child-folder")
        returnFromPage()
        XCTAssertTrue(list.staticTexts["FEI_SHARED_CHILD_FOLDER"].waitForExistence(timeout: 8))
        returnFromPage()
        XCTAssertTrue(shared.waitForExistence(timeout: 8))
        XCTAssertTrue(shared.isSelected)
        XCTAssertFalse(more.exists)
        shot("pop-shared-home")
    }

    func testPhoneFolderAndEditorTransitionsKeepSearchStable() {
        guard UIDevice.current.userInterfaceIdiom == .phone else { return }
        continueAfterFailure = false
        let app = XCUIApplication()
        XCUIDevice.shared.orientation = .portrait
        app.launchArguments += ["-AppleLanguages", "(en)"]
        app.launchEnvironment["FEI_NOTES_MODE"] = "cloud"
        app.launchEnvironment["FEI_NOTES_CLOUD_CHANNEL"] = "44ecb219-6dec-4b51-ae62-bcd575b86813"
        app.launchEnvironment["FEI_QA_SYNC_BADGE"] = "1"
        app.launch()

        let list = app.tables["fei.notes.list"].firstMatch
        let search = app.searchFields["fei.notes.search-field"]
        let folder = list.staticTexts["FEI_SHARED_FOLDER"]
        let regular = list.staticTexts["FEI_PERSONAL_FOLDER"]
        let editor = app.toolbars["fei.editor.toolbar"]
        XCTAssertTrue(folder.waitForExistence(timeout: 12))
        XCTAssertTrue(regular.exists)
        XCTAssertEqual(folder.frame.minX, regular.frame.minX, accuracy: 1)
        XCTAssertTrue(search.isHittable)
        let homeSearch = search.frame
        shot("motion-home")

        folder.tap()
        XCTAssertTrue(list.staticTexts["FEI_SHARED_CHILD_FOLDER"].waitForExistence(timeout: 8))
        XCTAssertTrue(search.isHittable)
        XCTAssertEqual(search.frame.size.width, homeSearch.width, accuracy: 1)
        XCTAssertEqual(search.frame.size.height, homeSearch.height, accuracy: 1)
        XCTAssertFalse(editor.isHittable)
        shot("motion-folder")
        app.navigationBars["FEI_SHARED_FOLDER"].buttons.firstMatch.tap()

        let document = list.staticTexts["FEI_PERSONAL_SESSION"]
        XCTAssertTrue(document.waitForExistence(timeout: 8))
        document.tap()
        XCTAssertTrue(app.buttons["fei.more"].waitForExistence(timeout: 8))
        XCTAssertTrue(editor.isHittable)
        shot("motion-editor")
        app.navigationBars.buttons.firstMatch.tap()
        XCTAssertTrue(folder.waitForExistence(timeout: 8))
        XCTAssertEqual(search.frame, homeSearch)
        XCTAssertFalse(editor.isHittable)
        shot("motion-return")

        search.tap()
        search.typeText("NO_MATCH_FOR_TRANSITION")
        let noMatches = app.staticTexts["No matching documents"]
        XCTAssertTrue(noMatches.waitForExistence(timeout: 5))
        let keyboard = app.keyboards.firstMatch
        XCTAssertTrue(keyboard.exists)
        XCTAssertLessThanOrEqual(search.frame.maxY, keyboard.frame.minY)
        shot("motion-search-active")
        app.buttons.matching(NSPredicate(format: "label IN {'Cancel', '取消'}")).firstMatch.tap()
        XCTAssertFalse(keyboard.exists)
        XCTAssertTrue(document.exists)
        XCTAssertEqual(search.frame, homeSearch)
    }

    func testPadDocumentToolbarWithAndWithoutSidebar() throws {
        guard UIDevice.current.userInterfaceIdiom == .pad else { return }
        continueAfterFailure = false
        let app = XCUIApplication()
        XCUIDevice.shared.orientation = .landscapeLeft
        app.launchArguments += ["-AppleLanguages", "(en)"]
        app.launchEnvironment["FEI_NOTES_MODE"] = "cloud"
        app.launchEnvironment["FEI_NOTES_CLOUD_CHANNEL"] = "44ecb219-6dec-4b51-ae62-bcd575b86813"
        app.launchEnvironment["FEI_QA_SYNC_BADGE"] = "1"
        app.launch()

        let list = app.tables["fei.notes.list"].firstMatch
        let note = list.staticTexts["FEI_PERSONAL_SESSION"]
        XCTAssertTrue(note.waitForExistence(timeout: 12))
        note.tap()
        let block = app.navigationBars.buttons["fei.edit.block-actions"].firstMatch
        XCTAssertTrue(block.waitForExistence(timeout: 8))
        let compose = app.buttons.matching(identifier: "fei.new")
        let toolbar = app.toolbars["fei.editor.toolbar"]
        let focus = app.buttons["fei.ipad.focus"].firstMatch
        XCTAssertTrue(list.isHittable)
        XCTAssertFalse(toolbar.exists && toolbar.isHittable)
        XCTAssertEqual(compose.allElementsBoundByIndex.filter(\.isHittable).count, 1)
        XCTAssertTrue(app.navigationBars.buttons["fei.new"].isHittable)
        shot("pad-editor-two-columns")

        focus.tap()
        let sidebarHidden = XCTNSPredicateExpectation(predicate: NSPredicate(format: "hittable == false"), object: list)
        XCTAssertEqual(XCTWaiter.wait(for: [sidebarHidden], timeout: 6), .completed)
        XCTAssertTrue(block.isHittable)
        XCTAssertFalse(toolbar.exists && toolbar.isHittable)
        XCTAssertFalse(compose.allElementsBoundByIndex.contains(where: \.isHittable))
        shot("pad-editor-one-column")

        let surface = app.otherElements["fei.editor.surface"]
        XCTAssertTrue(surface.waitForExistence(timeout: 6))
        let layout = try XCTUnwrap(surface.value as? String)
        let probe = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(layout.utf8)) as? [String: Any])
        let rows = try XCTUnwrap(probe["blocks"] as? [[String: Any]])
        let row = try XCTUnwrap(rows.first { ($0["kind"] as? String) == "Text" || ($0["kind"] as? String)?.hasPrefix("Todo") == true })
        let rect = try XCTUnwrap(row["rect"] as? [CGFloat])
        XCTAssertEqual(rect.count, 4)
        surface.coordinate(withNormalizedOffset: .zero)
            .withOffset(CGVector(dx: rect[0] + 36, dy: rect[1] + rect[3] / 2)).tap()
        shot("pad-editor-focused-block")
        let available = XCTNSPredicateExpectation(predicate: NSPredicate(format: "enabled == true"), object: block)
        XCTAssertEqual(XCTWaiter.wait(for: [available], timeout: 6), .completed)
        block.tap()
        XCTAssertTrue(app.tables["fei.block.controls"].waitForExistence(timeout: 6))
        shot("pad-editor-block-actions")
    }

    func testPadFolderTransitionsShowSharedAndPersonalRows() {
        guard UIDevice.current.userInterfaceIdiom == .pad else { return }
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments += ["-AppleLanguages", "(en)"]
        app.launchEnvironment["FEI_NOTES_MODE"] = "cloud"
        app.launchEnvironment["FEI_NOTES_CLOUD_CHANNEL"] = "44ecb219-6dec-4b51-ae62-bcd575b86813"
        app.launchEnvironment["FEI_QA_FOLDER_TRANSITIONS"] = "1"
        app.launchEnvironment["FEI_QA_SYNC_BADGE"] = "1"
        // Keep the seeded account stable while the simulator changes orientations.
        app.launchEnvironment["FEI_QA_OFFLINE_INVITATION"] = "1"
        XCUIDevice.shared.orientation = .landscapeLeft
        app.launch()

        let list = app.tables["fei.notes.list"].firstMatch
        let ordinary = list.staticTexts["FEI_PERSONAL_FOLDER"]
        let shared = list.staticTexts["FEI_SHARED_FOLDER"]
        XCTAssertTrue(shared.waitForExistence(timeout: 12))
        XCTAssertEqual(shared.frame.minX, ordinary.frame.minX, accuracy: 1)
        shot("pad-folder-alignment")
        let tabs = app.segmentedControls["fei.notes.tabs"]
        let child = list.staticTexts["FEI_SHARED_CHILD_FOLDER"]
        for orientation in [UIDeviceOrientation.landscapeLeft, .portrait] {
            XCUIDevice.shared.orientation = orientation
            tabs.buttons["Shared documents"].tap()
            shared.tap()
            XCTAssertTrue(child.waitForExistence(timeout: 8))
            let more = app.buttons["fei.library-actions"]
            XCTAssertEqual(more.value as? String, "animated push")
            shot(orientation == .portrait ? "pad-shared-portrait" : "pad-shared-landscape")
            app.buttons["fei.browser.parent"].tap()
            XCTAssertTrue(shared.waitForExistence(timeout: 8))
            XCTAssertEqual(more.value as? String, "animated pop")
            tabs.buttons["My documents"].tap()
        }
    }

    func testFeedbackSearchAndInsertVisuals() {
        guard UIDevice.current.userInterfaceIdiom == .phone else { return }
        continueAfterFailure = false
        let app = XCUIApplication()
        XCUIDevice.shared.orientation = .portrait
        app.launchArguments += ["-AppleLanguages","(en)"]
        app.launchEnvironment["FEI_NOTES_MODE"] = "cloud"
        app.launchEnvironment["FEI_NOTES_CLOUD_CHANNEL"] = "44ecb219-6dec-4b51-ae62-bcd575b86813"
        app.launchEnvironment["FEI_QA_SYNC_BADGE"] = "1"
        app.launch()
        let list = app.tables["fei.notes.list"].firstMatch
        let folder = list.staticTexts["FEI_SHARED_FOLDER"]
        XCTAssertTrue(folder.waitForExistence(timeout: 12))
        shot("feedback-search-home")
        folder.tap()
        XCTAssertTrue(list.staticTexts["FEI_SHARED_CHILD_FOLDER"].waitForExistence(timeout: 12))
        shot("feedback-search-folder")
        app.navigationBars["FEI_SHARED_FOLDER"].buttons.firstMatch.tap()
        let document = list.staticTexts["FEI_PERSONAL_SESSION"]
        XCTAssertTrue(document.waitForExistence(timeout: 10))
        document.tap()
        let more = app.buttons["fei.more"]
        XCTAssertTrue(more.waitForExistence(timeout: 10))
        shot("feedback-emoji-and-photo")
        more.tap()
        let export = app.buttons["Export document"]
        XCTAssertTrue(export.waitForExistence(timeout: 5))
        export.tap()
        XCTAssertTrue(app.buttons["Export as Markdown"].exists)
        shot("feedback-document-export")
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.1,dy: 0.6)).tap()
        more.tap()
        let editing = app.buttons["Editing and formatting"]
        XCTAssertTrue(editing.waitForExistence(timeout: 5))
        editing.tap()
        app.collectionViews.buttons["Insert content"].firstMatch.tap()
        let insert = app.tables["fei.insert.controls"]
        XCTAssertTrue(insert.waitForExistence(timeout: 5))
        for title in ["Photo Library","Image from Files","Video or attachment from Files"] {
            XCTAssertTrue(insert.staticTexts[title].exists,title)
        }
        shot("feedback-attachment-source")
    }

    func testStopSharingKeepsPersonalBrowserAndOriginalOpen() {
        continueAfterFailure = false
        let app = XCUIApplication()
        let pad = UIDevice.current.userInterfaceIdiom == .pad
        XCUIDevice.shared.orientation = pad ? .landscapeLeft : .portrait
        app.launchArguments += ["-AppleLanguages","(en)"]
        app.launchEnvironment["FEI_NOTES_MODE"] = "cloud"
        app.launchEnvironment["FEI_NOTES_CLOUD_CHANNEL"] = "44ecb219-6dec-4b51-ae62-bcd575b86813"
        app.launchEnvironment["FEI_QA_SYNC_BADGE"] = "1"
        app.launchEnvironment["FEI_QA_PERSONAL_SYNC_STATE"] = "ready"
        app.launchEnvironment["FEI_QA_OFFLINE_INVITATION"] = "1"
        app.launchEnvironment["FEI_QA_STOP_SHARE_DELAY"] = "1"
        app.launchEnvironment["FEI_QA_SHARE_URL_FRAGMENT"] = "1"
        app.launchEnvironment["FEI_QA_SLOW_SHARE_MEMBERS"] = "1"
        app.launch()

        let tabs = app.segmentedControls["fei.notes.tabs"]
        let personal = tabs.buttons["My documents"]
        let shared = tabs.buttons["Shared documents"]
        let list = app.tables["fei.notes.list"]
        let note = list.staticTexts["FEI_PERSONAL_SESSION"].firstMatch
        XCTAssertTrue(note.waitForExistence(timeout: 12))
        XCTAssertGreaterThan(list.cells.count, 1)

        note.press(forDuration: 0.8)
        let share = app.buttons["Share document"]
        let manage = app.buttons["Members and access"]
        if share.waitForExistence(timeout: 3) {
            share.tap()
            let publicLink = app.buttons["fei.setting.option.share-audience.link"]
            XCTAssertTrue(publicLink.waitForExistence(timeout: 8)); publicLink.tap()
            app.buttons["fei.share.create"].tap()
            XCTAssertTrue(app.buttons["fei.share.show-members"].waitForExistence(timeout: 12))
            app.buttons["fei.share.done"].tap()
        } else {
            XCTAssertTrue(manage.exists)
            manage.tap()
            let done = app.buttons["fei.share.done"]
            let ready = XCTNSPredicateExpectation(predicate: NSPredicate(format: "enabled == true"),object: done)
            XCTAssertEqual(XCTWaiter.wait(for: [ready],timeout: 8),.completed)
            done.tap()
            XCTAssertTrue(done.waitForNonExistence(timeout: 5))
        }
        XCTAssertTrue(note.waitForExistence(timeout: 8) && personal.isSelected)
        for _ in 0..<3 where !note.isHittable { list.swipeUp() }
        XCTAssertTrue(note.isHittable)
        note.press(forDuration: 0.8)
        app.buttons["Stop sharing"].tap()
        let listConfirmation = app.alerts["Stop sharing"]
        XCTAssertTrue(listConfirmation.waitForExistence(timeout: 5))
        shot("stop-original-list-confirmation")
        listConfirmation.buttons["fei.confirm.cancel"].firstMatch.tap()
        XCTAssertTrue(note.waitForExistence(timeout: 8) && personal.isSelected)
        note.tap()

        let editor = app.navigationBars["FEI_PERSONAL_SESSION"]
        XCTAssertTrue(editor.waitForExistence(timeout: 8))
        app.buttons["fei.share"].tap()
        let openPermissions = app.buttons["fei.share.permissions"]
        if openPermissions.waitForExistence(timeout: 2) { openPermissions.tap() }
        let stop = app.buttons["fei.setting.share-end"]
        let close = app.buttons["fei.setting.share-close-link"]
        let linkDetails = app.cells["fei.setting.share-link-permission"]
        let accessTable = app.tables["fei.share.panel-scroll"]
        let copy = app.buttons["fei.setting.share-copy"]
        XCTAssertTrue(copy.waitForExistence(timeout: 8))
        XCTAssertLessThanOrEqual(linkDetails.frame.maxY,copy.frame.minY)
        if !close.isHittable { accessTable.swipeUp() }
        XCTAssertTrue(close.isHittable)
        if !stop.isHittable { accessTable.swipeUp() }
        XCTAssertTrue(stop.isHittable)
        XCTAssertEqual(stop.label,"Stop sharing")
        XCTAssertLessThanOrEqual(copy.frame.maxY,close.frame.minY)
        XCTAssertLessThan(close.frame.maxY,stop.frame.minY)
        XCTAssertEqual(copy.frame.minX,close.frame.minX,accuracy: 1)
        let panelTop = accessTable.frame.minY
        copy.tap()
        let loading = XCTNSPredicateExpectation(predicate: NSPredicate(format: "value CONTAINS[c] %@", "iCloud"),object: copy)
        XCTAssertEqual(XCTWaiter.wait(for: [loading],timeout: 2),.completed)
        XCTAssertFalse(app.staticTexts["fei.share.invitation-status"].exists)
        XCTAssertEqual(accessTable.frame.minY,panelTop,accuracy: 1)
        shot("sharing-copy-in-progress")
        let toast = app.otherElements["fei.share.toast"]
        XCTAssertTrue(toast.waitForExistence(timeout: 5))
        XCTAssertTrue(toast.label.contains("invitation copied"))
        XCTAssertEqual(app.descendants(matching: .any).matching(identifier: "fei.share.toast").count, 1)
        XCTAssertFalse(app.otherElements["fei.notes.notice"].exists)
        shot("sharing-copy-toast")
        XCTAssertTrue(toast.waitForNonExistence(timeout: 5))

        shot("stop-original-before")
        if !close.isHittable { app.tables["fei.share.panel-scroll"].swipeUp() }
        close.tap()
        let closeConfirmation = app.alerts["Close public link"]
        XCTAssertTrue(closeConfirmation.waitForExistence(timeout: 5))
        shot("close-link-only-confirmation")
        closeConfirmation.buttons["Cancel"].firstMatch.tap()
        if !stop.isHittable { accessTable.swipeUp() }
        XCTAssertTrue(stop.isHittable)
        stop.tap()
        let confirmation = app.alerts["Stop sharing"]
        XCTAssertTrue(confirmation.waitForExistence(timeout: 5))
        let effect = confirmation.staticTexts.containing(NSPredicate(format: "label CONTAINS %@", "Any public link stops working.")).firstMatch
        XCTAssertTrue(effect.exists && effect.label.contains("keep the original document"))
        shot("stop-original-permissions-confirmation")
        confirmation.buttons["fei.confirm.cancel"].firstMatch.tap()
        XCTAssertTrue(stop.waitForExistence(timeout: 5))
        stop.tap()
        confirmation.buttons["fei.confirm.ok"].firstMatch.tap()
        if pad {
            let working = XCTNSPredicateExpectation(predicate: NSPredicate { _,_ in
                personal.exists && personal.isSelected && list.cells.count > 1
            },object: nil)
            XCTAssertEqual(XCTWaiter.wait(for: [working],timeout: 4),.completed)
            shot("stop-original-during")
        }

        let restored = XCTNSPredicateExpectation(predicate: NSPredicate { _,_ in
            editor.exists && app.buttons["fei.share"].label == "Share" && !stop.exists
                && (!pad || personal.isSelected && list.cells.count > 1)
        },object: nil)
        XCTAssertEqual(XCTWaiter.wait(for: [restored],timeout: 12),.completed)
        shot("stop-original-after")
        if !pad { editor.buttons.firstMatch.tap() }
        XCTAssertTrue(list.waitForExistence(timeout: 8))
        XCTAssertTrue(personal.isSelected && !shared.isSelected && note.exists)
        XCTAssertGreaterThan(list.cells.count, 1)
    }

    func testEndedSharedOriginalOpensAndOffersPersonalDeletion() {
        continueAfterFailure = false
        let app = XCUIApplication()
        let pad = UIDevice.current.userInterfaceIdiom == .pad
        XCUIDevice.shared.orientation = pad ? .landscapeLeft : .portrait
        app.launchArguments += ["-AppleLanguages","(en)"]
        app.launchEnvironment["FEI_NOTES_MODE"] = "cloud"
        app.launchEnvironment["FEI_NOTES_CLOUD_CHANNEL"] = "44ecb219-6dec-4b51-ae62-bcd575b86813"
        app.launchEnvironment["FEI_QA_SYNC_BADGE"] = "1"
        app.launchEnvironment["FEI_QA_PERSONAL_SYNC_STATE"] = "ready"
        app.launchEnvironment["FEI_QA_OFFLINE_INVITATION"] = "1"
        app.launch()

        let list = app.tables["fei.notes.list"]
        let title = "FEI_PERSONAL_SESSION"
        let original = list.staticTexts[title].firstMatch
        let editor = app.navigationBars[title]
        XCTAssertTrue(original.waitForExistence(timeout: 12))
        if !pad {
            original.tap()
            XCTAssertTrue(editor.waitForExistence(timeout: 8))
            XCTAssertEqual(app.buttons["fei.share"].label,"Share")
            shot("ended-original-open")
            editor.buttons.firstMatch.tap()
            XCTAssertTrue(original.waitForExistence(timeout: 8))
        }
        original.press(forDuration: 0.8)
        let delete = app.buttons["Delete document"]
        XCTAssertTrue(delete.waitForExistence(timeout: 5))
        delete.tap()
        let confirmation = app.alerts["Delete \(title)?"]
        XCTAssertTrue(confirmation.waitForExistence(timeout: 8))
        XCTAssertTrue(confirmation.staticTexts.containing(NSPredicate(format: "label CONTAINS[c] %@", "Trash")).firstMatch.exists)
        shot("ended-original-delete")
        if pad {
            confirmation.buttons["fei.confirm.cancel"].firstMatch.tap()
            XCTAssertTrue(confirmation.waitForNonExistence(timeout: 5))
            original.tap()
            XCTAssertTrue(editor.waitForExistence(timeout: 8))
            XCTAssertEqual(app.buttons["fei.share"].label,"Share")
            shot("ended-original-open")
        } else {
            confirmation.buttons["fei.confirm.ok"].firstMatch.tap()
            XCTAssertTrue(confirmation.waitForNonExistence(timeout: 5))
            XCTAssertTrue(original.waitForNonExistence(timeout: 8))
        }
    }

    func testVersionedInvitationOpensNativeConfirmation() {
        continueAfterFailure = false
        let app = XCUIApplication()
        XCUIDevice.shared.orientation = UIDevice.current.userInterfaceIdiom == .pad ? .landscapeLeft : .portrait
        let apple = "https://www.icloud.com/share/synthetic-fei-ui?source=qa#Document"
        let token = Data(apple.utf8).base64EncodedString().replacingOccurrences(of: "+",with: "-")
            .replacingOccurrences(of: "/",with: "_").replacingOccurrences(of: "=",with: "")
        app.launchArguments += ["-AppleLanguages","(en)"]
        app.launchEnvironment["FEI_NOTES_MODE"] = "cloud"
        app.launchEnvironment["FEI_NOTES_CLOUD_CHANNEL"] = "44ecb219-6dec-4b51-ae62-bcd575b86813"
        app.launchEnvironment["FEI_QA_SYNC_BADGE"] = "1"
        app.launchEnvironment["FEI_QA_PERSONAL_SYNC_STATE"] = "ready"
        app.launchEnvironment["FEI_QA_OFFLINE_INVITATION"] = "1"
        app.launchEnvironment["FEI_MOBILE_QA_INVITATION_URL"] = "feinotes://share/?v=2&u=" + token
        app.launch()

        let field = app.textFields["fei.share.invitation-link"]
        XCTAssertTrue(field.waitForExistence(timeout: 12))
        XCTAssertEqual(field.value as? String,"https://feinotes.app/share/?v=2&u=" + token)
        let accept = app.buttons["fei.share.accept"]
        XCTAssertTrue(accept.isEnabled)
        XCTAssertFalse(app.navigationBars["FEI_SHARED_READONLY"].exists)
        shot("v2-invitation-confirmation")
        accept.tap()
        XCTAssertTrue(app.navigationBars["FEI_SHARED_READONLY"].waitForExistence(timeout: 12))
        shot("v2-invitation-opened")
    }

    func testPersonalDocumentSharingAudienceAndPermissions() {
        continueAfterFailure = false
        let app = XCUIApplication()
        let pad = UIDevice.current.userInterfaceIdiom == .pad
        XCUIDevice.shared.orientation = pad ? .landscapeLeft : .portrait
        app.launchArguments += ["-AppleLanguages", "(en)"]
        app.launchEnvironment["FEI_NOTES_MODE"] = "cloud"
        app.launchEnvironment["FEI_NOTES_CLOUD_CHANNEL"] = "44ecb219-6dec-4b51-ae62-bcd575b86813"
        app.launchEnvironment["FEI_QA_SYNC_BADGE"] = "1"
        app.launchEnvironment["FEI_QA_PERSONAL_SYNC_STATE"] = "ready"
        app.launchEnvironment["FEI_QA_OFFLINE_INVITATION"] = "1"
        app.launch()

        let tabs = app.segmentedControls["fei.notes.tabs"]
        let list = app.tables["fei.notes.list"]
        let personal = list.staticTexts["FEI_PERSONAL_SESSION"]
        let sharedEditor = app.navigationBars["FEI_SHARED_READONLY"]
        XCTAssertTrue(personal.waitForExistence(timeout: 12))
        if pad {
            tabs.buttons["Shared documents"].tap()
            let received = list.staticTexts["FEI_SHARED_READONLY"]
            XCTAssertTrue(received.waitForExistence(timeout: 8)); received.tap()
            XCTAssertTrue(sharedEditor.waitForExistence(timeout: 8))
            tabs.buttons["My documents"].tap()
            XCTAssertTrue(personal.waitForExistence(timeout: 8))
            XCTAssertTrue(sharedEditor.exists)
        }
        personal.press(forDuration: 0.8)
        let share = app.buttons["Share document"]
        XCTAssertTrue(share.waitForExistence(timeout: 5)); share.tap()
        let invitationBar = app.navigationBars["Share document"]
        XCTAssertTrue(invitationBar.waitForExistence(timeout: 8))
        if !pad {
            XCTAssertLessThan(invitationBar.frame.minY, app.frame.height * 0.25, "Creating a share invitation should start expanded on iPhone")
        }
        XCTAssertTrue(app.staticTexts["FEI_PERSONAL_SESSION"].exists)
        shot("personal-share-invited-default")

        let directTop = invitationBar.frame.minY
        let invited = app.buttons["fei.setting.option.share-audience.invited"]
        let publicLink = app.buttons["fei.setting.option.share-audience.link"]
        let email = app.textFields["fei.setting.share-invite"]
        let create = app.buttons["fei.share.create"]
        XCTAssertTrue(invited.exists && publicLink.exists && email.exists)
        XCTAssertTrue(invited.isSelected)
        XCTAssertFalse(create.isEnabled)
        let directBottom = app.tables["fei.share.panel-scroll"].frame.maxY

        func changePermission(_ id: String, to title: String) {
            let button = app.buttons["fei.setting." + id]
            XCTAssertTrue(button.waitForExistence(timeout: 5))
            button.tap()
            let option = app.buttons[title]
            XCTAssertTrue(option.waitForExistence(timeout: 5))
            option.tap()
            XCTAssertTrue(button.label.contains(title))
        }

        changePermission("share-permission", to: "Can edit")
        changePermission("share-permission", to: "Can view")
        publicLink.tap()
        XCTAssertTrue(publicLink.isSelected)
        XCTAssertFalse(email.exists)
        XCTAssertTrue(create.isEnabled)
        XCTAssertEqual(create.label, "Create invitation")
        changePermission("share-public-permission", to: "Can edit")
        let publicEditWarning = app.staticTexts.containing(NSPredicate(format: "label CONTAINS %@", "can edit this document")).firstMatch
        XCTAssertTrue(publicEditWarning.exists)
        shot("personal-share-public-editable")
        changePermission("share-public-permission", to: "Can view")
        XCTAssertFalse(publicEditWarning.exists)
        invited.tap()
        XCTAssertTrue(email.exists)
        if pad {
            XCTAssertTrue(email.isHittable && create.isHittable)
            email.tap()
            email.typeText("preview@example.test")
            XCTAssertTrue(email.isHittable && create.isHittable && create.isEnabled)
            shot("personal-share-keyboard")
        }
        app.buttons["fei.share.done"].tap()
        XCTAssertTrue(personal.waitForExistence(timeout: 8))
        XCTAssertEqual(sharedEditor.exists, pad)
        if pad {
            tabs.buttons["Shared documents"].tap()
            let owner = list.staticTexts["FEI_SHARED_WRITABLE"].firstMatch
            XCTAssertTrue(owner.waitForExistence(timeout: 8))
            owner.tap()
            XCTAssertTrue(app.navigationBars["FEI_SHARED_WRITABLE"].waitForExistence(timeout: 8))
            app.buttons["fei.share"].tap()
            let accessButton = app.buttons["fei.share.permissions"]
            if accessButton.exists { accessButton.tap() }
            let accessBar = app.navigationBars["Document sharing access"]
            XCTAssertTrue(accessBar.waitForExistence(timeout: 8))
            XCTAssertEqual(accessBar.frame.minY,directTop,accuracy: 1)
            let accessTable = app.tables["fei.share.panel-scroll"]
            XCTAssertEqual(accessTable.frame.maxY,directBottom,accuracy: 1)
            shot("personal-share-matching-access")
            let stop = app.buttons["fei.setting.share-end"]
            if !stop.isHittable { accessTable.swipeUp() }
            XCTAssertTrue(stop.isHittable)
        }
    }

    func testSharingOverviewInvitationAndCreation() {
        continueAfterFailure = false
        let app = XCUIApplication()
        let pad = UIDevice.current.userInterfaceIdiom == .pad
        XCUIDevice.shared.orientation = pad ? .landscapeLeft : .portrait
        app.launchArguments += ["-AppleLanguages","(en)"]
        app.launchEnvironment["FEI_NOTES_MODE"] = "cloud"
        app.launchEnvironment["FEI_NOTES_CLOUD_CHANNEL"] = "44ecb219-6dec-4b51-ae62-bcd575b86813"
        app.launchEnvironment["FEI_QA_SYNC_BADGE"] = "1"
        app.launchEnvironment["FEI_QA_PERSONAL_SYNC_STATE"] = "ready"
        app.launchEnvironment["FEI_QA_OFFLINE_INVITATION"] = "1"
        app.launch()
        let tabs = app.segmentedControls["fei.notes.tabs"]
        let more = app.buttons["fei.library-actions"].firstMatch
        XCTAssertTrue(tabs.waitForExistence(timeout: 12))
        tabs.buttons["Shared documents"].tap()
        XCTAssertFalse(app.buttons["fei.new"].exists)
        let owner = app.tables["fei.notes.list"].staticTexts["FEI_SHARED_WRITABLE"].firstMatch
        XCTAssertTrue(owner.waitForExistence(timeout: 8))
        if pad {
            owner.tap()
            XCTAssertTrue(app.navigationBars["FEI_SHARED_WRITABLE"].waitForExistence(timeout: 8))
            app.buttons["fei.share"].tap()
            if app.buttons["fei.share.permissions"].exists { app.buttons["fei.share.permissions"].tap() }
        } else {
            owner.press(forDuration: 0.8)
            app.buttons["Members and access"].tap()
        }
        let accessTitle = app.navigationBars["Document sharing access"]
        let participants = app.staticTexts["Participants"]
        let links = app.staticTexts["Link access"]
        XCTAssertTrue(participants.waitForExistence(timeout: 8))
        XCTAssertTrue(accessTitle.exists)
        if !pad { XCTAssertLessThan(accessTitle.frame.minY, app.frame.height * 0.25) }
        let refresh = app.buttons["fei.setting.share-refresh"]
        XCTAssertTrue(refresh.isHittable)
        XCTAssertGreaterThan(refresh.frame.minY,participants.frame.minY)
        refresh.tap()
        XCTAssertTrue(app.buttons["fei.setting.share-add"].waitForExistence(timeout: 8))
        XCTAssertFalse(app.tables["fei.settings.list"].exists)
        XCTAssertTrue(app.staticTexts["Owner"].exists)
        XCTAssertTrue(links.exists)
        XCTAssertLessThan(participants.frame.minY,links.frame.minY)
        XCTAssertFalse(app.buttons["fei.share.members-page"].exists)
        XCTAssertFalse(app.buttons["fei.share.link-page"].exists)
        let add = app.buttons["fei.setting.share-add"]
        let copy = app.buttons["fei.setting.share-copy"]
        let accessRange = app.cells["fei.setting.share-audience-info"]
        let accessScroll = app.tables["fei.share.panel-scroll"]
        XCTAssertGreaterThan(add.frame.minY,participants.frame.maxY)
        XCTAssertLessThan(add.frame.maxY,links.frame.minY)
        XCTAssertFalse(app.buttons["fei.share.access-more"].exists)
        shot("sharing-member-access-panel")
        if !copy.isHittable { accessScroll.swipeUp() }
        XCTAssertTrue(copy.isHittable)
        XCTAssertTrue(accessRange.exists)
        XCTAssertGreaterThanOrEqual(copy.frame.minY,accessRange.frame.maxY)
        shot("sharing-invited-link-scrolled")
        if !add.isHittable { accessScroll.swipeDown() }
        let addedParticipant = app.buttons["fei.setting.member:visual-review-participant"]
        if addedParticipant.exists {
            addedParticipant.tap()
            app.buttons["Remove participant"].tap()
            let removal = app.alerts["Remove participant"]
            XCTAssertTrue(removal.waitForExistence(timeout: 8))
            XCTAssertTrue(removal.staticTexts["Lin Chen will lose access."].exists)
            shot("sharing-remove-participant-alert")
            removal.buttons["Cancel"].tap()
            XCTAssertTrue(addedParticipant.exists)
        }
        XCTAssertTrue(accessTitle.exists)
        XCTAssertFalse(app.buttons["fei.share.access-back"].exists)
        let accessFrame = accessTitle.frame
        add.tap()
        let invitationBar = app.navigationBars["Invite participant"]
        let invitationBack = invitationBar.buttons["fei.share.invitation-back"]
        XCTAssertTrue(invitationBack.waitForExistence(timeout: 8))
        XCTAssertEqual(invitationBar.frame.minY,accessFrame.minY,accuracy: 1)
        XCTAssertFalse(app.buttons["fei.setting.share-back"].exists)
        shot("sharing-invite-same-sheet")
        invitationBack.tap()
        XCTAssertTrue(accessTitle.waitForExistence(timeout: 8))
        if pad { XCTAssertEqual(accessTitle.frame.minY,accessFrame.minY,accuracy: 1) }
        XCTAssertTrue(app.staticTexts["Owner"].exists)
        app.buttons["fei.share.done"].tap()
        if pad {
            app.buttons["fei.more"].tap()
            XCTAssertFalse(app.buttons["Accept invitation"].exists)
            app.navigationBars["FEI_SHARED_WRITABLE"].tap()
        }
        more.tap()
        app.buttons["Accept invitation"].tap()
        let link = app.textFields["fei.share.invitation-link"]
        let accept = app.buttons["fei.share.accept"]
        XCTAssertTrue(link.waitForExistence(timeout: 8),app.debugDescription)
        XCTAssertFalse(accept.isEnabled)
        XCTAssertFalse(app.tables["fei.settings.list"].exists)
        if !pad {
            XCTAssertGreaterThan(app.navigationBars["Accept invitation"].frame.minY, app.frame.height * 0.28)
        }
        shot("sharing-invitation-form")
        link.tap()
        link.typeText("invalid")
        XCTAssertTrue(accept.isEnabled)
        accept.tap()
        let invitationStatus = app.staticTexts["fei.share.invitation-status"]
        XCTAssertTrue(invitationStatus.waitForExistence(timeout: 8))
        XCTAssertLessThan(link.frame.minY, invitationStatus.frame.minY)
        XCTAssertEqual(link.value as? String, "invalid")
        shot("sharing-invitation-invalid")
        app.buttons["fei.share.done"].tap()
        XCTAssertTrue(more.waitForExistence(timeout: 8))
        if pad {
            XCTAssertTrue(app.navigationBars["FEI_SHARED_WRITABLE"].exists)
            XCTAssertTrue(owner.exists)
        }
        more.tap()
        app.buttons["Create and share"].tap()
        shot("sharing-overview-create-menu")
        app.buttons["New shared document"].tap()
        let newShareName = app.textFields["fei.setting.share-new-name"]
        XCTAssertTrue(newShareName.waitForExistence(timeout: 8))
        let newShareBar = app.navigationBars.containing(.button, identifier: "fei.share.create").firstMatch
        XCTAssertTrue(newShareBar.exists)
        if !pad { XCTAssertLessThan(newShareBar.frame.minY, app.frame.height * 0.25) }
        shot("sharing-new-document-form")
        app.buttons["fei.share.done"].tap()
        XCTAssertTrue(more.waitForExistence(timeout: 8))
        more.tap()
        app.buttons["Create and share"].tap()
        app.buttons["New shared folder"].tap()
        let name = app.textFields["fei.setting.share-new-name"]
        XCTAssertTrue(name.waitForExistence(timeout: 8))
        if !pad { XCTAssertLessThan(newShareBar.frame.minY, app.frame.height * 0.25) }
        let publicLink = app.buttons["fei.setting.option.share-audience.link"]
        XCTAssertTrue(publicLink.exists)
        publicLink.tap()
        XCTAssertFalse(app.textFields["fei.setting.share-invite"].exists)
        XCTAssertFalse(app.buttons["fei.share.create"].isEnabled)
        name.tap()
        name.typeText("New public folder")
        XCTAssertTrue(app.buttons["fei.share.create"].isEnabled)
        shot("sharing-new-folder-form")
        app.buttons["fei.share.create"].tap()
        let result = app.buttons["fei.share.show-members"]
        XCTAssertTrue(result.waitForExistence(timeout: 12))
        shot("sharing-folder-invitation-result")
        result.tap()
        XCTAssertTrue(participants.waitForExistence(timeout: 8))
        XCTAssertFalse(app.tables["fei.settings.list"].exists)
        XCTAssertTrue(links.exists)
        XCTAssertTrue(app.staticTexts["Anyone with the link"].exists)
        XCTAssertEqual(app.buttons.matching(identifier: "fei.setting.share-copy").count,1)
        shot("sharing-public-folder-access")
        let stop = app.buttons["fei.setting.share-end"]
        let close = app.buttons["fei.setting.share-close-link"]
        let accessTable = app.tables["fei.share.panel-scroll"]
        if !pad {
            let bar = app.navigationBars["Folder sharing access"]
            XCTAssertLessThan(bar.frame.minY, app.frame.height * 0.25)
        }
        if !stop.isHittable { accessTable.swipeUp() }
        XCTAssertTrue(stop.isHittable && close.exists)
        stop.tap()
        let stopAlert = app.alerts["Stop sharing"]
        XCTAssertTrue(stopAlert.waitForExistence(timeout: 8))
        shot("sharing-stop-alert")
        stopAlert.buttons["fei.confirm.cancel"].firstMatch.tap()
        XCTAssertTrue(stop.waitForExistence(timeout: 8))
        XCTAssertTrue(app.staticTexts["Anyone with the link"].exists)
        if !close.isHittable { app.tables["fei.share.panel-scroll"].swipeUp() }
        close.tap()
        let closeAlert = app.alerts["Close public link"]
        XCTAssertTrue(closeAlert.waitForExistence(timeout: 8))
        closeAlert.buttons["Close public link"].firstMatch.tap()
        XCTAssertTrue(app.staticTexts["Public link closed"].waitForExistence(timeout: 8))
        XCTAssertTrue(stop.isHittable)
        XCTAssertFalse(app.buttons["fei.setting.share-copy"].exists)
        shot("sharing-public-folder-link-closed")
        app.buttons["fei.share.done"].tap()
        XCTAssertFalse(app.tables["fei.settings.list"].exists)
        tabs.buttons["All Favorites"].tap()
        XCTAssertFalse(app.buttons["fei.new"].exists)
        more.tap()
        XCTAssertFalse(app.buttons["Import documents"].exists)
        XCTAssertFalse(app.buttons["Create and share"].exists)
        shot("sharing-favorites-menu")
    }

    func testChineseSharingActionLabels() {
        continueAfterFailure = false
        let app = XCUIApplication()
        let pad = UIDevice.current.userInterfaceIdiom == .pad
        XCUIDevice.shared.orientation = pad ? .landscapeLeft : .portrait
        app.launchArguments += ["-AppleLanguages", "(zh-Hans)"]
        app.launchEnvironment["FEI_NOTES_MODE"] = "cloud"
        app.launchEnvironment["FEI_NOTES_CLOUD_CHANNEL"] = "44ecb219-6dec-4b51-ae62-bcd575b86813"
        app.launchEnvironment["FEI_QA_SYNC_BADGE"] = "1"
        app.launchEnvironment["FEI_QA_PERSONAL_SYNC_STATE"] = "ready"
        app.launchEnvironment["FEI_QA_OFFLINE_INVITATION"] = "1"
        app.launch()

        let tab = app.segmentedControls["fei.notes.tabs"].buttons["共享文档"]
        XCTAssertTrue(tab.waitForExistence(timeout: 12))
        tab.tap()
        let document = app.tables["fei.notes.list"].staticTexts["FEI_SHARED_WRITABLE"].firstMatch
        XCTAssertTrue(document.waitForExistence(timeout: 8))
        document.tap()
        let share = app.buttons["fei.share"]
        XCTAssertTrue(share.waitForExistence(timeout: 8))
        share.tap()
        let permissions = app.buttons["fei.share.permissions"]
        if permissions.exists { permissions.tap() }
        let refresh = app.buttons["fei.setting.share-refresh"]
        XCTAssertTrue(refresh.waitForExistence(timeout: 8))
        XCTAssertEqual(refresh.label, "刷新成员")
        let add = app.buttons["fei.setting.share-add"]
        XCTAssertEqual(add.label, "添加参与者")
        let list = app.tables["fei.share.panel-scroll"]
        let copy = app.buttons["fei.setting.share-copy"]
        if !copy.isHittable { list.swipeUp() }
        XCTAssertTrue(copy.isHittable)
        XCTAssertEqual(copy.label, "复制邀请")
        shot("sharing-chinese-actions")
    }

    func testColdSharingAccessFromList() {
        continueAfterFailure = false
        let app = XCUIApplication()
        XCUIDevice.shared.orientation = UIDevice.current.userInterfaceIdiom == .pad ? .landscapeLeft : .portrait
        app.launchArguments += ["-AppleLanguages","(en)"]
        app.launchEnvironment["FEI_NOTES_MODE"] = "cloud"
        app.launchEnvironment["FEI_NOTES_CLOUD_CHANNEL"] = "44ecb219-6dec-4b51-ae62-bcd575b86813"
        app.launchEnvironment["FEI_QA_SYNC_BADGE"] = "1"
        app.launchEnvironment["FEI_QA_PERSONAL_SYNC_STATE"] = "ready"
        app.launchEnvironment["FEI_QA_OFFLINE_INVITATION"] = "1"
        app.launch()
        let tabs = app.segmentedControls["fei.notes.tabs"]
        XCTAssertTrue(tabs.waitForExistence(timeout: 12))
        tabs.buttons["Shared documents"].tap()
        let list = app.tables["fei.notes.list"]
        let document = list.staticTexts["FEI_SHARED_READONLY"]
        XCTAssertTrue(document.waitForExistence(timeout: 8))
        document.press(forDuration: 0.8)
        app.buttons["View sharing access"].tap()
        let retry = app.buttons["fei.setting.share-access-retry"]
        XCTAssertTrue(retry.waitForExistence(timeout: 10))
        XCTAssertTrue(app.staticTexts["Could not confirm access"].exists)
        XCTAssertTrue(app.staticTexts["fei.share.invitation-status"].isHittable)
        retry.tap()
        XCTAssertTrue(app.staticTexts["Can view"].waitForExistence(timeout: 10))
        shot("cold-document-sharing-access")
        app.buttons["fei.share.done"].tap()
        XCTAssertTrue(document.waitForExistence(timeout: 8))
        let folder = list.staticTexts["FEI_COLD_SHARED_FOLDER"]
        XCTAssertTrue(folder.waitForExistence(timeout: 8))
        folder.press(forDuration: 0.8)
        app.buttons["Folder sharing access"].tap()
        XCTAssertTrue(app.staticTexts["Can view"].waitForExistence(timeout: 10))
        shot("cold-folder-sharing-access")
        app.buttons["fei.share.done"].tap()
        XCTAssertTrue(folder.waitForExistence(timeout: 8))
    }

    func testPublicFolderLinkErrorIsVisible() {
        continueAfterFailure = false
        let app = XCUIApplication()
        XCUIDevice.shared.orientation = UIDevice.current.userInterfaceIdiom == .pad ? .landscapeLeft : .portrait
        app.launchArguments += ["-AppleLanguages","(en)"]
        app.launchEnvironment["FEI_NOTES_MODE"] = "cloud"
        app.launchEnvironment["FEI_NOTES_CLOUD_CHANNEL"] = "44ecb219-6dec-4b51-ae62-bcd575b86813"
        app.launchEnvironment["FEI_QA_SYNC_BADGE"] = "1"
        app.launchEnvironment["FEI_QA_PERSONAL_SYNC_STATE"] = "ready"
        app.launchEnvironment["FEI_QA_OFFLINE_INVITATION"] = "1"
        app.launchEnvironment["FEI_QA_SHARE_REMOTE_DRAFT"] = "1"
        app.launch()
        let tabs = app.segmentedControls["fei.notes.tabs"]
        XCTAssertTrue(tabs.waitForExistence(timeout: 12))
        tabs.buttons["Shared documents"].tap()
        app.buttons["fei.library-actions"].firstMatch.tap()
        app.buttons["Create and share"].tap()
        app.buttons["New shared folder"].tap()
        let publicLink = app.buttons["fei.setting.option.share-audience.link"]
        XCTAssertTrue(publicLink.waitForExistence(timeout: 8))
        publicLink.tap()
        let name = app.textFields["fei.setting.share-new-name"]
        name.tap()
        let folderName = "Rejected link \(UUID().uuidString.prefix(6))"
        name.typeText(folderName)
        XCTAssertEqual(name.value as? String,folderName)
        app.buttons["fei.share.create"].tap()
        let status = app.staticTexts["fei.share.link-error"]
        let rejected = XCTNSPredicateExpectation(predicate: NSPredicate(format: "label CONTAINS[c] %@", "regional restriction"),object: status)
        XCTAssertEqual(XCTWaiter.wait(for: [rejected],timeout: 12),.completed)
        XCTAssertTrue(status.isHittable)
        let participants = app.staticTexts["Participants"]
        let links = app.staticTexts["Link access"]
        XCTAssertTrue(participants.exists)
        XCTAssertTrue(links.exists)
        XCTAssertLessThan(participants.frame.minY,links.frame.minY)
        XCTAssertGreaterThan(status.frame.minY,links.frame.minY)
        XCTAssertFalse(app.staticTexts["fei.share.invitation-status"].exists)
        let enable = app.buttons["fei.setting.share-retry-link"]
        XCTAssertTrue(enable.isEnabled)
        XCTAssertEqual(enable.label,"Enable public link")
        XCTAssertTrue(app.buttons["fei.setting.share-link-invite"].exists)
        shot("sharing-public-folder-error")
        app.buttons["fei.share.done"].tap()
        let folder = app.tables["fei.notes.list"].staticTexts[folderName].firstMatch
        XCTAssertTrue(folder.waitForExistence(timeout: 8))
        folder.press(forDuration: 0.8)
        app.buttons["Folder sharing access"].tap()
        XCTAssertTrue(enable.waitForExistence(timeout: 8))
        XCTAssertTrue(enable.isHittable)
        let scroll = app.tables["fei.share.panel-scroll"]
        XCTAssertLessThanOrEqual(enable.frame.maxY,scroll.frame.maxY + 1)
        XCTAssertEqual(enable.label,"Enable public link")
        let pending = app.staticTexts["Only invited Apple Accounts"]
        XCTAssertTrue(pending.exists)
        XCTAssertFalse(status.exists)
        let accessY = pending.frame.minY
        shot("sharing-public-folder-error-reopened")
        app.buttons["fei.setting.share-add"].tap()
        let back = app.buttons["fei.share.invitation-back"]
        XCTAssertTrue(back.waitForExistence(timeout: 8))
        XCTAssertFalse(app.buttons["fei.share.done"].exists)
        back.tap()
        XCTAssertTrue(pending.waitForExistence(timeout: 8))
        XCTAssertFalse(status.exists)
        XCTAssertEqual(pending.frame.minY,accessY,accuracy: 1)
        shot("sharing-public-folder-error-back-from-invite")
        enable.tap()
        XCTAssertTrue(app.staticTexts["Anyone with the link"].waitForExistence(timeout: 12))
        XCTAssertTrue(participants.exists)
        XCTAssertTrue(app.buttons["fei.setting.share-copy"].exists)
        XCTAssertTrue(app.cells["fei.setting.share-link-permission"].staticTexts["Can view"].exists)
    }

    func testSharedBoardCreationMenus() {
        continueAfterFailure = false
        let app = XCUIApplication()
        let pad = UIDevice.current.userInterfaceIdiom == .pad
        XCUIDevice.shared.orientation = pad ? .landscapeLeft : .portrait
        app.launchArguments += ["-AppleLanguages","(en)"]
        app.launchEnvironment["FEI_NOTES_MODE"] = "cloud"
        app.launchEnvironment["FEI_NOTES_CLOUD_CHANNEL"] = "44ecb219-6dec-4b51-ae62-bcd575b86813"
        app.launchEnvironment["FEI_QA_SYNC_BADGE"] = "1"
        app.launchEnvironment["FEI_QA_PERSONAL_SYNC_STATE"] = "ready"
        app.launchEnvironment["FEI_QA_OFFLINE_INVITATION"] = "1"
        app.launch()
        let list = app.tables["fei.notes.list"].firstMatch
        let more = app.buttons["fei.library-actions"].firstMatch
        let tabs = app.segmentedControls["fei.notes.tabs"]
        let boardNavigation = app.standaloneBoardNavigation
        func tap(_ item: XCUIElement) {
            XCTAssertTrue(item.waitForExistence(timeout: 12),app.debugDescription)
            item.tap()
        }
        func rowCoordinate(_ item: XCUIElement) -> XCUICoordinate {
            XCTAssertTrue(item.waitForExistence(timeout: 10),app.debugDescription)
            let frame = item.frame
            XCTAssertFalse(frame.isEmpty)
            return app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(
                dx: frame.midX - app.frame.minX,dy: frame.midY - app.frame.minY
            ))
        }
        func tapRow(_ title: String) {
            let item = list.staticTexts[title]
            if pad { rowCoordinate(item).tap() } else { tap(item) }
        }
        func closeBoard() {
            XCTAssertTrue(boardNavigation.waitForExistence(timeout: 12),app.debugDescription)
            XCTAssertFalse(app.buttons["fei.board.done"].exists)
            XCTAssertFalse(app.keyboards.firstMatch.exists)
            app.showBrowserFromStandaloneBoard()
        }
        tap(tabs.buttons["Shared documents"])
        tap(more)
        tap(app.buttons["Create and share"])
        XCTAssertTrue(app.buttons["New shared document"].exists)
        XCTAssertTrue(app.buttons["New shared folder"].exists)
        shot("shared-board-overview-menu")
        tap(app.buttons["New shared board"])
        XCTAssertTrue(app.navigationBars["New shared board"].waitForExistence(timeout: 8),app.debugDescription)
        let name = app.textFields["fei.setting.share-new-name"]
        XCTAssertTrue(name.exists)
        shot("shared-board-invitation-form")
        tap(app.buttons["fei.setting.option.share-audience.link"])
        let title = "Shared board QA " + String(UUID().uuidString.prefix(6))
        tap(name)
        name.typeText(title)
        tap(app.buttons["fei.share.create"])
        XCTAssertTrue(app.buttons["fei.share.show-members"].waitForExistence(timeout: 12),app.debugDescription)
        tap(app.buttons["fei.share.done"])
        tapRow(title)
        closeBoard()

        let root = list.staticTexts["FEI_SHARED_FOLDER"]
        XCTAssertTrue(root.waitForExistence(timeout: 10),app.debugDescription)
        if pad { rowCoordinate(root).press(forDuration: 1) } else { root.press(forDuration: 1) }
        XCTAssertTrue(app.buttons["New board"].waitForExistence(timeout: 6))
        shot("shared-board-folder-row-menu")
        tap(app.buttons["New board"])
        closeBoard()
        if root.exists { tapRow("FEI_SHARED_FOLDER") }
        XCTAssertTrue(list.staticTexts["Untitled board"].waitForExistence(timeout: 10),app.debugDescription)
        tapRow("FEI_SHARED_CHILD_FOLDER")
        tap(more)
        tap(app.buttons["New"])
        XCTAssertTrue(app.buttons["New board"].waitForExistence(timeout: 6),app.debugDescription)
        shot("shared-board-folder-menu")
        tap(app.buttons["New board"])
        closeBoard()
        XCTAssertTrue(list.staticTexts["Untitled board"].waitForExistence(timeout: 10),app.debugDescription)
    }

    func testSharedFolderMenuRoundTrip() { checkSharedMenu(folder: true) }
    func testSharedFolderMenuCompactRoundTrip() {
        guard UIDevice.current.userInterfaceIdiom == .pad else { return }
        checkSharedMenu(folder: true,compact: true)
    }

    private func checkSharedMenu(folder: Bool,compact: Bool = false) {
        continueAfterFailure = false
        let app = XCUIApplication()
        let pad = UIDevice.current.userInterfaceIdiom == .pad
        XCUIDevice.shared.orientation = pad && !compact ? .landscapeLeft : .portrait
        app.launchArguments += ["-AppleLanguages", "(en)"]
        app.launchEnvironment["FEI_NOTES_MODE"] = "cloud"
        app.launchEnvironment["FEI_NOTES_CLOUD_CHANNEL"] = "44ecb219-6dec-4b51-ae62-bcd575b86813"
        if folder && pad { app.launchEnvironment["FEI_QA_FOLDER_TRANSITIONS"] = "1" }
        app.launch()

        let list = app.tables["fei.notes.list"]
        let more = app.buttons["fei.more"]
        let folderMore = app.buttons["fei.library-actions"]
        func row(_ name: String) -> XCUIElement {
            list.staticTexts[name].firstMatch
        }
        func menu(_ label: String) -> XCUIElement {
            app.descendants(matching: .any).matching(NSPredicate(format: "label == %@", label)).firstMatch
        }
        func tap(_ item: XCUIElement) {
            XCTAssertTrue(item.waitForExistence(timeout: 12), "\(item.debugDescription)\n\(app.debugDescription)")
            if compact && !item.isHittable {
                let frame = item.frame
                XCTAssertFalse(frame.isEmpty)
                app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(
                    dx: frame.midX - app.frame.minX,dy: frame.midY - app.frame.minY
                )).tap()
            } else {
                item.tap()
            }
        }
        func back(_ title: String) {
            tap(app.navigationBars[title].buttons.firstMatch)
        }
        func tapSharedTab() { tap(app.segmentedControls["fei.notes.tabs"].buttons["Shared documents"]) }

        tapSharedTab()
        shot("sharing-home")
        if !folder {
            tap(row("FEI_SHARED_READONLY"))
            XCTAssertTrue(app.navigationBars["FEI_SHARED_READONLY"].waitForExistence(timeout: 12))
            XCTAssertEqual(app.buttons["fei.share"].label, "Shared")
            shot("sharing-received-editor")
            tap(app.buttons["fei.share"])
            XCTAssertTrue(app.navigationBars["Document sharing access"].waitForExistence(timeout: 5))
            XCTAssertTrue(app.cells["fei.setting.access"].exists)
            XCTAssertTrue(app.cells["fei.setting.share-source"].exists)
            shot("sharing-received-access")
            XCTAssertFalse(app.cells["fei.setting.invite-writer"].exists)
            tap(app.buttons["fei.share.done"])
            tap(more)
            XCTAssertFalse(menu("Return to my library").exists)
            XCTAssertFalse(menu("Document sharing access").exists)
            shot("sharing-received-menu")
            tap(menu("Sync status"))
            XCTAssertTrue(app.cells["fei.shared-sync.status"].waitForExistence(timeout: 5))
            XCTAssertFalse(app.cells["fei.setting.history-limit"].exists)
            XCTAssertFalse(app.cells["fei.setting.library-switch"].exists)
            shot("sharing-received-sync")
            tap(app.buttons["fei.shared-sync.done"])
            XCTAssertTrue(app.navigationBars["FEI_SHARED_READONLY"].waitForExistence(timeout: 5))
            if !pad { back("FEI_SHARED_READONLY") }
            XCTAssertTrue(row("FEI_SHARED_FOLDER").waitForExistence(timeout: 8))
            return
        }

        tap(row("FEI_SHARED_FOLDER"))
        XCTAssertTrue(row("FEI_SHARED_CHILD_FOLDER").waitForExistence(timeout: 8), app.debugDescription)
        if pad { XCTAssertEqual(folderMore.value as? String,"animated push") }
        shot("sharing-root-toolbar")
        tap(app.buttons["fei.folder.share"])
        XCTAssertTrue(app.navigationBars["Folder sharing access"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.cells["fei.setting.access"].exists)
        tap(app.buttons["fei.share.done"])
        XCTAssertTrue(row("FEI_SHARED_CHILD_FOLDER").waitForExistence(timeout: 5))
        tap(folderMore)
        XCTAssertFalse(app.buttons.matching(NSPredicate(format: "label == %@ AND identifier != %@", "Folder sharing access", "fei.folder.share")).firstMatch.exists)
        shot("sharing-root-menu")
        tap(menu("Sync status"))
        XCTAssertTrue(app.cells["fei.shared-sync.status"].waitForExistence(timeout: 5))
        tap(app.buttons["fei.shared-sync.done"])
        tap(row("FEI_SHARED_CHILD_FOLDER"))
        if pad { XCTAssertEqual(folderMore.value as? String,"animated push") }
        tap(app.buttons["fei.folder.share"])
        XCTAssertTrue(app.navigationBars["Folder sharing access"].waitForExistence(timeout: 5))
        tap(app.buttons["fei.share.done"])
        tap(folderMore)
        XCTAssertFalse(app.buttons.matching(NSPredicate(format: "label == %@ AND identifier != %@", "Folder sharing access", "fei.folder.share")).firstMatch.exists)
        shot("sharing-child-menu")
        tap(menu("Sync status"))
        XCTAssertTrue(app.cells["fei.shared-sync.status"].waitForExistence(timeout: 5))
        tap(app.buttons["fei.shared-sync.done"])
        tap(row("FEI_SHARED_FOLDER_DOCUMENT"))
        XCTAssertTrue(app.navigationBars["FEI_SHARED_FOLDER_DOCUMENT"].waitForExistence(timeout: 5))
        XCTAssertEqual(app.buttons["fei.share"].label, "Shared")
        if pad {
            let parent = app.buttons["fei.browser.parent"]
            if compact && !parent.exists { tap(app.buttons["fei.ipad.focus"]) }
            tap(parent)
            XCTAssertTrue(row("FEI_SHARED_CHILD_FOLDER").waitForExistence(timeout: 5))
            XCTAssertEqual(folderMore.value as? String,"animated pop")
            tap(parent)
        } else {
            back("FEI_SHARED_FOLDER_DOCUMENT")
            XCTAssertTrue(row("FEI_SHARED_FOLDER_DOCUMENT").waitForExistence(timeout: 5))
            back("FEI_SHARED_CHILD_FOLDER")
            XCTAssertTrue(row("FEI_SHARED_CHILD_FOLDER").waitForExistence(timeout: 5))
            back("FEI_SHARED_FOLDER")
        }
        XCTAssertTrue(row("FEI_SHARED_READONLY").waitForExistence(timeout: 8))
    }

    func testOfflineCloudSessionSwitchesToLocalWithoutRestart() {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchEnvironment["FEI_NOTES_MODE"] = "cloud"
        app.launchEnvironment["FEI_NOTES_CLOUD_CHANNEL"] = "61d4fa9f-8938-468b-a920-fdb41ba3afe0"
        app.launch()
        XCTAssertTrue(app.buttons["fei.settings"].waitForExistence(timeout: 15))
        app.buttons["fei.library-actions"].tap()
        app.sheets.buttons["文档库"].tap()
        XCTAssertTrue(app.sheets.buttons["本机文档库"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.sheets.buttons["本机文档库"].isEnabled)
        XCTAssertFalse(app.sheets.buttons["iCloud 文档库"].isEnabled)
        shot("session-01-offline-cloud")
        app.sheets.buttons["本机文档库"].tap()
        gone(app.sheets.firstMatch)
        XCTAssertTrue(app.buttons["fei.settings"].waitForExistence(timeout: 15))
        app.buttons["fei.library-actions"].tap()
        app.sheets.buttons["文档库"].tap()
        XCTAssertTrue(app.sheets.buttons["iCloud 文档库"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.sheets.buttons["本机文档库"].isEnabled)
        XCTAssertTrue(app.sheets.buttons["iCloud 文档库"].isEnabled)
        shot("session-02-local-library")
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.1, dy: 0.9)).tap()
        app.buttons["fei.new"].tap()
        XCTAssertTrue(app.buttons["fei.more"].waitForExistence(timeout: 5))
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.3, dy: 0.28)).tap()
        app.typeText("FEI_AFTER_SESSION_SWITCH ")
        app.navigationBars.buttons.element(boundBy: 0).tap()
        XCTAssertTrue(app.buttons["fei.settings"].waitForExistence(timeout: 5))
        shot("session-03-local-edit")
    }

    func testSharedDocumentPDFExportAndReturn() {
        continueAfterFailure = false
        let exportName = "FEI-PDF-ACCEPT6-\(Int(Date().timeIntervalSince1970))"
        let app = XCUIApplication()
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        app.launch()
        XCTAssertTrue(app.buttons["fei.settings"].waitForExistence(timeout: 15))
        app.buttons["fei.library-actions"].tap()
        app.sheets.buttons["导入文档"].tap()
        let fixture = app.cells.matching(NSPredicate(format: "label CONTAINS %@", "FEI-PDF-ACCEPT6")).firstMatch
        if !fixture.waitForExistence(timeout: 2) {
            let browse = app.buttons["浏览"]
            if browse.waitForExistence(timeout: 3) { browse.tap() }
            if !fixture.waitForExistence(timeout: 2) {
                let folder = app.cells.matching(NSPredicate(format: "label BEGINSWITH %@", "飞记")).firstMatch
                if !folder.waitForExistence(timeout: 2) {
                    let phone = app.cells.matching(NSPredicate(format: "label CONTAINS %@", "iPhone")).firstMatch
                    XCTAssertTrue(phone.waitForExistence(timeout: 5), app.debugDescription)
                    phone.tap()
                }
                XCTAssertTrue(folder.waitForExistence(timeout: 5), app.debugDescription)
                folder.tap()
            }
        }
        XCTAssertTrue(fixture.waitForExistence(timeout: 10), app.debugDescription)
        fixture.tap()
        let open = app.buttons["打开"]
        if open.waitForExistence(timeout: 3) { open.tap() }
        XCTAssertTrue(app.navigationBars["FEI-PDF-ACCEPT6"].waitForExistence(timeout: 10), app.debugDescription)
        app.buttons["fei.more"].tap()
        let export = app.buttons.matching(NSPredicate(format: "label IN %@", ["导出文档","Export document"])).firstMatch
        XCTAssertTrue(export.waitForExistence(timeout: 5),app.debugDescription)
        export.tap()
        let pdf = app.buttons.matching(NSPredicate(format: "label IN %@", ["导出为 PDF","Export as PDF"])).firstMatch
        XCTAssertTrue(pdf.waitForExistence(timeout: 5),app.debugDescription)
        pdf.tap()
        app.openDocumentExportInFiles()
        XCTAssertTrue(app.buttons["DOCPicker.actionButton"].waitForExistence(timeout: 30), app.debugDescription)
        let name = app.textFields.firstMatch
        XCTAssertTrue(name.waitForExistence(timeout: 3))
        name.tap()
        name.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: ((name.value as? String)?.count ?? 40) * 2))
        name.typeText(exportName)
        shot("pdf-01-native-file-export")
        app.buttons["DOCPicker.actionButton"].tap()
        let returned = XCTNSPredicateExpectation(predicate: NSPredicate(format: "hittable == true"),object: app.buttons["fei.more"])
        XCTAssertEqual(XCTWaiter.wait(for: [returned],timeout: 12),.completed,app.debugDescription)
        XCTAssertEqual(app.state, .runningForeground)
        print("PDF_EXPORT_NAME=\(exportName)")
        shot("pdf-02-editor-retained")
    }

    func testThemeCSSUsesNativeEditorAndSharedFile() {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        app.launch()
        XCTAssertTrue(app.buttons["fei.settings"].waitForExistence(timeout: 15))
        app.buttons["fei.settings"].tap()
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.4, dy: 0.23)).tap()
        XCTAssertTrue(app.navigationBars["外观"].waitForExistence(timeout: 5))
        app.swipeUp()
        shot("theme-01-css-entry")
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.53, dy: 0.905)).tap()
        let source = app.textViews["fei.theme.source"]
        XCTAssertTrue(source.waitForExistence(timeout: 5), app.debugDescription)
        let original = source.value as? String ?? ""
        XCTAssertTrue(original.hasPrefix("/*"))
        let marker = "\n * FEI_CSS_SAVE6_\(Int(Date().timeIntervalSince1970))\n"
        source.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: 0.025)).tap()
        source.typeText(marker)
        let edited = source.value as? String ?? ""
        XCTAssertTrue(edited.contains(marker))
        XCTAssertEqual(edited.replacingOccurrences(of: marker, with: ""), original)
        shot("theme-02-native-source-edit")
        app.buttons["fei.theme.save"].tap()
        gone(source)
        XCTAssertTrue(app.navigationBars["外观"].exists)
        XCTAssertEqual(app.state, .runningForeground)
        print("CSS_SAVE_MARKER=\(marker.trimmingCharacters(in: .whitespacesAndNewlines))")
        shot("theme-03-saved-shared-settings")
    }

}

extension XCUIApplication {
    var standaloneBoardNavigation: XCUIElement {
        if UIDevice.current.userInterfaceIdiom == .pad { return buttons["fei.ipad.focus"].firstMatch }
        return navigationBars.buttons.matching(NSPredicate(format: "identifier IN %@",["BackButton","fei.board.back"])).firstMatch
    }

    func showBrowserFromStandaloneBoard() {
        if UIDevice.current.userInterfaceIdiom == .pad {
            XCTAssertFalse(buttons["fei.board.back"].exists)
            if !tables["fei.notes.list"].firstMatch.isHittable { standaloneBoardNavigation.tap() }
        } else {
            standaloneBoardNavigation.tap()
        }
    }

    func switchToReadingMode() { switchNoteMode(to: ["阅读模式", "Reading mode"]) }
    func switchToEditingMode() { switchNoteMode(to: ["编辑模式", "Editing mode"]) }

    private func switchNoteMode(to titles: [String]) {
        let mode = buttons["fei.note-mode"]
        guard mode.waitForExistence(timeout: 5) else { XCTFail("Missing document mode button"); return }
        if titles.contains(mode.label) { return }
        mode.tap()
        let label = NSPredicate(format: "label IN %@",titles)
        let changed = XCTNSPredicateExpectation(predicate: label,object: mode)
        XCTAssertEqual(XCTWaiter.wait(for: [changed],timeout: 5),.completed)
    }
}
