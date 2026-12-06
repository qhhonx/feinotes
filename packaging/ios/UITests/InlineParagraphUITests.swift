import XCTest

final class InlineParagraphUITests: XCTestCase {
    private let app = XCUIApplication()

    private let title = "Inline format " + UUID().uuidString.prefix(6)

    private let target = "Change this paragraph in place."

    private var surface: XCUIElement { app.otherElements["fei.editor.surface"].firstMatch }

    private var list: XCUIElement { app.tables["fei.notes.list"].firstMatch }

    private var keyboard: XCUIElement { app.keyboards.firstMatch }

    private var formatSheet: XCUIElement { app.tables["fei.format.controls"].firstMatch }

    private struct Run: Decodable { let start,end: Int; let bold,italic,underline,strike,code: Bool; let color,highlight,link: String? }

    private struct Atom: Decodable { let kind: String; let rect: [CGFloat] }
    private struct Row: Decodable { let atoms: [Atom]?; let runs: [Run]; let kind: String; let text: String; let rect: [CGFloat]; let bold: [[Int]] }

    private struct Point: Decodable, Equatable { let block: UInt64; let offset: Int }

    private struct Selection: Decodable, Equatable { let anchor: Point; let head: Point }

    private struct EmojiChoice: Decodable { let glyph: String; let rect: [CGFloat] }
    private struct Probe: Decodable { let emojiChoice: EmojiChoice?; let blockOrder: [UInt64]?; let databaseOpen: Bool?; let blocks: [Row]; let selection: Selection; let viewport: [CGFloat] }

    private var probe: Probe? {
        guard surface.exists,let value = surface.value as? String else { return nil }
        return try? JSONDecoder().decode(Probe.self,from: Data(value.utf8))
    }

    private var row: Row? { probe?.blocks.first { $0.text == target } }

    private func button(_ id: String) -> XCUIElement { app.buttons.matching(identifier: id).firstMatch }

    private func wait(_ reason: String,_ condition: @escaping () -> Bool,file: StaticString = #filePath,line: UInt = #line) {
        let expectation = XCTNSPredicateExpectation(predicate: NSPredicate { _,_ in condition() },object: nil)
        XCTAssertEqual(XCTWaiter.wait(for: [expectation],timeout: 15),.completed,reason,file: file,line: line)
    }

    private func capture(_ name: String) {
        let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    private func openNote(wide: Bool, equivalentWindow: Bool = false) throws -> URL {
        continueAfterFailure = false
        app.launchEnvironment["FEI_QA_EDITING_SESSION"] = UUID().uuidString
        let fixtures = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString,isDirectory: true)
        try FileManager.default.createDirectory(at: fixtures,withIntermediateDirectories: true)
        try "<title>\(title)</title><p>Paragraph above.</p><p>\(target)</p><p>Paragraph below.</p>"
            .write(to: fixtures.appendingPathComponent("inline.xml"),atomically: true,encoding: .utf8)
        app.launchArguments += ["-AppleLanguages","(en)","-AppleLocale","en_US"]
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        app.launchEnvironment["FEI_MOBILE_QA_FIXTURES"] = fixtures.path
        app.launchEnvironment["FEI_QA_WINDOW_CONTINUITY"] = "1"
        if equivalentWindow { app.launchEnvironment["FEI_QA_PHONE_WINDOW"] = "1" }
        XCUIDevice.shared.orientation = wide ? .landscapeLeft : .portrait
        app.launch()
        let note = list.cells.containing(.staticText,identifier: title).firstMatch
        wait("The isolated fixture is available in the real notes list") { note.isHittable }
        note.tap()
        wait("The target enters the real editor") { self.row?.kind == "Text" }
        app.switchToEditingMode()
        return fixtures
    }

    private func focusTarget() throws {
        let row = try XCTUnwrap(row)
        surface.coordinate(withNormalizedOffset: .zero)
            .withOffset(CGVector(dx: row.rect[0]+35,dy: row.rect[1]+row.rect[3]/2)).tap()
        let letter = keyboard.keys.matching(NSPredicate(format: "label ==[c] 'z'")).firstMatch
        let welcome = app.buttons.matching(NSPredicate(format: "label IN {'Continue','继续'}")).firstMatch
        wait("The real software keyboard shows keys or its first-run prompt") { letter.isHittable || welcome.isHittable }
        if welcome.isHittable { welcome.tap() }
        wait("The real software keyboard is focused") { letter.isHittable }
    }

    func testPhysicalKeyCommandsInDocument() throws {
        let fixture = try openNote(wide: UIDevice.current.userInterfaceIdiom == .pad)
        defer { try? FileManager.default.removeItem(at: fixture) }
        try focusTarget()
        let before = try XCTUnwrap(probe?.selection)
        app.typeKey("2",modifierFlags: [.command,.option])
        wait("Modified key changes the paragraph at the real cursor") { self.row?.kind.hasPrefix("Heading { level: 2") == true }
        XCTAssertEqual(probe?.selection,before)
        app.typeKey("z",modifierFlags: .command)
        wait("Keyboard Undo restores body text") { self.row?.kind == "Text" }
        XCTAssertEqual(probe?.selection,before)
        capture("keyboard-shortcut-undo")
        app.typeKey("z",modifierFlags:[.command,.shift])
        wait("Keyboard Redo reapplies H2"){self.row?.kind.hasPrefix("Heading { level: 2") == true}
        XCTAssertEqual(probe?.selection,before)
        capture("keyboard-shortcut-redo")
    }

    private var river: String { "河岸散步计划" }

    private var first: String { "沿河往南走，到石桥边的咖啡馆停一停。再往前就是旧码头。" }

    private var firstRow: Row? { probe?.blocks.first { $0.text == first } }

    private var m3: [String:Any] {
        guard let raw = app.otherElements["fei.qa.editor-state"].firstMatch.value as? String else { return [:] }
        return (try? JSONSerialization.jsonObject(with:Data(raw.utf8))) as? [String:Any] ?? [:]
    }

    private var bodyText: String {
        guard let raw = surface.value as? String,
              let state = (try? JSONSerialization.jsonObject(with:Data(raw.utf8))) as? [String:Any] else { return "" }
        return state["body"] as? String ?? ""
    }

    private func matchedMode(editing:Bool) {
        func live() -> Bool? {
            guard let raw=surface.value as? String,let object=(try? JSONSerialization.jsonObject(with:Data(raw.utf8))) as? [String:Any] else{return nil}
            return object["editing"] as? Bool
        }
        wait("Actual GPUI document exposes its current mode"){live() != nil}
        if live() != editing { button("fei.note-mode").tap() }
        wait("Document mode changed"){live()==editing}
    }

    private func matchedOpen(_ name:String, bundled:Bool = false, navigationOnly:Bool = false) throws {
        app.launchEnvironment["FEI_QA_EDITING_SESSION"] = UUID().uuidString
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        if !bundled {
            app.launchEnvironment["FEI_MOBILE_QA_FIXTURES"] = try XCTUnwrap(Bundle(for: Self.self).url(forResource: "PanelFixtures",withExtension:nil)).path
        }
        continueAfterFailure = false
        app.launchArguments += ["-AppleLanguages","(zh-Hans)","-AppleLocale","zh_CN"]
        app.launchEnvironment["FEI_QA_WINDOW_CONTINUITY"] = "1"
        app.launchEnvironment["FEI_LIVE_CLOUD_PROBE"] = "1"
        app.launchEnvironment["FEI_QA_M3_PROBE"] = "1"
        app.launchEnvironment["FEI_NOTES_LAYOUT_PROBE"] = "1"
        XCUIDevice.shared.orientation = UIDevice.current.userInterfaceIdiom == .pad ? .landscapeLeft : .portrait
        app.launch()
        wait("Notes collection or restored document opens") { self.list.isHittable || self.button("fei.note-mode").isHittable }
        let alreadyOpen = button("fei.note-mode").isHittable && m3["qa_title"] as? String == name
        if !alreadyOpen {
            if !list.isHittable {
                if UIDevice.current.userInterfaceIdiom == .pad && button("fei.ipad.focus").isHittable {
                    button("fei.ipad.focus").tap()
                } else {
                    let back=app.navigationBars.buttons.matching(NSPredicate(format:"identifier == 'BackButton' OR label IN {'返回','Back','主页','Home'}")).firstMatch
                    if back.isHittable { back.tap() }
                    else { app.coordinate(withNormalizedOffset:CGVector(dx:0.005,dy:0.45)).press(forDuration:0.06,
                            thenDragTo:app.coordinate(withNormalizedOffset:CGVector(dx:0.86,dy:0.45))) }
                }
            }
            wait("The regular collection opens") { self.list.isHittable }
            capture("01-document-list")
            let note = list.cells.containing(.staticText,identifier:name).firstMatch
            if !note.isHittable || note.frame.maxY > list.frame.maxY-5 {
                list.swipeDown()
                let field = app.searchFields["fei.notes.search-field"].firstMatch
                if field.isHittable {
                    field.tap()
                    app.typeText(name)
                } else {
                    for _ in 0..<8 where !note.isHittable { list.swipeUp() }
                }
            }
            wait("Bundled note visible: "+name) { note.isHittable }
            note.tap()
        }
        capture("02-document-open")
        if navigationOnly {
            wait("Document navigation is available in the opened example") { self.button("fei.note-mode").isHittable && self.m3["qa_title"] as? String == name }
            if self.button("fei.note-mode").label == "阅读模式" { self.button("fei.note-mode").tap() }
            return
        }
        matchedMode(editing:true)
        wait("Real editor opens the requested note") { self.m3["qa_title"] as? String == name && self.probe != nil }
        XCTAssertTrue(bodyText.contains("集合时间与行程") && bodyText.contains("补给清单"))

    }

    private func assertKeyboardRow(_ action:String,file:StaticString = #filePath,line:UInt = #line) {
        let keys=keyboard
        let controls=app.buttons.matching(identifier:action).allElementsBoundByIndex.filter(\.isHittable)
        XCTAssertEqual(controls.count,1,"The command is visible exactly once",file:file,line:line)
        guard let command=controls.first else {return}
        XCTAssertTrue(keys.isHittable,file:file,line:line)
        let metrics=app.descendants(matching:.any).matching(identifier:"fei.editor.toolbar").allElementsBoundByIndex.compactMap { node -> [String:[CGFloat]]? in
            guard let raw=node.value as? String else{return nil}
            return (try? JSONDecoder().decode([String:[CGFloat]].self,from:Data(raw.utf8)))
        }.first
        guard let layout=metrics,let guide=layout["keyboard"],let bar=layout["toolbar"],let editor=layout["editor"] else {
            XCTFail("The real keyboardLayoutGuide and editor toolbar frames must be exposed",file:file,line:line);return
        }
        let globalY=surface.frame.minY-editor[1]
        print("DOCKED_ROW",action, "keyboardGuide",guide,"toolbar",bar,"AX keyboard",keys.frame,"command",command.frame,"globalOffset",globalY)
        XCTAssertEqual(bar[1]+bar[3],guide[1],accuracy:2,"Editor toolbar touches the UIKit keyboard layout guide",file:file,line:line)
        XCTAssertEqual(command.frame.midY,globalY+bar[1]+bar[3]/2,accuracy:10,"The command is in the docked toolbar",file:file,line:line)
        XCTAssertLessThanOrEqual(command.frame.maxY,keys.frame.minY+5,file:file,line:line)
        XCTAssertFalse(app.navigationBars.buttons[action].firstMatch.isHittable,"No duplicate top action",file:file,line:line)
        XCTAssertFalse(app.descendants(matching:.any)["fei.editor.panel"].firstMatch.exists,file:file,line:line)
        // A second editable row at top or in the document would violate the shared touch rule.
        let buttons=app.buttons.matching(NSPredicate(format:"identifier BEGINSWITH 'fei.edit.'")).allElementsBoundByIndex
        let row=buttons.filter { $0.isHittable && !$0.frame.isEmpty && $0.identifier != "fei.edit.done" }
        XCTAssertTrue(row.allSatisfy {abs($0.frame.midY-command.frame.midY)<15},"Visible edit actions share one baseline: "+row.map { "\($0.identifier)@\($0.frame.midY)" }.joined(separator:" "),file:file,line:line)
    }

    private func assertBottomPanel(file:StaticString = #filePath,line:UInt = #line) {
        let pane=app.descendants(matching:.any)["fei.editor.panel"].firstMatch
        wait("Full panel replaces keyboard at bottom of the current document column", {
            guard pane.exists,self.surface.exists,!self.keyboard.isHittable else{return false}
            let editor=self.surface.frame, frame=pane.frame
            return abs(editor.maxY-frame.minY)<=3 && abs(editor.minX-frame.minX)<=4 && abs(editor.width-frame.width)<=5 &&
                abs(self.app.frame.maxY-frame.maxY)<70 && editor.height>50 && frame.height>80
        },file:file,line:line)
        XCTAssertFalse(app.buttons["fei.edit.full-format"].firstMatch.isHittable,file:file,line:line)
    }

    private func pointInSurface(_ x: CGFloat,_ y: CGFloat) -> XCUICoordinate {
        surface.coordinate(withNormalizedOffset:.zero).withOffset(CGVector(dx:x,dy:y))
    }

    private func touch(_ row:Row,_ x:CGFloat = 7) {
        pointInSurface(row.rect[0]+x,row.rect[1]+min(row.rect[3]/2,13)).tap()
        let intro = app.buttons.matching(NSPredicate(format:"label IN {'Continue','继续'}")).firstMatch
        if intro.isHittable { intro.tap() }
    }

    private func firstCaret(_ offset:Int) throws -> XCUICoordinate {
        let row = try XCTUnwrap(firstRow)
        var lo:CGFloat = row.rect[0]+1
        var hi:CGFloat = min(surface.frame.width-3,row.rect[0]+row.rect[2]-1)
        let y = row.rect[1]+min(row.rect[3]/2,13)
        // All characters up to the matched phrase are full-width CJK. Start from
        // the engine's actual body font size, then verify the caret after each tap.
        let advance=(m3["body_size"] as? CGFloat) ?? 16
        var x=min(hi,max(lo,row.rect[0]+advance*CGFloat(offset/3)))
        for _ in 0..<10 {
            let pt = pointInSurface(x,y)
            pt.tap()
            let selection = try XCTUnwrap(probe?.selection)
            if selection.head.offset == offset && selection.anchor == selection.head { return pt }
            if selection.head.offset < offset {lo=x} else {hi=x}
            let next=x+CGFloat(offset-selection.head.offset)/3*advance
            x = next>lo+0.5 && next<hi-0.5 ? next : (lo+hi)/2
        }
        XCTFail("Could not reach the requested text offset by tapping")
        throw NSError(domain:"ReviewCaret",code:offset)
    }

    func testRiverPadColumns() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .pad)
        try reviewOpen()
        let toggle = button("fei.ipad.focus")
        for split in [true,false] {
            if list.isHittable != split { toggle.tap() }
            wait("Document column has the requested sidebar visibility"){self.list.isHittable == split}
            try focusFirstRiver()
            assertKeyboardRow("fei.edit.styles")
            let selected = try XCTUnwrap(probe?.selection)
            let mode = split ? "split" : "single"
            capture("v8-river-pad-" + mode + "-toolbar")
            if !button("fei.edit.full-format").isHittable { button("fei.edit.styles").tap() }
            button("fei.edit.full-format").tap()
            assertBottomPanel()
            capture("v8-river-pad-" + mode + "-format")
            button("fei.format.keyboard").tap()
            wait("Original caret in the same document column"){self.keyboard.isHittable && self.probe?.selection == selected}
            button("fei.edit.keyboard").tap()
        }
    }

    func testMatchedReadOnly() throws {
        try reviewOpen()
        let original = bodyText
        matchedMode(editing:false)
        touch(try XCTUnwrap(firstRow))
        XCTAssertFalse(keyboard.isHittable)
        XCTAssertFalse(button("fei.edit.styles").isHittable)
        XCTAssertFalse(button("fei.edit.block-actions").isHittable)
        XCTAssertFalse(formatSheet.exists)
        XCTAssertEqual(bodyText,original)
        capture("v8-river-readonly")
        matchedMode(editing:true)
    }

    private func reviewOpen() throws { try matchedOpen(river) }

    private func scene(_ id:String) {
        capture(id)
    }

    private func focusFirstRiver() throws {
        for _ in 0..<12 where firstRow == nil {surface.swipeDown()}
        touch(try XCTUnwrap(firstRow))
        wait("Original first paragraph accepts typing"){self.keyboard.isHittable}
    }

    #if FEI_EDITOR_PANEL_EXAMPLE
    func testBundledRiverOpensFromLibrary() throws {
        try matchedOpen(river, bundled: true)
        let body = try XCTUnwrap(m3["qa_body"] as? String)
        for section in ["集合时间与行程","河岸照片与随行资料","路线草图与测算","补给清单","出发与返程"] {
            XCTAssertTrue(body.contains(section), section)
        }
        scene("bundled-river-open")
        try focusFirstRiver()
        button("fei.edit.styles").tap()
        button("fei.edit.full-format").tap()
        XCTAssertTrue(button("fei.format.keyboard").isHittable)
        scene("bundled-river-format")
        app.terminate()
        app.launch()
        if list.isHittable {
            let rows = list.cells.containing(.staticText, identifier: river)
            XCTAssertEqual(rows.count, 1)
            rows.firstMatch.tap()
        }
        wait("Reopen the installed example"){ self.m3["qa_title"] as? String == self.river }
    }
    #endif

    private func assertFormatPanelMargins() {
        let pane = app.descendants(matching: .any)["fei.editor.panel"].firstMatch
        let close = button("fei.format.done")
        let heading = pane.staticTexts["格式"].firstMatch
        wait("Format controls are visible") { pane.isHittable && close.isHittable && heading.exists }
        let contentWidth = min(CGFloat(548), pane.frame.width)
        let inset = (pane.frame.width - contentWidth) / 2 + 16
        let leading = heading.frame.minX - pane.frame.minX
        let trailing = pane.frame.maxX - close.frame.maxX
        XCTAssertEqual(leading, inset, accuracy: 2)
        XCTAssertEqual(trailing, inset, accuracy: 2)
        if contentWidth - 32 >= 404 {
            let quote = pane.buttons["引用"].firstMatch
            let left = button("fei.format.align-left")
            let right = button("fei.format.align-right")
            let code = pane.buttons["代码块"].firstMatch
            let colors = button("fei.format.quick.text-colors")
            let fill = button("fei.format.quick.text-highlights")
            XCTAssertEqual(quote.frame.midX, left.frame.midX, accuracy: 2)
            XCTAssertEqual(code.frame.midX, right.frame.midX, accuracy: 2)
            XCTAssertEqual((quote.frame.midX + code.frame.midX) / 2,
                           (colors.frame.midX + fill.frame.midX) / 2, accuracy: 2)
            let marks = ["粗体","斜体","下划线","删除线","链接","行内代码"].map { pane.buttons[$0].firstMatch.frame.midX }
            let lists = ["无序","编号","待办","短横线"].map { pane.buttons[$0].firstMatch.frame.midX }
            for centers in [marks,lists] {
                for index in 2..<centers.count {
                    XCTAssertEqual(centers[index] - centers[index-1], centers[1] - centers[0], accuracy: 2)
                }
            }
        }
        print("FORMAT_MARGINS", pane.frame, leading, trailing)
    }

    func testV7Text() throws {
        try reviewOpen()
        try focusFirstRiver()
        scene("text-primary")
        button("fei.edit.styles").tap()
        wait("H2 available"){self.button("fei.edit.paragraph.heading2").isHittable}
        scene("paragraph-row")
        button("fei.edit.paragraph.heading2").tap()
        wait("Live paragraph is H2") {self.firstRow?.kind.contains("level: 2")==true}
        scene("paragraph-h2")
        button("fei.edit.undo").tap()
        wait("Original paragraph restored"){self.firstRow?.kind=="Text"}
        button("fei.edit.full-format").tap()
        wait("Native format panel"){self.button("fei.format.keyboard").isHittable}
        assertFormatPanelMargins()
        scene("format-panel")
        button("fei.format.quick.text-colors").tap()
        scene("color-palette")
    }

    func testV7Selection() throws {
        try reviewOpen()
        try focusFirstRiver()
        let prefix="沿河往南走，到".utf8.count
        let head=try firstCaret(prefix)
        head.press(forDuration:0.85)
        if probe?.selection.anchor==probe?.selection.head {
            let row=try XCTUnwrap(firstRow)
            let x=row.rect[0]+(m3["body_size"] as? CGFloat ?? 16)*7.4
            pointInSurface(x,row.rect[1]+max(8,min(15,row.rect[3]/2))).doubleTap()
        }
        if probe?.selection.anchor==probe?.selection.head {
            let tail=try firstCaret(prefix+"石桥边的咖啡馆".utf8.count)
            let start=try firstCaret(prefix)
            start.press(forDuration:0.9,thenDragTo:tail,withVelocity:.slow,thenHoldForDuration:0.25)
        }
        wait("Nonempty body selection"){ self.probe?.selection.anchor != self.probe?.selection.head }
        scene("selected-row")
        let bold=button("fei.edit.quick.bold")
        XCTAssertTrue(bold.isHittable);bold.tap()
        wait("Actual text bold"){self.firstRow?.bold.isEmpty==false}
        scene("selected-bold")
        let selected = try XCTUnwrap(probe?.selection)
        button("fei.edit.styles").tap()
        button("fei.edit.full-format").tap()
        assertFormatPanelMargins()
        XCTAssertEqual(probe?.selection, selected)
        scene("selected-format-panel")
        button("fei.format.undo").tap()
        wait("Undo bold"){self.firstRow?.bold==[]}
        button("fei.format.keyboard").tap()
        wait("Keyboard restores the formatted selection") { self.keyboard.isHittable && self.probe?.selection == selected }
    }

    func testV7InsertSlash() throws {
        try reviewOpen()
        try focusFirstRiver()
        button("fei.edit.insert").tap()
        wait("Insertion context"){self.button("fei.edit.all-inserts").isHittable}
        scene("insert-row")
        button("fei.edit.all-inserts").tap()
        wait("Insertion panel"){self.button("fei.insert.quick.table").isHittable}
        scene("insert-panel")
    }

    func testV7SlashFilter() throws {
        try reviewOpen()
        try focusFirstRiver()
        touch(try XCTUnwrap(probe?.blocks.first(where:{$0.kind=="Text" && $0.text.isEmpty})))
        app.typeText("/")
        wait("Native slash candidates"){self.button("fei.edit.slash.cancel").isHittable}
        XCTAssertTrue(app.buttons.matching(NSPredicate(format:"identifier BEGINSWITH 'fei.edit.slash.' AND label == '标题 1'")).firstMatch.exists)
        scene("slash-row")
        app.typeText("表格")
        wait("Chinese table result"){self.app.buttons.matching(NSPredicate(format:"identifier BEGINSWITH 'fei.edit.slash.' AND label == '表格'")).firstMatch.isHittable}
        scene("slash-filter")
        button("fei.edit.slash.cancel").tap()
        for _ in 0..<5 where probe?.blocks.contains(where:{$0.text.contains("/表") || $0.text=="/"})==true {button("fei.edit.undo").tap()}
    }

    private func seekObject(_ key:String,_ include:(Row)->Bool) throws -> Row {
        let h=surface.frame.height
        for _ in 0..<12 where firstRow == nil { surface.swipeDown() }
        for _ in 0..<30 {
            if let found=probe?.blocks.first(where:{include($0) && $0.rect[1]+min(24,$0.rect[3]/2)>55 && $0.rect[1]+min(24,$0.rect[3]/2)<surface.frame.height-28}) { return found }
            let from=pointInSurface(surface.frame.width*0.83,min(surface.frame.height-24,h*0.8))
            let to=pointInSurface(surface.frame.width*0.83,max(64,h*0.33))
            from.press(forDuration:0.02,thenDragTo:to,withVelocity:260,thenHoldForDuration:0.25)
        }
        throw NSError(domain:"Document did not expose "+key,code:1)
    }

    private func visibleReviewTarget(_ type:String) -> Bool {
        let matches:(Row)->Bool = { row in switch type {
        case "countdown":return row.kind.hasPrefix("Countdown")
        case "file-preview":return row.kind.hasPrefix("File(") && row.kind.contains("two-pages")
        case "equation":return row.text.contains("从石桥步行到旧码头")
        case "button":return row.text=="\u{fffc}"
        case "reminder":return row.text.hasPrefix("集合提醒")
        case "image":return row.kind.hasPrefix("Image")
        case "code":return row.kind.hasPrefix("Code") && row.text.contains("distance_km")
        default:return false } }
        let top=probe?.viewport.first ?? 0
        let height=surface.frame.height
        return probe?.blocks.contains(where:{row in
            guard matches(row) else{return false}
            let minY=max(row.rect[1],top),maxY=min(row.rect[1]+row.rect[3],height)
            return maxY-minY >= min(14,row.rect[3]*0.5)
        })==true
    }

    private func v7ObjectPanel(_ type:String) throws {
        try reviewOpen()
        let matches: (Row) -> Bool = { r in
            switch type {
            case "code": return r.kind.hasPrefix("Code") && r.text.contains("distance_km")
            case "file-preview": return r.kind.hasPrefix("File") && r.kind.contains("two-pages")
            default: return r.atoms?.contains(where:{ $0.kind == type }) == true
            }
        }
        let row = try seekObject(type, matches)
        if type == "reminder" {
            XCTAssertTrue(button("fei.edit.move-toolbar").isHittable || button("fei.edit.expand-toolbar").isHittable)
            XCTAssertFalse(button("fei.new.editor").isHittable)
            scene("reminder-before-first-tap")
        }
        let more = button("fei.edit.object-tools")
        let done = button("fei.object.save")
        if let rect = row.atoms?.first(where:{ $0.kind == type })?.rect {
            pointInSurface(rect[0]+rect[2]/2,rect[1]+rect[3]/2).tap()
        } else {
            touch(row,min(56,row.rect[2]/3))
        }
        if !done.isHittable {
            XCTAssertTrue(more.isHittable,"First tap on the body object exposes properties")
            scene(type+"-context")
            more.tap()
        }
        wait("Object editor is bound to the selected native object") {self.button("fei.object.save").isHittable}
        wait("The edited "+type+" is actually in the visible document above the panel") {self.visibleReviewTarget(type)}
        scene(type+"-panel")
    }

    func testV7Timer() throws {
        try reviewOpen()
        let row=try seekObject("countdown"){$0.kind.hasPrefix("Countdown")}
        pointInSurface(row.rect[0]+min(100,row.rect[2]/2),row.rect[1]+min(25,row.rect[3]/2)).tap()
        wait("Existing countdown offers direct duration actions"){self.button("fei.edit.timer-15").isHittable}
        scene("countdown-row")
        button("fei.edit.object-tools").tap()
        wait("Duration preset is visible"){self.button("fei.object.duration.15").isHittable}
        wait("The original timer remains visible above its full panel"){self.visibleReviewTarget("countdown")}
        XCTAssertFalse(keyboard.isHittable)
        let days = app.textFields["fei.object.days"], seconds = app.textFields["fei.object.seconds"]
        XCTAssertTrue(days.isHittable && seconds.isHittable)
        XCTAssertGreaterThan(days.frame.width,37,"Every unit needs readable number space")
        XCTAssertLessThan(abs(days.frame.midY - button("fei.object.duration.15").frame.midY),36)
        button("fei.object.duration.15").tap()
        wait("A matching preset alone is selected"){ self.button("fei.object.duration.15").isSelected }
        scene("countdown-duration")
        app.segmentedControls.buttons["日期"].firstMatch.tap()
        let date=app.datePickers["fei.object.end"]
        wait("Deadline uses the native date picker"){date.isHittable}
        scene("countdown-date")
        let pickerButton=date.buttons.firstMatch
        if pickerButton.isHittable { pickerButton.tap();scene("countdown-calendar") }
    }

    func testV7Reminder() throws {try v7ObjectPanel("reminder")}

    func testV7Equation() throws {try v7ObjectPanel("equation")}

    func testV7Button() throws {try v7ObjectPanel("button")}

    func testV7File() throws {try v7ObjectPanel("file-preview")}

    func testCanvasCodeLanguage() throws {
        try reviewOpen()
        let python = try seekObject("Python") { $0.kind.hasPrefix("Code") && $0.text.contains("distance_km") }
        touch(python, min(56,python.rect[2]/3))
        let language = button("fei.edit.code-language")
        XCTAssertTrue(language.waitForExistence(timeout: 5))
        XCTAssertFalse(button("fei.edit.code-view").exists)
        scene("canvas-code-toolbar")
        language.tap()
        let search = app.descendants(matching:.any)["fei.object.language-search"].firstMatch
        XCTAssertTrue(search.waitForExistence(timeout: 5))
        search.tap()
        search.typeText("Java")
        let js = button("fei.object.option.JavaScript")
        wait("The filtered language is visible above the keyboard") { js.isHittable }
        capture("canvas-code-language-results")
        js.tap()
        wait("The selected real code block records its language") {
            self.probe?.blocks.contains { $0.kind.contains("JavaScript") && $0.text.contains("distance_km") } == true
        }
        scene("canvas-python-panel")
    }

    func testCanvasMermaidViewAndUndo() throws {
        try reviewOpen()
        let mermaid = try seekObject("Mermaid") { $0.kind.hasPrefix("Code") && $0.kind.contains("Mermaid") }
        touch(mermaid, min(56, mermaid.rect[2] / 3))
        let view = button("fei.edit.code-view")
        XCTAssertTrue(view.waitForExistence(timeout: 5))
        capture("canvas-mermaid-diagram")
        view.tap()
        wait("The selected Mermaid block switches to its source") {
            self.probe?.blocks.contains { $0.kind.contains("Mermaid") && $0.kind.contains("show_code: true") } == true
        }
        capture("canvas-mermaid-source")
        let undo = button("fei.edit.undo")
        if undo.isHittable { undo.tap() } else { app.typeKey("z", modifierFlags: [.command]) }
        wait("Undo restores the diagram view") {
            self.probe?.blocks.contains { $0.kind.contains("Mermaid") && $0.kind.contains("show_code: false") } == true
        }
    }

    func testCanvasCalloutEmoji() throws {
        try reviewOpen()
        let callout = try seekObject("Callout") { $0.text.contains("下雨时在桥下集合") }
        touch(callout, min(56, callout.rect[2] / 3))
        let before = try XCTUnwrap(probe?.blocks.first { $0.kind.hasPrefix("Callout") }?.kind)
        let emoji = button("fei.edit.callout-emoji")
        XCTAssertTrue(emoji.isHittable)
        emoji.tap()
        wait("The picker has exclusive use of the toolbar area") { !emoji.isHittable }
        let search = app.textFields["fei.layout.emoji-search"].firstMatch
        XCTAssertTrue(search.waitForExistence(timeout: 5))
        capture("canvas-emoji-picker")
        search.tap()
        search.typeText("heart")
        let heart = button("fei.layout.emoji.heart")
        XCTAssertTrue(heart.waitForExistence(timeout: 5))
        let results = app.scrollViews["fei.layout.emoji-results"].firstMatch
        let resultsHeight = results.frame.height
        let searchY = search.frame.minY
        search.typeText("zz")
        XCTAssertTrue(app.staticTexts["没有匹配的表情"].firstMatch.waitForExistence(timeout: 5))
        XCTAssertEqual(results.frame.height, resultsHeight, accuracy: 1)
        XCTAssertEqual(search.frame.minY, searchY, accuracy: 1)
        capture("emoji-empty-search")
        search.typeText(XCUIKeyboardKey.delete.rawValue + XCUIKeyboardKey.delete.rawValue)
        XCTAssertTrue(heart.waitForExistence(timeout: 5))
        let cell = heart.frame, keyboardFrame = keyboard.frame
        XCTAssertGreaterThan(cell.width, 0)
        XCTAssertLessThan(cell.midY, keyboardFrame.minY)
        print("Native emoji bounds", cell, "keyboard", keyboardFrame, "hittable", heart.isHittable)
        capture("canvas-emoji-results")
        // A tap at the visible glyph exercises the same hit-test as a finger in a resized window.
        let origin = app.coordinate(withNormalizedOffset: .zero)
        origin.withOffset(CGVector(dx: cell.midX - app.frame.minX, dy: cell.midY - app.frame.minY)).tap()
        wait("The picker changes the real callout emoji") {
            guard let kind = self.probe?.blocks.first(where: { $0.kind.hasPrefix("Callout") })?.kind else { return false }
            return kind != before && kind.unicodeScalars.contains("❤")
        }
        wait("The current emoji returns to the shortcut bar") { emoji.isHittable }
        capture("canvas-emoji-updated")
    }

    func testCalloutEmojiViewport() throws {
        try reviewOpen()
        let callout = try seekObject("Callout") { $0.text.contains("下雨时在桥下集合") }
        touch(callout, min(56, callout.rect[2] / 3))
        button("fei.edit.callout-emoji").tap()
        let search = app.textFields["fei.layout.emoji-search"].firstMatch
        let grid = app.scrollViews["fei.layout.emoji-results"].firstMatch
        XCTAssertTrue(grid.waitForExistence(timeout: 8))
        let recent = button("最近使用"), animals = button("动物")
        let recentY = search.frame.minY, recentFrame = grid.frame
        let items = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH %@", "fei.layout.emoji."))
        XCTAssertGreaterThan(items.count, 0)
        for item in items.allElementsBoundByIndex {
            XCTAssertTrue(item.isHittable)
            XCTAssertGreaterThanOrEqual(item.frame.minY + 1, recentFrame.minY)
            XCTAssertLessThanOrEqual(item.frame.maxY, recentFrame.maxY + 1)
        }
        print("Recent grid", recentFrame, "recent count", items.count)
        capture("emoji-recent")
        if UIDevice.current.userInterfaceIdiom == .pad, button("符号").isHittable {
            let frames = ["最近使用", "表情符号", "动物", "食物", "活动", "地点", "物件", "符号"].map { button($0).frame }
            let gaps = zip(frames.dropFirst(), frames).map { $0.minX - $1.maxX }
            XCTAssertLessThanOrEqual((gaps.max() ?? 0) - (gaps.min() ?? 0), 2)
            XCTAssertEqual(frames.first!.minX, recentFrame.minX, accuracy: 2)
            XCTAssertEqual(frames.last!.maxX, recentFrame.maxX, accuracy: 2)
            print("Category gaps", gaps)
        }
        animals.tap()
        let last = button("fei.layout.emoji.nest_with_eggs")
        wait("Animals replace recent choices") { items.count > 11 }
        XCTAssertEqual(search.frame.minY, recentY, accuracy: 1)
        XCTAssertEqual(grid.frame.height, recentFrame.height, accuracy: 1)
        capture("emoji-animals")
        for _ in 0..<18 {
            if last.exists && last.isHittable && last.frame.maxY <= grid.frame.maxY + 1 { break }
            grid.swipeUp()
        }
        XCTAssertTrue(last.isHittable)
        XCTAssertLessThanOrEqual(last.frame.maxY, grid.frame.maxY + 1)
        XCTAssertTrue(recent.isHittable)
        capture("emoji-last-row")
        last.tap()
        wait("The last animal writes to the callout") {
            self.probe?.blocks.first(where: { $0.kind.hasPrefix("Callout") })?.kind.contains("🪺") == true
        }
    }

    func testCalloutRandomPaintWhilePanelOpen() throws {
        try reviewOpen()
        let paragraph = try seekObject("Callout") { $0.text.contains("下雨时在桥下集合") }
        touch(paragraph, min(56,paragraph.rect[2]/3))
        button("fei.edit.container").tap()
        let random = app.buttons["随机配色"].firstMatch
        XCTAssertTrue(random.waitForExistence(timeout: 5))

        func paintedState(_ label: String) throws -> (String, [UInt8]) {
            let rows = try XCTUnwrap(probe).blocks
            let kind = try XCTUnwrap(rows.first { $0.kind.hasPrefix("Callout") }?.kind)
            let row = try XCTUnwrap(rows.first { $0.text.contains("下雨时在桥下集合") && $0.kind == "Text" })
            let position = pointInSurface(row.rect[0] + row.rect[2] * 0.87, row.rect[1] + row.rect[3] / 2).screenPoint
            let screenshot = XCUIScreen.main.screenshot()
            let attachment = XCTAttachment(screenshot:screenshot)
            attachment.name = label; attachment.lifetime = .keepAlways; add(attachment)
            let image = try XCTUnwrap(screenshot.image.cgImage)
            // XCTest screen points and the underlying screenshot bitmap use device coordinates.
            let scale = screenshot.image.scale
            let patch = try XCTUnwrap(image.cropping(to:CGRect(x:floor(position.x*scale),y:floor(position.y*scale),width:3,height:3)))
            var rgba = [UInt8](repeating:0,count:4)
            let space = CGColorSpace(name:CGColorSpace.sRGB)!
            rgba.withUnsafeMutableBytes { bytes in
                let context = CGContext(data:bytes.baseAddress, width:1,height:1,bitsPerComponent:8,bytesPerRow:4,space:space,bitmapInfo:CGImageAlphaInfo.premultipliedLast.rawValue)!
                context.draw(patch,in:CGRect(x:0,y:0,width:1,height:1))
            }
            print("CALLOUT_PAINT", label, kind, position, rgba)
            return (kind,rgba)
        }
        var previous = try paintedState("initial")
        for turn in 1...2 {
            let old = previous.0
            random.tap()
            wait("Random color changed the callout model") {
                guard let kind = self.probe?.blocks.first(where:{ $0.kind.hasPrefix("Callout") })?.kind else { return false }
                return kind != old
            }
            let next = try paintedState("random-\(turn)")
            XCTAssertNotEqual(next.1,previous.1,"Random color must repaint the visible callout with the panel open")
            previous = next
        }
    }

    func testCanvasCalloutPalette() throws {
        try reviewOpen()
        let callout = try seekObject("Callout") { $0.text.contains("下雨时在桥下集合") }
        touch(callout,min(56,callout.rect[2]/3))
        let emoji = button("fei.edit.callout-emoji")
        XCTAssertTrue(emoji.waitForExistence(timeout: 5))
        scene("canvas-callout-toolbar")
        button("fei.edit.container").tap()
        let random = app.buttons["随机配色"].firstMatch
        XCTAssertTrue(random.waitForExistence(timeout: 5))
        let changeEmoji = button("fei.layout.callout-emoji")
        XCTAssertEqual(changeEmoji.label, "更换表情")
        XCTAssertTrue(changeEmoji.isHittable)
        changeEmoji.tap()
        let recent = button("fei.layout.emoji.grinning")
        XCTAssertTrue(recent.waitForExistence(timeout: 5))
        recent.tap()
        wait("The parent panel reflects the picked emoji") { changeEmoji.value as? String == "😀" }
        button("fei.layout.undo").tap()
        wait("Undo restores the emoji") { changeEmoji.value as? String == "💡" }
        let before = try XCTUnwrap(probe?.blocks.first { $0.kind.hasPrefix("Callout") }?.kind)
        random.tap()
        wait("Random color changes the selected block") {
            self.probe?.blocks.first { $0.kind.hasPrefix("Callout") }?.kind != before
        }
        scene("canvas-callout-panel")
        let reset = app.buttons["恢复默认配色"].firstMatch
        XCTAssertTrue(reset.isHittable)
        reset.tap()
        wait("Restoring the sample palette also preserves the original emoji") {
            self.probe?.blocks.first { $0.kind.hasPrefix("Callout") }?.kind == before
        }
    }

    func testV7Code() throws {
        try v7ObjectPanel("code")
        button("fei.object.language").tap()
        let search = app.descendants(matching:.any)["fei.object.language-search"].firstMatch
        XCTAssertTrue(search.waitForExistence(timeout:5))
        scene("code-languages")
        search.tap()
        search.typeText("Java")
        wait("Search includes JavaScript"){ self.button("fei.object.option.JavaScript").exists }
        scene("code-language-search")
    }

    func testV7Photo() throws {
        try reviewOpen()
        let r=try seekObject("image"){$0.kind.hasPrefix("Image")}
        let tap=pointInSurface(r.rect[0]+min(100,r.rect[2]/2),r.rect[1]+min(35,r.rect[3]/2))
        tap.tap()
        if !button("fei.edit.image-adjust").isHittable {tap.tap()}
        wait("Native image row"){self.button("fei.edit.image-adjust").isHittable}
        scene("image-row")
        button("fei.edit.image-adjust").tap()
        wait("Native image properties"){self.button("fei.object.save").isHittable}
        wait("Original photograph remains visible"){self.visibleReviewTarget("image")}
        scene("image-panel")
        button("fei.object.save").tap()
        wait("Back to same image"){self.button("fei.edit.image-crop").isHittable}
        button("fei.edit.image-crop").tap()
        wait("Real crop handles"){self.app.descendants(matching:.any)["crop.edge.5"].firstMatch.isHittable}
        scene("image-crop")
    }

    func testV7Table() throws {
        try reviewOpen()
        _=try seekObject("table"){$0.kind.hasPrefix("Table(") && $0.rect[1]+$0.rect[3] < self.surface.frame.height-55}
        for fraction:CGFloat in [0.5,0.47,0.55,0.42,0.62] {
            if (m3["cell"] as? [String:Any])?["text"] as? String == "九点集合" {break}
            let r=try XCTUnwrap((m3["tables"] as? [[String:Any]])?.first?["rect"] as? [CGFloat])
            print("V7_TABLE_CELL",r,String(describing:m3["cell"]))
            pointInSurface(r[0]+min(r[2]-12,210),r[1]+r[3]*fraction).tap()
        }
        wait("Selected the original 九点集合 cell"){(self.m3["cell"] as? [String:Any])?["text"] as? String == "九点集合"}
        scene("table-row")
        button("fei.edit.table-tools").tap()
        let rowScope = app.segmentedControls.buttons["行"].firstMatch
        wait("Table scope is available"){rowScope.isHittable}
        scene("table-panel")
        app.buttons["结构"].firstMatch.tap()
        let addRow = app.buttons["上方插行"].firstMatch
        let removeRow = app.buttons["删除行"].firstMatch
        let removeColumn = app.buttons["删除列"].firstMatch
        XCTAssertTrue(addRow.isHittable && removeRow.isHittable && removeColumn.isHittable)
        scene("table-structure-icons")
        let pane = app.descendants(matching: .any)["fei.editor.panel"].firstMatch
        func showTableScope() {
            if pane.staticTexts["表格结构"].exists { pane.buttons["返回"].firstMatch.tap() }
        }
        func dimensions(_ rows: Int) -> XCUIElement {
            pane.staticTexts.matching(NSPredicate(format: "label BEGINSWITH %@", "\(rows) × 2")).firstMatch
        }
        addRow.tap()
        showTableScope()
        wait("Table now contains four rows"){ dimensions(4).exists }
        button("fei.table.undo").tap()
        wait("Undo restores three rows"){ dimensions(3).exists }
        rowScope.tap()
        wait("Whole row active"){(self.m3["cell"] as? [String:Any])?["range"] as? [Int] == [1,0,1,1]}
        scene("table-range")
        button("fei.table.cell-style").tap()
        let horizontal = ["left","center","right"].map { button("fei.table.format:align-"+$0) }
        let vertical = ["top","middle","bottom"].map { button("fei.table.vertical-"+$0) }
        for (h,v) in zip(horizontal,vertical) {
            XCTAssertTrue(h.isHittable && v.isHittable)
            XCTAssertEqual(h.frame.midX,v.frame.midX,accuracy:1)
        }
        scene("cell-style")
        vertical[2].tap()
        wait("The selected row aligns at its bottom") { vertical[2].isSelected }
        scene("cell-style-bottom")
        button("fei.table.undo").tap()
        wait("Undo restores the original vertical alignment"){ vertical[0].isSelected }
    }

    func testV7Blocks() throws {
        try reviewOpen()
        let r=try seekObject("parent"){$0.text=="先在石桥集合"}
        touch(r,40)
        button("fei.edit.block-actions").tap()
        wait("Parent block is selected"){self.button("fei.edit.block-range-down").isHittable}
        scene("blocks-row")
        let beforeMove = bodyText
        button("fei.edit.block-range-down").tap()
        wait("Moving the parent reorders document blocks"){self.bodyText != beforeMove}
        scene("blocks-moved")
        button("fei.edit.undo").tap()
        wait("Undo restores the parent and its children in place"){self.bodyText == beforeMove}
        if !button("fei.edit.block-range-more").isHittable {
            let parent = try seekObject("parent"){$0.text=="先在石桥集合"}
            touch(parent,40)
            button("fei.edit.block-actions").tap()
        }
        let more=button("fei.edit.block-range-more")
        XCTAssertTrue(more.isHittable)
        more.tap()
        wait("Full block actions"){self.app.tables["fei.block.controls"].firstMatch.exists || self.button("fei.block.done").isHittable}
        scene("blocks-panel")
        let icons = ["colors","cut","copy","delete"].map { button("fei.block."+$0) }
        for icon in icons { XCTAssertTrue(icon.isHittable) }
        let gaps = zip(icons.dropFirst(),icons).map { $0.0.frame.midX - $0.1.frame.midX }
        for gap in gaps { XCTAssertEqual(gap,gaps[0],accuracy:1) }
        let original = bodyText
        icons[2].tap()
        XCTAssertEqual(bodyText,original)
        icons[2].press(forDuration:0.9)
        let paste = app.buttons["粘贴"].firstMatch
        wait("Copied block offers paste"){paste.isHittable}
        scene("blocks-paste")
        paste.tap()
        wait("The parent and its child were pasted together") {
            let added = self.bodyText.components(separatedBy:"带齐饮水").count
            return added == original.components(separatedBy:"带齐饮水").count + 1
        }
        button("fei.block.undo").tap()
        wait("One undo restores every original block"){self.bodyText == original}
    }

    func testBlockRangeIconContractsSelection() throws {
        try reviewOpen()
        let parent = try seekObject("parent") { $0.text == "先在石桥集合" }
        touch(parent, 40)
        button("fei.edit.block-actions").tap()
        button("fei.edit.block-range-more").tap()
        app.buttons["扩选块"].firstMatch.tap()
        let pane = app.descendants(matching: .any)["fei.editor.panel"].firstMatch
        let count = pane.staticTexts.matching(NSPredicate(format: "label CONTAINS '2 个块'")).firstMatch
        app.buttons["向下扩选"].firstMatch.tap()
        wait("An adjacent block joined the selection") { count.exists }
        scene("block-range-icons")
        app.buttons["收回到单块"].firstMatch.tap()
        wait("The range contracts to its anchor") {
            pane.staticTexts.matching(NSPredicate(format: "label CONTAINS '1 个块'")).firstMatch.exists
        }
    }

    func testPhotoAndVideoSelectionFrames() throws {
        try matchedOpen(river, bundled: true)
        for type in ["photo", "video"] {
            let matches: (Row) -> Bool = { row in
                type == "photo" ? row.kind.hasPrefix("Image") : row.kind.hasPrefix("File(") && row.kind.contains("video-15s")
            }
            var row = try seekObject(type, matches)
            // Keep the four handles in the document viewport, above the resting toolbar.
            for _ in 0..<4 where row.rect[1] + row.rect[3] > surface.frame.height - 70 {
                let x = surface.frame.width - 12
                let y = surface.frame.height * 0.74
                let delta = min(y - 75, max(40, row.rect[1] - 110))
                pointInSurface(x, y).press(forDuration: 0.04, thenDragTo: pointInSurface(x, y - delta), withVelocity: 250, thenHoldForDuration: 0.25)
                row = try XCTUnwrap(probe?.blocks.first(where: matches))
            }
            touch(row, 55)
            let tools = button(type == "photo" ? "fei.edit.image-adjust" : "fei.edit.object-tools")
            if !tools.isHittable { touch(row, 55) }
            XCTAssertTrue(tools.waitForExistence(timeout: 4))
            scene(type + "-selection-frame")
        }
    }

    private func openBoardThumbnailActions() throws {
        try matchedOpen(river, bundled: true)
        let board = try seekObject("board thumbnail") { $0.kind.hasPrefix("Board(") }
        let y = max(60, min(surface.frame.height - 62, board.rect[1] + min(60, board.rect[3] * 0.2)))
        pointInSurface(board.rect[0] + board.rect[2] * 0.22, y).tap()
        let more = button("fei.edit.block-range-more")
        wait("Board thumbnail offers editing and block actions") { more.isHittable && self.button("fei.edit.edit-board").isHittable }
    }

    func testBoardBlockMenuAfterSelectingWholeBlock() throws {
        try openBoardThumbnailActions()
        button("fei.edit.select-current-block").tap()
        wait("The board is explicitly selected") { self.button("fei.edit.block-range-done").isHittable }
        button("fei.edit.block-range-more").tap()
        XCTAssertTrue(button("fei.block.done").waitForExistence(timeout: 4))
        scene("board-selected-first-panel")
    }

    func testBoardThumbnailBlockMenu() throws {
        try openBoardThumbnailActions()
        scene("board-thumbnail-actions")
        button("fei.edit.block-range-more").tap()
        wait("The selected board opens its full block panel without a text cursor") { self.button("fei.block.done").isHittable }
        scene("board-block-panel")
        let order = try XCTUnwrap(probe?.blockOrder)
        app.buttons["上移"].firstMatch.tap()
        wait("Moving the board changes document order") { self.probe.map { $0.blockOrder != order } == true }
        button("fei.block.undo").tap()
        wait("Undo restores the board to the same place") { self.probe?.blockOrder == order }
    }

    private func tapOutline(row: Int? = nil) throws {
        try app.tapDocumentOutline(row: row)
    }

    func testOutlineOverDocument() throws {
        try matchedOpen(river, bundled: true, navigationOnly: true)
        wait("Closed outline") { self.m3["outlineMode"] as? String == "Unpinned" }
        let margins = try XCTUnwrap(m3["pageMargins"] as? [CGFloat])
        XCTAssertEqual(margins[0], margins[1], accuracy: 0.5)
        let toggle = try XCTUnwrap(m3["outlineToggle"] as? [CGFloat])
        XCTAssertEqual(toggle[2], 44, accuracy: 0.5)
        capture("outline-closed")
        try tapOutline()
        wait("Outline floats over the same column") { self.m3["outlineMode"] as? String == "Forced" }
        XCTAssertEqual(m3["pageMargins"] as? [CGFloat], margins)
        XCTAssertEqual(m3["outlineToggle"] as? [CGFloat], toggle)
        if surface.frame.width < 600 {
            let outline = try XCTUnwrap(m3["outlineRect"] as? [CGFloat])
            let textWidth = surface.frame.width - margins[0] - margins[1]
            XCTAssertLessThanOrEqual(outline[2], textWidth / 2 + 0.5)
            print("Outline width \(outline[2]) pt, text column \(textWidth) pt, margins \(margins)")
        }
        capture("outline-floating")
        try tapOutline(row: 2)
        wait("Selecting a chapter dismisses the floating list") { self.m3["outlineMode"] as? String == "Unpinned" }
        capture("outline-jump")
    }

    func testOutlineFoldKeepsWidthAndLocation() throws {
        let fixtures = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: fixtures, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: fixtures) }
        let xml = "<title>周末散步计划</title><h1>出发</h1><p>十点在石桥集合。带上水和雨伞，一路向河口走去。</p><h2>石桥集合</h2><p>出门前确认天气。</p><h1>午餐</h1><p>在码头附近休息。</p><h1>返程</h1><p>沿原路回到石桥。</p>"
        try xml.write(to: fixtures.appendingPathComponent("outline.xml"), atomically: true, encoding: .utf8)
        app.launchEnvironment["FEI_MOBILE_QA_FIXTURES"] = fixtures.path
        try matchedOpen("周末散步计划", bundled: true, navigationOnly: true)
        try tapOutline()
        wait("Outline floats") { self.m3["outlineMode"] as? String == "Forced" }
        let rect = try XCTUnwrap(m3["outlineRect"] as? [CGFloat])
        let origin = app.otherElements["fei.qa.editor-state"].firstMatch.frame.origin
        let fold = app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(
            dx: origin.x + rect[0] + rect[2] - 30, dy: origin.y + rect[1] + 66))
        capture("matched-outline-expanded")
        fold.tap()
        wait("Folding removes the child row") {
            guard let folded = self.m3["outlineRect"] as? [CGFloat] else { return false }
            return folded[0...2] == rect[0...2] && abs(folded[3] - rect[3] + 44) < 1
        }
        capture("matched-outline-folded")
        fold.tap()
        wait("Unfold restores the original geometry") { self.m3["outlineRect"] as? [CGFloat] == rect }
        try tapOutline(row: 2)
        wait("Child selection closes the outline") { self.m3["outlineMode"] as? String == "Unpinned" }
    }

    func testOutlineAcrossPadWidths() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .pad)
        try matchedOpen(river,bundled:true,navigationOnly:true)
        button("fei.ipad.focus").tap()
        wait("Wide single column") { self.button("fei.ipad.focus").isHittable && self.list.isHittable == false }
        try tapOutline()
        wait("Wide opens floating") { self.m3["outlineMode"] as? String == "Forced" }
        let floatingRect = try XCTUnwrap(m3["outlineRect"] as? [CGFloat])
        capture("wide-floating")
        func pin() throws {
            let rect = try XCTUnwrap(m3["outlineRect"] as? [CGFloat])
            let origin = app.otherElements["fei.qa.editor-state"].firstMatch.frame.origin
            app.coordinate(withNormalizedOffset:.zero).withOffset(CGVector(dx: origin.x + rect[0] + rect[2] - 22, dy: origin.y + rect[1] + 22)).tap()
        }
        try pin()
        wait("Pin reserves space beside the text") { (self.m3["outlineMode"] as? String ?? "").hasPrefix("Pinned") }
        let pinnedRect = try XCTUnwrap(m3["outlineRect"] as? [CGFloat])
        XCTAssertEqual(pinnedRect[2], floatingRect[2], accuracy: 0.5)
        try tapOutline(row: 1)
        XCTAssertTrue((m3["outlineMode"] as? String ?? "").hasPrefix("Pinned"))
        capture("wide-pinned")
        XCUIDevice.shared.orientation = .portrait
        wait("Explicit pin temporarily floats in portrait") { self.m3["outlineMode"] as? String == "Forced" }
        capture("portrait-floating")
        XCUIDevice.shared.orientation = .landscapeLeft
        wait("Explicit pin restores in landscape") { (self.m3["outlineMode"] as? String ?? "").hasPrefix("Pinned") }
        try pin()
        wait("Unpin leaves the list open") { self.m3["outlineMode"] as? String == "Forced" }
        XCUIDevice.shared.orientation = .portrait
        wait("Portrait layout") { self.app.frame.height > self.app.frame.width }
        XCUIDevice.shared.orientation = .landscapeLeft
        wait("Landscape layout") { self.app.frame.width > self.app.frame.height }
        XCTAssertEqual(m3["outlineMode"] as? String, "Forced")
        try tapOutline()
        wait("Close preserves browsing") { self.m3["outlineMode"] as? String == "Unpinned" }
    }

    func testObjectIndexFromToolbarAndDocumentMenu() throws {
        try matchedOpen(river, bundled: true,navigationOnly:true)
        XCTAssertFalse(button("fei.note.navigation").exists)
        scene("initial-toolbar")
        try tapOutline()
        wait("Outline floats in the current document column") { self.m3["outlineMode"] as? String == "Forced" }
        scene("outline")
        let before = m3["qa_selection"] as? [NSNumber]
        let active = try XCTUnwrap(m3["outlineActive"] as? NSNumber)
        try tapOutline(row: 1)
        wait("Jump closes a narrow outline") { self.m3["outlineMode"] as? String == "Unpinned" }
        XCTAssertEqual(m3["qa_selection"] as? [NSNumber],before)
        wait("Chapter navigation changes the highlighted heading") { self.m3["outlineActive"] as? NSNumber != active }
        scene("outline-jump")
        try tapOutline()
        wait("Outline reopened") { self.m3["outlineMode"] as? String == "Forced" }
        let rect = try XCTUnwrap(m3["outlineRect"] as? [CGFloat])
        let origin = app.otherElements["fei.qa.editor-state"].firstMatch.frame.origin
        app.coordinate(withNormalizedOffset:.zero).withOffset(CGVector(dx:origin.x+rect[0]+rect[2]+8,dy:origin.y+rect[1]+64)).tap()
        wait("Tapping outside dismisses the overlay without entering editing") {
            self.m3["outlineMode"] as? String == "Unpinned" && self.button("fei.edit.find").isHittable && !self.keyboard.isHittable
        }
        let index = button("fei.edit.objects-index")
        let bodyBefore = try XCTUnwrap(m3["qa_body"] as? String)
        func browse() {
            wait("Idle toolbar offers the document index") { index.isHittable }
            index.tap()
            let filter = app.buttons["附件"].firstMatch
            XCTAssertTrue(filter.waitForExistence(timeout: 5))
            scene("document-index")
            filter.tap()
            scene("attachment-filter")
            let video = app.buttons.matching(NSPredicate(format: "label CONTAINS %@ AND NOT label BEGINSWITH %@", "video-15s.mp4","预览")).firstMatch
            XCTAssertTrue(video.waitForExistence(timeout: 4),app.debugDescription)
            video.tap()
            wait("Locating returns to browsing") { !self.button("fei.objects.done").exists && index.isHittable }
        }
        browse()
        app.switchToReadingMode()
        browse()
        XCTAssertEqual(m3["qa_body"] as? String,bodyBefore)
        index.tap()
        app.buttons["附件"].firstMatch.tap()
        let preview = app.buttons.matching(NSPredicate(format:"label BEGINSWITH %@ AND label CONTAINS %@","预览","video-15s.mp4")).firstMatch
        XCTAssertTrue(preview.waitForExistence(timeout:5))
        preview.tap()
        let close = app.buttons.matching(NSPredicate(format:"label IN %@",["关闭","Close","完成","Done"])).firstMatch
        XCTAssertTrue(close.waitForExistence(timeout:5),app.debugDescription)
        scene("attachment-preview")
        close.tap()
        button("fei.edit.find").tap()
        let query = app.searchFields.firstMatch
        XCTAssertTrue(query.waitForExistence(timeout: 5))
        query.typeText("河岸")
        scene("reading-find")
        app.buttons["find.settingsButton"].firstMatch.tap()
        XCTAssertFalse(app.buttons["查找与替换"].exists)

    }

    private func placeCaretInFirstParagraph() throws {
        let blocks = try XCTUnwrap(m3["blocks"] as? [[String:Any]])
        let firstParagraph = try XCTUnwrap(blocks.first { ($0["text"] as? String) == first })
        let rect = try XCTUnwrap(firstParagraph["rect"] as? [CGFloat])
        let origin = app.otherElements["fei.qa.editor-state"].firstMatch.frame.origin
        app.coordinate(withNormalizedOffset:.zero).withOffset(CGVector(dx:origin.x + rect[0] + 12, dy:origin.y + rect[1] + 8)).tap()
        let intro = app.buttons.matching(NSPredicate(format:"label IN {'Continue','继续'}")).firstMatch
        if intro.isHittable { intro.tap() }
        wait("Tapping text shows caret commands") { self.button("fei.edit.styles").isHittable && self.keyboard.isHittable }
    }

    func testFindShortcutFromBrowsing() throws {
        try matchedOpen(river,bundled:true,navigationOnly:true)
        app.typeKey("f",modifierFlags:.command)
        XCTAssertTrue(app.searchFields["find.searchField"].firstMatch.waitForExistence(timeout:5),app.debugDescription)
    }

    func testDocumentFindKeyboardShortcut() throws {
        try matchedOpen(river,bundled:true,navigationOnly:true)
        try placeCaretInFirstParagraph()
        app.typeKey("f",modifierFlags:.command)
        XCTAssertTrue(app.searchFields["find.searchField"].firstMatch.waitForExistence(timeout:5),app.debugDescription)
    }

    func testNavigateAndReplaceInDocument() throws {
        try matchedOpen(river,bundled:true,navigationOnly:true)
        button("fei.edit.find").tap()
        let query = app.searchFields["find.searchField"].firstMatch
        XCTAssertTrue(query.waitForExistence(timeout:5),app.debugDescription)
        query.typeText("河岸")
        let next = app.buttons["find.nextButton"].firstMatch
        wait("The document has another matching passage") { next.isEnabled }
        next.tap()
        app.buttons["find.settingsButton"].firstMatch.tap()
        app.buttons["查找与替换"].firstMatch.tap()
        XCTAssertTrue(app.textFields["find.replaceField"].firstMatch.waitForExistence(timeout:5))
        scene("editable-find")
    }

    func testIndexLeavesTheCaretToolbar() throws {
        try matchedOpen(river,bundled:true,navigationOnly:true)
        let index = button("fei.edit.objects-index")
        wait("Index is available for browsing") { index.isHittable }
        try placeCaretInFirstParagraph()
        XCTAssertFalse(index.isHittable)
        XCTAssertFalse(button("fei.edit.find").isHittable)
        let original = m3["qa_selection"] as? [NSNumber]
        button("fei.edit.keyboard").tap()
        wait("Hiding input preserves the caret commands") { !self.keyboard.isHittable && self.button("fei.edit.styles").isHittable && !index.isHittable }
        XCTAssertNotNil(original)
        XCTAssertEqual(m3["qa_selection"] as? [NSNumber],original)
        scene("caret-keyboard-hidden")
        button("fei.edit.done").tap()
        wait("Done returns to the initial toolbar") { index.isHittable }
    }

    func testV7Board() throws {
        try reviewOpen()
        let r=try seekObject("board"){$0.kind.hasPrefix("Board(")}
        pointInSurface(r.rect[0]+r.rect[2]-34,r.rect[1]+22).tap()
        let finish=button("fei.board.done")
        if !finish.isHittable { pointInSurface(r.rect[0]+min(100,r.rect[2]/2),r.rect[1]+min(45,r.rect[3]/2)).doubleTap() }
        wait("Native board workspace toolbar"){finish.isHittable}
        scene("board-workspace")
    }

    func testV7PanelKeyboardOwnership() throws {
        try reviewOpen()
        try focusFirstRiver()
        let original = bodyText
        let caret = try XCTUnwrap(probe?.selection)
        let context = button("fei.edit.paragraph.heading2")
        button("fei.edit.styles").tap()
        for step in 1...2 {
            wait("The original paragraph shortcuts are active"){context.isHittable}
            button("fei.edit.full-format").tap()
            assertBottomPanel()
            XCTAssertFalse(button("fei.edit.styles").isHittable)
            XCTAssertFalse(button("fei.edit.paragraph.heading2").isHittable)
            app.typeKey("j",modifierFlags:[])
            XCTAssertEqual(bodyText,original)
            XCTAssertEqual(probe?.selection,caret)
            assertBottomPanel()
            capture("ownership-panel-\(step)")
            button("fei.format.keyboard").tap()
            wait("Only the keyboard and the same paragraph controls return"){
                self.keyboard.isHittable && context.isHittable && !self.formatSheet.exists && self.probe?.selection == caret
            }
        }
        capture("ownership-return")
    }

    func testV7EditLinkedWords() throws {
        try reviewOpen()
        try focusFirstRiver()
        let initial = try XCTUnwrap(firstRow?.text)
        let initialLinks = firstRow?.runs.compactMap { $0.link }
        let p = try firstCaret("沿河往南走，到".utf8.count)
        p.press(forDuration:0.7)
        wait("Select words in the initial paragraph"){ self.probe?.selection.head != self.probe?.selection.anchor }
        button("fei.edit.styles").tap()
        button("fei.edit.full-format").tap()
        button("fei.format.quick.link").tap()
        let url = app.textFields["fei.link.url"]
        XCTAssertTrue(url.waitForExistence(timeout:6))
        url.tap(); url.typeKey("a",modifierFlags:.command); url.typeText("https://example.org/walk")
        XCTAssertEqual(url.value as? String,"https://example.org/walk")
        button("fei.link.save").tap()
        wait("Stored link on initial text"){ self.firstRow?.runs.contains { $0.link == "https://example.org/walk" } == true }
        if button("fei.edit.styles").isHittable && !button("fei.edit.edit-link").isHittable { button("fei.edit.styles").tap() }
        let edit = button("fei.edit.edit-link")
        wait("Edit existing linked words directly in the toolbar"){edit.isHittable}
        capture("linked-words-shortcut")
        edit.tap()
        let text = app.textFields["fei.link.text"]
        XCTAssertTrue(text.isHittable)
        let name = try XCTUnwrap(text.value as? String)
        text.tap(); text.typeKey("a",modifierFlags:.command); text.typeText(name+"桥")
        XCTAssertEqual(text.value as? String,name+"桥")
        url.tap(); url.typeKey("a",modifierFlags:.command); url.typeText("https://example.org/walk/map")
        XCTAssertEqual(url.value as? String,"https://example.org/walk/map")
        capture("linked-words-editor")
        button("fei.link.save").tap()
        wait("Both the text and the URL update in one transaction"){
            self.probe?.blocks.contains { $0.text.contains(name+"桥") && $0.runs.contains { $0.link == "https://example.org/walk/map" } } == true
        }
        button("fei.edit.undo").tap()
        wait("Undo restores both the URL and the text"){
            self.firstRow?.text == initial && self.firstRow?.runs.contains { $0.link == "https://example.org/walk" } == true
        }
        let shortcut = button("fei.edit.edit-link")
        wait("Restored link can be edited again"){ shortcut.isHittable }
        shortcut.tap()
        url.tap(); let clearURL = url.buttons.firstMatch; XCTAssertTrue(clearURL.isHittable); clearURL.tap()
        scene("link-clear-draft")
        button("fei.link.cancel").tap()
        wait("Cancel retains the URL"){ self.firstRow?.runs.contains { $0.link == "https://example.org/walk" } == true }
        shortcut.tap()
        url.tap(); XCTAssertTrue(clearURL.isHittable); clearURL.tap()
        button("fei.link.save").tap()
        wait("Removing newly added link restores initial content"){self.firstRow?.text == initial && self.firstRow?.runs.compactMap { $0.link } == initialLinks}
    }

    func testFullPanelFollowsDocumentTap() throws {
        try matchedOpen(river, bundled: true)
        let photo = try seekObject("photo") { $0.kind.hasPrefix("Image") }
        touch(photo, 65)
        let adjust = button("fei.edit.image-adjust")
        if !adjust.isHittable { touch(photo, 65) }
        adjust.tap()
        wait("Photo inspector is open") { self.button("fei.object.save").isHittable }
        scene("follow-photo")
        func visibleHeading() -> Row? {
            probe?.blocks.first { $0.text == "河岸照片与随行资料" && $0.rect[1] > 65 && $0.rect[1]+$0.rect[3] < surface.frame.height-18 }
        }
        if visibleHeading() == nil { _ = try seekObject("photo heading") { $0.text == "河岸照片与随行资料" } }
        let heading = try XCTUnwrap(visibleHeading())
        scene("follow-before-paragraph-tap")
        touch(heading, 78)
        print("FOLLOW_TAP", heading.rect, surface.frame, app.buttons.matching(NSPredicate(format:"identifier IN %@",["fei.format.done","fei.object.save","fei.table.done"])).allElementsBoundByIndex.map { $0.identifier }, String(describing: probe?.selection))
        scene("follow-after-paragraph-tap")
        wait("One tap changes the inspector to paragraph formatting") { self.button("fei.format.done").isHittable }
        XCTAssertFalse(keyboard.isHittable)
        scene("follow-paragraph")
        _ = try seekObject("body table") { $0.kind.hasPrefix("Table(") && $0.rect[1]+$0.rect[3] < self.surface.frame.height-25 }
        let grid = try XCTUnwrap((m3["tables"] as? [[String:Any]])?.first?["rect"] as? [CGFloat])
        pointInSurface(grid[0]+min(grid[2]-12,210), grid[1]+grid[3]*0.5).tap()
        let rowScope = app.segmentedControls.buttons["行"].firstMatch
        wait("The tapped cell owns the table inspector") { rowScope.isHittable }
        XCTAssertFalse(keyboard.isHittable)
        scene("follow-table")
        let target = try seekObject("same photo") { $0.kind.hasPrefix("Image") }
        touch(target, 65)
        wait("One tap returns directly to photo properties") { self.button("fei.object.save").isHittable }
        XCTAssertFalse(keyboard.isHittable)
        scene("follow-back-to-photo")
    }

    func testVideoPreviewAction() throws {
        try matchedOpen(river, bundled: true)
        let row = try seekObject("video") { $0.kind.hasPrefix("File(") && $0.kind.contains("video-15s") }
        touch(row, min(56,row.rect[2]/3))
        let more = button("fei.edit.object-tools")
        if !button("fei.object.save").isHittable { more.tap() }
        let preview = button("fei.object.preview-original")
        wait("Preview action available"){ preview.isHittable }
        for axis in ["宽", "高"] {
            let label = app.staticTexts[axis].firstMatch
            let field = app.textFields[axis + "度"].firstMatch
            XCTAssertTrue(label.isHittable && field.isHittable, axis)
            XCTAssertGreaterThanOrEqual(label.frame.width, 12, axis)
            XCTAssertLessThanOrEqual(label.frame.maxX + 1, field.frame.minX, axis)
        }
        scene("video-preview-action")
        preview.tap()
        let done = button("fei.file.done")
        wait("The original video opens in the system viewer"){ done.isHittable }
        scene("video-system-preview")
        done.tap()
    }

    func testIdleDockRestoresAfterRelaunch() throws {
        try matchedOpen(river, bundled: true)
        let grip = button("fei.edit.move-toolbar")
        let folded = button("fei.edit.expand-toolbar")
        if folded.isHittable { folded.tap() }
        grip.tap()
        wait("One dock before the first body tap") {
            grip.isHittable && self.button("fei.edit.quick-checklist").isHittable && !self.keyboard.isHittable
        }
        XCTAssertFalse(button("fei.new.editor").exists)
        scene("idle-document")
        let target = app.coordinate(withNormalizedOffset: .zero).withOffset(
            CGVector(dx: surface.frame.maxX - 16, dy: surface.frame.midY))
        grip.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
            .press(forDuration: 0.15, thenDragTo: target)
        wait("Idle dock folds on the right") { folded.isHittable }
        let resting = folded.frame
        scene("idle-docked")
        app.terminate()
        app.launch()
        if !folded.isHittable {
            let note = list.cells.containing(.staticText, identifier: river).firstMatch
            if note.waitForExistence(timeout: 8) && note.isHittable { note.tap() }
        }
        wait("Reopened document restores the folded grip without a keyboard") {
            folded.isHittable && !self.keyboard.isHittable && self.m3["qa_title"] as? String == self.river
        }
        XCTAssertEqual(folded.frame.midX, resting.midX, accuracy: 3)
        XCTAssertEqual(folded.frame.midY, resting.midY, accuracy: 3)
        scene("idle-reopened")
        folded.tap()
        grip.tap()
        button("fei.edit.insert").tap()
        wait("Insert commands use the same dock") { self.button("fei.edit.insert-back").isHittable }
        button("fei.edit.insert-back").tap()
        button("fei.edit.keyboard").tap()
        wait("Dock follows typing") { self.keyboard.isHittable && self.button("fei.edit.styles").isHittable }
    }

    func testIdleFloatingPositionRestores() throws {
        try matchedOpen(river, bundled: true)
        let grip = button("fei.edit.move-toolbar")
        let folded = button("fei.edit.expand-toolbar")
        if folded.isHittable { folded.tap() }
        grip.tap()
        let origin = grip.frame
        let destination = app.coordinate(withNormalizedOffset: .zero).withOffset(
            CGVector(dx: origin.midX, dy: surface.frame.midY))
        grip.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
            .press(forDuration: 0.15, thenDragTo: destination)
        wait("Toolbar floats above the resting bottom edge") {
            grip.isHittable && grip.frame.midY < origin.midY - 40
        }
        let resting = grip.frame
        app.terminate()
        app.launch()
        if !grip.isHittable {
            let note = list.cells.containing(.staticText, identifier: river).firstMatch
            if note.waitForExistence(timeout: 8) && note.isHittable { note.tap() }
        }
        wait("Floating toolbar reopens before a body tap") {
            grip.isHittable && !self.keyboard.isHittable && self.m3["qa_title"] as? String == self.river
        }
        XCTAssertEqual(grip.frame.midX, resting.midX, accuracy: 3)
        XCTAssertEqual(grip.frame.midY, resting.midY, accuracy: 3)
        scene("idle-floating-restored")
        grip.tap()
    }

    func testV9DockAndSelect() throws {
        try reviewOpen()
        try focusFirstRiver()
        let grip = button("fei.edit.move-toolbar")
        let tab = button("fei.edit.expand-toolbar")
        if tab.isHittable { tab.tap() }
        XCTAssertTrue(grip.isHittable)
        grip.tap()
        scene("text-primary")
        button("fei.edit.select-word").tap()
        wait("Toolbar selects text at caret"){self.probe?.selection.head != self.probe?.selection.anchor}
        scene("select-word")
        let y = max(surface.frame.minY + 80, grip.frame.midY - 95)
        let screen = app.coordinate(withNormalizedOffset: .zero)
        // The leading grip stays well away from the right screen edge.
        let right = screen.withOffset(CGVector(dx: grip.frame.midX + 72, dy: y))
        grip.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).press(forDuration: 0.15, thenDragTo: right)
        wait("Bar's trailing edge docks on the right") {
            tab.isHittable && abs(tab.frame.maxX - self.surface.frame.maxX) < 8
        }
        scene("dock-folded")
        tab.tap()
        wait("Right tab opens editing tools") { grip.isHittable }
        scene("dock-expanded")

        let left = screen.withOffset(CGVector(dx: self.surface.frame.minX + 5, dy: y + 24))
        grip.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).press(forDuration: 0.15, thenDragTo: left)
        wait("Bar docks on the left") {
            tab.isHittable && abs(tab.frame.minX - self.surface.frame.minX) < 8
        }
        scene("dock-left")
        let firstY = tab.frame.midY
        func dragTab(to x: CGFloat, _ y: CGFloat) {
            let destination = screen.withOffset(CGVector(dx: x, dy: y))
            tab.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
                .press(forDuration: 0.15, thenDragTo: destination)
        }
        dragTab(to: tab.frame.midX, firstY - 48)
        print("Dock drag", firstY, tab.frame, surface.frame)
        wait("Folded tab moves vertically and stays on the same edge") {
            tab.isHittable && tab.frame.midY < firstY - 25 && abs(tab.frame.minX - self.surface.frame.minX) < 8
        }
        dragTab(to: self.surface.frame.maxX - 26, firstY - 24)
        wait("Folded tab can move from left to right without unfolding") {
            tab.isHittable && abs(tab.frame.maxX - self.surface.frame.maxX) < 8
        }
        scene("dock-moved")
        tab.tap()
        wait("Moved tab reopens at the new edge") { grip.isHittable }
        grip.tap()
        wait("Reset returns the bar above the keyboard") { grip.isHittable && grip.frame.midY > y }
    }
}


extension XCUIApplication {
    func observeDocumentOutline() {
        launchEnvironment["FEI_QA_M3_PROBE"] = "1"
        launchEnvironment["FEI_LIVE_CLOUD_PROBE"] = "1"
    }

    var documentOutlineState: [String:Any] {
        guard let raw = otherElements["fei.qa.editor-state"].firstMatch.value as? String else { return [:] }
        return (try? JSONSerialization.jsonObject(with: Data(raw.utf8))) as? [String:Any] ?? [:]
    }

    func tapDocumentOutline(row: Int? = nil) throws {
        let bounds = try XCTUnwrap(documentOutlineState[row == nil ? "outlineToggle" : "outlineRect"] as? [CGFloat])
        let origin = otherElements["fei.qa.editor-state"].firstMatch.frame.origin
        let x = row == nil ? 22 : 90
        let y = row.map { $0 * 44 + 18 } ?? 22
        coordinate(withNormalizedOffset:.zero).withOffset(CGVector(dx:origin.x+bounds[0]+CGFloat(x),dy:origin.y+bounds[1]+CGFloat(y))).tap()
    }
}
