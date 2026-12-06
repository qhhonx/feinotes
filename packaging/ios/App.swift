import UIKit
import UIKit.UIGestureRecognizerSubclass
import CloudKit
import GameController
import Metal
import os

@main
final class AppDelegate: UIResponder, UIApplicationDelegate {
    func application(_ application: UIApplication,didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?) -> Bool { FeiReminderNotifications.shared.start(); return true }
    func application(_ application: UIApplication, didReceiveRemoteNotification userInfo: [AnyHashable:Any],
                     fetchCompletionHandler completion: @escaping (UIBackgroundFetchResult)->Void) {
        FeiReplyDelivery.shared.receivedPush(userInfo,completion:completion)
    }
    override func buildMenu(with builder: UIMenuBuilder) {
        super.buildMenu(with: builder)
        guard builder.system == .main else { return }
        let command = UIKeyCommand(title: NSLocalizedString("Find", comment: ""),
                                   action: #selector(findFromApplication(_:)), input: "f", modifierFlags: .command)
        command.wantsPriorityOverSystemBehavior = true
        builder.insertChild(UIMenu(options: .displayInline, children: [command]), atStartOfMenu: .root)
    }
    private var documentForFind: FeiNavigationCoordinator? {
        guard let host = EditorHost.active, host.navigationController?.viewIfLoaded?.window?.isKeyWindow == true,
              host.navigationController?.topViewController?.presentedViewController == nil,
              host.editorHasMarkedText == false, let navigation = host.navigationCoordinator, navigation.canNavigateDocument else { return nil }
        return navigation
    }
    override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
        if action == #selector(findFromApplication(_:)) { return documentForFind != nil }
        return super.canPerformAction(action, withSender: sender)
    }
    @objc private func findFromApplication(_ sender: Any?) { documentForFind?.openDocumentNavigation("find") }
    func applicationWillTerminate(_ application: UIApplication) { EditorHost.active?.stopForTermination() }
    func application(
        _ application: UIApplication,
        configurationForConnecting session: UISceneSession,
        options: UIScene.ConnectionOptions
    ) -> UISceneConfiguration {
        let config = UISceneConfiguration(name: nil, sessionRole: session.role)
        config.delegateClass = EditorScene.self
        return config
    }
}

// The UIKit text-input proxy has its own temporary history. For a focused
// document, send hardware undo/redo to the same history as the toolbar.
private class FeiDocumentWindow: UIWindow {
    private var boardContact: (UITouch, UIView, UInt8)?

    private var boardFingers: (first: UITouch, second: UITouch, center: CGPoint, distance: CGFloat)?
    private var waitingForBoardLift = false

    private func updateBoardGesture(_ event: UIEvent) {
        guard event.type == .touches else { return }
        let fingers = (event.allTouches ?? []).filter { $0.type == .direct && $0.phase != .ended && $0.phase != .cancelled }
        if waitingForBoardLift && fingers.isEmpty {
            _ = fei_ios_board_two_fingers(2,0,0,0,0,1)
            waitingForBoardLift = false
            boardFingers = nil
            return
        }
        guard let canvas = EditorHost.active?.boardGestureCanvas, fingers.count == 2 else {
            boardFingers = nil
            return
        }
        let pair = Array(fingers)
        guard pair.allSatisfy({ $0.view === canvas || $0.view?.isDescendant(of:canvas) == true }) else { return }
        let a = pair[0].location(in:canvas), b = pair[1].location(in:canvas)
        let center = CGPoint(x:(a.x+b.x)/2,y:(a.y+b.y)/2)
        let distance = max(1,hypot(a.x-b.x,a.y-b.y))
        if let prev = boardFingers, fingers.contains(prev.first), fingers.contains(prev.second) {
            _ = fei_ios_board_two_fingers(1,Float(prev.center.x),Float(prev.center.y),Float(center.x),Float(center.y),Float(distance/prev.distance))
        } else {
            guard !waitingForBoardLift, fei_ios_board_two_fingers(0,0,0,0,0,1) else { return }
            waitingForBoardLift = true
        }
        boardFingers = (pair[0],pair[1],center,distance)
    }

    var boardPointerPressed: Bool { boardContact != nil }

    private func forwardBoardPointer(_ event: UIEvent) -> Bool {
        guard event.type == .touches, let touches = event.allTouches, touches.count == 1,
              let touch = touches.first, touch.type == .indirectPointer else { return false }
        if touch.phase == .began {
            guard let canvas = EditorHost.active?.boardInputCanvas, let target = touch.view,
                  target === canvas || target.isDescendant(of: canvas) else { return false }
            let mask = event.buttonMask
            let button: UInt8 = mask.contains(.secondary) || event.modifierFlags.contains(.control) ? 2
                : mask.contains(UIEvent.ButtonMask(rawValue:4)) ? 4 : 1
            boardContact = (touch, canvas, button)
        }
        guard let (contact, canvas, button) = boardContact, contact === touch else { return false }
        let phase: UInt8
        switch touch.phase {
        case .began: phase = 0
        case .moved: phase = 1
        case .ended, .cancelled: phase = 2; boardContact = nil
        default: return true
        }
        let point = touch.location(in:canvas)
        let delivered = fei_ios_board_pointer(phase,button,Float(point.x),Float(point.y),UInt32(touch.tapCount),UInt32(event.modifierFlags.rawValue))
        if phase == 0 && !delivered { boardContact = nil }
        return delivered
    }

    // UIKit also resolves edit-menu shortcuts through the responder chain on iPad.
    private lazy var boardHistoryCommands: [UIKeyCommand] = [
        ("z", UIKeyModifierFlags.command), ("z", [.command, .shift]), ("y", .command)
    ].map { input, modifiers in
        let command = UIKeyCommand(input: input, modifierFlags: modifiers, action: #selector(boardHistory(_:)))
        command.wantsPriorityOverSystemBehavior = true
        return command
    }

    override var keyCommands: [UIKeyCommand]? {
        guard EditorHost.active?.boardInputCanvas != nil, fei_ios_board_has_key_focus() else { return super.keyCommands }
        return (super.keyCommands ?? []) + boardHistoryCommands
    }

    @objc private func boardHistory(_ sender: UIKeyCommand) {
        guard let key = sender.input, EditorHost.active?.boardInputCanvas != nil else { return }
        _ = fei_ios_board_key(key, UInt32(sender.modifierFlags.rawValue), true, false)
        _ = fei_ios_board_key(key, UInt32(sender.modifierFlags.rawValue), false, false)
    }

    private func forwardBoardKey(_ event: UIPressesEvent) -> Bool {
        guard EditorHost.active?.boardInputCanvas != nil else { return false }
        let changed = event.allPresses.filter { $0.phase != .stationary && $0.key != nil }
        let regular = changed.filter { !(0xe0...0xe7).contains($0.key!.keyCode.rawValue) }
        guard regular.count <= 1, let press = regular.first ?? changed.first, let key = press.key else { return false }
        let down = press.phase == .began || press.phase == .changed
        if (0xe0...0xe7).contains(key.keyCode.rawValue) {
            let modifier: UIKeyModifierFlags = [.control, .shift, .alternate, .command][key.keyCode.rawValue % 4]
            var flags = key.modifierFlags
            if down { flags.insert(modifier) } else { flags.remove(modifier) }
            return fei_ios_board_key("", UInt32(flags.rawValue), down, false)
        }
        let name: String
        switch key.keyCode {
        case .keyboardEscape: name = "escape"
        case .keyboardReturnOrEnter: name = "enter"
        case .keyboardDeleteOrBackspace: name = "backspace"
        case .keyboardDeleteForward: name = "delete"
        case .keyboardLeftArrow: name = "left"
        case .keyboardRightArrow: name = "right"
        case .keyboardUpArrow: name = "up"
        case .keyboardDownArrow: name = "down"
        case .keyboardSpacebar: name = "space"
        default:
            name = key.charactersIgnoringModifiers.lowercased()
            guard name.count == 1 else { return false }
        }
        return fei_ios_board_key(name,UInt32(key.modifierFlags.union(event.modifierFlags).rawValue),
                                 press.phase == .began || press.phase == .changed,press.phase == .changed)
    }

    override func sendEvent(_ event: UIEvent) {
        if forwardBoardPointer(event) { return }
        if let presses = event as? UIPressesEvent, forwardBoardKey(presses) { return }
        if let presses = event as? UIPressesEvent, let host = EditorHost.active,
           host.acceptsDocumentKeyCommands, !host.editorHasMarkedText,
           let press = presses.allPresses.first(where: { press in
               guard let key = press.key else { return false }
               let flags = key.modifierFlags.intersection([.command,.shift,.alternate,.control])
               return (key.keyCode == .keyboardZ && (flags == .command || flags == [.command,.shift]))
                   || (key.keyCode == .keyboardY && flags == .command)
           }), let key = press.key {
            if press.phase == .began {
                host.navigationCoordinator?.dispatchUndoNote(redo:key.keyCode == .keyboardY || key.modifierFlags.contains(.shift))
            }
            return
        }
        super.sendEvent(event)
        updateBoardGesture(event)
    }
}

#if FEI_MOBILE_QA
// Opt-in, passive observation of UIKit delivery. Never inserts text or dispatches a key.
private final class FeiKeyObservationWindow: FeiDocumentWindow {
    private final class Trace: UIView {
        var counts: [String:Int] = [:]
        override var accessibilityValue: String? {
            get {
                var snapshot = counts
                snapshot["documentKeysEligible"] = EditorHost.active?.acceptsDocumentKeyCommands == true ? 1 : 0
                snapshot["slashKeysEligible"] = EditorHost.active?.acceptsSlashKeys == true ? 1 : 0
                snapshot["markedText"] = EditorHost.active?.editorHasMarkedText == true ? 1 : 0
                snapshot["hasGCKeyboard"] = GCKeyboard.coalesced == nil ? 0 : 1
                return (try? JSONSerialization.data(withJSONObject:snapshot,options:[.sortedKeys]))
                    .flatMap { String(data:$0,encoding:.utf8) }
            }
            set {}
        }
    }
    private let trace = Trace(frame:CGRect(x:1,y:1,width:1,height:1))

    func installObservation() {
        trace.isAccessibilityElement = true
        trace.isUserInteractionEnabled = false
        trace.accessibilityIdentifier = "fei.qa.key-traffic"
        addSubview(trace)
    }
    private func record(_ label: String) {
        trace.counts[label, default:0] += 1
    }
    func command(_ usage: UInt32) { record("command-\(usage)") }
    override func sendEvent(_ event: UIEvent) {
        if let presses = event as? UIPressesEvent {
            for press in presses.allPresses where press.phase == .began {
                record("pressesBegan")
                if let key = press.key {
                    let usage = key.keyCode.rawValue
                    if [0x28,0x29,0x2A,0x4C,0x50,0x4F,0x51,0x52].contains(usage) {
                        record("usage-\(usage)")
                    }
                } else { record("noKey") }
            }
        } else if event.allTouches?.contains(where: { $0.phase == .began }) == true { record("touchesBegan") }
        super.sendEvent(event)
    }
}
#endif

final class EditorScene: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?

    func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions) {
        guard let scene = scene as? UIWindowScene else { return }
        #if FEI_MOBILE_QA
        let window: UIWindow = ProcessInfo.processInfo.environment["FEI_QA_KEY_DELIVERY"] == "1"
            ? FeiKeyObservationWindow(windowScene:scene) : FeiDocumentWindow(windowScene:scene)
        #else
        let window = FeiDocumentWindow(windowScene: scene)
        #endif
        let host = EditorHost()
        let usesPhoneNavigation = UIDevice.current.userInterfaceIdiom != .pad || feiIOSIsPhone()
        window.rootViewController = FeiPadWorkspaceController(host: host,usesPhoneNavigation: usesPhoneNavigation)
        self.window = window
        window.makeKeyAndVisible()
        #if FEI_MOBILE_QA
        (window as? FeiKeyObservationWindow)?.installObservation()
        if let value = ProcessInfo.processInfo.environment["FEI_MOBILE_QA_INVITATION_URL"],let url = URL(string: value) { EditorHost.receiveInvitation(url) }
        #endif
        if let url = options.urlContexts.first?.url { EditorHost.receiveInvitation(url) }
        if let metadata = options.cloudKitShareMetadata,let url = metadata.share.url { EditorHost.receiveInvitation(url) }
        for activity in options.userActivities { self.scene(scene, continue: activity) }
    }

    func scene(_ scene: UIScene,openURLContexts contexts: Set<UIOpenURLContext>) {
        if let url = contexts.first?.url { EditorHost.receiveInvitation(url) }
    }
    func scene(_ scene: UIScene,continue userActivity: NSUserActivity) {
        if FeiDocumentHandoff.continueActivity(userActivity) { return }
        if let url = userActivity.webpageURL { EditorHost.receiveInvitation(url) }
    }
    func windowScene(_ windowScene: UIWindowScene,userDidAcceptCloudKitShareWith metadata: CKShare.Metadata) {
        if let url = metadata.share.url { EditorHost.receiveInvitation(url) }
    }

    func sceneDidBecomeActive(_ scene: UIScene) {
        FeiDocumentHandoff.setSceneWindow(window)
        gpui_ios_did_become_active(nil)
        fei_ios_presence_scene_active(true)
        FeiReminderNotifications.shared.becameActive()
    }

    func sceneWillResignActive(_ scene: UIScene) {
        FeiDocumentHandoff.setSceneWindow(nil)
        fei_ios_presence_scene_active(false)
        fei_ipad_flush()
        FeiReminderNotifications.shared.refresh()
        gpui_ios_will_resign_active(nil)
    }
}

final class EditorHost: FeiRouteController {
    private struct DisplayFrame {
        let timestamp: CFTimeInterval
        let target: CFTimeInterval
        let scrolling: Bool
        let maximumRate: Float
        let minimumRate: Float
        let preferredRate: Float
        let scrollOffset: Double?
    }

    private struct ScrollCadence {
        private(set) var limit: Float?
        private var fastFrames = 0
        private var overruns = 0
        private var headroomSince: CFTimeInterval?
        private var retriedMaximum = false

        mutating func record(_ frame: DisplayFrame, elapsed: CFTimeInterval,
                             missedDeadline: Bool, drawableDeferred: Bool) {
            // A deferred drawable supplies no timing sample for GPUI work.
            guard frame.scrolling, frame.maximumRate > 80, !drawableDeferred else { return }
            let interval = frame.target - frame.timestamp
            let requested = frame.preferredRate
            if requested > 60, interval > 0, interval < 0.015 {
                fastFrames += 1
                if missedDeadline || elapsed > interval * 1.15 { overruns += 1 }
                if fastFrames == 12 {
                    let overloaded = overruns >= 4
                    fastFrames = 0
                    overruns = 0
                    if overloaded {
                        // If the system was already delivering 80 Hz, step down to 60 Hz.
                        limit = requested > 80 && interval < 0.011 ? 80 : 60
                        headroomSince = nil
                        return
                    }
                }
            } else {
                fastFrames = 0
                overruns = 0
            }

            // Recover one step after sustained headroom. Retry the fastest rate once
            // per scroll sequence to avoid switching back and forth under load.
            let nextRate: Float = requested < 80 ? 80 : frame.maximumRate
            guard requested < frame.maximumRate,
                  (requested < 80 || !retriedMaximum),
                  !missedDeadline, elapsed < 0.75 / Double(nextRate) else {
                headroomSince = nil
                return
            }
            let since = headroomSince ?? frame.timestamp
            headroomSince = since
            if frame.timestamp - since >= 1.0 {
                if nextRate == frame.maximumRate { retriedMaximum = true }
                limit = nextRate < frame.maximumRate ? nextRate : nil
                headroomSince = nil
                fastFrames = 0
                overruns = 0
            }
        }
    }

    static weak var active: EditorHost?
    private static var pendingInvitation: URL?
    static func receiveInvitation(_ url: URL) {
        if FeiCountdownTracker.shared.open(url) { return }
        // Rust validates the full invitation. Do not accept a share from a URL callback.
        guard url.scheme == "feinotes" || (url.scheme == "https" && ["feinotes.app","www.icloud.com","icloud.com","www.icloud.com.cn","icloud.com.cn"].contains(url.host ?? "")) else { return }
        pendingInvitation = url; active?.deliverPendingInvitation()
    }
    func deliverPendingInvitation() {
        guard let coordinator = navigationCoordinator,coordinator.readyForInvitation,let url = Self.pendingInvitation else { return }
        DispatchQueue.main.async { [weak self] in
            guard let self,Self.pendingInvitation == url,let coordinator=self.navigationCoordinator,coordinator.readyForInvitation else { return }
            Self.pendingInvitation = nil
            coordinator.send("receive-invitation",value: url.absoluteString)
        }
    }
    weak var columnWorkspace: FeiPadWorkspaceController?
    var padWorkspace: FeiPadWorkspaceController? { columnWorkspace?.usesPhoneNavigation == false ? columnWorkspace : nil }
    private(set) var editorToolsPresentation: FeiEditorToolsPresentation = .compact
    var navigationCoordinator: FeiNavigationCoordinator?
    var findCoordinator: FeiFindCoordinator?
    private var frameConstraints: [NSLayoutConstraint] = []
    private let editorToolbar = FeiEditorToolbar()
    #if FEI_MOBILE_QA
    // GPUI can repaint the outline without changing the native toolbar. Ask for the
    // latest painted geometry after an accessibility read, outside UIKit's snapshot.
    private final class LiveEditorProbe: UIView {
        private var refreshQueued = false
        override var accessibilityValue: String? {
            get {
                if !refreshQueued {
                    refreshQueued = true
                    DispatchQueue.main.async { [weak self] in
                        guard let self else { return }
                        fei_ios_refresh_workspace_browser()
                        self.refreshQueued = false
                    }
                }
                return super.accessibilityValue
            }
            set { super.accessibilityValue = newValue }
        }
    }
    private let liveQAProbe = LiveEditorProbe(frame:CGRect(x:0,y:0,width:1,height:1))
    #endif
    private final class EditingBarContainer: UIView {
        weak var bar: FeiEditorToolbar?
        override func point(inside point:CGPoint,with event:UIEvent?) -> Bool {
            if let bar, bar.showsCommandDock { return bar.acceptsDockTouch(point,from:self) }
            return super.point(inside:point,with:event)
        }
    }
    private let editorToolbarContainer = EditingBarContainer()
    private let contextTools = UIStackView()
    private var contextHeight: NSLayoutConstraint?
    private var contextKeys: [String] = []
    private var contextLabels: [String] = []
    static var handoffPanelPage: String?
    static var handoffPanelReturn = false
    var handoffPanelKind: UInt8 {
        if let controls = editingPanel?.viewControllers.first as? FeiEditorControls { return controls.handoffKind }
        if editingPanel?.viewControllers.first is FeiObjectForm { return 5 }
        if editingPanel?.viewControllers.first is FeiLinkForm { return 7 }
        return editorToolbar.inlineFormatMode == nil ? 0 : 1
    }
    func resumeFormatShortcuts() { editorToolbar.resumeFormatShortcuts() }

    var followsBodySelection: Bool {
        if let object = editingPanel?.topViewController as? FeiObjectForm { return object.followsBodySelection }
        return (editingPanel?.topViewController as? FeiEditorControls)?.followsBodySelection == true
    }

    func selectPanelTarget(at point: CGPoint) {
        guard followsBodySelection, let scope = editingPanelScope else { return }
        let command: [String: Any] = ["action":"panel-body-tap","scope":scope,"point":[point.x,point.y]]
        if let data = try? JSONSerialization.data(withJSONObject: command) {
            String(decoding:data,as:UTF8.self).withCString { fei_ios_command($0) }
        }
    }

    private(set) var editingPanel: UINavigationController?
    private var editingPanelScope: String?
    private var panelHeightConstraint: NSLayoutConstraint?

    func refreshEditingPanelHeight() {
        guard let controls = editingPanel?.topViewController as? FeiEditorControls,
              let measured = controls.alignedHeight else { return }
        setPanelHeight(CGFloat(measured))
    }

    func updateObjectPanelHeight(_ controller: FeiObjectEditingPanel, height: CGFloat) {
        guard editingPanel?.topViewController === controller else { return }
        setPanelHeight(height)
    }

    private func setPanelHeight(_ height: CGFloat) {
        guard height.isFinite, height > 0, let constraint = panelHeightConstraint,
              abs(constraint.constant - height) >= 1 else { return }
        constraint.constant = height.rounded(.up)
    }

    func attachEditingPanel(_ panel: UINavigationController) -> Bool {
        guard let frame = editorView,let route = frame.controller.parent as? FeiRouteController,
              route.navigationController?.topViewController === route,let state = toolbarState,
              state.kind == "note",!state.objectWorkspaceOpen,!state.conflict_review else { return false }
        let replacing = editingPanel != nil
        removeEditingPanel(relayout: false)
        editingPanel = panel
        editingPanelScope = state.editor_scope
        suspendDocumentKeyboard()
        route.addChild(panel)
        panel.view.translatesAutoresizingMaskIntoConstraints = false
        panel.view.backgroundColor = .systemBackground
        panel.view.accessibilityIdentifier = "fei.editor.panel"
        route.view.addSubview(panel.view)
        configureEditorLayout(in: route,frameView: frame)
        panel.didMove(toParent: route)
        route.view.layoutIfNeeded()
        if !replacing && !UIAccessibility.isReduceMotionEnabled {
            panel.view.transform = CGAffineTransform(translationX:0,y:panel.view.bounds.height)
            UIView.animate(withDuration:keyboardTransitionDuration,delay:0,options:[keyboardTransitionCurve,.beginFromCurrentState,.allowUserInteraction]) {
                panel.view.transform = .identity
            }
        }
        navigationCoordinator?.refreshInputControls()
        #if FEI_MOBILE_QA
        if UIDevice.current.userInterfaceIdiom == .pad, ProcessInfo.processInfo.environment["FEI_QA_M3_PROBE"] == "1" {
            let keyboardDuration = keyboardTransitionDuration
            let keyboardCurve = keyboardTransitionCurve.rawValue
            let kind = panel.viewControllers.first.map { String(describing:type(of:$0)) } ?? "Empty"
            DispatchQueue.main.asyncAfter(deadline:.now()+2) { [weak window = route.view.window] in
                guard let window else { return }
                var active: [String] = []
                func inspect(_ layer:CALayer) {
                    for key in layer.animationKeys() ?? [] {
                        guard let animation = layer.animation(forKey:key) else { continue }
                        let owner = layer.delegate.map { String(describing:type(of:$0)) } ?? String(describing:type(of:layer))
                        active.append("\(owner).\(key) duration=\(animation.duration) repeat=\(animation.repeatCount) speed=\(animation.speed) layerSpeed=\(layer.speed)")
                    }
                    layer.sublayers?.forEach(inspect)
                }
                for surface in window.windowScene?.windows ?? [window] { inspect(surface.layer) }
                let unique = Set(active).sorted()
                NSLog("FEI_QA_PANEL_ANIM %@ duration=%g curve=%lu layerCount=%ld",kind,keyboardDuration,keyboardCurve,active.count)
                for item in unique { NSLog("FEI_QA_PANEL_ANIM %@ layer=%@",kind,item) }
            }
        }
        #endif
        return true
    }
    func dismissEditingPanel(_ panel: UINavigationController, completion: @escaping () -> Void) {
        guard editingPanel === panel else { return }
        guard !UIAccessibility.isReduceMotionEnabled, panel.view.window != nil else {
            removeEditingPanel(panel)
            completion()
            return
        }
        panel.view.isUserInteractionEnabled = false
        UIView.animate(withDuration:keyboardTransitionDuration,delay:0,options:[keyboardTransitionCurve,.beginFromCurrentState]) {
            panel.view.transform = CGAffineTransform(translationX:0,y:panel.view.bounds.height)
        } completion: { [weak self] _ in
            guard let self, self.editingPanel === panel else { return }
            self.removeEditingPanel(panel)
            completion()
        }
    }
    func removeEditingPanel(_ panel: UINavigationController? = nil, relayout: Bool = true) {
        guard let current = editingPanel,panel == nil || current === panel else { return }
        editingPanel = nil
        editingPanelScope = nil
        current.willMove(toParent: nil)
        current.view.removeFromSuperview()
        current.removeFromParent()
        guard relayout else { return }
        navigationCoordinator?.refreshInputControls()
        if let frame = editorView,let route = frame.controller.parent as? FeiRouteController {
            configureEditorLayout(in: route,frameView: frame)
        }
    }
    private var editorToolbarHeight: NSLayoutConstraint?
    private var editorComponentRowHeight: NSLayoutConstraint?
    private var editorToolbarVisible = false
    private var toolbarState: FeiNavigationState?
    private var inputWasFocused = false
    private var inputPresenceScope: String?
    private var keyboardEndFrame = CGRect.null
    private var keyboardTransitionDuration: TimeInterval = 0.25
    private var keyboardTransitionCurve: UIView.AnimationOptions = .curveEaseInOut
    private var lastSystemDark: Bool?
    private let layoutProbeEnabled = ProcessInfo.processInfo.environment["FEI_NOTES_LAYOUT_PROBE"] == "1"
    private var findImmersive = false
    private var toolbarAtTop = false
    private var panelSpace: UILayoutGuide?
    var availablePanelViewportHeight: CGFloat? { panelSpace?.layoutFrame.height }
    private var panelHeightLimit: NSLayoutConstraint?
    func fitSearchResults(_ controller: UIViewController, compact: Bool, available: CGFloat) {
        guard editingPanel?.topViewController === controller, let limit = panelHeightLimit else { return }
        let extra = compact && available < 300 ? available * 0.40 : 0
        if abs(limit.constant - extra) > 0.5 { limit.constant = extra }
    }
    private var editorOverlapsChrome = false
    private var boardExtendsBottom = false
    private var editorExtendsTop = false
    private var lastEditorInsets = UIEdgeInsets.zero
    private static let testChannelKey = "FeiNotesCloudChannel"
    private var editorView: EditorFrameView?
    private var displayLink: CADisplayLink?
    private var scrollUpdateLink: AnyObject?
    private var pendingScrollFrame: DisplayFrame?
    private var scrollUpdateMissed = false
    private var lastScrollActivity: CFTimeInterval = 0
    private var scrollCadence = ScrollCadence()
    #if FEI_LOCAL_PREVIEW || FEI_MOBILE_QA
    private var scrollFrames: [[Double]] = []
    private var recentScrollFrames: [[Double]] = []
    private let scrollLogQueue = DispatchQueue(label: "app.feinotes.scroll-log", qos: .utility)
    #endif
    private let browserTapGuard = UIView()
    private var browserTapAction: (() -> Void)?

    func stopForTermination() {
        findCoordinator?.dismiss(notify: false)
        displayLink?.invalidate()
        displayLink = nil
        if #available(iOS 18.0, *) { (scrollUpdateLink as? UIUpdateLink)?.isEnabled = false }
        scrollUpdateLink = nil
        pendingScrollFrame = nil
        editorView?.removeFromSuperview()
        editorView = nil
        fei_ipad_shutdown()
        Self.active = nil
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        #if FEI_CLOUD_QA && targetEnvironment(simulator)
        if ProcessInfo.processInfo.environment["FEI_QA_DICTATION_REVISION"] == "1" {
            NotificationCenter.default.addObserver(self, selector: #selector(replayDictationRevision(_:)),
                name: UITextView.textDidChangeNotification, object: nil)
        }
        #endif
        NotificationCenter.default.addObserver(self,selector: #selector(editorKeyboardMoved(_:)),name: UIResponder.keyboardDidChangeFrameNotification,object: nil)
        NotificationCenter.default.addObserver(self,selector: #selector(editorKeyboardShowing(_:)),name: UIResponder.keyboardWillShowNotification,object: nil)
        NotificationCenter.default.addObserver(self,selector: #selector(editorKeyboardHidden),name: UIResponder.keyboardDidHideNotification,object: nil)
        Self.active = self
        navigationCoordinator = FeiNavigationCoordinator(host: self)
        NotificationCenter.default.addObserver(self,selector: #selector(contentSizeChanged),name: UIContentSizeCategory.didChangeNotification,object: nil)
        view.backgroundColor = .systemBackground

        let library: URL
        #if FEI_MOBILE_QA && targetEnvironment(simulator)
        if let replay = ProcessInfo.processInfo.environment["FEI_QA_EDITING_SESSION"].flatMap(UUID.init(uuidString:)) {
            library = FileManager.default.temporaryDirectory.appendingPathComponent("editing-" + replay.uuidString,isDirectory:true).appendingPathComponent("FeiNotesEditorProbe",isDirectory:true)
        } else {
            library = URL.applicationSupportDirectory.appending(path: "FeiNotesEditorProbe")
        }
        #else
        library = URL.applicationSupportDirectory.appending(path: "FeiNotesEditorProbe")
        #endif
        let environment = ProcessInfo.processInfo.environment
        let defaults = UserDefaults.standard
        #if FEI_UPSTREAM_PREVIEW
        let requested = environment["FEI_NOTES_CLOUD_CHANNEL"] ?? Bundle.main.object(forInfoDictionaryKey: "FeiUpstreamPreviewCloudChannel") as? String
        #else
        let requested = environment["FEI_NOTES_CLOUD_CHANNEL"] ?? environment["FEI_NOTES_MVP_CHANNEL"]
            ?? defaults.string(forKey: Self.testChannelKey) ?? defaults.string(forKey: "FeiNotesMVPCloudChannel")
        #endif
        guard let id = requested.flatMap(UUID.init(uuidString:)) ?? (requested == nil ? UUID() : nil) else {
            showStatus("iCloud 文档库标识无效。")
            return
        }
        let channel = id.uuidString.lowercased()
        guard library.path.withCString({ base in channel.withCString { fei_ios_configure_library(base, $0) } }) else {
            showStatus("文档库配置无效。")
            return
        }
        let mode = environment["FEI_NOTES_MODE"] ?? environment["FEI_NOTES_MVP_MODE"]
            ?? defaults.string(forKey: "FeiNotesLibraryMode") ?? (feiIOSProductCloud() || requested != nil ? "cloud" : "local")
        let wantsCloud = mode == "cloud"
        if wantsCloud { defaults.set(channel, forKey: Self.testChannelKey) }
        Task { @MainActor in
            let ready = await Task.detached {
                if wantsCloud && library.path.withCString({ path in channel.withCString { fei_ipad_prepare_cloud(path, $0) } }) { return true }
                return fei_ios_prepare_local()
            }.value
            if ready { startEditor(at: library) }
            else { showStatus("本机文档库暂时无法打开，原有文档已保留。") }
        }
    }

    @discardableResult
    private func showStatus(_ text: String) -> UILabel {
        let label = UILabel()
        label.text = text
        label.textAlignment = .center
        label.numberOfLines = 0
        label.frame = view.bounds
        label.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(label)
        return label
    }

    private func startEditor(at library: URL) {
        #if FEI_MOBILE_QA
        if let identity = Bundle.main.bundleIdentifier,
           ["app.feinotes.mobile.feedback45", "local.feinotes.comments.qa"].contains(identity),
           (identity == "local.feinotes.comments.qa" || ProcessInfo.processInfo.environment["FEI_MOBILE_QA_SEED"] == "1"),
           ProcessInfo.processInfo.environment["FEI_MOBILE_QA_FIXTURES"] == nil,
           let fixture = Bundle.main.url(forResource: "MobileFixtures",withExtension: nil) {
            setenv("FEI_MOBILE_QA_FIXTURES",fixture.path,1)
        }
        #endif
        guard library.path.withCString(fei_ipad_start),
              let window = gpui_ios_get_window(),
              let pointer = gpui_ios_view_controller(window) else {
            showStatus("飞记编辑器启动失败")
            return
        }
        #if FEI_MOBILE_QA
        #endif
        let controller = Unmanaged<UIViewController>.fromOpaque(pointer).takeUnretainedValue()
        let frameView = EditorFrameView(window: window, controller: controller)
        editorView = frameView
        findCoordinator = FeiFindCoordinator(view: frameView)
        frameView.translatesAutoresizingMaskIntoConstraints = false
        attachEditor(to: self)
        view.setNeedsLayout()
        startDisplayLink()
    }

    func attachEditor(to parent: FeiRouteController) {
        guard let frameView = editorView else { return }
        parent.loadViewIfNeeded()
        parent.thawContent()
        frameView.bindHorizontalScrollGuard(to: parent.navigationController)
        prepareEditorTransition(to: parent)
        frameView.isHidden = parent.hasNativeContent || !(parent.routeKey.hasPrefix("note:") || parent.routeKey.hasPrefix("history-preview"))
        frameView.setScrollRoute(frameView.isHidden ? nil : parent.routeKey)
        frameView.backgroundColor = parent.view.backgroundColor
        if frameView.superview === parent.view { return }
        NSLayoutConstraint.deactivate(frameConstraints)
        let controller = frameView.controller
        controller.willMove(toParent: nil)
        frameView.removeFromSuperview()
        controller.removeFromParent()
        parent.addChild(controller)
        parent.view.addSubview(frameView)
        editorToolbarContainer.bar = editorToolbar
        editorToolbarContainer.removeFromSuperview()
        editorToolbarContainer.translatesAutoresizingMaskIntoConstraints = false
        editorToolbarContainer.clipsToBounds = false
        if editorToolbar.superview == nil {
            contextTools.translatesAutoresizingMaskIntoConstraints = false
            contextTools.distribution = .fillEqually
            contextTools.backgroundColor = .secondarySystemBackground
            editorToolbarContainer.addSubview(contextTools)
            let contextualHeight = contextTools.heightAnchor.constraint(equalToConstant: 0)
            contextHeight = contextualHeight
            let components = editorToolbar.componentBar
            editorToolbarContainer.addSubview(components)
            editorToolbarContainer.addSubview(editorToolbar)
            let componentHeight = components.heightAnchor.constraint(equalToConstant: 0)
            editorComponentRowHeight = componentHeight
            editorToolbar.onComponentRowChanged = { [weak self] in self?.layoutEditorToolbar() }
            NSLayoutConstraint.activate([
                contextTools.topAnchor.constraint(equalTo: editorToolbarContainer.topAnchor),
                contextTools.leadingAnchor.constraint(equalTo: editorToolbarContainer.leadingAnchor),
                contextTools.trailingAnchor.constraint(equalTo: editorToolbarContainer.trailingAnchor), contextualHeight,
                components.topAnchor.constraint(equalTo: contextTools.bottomAnchor),
                components.leadingAnchor.constraint(equalTo: editorToolbarContainer.leadingAnchor),
                components.trailingAnchor.constraint(equalTo: editorToolbarContainer.trailingAnchor),
                componentHeight,
                editorToolbar.topAnchor.constraint(equalTo: components.bottomAnchor),
                editorToolbar.leadingAnchor.constraint(equalTo: editorToolbarContainer.leadingAnchor),
                editorToolbar.trailingAnchor.constraint(equalTo: editorToolbarContainer.trailingAnchor),
                editorToolbar.heightAnchor.constraint(equalToConstant: FeiEditorToolbar.preferredHeight)
            ])
        }
        parent.view.addSubview(editorToolbarContainer)
        configureEditorLayout(in: parent,frameView: frameView)
        controller.didMove(toParent: parent)
        parent.view.setNeedsLayout()
    }

    func prepareEditorTransition(to parent: FeiRouteController) {
        layoutEditorToolbar(in: parent)
    }

    private func configureEditorLayout(in parent: FeiRouteController,frameView: UIView) {
        NSLayoutConstraint.deactivate(frameConstraints)
        panelHeightConstraint = nil
        panelHeightLimit = nil
        parent.view.keyboardLayoutGuide.followsUndockedKeyboard = toolbarState?.kind == "note"
        toolbarAtTop = editorToolsPresentation == .navigation
        let height = editorToolbarContainer.heightAnchor.constraint(equalToConstant: 0)
        editorToolbarHeight = height
        editorOverlapsChrome = shouldOverlapChrome
        editorExtendsTop = shouldExtendTop
        boardExtendsBottom = editorOverlapsChrome && toolbarState?.board_open == true
        let extendsBehindHomeIndicator = boardExtendsBottom || (editorOverlapsChrome && UIDevice.current.userInterfaceIdiom == .phone)
        parent.view.keyboardLayoutGuide.usesBottomSafeArea = editingPanel == nil && !extendsBehindHomeIndicator
        let top = editorExtendsTop ? parent.view.topAnchor : parent.view.safeAreaLayoutGuide.topAnchor
        frameConstraints = [frameView.topAnchor.constraint(equalTo: top),height,
            editorToolbarContainer.leadingAnchor.constraint(equalTo: parent.view.safeAreaLayoutGuide.leadingAnchor),
            editorToolbarContainer.trailingAnchor.constraint(equalTo: parent.view.safeAreaLayoutGuide.trailingAnchor),
            frameView.leadingAnchor.constraint(equalTo: parent.view.safeAreaLayoutGuide.leadingAnchor),
            frameView.trailingAnchor.constraint(equalTo: parent.view.safeAreaLayoutGuide.trailingAnchor)]
        let bottom = editorOverlapsChrome || toolbarAtTop ? parent.view.keyboardLayoutGuide.topAnchor : editorToolbarContainer.topAnchor
        let docked = editorToolbarContainer.bottomAnchor.constraint(equalTo: parent.view.keyboardLayoutGuide.topAnchor)
        if let panel = editingPanel,panel.parent === parent {
            // Bound the inspector by the space above the current input device.
            let available = UILayoutGuide()
            if let old = panelSpace { old.owningView?.removeLayoutGuide(old) }
            panelSpace = available
            parent.view.addLayoutGuide(available)
            let pane = panel.view!
            let limit = (panel.viewControllers.first as? FeiObjectEditingPanel)?.editingHeight
                ?? CGFloat((panel.viewControllers.first as? FeiEditorControls)?.alignedHeight ?? 289)
            let ideal = pane.heightAnchor.constraint(equalToConstant:limit)
            ideal.priority = .defaultHigh
            panelHeightConstraint = ideal
            let heightCap = pane.heightAnchor.constraint(lessThanOrEqualTo: available.heightAnchor, multiplier: 0.60)
            panelHeightLimit = heightCap
            let panelTop = (panel.topViewController as? FeiEditorControls)?.isCalloutPanel == true
                ? parent.view.safeAreaLayoutGuide.topAnchor : top
            frameConstraints += [
                available.topAnchor.constraint(equalTo: panelTop),
                available.bottomAnchor.constraint(equalTo: parent.view.keyboardLayoutGuide.topAnchor),
                pane.bottomAnchor.constraint(equalTo: available.bottomAnchor),
                pane.leadingAnchor.constraint(equalTo: frameView.leadingAnchor),
                pane.trailingAnchor.constraint(equalTo: frameView.trailingAnchor),
                pane.topAnchor.constraint(greaterThanOrEqualTo: available.topAnchor), heightCap, ideal,
                frameView.bottomAnchor.constraint(equalTo: pane.topAnchor)
            ]
        } else {
            if let old = panelSpace { old.owningView?.removeLayoutGuide(old); panelSpace = nil }
            frameConstraints.append(frameView.bottomAnchor.constraint(equalTo: bottom))
        }
        if extendsBehindHomeIndicator {
            docked.priority = .defaultHigh
            frameConstraints.append(editorToolbarContainer.bottomAnchor.constraint(lessThanOrEqualTo: parent.view.safeAreaLayoutGuide.bottomAnchor))
            frameConstraints.append(editorToolbarContainer.bottomAnchor.constraint(lessThanOrEqualTo: parent.view.keyboardLayoutGuide.topAnchor))
        }
        frameConstraints.append(docked)
        NSLayoutConstraint.activate(frameConstraints)
        layoutEditorToolbar(in: parent)
    }
    private func layoutEditorToolbar(in route: FeiRouteController? = nil) {
        let parent = route ?? editorView?.controller.parent as? FeiRouteController
        let isEditor = parent.map { !$0.hasNativeContent && ($0.routeKey.hasPrefix("note:") ||
            $0.routeKey.hasPrefix("draft:") || $0.routeKey.hasPrefix("history-preview")) } ?? false
        let visible = route == nil ? editorToolbarVisible : toolbarState?.find_active != true && toolbarState?.objectWorkspaceOpen != true
        let contextVisible = false
        contextTools.isHidden = !contextVisible
        let contextSize: CGFloat = contextVisible ? 44 : 0
        contextHeight?.constant = contextSize
        let hasCommands = toolbarState?.kind != "note" || editorToolbar.showsCommandDock
        let show = isEditor && hasCommands && visible && (!toolbarAtTop || contextVisible) && editingPanel == nil
        editorToolbar.isHidden = toolbarAtTop
        editorToolbarContainer.isHidden = !show
        let row = show && !toolbarAtTop && editorToolbar.hasComponentRow
        editorToolbar.componentBar.isHidden = !row
        editorComponentRowHeight?.constant = row ? FeiEditorToolbar.preferredHeight : 0
        editorToolbarHeight?.constant = show ? contextSize + (toolbarAtTop ? 0 : FeiEditorToolbar.preferredHeight * (row ? 2 : 1)) : 0
    }
    private func toolsPresentation(in parent: FeiRouteController) -> FeiEditorToolsPresentation {
        if toolbarState?.kind == "note" {
            return .compact
        }
        let content = parent.view.safeAreaLayoutGuide.layoutFrame
        guard columnWorkspace?.allowsWideEditorTools == true,content.width >= 500,content.height >= 400 else { return .compact }
        return .docked
    }
    private var shouldOverlapChrome: Bool {
        toolbarState?.editorOverlapsChrome == true && toolbarState?.database == nil && !findImmersive
    }
    private var shouldExtendTop: Bool {
        shouldOverlapChrome || (findImmersive && toolbarState?.document_needs_attention != true)
    }
    var editorChromeInsets: UIEdgeInsets {
        guard editorOverlapsChrome,let frame = editorView,let parent = frame.superview,!frame.isHidden else { return .zero }
        let safe = parent.safeAreaLayoutGuide.layoutFrame
        let keyboardTop = parent.keyboardLayoutGuide.layoutFrame.minY
        let bottom = min(keyboardTop,safe.maxY) - (editorToolbarHeight?.constant ?? 0)
        return UIEdgeInsets(top: max(0,safe.minY-frame.frame.minY),left: 0,bottom: max(0,frame.frame.maxY-bottom),right: 0)
    }
    var handoffReadingInset: Float {
        guard toolbarState?.kind == "note",let frame = editorView,!frame.isHidden,frame.window != nil,
              let parent = frame.superview,frame.bounds.height > 0,parent.safeAreaLayoutGuide.layoutFrame.height > 0,
              editorOverlapsChrome == shouldOverlapChrome else { return -1 }
        return Float(editorChromeInsets.top)
    }
    func handoffEditorReady(scope: String) -> Bool {
        guard let state = toolbarState, state.kind == "note", state.editor_scope == scope,
              !state.busy, !state.find_active, !state.objectWorkspaceOpen,
              let frame = editorView, !frame.isHidden, frame.bounds.height > 0,
              let window = frame.window, window.isKeyWindow, window.windowScene?.activationState == .foregroundActive,
              let route = frame.controller.parent as? FeiRouteController, let navigation = route.navigationController,
              navigation.topViewController === route, navigation.transitionCoordinator == nil else { return false }
        return route.presentedViewController == nil && navigation.presentedViewController == nil
            && window.rootViewController?.presentedViewController == nil
    }
    func refreshEditorLayout() {
        guard let frameView = editorView,let parent = frameView.controller.parent as? FeiRouteController else { return }
        let presentation = toolsPresentation(in: parent)
        let controlsChanged = editorToolsPresentation != presentation
        editorToolsPresentation = presentation
        if (presentation == .navigation) != toolbarAtTop || shouldOverlapChrome != editorOverlapsChrome || shouldExtendTop != editorExtendsTop || boardExtendsBottom != (shouldOverlapChrome && toolbarState?.board_open == true) {
            configureEditorLayout(in: parent,frameView: frameView)
        }
        if controlsChanged,let state = toolbarState {
            editorToolbar.update(state,coordinator: navigationCoordinator,typing: editorHasKeyboardFocus,presentation: presentation)
            layoutEditorToolbar()
        }
    }

    var panelCanUndo: Bool { toolbarState?.can_undo == true }
    func updateEditorToolbar(_ state: FeiNavigationState) {
        if toolbarState?.editor_scope != state.editor_scope || !state.can_edit { hiddenKeyboardScope = nil }
        if editingPanel != nil && (editingPanelScope != state.editor_scope || state.kind != "note" || state.find_active || state.objectWorkspaceOpen || state.conflict_review || toolbarState?.can_edit != state.can_edit) {
            removeEditingPanel()
        }
        toolbarState = state
        (editingPanel?.viewControllers.first as? FeiObjectForm)?.updateUndoAvailability()
        (editingPanel?.viewControllers.first as? FeiEditorControls)?.updateUndoAvailability()
        editorToolbarContainer.isUserInteractionEnabled = !state.conflict_review
        refreshEditorLayout()
        #if FEI_MOBILE_QA
        if let qa = state.qa {
            var probe = qa.scroll.data(using:.utf8).flatMap { try? JSONSerialization.jsonObject(with:$0) as? [String:Any] } ?? [:]
            probe["qa_title"]=qa.title;probe["qa_body"]=qa.body
            probe["qa_selection"] = [qa.selection.anchor.block, UInt64(qa.selection.anchor.offset), qa.selection.head.block, UInt64(qa.selection.head.offset)]
            if ProcessInfo.processInfo.environment["FEI_LIVE_CLOUD_PROBE"] == "1" {
                editorView?.isAccessibilityElement=false
                liveQAProbe.isAccessibilityElement=true;liveQAProbe.isUserInteractionEnabled=false
                liveQAProbe.accessibilityIdentifier="fei.qa.editor-state"
                liveQAProbe.accessibilityValue=(try? JSONSerialization.data(withJSONObject:probe,options:[.sortedKeys])).flatMap { String(data:$0,encoding:.utf8) }
                if liveQAProbe.superview !== editorView { liveQAProbe.removeFromSuperview();editorView?.addSubview(liveQAProbe) }
            } else {
                editorView?.isAccessibilityElement=true
                if editorView?.horizontalScrollProbe == nil && editorView?.viewportProbeEnabled != true {
                    editorView?.accessibilityValue = ProcessInfo.processInfo.environment["FEI_QA_SHARED_BROWSER_REFRESH"] == "1"
                        ? qa.body : state.board_open ? qa.board : qa.scroll
                }
            }
            editorToolbar.accessibilityValue = "draft=\(qa.draft) gen=\(qa.generation) title=\(qa.title) body=\(qa.body) selection=\(qa.selection.anchor.block):\(qa.selection.anchor.offset)-\(qa.selection.head.block):\(qa.selection.head.offset) scroll=\(qa.scroll)"
        }
        #endif
        editorToolbarVisible = (state.kind == "note" || state.kind == "history-preview") && !state.find_active && !state.objectWorkspaceOpen && (editorView?.controller.parent as? FeiRouteController)?.hasNativeContent != true
        editorView?.backgroundColor = editorView?.superview?.backgroundColor
        editorToolbar.update(state,coordinator: navigationCoordinator,typing: editorHasKeyboardFocus,presentation: editorToolsPresentation)
        layoutEditorToolbar()
        editorToolbarContainer.superview?.setNeedsLayout()
        refreshEditorInput()
    }
    @objc private func contentSizeChanged() {
        navigationCoordinator?.send("type-scale")
        editorToolbar.refreshContentSize()
        navigationController?.topViewController?.view.setNeedsLayout()
    }
    func refreshEditorToolbarKeyboard() {
        editorToolbar.updateKeyboardVisibility()
        editorToolbar.placeFloatingBar()
        if layoutProbeEnabled,let parent = editorToolbarContainer.superview,let editorView {
            func rect(_ frame: CGRect) -> [CGFloat] { [frame.minX,frame.minY,frame.width,frame.height] }
            let metrics = ["keyboard":rect(parent.keyboardLayoutGuide.layoutFrame),"toolbar":rect(editorToolbarContainer.convert(editorToolbarContainer.bounds,to: parent)),"editor":rect(editorView.convert(editorView.bounds,to: parent)),"safeArea":rect(parent.safeAreaLayoutGuide.layoutFrame)]
            if let data = try? JSONSerialization.data(withJSONObject: metrics,options: [.sortedKeys]),let json = String(data: data,encoding: .utf8),editorToolbar.accessibilityValue != json { editorToolbar.accessibilityValue = json }
        }
        refreshEditorInput()
    }

    private func refreshEditorInput() {
        if editingPanel != nil && editorOwnsFirstResponder { suspendDocumentKeyboard() }
        let focused = editorHasKeyboardFocus
        let scope = editorOwnsFirstResponder ? toolbarState?.editor_scope : nil
        let focusChanged = focused != inputWasFocused
        inputWasFocused = focused
        if focusChanged || scope != inputPresenceScope {
            inputPresenceScope = scope
            if let scope { scope.withCString { fei_ios_set_editor_input(focused,$0) } }
            else { fei_ios_set_editor_input(focused,nil) }
        }
        guard focusChanged else { return }
        if focused { padWorkspace?.beginEditorInput() }
        if let state = toolbarState { editorToolbar.update(state,coordinator: navigationCoordinator,typing: focused,presentation: editorToolsPresentation) }
        layoutEditorToolbar()
        navigationCoordinator?.refreshInputControls()
    }
    func setBrowserTapGuard(_ action: (() -> Void)?) {
        browserTapAction = action
        guard let editorView else { return }
        if action == nil { browserTapGuard.removeFromSuperview(); return }
        if browserTapGuard.gestureRecognizers?.isEmpty != false { browserTapGuard.addGestureRecognizer(UITapGestureRecognizer(target: self,action: #selector(editorBrowserTap))) }
        browserTapGuard.accessibilityIdentifier = "fei.ipad.reading-surface"
        browserTapGuard.isAccessibilityElement = true; browserTapGuard.accessibilityLabel = navigationCoordinator?.localized("专注正文","Focus on document")
        browserTapGuard.frame = editorView.bounds; browserTapGuard.autoresizingMask = [.flexibleWidth,.flexibleHeight]
        editorView.addSubview(browserTapGuard)
    }
    @objc private func editorBrowserTap() { let action = browserTapAction; setBrowserTapGuard(nil); action?() }
    func commentSourceRect(_ point: CGPoint, in presenter: UIView) -> CGRect? {
        guard let frame = editorView, !frame.isHidden, frame.window === presenter.window else { return nil }
        let renderView = frame.controller.view ?? frame
        guard renderView.bounds.insetBy(dx: -2, dy: -2).contains(point) else { return nil }
        let target = renderView.convert(point, to: presenter)
        return CGRect(x: target.x - 2, y: target.y - 8, width: 4, height: 16)
    }

    func ownsHorizontalDrag(_ touch: UITouch) -> Bool {
        editorView?.ownsHorizontalDrag(touch) == true
    }

    var inlineNavigationFormatMode: FeiNavigationState.InlineFormat.Mode? {
        toolbarAtTop ? editorToolbar.inlineFormatMode : nil
    }
    var navigationEditorTools: [UIBarButtonItem] { editingPanel == nil && toolbarAtTop && toolbarState?.kind == "note" && toolbarState?.find_active != true ? editorToolbar.navigationItems : [] }
    private func suspendDocumentKeyboard() {
        guard let editorView else { return }
        editorView.endEditing(true)
        gpui_ios_hide_keyboard(gpui_ios_get_window())
    }
    func prepareEditorInput() { guard editingPanel == nil else { return }; view.layoutIfNeeded(); drawFrame(); gpui_ios_show_keyboard(gpui_ios_get_window()) }
    private func focusedEditorTextInput() -> (any UITextInput)? {
        func input(_ view: UIView) -> (any UITextInput)? {
            if view.isFirstResponder,let input = view as? any UITextInput { return input }
            return view.subviews.lazy.compactMap(input).first
        }
        return editorView.flatMap(input)
    }
    #if FEI_MOBILE_QA
    private var didInjectTableComposition = false
    func injectTableCompositionForReplay() {
        guard !didInjectTableComposition,let text = ProcessInfo.processInfo.environment["FEI_QA_M3_TABLE_MARKED"],
              !text.isEmpty,let input = focusedEditorTextInput(),input.markedTextRange == nil else { return }
        didInjectTableComposition = true
        input.setMarkedText(text,selectedRange: NSRange(location: text.utf16.count,length: 0))
    }
    #endif
    #if FEI_CLOUD_QA && targetEnvironment(simulator)
    @objc private func replayDictationRevision(_ notification: Notification) {
        guard let input = notification.object as? UITextView, input.isFirstResponder,
              ownsDocumentInput(input), input.text == "Q" else { return }
        NotificationCenter.default.removeObserver(self, name: UITextView.textDidChangeNotification, object: nil)
        // Let the triggering UIKit edit finish forwarding to the editor.
        DispatchQueue.main.async {
            let prefix = "Q😀" + String(repeating: "甲", count: 13)
            let suffix = String(repeating: "乙", count: 15)
            for character in prefix.dropFirst() + "。" + suffix { input.insertText(String(character)) }
            var carets = [input.selectedRange.location]

            // Revise a single UTF-16 unit before an unchanged 15-unit suffix.
            input.text = prefix
            input.selectedRange = NSRange(location: prefix.utf16.count, length: 0)
            input.insertText("，" + suffix)
            carets.append(input.selectedRange.location)
            input.insertText("。")
            carets.append(input.selectedRange.location)

            // The IME's final rewrite retains everything to the right of its live caret.
            input.text = (input.text as NSString).substring(from: input.selectedRange.location)
            input.selectedRange = NSRange(location: 0, length: 0)
            input.insertText(prefix + "、" + suffix + "。")
            carets.append(input.selectedRange.location)
            input.accessibilityLabel = carets.map(String.init).joined(separator: ",")
        }
    }
    #endif
    var editorHasMarkedText: Bool { focusedEditorTextInput()?.markedTextRange != nil }
    func settleEditorComposition() {
        guard let input = focusedEditorTextInput(),input.markedTextRange != nil else { return }
        // Settle UIKit's buffer before entering Rust's scoped toolbar command.
        input.unmarkText()
    }
    @objc private func editorKeyboardMoved(_ notification: Notification) {
        if let duration = notification.userInfo?[UIResponder.keyboardAnimationDurationUserInfoKey] as? NSNumber, duration.doubleValue > 0 {
            keyboardTransitionDuration = duration.doubleValue
        }
        if let curve = notification.userInfo?[UIResponder.keyboardAnimationCurveUserInfoKey] as? NSNumber {
            keyboardTransitionCurve = UIView.AnimationOptions(rawValue:curve.uintValue << 16)
        }
        keyboardEndFrame = (notification.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? NSValue)?.cgRectValue ?? .null
    }
    @objc private func editorKeyboardShowing(_ notification: Notification) {
        guard editingPanel != nil, editorOwnsFirstResponder else { return }
        suspendDocumentKeyboard()
    }
    @objc private func editorKeyboardHidden() { keyboardEndFrame = .null }

    func ownsDocumentInput(_ input: UIView) -> Bool { editorView.map { input.isDescendant(of: $0) } == true }
    private var editorOwnsFirstResponder: Bool {
        func focused(_ view: UIView) -> Bool { view.isFirstResponder || view.subviews.contains(where: focused) }
        guard toolbarState?.kind == "note",let editorView,!editorView.isHidden,editorView.window != nil else { return false }
        return focused(editorView)
    }

    private var editorHasSoftwareKeyboard: Bool {
        guard let window = editorView?.window else { return false }
        let keyboard = window.convert(keyboardEndFrame,from: window.screen.coordinateSpace)
        let softKeyboard = !keyboardEndFrame.isNull && window.bounds.intersects(keyboard) && keyboard.height > 1
        let parent = editorToolbarContainer.superview
        let docked = parent.map { $0.keyboardLayoutGuide.layoutFrame.minY < $0.safeAreaLayoutGuide.layoutFrame.maxY-1 } ?? false
        return softKeyboard || docked
    }

    var boardInputCanvas: UIView? {
        toolbarState?.write_allowed == true ? boardGestureCanvas : nil
    }

    var boardGestureCanvas: UIView? {
        guard let state = toolbarState, state.board_open, !state.busy,
              let frame = editorView, frame.window != nil, !frame.isHidden,
              frame.window?.rootViewController?.presentedViewController == nil,
              editingPanel == nil else { return nil }
        return frame.controller.view
    }

    var acceptsDocumentKeyCommands: Bool {
        guard let state = toolbarState, state.kind == "note", state.can_edit, state.write_allowed,
              !state.busy, !state.composing_text, !state.objectWorkspaceOpen, !state.find_active,
              editingPanel == nil else { return false }
        return editorOwnsFirstResponder
    }

    var acceptsSlashKeys: Bool { acceptsDocumentKeyCommands && toolbarState?.slash_row != nil && !editorHasMarkedText }

    private var hiddenKeyboardScope: String?
    func setKeyboardHiddenWhileEditing(_ hidden: Bool) {
        hiddenKeyboardScope = hidden ? toolbarState?.editor_scope : nil
    }
    var editorHasKeyboardFocus: Bool {
        if let scope = hiddenKeyboardScope, scope == toolbarState?.editor_scope, toolbarState?.can_edit == true { return true }
        return editorOwnsFirstResponder && (editorHasSoftwareKeyboard || GCKeyboard.coalesced != nil)
    }


    func setFindImmersive(_ active: Bool) {
        guard findImmersive != active else { return }
        findImmersive = active
        guard let frameView = editorView,let parent = frameView.controller.parent as? FeiRouteController else { return }
        configureEditorLayout(in: parent,frameView: frameView)
        parent.view.setNeedsLayout()
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        startDisplayLink()
    }

    private func startDisplayLink() {
        guard let editorView, displayLink == nil else { return }
        if #available(iOS 18.0, *) {
            #if FEI_LOCAL_PREVIEW || FEI_MOBILE_QA
            if ProcessInfo.processInfo.environment["FEI_SCROLL_USE_DISPLAY_LINK"] != "1" {
                attachScrollUpdateLink(to: editorView)
            }
            #else
            attachScrollUpdateLink(to: editorView)
            #endif
        }
        let link = CADisplayLink(target: self, selector: #selector(displayFrame(_:)))
        link.add(to: .main, forMode: .common)
        displayLink = link
    }

    @available(iOS 18.0, *)
    private func attachScrollUpdateLink(to editorView: EditorFrameView) {
        let link = UIUpdateLink(view: editorView)
        link.addAction(to: .afterCADisplayLinkDispatch) { [weak self] _, info in
            guard let self, let frame = pendingScrollFrame else { return }
            pendingScrollFrame = nil
            renderDisplayFrame(frame, deadline: info.completionDeadlineTime)
        }
        link.isEnabled = true
        scrollUpdateLink = link
    }

    func refreshSystemAppearance() {
        let dark = feiIOSSystemDark()
        guard lastSystemDark != dark,editorView != nil else { return }
        lastSystemDark = dark
        navigationCoordinator?.send("system-appearance")
    }

    @objc private func displayFrame(_ link: CADisplayLink) {
        let maximum = Float(editorView?.window?.screen.maximumFramesPerSecond ?? view.window?.screen.maximumFramesPerSecond ?? 60)
        let scrolling = editorView?.isScrolling == true
        let recentScroll = link.timestamp - lastScrollActivity < 0.25
        if !recentScroll {
            scrollUpdateMissed = false
            scrollCadence = ScrollCadence()
        }
        if scrolling { lastScrollActivity = link.timestamp }
        let activeScroll = scrolling || recentScroll
        let limitedRate = scrollCadence.limit.map { min($0, maximum) }
        let preferred = activeScroll ? (limitedRate ?? maximum) : min(60, maximum)
        let upperRate = limitedRate ?? maximum
        // A broad range allows the system to spend part of an active scroll
        // at 40 Hz, even while the document keeps up. Request a tighter range
        // while moving, including a steady 80 or 60 Hz request in fallback.
        let lowerRate = activeScroll ? min(80, preferred) : min(30, upperRate)
        let range = link.preferredFrameRateRange
        let requestedRange = CAFrameRateRange(minimum: lowerRate, maximum: upperRate, preferred: preferred)
        if range != requestedRange {
            link.preferredFrameRateRange = requestedRange
        }
        #if FEI_LOCAL_PREVIEW || FEI_MOBILE_QA
        let offset = editorView?.diagnosticScrollOffsets?.native
        #else
        let offset: Double? = nil
        #endif
        let frame = DisplayFrame(timestamp: link.timestamp, target: link.targetTimestamp, scrolling: scrolling,
                                 maximumRate: maximum, minimumRate: lowerRate, preferredRate: preferred, scrollOffset: offset)
        if pendingScrollFrame != nil {
            pendingScrollFrame = nil
            scrollUpdateMissed = true
        }
        if scrolling, !scrollUpdateMissed, scrollUpdateLink != nil, editorView?.window != nil {
            // UIKit can advance a scroll in other display-link handlers.
            // Take the editor's one sample after those handlers have run.
            pendingScrollFrame = frame
        } else {
            renderDisplayFrame(frame)
        }
    }

    private func renderDisplayFrame(_ frame: DisplayFrame, deadline: CFTimeInterval? = nil) {
        let before = CACurrentMediaTime()
        let deferred = drawFrame(displayInterval: frame.target - frame.timestamp)
        let finished = CACurrentMediaTime()
        let elapsed = finished - before
        scrollCadence.record(frame, elapsed: elapsed,
                             missedDeadline: deadline.map { finished > $0 } ?? false,
                             drawableDeferred: deferred)
        #if FEI_LOCAL_PREVIEW || FEI_MOBILE_QA
        if let offset = editorView?.diagnosticScrollOffsets {
            scrollFrames.append([frame.timestamp,frame.target,elapsed*1000,offset.native,offset.forwarded,offset.gpui,
                                 Double(frame.minimumRate),Double(frame.preferredRate),frame.scrollOffset ?? offset.native,
                                 finished,deadline ?? 0,deferred ? 1 : 0,editorView?.lastDrawableAcquisition ?? 0])
            if scrollFrames.count >= 1200 { saveScrollFrames() }
        } else if !scrollFrames.isEmpty {
            saveScrollFrames()
        }
        #endif
    }

    #if FEI_LOCAL_PREVIEW || FEI_MOBILE_QA
    private func saveScrollFrames() {
        let segment = scrollFrames
        scrollFrames.removeAll(keepingCapacity: true)
        guard let first = segment.first, segment.contains(where: { $0[3] != first[3] }) else { return }
        if let previous = recentScrollFrames.last, first[0] - previous[0] > 30 {
            recentScrollFrames.removeAll(keepingCapacity: true)
        }
        recentScrollFrames.append(contentsOf: segment)
        if recentScrollFrames.count > 2400 {
            recentScrollFrames.removeFirst(recentScrollFrames.count - 2400)
        }
        let samples = recentScrollFrames
        scrollLogQueue.async {
            guard let directory = FileManager.default.urls(for:.cachesDirectory,in:.userDomainMask).first,
                  let data = try? JSONSerialization.data(withJSONObject:samples) else { return }
            try? data.write(to:directory.appendingPathComponent("FeiScrollFrames.json"),options:.atomic)
        }
    }
    #endif

    @discardableResult
    private func drawFrame(displayInterval: CFTimeInterval? = nil) -> Bool {
        guard UIApplication.shared.applicationState == .active else { return false }
        // Layout and keyboard notifications still drive chrome updates while
        // the document pans. Keep the display callback for rendering itself.
        if editorView?.isScrolling != true {
            refreshSystemAppearance()
            refreshEditorToolbarKeyboard()
        }
        let insets = editorChromeInsets
        if lastEditorInsets != insets {
            lastEditorInsets = insets
            navigationCoordinator?.send("editor-chrome-layout")
        }
        return editorView?.drawFrame(displayInterval: displayInterval) ?? false
    }
}

private final class DrawableBackpressure: @unchecked Sendable {
    private let lock = NSLock()
    private var nextID: UInt64 = 0
    private var pending: [UInt64: CFTimeInterval] = [:]
    private var reserveUntil: CFTimeInterval = 0

    func hasRoom(drawableCount: Int, displayInterval: CFTimeInterval, now: CFTimeInterval) -> Bool {
        lock.withLock {
            // Two outstanding presentations are normal at 60 Hz. At faster
            // cadences or after a measured wait, leave a slot for the display.
            let reserve = displayInterval < 0.015 || now < reserveUntil
            let limit = max(1, drawableCount - (reserve ? 1 : 0))
            guard pending.count >= limit else { return true }
            // Surface reconfiguration or a failed frame can discard a drawable
            // before it is presented. Permit a retry after a brief stall.
            pending = pending.filter { now - $0.value < 0.10 }
            return pending.count < limit
        }
    }

    func didAcquire(at time: CFTimeInterval, waited: CFTimeInterval) -> UInt64 {
        lock.withLock {
            if waited > 0.002 { reserveUntil = time + 0.25 }
            nextID &+= 1
            pending[nextID] = time
            return nextID
        }
    }

    func didPresent(_ id: UInt64) {
        _ = lock.withLock { pending.removeValue(forKey: id) }
    }
}

@objc(FeiEditorMetalLayer)
final class FeiEditorMetalLayer: CAMetalLayer {
    private let backpressure = DrawableBackpressure()
    var usesLegacyPhoneScroll = false
    #if FEI_LOCAL_PREVIEW || FEI_MOBILE_QA
    var lastAcquireMilliseconds = 0.0
    #endif

    func canDrawWithoutQueueing(displayInterval: CFTimeInterval) -> Bool {
        backpressure.hasRoom(drawableCount: maximumDrawableCount, displayInterval: displayInterval,
                             now: CACurrentMediaTime())
    }

    override func nextDrawable() -> (any CAMetalDrawable)? {
        if usesLegacyPhoneScroll { return super.nextDrawable() }
        let signpost = editorFrameLog.signpostsEnabled ? OSSignpostID(log: editorFrameLog) : nil
        if let signpost {
            os_signpost(.begin,log: editorFrameLog,name: "Metal Acquire Drawable",signpostID: signpost)
        }
        let start = CACurrentMediaTime()
        let drawable = super.nextDrawable()
        let now = CACurrentMediaTime()
        if let signpost {
            os_signpost(.end,log: editorFrameLog,name: "Metal Acquire Drawable",signpostID: signpost)
        }
        #if FEI_LOCAL_PREVIEW || FEI_MOBILE_QA
        lastAcquireMilliseconds = (now - start) * 1000
        #endif
        #if !targetEnvironment(simulator)
        if let drawable {
            let state = backpressure
            let id = state.didAcquire(at: now, waited: now - start)
            drawable.addPresentedHandler { _ in state.didPresent(id) }
        }
        #endif
        return drawable
    }
}

@MainActor
@_cdecl("fei_ios_system_dark")
func feiIOSSystemDark() -> Bool {
    let scene = EditorHost.active?.viewIfLoaded?.window?.windowScene
        ?? UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first
    return scene?.traitCollection.userInterfaceStyle == .dark
}

@MainActor
@_cdecl("fei_ios_haptic")
func feiIOSHaptic(_ kind: UInt32) {
    switch kind {
    case 0: UIImpactFeedbackGenerator(style: .light).impactOccurred()
    case 1: UIImpactFeedbackGenerator(style: .medium).impactOccurred()
    case 2: UISelectionFeedbackGenerator().selectionChanged()
    case 3: UINotificationFeedbackGenerator().notificationOccurred(.warning)
    default: break
    }
}

@MainActor
@_cdecl("fei_ios_text_scale")
func feiIOSTextScale() -> Float { Float(UIFontMetrics(forTextStyle: .body).scaledValue(for: 17) / 17) }

@MainActor
@_cdecl("fei_ios_bold_text")
func feiIOSBoldText() -> Bool { UIAccessibility.isBoldTextEnabled }

@MainActor
@_cdecl("fei_ios_board_reduce_motion")
func feiIOSBoardReduceMotion() -> Bool { UIAccessibility.isReduceMotionEnabled }

@MainActor
@_cdecl("fei_ios_editor_top_inset")
func feiIOSEditorTopInset() -> Float { Float(EditorHost.active?.editorChromeInsets.top ?? 0) }

@MainActor
@_cdecl("fei_ios_editor_bottom_inset")
func feiIOSEditorBottomInset() -> Float { Float(EditorHost.active?.editorChromeInsets.bottom ?? 0) }

@MainActor
@_cdecl("fei_ios_handoff_reading_inset")
func feiIOSHandoffReadingInset() -> Float { EditorHost.active?.handoffReadingInset ?? -1 }

@MainActor
@_cdecl("fei_ios_handoff_editor_ready")
func feiIOSHandoffEditorReady(_ scope: UnsafePointer<CChar>) -> Bool {
    EditorHost.active?.handoffEditorReady(scope: String(cString: scope)) == true
}

private let editorFrameLog = OSLog(subsystem: "app.feinotes",category: "EditorPerformance")

private final class EditorFrameView: UIView, UIGestureRecognizerDelegate {
    private let documentScroll: FeiDocumentScrollView
    let gpuiWindow: UnsafeMutableRawPointer
    let controller: UIViewController
    private weak var guardedNavigation: UINavigationController?
    private var horizontalScrollGuard: FeiHorizontalScrollGuard?

    func ownsHorizontalDrag(_ touch: UITouch) -> Bool {
        guard !isHidden, let canvas = controller.viewIfLoaded, let touched = touch.view else { return false }
        if EditorHost.active?.boardGestureCanvas === canvas, touched === self || touched.isDescendant(of: self) { return true }
        guard touched === canvas || touched.isDescendant(of: canvas) else { return false }
        let p = touch.location(in: canvas)
        return fei_ios_horizontal_scroll_at(Float(p.x), Float(p.y))
    }

    func bindHorizontalScrollGuard(to navigation: UINavigationController?) {
        guard guardedNavigation !== navigation else { return }
        if let previous = horizontalScrollGuard { previous.view?.removeGestureRecognizer(previous) }
        horizontalScrollGuard = nil
        guardedNavigation = navigation
        guard let navigation else { return }

        let guardGesture = FeiHorizontalScrollGuard(editor: self)
        horizontalScrollGuard = guardGesture
        navigation.view.addGestureRecognizer(guardGesture)
        navigation.interactivePopGestureRecognizer?.require(toFail: guardGesture)
        if #available(iOS 26.0, *) {
            navigation.interactiveContentPopGestureRecognizer?.require(toFail: guardGesture)
        }
    }

    init(window: UnsafeMutableRawPointer, controller: UIViewController) {
        self.gpuiWindow = window
        self.controller = controller
        self.documentScroll = FeiDocumentScrollView(canvas: controller.view)
        super.init(frame: .zero)
        clipsToBounds = true
        accessibilityIdentifier = "fei.editor.surface"
        metalLayer?.usesLegacyPhoneScroll = UIDevice.current.userInterfaceIdiom == .phone
        addSubview(documentScroll)
        let tap = UITapGestureRecognizer(target:self, action:#selector(selectPanelTarget(_:)))
        tap.delegate = self
        tap.delaysTouchesBegan = true
        controller.view.addGestureRecognizer(tap)
        let hover = UIHoverGestureRecognizer(target:self,action:#selector(boardHover(_:)))
        hover.allowedTouchTypes = [NSNumber(value:UITouch.TouchType.indirectPointer.rawValue)]
        controller.view.addGestureRecognizer(hover)
    }

    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
        guard EditorHost.active?.followsBodySelection == true else { return false }
        let point = touch.location(in: controller.view)
        return !fei_ios_direct_control_at(Float(point.x),Float(point.y))
    }

    @objc private func selectPanelTarget(_ tap: UITapGestureRecognizer) {
        guard tap.state == .ended else { return }
        EditorHost.active?.selectPanelTarget(at: tap.location(in:controller.view))
    }

    @objc private func boardHover(_ sender: UIHoverGestureRecognizer) {
        guard (window as? FeiDocumentWindow)?.boardPointerPressed != true,
              EditorHost.active?.boardInputCanvas === controller.view,
              sender.state == .began || sender.state == .changed else { return }
        let p = sender.location(in:controller.view)
        _ = fei_ios_board_pointer(1,0,Float(p.x),Float(p.y),0,UInt32(sender.modifierFlags.rawValue))
    }

    // UIKit resolves modified shortcuts before its text view inserts characters.
    // Forward these document bindings into the same GPUI keymap used on Mac.
    private lazy var documentKeyCommands: [UIKeyCommand] = {
        let command = UIKeyModifierFlags.command
        let option: UIKeyModifierFlags = [.command,.alternate]
        let shift: UIKeyModifierFlags = [.command,.shift]
        var bindings: [(String,UIKeyModifierFlags)] = [
            ("b",command),("i",command),("u",command),("f",command),("k",command),("z",command),("y",command),
            ("z",shift),("x",shift),("c",[.command,.control]),("h",option),("w",option),
            ("t",option),("c",option),("s",option),("a",option),("l",shift),("e",shift),("r",shift),
            ("7",shift),("8",shift),(".",shift),("v",shift),("c",shift)
        ]
        bindings += (0...9).map { (String($0),option) }
        return bindings.map { input,flags in
            let key = UIKeyCommand(input: input,modifierFlags: flags,action: #selector(documentShortcut(_:)))
            key.wantsPriorityOverSystemBehavior = true
            return key
        }
    }()

    // UIKit can consume an unmodified hardware key in the text view before GPUI sees it.
    // Delegate candidate navigation and query editing to the editor while the slash row owns them.
    private static let slashUsages: [String:UInt32] = {
        var keys: [String:UInt32] = [UIKeyCommand.inputEscape: 0x29, UIKeyCommand.inputUpArrow: 0x52,
            UIKeyCommand.inputDownArrow: 0x51, "\r": 0x28, "\u{8}": 0x2A, "\u{7F}": 0x2A]
        keys[UIKeyCommand.inputDelete] = 0x2A
        return keys
    }()
    private lazy var slashKeyCommands: [UIKeyCommand] = Self.slashUsages.keys.map { input in
        let key = UIKeyCommand(input: input, modifierFlags: [], action: #selector(slashShortcut(_:)))
        key.wantsPriorityOverSystemBehavior = true
        return key
    }
    override var keyCommands: [UIKeyCommand]? {
        guard let host = EditorHost.active, host.acceptsDocumentKeyCommands else { return super.keyCommands }
        return (super.keyCommands ?? []) + documentKeyCommands + (host.acceptsSlashKeys ? slashKeyCommands : [])
    }

    @objc private func slashShortcut(_ sender: UIKeyCommand) {
        #if FEI_MOBILE_QA
        if let input = sender.input, let usage = Self.slashUsages[input] { (window as? FeiKeyObservationWindow)?.command(usage) }
        #endif
        guard EditorHost.active?.acceptsSlashKeys == true,
              let input = sender.input, let usage = Self.slashUsages[input] else { return }
        gpui_ios_handle_key_event(gpuiWindow,usage,0,true)
        gpui_ios_handle_key_event(gpuiWindow,usage,0,false)
    }

    @objc private func documentShortcut(_ sender: UIKeyCommand) {
        guard EditorHost.active?.acceptsDocumentKeyCommands == true,
              let ascii = sender.input?.utf8.first else { return }
        let usage: UInt32
        switch ascii {
        case 97...122: usage = UInt32(ascii - 97) + 0x04
        case 49...57: usage = UInt32(ascii - 49) + 0x1E
        case 48: usage = 0x27
        case 46: usage = 0x37
        default: return
        }
        #if FEI_MOBILE_QA
        (window as? FeiKeyObservationWindow)?.command(usage)
        #endif
        if ascii == 122 || ascii == 121 {
            EditorHost.active?.navigationCoordinator?.dispatchUndoNote(redo:ascii == 121 || sender.modifierFlags.contains(.shift))
            return
        }
        let flags = UInt32(sender.modifierFlags.rawValue)
        gpui_ios_handle_key_event(gpuiWindow,usage,flags,true)
        gpui_ios_handle_key_event(gpuiWindow,usage,flags,false)
    }

    func setScrollRoute(_ route: String?) { documentScroll.setRoute(route) }

    var isScrolling: Bool { documentScroll.scrollInProgress }
    var metalLayer: FeiEditorMetalLayer? { controller.view.layer as? FeiEditorMetalLayer }


    #if FEI_LOCAL_PREVIEW || FEI_MOBILE_QA
    var diagnosticScrollOffsets: (native: Double, forwarded: Double, gpui: Double)? {
        documentScroll.diagnosticScrollOffsets
    }
    private(set) var lastDrawableAcquisition = 0.0
    #endif

    required init?(coder: NSCoder) { fatalError("init(coder:) is unsupported") }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard bounds.width > 0, bounds.height > 0 else { return }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        documentScroll.frame = bounds
        documentScroll.layoutCanvas()
        gpui_ios_layout_view(gpuiWindow)
        drawFrame()
        CATransaction.commit()
    }

    #if FEI_MOBILE_QA
    let viewportProbeEnabled = ProcessInfo.processInfo.environment["FEI_QA_WINDOW_CONTINUITY"] == "1"
    private var viewportProbeBuffer = [UInt8](repeating: 0,count: 65536)
    let horizontalScrollProbe: UInt8? = {
        switch ProcessInfo.processInfo.environment["FEI_QA_HORIZONTAL_SCROLL"] {
        case "table": return 0
        case "code": return 1
        case "database": return 2
        case "board": return 3
        default: return nil
        }
    }()
    #endif

    @discardableResult
    func drawFrame(displayInterval: CFTimeInterval? = nil) -> Bool {
        // Layout can also request a frame. While UIKit is moving, use the
        // display link for both the scroll sample and the render submission.
        guard displayInterval != nil || !isScrolling else { return false }
        let insets = EditorHost.active?.editorChromeInsets ?? .zero
        if documentScroll.verticalScrollIndicatorInsets != insets {
            documentScroll.verticalScrollIndicatorInsets = insets
        }
        let metalLayer = metalLayer
        #if FEI_LOCAL_PREVIEW || FEI_MOBILE_QA
        lastDrawableAcquisition = 0
        metalLayer?.lastAcquireMilliseconds = 0
        #endif
        if let displayInterval {
            if let metalLayer, !metalLayer.usesLegacyPhoneScroll,
               !metalLayer.canDrawWithoutQueueing(displayInterval: displayInterval) {
                os_signpost(.event,log: editorFrameLog,name: "Metal Drawable Deferred")
                return true
            }
            documentScroll.applyScrollForFrame()
        }
        if editorFrameLog.signpostsEnabled {
            let signpost = OSSignpostID(log: editorFrameLog)
            os_signpost(.begin,log: editorFrameLog,name: "GPUI Frame",signpostID: signpost)
            _ = gpui_ios_request_frame(gpuiWindow)
            os_signpost(.end,log: editorFrameLog,name: "GPUI Frame",signpostID: signpost)
        } else {
            _ = gpui_ios_request_frame(gpuiWindow)
        }
        #if FEI_LOCAL_PREVIEW || FEI_MOBILE_QA
        lastDrawableAcquisition = metalLayer?.lastAcquireMilliseconds ?? 0
        #endif
        documentScroll.synchronizeLayout()
        #if FEI_MOBILE_QA
        // UIKit can lay out synchronously while a Rust command is still applying.
        // Inspect the finished editor only from a display-link tick.
        if displayInterval != nil, viewportProbeEnabled, !isHidden {
            let count = viewportProbeBuffer.withUnsafeMutableBufferPointer { buffer in
                Int(fei_ios_qa_viewport(buffer.baseAddress, UInt(buffer.count)))
            }
            let value = String(decoding: viewportProbeBuffer.prefix(count),as: UTF8.self)
            if accessibilityValue != value { accessibilityValue = value }
        } else if displayInterval != nil, let horizontalScrollProbe, !isHidden {
            var values = [Float](repeating: 0,count: 5)
            let value = values.withUnsafeMutableBufferPointer { buffer in
                fei_ios_qa_horizontal_scroll(horizontalScrollProbe, buffer.baseAddress)
                    ? "horizontal:" + buffer.map { String($0) }.joined(separator: ",") : ""
            }
            if accessibilityValue != value { accessibilityValue = value }
        }
        #endif
        return false
    }
}

// Give the editor the original touch stream for horizontal scrollers and image
// resize grips. UIKit keeps its usual pop behavior elsewhere.
private final class FeiHorizontalScrollGuard: UIGestureRecognizer, UIGestureRecognizerDelegate {
    private weak var editor: EditorFrameView?

    init(editor: EditorFrameView) {
        self.editor = editor
        super.init(target: nil, action: nil)
        delegate = self
        cancelsTouchesInView = false
        delaysTouchesBegan = false
        delaysTouchesEnded = false
        allowedTouchTypes = [NSNumber(value: UITouch.TouchType.direct.rawValue)]
    }

    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
        editor?.ownsHorizontalDrag(touch) == true
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) { state = .recognized }

    override func canPrevent(_ preventedGestureRecognizer: UIGestureRecognizer) -> Bool { false }
    override func canBePrevented(by preventingGestureRecognizer: UIGestureRecognizer) -> Bool { false }

    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldBeRequiredToFailBy other: UIGestureRecognizer) -> Bool {
        // The split-view sidebar may also own an edge swipe when hidden.
        guard let split = editor?.controller.splitViewController else { return false }
        return other is UIScreenEdgePanGestureRecognizer && other.view === split.viewIfLoaded
    }
}


@MainActor
@_cdecl("fei_ios_home_available")
func feiIOSHomeAvailable() -> Bool {
    guard UIApplication.shared.applicationState == .active, let host = EditorHost.active,
          host.navigationCoordinator?.readyForCloudResume == true,
          host.view.window?.rootViewController?.presentedViewController == nil else { return false }
    return host.navigationController?.transitionCoordinator == nil
}

@_cdecl("fei_ios_library_selection_changed")
func feiIOSLibrarySelectionChanged(_ cloud: Bool, _ channel: UnsafePointer<CChar>) {
    let defaults = UserDefaults.standard
    defaults.set(String(cString: channel), forKey: "FeiNotesCloudChannel")
    defaults.set(cloud ? "cloud" : "local", forKey: "FeiNotesLibraryMode")
}


@_cdecl("fei_ios_edit_panel_kind")
@MainActor func feiIOSEditPanelKind() -> UInt8 { EditorHost.active?.handoffPanelKind ?? 0 }

@_cdecl("fei_ios_resume_format_shortcuts")
@MainActor func feiIOSResumeFormatShortcuts() { EditorHost.active?.resumeFormatShortcuts() }


@_cdecl("fei_ios_handoff_panel_return")
@MainActor func feiIOSHandoffPanelReturn(_ enabled: Bool, _ page: UnsafePointer<CChar>?) {
    EditorHost.handoffPanelReturn = enabled
    EditorHost.handoffPanelPage = page.map { String(cString: $0) }
}

@_cdecl("fei_ios_panel_page")
@MainActor func feiIOSPanelPage(_ bytes: UnsafeMutablePointer<UInt8>?, _ capacity: UInt) -> UInt {
    let panel = EditorHost.active?.editingPanel?.topViewController
    let page = (panel as? FeiEditorControls)?.handoffPage ?? (panel as? FeiObjectForm)?.handoffPage
    guard let bytes,let key = page,key.utf8.count <= Int(capacity) else { return 0 }
    for (index,byte) in key.utf8.enumerated() { bytes[index] = byte }
    return UInt(key.utf8.count)
}

@_cdecl("fei_ios_panel_returns_input")
@MainActor func feiIOSPanelReturnsInput() -> Bool {
    let panel = EditorHost.active?.editingPanel?.viewControllers.first
    if let controls = panel as? FeiEditorControls { return controls.returnsInput }
    return (panel as? FeiObjectForm)?.inputReturn != nil
}

@_cdecl("fei_ios_pasteboard_revision")
@MainActor func feiIOSPasteboardRevision() -> Int64 { Int64(UIPasteboard.general.changeCount) }
