import XCTest
import UIKit

final class RoadmapM3UITests: XCTestCase {
    private let app = XCUIApplication()
    private var surface: XCUIElement { app.descendants(matching: .any)["fei.editor.surface"].firstMatch }
    private var list: XCUIElement { app.tables["fei.notes.list"].firstMatch }
    private var more: XCUIElement { app.buttons["fei.more"].firstMatch }
    private var pad: Bool { UIDevice.current.userInterfaceIdiom == .pad }

    private func wait(_ message: String, _ condition: @escaping () -> Bool) {
        let check = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in condition() },object: nil)
        XCTAssertEqual(XCTWaiter.wait(for: [check],timeout: 30),.completed,message)
    }

    private func shot(_ name: String) {
        let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    private func probe() -> [String:Any] {
        let element = app.otherElements["fei.qa.editor-state"]
        guard element.exists,let raw = element.value as? String,
              let data = raw.data(using: .utf8),
              let json = try? JSONSerialization.jsonObject(with: data) as? [String:Any] else { return [:] }
        return json
    }

    private func localRect(_ data: [String:Any]?) -> CGRect {
        guard let values = data?["rect"] as? [CGFloat],values.count == 4 else { return .zero }
        return CGRect(x:values[0],y:values[1],width:values[2],height:values[3])
    }

    private func rect(_ data: [String:Any]?) -> CGRect {
        let b = localRect(data)
        guard !b.isEmpty else { return .zero }
        let origin = surface.frame.origin
        return b.offsetBy(dx:origin.x,dy:origin.y)
    }

    private func point(_ x: CGFloat, _ y: CGFloat) -> XCUICoordinate {
        app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: x-app.frame.minX,dy: y-app.frame.minY))
    }

    private func open(_ title: String) {
        if !pad && !list.waitForExistence(timeout: 2) {
            let back = app.navigationBars.buttons["BackButton"].firstMatch
            if back.isHittable { back.tap() }
        }
        let row = list.cells.containing(.staticText,identifier: title).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 15),app.debugDescription)
        row.tap()
        XCTAssertTrue(more.waitForExistence(timeout: 10),app.debugDescription)
        wait("Document attached to its normal editor") { self.probe()["qa_title"] as? String == title }
    }

    private func launch(_ title: String, _ body: String, image: Bool = false, pdf: Bool = false, sample: String? = nil) throws -> URL {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: root,withIntermediateDirectories: true)
        if image {
            let samples = root.appendingPathComponent("samples")
            try FileManager.default.createDirectory(at: samples,withIntermediateDirectories: true)
            let format = UIGraphicsImageRendererFormat()
            format.scale = 1
            let renderer = UIGraphicsImageRenderer(size: CGSize(width: 246,height: 140),format: format)
            let image = renderer.pngData { drawing in
                UIColor.systemBlue.setFill()
                drawing.fill(CGRect(x: 0,y: 0,width: 246,height: 140))
                UIColor.systemOrange.setFill()
                drawing.fill(CGRect(x: 25,y: 24,width: 64,height: 84))
            }
            try image.write(to: samples.appendingPathComponent("image.png"))
        }
        if let sample {
            let samples = root.appendingPathComponent("samples")
            try FileManager.default.createDirectory(at:samples,withIntermediateDirectories:true)
            let appFixtures = URL(fileURLWithPath:#filePath).deletingLastPathComponent().deletingLastPathComponent()
                .appendingPathComponent("MobileFixtures/samples")
            try FileManager.default.copyItem(at:appFixtures.appendingPathComponent(sample),to:samples.appendingPathComponent(sample))
        }
        if pdf {
            let samples = root.appendingPathComponent("samples")
            try FileManager.default.createDirectory(at: samples,withIntermediateDirectories: true)
            let bounds = CGRect(x:0,y:0,width:250,height:140)
            let data = UIGraphicsPDFRenderer(bounds:bounds).pdfData { context in
                context.beginPage()
                UIColor.systemTeal.setFill()
                context.cgContext.fill(bounds)
            }
            try data.write(to:samples.appendingPathComponent("two-pages.pdf"))
        }
        try "<title>\(title)</title>\(body)".write(to: root.appendingPathComponent("sample.xml"),atomically: true,encoding: .utf8)
        XCUIDevice.shared.orientation = pad ? .landscapeLeft : .portrait
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        app.launchEnvironment["FEI_QA_EDITING_SESSION"] = UUID().uuidString
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        app.launchEnvironment["FEI_MOBILE_QA_FIXTURES"] = root.path
        app.launchEnvironment["FEI_LIVE_CLOUD_PROBE"] = "1"
        app.launchEnvironment["FEI_QA_M3_PROBE"] = "1"
        app.launch()
        open(title)
        return root
    }

    private func reopen(_ title: String) {
        app.terminate()
        app.launchEnvironment.removeValue(forKey: "FEI_MOBILE_QA_FIXTURES")
        app.launch()
        open(title)
    }

    private func action(_ labels: [String]) {
        more.tap()
        let group = app.collectionViews.buttons.matching(NSPredicate(format: "label IN %@",["编辑和格式","Editing and formatting"])).firstMatch
        XCTAssertTrue(group.waitForExistence(timeout: 5),app.debugDescription)
        group.tap()
        let action = app.collectionViews.buttons.matching(NSPredicate(format: "label IN %@",labels)).firstMatch
        XCTAssertTrue(action.waitForExistence(timeout: 5),app.debugDescription)
        action.tap()
    }

    func testImageResizeInDocumentAndCropReturn() throws {
        continueAfterFailure = false
        let title = "M3 Image " + UUID().uuidString.prefix(6)
        let root = try launch(title, #"<p>Before image</p><img path="@image.png@" /><p>After image</p>"#,image: true)
        defer { try? FileManager.default.removeItem(at: root); XCUIDevice.shared.orientation = .portrait }
        func image() -> [String:Any]? { (probe()["images"] as? [[String:Any]])?.first }
        wait("Legacy image renders at its natural width") { abs(self.rect(image()).width-246) < 2 }
        let initial = rect(image())
        XCTAssertTrue(image()?["width"] is NSNull)
        point(initial.midX,initial.midY).tap()
        if image()?["selected"] as? Bool != true { point(initial.midX,initial.midY).tap() }
        wait("Image selected in document") { image()?["selected"] as? Bool == true }
        shot("image-01-original-selected")
        let selected = rect(image())
        point(selected.maxX-2,selected.minY+2).press(forDuration: 0.06,
            thenDragTo: point(selected.maxX-62,selected.minY+2),withVelocity: .slow,thenHoldForDuration: 0.4)
        wait("Dragging a corner writes a smaller inline width") { (image()?["width"] as? CGFloat ?? 0) > 40 && self.rect(image()).width < initial.width-40 }
        let width = try XCTUnwrap(image()?["width"] as? CGFloat)
        XCTAssertEqual(rect(image()).width/rect(image()).height,initial.width/initial.height,accuracy: 0.05)
        XCTAssertTrue(image()?["crop"] is NSNull)
        shot("image-02-inline-width")

        func crop(_ save: Bool) {
            let entry = app.buttons[save ? "fei.edit.image-crop" : "fei.edit.image-adjust"]
            XCTAssertTrue(entry.isHittable,app.debugDescription)
            entry.tap()
            let form = app.descendants(matching:.any)["fei.editor.panel"].firstMatch
            XCTAssertTrue(form.waitForExistence(timeout: 5))
            if !save {
                shot("image-inline-settings")
                let cropAction = app.buttons["fei.object.crop"]
                cropAction.tap()
            }
            let grip = app.descendants(matching:.any)["crop.corner.0"].firstMatch
            XCTAssertTrue(grip.waitForExistence(timeout: 5))
            let start = grip.coordinate(withNormalizedOffset: CGVector(dx: 0.5,dy: 0.5))
            start.press(forDuration: 0.05,thenDragTo: start.withOffset(CGVector(dx: 35,dy: 25)))
            shot(save ? "image-04-crop-confirm" : "image-03-crop-cancel")
            app.buttons[save ? "fei.object.save" : "fei.object.cancel"].tap()
            wait("Crop returns to the source image") { !form.exists && image()?["selected"] as? Bool == true }
        }
        crop(false)
        XCTAssertEqual(try XCTUnwrap(image()?["width"] as? CGFloat),width,accuracy: 1)
        XCTAssertTrue(image()?["crop"] is NSNull)
        let afterCancel = rect(image())
        XCTAssertEqual(afterCancel.midY,selected.minY + afterCancel.height/2,accuracy: 10)
        crop(true)
        wait("Confirmed crop changes the same object") { (image()?["crop"] as? [Double])?.count == 4 }
        let cropped = try XCTUnwrap(image()?["crop"] as? [Double])
        shot("image-05-back-in-document")
        reopen(title)
        wait("Crop and resized image read back after application restart") { image()?["crop"] as? [Double] == cropped }
        shot("image-06-reopened")
    }

    func testTableScopesResumeCellAndPersist() throws {
        continueAfterFailure = false
        let title = "M3 Table " + UUID().uuidString.prefix(6)
        let cols = String(repeating: #"<col width="156" />"#,count: 7)
        let rows = (1...4).map { row in
            "<tr>" + (1...7).map { "<td><p>R\(row)C\($0)</p></td>" }.joined() + "</tr>"
        }.joined()
        let below = (1...30).map { "<p>Below content \($0)</p>" }.joined()
        let composition = "拼音续编"
        app.launchEnvironment["FEI_QA_M3_TABLE_MARKED"] = composition
        let root = try launch(title,"<p>Before wide table</p><table><colgroup>\(cols)</colgroup><tbody>\(rows)</tbody></table>\(below)")
        defer { try? FileManager.default.removeItem(at: root); XCUIDevice.shared.orientation = .portrait }
        func table() -> [String:Any]? { (probe()["tables"] as? [[String:Any]])?.first }
        func cell() -> [String:Any]? { probe()["cell"] as? [String:Any] }
        wait("Visible wide table") { self.rect(table()).height > 50 }
        let tableFrame = rect(table())
        func tapTarget() {
            let frame = rect(table())
            point(max(frame.minX,surface.frame.minX)+216,frame.minY+frame.height*0.37).tap()
        }
        print("M3 initial table frame \(tableFrame) editor \(surface.frame)")
        tapTarget()
        if cell()?["row"] as? Int != 1 || cell()?["col"] as? Int != 1 { tapTarget() }
        print("M3 active table cell \(cell() ?? [:])")
        wait("Caret in second row and second column") { cell()?["row"] as? Int == 1 && cell()?["col"] as? Int == 1 }
        let controls = app.buttons["fei.table.done"].firstMatch
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5))
        shot("table-00-first-cell-keyboard")
        let entry = app.buttons["fei.edit.table-tools"]
        XCTAssertTrue(entry.isHittable)
        entry.tap()
        XCTAssertTrue(controls.waitForExistence(timeout: 5),app.debugDescription)
        wait("Native marked text settles in the same cell before table controls open") {
            (cell()?["text"] as? String)?.components(separatedBy: composition).count == 2
        }
        func select(_ name: String, _ range: [Int]) {
            let labels = ["select-row":["Row","行"],"select-column":["Column","列"],"select-table":["Table","整表"]]
            let row = app.segmentedControls.buttons.matching(NSPredicate(format:"label IN %@",labels[name] ?? [])).firstMatch
            XCTAssertTrue(row.isHittable,app.debugDescription)
            row.tap()
            wait("Exact table scope for "+name) { cell()?["range"] as? [Int] == range }
            XCTAssertEqual(cell()?["row"] as? Int,1)
            XCTAssertEqual(cell()?["col"] as? Int,1)
        }
        select("select-row",[1,0,1,6])
        select("select-column",[0,1,3,1])
        select("select-table",[0,0,3,6])
        shot("table-01-whole-scope-from-second-row")
        let edit = app.buttons["fei.table.quick.edit-cell"]
        XCTAssertTrue(edit.isHittable,app.debugDescription)
        edit.tap()
        wait("Returns to in-cell input") { !controls.exists && self.app.keyboards.firstMatch.exists }
        app.typeText("M3")
        wait("Input belongs to the originating cell") { (cell()?["text"] as? String)?.contains("M3") == true }
        let edited = try XCTUnwrap(cell()?["text"] as? String)
        XCTAssertEqual(edited.replacingOccurrences(of: composition,with: "").replacingOccurrences(of: "M3",with: ""),"R2C2")
        shot("table-02-resumed-cell")
        XCTAssertTrue(entry.isHittable)
        entry.tap()
        let insert = app.buttons["fei.table.quick.row-after"]
        XCTAssertTrue(insert.isHittable,app.debugDescription)
        print("TABLE_BEFORE_INSERT",cell() ?? [:])
        insert.tap()
        print("TABLE_AFTER_INSERT",cell() ?? [:])
        wait("Insert preserves original cell while adding one row") { cell()?["shape"] as? [Int] == [5,7] && cell()?["row"] as? Int == 1 && cell()?["col"] as? Int == 1 }
        app.buttons["fei.table.done"].tap()
        wait("Native panel closed") { !controls.exists }

        let wide = rect(table())
        let y = min(wide.midY,surface.frame.maxY-50)
        let right = min(wide.maxX-25,surface.frame.maxX-25)
        let left = wide.minX+25
        point(right,y).press(forDuration: 0.06,thenDragTo: point(left+35,y),withVelocity: .fast,thenHoldForDuration: 0)
        wait("Table scrolls horizontally and stays in this document") { (table()?["x"] as? CGFloat ?? 0) < -25 && self.more.isHittable }
        shot("table-03-horizontal-scroll")
        let page = probe()["page"] as? [Double]
        // The full table may extend past the editor after scrolling horizontally.
        let visible = rect(table()).intersection(surface.frame)
        XCTAssertGreaterThan(visible.height, 20)
        let startY = min(surface.frame.maxY - 16, visible.maxY - 8)
        let endY = max(surface.frame.minY + 16, startY - 180)
        point(visible.midX,startY).press(forDuration:0.06,thenDragTo:point(visible.midX,endY),
            withVelocity:.fast,thenHoldForDuration:0)
        wait("An upward drag scrolls the whole document") { self.probe()["page"] as? [Double] != page }
        shot("table-04-document-scroll")
        reopen(title)
        wait("Cell text persists through restart") {
            let body = self.probe()["qa_body"] as? String ?? ""
            return body.contains(edited) && body.components(separatedBy: composition).count == 2
        }
        shot("table-05-reopened")
    }
}

extension RoadmapM3UITests {
    private func undoDirectChange() {
        let undo = app.buttons["fei.edit.undo"].firstMatch
        XCTAssertTrue(undo.waitForExistence(timeout:5) && undo.isHittable, app.debugDescription)
        undo.tap()
    }

    private func drag(_ from: CGPoint, _ to: CGPoint) {
        point(from.x,from.y).press(forDuration:0.06,thenDragTo:point(to.x,to.y),
            withVelocity:.slow,thenHoldForDuration:0.12)
    }

    func testBuild7DirectTableHandles() throws {
        continueAfterFailure = false
        let title = "Direct rails " + UUID().uuidString.prefix(6)
        let width = pad ? 280 : 112
        let widths = Array(repeating:width,count:4)
        let columns = String(repeating:"<col width=\"\(width)\"/>",count:4)
        let rows = (0..<3).map { r in "<tr>" + (0..<4).map { "<td><p>R\(r)C\($0)</p></td>" }.joined() + "</tr>" }.joined()
        let trailing = (0..<40).map { "<p>Below \($0)</p>" }.joined()
        let fixture = try launch(title,"<p>Above table</p><table><colgroup>\(columns)</colgroup><tbody>\(rows)</tbody></table>\(trailing)")
        defer { try? FileManager.default.removeItem(at:fixture) }
        app.switchToReadingMode()
        func controls() -> [[String:Any]] { probe()["tableControls"] as? [[String:Any]] ?? [] }
        func get(_ name: String, line: UInt = #line) throws -> CGRect {
            let data = try XCTUnwrap(controls().first { $0["part"] as? String == name },"Missing \(name): \(controls())",line:line)
            return rect(data)
        }
        func hit(_ name: String) throws {
            let b = try get(name)
            point(b.midX,b.midY).tap()
        }
        func cell() -> [String:Any] { probe()["cell"] as? [String:Any] ?? [:] }
        func table() -> CGRect { rect((probe()["tables"] as? [[String:Any]])?.first) }
        wait("Read mode displayed actual table") { table().height > 60 }
        XCTAssertTrue(controls().isEmpty)
        app.switchToEditingMode()
        point(table().minX+61,table().minY+table().height*0.24).tap()
        let welcome = app.buttons.matching(NSPredicate(format:"label IN {'Continue','继续'}")).firstMatch
        if welcome.isHittable { welcome.tap() }
        wait("Tapping cell opens input at first word, active rails exist") {
            cell()["text"] as? String == "R0C0" && !controls().isEmpty
        }
        shot("direct-table-01-cell-keyboard-and-rails")
        try hit("Bar(false, 0)")
        wait("Row rail selects exactly one row") { cell()["range"] as? [Int] == [0,0,0,3] }
        wait("Row controls have room after leaving text input") { self.app.keyboards.count == 0 }
        shot("direct-table-01b-nearby-row-controls")
        try hit("Insert(false)")
        wait("Adjacent plus inserts a fourth row") { cell()["shape"] as? [Int] == [4,4] }
        undoDirectChange()
        wait("Undo restores original row count") { cell()["shape"] as? [Int] == [3,4] }
        try hit("Bar(false, 1)")
        try hit("Delete(false)")
        wait("Adjacent row delete removes one row") { cell()["shape"] as? [Int] == [2,4] }
        undoDirectChange()
        wait("Row undo restores all rows") { cell()["shape"] as? [Int] == [3,4] }
        try hit("Bar(true, 0)")
        wait("Column rail selects exactly one column") { cell()["range"] as? [Int] == [0,0,2,0] }
        try hit("Insert(true)")
        wait("Near-table control inserts a column") { cell()["shape"] as? [Int] == [3,5] }
        undoDirectChange()
        wait("Column insert undo") { cell()["shape"] as? [Int] == [3,4] }
        try hit("Bar(true, 1)")
        try hit("Delete(true)")
        wait("Column removed") { cell()["shape"] as? [Int] == [3,3] }
        undoDirectChange()
        wait("Column delete undo") { cell()["shape"] as? [Int] == [3,4] }
        let grip = try get("Width(0)")
        let start = CGPoint(x:grip.midX,y:grip.midY)
        drag(start,CGPoint(x:start.x+42,y:start.y+3))
        wait("Dragging grip changes first width, preserving other columns") {
            let changed = cell()["widths"] as? [Int] ?? []
            return changed.count == 4 && changed[0] > width+20 && Array(changed.dropFirst()) == Array(widths.dropFirst())
        }
        shot("direct-table-02-column-resized")
        undoDirectChange()
        wait("Single Undo restores column width") { cell()["widths"] as? [Int] == widths }
        let rail0 = try get("Bar(false, 0)")
        let rail1 = try get("Bar(false, 1)")
        drag(CGPoint(x:rail0.midX,y:rail0.midY),CGPoint(x:rail1.midX,y:rail1.midY))
        wait("A targeted rail drag selects two adjacent rows") { cell()["range"] as? [Int] == [0,0,1,3] }
        let last = try get("Bar(false, 2)")
        drag(CGPoint(x:rail0.midX,y:rail0.midY),CGPoint(x:last.midX,y:last.maxY-2))
        wait("Moving the pair keeps both adjacent rows selected at their new positions") {
            cell()["range"] as? [Int] == [1,0,2,3] && cell()["text"] as? String == "R0C0"
        }
        undoDirectChange()
        wait("Undo restores both rows and their original location") { cell()["range"] as? [Int] == [0,0,1,3] }
        try hit("Whole")
        wait("Corner selects the entire table") { cell()["range"] as? [Int] == [0,0,2,3] }
        let firstCol = try get("Bar(true, 0)")
        let firstRow = try get("Bar(false, 0)")
        point(firstCol.minX+36,firstRow.midY).tap()
        wait("Tapping the original grid cell returns the keyboard and its text") {
            let active = cell()
            return active["text"] as? String == "R0C0" && active["range"] is NSNull && self.app.keyboards.count == 1
        }
        app.typeText("Q")
        wait("The character was written to the same original cell") {
            let active = cell()
            return active["row"] as? Int == 0 && active["col"] as? Int == 0 && (active["text"] as? String)?.contains("Q") == true
        }
        undoDirectChange()
        wait("Undo only that typed character") { cell()["text"] as? String == "R0C0" }
        try hit("Whole")
        wait("Exiting text input for whole-table selection dismisses the keyboard again") {
            cell()["range"] as? [Int] == [0,0,2,3] && self.app.keyboards.count == 0
        }
        let body = table()
        let pan = CGPoint(x:body.midX+65,y:body.minY+body.height*0.60)
        drag(pan,CGPoint(x:pan.x-85,y:pan.y))
        wait("Horizontal body drag scrolls the wide table and leaves widths unchanged") {
            let tableInfo = (self.probe()["tables"] as? [[String:Any]])?.first
            return (tableInfo?["x"] as? CGFloat ?? 0) < -10 && cell()["widths"] as? [Int] == widths
        }
        let scroll = CGPoint(x:body.minX+135,y:body.minY+body.height*0.76)
        drag(scroll,CGPoint(x:scroll.x,y:scroll.y-112))
        wait("A body drag scrolls the document") { table().minY < body.minY-25 }
        shot("direct-table-03-body-scroll")
    }

    func testBuild7FourImageCornersAndReadOnly() throws {
        continueAfterFailure = false
        let title = "Direct image " + UUID().uuidString.prefix(6)
        let fixture = try launch(title,#"<p>Before</p><img path="@image.png@" /><p>After</p>"#,image:true)
        defer { try? FileManager.default.removeItem(at:fixture) }
        func image() -> [String:Any]? { (probe()["images"] as? [[String:Any]])?.first }
        wait("Image visible") { self.localRect(image()).width > 200 }
        app.switchToEditingMode()
        for corner in 0..<4 {
            var b = rect(image())
            if image()?["selected"] as? Bool != true { point(b.midX,b.midY).tap() }
            wait("Image selected") { image()?["selected"] as? Bool == true }
            b = rect(image())
            let top = corner < 2
            let grip = CGPoint(x:corner % 2 == 0 ? b.minX+2:b.maxX-2,y:top ? b.minY+2:b.maxY-2)
            drag(grip,CGPoint(x:grip.x,y:grip.y+(top ? 24:-24)))
            wait("Corner \(corner) accepts vertical drag") {
                let current = image()
                return (current?["width"] as? CGFloat ?? 0) > 50 && self.localRect(current).width < b.width-20
            }
            XCTAssertEqual(rect(image()).width/rect(image()).height,b.width/b.height,accuracy:0.04)
            if corner == 0 { shot("direct-image-01-vertical-corner") }
            undoDirectChange()
            wait("One undo restores natural dimensions") { image()?["width"] is NSNull && abs(self.rect(image()).width-b.width) < 1.5 }
        }
        app.switchToReadingMode()
        let b = rect(image())
        drag(CGPoint(x:b.minX+2,y:b.minY+2),CGPoint(x:b.minX+32,y:b.minY+28))
        XCTAssertTrue(image()?["width"] is NSNull)
        shot("direct-image-02-read-only")
    }

    func testBuild7FourAttachmentCorners() throws {
        continueAfterFailure = false
        app.launchEnvironment["FEI_QA_WINDOW_CONTINUITY"] = "1"
        let title = "Direct PDF " + UUID().uuidString.prefix(6)
        let fixture = try launch(title,#"<p>Before PDF</p><figure view-type="Preview"><source path="@two-pages.pdf@" name="two-pages.pdf"/></figure><p>After PDF</p>"#,pdf:true)
        defer { try? FileManager.default.removeItem(at:fixture) }
        func file() -> [String:Any]? { (probe()["files"] as? [[String:Any]])?.first }
        app.switchToEditingMode()
        wait("Real PDF thumbnail and preview frame loaded") { self.localRect(file()).width > 180 }
        for corner in 0..<4 {
            var b = rect(file())
            if file()?["selected"] as? Bool != true { point(b.midX,b.midY).tap() }
            wait("Inline PDF selected") { file()?["selected"] as? Bool == true }
            XCTAssertFalse(app.keyboards.count > 0,"An atomic attachment does not require a software keyboard")
            let original = try XCTUnwrap(file())
            let id = try XCTUnwrap(original["id"] as? UInt64)
            let initialY = localRect(original).minY
            b = rect(original)
            let left = corner % 2 == 0, top = corner < 2
            let grip = CGPoint(x:left ? b.minX+2:b.maxX-2,y:top ? b.minY+2:b.maxY-2)
            drag(grip,CGPoint(x:grip.x+(left ? 30:-30),y:grip.y+(top ? 24:-24)))
            wait("PDF corner \(corner) updates the same preview width and height") {
                let current = file()
                return current?["id"] as? UInt64 == id && (current?["width"] as? Int ?? 0) > 0 && (current?["height"] as? Int ?? 0) > 0
                    && self.localRect(current).width < b.width-20 && self.localRect(current).height < b.height-10
            }
            if corner == 3 { shot("direct-file-01-inline-corners") }
            undoDirectChange()
            wait("One undo restores PDF layout without losing the original four corners") {
                let current = file()
                return current?["id"] as? UInt64 == id && current?["width"] is NSNull && current?["height"] is NSNull
                    && abs(self.localRect(current).minY-initialY) < 10
            }
        }
        let mode = app.buttons["fei.note-mode"].firstMatch
        XCTAssertTrue(mode.isHittable)
        mode.tap()
        wait("Tapping note mode switches the document to read-only") {
            let raw = self.surface.value as? String ?? "{}"
            let state = (try? JSONSerialization.jsonObject(with: Data(raw.utf8))) as? [String:Any]
            return state?["editing"] as? Bool == false
        }
        let readonly = rect(file())
        drag(CGPoint(x:readonly.minX+2,y:readonly.minY+2),CGPoint(x:readonly.minX+31,y:readonly.minY+22))
        XCTAssertTrue(file()?["height"] is NSNull && file()?["width"] is NSNull)
    }
}

extension RoadmapM3UITests {
    private func exercisePreview(_ sample: String, audio: Bool) throws {
        continueAfterFailure = false
        let title = "Direct " + sample + String(UUID().uuidString.prefix(5))
        let body = "<p>Recording</p><figure view-type=\"Preview\"><source path=\"@\(sample)@\" name=\"\(sample)\"/></figure><p>Next</p>"
        let fixture = try launch(title,body,sample:sample)
        defer { try? FileManager.default.removeItem(at:fixture) }
        func file() -> [String:Any]? { (probe()["files"] as? [[String:Any]])?.first }
        app.switchToEditingMode()
        wait("Playable preview rendered") {
            let current = file()
            return self.localRect(current).width > 200 && current?["audio"] as? Bool == audio
        }
        var b = rect(file())
        point(b.midX,b.minY+12).tap()
        wait("Selected the card without pressing play") { file()?["selected"] as? Bool == true }
        XCTAssertFalse(app.keyboards.count > 0,"The preview corners must remain reachable")
        shot(audio ? "direct-audio-01-selected":"direct-video-01-selected")
        let original = try XCTUnwrap(file())
        let id = try XCTUnwrap(original["id"] as? UInt64)
        let initialY = localRect(original).minY
        b = rect(original)
        let p = CGPoint(x:b.minX+2,y:b.maxY-2)
        drag(p,CGPoint(x:p.x+34,y:p.y-23))
        wait("Playback preview resizes in place") {
            let current = file()
            return current?["id"] as? UInt64 == id && (current?["width"] as? Int ?? 0) > 0 && self.localRect(current).width < b.width-20
                && (audio ? current?["height"] is NSNull : (current?["height"] as? Int ?? 0) > 0 && self.localRect(current).height < b.height-10)
        }
        if audio { XCTAssertEqual(rect(file()).height,b.height,accuracy:1) }
        shot(audio ? "direct-audio-width-only":"direct-video-two-axes")
        undoDirectChange()
        wait("Restore playable preview and viewport") {
            let current = file()
            return current?["id"] as? UInt64 == id && current?["width"] is NSNull && abs(self.localRect(current).minY-initialY) < 10
        }
    }

    func testBuild7AudioFixedHeight() throws { try exercisePreview("audio-15s.wav",audio:true) }
    func testBuild7VideoResizesOnTwoAxes() throws { try exercisePreview("video-15s.mp4",audio:false) }
}
