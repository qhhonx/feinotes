import XCTest

final class SyncDiagnosticsUITests: XCTestCase {
    func testSettingsPreviewAndSaveLocalReport() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchEnvironment["FEI_NOTES_MODE"] = "local"
        app.launchArguments += ["-AppleLanguages", "(en)"]
        XCUIDevice.shared.orientation = UIDevice.current.userInterfaceIdiom == .pad ? .landscapeLeft : .portrait
        app.launch()

        let gear = app.buttons["fei.settings"].firstMatch
        XCTAssertTrue(gear.waitForExistence(timeout: 20))
        gear.tap()
        let cloud = app.cells["fei.setting.page:Cloud"]
        XCTAssertTrue(cloud.waitForExistence(timeout: 8))
        cloud.tap()
        let export = app.cells["fei.setting.sync-diagnostics"]
        XCTAssertTrue(export.waitForExistence(timeout: 8))
        if !export.isHittable { app.tables["fei.settings.list"].swipeUp() }
        export.tap()

        let text = app.textViews["fei.sync-diagnostics.text"]
        XCTAssertTrue(text.waitForExistence(timeout: 8),app.debugDescription)
        let first = try report(text)
        XCTAssertEqual(first["scope"] as? String,"personal")
        XCTAssertTrue(first["status"] is NSNull)
        XCTAssertTrue((first["recent_sync_events"] as? [Any])?.isEmpty == true)
        let platform = try XCTUnwrap(first["platform"] as? [String:Any])
        XCTAssertEqual(platform["device_family"] as? String,UIDevice.current.userInterfaceIdiom == .pad ? "ipad" : "iphone")
        XCTAssertNotNil(platform["system_version"] as? String)
        let filename = "FeiNotes-Sync-Diagnostics-" + (try XCTUnwrap(first["report_id"] as? String)) + ".txt"
        let preview = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        preview.name = "diagnostics-preview"; preview.lifetime = .keepAlways; add(preview)

        app.buttons["fei.sync-diagnostics.share"].tap()
        app.openDocumentExportInFiles()
        let save = app.buttons["DOCPicker.actionButton"]
        XCTAssertTrue(save.waitForExistence(timeout: 12),app.debugDescription)
        XCTAssertTrue(save.isEnabled,app.debugDescription)
        save.tap()
        print("FEI_DIAGNOSTICS_SAVED=\(filename)")

        let share = app.buttons["fei.sync-diagnostics.share"]
        let available = XCTNSPredicateExpectation(predicate: NSPredicate(format: "hittable == true"),object: share)
        XCTAssertEqual(XCTWaiter.wait(for: [available],timeout: 16),.completed,app.debugDescription)
        XCTAssertEqual(try report(text)["report_id"] as? String,first["report_id"] as? String)
        app.buttons["fei.sync-diagnostics.done"].tap()
        XCTAssertTrue(export.waitForExistence(timeout: 8))
        export.tap()
        XCTAssertTrue(text.waitForExistence(timeout: 8))
        XCTAssertNotEqual(try report(text)["report_id"] as? String,first["report_id"] as? String)
        app.buttons["fei.sync-diagnostics.done"].tap()

        let files = XCUIApplication(bundleIdentifier: "com.apple.DocumentsApp")
        files.launch()
        let recents = files.descendants(matching: .any).matching(NSPredicate(format: "label IN %@", ["Recents","最近项目","最近使用"])).firstMatch
        if recents.waitForExistence(timeout: 4),recents.isHittable { recents.tap() }
        let basename = String(filename.dropLast(4))
        let saved = files.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@",basename)).firstMatch
        XCTAssertTrue(saved.waitForExistence(timeout: 15),files.debugDescription)
        saved.tap()
        let content = files.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@ OR value CONTAINS %@", "schema_version","schema_version")).firstMatch
        XCTAssertTrue(content.waitForExistence(timeout: 12),files.debugDescription)
        let reopened = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        reopened.name = "diagnostics-reopened-in-files"; reopened.lifetime = .keepAlways; add(reopened)
    }

    func testIssuesSubpageReturnsToICloudAndExports() throws {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchEnvironment["FEI_NOTES_MODE"] = "cloud"
        app.launchEnvironment["FEI_NOTES_CLOUD_CHANNEL"] = "44ecb219-6dec-4b51-ae62-bcd575b86813"
        app.launchEnvironment["FEI_QA_SYNC_BADGE"] = "1"
        app.launchEnvironment["FEI_QA_OFFLINE_INVITATION"] = "1"
        app.launchArguments += ["-AppleLanguages", "(en)"]
        XCUIDevice.shared.orientation = UIDevice.current.userInterfaceIdiom == .pad ? .landscapeLeft : .portrait
        app.launchEnvironment["FEI_QA_DIAGNOSTICS_STALL"] = "1"
        app.launch()
        let initialGear = app.buttons["fei.settings"].firstMatch
        XCTAssertTrue(initialGear.waitForExistence(timeout: 20))
        initialGear.tap()
        let initialCloud = app.cells["fei.setting.page:Cloud"]
        XCTAssertTrue(initialCloud.waitForExistence(timeout: 8))
        initialCloud.tap()
        XCTAssertTrue(app.cells["fei.setting.sync-issues"].waitForExistence(timeout: 8))
        app.terminate()
        app.launchEnvironment.removeValue(forKey: "FEI_QA_DIAGNOSTICS_STALL")
        app.launch()

        let gear = app.buttons["fei.settings"].firstMatch
        XCTAssertTrue(gear.waitForExistence(timeout: 20))
        gear.tap()
        let cloud = app.cells["fei.setting.page:Cloud"]
        XCTAssertTrue(cloud.waitForExistence(timeout: 8))
        cloud.tap()
        let entry = app.cells["fei.setting.sync-issues"]
        let table = app.tables["fei.settings.list"]
        XCTAssertTrue(entry.waitForExistence(timeout: 8),app.debugDescription)
        for _ in 0..<3 where !entry.isHittable { table.swipeUp() }
        XCTAssertTrue(entry.isHittable)
        XCTAssertFalse(table.staticTexts["QA Sync Recovery DIAG_TITLE_PRIVATE"].exists)
        capture("sync-issues-overview")
        entry.tap()

        let subpage = app.navigationBars["Items That Couldn’t Sync"]
        XCTAssertTrue(subpage.waitForExistence(timeout: 8),app.debugDescription)
        let doc = table.cells.containing(.staticText,identifier: "QA Sync Recovery DIAG_TITLE_PRIVATE").firstMatch
        XCTAssertTrue(doc.waitForExistence(timeout: 8),app.debugDescription)
        let export = table.cells["fei.setting.sync-diagnostics"]
        XCTAssertFalse(export.exists)
        capture("sync-issues-subpage")
        subpage.buttons.firstMatch.tap()

        XCTAssertTrue(app.navigationBars["iCloud"].waitForExistence(timeout: 8))
        XCTAssertTrue(entry.waitForExistence(timeout: 8))
        XCTAssertTrue(export.waitForExistence(timeout: 8))
        for _ in 0..<3 where !export.isHittable { table.swipeUp() }
        XCTAssertTrue(export.isHittable)
        let disable = table.cells["fei.setting.cloud-disable"]
        XCTAssertTrue(disable.exists)
        XCTAssertTrue(export.staticTexts["iCloud Sync Diagnostics"].exists)
        XCTAssertLessThan(export.frame.minY,disable.frame.minY)
        XCTAssertEqual(table.cells.matching(identifier: "fei.setting.sync-diagnostics").count,1)
        capture("sync-diagnostics-before-turn-off")
        export.tap()
        let text = app.textViews["fei.sync-diagnostics.text"]
        XCTAssertTrue(text.waitForExistence(timeout: 8),app.debugDescription)
        let snapshot = try report(text)
        XCTAssertEqual(snapshot["schema_version"] as? Int,3)
        XCTAssertEqual(snapshot["scope"] as? String,"personal")
        let launch = try XCTUnwrap(snapshot["current_app_started_at_unix_millis"] as? Int64)
        let events = try XCTUnwrap(snapshot["recent_sync_events"] as? [[String:Any]])
        let previous = try XCTUnwrap(events.first { ($0["app_started_at_unix_millis"] as? Int64 ?? launch) < launch
            && ($0["failure"] as? String) == "timeout" })
        XCTAssertEqual(previous["phase"] as? String,"downloading")
        XCTAssertEqual(previous["failed_exchange_step"] as? String,"downloading")
        XCTAssertTrue(events.contains { ($0["app_started_at_unix_millis"] as? Int64) == launch })
        let archive = XCTAttachment(string: try XCTUnwrap(text.value as? String))
        archive.name = "diagnostics-restarted-report"
        archive.lifetime = .keepAlways
        add(archive)
        let status = try XCTUnwrap(snapshot["status"] as? [String:Any])
        XCTAssertEqual(status["pending_uploads"] as? Int,2)
        XCTAssertEqual(status["pending_apply"] as? Int,23)
        let recoveries = try XCTUnwrap(snapshot["recoveries"] as? [String:Any])
        XCTAssertEqual(recoveries["total"] as? Int,1)
        XCTAssertTrue(recoveries["focused_reference"] is NSNull)
        let cases = try XCTUnwrap(recoveries["cases"] as? [[String:Any]])
        let recovery = try XCTUnwrap(cases.first)
        XCTAssertEqual(recovery["reason"] as? String,"overlapping_table_cell_ids")
        XCTAssertEqual(recovery["pending_uploads"] as? Int,2)
        XCTAssertEqual(recovery["pending_apply"] as? Int,23)
        let reference = try XCTUnwrap(recovery["reference"] as? String)
        XCTAssertNotNil(UUID(uuidString: reference))
        capture("sync-diagnostics-overview-report")
        app.buttons["fei.sync-diagnostics.share"].tap()
        app.openDocumentExportInFiles()
        let save = app.buttons["DOCPicker.actionButton"]
        XCTAssertTrue(save.waitForExistence(timeout: 16),app.debugDescription)
        XCTAssertTrue(save.isEnabled,app.debugDescription)
        save.tap()
        let share = app.buttons["fei.sync-diagnostics.share"]
        let returned = XCTNSPredicateExpectation(predicate: NSPredicate(format: "hittable == true"),object: share)
        XCTAssertEqual(XCTWaiter.wait(for: [returned],timeout: 25),.completed,app.debugDescription)
        XCTAssertEqual(try report(text)["report_id"] as? String,snapshot["report_id"] as? String)
        app.buttons["fei.sync-diagnostics.done"].tap()
        XCTAssertTrue(export.waitForExistence(timeout: 8))
    }

    private func capture(_ name: String) {
        let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    private func report(_ view: XCUIElement) throws -> [String:Any] {
        let text = try XCTUnwrap(view.value as? String)
        return try XCTUnwrap(JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String:Any])
    }
}
