// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.

import Foundation
import os
#if os(iOS)
import UIKit
private typealias ActivityWindow = UIWindow
#else
import AppKit
private typealias ActivityWindow = NSWindow
#endif

private final class HandoffPayload: NSObject, NSUserActivityDelegate {
    private let lock = NSLock()
    private var value: String
    static let key = "feiDocument"

    init(_ value: String) { self.value = value }

    func replace(with value: String) -> Bool {
        lock.withLock {
            guard self.value != value else { return false }
            self.value = value
            return true
        }
    }

    func userActivityWillSave(_ activity: NSUserActivity) {
        let value = lock.withLock { self.value }
        activity.addUserInfoEntries(from: [Self.key: value])
    }
}

@MainActor
enum FeiDocumentHandoff {
    static let activityType = "app.feinotes.handoff.document"
    private static let log = Logger(subsystem: "app.feinotes.handoff", category: "transport")
    private static var activity: NSUserActivity?
    private static var payload: HandoffPayload?
    private static weak var activityWindow: ActivityWindow?

    #if os(iOS)
    private static weak var sceneWindow: UIWindow?
    private static var waitingForWindow = false

    static func setSceneWindow(_ window: UIWindow?) {
        sceneWindow = window
        log.notice("Handoff scene window active: \(window != nil)")
        if window == nil { publish(nil) }
    }

    static func report(_ status: String) {
        log.notice("Handoff publishing: \(status, privacy: .public)")
    }

    static func continueActivity(_ activity: NSUserActivity) -> Bool {
        guard activity.activityType == activityType else { return false }
        if let payload = activity.userInfo?[HandoffPayload.key] as? String, payload.utf8.count <= 3000 {
            log.notice("Received a document activity from Handoff")
            payload.withCString { fei_handoff_receive($0) }
        } else {
            log.error("Received a document activity without a usable payload")
        }
        return true
    }
    #endif

    static func documentOpened() {
        log.notice("Opened the requested Handoff document")
    }

    static func event(_ event: String, detail: String) {
        log.notice("Handoff \(event, privacy: .public): \(detail, privacy: .public)")
    }

    static func publish(_ candidate: String?) {
        #if os(iOS)
        let window = sceneWindow
        let waiting = candidate != nil && window == nil
        if waiting && !waitingForWindow { log.notice("Handoff is waiting for the active scene window") }
        waitingForWindow = waiting
        #else
        let app = NSApplication.shared
        let window = app.isActive ? app.mainWindow ?? app.keyWindow : nil
        #endif
        guard let value = candidate, let window else {
            withdraw()
            return
        }
        if let activity, let payload, activityWindow === window {
            if payload.replace(with: value) {
                payload.userActivityWillSave(activity)
                activity.needsSave = true
            }
            return
        }
        withdraw()
        let payload = HandoffPayload(value)
        let activity = NSUserActivity(activityType: activityType)
        activity.title = Bundle.main.object(forInfoDictionaryKey: "CFBundleDisplayName") as? String ?? "Fei Notes"
        activity.isEligibleForHandoff = true
        activity.isEligibleForSearch = false
        activity.isEligibleForPublicIndexing = false
        activity.requiredUserInfoKeys = [HandoffPayload.key]
        activity.delegate = payload
        payload.userActivityWillSave(activity)
        self.payload = payload
        self.activity = activity
        activityWindow = window
        window.userActivity = activity
        activity.needsSave = true
        activity.becomeCurrent()
        log.notice("Registered the current document activity with Handoff")
    }

    private static func withdraw() {
        guard let activity else { return }
        if activityWindow?.userActivity === activity { activityWindow?.userActivity = nil }
        activity.invalidate()
        self.activity = nil
        payload = nil
        activityWindow = nil
        log.info("Invalidated the document activity")
    }
}

#if os(iOS)
@_cdecl("fei_handoff_status")
public func fei_handoff_status(_ status: UnsafePointer<CChar>) {
    guard let value = String(validatingCString: status) else { return }
    MainActor.assumeIsolated { FeiDocumentHandoff.report(value) }
}
#endif

@_cdecl("fei_handoff_document_opened")
public func fei_handoff_document_opened() {
    MainActor.assumeIsolated { FeiDocumentHandoff.documentOpened() }
}

@_cdecl("fei_handoff_event")
public func fei_handoff_event(_ event: UnsafePointer<CChar>, _ detail: UnsafePointer<CChar>) {
    guard let name = String(validatingCString: event),let value = String(validatingCString: detail) else { return }
    MainActor.assumeIsolated { FeiDocumentHandoff.event(name, detail: value) }
}

@_cdecl("fei_handoff_publish")
public func fei_handoff_publish(_ payload: UnsafePointer<CChar>?) {
    let value = payload.flatMap { String(validatingCString: $0) }
    MainActor.assumeIsolated { FeiDocumentHandoff.publish(value) }
}
