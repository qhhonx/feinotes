import XCTest
import Vision

final class DatabaseUITests: XCTestCase {
    private var activeTableApp: XCUIApplication?
    private func tableProbe() -> [String:Any] {
        guard let surface = activeTableApp?.otherElements["fei.editor.surface"].firstMatch, surface.exists,
              let text = surface.value as? String, let data = text.data(using: .utf8) else { return [:] }
        return (try? JSONSerialization.jsonObject(with:data)) as? [String:Any] ?? [:]
    }

    private func tableTarget(_ key: String) -> CGRect? {
        guard let app = activeTableApp, let p = (tableProbe()["tableControls"] as? [String:[CGFloat]])?[key], p.count == 4 else { return nil }
        let frame = app.otherElements["fei.editor.surface"].firstMatch.frame
        return CGRect(x:(frame.minX+p[0]-p[2]/2)/app.frame.width,y:(frame.minY+p[1]-p[3]/2)/app.frame.height,
            width:p[2]/app.frame.width,height:p[3]/app.frame.height)
    }

    private func textRect(_ text: String, nearY: CGFloat? = nil) throws -> CGRect {
        let deadline = Date().addingTimeInterval(8)
        repeat {
            if let rect = try visibleTextRect(text, nearY:nearY) { return rect }
            Thread.sleep(forTimeInterval: 0.25)
        } while Date() < deadline
        throw NSError(domain: "DatabaseUITests",code: 1,userInfo: [NSLocalizedDescriptionKey:"Expected visible text: " + text])
    }

    private func visibleTextRect(_ text: String, nearY: CGFloat? = nil) throws -> CGRect? {
        let icons = ["视图工具":["tb-view-tools"],"单元格工具":["tb-cell-tools"],"返回编辑":["tb-cell-tools"],"下一格":["tb-cell-next"],
            "完成":["tb-cell-done","tb-selection-done"],"清空内容":["tb-cell-clear"],"清空":["tb-range-clear"],"删除":["tb-rows-delete"],
            "撤销":["tb-undo"],"变宽":["tb-col-wide"],"变窄":["tb-col-narrow"],"右移":["tb-col-right"],"左移":["tb-col-left"]]
        for key in icons[text] ?? [] {
            if let rect = tableTarget(key), nearY.map({ abs($0-rect.midY) < 0.012 }) ?? true { return rect }
        }
        let screenshot = XCUIScreen.main.screenshot()
        let source = try XCTUnwrap(CGImageSourceCreateWithData(screenshot.pngRepresentation as CFData,nil))
        let properties = CGImageSourceCopyPropertiesAtIndex(source,0,nil) as? [CFString:Any]
        let orientation = CGImagePropertyOrientation(rawValue: properties?[kCGImagePropertyOrientation] as? UInt32 ?? 1) ?? .up
        let image = try XCTUnwrap(CGImageSourceCreateImageAtIndex(source,0,nil))
        let request = VNRecognizeTextRequest()
        request.recognitionLanguages = ["zh-Hans","en-US"]
        request.customWords = ["键鼠布局","触控布局","视图工具","字段配置","筛选","设置筛选条件","添加记录","查找","无结果"]
        try VNImageRequestHandler(cgImage: image,orientation: orientation).perform([request])
        for item in request.results ?? [] {
            guard let candidate = item.topCandidates(1).first else { continue }
            let compact = candidate.string.replacingOccurrences(of: " ",with: "")
            guard compact.contains(text), !(text == "全部" && compact.contains("收藏")) else { continue }
            var box = item.boundingBox
            if let match = candidate.string.range(of: text), let word = try candidate.boundingBox(for: match) {
                box = word.boundingBox
            }
            let rect = CGRect(x:box.minX,y:1 - box.maxY,width:box.width,height:box.height)
            if let y = nearY, abs(rect.midY-y) > 0.012 { continue }
            return rect
        }
        return nil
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
        activeTableApp = app
        app.launchEnvironment["FEI_QA_WINDOW_CONTINUITY"] = "1"
        app.launchEnvironment["FEI_MOBILE_QA_RESET_TABLE_LAYOUT"] = "1"
        app.launchEnvironment["FEI_MOBILE_QA_READING_LIST"] = title
        app.launch()
        let row = app.cells.containing(.staticText, identifier: title).firstMatch
        if !row.isHittable, app.buttons["BackButton"].firstMatch.isHittable {
            app.buttons["BackButton"].firstMatch.tap()
        }
        let sidebar = app.buttons["fei.ipad.focus"].firstMatch
        if !row.isHittable, sidebar.isHittable { sidebar.tap() }
        XCTAssertTrue(row.waitForExistence(timeout: 15), app.debugDescription)
        row.tap()
        if sidebar.isHittable && row.isHittable { sidebar.tap() }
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

    func testGPUITableLayouts() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        app.launchArguments += ["-AppleLanguages", "(zh-Hans)"]
        let pad = UIDevice.current.userInterfaceIdiom == .pad
        XCUIDevice.shared.orientation = pad ? .landscapeLeft : .portrait
        openReadingList(app)
        func tapText(_ label: String) throws {
            let r = try textRect(label)
            app.coordinate(withNormalizedOffset: CGVector(dx:r.midX,dy:r.midY)).tap()
        }
        func shot(_ scene: String) {
            let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
            attachment.name = (pad ? "ipad-" : "iphone-") + scene
            attachment.lifetime = .keepAlways
            add(attachment)
        }
        _ = try textRect("快与慢")
        shot("touch")
        try tapText("视图工具")
        _ = try textRect("字段配置")
        shot("tools")
        // In the two-column picker the adjacent first-row action is Filter.
        let fields = try textRect("字段配置")
        app.coordinate(withNormalizedOffset: CGVector(dx:fields.midX,dy:fields.midY))
            .withOffset(CGVector(dx:125,dy:0)).tap()
        _ = try textRect("添加条件")
        try tapText("添加条件")
        shot("filter")
        _ = try textRect("等于")

        // Close the panel before switching layouts through the table's own menu.
        let book = try textRect("快与慢")
        app.coordinate(withNormalizedOffset: CGVector(dx:book.midX,dy:book.midY)).tap()
        let surface = app.otherElements["fei.editor.surface"].firstMatch
        let origin = app.coordinate(withNormalizedOffset: .zero)
        try tapTarget("tb-more", app)
        let touchChoice = try textRect("触控布局")
        // The two layout choices in the GPUI menu are adjacent 44-point rows.
        app.coordinate(withNormalizedOffset: CGVector(dx:touchChoice.midX,dy:touchChoice.midY))
            .withOffset(CGVector(dx:0,dy:44)).tap()
        _ = try textRect("快与慢")
        XCTAssertNil(try visibleTextRect("视图工具"))
        shot("keyboard")
        origin.withOffset(CGVector(dx:surface.frame.maxX-34,dy:surface.frame.minY+32)).tap()
        try tapText("触控布局")
        _ = try textRect("视图工具")
    }

    func testContentSizeMatchesAcrossLayouts() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        app.launchArguments += ["-AppleLanguages", "(zh-Hans)"]
        XCUIDevice.shared.orientation = .portrait
        openReadingList(app)
        let surface = app.otherElements["fei.editor.surface"].firstMatch
        let origin = app.coordinate(withNormalizedOffset: .zero)
        func tap(_ label: String) throws {
            let r = try textRect(label)
            app.coordinate(withNormalizedOffset: CGVector(dx:r.midX,dy:r.midY)).tap()
        }
        _ = try textRect("快与慢")
        func touchMore() {
            XCTAssertNoThrow(try tapTarget("tb-more", app))
        }
        func keyboardMore() {
            origin.withOffset(CGVector(dx:surface.frame.maxX-34,dy:surface.frame.minY+32)).tap()
        }
        func capturePlusWidth(_ preset: String) throws -> Int {
            let screenshot = XCUIScreen.main.screenshot()
            let shot = XCTAttachment(screenshot: screenshot)
            shot.name = "keyboard-toolbar-" + preset
            shot.lifetime = .keepAlways
            add(shot)
            // Sample the first (Add record) glyph in the keyboard toolbar. A larger
            // hit target or row height alone must not make this check pass.
            let image = try XCTUnwrap(screenshot.image.cgImage)
            let scale = CGFloat(image.width) / app.frame.width
            let region = CGRect(x: surface.frame.minX + 21, y: surface.frame.minY + 19,
                                width: 35, height: 31).applying(CGAffineTransform(scaleX: scale, y: scale))
            let crop = try XCTUnwrap(image.cropping(to: region))
            let width = crop.width, height = crop.height
            var pixels = [UInt8](repeating: 255, count: width * height)
            try pixels.withUnsafeMutableBytes { buffer in
                let context = try XCTUnwrap(CGContext(data: buffer.baseAddress, width: width, height: height,
                    bitsPerComponent: 8, bytesPerRow: width, space: CGColorSpaceCreateDeviceGray(),
                    bitmapInfo: CGImageAlphaInfo.none.rawValue))
                context.draw(crop, in: CGRect(x: 0, y: 0, width: width, height: height))
            }
            return (0..<width).filter { x in (0..<height).contains { y in pixels[y * width + x] < 120 } }.count
        }
        func rowSpacing() throws -> CGFloat {
            let first = try textRect("快与慢")
            let second = try textRect("设计心理学")
            return (second.midY-first.midY)*app.frame.height
        }
        touchMore()
        try tap("紧凑")
        let compact = try rowSpacing()
        touchMore()
        try tap("大号")
        let large = try rowSpacing()
        XCTAssertGreaterThan(large, compact+10)
        touchMore()
        let touchChoice = try textRect("触控布局")
        app.coordinate(withNormalizedOffset: CGVector(dx:touchChoice.midX,dy:touchChoice.midY))
            .withOffset(CGVector(dx:0,dy:44)).tap()
        XCTAssertEqual(try rowSpacing(), large, accuracy: 2)
        let largeIcon = try capturePlusWidth("large")
        keyboardMore()
        try tap("标准")
        let standard = try rowSpacing()
        XCTAssertGreaterThan(large, standard+3)
        XCTAssertGreaterThan(standard, compact+3)
        let standardIcon = try capturePlusWidth("standard")
        keyboardMore()
        try tap("紧凑")
        XCTAssertEqual(try rowSpacing(), compact, accuracy: 2)
        let compactIcon = try capturePlusWidth("compact")
        XCTAssertGreaterThan(compactIcon, 0)
        XCTAssertGreaterThan(standardIcon, compactIcon)
        XCTAssertGreaterThan(largeIcon, standardIcon)
        keyboardMore()
        try tap("触控布局")
        XCTAssertEqual(try rowSpacing(), compact, accuracy: 2)
        touchMore()
        try tap("标准")
    }

    func testCellDockAndEditors() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        app.launchArguments += ["-AppleLanguages", "(zh-Hans)"]
        XCUIDevice.shared.orientation = .portrait
        openReadingList(app)
        func tap(_ label: String) throws {
            let r = try textRect(label)
            app.coordinate(withNormalizedOffset: CGVector(dx: r.midX, dy: r.midY)).tap()
        }
        func shot(_ name: String) {
            let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
            attachment.name = name
            attachment.lifetime = .keepAlways
            add(attachment)
        }
        try tap("快与慢")
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 6))
        shot("cell-text")
        try tap("单元格工具")
        _ = try textRect("记录详情")
        _ = try textRect("清空内容")
        shot("cell-tools")
        try tap("下一格")
        try tap("下一格")
        shot("cell-options")
        _ = try textRect("查找或创建选项")
        // Move from status through category, rating and progress to the date field.
        for _ in 0..<5 {
            try tap("下一格")
            if try visibleTextRect("月") != nil && visibleTextRect("年") != nil { break }
        }
        shot("cell-date")
        _ = try textRect("月")
        try tap("完成")
        _ = try textRect("视图工具")
    }

    private func openTouchFixture(grouped: Bool = false) -> XCUIApplication {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        app.launchArguments += ["-AppleLanguages", "(zh-Hans)"]
        if grouped { app.launchEnvironment["FEI_MOBILE_QA_GROUP_ATTACHMENT"] = "1" }
        XCUIDevice.shared.orientation = .portrait
        openReadingList(app)
        return app
    }

    private func touchLabel(_ text: String, _ app: XCUIApplication) throws {
        let r = try textRect(text)
        app.coordinate(withNormalizedOffset: CGVector(dx:r.midX,dy:r.midY)).tap()
    }

    private func targetPoint(_ key: String, _ app: XCUIApplication) throws -> XCUICoordinate {
        let end = Date().addingTimeInterval(6)
        repeat {
            if let rect = tableTarget(key) {
                return app.coordinate(withNormalizedOffset:CGVector(dx:rect.midX,dy:rect.midY))
            }
            Thread.sleep(forTimeInterval:0.15)
        } while Date() < end
        throw NSError(domain:"DatabaseUITests",code:2,userInfo:[NSLocalizedDescriptionKey:"Missing table control " + key + " " + String(describing:tableProbe())])
    }

    private func tapTarget(_ key: String, _ app: XCUIApplication) throws {
        try targetPoint(key,app).tap()
    }

    func testDirectTouchValuesAndPickers() throws {
        continueAfterFailure = false
        for (field,tag) in [("评分","rating"),("已购买","check"),("页数","number"),("状态","select"),("类别","multi"),("借给","person"),("Email","email"),("开始","date")] {
            let app = XCUIApplication()
            app.launchArguments += ["-AppleLanguages","(zh-Hans)"]
            app.launchEnvironment["FEI_NOTES_MODE"] = "local"
            app.launchEnvironment["FEI_MOBILE_QA_TABLE_FIELD"] = field
            XCUIDevice.shared.orientation = .portrait
            openReadingList(app)
            let first = try textRect("快与慢")
            if tag == "rating" {
                try tapTarget("qa-grid-star-3",app)
                XCTAssertEqual((tableProbe()["selectedValue"] as? [String:Double])?["Number"],3)
                keepTouchScreen(tag)
                try tapTarget("qa-grid-star-3",app)
                XCTAssertEqual(tableProbe()["selectedValue"] as? String,"Empty")
            } else if tag == "check" {
                try tapTarget("qa-grid-check",app)
                let initial = (tableProbe()["selectedValue"] as? [String:Bool])?["Bool"] ?? false
                try tapTarget("qa-grid-check",app)
                let next = (tableProbe()["selectedValue"] as? [String:Bool])?["Bool"] ?? false
                XCTAssertNotEqual(initial,next)
                keepTouchScreen(tag)
            } else {
                let column = try textRect(field, nearY:try textRect("书名").midY)
                app.coordinate(withNormalizedOffset:CGVector(dx:column.midX,dy:first.midY)).tap()
                _ = try targetPoint("tb-cell-done",app)
                if tag == "select" { _ = try textRect("查找或创建选项") }
                if ["number","email"].contains(tag) { XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout:6)) }
                if tag == "date" { _ = try textRect("月") }
                keepTouchScreen(tag)
            }
            app.terminate()
        }
    }

    func testTouchOptionListAndInlineValues() throws {
        continueAfterFailure = false
        XCUIDevice.shared.orientation = .portrait
        for (field, tag) in [("状态","select"),("类别","multi"),("借给","person"),("评分","rating"),("已购买","check")] {
            let app = XCUIApplication()
            app.launchArguments += ["-AppleLanguages","(zh-Hans)"]
            app.launchEnvironment["FEI_NOTES_MODE"] = "local"
            app.launchEnvironment["FEI_MOBILE_QA_TABLE_FIELD"] = field
            openReadingList(app)
            let first = try textRect("快与慢")
            if tag == "rating" {
                try tapTarget("qa-grid-star-3", app)
                XCTAssertEqual((tableProbe()["selectedValue"] as? [String:Double])?["Number"], 3)
            } else if tag == "check" {
                try tapTarget("qa-grid-check", app)
            } else {
                let header = try textRect(field, nearY:try textRect("书名").midY)
                app.coordinate(withNormalizedOffset:CGVector(dx:header.midX,dy:first.midY)).tap()
                _ = try targetPoint("tb-opt-manage",app)
            }
            _ = try targetPoint("tb-cell-tools",app)
            keepTouchScreen("option-review-" + tag)
            if ["select","multi","person"].contains(tag) {
                let before = (tableProbe()["selectedValue"] as? [String:[Int]])?["Select"]
                let header = try XCTUnwrap(tableTarget("tb-opt-manage"))
                app.coordinate(withNormalizedOffset:CGVector(dx:0.25,dy:header.midY + 48/app.frame.height)).tap()
                let after = (tableProbe()["selectedValue"] as? [String:[Int]])?["Select"] ?? []
                XCTAssertNotNil(before)
                XCTAssertNotEqual(before, after)
                if tag == "select" { XCTAssertNil(tableTarget("tb-opt-manage")) }
                else { _ = try targetPoint("tb-opt-manage",app) }
            }
            if tag == "check" {
                try tapTarget("tb-cell-tools",app)
                _ = try targetPoint("tb-cell-clear",app)
                keepTouchScreen("option-review-tools")
            }
            app.terminate()
        }
    }

    func testTouchOptionManagement() throws {
        let app = XCUIApplication()
        continueAfterFailure = false
        XCUIDevice.shared.orientation = .portrait
        app.launchArguments += ["-AppleLanguages","(zh-Hans)"]
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        app.launchEnvironment["FEI_MOBILE_QA_TABLE_FIELD"] = "状态"
        openReadingList(app)
        let header = try textRect("状态", nearY:try textRect("书名").midY)
        let first = try textRect("快与慢")
        app.coordinate(withNormalizedOffset:CGVector(dx:header.midX,dy:first.midY)).tap()
        try tapTarget("tb-opt-manage",app)
        _ = try textRect("完成管理")
        keepTouchScreen("option-review-manage")
        let button = try XCTUnwrap(tableTarget("tb-opt-manage"))
        app.coordinate(withNormalizedOffset:CGVector(dx:0.25,dy:button.midY+48/app.frame.height)).tap()
        _ = try textRect("保存名称")
        let title = try textRect("选项名称")
        app.coordinate(withNormalizedOffset:CGVector(dx:0.35,dy:title.midY+26/app.frame.height)).tap()
        let keyboard = app.keyboards.firstMatch
        XCTAssertTrue(keyboard.waitForExistence(timeout:8))
        let digit = keyboard.keys["9"].firstMatch
        if !digit.exists {
            let numbers = keyboard.keys.matching(NSPredicate(format:"label IN %@", ["123","数字","more","更多数字","numbers"])).firstMatch
            if numbers.isHittable { numbers.tap() }
            else { keyboard.coordinate(withNormalizedOffset:CGVector(dx:0.08,dy:0.87)).tap() }
        }
        XCTAssertTrue(digit.waitForExistence(timeout:5))
        digit.tap()
        try touchLabel("保存名称",app)
        _ = try textRect("完成管理")
        try tapTarget("tb-opt-manage",app)
        _ = try textRect("查找或创建选项")
    }

    func testTouchDockAndFieldNames() throws {
        let app = openTouchFixture()
        _ = try textRect("快与慢")
        let grip = try targetPoint("tb-dock-grip",app)
        let start = try XCTUnwrap(tableTarget("tb-dock-grip"))
        let end = app.coordinate(withNormalizedOffset:CGVector(dx:0.98,dy:0.50))
        grip.press(forDuration:0.2,thenDragTo:end)
        Thread.sleep(forTimeInterval:0.5)
        let folded = try XCTUnwrap(tableTarget("tb-dock-grip"))
        XCTAssertGreaterThan(folded.midX,start.midX)
        XCTAssertLessThan(abs(folded.midY-0.50),0.09)
        XCTAssertNil(tableTarget("tb-view-tools"))
        keepTouchScreen("folded")
        try tapTarget("tb-dock-grip",app)
        try tapTarget("tb-dock-grip",app)
        _ = try targetPoint("tb-view-tools",app)
    }

    func testNavigationFromOutsideDock() throws {
        try XCTSkipIf(UIDevice.current.userInterfaceIdiom == .pad)
        let app = openTouchFixture()
        _ = try textRect("快与慢")
        _ = try targetPoint("tb-dock-grip",app)
        let grip = try XCTUnwrap(tableTarget("tb-dock-grip"))
        let start = app.coordinate(withNormalizedOffset:CGVector(dx:0.003,dy:grip.midY))
        start.press(forDuration:0.12,thenDragTo:app.coordinate(withNormalizedOffset:CGVector(dx:0.82,dy:grip.midY)))
        let libraryRow = app.cells.containing(.staticText,identifier:app.launchEnvironment["FEI_MOBILE_QA_READING_LIST"]!).firstMatch
        XCTAssertTrue(libraryRow.waitForExistence(timeout:10))
    }

    func testTouchFieldNames() throws {
        let app = openTouchFixture()
        _ = try textRect("快与慢")
        try tapTarget("tb-view-tools",app)
        try touchLabel("字段配置",app)
        _ = try textRect("全部显示")
        keepTouchScreen("fields")
    }

    private func keepTouchScreen(_ name: String) {
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = "table-touch-" + name
        shot.lifetime = .keepAlways
        add(shot)
    }

    func testTouchRangeRowsAndColumns() throws {
        let app = openTouchFixture()
        let first = try textRect("快与慢")
        keepTouchScreen("browse")
        try touchLabel("快与慢", app)
        let keyboard = app.keyboards.firstMatch
        XCTAssertTrue(keyboard.waitForExistence(timeout:10))
        let until = Date().addingTimeInterval(10)
        while Date() < until {
            if let tools = tableTarget("tb-cell-tools"), tools.midY*app.frame.height < keyboard.frame.minY,
               keyboard.frame.minY-tools.midY*app.frame.height < 100 { break }
            Thread.sleep(forTimeInterval:0.15)
        }
        try tapTarget("tb-cell-tools", app)
        _ = try targetPoint("tb-cell-clear", app)
        // iPad can retain its keyboard window after editing ends. Wait for the
        // actual range control to settle in screen coordinates before tapping.
        var previous = try XCTUnwrap(tableTarget("tb-range"))
        for _ in 0..<12 {
            Thread.sleep(forTimeInterval:0.25)
            let current = try XCTUnwrap(tableTarget("tb-range"))
            if abs(previous.midY-current.midY)*app.frame.height < 1 { break }
            previous = current
        }
        keepTouchScreen("cell-tools")
        try tapTarget("tb-range", app)
        _ = try targetPoint("tb-range-copy", app)
        let author = try textRect("作者")
        let second = try textRect("设计心理学")
        app.coordinate(withNormalizedOffset: CGVector(dx:author.midX,dy:second.midY)).tap()
        keepTouchScreen("range")
        try touchLabel("清空", app)
        try touchLabel("完成", app)
        XCTAssertNil(try visibleTextRect("快与慢"))
        XCTAssertNil(try visibleTextRect("设计心理学"))
        try touchLabel("撤销", app)
        _ = try textRect("设计心理学")

        let header = try textRect("书名")
        let origin = app.coordinate(withNormalizedOffset: .zero)
        origin.withOffset(CGVector(dx:26,dy:header.midY * app.frame.height)).tap()
        origin.withOffset(CGVector(dx:26,dy:first.midY * app.frame.height)).tap()
        origin.withOffset(CGVector(dx:26,dy:second.midY * app.frame.height)).tap()
        keepTouchScreen("batch")
        try touchLabel("删除", app)
        XCTAssertNil(try visibleTextRect("快与慢"))
        XCTAssertNil(try visibleTextRect("设计心理学"))
        if try visibleTextRect("完成") != nil { try touchLabel("完成", app) }
        try touchLabel("撤销", app)
        _ = try textRect("快与慢")

        let oldX = try textRect("作者", nearY:header.midY).midX
        try touchLabel("书名", app)
        try touchLabel("变宽", app)
        XCTAssertGreaterThan(try textRect("作者", nearY:header.midY).midX, oldX + 12 / app.frame.width)
        try touchLabel("变窄", app)
        XCTAssertEqual(try textRect("作者", nearY:header.midY).midX, oldX, accuracy: 3 / app.frame.width)
        try touchLabel("作者", app)
        try touchLabel("右移", app)
        XCTAssertEqual(try textRect("状态", nearY:header.midY).midX, oldX, accuracy: 5 / app.frame.width)
        try touchLabel("左移", app)
        XCTAssertEqual(try textRect("作者", nearY:header.midY).midX, oldX, accuracy: 5 / app.frame.width)
        keepTouchScreen("column")
        try touchLabel("完成", app)
    }

    func testTouchGroupAndAttachment() throws {
        let app = openTouchFixture(grouped: true)
        let row = try textRect("快与慢")
        let header = try textRect("附件")
        app.coordinate(withNormalizedOffset: CGVector(dx:header.midX,dy:row.midY)).tap()
        _ = try textRect("添加附件")
        keepTouchScreen("attachment")
        // The attachment row has a permanent trailing remove action.
        let file = try textRect("添加附件")
        let origin = app.coordinate(withNormalizedOffset: .zero)
        let fileY = file.midY*app.frame.height-46
        origin.withOffset(CGVector(dx:app.frame.width*0.3,dy:fileY)).tap()
        let previewClose = app.buttons["fei.file.done"]
        XCTAssertTrue(previewClose.waitForExistence(timeout: 8), app.debugDescription)
        previewClose.tap()
        origin.withOffset(CGVector(dx:app.frame.width-30,dy:fileY)).tap()
        _ = try textRect("还没有附件")
        try touchLabel("完成", app)
        let group = try textRect("已读完")
        app.coordinate(withNormalizedOffset: CGVector(dx:group.midX,dy:group.midY)).tap()
        XCTAssertNil(try visibleTextRect("快与慢"))
        try touchLabel("已读完", app)
        _ = try textRect("快与慢")
        let first = try textRect("快与慢")
        let second = try textRect("设计心理学")
        let nextRowY = second.midY + second.midY - first.midY
        // On narrow screens the status column lies beyond the right edge.
        // The fixture starts with two completed books and one other book.
        let statusOnscreen = try visibleTextRect("状态", nearY:header.midY) != nil
        let addedLabel = statusOnscreen ? "已读完" : "3"
        let addedY = statusOnscreen ? nextRowY : group.midY
        XCTAssertNil(try visibleTextRect(addedLabel, nearY:addedY))
        origin.withOffset(CGVector(dx:app.frame.width-25,dy:group.midY*app.frame.height)).tap()
        _ = try textRect(addedLabel, nearY:addedY)
        keepTouchScreen("group-add")
        try touchLabel("撤销", app)
        XCTAssertNil(try visibleTextRect(addedLabel, nearY:addedY))
    }

    func testTouchToolbarAndPanelFollowContentSize() throws {
        let app = openTouchFixture()
        let surface = app.otherElements["fei.editor.surface"].firstMatch
        let origin = app.coordinate(withNormalizedOffset: .zero)
        func measure(_ preset: String) throws -> (CGFloat, CGFloat) {
            try tapTarget("tb-more", app)
            try touchLabel(preset, app)
            try touchLabel("视图工具", app)
            let fields = try textRect("字段配置")
            let color = try textRect("填色")
            let inset = try XCTUnwrap(tableTarget("tb-dock-grip")).height * app.frame.height
            keepTouchScreen("touch-panel-" + preset)
            origin.withOffset(CGVector(dx:surface.frame.minX+16,dy:surface.frame.minY+12)).tap()
            return (inset, (color.midY-fields.midY)*app.frame.height)
        }
        let compact = try measure("紧凑")
        let standard = try measure("标准")
        let large = try measure("大号")
        XCTAssertGreaterThan(standard.0, compact.0)
        XCTAssertGreaterThan(large.0, standard.0)
        XCTAssertGreaterThan(standard.1, compact.1)
        XCTAssertGreaterThan(large.1, standard.1)
        _ = try measure("标准")
    }

    func testTouchImportAttachmentFromFiles() throws {
        let app = openTouchFixture(grouped: true)
        let row = try textRect("快与慢")
        let header = try textRect("附件")
        app.coordinate(withNormalizedOffset: CGVector(dx:header.midX,dy:row.midY)).tap()
        try touchLabel("添加附件", app)
        let file = app.cells.matching(NSPredicate(format: "label BEGINSWITH %@", "TouchImportQA")).firstMatch
        let back = app.buttons["DOC.navBarButton.backInHistory"]
        let local = app.cells.matching(NSPredicate(format:
            "identifier CONTAINS[c] %@ OR label IN %@", "sidebar.item.我的", ["我的iPhone","我的iPad","On My iPhone","On My iPad"])).firstMatch
        let folders = app.cells.matching(NSPredicate(format: "label BEGINSWITH %@ OR label BEGINSWITH %@", "飞记", "Fei Notes"))
        let browse = app.buttons.matching(NSPredicate(format: "label IN %@", ["浏览","Browse","显示边栏","Show Sidebar"])).firstMatch
        for _ in 0..<7 {
            if file.isHittable { break }
            if folders.firstMatch.isHittable {
                for i in 0..<folders.count {
                    folders.element(boundBy:i).tap()
                    if file.waitForExistence(timeout: 2) { break }
                    if back.isHittable { back.tap() }
                }
                break
            }
            if local.isHittable { local.tap() }
            else if back.isHittable { back.tap() }
            else if browse.isHittable { browse.tap() }
            Thread.sleep(forTimeInterval: 0.5)
        }
        XCTAssertTrue(file.waitForExistence(timeout: 5), app.debugDescription)
        file.tap()
        let open = app.buttons.matching(NSPredicate(format:"identifier == %@ OR label IN %@",
            "DOCPicker.actionButton", ["打开","Open"])).firstMatch
        if open.waitForExistence(timeout: 3), open.isHittable { open.tap() }
        else { try touchLabel("打开", app) }
        let addButton = try textRect("添加附件")
        keepTouchScreen("file-imported")
        app.coordinate(withNormalizedOffset:.zero).withOffset(CGVector(
            dx:app.frame.width*0.3, dy:addButton.midY*app.frame.height-46)).tap()
        XCTAssertTrue(app.buttons["fei.file.done"].waitForExistence(timeout:8), app.debugDescription)
        XCTAssertTrue(app.navigationBars["TouchImportQA.txt"].exists || app.staticTexts["TouchImportQA.txt"].exists)
        app.buttons["fei.file.done"].tap()
    }

    func testTouchSearchReceivesInput() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        app.launchArguments += ["-AppleLanguages", "(zh-Hans)"]
        XCUIDevice.shared.orientation = UIDevice.current.userInterfaceIdiom == .pad ? .landscapeLeft : .portrait
        openReadingList(app)
        func query(_ name: String) throws {
            XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
            app.typeKey("9",modifierFlags: [])
            let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
            shot.name = name
            shot.lifetime = .keepAlways
            add(shot)
        }
        let surface = app.otherElements["fei.editor.surface"].firstMatch
        let origin = app.coordinate(withNormalizedOffset: .zero)
        // Find precedes the trailing view-tools and more buttons on both devices.
        try tapTarget("tb-find", app)
        try query("find-with-keyboard")
        func tapFindControl(_ offset: CGFloat, from count: String, until label: String) throws {
            _ = try textRect(count)
            // XCTest may tuck the software keyboard away to send a hardware key, then restore
            // it before the next tap. Use the live position of the bar on each attempt.
            for _ in 0..<3 {
                if try visibleTextRect(label) != nil { return }
                if let current = try visibleTextRect(count) {
                    origin.withOffset(CGVector(dx:surface.frame.maxX-offset,dy:current.midY*app.frame.height)).tap()
                }
            }
            _ = try textRect(label)
        }
        try tapFindControl(75, from:"1/32", until:"2/32")
        try tapFindControl(26, from:"2/32", until:"视图工具")
    }

    func testFieldSearchReceivesFirstKeystroke() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        app.launchArguments += ["-AppleLanguages", "(zh-Hans)"]
        XCUIDevice.shared.orientation = UIDevice.current.userInterfaceIdiom == .pad ? .landscapeLeft : .portrait
        openReadingList(app)
        func tap(_ label: String) throws {
            let rect = try textRect(label)
            app.coordinate(withNormalizedOffset: CGVector(dx:rect.midX,dy:rect.midY)).tap()
        }
        try tap("视图工具")
        try tap("字段配置")
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 8))
        let keyboard = app.keyboards.firstMatch
        let digit = keyboard.keys["9"].firstMatch
        if !digit.isHittable {
            // Switch the system keyboard to the numeric layout without touching the GPUI search box.
            let control = keyboard.keys.matching(NSPredicate(format:"label IN %@", ["123","数字","more","更多数字","numbers"])).firstMatch
            if control.isHittable { control.tap() }
            else { keyboard.coordinate(withNormalizedOffset:CGVector(dx:0.08,dy:0.87)).tap() }
        }
        XCTAssertTrue(digit.waitForExistence(timeout: 5), keyboard.debugDescription)
        digit.tap()
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = "fields-with-keyboard"
        shot.lifetime = .keepAlways
        add(shot)
        _ = try textRect("无结果")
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

        let addLabel = try textRect("添加记录")
        app.coordinate(withNormalizedOffset: CGVector(dx: addLabel.midX,dy: addLabel.midY)).tap()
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
