import XCTest

final class AdaptiveContinuityUITests: XCTestCase {
    private let app = XCUIApplication()
    private var surface: XCUIElement { app.otherElements["fei.editor.surface"].firstMatch }
    private var list: XCUIElement { app.tables["fei.notes.list"].firstMatch }
    private var focus: XCUIElement { app.buttons["fei.ipad.focus"].firstMatch }
    private var isPad: Bool { UIDevice.current.userInterfaceIdiom == .pad }
    private var chrome: CGFloat { 55 }

    private func wait(_ reason: String, _ condition: @escaping () -> Bool) {
        let predicate = NSPredicate { _, _ in condition() }
        XCTAssertEqual(XCTWaiter.wait(for: [XCTNSPredicateExpectation(predicate: predicate, object: nil)], timeout: 12), .completed, reason)
    }

    private func point(_ x: CGFloat, _ y: CGFloat) -> XCUICoordinate {
        surface.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: x, dy: y))
    }

    private var probe: [String: Any] {
        guard surface.exists, let value = surface.value as? String,
              let fields = try? JSONSerialization.jsonObject(with: Data(value.utf8)) as? [String: Any] else { return [:] }
        return fields
    }

    private func capture(_ name: String) {
        let image = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        image.name = name
        image.lifetime = .keepAlways
        add(image)
        let data = try? JSONSerialization.data(withJSONObject: probe, options: [.sortedKeys])
        if let data {
            let state = XCTAttachment(data: data, uniformTypeIdentifier: "public.json")
            state.name = name + "-state"
            state.lifetime = .keepAlways
            add(state)
        }
        print("FEI_ADAPTIVE \(name) surface=\(surface.exists ? surface.frame : .zero) app=\(app.frame)")
    }

    private func selectRow(_ title: String) {
        if isPad && !list.isHittable && focus.isHittable { focus.tap() }
        let row = list.cells.containing(.staticText, identifier: title).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 14), app.debugDescription)
        row.tap()
        XCTAssertTrue(surface.waitForExistence(timeout: 12))
    }

    private func start(_ fixtures: URL,orientation: UIDeviceOrientation? = nil) {
        continueAfterFailure = false
        app.launchArguments += ["-AppleLanguages", "(en)"]
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        app.launchEnvironment["FEI_MOBILE_QA_FIXTURES"] = fixtures.path
        app.launchEnvironment["FEI_QA_WINDOW_CONTINUITY"] = "1"
        XCUIDevice.shared.orientation = orientation ?? (isPad ? .landscapeLeft : .portrait)
        app.launch()
    }

    private func changeWindow() {
        let before = surface.frame.size
        if isPad && focus.isHittable { focus.tap() }
        else { XCUIDevice.shared.orientation = isPad ? .portrait : .landscapeLeft }
        wait("The actual editor content dimensions changed") {
            let after = self.surface.frame.size
            return abs(after.width - before.width) > 80 || abs(after.height - before.height) > 80
        }
    }

    private func readingRange() -> (String, Int, Int)? {
        guard let values = probe["reading"] as? [Any],
              values.count == 3,
              let pos = values[0] as? [String: Any],
              let start = pos["offset"] as? Int, let end = values[2] as? Int else { return nil }
        return (String(describing: pos["block"] ?? "?"), start, end)
    }

    private func caretIsVisible(_ state: [String: Any]) -> Bool {
        guard let caret = state["caret"] as? [CGFloat],
              let viewport = state["viewport"] as? [CGFloat] else { return false }
        return caret[0] >= -1 && caret[0]+caret[1] <= viewport[2]+1
    }

    private func tapSoftwareKeys(_ text: String) {
        let keyboard = app.keyboards.firstMatch
        let welcome = app.buttons.matching(NSPredicate(format: "label IN {'Continue','继续'}")).firstMatch
        let space = keyboard.keys.matching(NSPredicate(format: "identifier == 'space' OR label IN {'space','空格键'}")).firstMatch
        wait("The software keyboard or its first-run screen is visible") { space.isHittable || welcome.isHittable }
        if welcome.isHittable { welcome.tap() }
        wait("The software keyboard is docked with usable keys") {
            space.isHittable && keyboard.frame.minY < self.app.frame.maxY-100
        }
        for letter in text {
            let key = keyboard.keys.matching(NSPredicate(format: "label ==[c] %@",String(letter))).firstMatch
            wait("The software keyboard key \(letter) can be tapped") { key.isHittable }
            key.tap()
        }
    }

    func testPhoneWorkspaceAdaptsToWideTallWindow() throws {
        try XCTSkipUnless(isPad,"An iPad mini simulator supplies compact and wide-tall phone-equivalent dimensions.")
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString,isDirectory: true)
        try FileManager.default.createDirectory(at: folder,withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let title = "Adaptive workspace " + UUID().uuidString.prefix(8)
        let body = (0..<36).map { "Same adaptive document marker\($0)." }.joined(separator: " ")
        try "<title>\(title)</title><p>\(body)</p>"
            .write(to: folder.appendingPathComponent("workspace.xml"),atomically: true,encoding: .utf8)
        let otherTitle = "Sidebar destination " + UUID().uuidString.prefix(8)
        try "<title>\(otherTitle)</title><p>Opened from the wide sidebar.</p>"
            .write(to: folder.appendingPathComponent("sidebar-destination.xml"),atomically: true,encoding: .utf8)
        app.launchEnvironment["FEI_QA_PHONE_WINDOW"] = "1"
        start(folder,orientation: .portrait)
        selectRow(String(title))
        app.switchToEditingMode()
        point(surface.frame.width/3, 230).tap()
        tapSoftwareKeys("mvvw")
        wait("The compact editor has the new text and a visible caret") {
            (self.probe["body"] as? String)?.lowercased().contains("mvvw") == true && self.caretIsVisible(self.probe)
        }
        let sidebar = app.buttons["fei.workspace.sidebar"].firstMatch
        let topTool = app.navigationBars.buttons["fei.edit.styles"].firstMatch
        let strip = app.scrollViews["fei.editor.editing-actions"].firstMatch
        XCTAssertFalse(sidebar.isHittable)
        XCTAssertFalse(topTool.isHittable)
        XCTAssertTrue(strip.isHittable)
        let selection = try XCTUnwrap(probe["selection"] as? NSDictionary)
        capture("workspace-compact")

        XCUIDevice.shared.orientation = .landscapeLeft
        wait("A wide and tall window offers navigation tools and the sidebar toggle") {
            self.app.frame.width > 1000 && sidebar.isHittable && topTool.isHittable && !strip.isHittable
        }
        XCTAssertFalse(list.isHittable)
        wait("The same in-progress edit remains focused in the wide window") {
            self.probe["selection"] as? NSDictionary == selection && self.caretIsVisible(self.probe)
        }
        capture("workspace-wide-sidebar-closed")
        sidebar.tap()
        wait("The library column opens only after the sidebar button is tapped") {
            self.list.cells.containing(.staticText, identifier: String(title)).firstMatch.isHittable
                && self.surface.frame.width < 900 && self.surface.isHittable
        }
        tapSoftwareKeys("nq")
        wait("The open library and focused editor coexist") {
            (self.probe["body"] as? String)?.lowercased().contains("mvvwnq") == true && self.caretIsVisible(self.probe)
        }
        capture("workspace-wide-sidebar-open")

        let wideSelection = try XCTUnwrap(probe["selection"] as? NSDictionary)
        XCUIDevice.shared.orientation = .portrait
        wait("Compact controls and the same editing target return") {
            self.app.frame.height > self.app.frame.width && strip.isHittable
                && !sidebar.isHittable && !self.list.isHittable && !topTool.isHittable
                && self.probe["selection"] as? NSDictionary == wideSelection && self.caretIsVisible(self.probe)
        }
        tapSoftwareKeys("xp")
        wait("The original edit receives typing at the same place in compact again") {
            (self.probe["body"] as? String)?.lowercased().contains("mvvwnqxp") == true
        }
        capture("workspace-compact-return")

        XCUIDevice.shared.orientation = .landscapeLeft
        wait("A sidebar the user explicitly opened is restored in the wide window") {
            self.app.frame.width > 1000 && self.list.isHittable && sidebar.isHittable
        }
        sidebar.tap()
        wait("The explicit close hides the sidebar while the same note stays open") {
            !self.list.isHittable && (self.probe["body"] as? String)?.lowercased().contains("mvvwnqxp") == true
        }
        sidebar.tap()
        let destination = list.cells.containing(.staticText,identifier: String(otherTitle)).firstMatch
        wait("A second document is actionable through the wide-window library") { destination.isHittable }
        destination.tap()
        wait("The actual browser command opens the chosen document") {
            (self.probe["body"] as? String)?.contains("Opened from the wide sidebar.") == true
        }
    }

    func testReadingAndEditingAcrossWindowChanges() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let title = "Adaptive reading " + UUID().uuidString.prefix(8)
        let body = (0..<460).map { "段落定位 marker\($0) " }.joined()
        try "<title>\(title)</title><p>\(body)</p><p>End of synthetic text.</p>"
            .write(to: folder.appendingPathComponent("long.xml"), atomically: true, encoding: .utf8)
        start(folder)
        selectRow(String(title))
        app.switchToReadingMode()
        surface.swipeUp(velocity: .slow)
        surface.swipeUp(velocity: .slow)
        wait("Scrolled inside the wrapped paragraph") { (self.readingRange()?.1 ?? 0) > 100 }
        capture("read-before-window-change")
        let before = try XCTUnwrap(readingRange())
        changeWindow()
        wait("The same text stays at the top after reflow") {
            guard let after = self.readingRange() else { return false }
            return after.0 == before.0 && after.1 <= before.1 && before.1 < after.2
        }
        capture("read-after-window-change")

        app.switchToEditingMode()
        let y = min(chrome + 37, surface.frame.height * 0.4)
        point(surface.frame.width / 2, y).tap()
        let marker = "mvvw"
        tapSoftwareKeys(marker)
        wait("Editor typed in the same document") { (self.probe["body"] as? String)?.lowercased().contains(marker) == true }
        wait("The whole caret fits above the toolbar and keyboard") { self.caretIsVisible(self.probe) }
        if !isPad {
            XCTAssertTrue(app.scrollViews["fei.editor.editing-actions"].firstMatch.isHittable)
            XCTAssertFalse(app.buttons["fei.workspace.sidebar"].firstMatch.isHittable)
        }
        let beforeEdit = try XCTUnwrap(probe["selection"] as? NSDictionary)
        capture("edit-before-window-change")
        if isPad {
            XCUIDevice.shared.orientation = .portrait
            wait("Portrait detail is still in focus") { self.app.frame.height > self.app.frame.width && !self.list.isHittable }
        } else {
            XCUIDevice.shared.orientation = .portrait
            wait("Phone returns to portrait") { self.app.frame.height > self.app.frame.width }
        }
        let settled = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in
            let state = self.probe
            guard let current = state["selection"] as? NSDictionary else { return false }
            return beforeEdit == current && self.caretIsVisible(state)
        }, object: nil)
        let result = XCTWaiter.wait(for: [settled], timeout: 12)
        if result != .completed {
            capture("edit-after-window-change-unsettled")
            let state = probe
            print("FEI_ADAPTIVE_SELECTION before=\(beforeEdit) after=\(String(describing: state["selection"])) caret=\(String(describing: state["caret"])) viewport=\(String(describing: state["viewport"]))")
        }
        XCTAssertEqual(result, .completed, "Caret remains visible without changing the editing target")
        tapSoftwareKeys("nqxp")
        wait("Typing continues after the existing text") { (self.probe["body"] as? String)?.lowercased().contains(marker+"nqxp") == true }
        capture("edit-after-window-change")
    }

    private func boardGeometry() -> (shape: [Any], canvas: [CGFloat], viewport: [CGFloat])? {
        let state = probe
        guard let shape = (state["elements"] as? [[Any]])?.first,
              let canvas = state["canvas"] as? [CGFloat], canvas[2] > 0,
              let viewport = state["viewport"] as? [CGFloat] else { return nil }
        return (shape, canvas, viewport)
    }

    private func shapePoint(_ geometry: (shape: [Any], canvas: [CGFloat], viewport: [CGFloat])) -> CGPoint {
        let shape = geometry.shape, canvas = geometry.canvas, view = geometry.viewport
        return CGPoint(x: canvas[0] + ((shape[1] as! CGFloat) + (shape[3] as! CGFloat)/2 + view[0])*view[2],
                       y: canvas[1] + ((shape[2] as! CGFloat) + (shape[4] as! CGFloat)/2 + view[1])*view[2])
    }

    private func boardControl(_ id: String) throws {
        func center() -> [CGFloat]? { (probe["boardControls"] as? [String:[CGFloat]])?[id] }
        wait("Visible GPUI control " + id) { center()?.count == 2 }
        let p = try XCTUnwrap(center())
        point(p[0],p[1]).tap()
    }

    private func switchBoardControls(_ id: String) throws {
        try boardControl("menu")
        try boardControl(id)
        wait("Board menu dismissed") { (self.probe["boardControls"] as? [String:[CGFloat]])?[id] == nil }
    }

    private func boardReplay(embedded: Bool) throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let title = "Adaptive board " + UUID().uuidString.prefix(8)
        let scene = #"""
        {"type":"excalidraw","version":2,"elements":[{"id":"m2-rectangle","type":"rectangle","x":30,"y":60,"width":136,"height":94,"strokeColor":"#1e1e1e","backgroundColor":"#a5d8ff","fillStyle":"solid","strokeWidth":2,"roughness":0,"opacity":100,"seed":1,"version":1,"versionNonce":1,"index":"a0","isDeleted":false,"groupIds":[],"locked":false}],"files":{}}
        """#
        if embedded {
            let before = (1...5).map { "<p>Above board, paragraph \($0).</p>" }.joined()
            let after = (1...35).map { "<p>Below board, paragraph \($0).</p>" }.joined()
            let xml = "<title>\(title)</title>\(before)<whiteboard type=\"excalidraw\" height=\"250\">\(scene)</whiteboard>\(after)"
            try xml.write(to: folder.appendingPathComponent("embedded.xml"), atomically: true, encoding: .utf8)
        } else {
            try scene.write(to: folder.appendingPathComponent(title+".excalidraw"), atomically: true, encoding: .utf8)
        }
        start(folder)
        selectRow(String(title))

        func openEmbedded() throws {
            wait("The original board card is visible") { self.probe["board"] is [CGFloat] }
            let rect = try XCTUnwrap(probe["board"] as? [CGFloat])
            point(rect[0]+rect[2]-34, rect[1]+32).tap()
            XCTAssertTrue(app.buttons["fei.board.done"].waitForExistence(timeout: 8))
        }
        var cardOffset: CGFloat?
        if embedded {
            wait("Embedded board is laid out in its document") { self.probe["board"] is [CGFloat] }
            let rect = try XCTUnwrap(probe["board"] as? [CGFloat])
            let viewport = try XCTUnwrap(probe["viewport"] as? [CGFloat])
            cardOffset = rect[1] - viewport[0]
            capture("embedded-card-before")
            try openEmbedded()
        }
        wait("Existing board rendered") { self.boardGeometry() != nil }
        let initial = try XCTUnwrap(boardGeometry())
        let start = shapePoint(initial)
        point(start.x, start.y).tap()
        wait("The fixture rectangle is selected") { self.probe["selected"] as? [String] == ["m2-rectangle"] }
        func control(_ id: String) -> [CGFloat]? {
            (probe["boardControls"] as? [String:[CGFloat]])?[id]
        }
        if control("full-panel") == nil { try boardControl("dock-grip") }
        wait("Expanded toolbar exposes both history commands") {
            control("undo") != nil && control("redo") != nil
        }
        try boardControl("dock-grip") // reset any position left by an earlier run
        wait("Expanded grip resets to the bottom") {
            guard let g = control("dock-grip") else { return false }
            return g[1] > initial.canvas[1] + initial.canvas[3] * 0.8 && control("menu") != nil
        }
        let grip = try XCTUnwrap(control("dock-grip"))
        let y = initial.canvas[1] + initial.canvas[3] * 0.25
        let rightX = initial.canvas[0] + initial.canvas[2] - 26
        point(grip[0], grip[1]).press(forDuration: 0.09, thenDragTo: point(rightX, y))
        wait("Outward drag folds to the right without moving the canvas") {
            guard let p = control("dock-grip") else { return false }
            return control("menu") == nil && abs(p[0] - rightX) < 3 && self.boardGeometry()?.viewport == initial.viewport
        }
        let folded = try XCTUnwrap(control("dock-grip"))
        let leftX = initial.canvas[0] + 26
        point(folded[0], folded[1]).press(forDuration: 0.09, thenDragTo: point(leftX, y))
        wait("Folded grip switches edges") {
            guard let p = control("dock-grip") else { return false }
            return abs(p[0] - leftX) < 3 && abs(p[1] - y) < 18 && control("menu") == nil
        }
        try boardControl("dock-grip")
        wait("Tap opens the toolbar at the same height") {
            guard let p = control("dock-grip") else { return false }
            return control("menu") != nil && abs(p[1] - y) < 18
        }
        try boardControl("full-panel")
        let unexpectedFold = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in
            control("menu") == nil || control("tools") == nil
        }, object: nil)
        XCTAssertEqual(XCTWaiter.wait(for: [unexpectedFold], timeout: 5.8), .timedOut,
                       "A panel stays open while the user reads its controls")
        try boardControl("full-panel")
        wait("An idle peek returns to the same edge and keeps the original selection") {
            guard let p = control("dock-grip") else { return false }
            return control("menu") == nil && abs(p[0] - leftX) < 3 && abs(p[1] - y) < 18
                && self.boardGeometry()?.viewport == initial.viewport
                && self.probe["selected"] as? [String] == ["m2-rectangle"]
        }
        try boardControl("dock-grip")
        wait("The folded grip can reopen after idle dismissal") { control("menu") != nil }
        try boardControl("dock-grip")
        wait("A second tap resets the expanded bar") {
            guard let p = control("dock-grip") else { return false }
            return abs(p[1] - grip[1]) < 3 && control("undo") != nil && control("redo") != nil
        }
        // Swipe from the navigation edge on the board itself, outside the dock.
        let edgeY = initial.canvas[1] + initial.canvas[3] * 0.6
        point(initial.canvas[0] + 2, edgeY).press(forDuration: 0.03,
            thenDragTo: point(initial.canvas[0] + initial.canvas[2] * 0.72, edgeY))
        wait("Edge swipe stays in the board") { self.boardGeometry() != nil && control("full-panel") != nil }
        point(start.x, start.y).tap()
        wait("Selection is available after the edge swipe") { self.probe["selected"] as? [String] == ["m2-rectangle"] }
        try boardControl("full-panel")
        for tab in ["tools","style"] {
            try boardControl(tab)
            capture("touch-panel-" + tab)
        }
        try boardControl("full-panel")
        try boardControl("selection-actions")
        capture("touch-selection-menu")
        try boardControl("selection-copy")
        try switchBoardControls("board-layout-desktop")
        wait("Desktop controls preserve selection and viewport") {
            self.probe["selected"] as? [String] == ["m2-rectangle"] && self.boardGeometry()?.viewport == initial.viewport
                && (self.probe["boardControls"] as? [String:[CGFloat]])?["full-panel"] == nil
        }
        capture("board-desktop-controls")
        if initial.canvas[2] < 680 {
            let more = try XCTUnwrap((probe["boardControls"] as? [String:[CGFloat]])?["more-tools"])
            XCTAssertGreaterThan(more[0], initial.canvas[0])
            XCTAssertLessThan(more[0], initial.canvas[0] + initial.canvas[2])
            try boardControl("more-tools")
            wait("Compact toolbar exposes shapes in More") {
                (self.probe["boardControls"] as? [String:[CGFloat]])?["diamond"] != nil
            }
            capture("board-desktop-more-tools")
            try boardControl("more-tools")
        }
        try switchBoardControls("board-layout-touch")
        capture("board-selected-before-window-change")
        changeWindow()
        wait("Board canvas received its new size; selection is unchanged") {
            guard let next = self.boardGeometry() else { return false }
            let resized = abs(next.canvas[2] - initial.canvas[2]) > 80 || abs(next.canvas[3] - initial.canvas[3]) > 80
            return resized && self.probe["selected"] as? [String] == ["m2-rectangle"]
        }
        let next = try XCTUnwrap(boardGeometry())
        XCTAssertEqual(next.viewport[2], initial.viewport[2], accuracy: 0.0001)
        let moved = shapePoint(next)
        XCTAssertEqual((moved.x-next.canvas[0])/next.canvas[2], (start.x-initial.canvas[0])/initial.canvas[2], accuracy: 0.015)
        XCTAssertEqual((moved.y-next.canvas[1])/next.canvas[3], (start.y-initial.canvas[1])/initial.canvas[3], accuracy: 0.015)
        capture("board-selected-after-window-change")
        point(moved.x, moved.y).press(forDuration: 0.09, thenDragTo: point(moved.x + 28, moved.y + 15))
        wait("Touch moves the selected rectangle after resizing") { self.boardGeometry()?.shape[1] as? Double != initial.shape[1] as? Double }
        let saved = try XCTUnwrap(boardGeometry())
        capture("board-moved")
        try switchBoardControls("board-layout-desktop")
        try switchBoardControls("board-layout-touch")
        try boardControl("undo")
        wait("Undo crosses both switches") { self.boardGeometry()?.shape[1] as? Double == initial.shape[1] as? Double }
        try boardControl("redo")
        wait("Redo restores moved element") { self.boardGeometry()?.shape[1] as? Double == saved.shape[1] as? Double }

        if embedded {
            app.buttons["fei.board.done"].tap()
            wait("Done returns to the original card") {
                guard let rect = self.probe["board"] as? [CGFloat], let view = self.probe["viewport"] as? [CGFloat],
                      let cardOffset else { return false }
                let expected = min(cardOffset, view[2] - 44)
                return abs(rect[1] - view[0] - expected) < 12
            }
            capture("embedded-card-returned")
            try openEmbedded()
        } else {
            app.showBrowserFromStandaloneBoard()
            wait("The original standalone board list is visible") {
                self.list.cells.containing(.staticText, identifier: String(title)).firstMatch.isHittable
            }
            capture("standalone-list-returned")
            // On iPad, use the list to leave the active board, then reopen it.
            if isPad {
                let other = self.list.cells.containing(.staticText, identifier: "QA49 Linked source").firstMatch
                XCTAssertTrue(other.isHittable)
                other.tap()
            }
            selectRow(String(title))
        }
        wait("Reopened scene reads back the moved rectangle") {
            guard let current = self.boardGeometry() else { return false }
            return current.shape[0] as? String == "m2-rectangle" && current.shape[1] as? Double == saved.shape[1] as? Double
        }
        capture("board-reopened")
        let surface = app.descendants(matching:.any).matching(identifier:"fei.editor.surface").firstMatch
        let beforePinch = try XCTUnwrap(boardGeometry())
        let grows = beforePinch.viewport[2] < 20
        surface.pinch(withScale:grows ? 1.6 : 0.6,velocity:grows ? 1.4 : -1.4)
        wait("Two fingers zoom the board without moving the shape") {
            guard let next = self.boardGeometry() else { return false }
            return (grows ? next.viewport[2] > beforePinch.viewport[2] : next.viewport[2] < beforePinch.viewport[2])
                && next.shape[1] as? Double == beforePinch.shape[1] as? Double
                && next.shape[2] as? Double == beforePinch.shape[2] as? Double
        }
    }

    func testEmbeddedBoardAcrossWindowChanges() throws { try boardReplay(embedded: true) }
    func testStandaloneBoardAcrossWindowChanges() throws { try boardReplay(embedded: false) }
}
