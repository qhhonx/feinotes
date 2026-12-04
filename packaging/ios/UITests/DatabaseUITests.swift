import XCTest
import Vision

final class DatabaseUITests: XCTestCase {
    private func textRect(_ text: String) throws -> CGRect {
        let deadline = Date().addingTimeInterval(8)
        repeat {
            if let rect = try visibleTextRect(text) { return rect }
            Thread.sleep(forTimeInterval: 0.25)
        } while Date() < deadline
        throw NSError(domain: "DatabaseUITests",code: 1,userInfo: [NSLocalizedDescriptionKey:"Expected visible text: " + text])
    }

    private func visibleTextRect(_ text: String) throws -> CGRect? {
        let screenshot = XCUIScreen.main.screenshot()
        let source = try XCTUnwrap(CGImageSourceCreateWithData(screenshot.pngRepresentation as CFData,nil))
        let properties = CGImageSourceCopyPropertiesAtIndex(source,0,nil) as? [CFString:Any]
        let orientation = CGImagePropertyOrientation(rawValue: properties?[kCGImagePropertyOrientation] as? UInt32 ?? 1) ?? .up
        let image = try XCTUnwrap(CGImageSourceCreateImageAtIndex(source,0,nil))
        let request = VNRecognizeTextRequest()
        request.recognitionLanguages = ["zh-Hans","en-US"]
        try VNImageRequestHandler(cgImage: image,orientation: orientation).perform([request])
        guard let item = request.results?.first(where: {
            guard let candidate = $0.topCandidates(1).first?.string.replacingOccurrences(of: " ",with: "") else { return false }
            // The iPad sidebar also has a tab labelled 全部收藏.
            return candidate.contains(text) && !(text == "全部" && candidate.contains("收藏"))
        }) else { return nil }
        let rect = item.boundingBox
        return CGRect(x: rect.minX,y: 1 - rect.maxY,width: rect.width,height: rect.height)
    }

    private func sharingApp() -> XCUIApplication {
        continueAfterFailure = false
        XCUIDevice.shared.orientation = UIDevice.current.userInterfaceIdiom == .pad ? .landscapeLeft : .portrait
        let app = XCUIApplication()
        app.launchArguments += ["-AppleLanguages", "(en)"]
        app.launchEnvironment["FEI_NOTES_MODE"] = "cloud"
        app.launchEnvironment["FEI_NOTES_CLOUD_CHANNEL"] = "44ecb219-6dec-4b51-ae62-bcd575b86813"
        app.launchEnvironment["FEI_QA_SYNC_BADGE"] = "1"
        app.launchEnvironment["FEI_QA_PERSONAL_SYNC_STATE"] = "ready"
        app.launchEnvironment["FEI_QA_OFFLINE_INVITATION"] = "1"
        app.launch()
        return app
    }

    func testStandaloneDatabaseInvitation() throws {
        let app = sharingApp()
        app.buttons["fei.library-actions"].firstMatch.tap()
        app.buttons.matching(NSPredicate(format: "label IN %@", ["New database","新建数据表"])).firstMatch.tap()
        let share = app.buttons["fei.share"].firstMatch
        XCTAssertTrue(share.waitForExistence(timeout: 10))
        share.tap()
        XCTAssertTrue(app.textFields["fei.setting.share-invite"].waitForExistence(timeout: 8), app.debugDescription)
        XCTAssertTrue(app.buttons["fei.setting.option.share-audience.invited"].exists)
        XCTAssertTrue(app.buttons["fei.setting.option.share-audience.link"].exists)
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = "database-invitation"; shot.lifetime = .keepAlways; add(shot)
    }

    private func openSharedReadingList(_ title: String) throws -> XCUIApplication {
        let app = sharingApp()
        let shared = app.segmentedControls["fei.notes.tabs"].buttons["Shared documents"]
        XCTAssertTrue(shared.waitForExistence(timeout: 12))
        shared.tap()
        let row = app.tables["fei.notes.list"].staticTexts[title].firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 10), app.debugDescription)
        row.tap()
        XCTAssertTrue(app.buttons["fei.share"].waitForExistence(timeout: 12),app.debugDescription)
        _ = try textRect("快与慢")
        XCTAssertFalse(app.scrollViews["fei.database.grid"].exists)
        XCTAssertTrue(app.buttons["fei.share"].exists)
        return app
    }

    func testStandaloneDatabaseViewer() throws {
        let app = try openSharedReadingList("Reading list viewer")
        XCTAssertFalse(app.buttons["fei.database.quick-add"].exists)
        XCTAssertFalse(app.buttons["fei.note-mode"].exists)
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = "database-viewer"; shot.lifetime = .keepAlways; add(shot)
    }

    func testStandaloneDatabaseEditor() throws {
        let app = try openSharedReadingList("Reading list editor")
        let mode = app.buttons["fei.note-mode"].firstMatch
        XCTAssertTrue(mode.exists)
        if ["阅读模式","Reading mode"].contains(mode.label) { mode.tap() }
        let book = try textRect("快与慢")
        let cell = app.coordinate(withNormalizedOffset: CGVector(dx: book.midX,dy: book.midY))
        cell.tap()
        cell.tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 6))
        app.typeKey("a", modifierFlags: .command)
        // The GPUI editor accepts keyboard events without exposing a UIKit text field.
        for key in ["4","5","6","7","8"] { app.typeKey(key,modifierFlags: []) }
        let neighbor = try textRect("设计心理学")
        app.coordinate(withNormalizedOffset: CGVector(dx: neighbor.midX,dy: neighbor.midY)).tap()
        _ = try textRect("45678")
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = "database-editor"; shot.lifetime = .keepAlways; add(shot)
    }

    private func openReadingList(_ app: XCUIApplication) {
        let title = "Reading list QA " + UUID().uuidString.prefix(8)
        app.launchEnvironment["FEI_MOBILE_QA_READING_LIST"] = title
        app.launch()
        let row = app.cells.containing(.staticText, identifier: title).firstMatch
        if !row.isHittable, app.buttons["BackButton"].firstMatch.isHittable {
            app.buttons["BackButton"].firstMatch.tap()
        }
        XCTAssertTrue(row.waitForExistence(timeout: 15), app.debugDescription)
        row.tap()
    }

    func testNewDatabaseOpensBlank() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        app.launchArguments += ["-AppleLanguages", "(zh-Hans)"]
        app.launch()
        let menu = app.buttons["fei.library-actions"].firstMatch
        if !menu.isHittable, app.buttons["BackButton"].firstMatch.isHittable { app.buttons["BackButton"].firstMatch.tap() }
        XCTAssertTrue(menu.waitForExistence(timeout: 10))
        menu.tap()
        let board = app.buttons.matching(NSPredicate(format: "label IN %@", ["新建画板", "New board"])).firstMatch
        let database = app.buttons.matching(NSPredicate(format: "label IN %@", ["新建数据表", "New database"])).firstMatch
        XCTAssertTrue(database.waitForExistence(timeout: 5))
        XCTAssertTrue(board.isHittable)
        XCTAssertGreaterThan(database.frame.midY,board.frame.midY)
        let menuShot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        menuShot.name = "new-document-menu"; menuShot.lifetime = .keepAlways; add(menuShot)
        database.tap()
        if (try? textRect("Text1")) == nil { _ = try textRect("文本1") }
        XCTAssertNil(try visibleTextRect("快与慢"))
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = "new-blank-grid"; shot.lifetime = .keepAlways; add(shot)
    }

    func testDatabaseReadingModeRoundTrip() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        XCUIDevice.shared.orientation = UIDevice.current.userInterfaceIdiom == .pad ? .landscapeLeft : .portrait
        openReadingList(app)
        let mode = app.buttons["fei.note-mode"].firstMatch
        XCTAssertTrue(mode.waitForExistence(timeout: 12))
        let editingLabel = mode.label
        XCTAssertFalse(app.scrollViews["fei.database.toolbar"].exists)
        XCTAssertTrue(app.buttons["fei.note.comments"].exists)
        XCTAssertFalse(app.buttons["fei.share"].exists)
        app.buttons["fei.more"].firstMatch.tap()
        let info = app.buttons.matching(NSPredicate(format: "label IN %@",["文档信息","Document information","Document info"])).firstMatch
        info.tap()
        let leaf = app.buttons["fei.menu.document-info"].firstMatch
        if leaf.waitForExistence(timeout: 2) { leaf.tap() }
        app.buttons["fei.doc-info.done"].firstMatch.tap()
        mode.tap()
        XCTAssertTrue(app.buttons.matching(NSPredicate(format: "identifier == %@ AND label IN %@", "fei.note-mode", ["阅读模式","Reading mode"])).firstMatch.waitForExistence(timeout: 5))
        XCTAssertFalse(app.scrollViews["fei.database.toolbar"].exists)
        XCTAssertFalse(app.scrollViews["fei.database.grid"].exists)
        let rect = try textRect("快与慢")
        let cell = app.coordinate(withNormalizedOffset: CGVector(dx: rect.midX,dy: rect.midY))
        cell.doubleTap()
        XCTAssertFalse(app.keyboards.firstMatch.exists)
        let read = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        read.name = "reading-grid"; read.lifetime = .keepAlways; add(read)
        mode.tap()
        XCTAssertTrue(app.buttons.matching(NSPredicate(format: "identifier == %@ AND label == %@", "fei.note-mode", editingLabel)).firstMatch.waitForExistence(timeout: 5))
        cell.tap()
        cell.tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 6))
        let neighbor = try textRect("设计心理学")
        app.coordinate(withNormalizedOffset: CGVector(dx: neighbor.midX,dy: neighbor.midY)).tap()
        app.buttons["fei.more"].firstMatch.tap()
        let export = app.buttons.matching(NSPredicate(format: "label IN %@", ["导出数据表","Export database"])).firstMatch
        XCTAssertTrue(export.waitForExistence(timeout: 5))
        export.tap()
        XCTAssertTrue(app.buttons.matching(NSPredicate(format: "label IN %@", ["导出为 CSV","Export as CSV"])).firstMatch.waitForExistence(timeout: 5))
        app.buttons.matching(NSPredicate(format: "label IN %@", ["导出为 Markdown","Export as Markdown"])).firstMatch.tap()
        app.openDocumentExportInFiles()
        let save = app.buttons["DOCPicker.actionButton"]
        XCTAssertTrue(save.waitForExistence(timeout: 10))
        let picker = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        picker.name = "markdown-file-export"; picker.lifetime = .keepAlways; add(picker)

    }

    private func expandInline(_ app: XCUIApplication, width: CGFloat? = nil) throws -> XCUICoordinate {
        let surface = app.otherElements["fei.editor.surface"].firstMatch
        func bounds() -> [CGFloat]? {
            guard let value = surface.value as? String,
              let state = try? JSONSerialization.jsonObject(with: Data(value.utf8)) as? [String:Any],
              let blocks = state["blocks"] as? [[String:Any]] else { return nil }
            return blocks.first { ($0["kind"] as? String)?.hasPrefix("DataTable(") == true }?["rect"] as? [CGFloat]
        }
        let ready = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in bounds()?.count == 4 },object:nil)
        XCTAssertEqual(XCTWaiter.wait(for:[ready],timeout:10),.completed)
        var rect = try XCTUnwrap(bounds())
        let deadline = Date().addingTimeInterval(6)
        repeat {
            Thread.sleep(forTimeInterval: 0.25)
            let next = try XCTUnwrap(bounds())
            if rect == next { break }
            rect = next
        } while Date() < deadline
        let right = rect[0] + (rect[2] + (width ?? rect[2])) / 2
        let origin = surface.coordinate(withNormalizedOffset:.zero)
        let point = origin.withOffset(CGVector(dx:right - 23,dy:rect[1] + 20))
        point.tap()
        let done = app.buttons["fei.database.done"].firstMatch
        if !done.waitForExistence(timeout: 2), let width,
            let header = try visibleTextRect("全部"), let book = try visibleTextRect("快与慢") {
            // During a navigation transition the GPUI block probe can precede the displayed frame.
            let visible = app.coordinate(withNormalizedOffset:CGVector(dx:book.minX + (width - 85) / app.frame.width,dy:header.midY))
            visible.tap()
            return visible
        }
        return point
    }

    func testOpensTableSavedInMacDocument() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        XCUIDevice.shared.orientation = UIDevice.current.userInterfaceIdiom == .pad ? .landscapeLeft : .portrait
        let file = try XCTUnwrap(Bundle(for: DatabaseUITests.self).url(forResource: "owned-table",withExtension: "xml"))
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: folder,withIntermediateDirectories: true)
        try FileManager.default.copyItem(at: file,to: folder.appendingPathComponent("owned-table.xml"))
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        app.launchEnvironment["FEI_MOBILE_QA_FIXTURES"] = folder.path
        app.launch()
        let entry = app.cells.containing(.staticText,identifier: "Mac owned table QA").firstMatch
        if !entry.exists, app.buttons["BackButton"].firstMatch.isHittable { app.buttons["BackButton"].firstMatch.tap() }
        XCTAssertTrue(entry.waitForExistence(timeout: 15),app.debugDescription)
        entry.tap()
        _ = try textRect("SAVED-WITH-PARENT")
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = "owned-table-in-document"; shot.lifetime = .keepAlways; add(shot)
        _ = try expandInline(app)
        XCTAssertTrue(app.buttons["fei.database.done"].waitForExistence(timeout: 6),app.debugDescription)
        XCTAssertFalse(app.scrollViews["fei.database.toolbar"].exists)
        XCTAssertFalse(app.buttons["fei.database.source"].exists)
        XCTAssertFalse(app.buttons["fei.database.inspector"].exists)
    }

    func testLinkedTableExpandsOverItsParent() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        XCUIDevice.shared.orientation = UIDevice.current.userInterfaceIdiom == .pad ? .landscapeLeft : .portrait
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: folder,withIntermediateDirectories: true)
        let title = "QA embedded " + String(UUID().uuidString.prefix(6))
        let marker = "PARENT-" + String(UUID().uuidString.prefix(6))
        let xml = "<title>" + title + "</title><p>" + marker + "</p><datatable src=\"@qa-linked-reading-list@\" width=\"320\"/><p>After table</p>"
        try xml.write(to: folder.appendingPathComponent("linked.xml"),atomically: true,encoding: .utf8)
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        app.launchEnvironment["FEI_MOBILE_QA_FIXTURES"] = folder.path
        app.launch()
        let entry = app.cells.containing(.staticText,identifier: title).firstMatch
        if !entry.exists, app.buttons["BackButton"].firstMatch.isHittable { app.buttons["BackButton"].firstMatch.tap() }
        XCTAssertTrue(entry.waitForExistence(timeout: 20),app.debugDescription)
        entry.tap()
        _ = try textRect(marker)
        let maximize = try expandInline(app,width:320)
        let done = app.buttons["fei.database.done"].firstMatch
        XCTAssertTrue(done.waitForExistence(timeout: 5),app.debugDescription)
        XCTAssertFalse(app.buttons["fei.database.quick-add"].exists)
        XCTAssertTrue(app.buttons["fei.database.source"].exists)
        XCTAssertTrue(app.buttons["fei.database.comments"].exists)
        XCTAssertFalse(app.scrollViews["fei.database.toolbar"].exists)
        XCTAssertTrue(app.navigationBars.buttons["fei.database.source"].isHittable)
        XCTAssertFalse(app.buttons["fei.note-mode"].exists)
        func capture(_ name: String) {
            let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
            shot.name = name
            shot.lifetime = .keepAlways
            add(shot)
        }
        capture("expanded-table")
        done.tap()
        XCTAssertTrue(app.buttons["fei.note-mode"].firstMatch.waitForExistence(timeout: 5))
        XCTAssertFalse(done.exists)
        _ = try textRect(marker)
        XCTAssertFalse(app.buttons["fei.database.inspector"].exists)
        capture("returned-to-document")
        if UIDevice.current.userInterfaceIdiom == .pad {
            maximize.tap()
            app.buttons["fei.database.source"].firstMatch.tap()
            XCTAssertTrue(app.buttons["fei.note-mode"].waitForExistence(timeout: 8))
            let navigation = app.navigationBars.containing(.button,identifier: "fei.more").firstMatch
            XCTAssertFalse(navigation.buttons["fei.ipad.focus"].exists)
            app.buttons["fei.more"].firstMatch.tap()
            app.buttons.matching(NSPredicate(format: "label IN %@", ["删除文档","Delete document"])).firstMatch.tap()
            let alert = app.alerts.firstMatch
            // The product names one referring document and counts the others.
            // Prior runs can contribute additional references in this test library.
            let warning = alert.staticTexts.matching(NSPredicate(format: "label CONTAINS %@ OR label CONTAINS %@ OR label CONTAINS %@", title, "篇文档引用了所选内容", "other documents ("))
            XCTAssertTrue(warning.firstMatch.waitForExistence(timeout: 5))
            app.buttons["fei.confirm.cancel"].firstMatch.tap()
            navigation.buttons.element(boundBy: 0).tap()
            _ = try textRect(marker)
        }
    }

    func testStandaloneBoardModeActions() throws {
        let app = XCUIApplication()
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: folder,withIntermediateDirectories: true)
        let title = "Board QA " + String(UUID().uuidString.prefix(5))
        try #"{"type":"excalidraw","version":2,"elements":[],"appState":{},"files":{}}"#.write(to: folder.appendingPathComponent(title + ".excalidraw"),atomically: true,encoding: .utf8)
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        app.launchEnvironment["FEI_MOBILE_QA_FIXTURES"] = folder.path
        app.launch()
        let row = app.cells.containing(.staticText,identifier: title).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 15))
        row.tap()
        let mode = app.buttons["fei.note-mode"].firstMatch
        XCTAssertTrue(mode.waitForExistence(timeout: 8))
        let initial = mode.label
        mode.tap()
        XCTAssertTrue(app.buttons.matching(NSPredicate(format: "identifier == %@ AND label != %@", "fei.note-mode",initial)).firstMatch.waitForExistence(timeout: 5))
        XCTAssertTrue(app.buttons["fei.note.comments"].exists)
        XCTAssertFalse(app.buttons["fei.board.done"].exists)
        mode.tap()
        XCTAssertTrue(app.buttons.matching(NSPredicate(format: "identifier == %@ AND label == %@", "fei.note-mode",initial)).firstMatch.waitForExistence(timeout: 5))
    }

    func testSharedGridFromLibrary() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        app.launchEnvironment["FEI_NOTES_CLOUD_CHANNEL"] = UUID().uuidString
        let pad = UIDevice.current.userInterfaceIdiom == .pad
        XCUIDevice.shared.orientation = pad ? .landscapeLeft : .portrait
        openReadingList(app)
        let mode = app.buttons["fei.database.mode"].firstMatch
        _ = try textRect("快与慢")
        XCTAssertFalse(mode.exists)
        XCTAssertFalse(app.scrollViews["fei.database.grid"].exists)
        func shot(_ name: String) {
            let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
            attachment.name = (pad ? "ipad-" : "iphone-") + name
            attachment.lifetime = .keepAlways
            add(attachment)
        }
        sleep(1)
        shot("open")
        let rect = try textRect("沙丘")
        let book = CGVector(dx: rect.midX,dy: rect.midY)
        let title = app.coordinate(withNormalizedOffset: book)
        title.tap()
        title.tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 6),app.debugDescription)
        app.typeKey("a", modifierFlags: .command)
        // The GPUI editor accepts keyboard events without exposing a UIKit text field.
        for key in ["4","5","6","7","8"] { app.typeKey(key,modifierFlags: []) }
        shot("editing")
        app.typeKey(.return,modifierFlags: [])
        _ = try textRect("45678")
        XCUIDevice.shared.press(.home)
        sleep(2)
        app.terminate()
        app.launch()
        let entry = app.cells.containing(.staticText, identifier: app.launchEnvironment["FEI_MOBILE_QA_READING_LIST"]!).firstMatch
        if !app.buttons["fei.note-mode"].waitForExistence(timeout: 3) { entry.tap() }
        _ = try textRect("45678")
        XCTAssertFalse(mode.exists)
        XCTAssertFalse(app.buttons["fei.database.row.5166962563301667"].exists)
        shot("returned")

        // The GPUI add button sits above the row-number gutter, left of the first column.
        let heading = try textRect("书名")
        let addRecord = app.coordinate(withNormalizedOffset: CGVector(
            dx: heading.minX - 38 / app.frame.width, dy: heading.midY - 42 / app.frame.height))
        addRecord.tap()
        _ = try textRect("21")
        shot("gpui-added-record")
    }

    func testSharedRecordFromRowGutter() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        let pad = UIDevice.current.userInterfaceIdiom == .pad
        XCUIDevice.shared.orientation = pad ? .landscapeLeft : .portrait
        openReadingList(app)
        _ = try textRect("快与慢")
        XCTAssertFalse(app.buttons["fei.database.mode"].exists)
        if pad {
            let toggle = app.buttons["fei.ipad.focus"].firstMatch
            if toggle.exists && toggle.value as? String == "侧栏已展开" { toggle.tap() }
            else if toggle.exists && toggle.label.contains("隐藏") { toggle.tap() }
        }
        func shot(_ name: String) {
            let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
            attachment.name = (pad ? "ipad-" : "iphone-") + name
            attachment.lifetime = .keepAlways
            add(attachment)
        }
        sleep(1)
        shot("full-grid")
        let book = try textRect("快与慢")
        app.coordinate(withNormalizedOffset: CGVector(dx: book.minX - 34/app.frame.width,dy: book.midY)).tap()
        sleep(1)
        shot("shared-detail")
        let counter = try textRect("1/20")
        app.coordinate(withNormalizedOffset: CGVector(dx: 1 - 32/app.frame.width,dy: counter.midY)).tap()
        sleep(1)
        shot("closed-detail")
        _ = try textRect("设计心理学")
    }

    func testReadingListFieldSurvivesRelaunch() {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments += ["-FeiCompareNativeDatabaseGrid"]
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        app.launchEnvironment["FEI_NOTES_CLOUD_CHANNEL"] = UUID().uuidString
        let pad = UIDevice.current.userInterfaceIdiom == .pad
        XCUIDevice.shared.orientation = pad ? .landscapeLeft : .portrait
        openReadingList(app)
        func shot(_ name: String) {
            let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
            attachment.name = (pad ? "ipad-" : "iphone-") + name
            attachment.lifetime = .keepAlways
            add(attachment)
        }
        let authorCell = app.buttons["fei.database.cell.5166962563301667.2275710206110977"].firstMatch
        func openDetail() {
            XCTAssertTrue(authorCell.waitForExistence(timeout: 15))
            authorCell.tap()
            app.buttons["fei.database.grid.detail"].tap()
        }
        openDetail()
        let author = app.buttons["fei.database.field.2275710206110977"].firstMatch
        XCTAssertTrue(author.waitForExistence(timeout: 8),app.debugDescription)
        shot("detail")
        author.tap()
        let input = app.descendants(matching: .any)["fei.database.input"].firstMatch
        XCTAssertTrue(input.waitForExistence(timeout: 8))
        input.tap()
        input.typeText(" QA")
        shot("editing")
        if pad {
            app.typeKey("s",modifierFlags: .command)
        } else {
            app.buttons.matching(NSPredicate(format: "label IN %@",["保存","Save"])).firstMatch.tap()
        }
        let updated = NSPredicate(format: "label CONTAINS 'QA'")
        XCTAssertEqual(XCTWaiter.wait(for: [XCTNSPredicateExpectation(predicate: updated,object: author)],timeout: 8),.completed,app.debugDescription)
        if pad {
            XCUIDevice.shared.orientation = .portrait
            XCTAssertTrue(author.waitForExistence(timeout: 8))
            shot("portrait")
            XCUIDevice.shared.orientation = .landscapeLeft
        }
        app.terminate()
        app.launch()
        if !authorCell.waitForExistence(timeout: 3) {
            let item = app.cells.containing(.staticText, identifier: app.launchEnvironment["FEI_MOBILE_QA_READING_LIST"]!).firstMatch
            XCTAssertTrue(item.waitForExistence(timeout: 8),app.debugDescription)
            item.tap()
        }
        openDetail()
        XCTAssertTrue(author.waitForExistence(timeout: 10),app.debugDescription)
        XCTAssertEqual(XCTWaiter.wait(for: [XCTNSPredicateExpectation(predicate: updated,object: author)],timeout: 8),.completed,app.debugDescription)
        shot("reopened")
        app.buttons["fei.database.grid.back"].tap()
        if pad { XCUIDevice.shared.orientation = .landscapeLeft }
        let addRecord = app.buttons["fei.database.add"].firstMatch
        XCTAssertTrue(addRecord.waitForExistence(timeout: 5))
        addRecord.tap()
        let count = app.staticTexts.matching(NSPredicate(format:"label IN %@", ["21 条记录","21 records"])).firstMatch
        XCTAssertTrue(count.waitForExistence(timeout: 8),app.debugDescription)
    }

    func testGridEditingAndLocalPresentation() {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments += ["-FeiCompareNativeDatabaseGrid"]
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        app.launchEnvironment["FEI_NOTES_CLOUD_CHANNEL"] = UUID().uuidString
        let pad = UIDevice.current.userInterfaceIdiom == .pad
        XCUIDevice.shared.orientation = pad ? .landscapeLeft : .portrait
        app.launch()
        func shot(_ name: String) {
            let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
            attachment.name = (pad ? "ipad-" : "iphone-") + name
            attachment.lifetime = .keepAlways
            add(attachment)
        }
        func reopen() {
            app.terminate()
            app.launch()
            if !app.scrollViews["fei.database.grid"].waitForExistence(timeout: 3) {
                let item = app.cells.containing(.staticText, identifier: app.launchEnvironment["FEI_MOBILE_QA_READING_LIST"]!).firstMatch
                XCTAssertTrue(item.waitForExistence(timeout: 12),app.debugDescription)
                item.tap()
            }
            XCTAssertTrue(app.scrollViews["fei.database.grid"].waitForExistence(timeout: 15),app.debugDescription)
        }
        openReadingList(app)
        let row = "5166962563301667"
        func cell(_ field: String) -> XCUIElement { app.buttons["fei.database.cell." + row + "." + field].firstMatch }
        let grid = app.scrollViews["fei.database.grid"].firstMatch
        XCTAssertTrue(grid.waitForExistence(timeout: 15),app.debugDescription)
        shot("default-grid")
        let progress = cell("4550187381368001")
        func reveal(_ element: XCUIElement) {
            let viewport = app.frame.intersection(grid.frame)
            for _ in 0..<18 {
                let frame = element.frame
                if !frame.isEmpty && viewport.contains(CGPoint(x: frame.midX,y: frame.midY)) { return }
                let start = grid.coordinate(withNormalizedOffset: CGVector(dx: 0.8,dy: 0.4))
                let end = grid.coordinate(withNormalizedOffset: CGVector(dx: 0.25,dy: 0.4))
                start.press(forDuration: 0.05,thenDragTo: end,withVelocity: .slow,thenHoldForDuration: 0.2)
            }
            XCTFail("Could not reveal cell " + element.identifier + " in " + String(describing: viewport))
        }
        reveal(progress)
        progress.tap()
        let input = app.textViews["fei.database.input"].firstMatch
        XCTAssertTrue(input.waitForExistence(timeout: 5),app.debugDescription)
        if pad {
            input.tap()
            app.typeKey("a",modifierFlags: .command)
            input.typeText("50")
        } else {
            let prior = input.value as? String ?? ""
            input.coordinate(withNormalizedOffset: CGVector(dx: 0.9,dy: 0.5)).tap()
            input.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue,count: prior.count) + "50")
        }
        XCTAssertEqual(input.value as? String,"50")
        let initial = XCUIDevice.shared.orientation
        XCUIDevice.shared.orientation = pad ? .portrait : .landscapeLeft
        XCTAssertEqual(input.value as? String,"50")
        XCUIDevice.shared.orientation = initial
        XCTAssertEqual(input.value as? String,"50")
        shot("grid-draft")
        if pad {
            app.typeKey(.tab,modifierFlags: [])
            XCTAssertEqual(XCTWaiter.wait(for: [XCTNSPredicateExpectation(
                predicate: NSPredicate(format: "label == %@", "笔记"),object: input)],timeout: 8),.completed,app.debugDescription)
        }
        app.buttons["fei.database.grid.save"].tap()
        let saved = NSPredicate(format: "label CONTAINS '50'")
        XCTAssertEqual(XCTWaiter.wait(for: [XCTNSPredicateExpectation(predicate: saved,object: progress)],timeout: 10),.completed,app.debugDescription)
        let computed = cell("4251206050122628")
        reveal(computed)
        XCTAssertTrue(computed.label.contains("212"),computed.label)
        computed.tap()
        XCTAssertFalse(input.exists)
        shot("grid-formula")
        app.buttons["fei.database.grid.detail"].tap()
        let detail = app.descendants(matching: .any)["fei.database.field.4251206050122628"].firstMatch
        XCTAssertTrue(detail.waitForExistence(timeout: 8),app.debugDescription)
        XCTAssertTrue(detail.label.contains("212"),detail.label)
        app.buttons["fei.database.grid.back"].tap()
        XCTAssertTrue(computed.isSelected && computed.isHittable,app.debugDescription)
        reopen()
        XCTAssertTrue(grid.waitForExistence(timeout: 10),app.debugDescription)
        reveal(progress)
        XCTAssertTrue(progress.label.contains("50"),progress.label)
        XCTAssertFalse(app.buttons["fei.database.mode"].exists)
    }

    // A restored fixture is read on another simulator, with the same document and
    // table IDs and without transferring preferences from the source installation.
    func testRestoredTableUsesItsOwnView() throws {
        guard let title = ProcessInfo.processInfo.environment["FEI_DATABASE_RESTORED_TITLE"] else {
            throw XCTSkip("Requires the isolated SQLite snapshot from a second installation")
        }
        let app = XCUIApplication()
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        app.launch()
        let item = app.cells.containing(NSPredicate(format: "label CONTAINS %@", title)).firstMatch
        XCTAssertTrue(item.waitForExistence(timeout: 15),app.debugDescription)
        item.tap()
        _ = try textRect("设计心理学")
        XCTAssertFalse(app.buttons["fei.database.mode"].exists)
        XCTAssertFalse(app.scrollViews["fei.database.grid"].exists)
        XCTAssertFalse(app.buttons["fei.database.row.5166962563301667"].exists)
    }
}
