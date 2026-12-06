import UIKit
import SwiftUI

@MainActor
final class FeiEditorControls: UITableViewController, UIAdaptivePresentationControllerDelegate {
    struct Request: Decodable {
        struct Section: Decodable {
            struct Action: Decodable {
                let key: String; let title: String; let enabled: Bool; let checked: Bool; let destructive: Bool
                let panel_kind: String?
                let mixed: Bool?
                let submenu: String?
                let swatch: [CGFloat]?
                let depth: Int?
                let dismiss: Bool?
                let restore_input: Bool?
                let detail: String?
            }
            let key: String?
            let hidden: Bool?
            let title: String
            let actions: [Action]
        }
        let serial: UInt64
        let index_attachments: Bool?
        let index_query: String?
        let row_count: Int?
        let column_count: Int?
        let column_width: Double?
        let title: String
        let done: String
        let resume: String?
        let context: String
        let namespace: String?
        let command: String?
        let close_command: String?
        let initial: String?
        let sections: [Section]
        let toolbar: [Section.Action]?
        let compact: Bool?
        let restore_input_on_close: Bool?
    }
    private static weak var active: FeiEditorControls?
    private static var generation: UInt64 = 0
    private var request: Request
    private var waiting = false
    private var section: String?
    private var palettePage: String?
    static func navigationSnapshot() -> [String:Any]? {
        guard let active, active.viewIfLoaded?.window != nil else { return nil }
        switch active.namespace {
        case "objects": return ["kind":"index","attachments":active.connection.attachmentsOnly,"query":String(active.connection.query.unicodeScalars.prefix(96))]
        default: return nil
        }
    }
    var isCalloutPanel: Bool { request.supportsPanelPage("emoji") }
    var followsBodySelection: Bool { namespace != "objects" }
    private var isEditingPanel: Bool { ["format","insert","table","block","layout","objects","attachments"].contains(namespace) }
    private var namespace: String { request.namespace ?? "table" }
    private var sections: [Request.Section] { request.sections.filter { $0.hidden != true } }

    private var measuredContentHeight: CGFloat?
    var alignedHeight: Int? {
        guard isEditingPanel else { return nil }
        let bottom = viewIfLoaded?.safeAreaInsets.bottom ?? 0
        if section == "emoji" {
            // Reserve space for browsing even when Recent contains a single row.
            let preferred: CGFloat = connection.viewportHeight < 300 ? 184 : 304
            return Int(ceil(preferred + bottom))
        }
        return Int(ceil((measuredContentHeight ?? (namespace == "format" ? 208 : 235)) + bottom))
    }
    private func recordHeight(_ value: CGFloat) {
        guard value.isFinite, value > 44, measuredContentHeight != value else { return }
        measuredContentHeight = value
        DispatchQueue.main.async { [weak self] in
            guard let self, let nav = self.navigationController, nav === EditorHost.active?.editingPanel else { return }
            EditorHost.active?.refreshEditingPanelHeight()
        }
    }
    override func viewSafeAreaInsetsDidChange() {
        super.viewSafeAreaInsetsDidChange()
        if let nav = navigationController, nav === EditorHost.active?.editingPanel {
            EditorHost.active?.refreshEditingPanelHeight()
        }
    }
    var handoffPage: String? { palettePage ?? section }
    var returnsInput: Bool { restoreEditorInput != nil && request.restore_input_on_close != false }
    var handoffKind: UInt8 {
        switch namespace {
        case "format": return 2
        case "layout": return 3
        case "block": return request.close_command == "block-cancel" ? 6 : 3
        case "table": return 4
        default: return 0
        }
    }
    private var restoreEditorInput: (() -> Void)?
    init(_ request: Request, section: String? = nil, restoreInput: (() -> Void)? = nil) { self.request = request; self.section = section; restoreEditorInput = restoreInput; super.init(style: .insetGrouped) }
    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func viewDidLoad() {
        super.viewDidLoad()
        tableView.rowHeight = UITableView.automaticDimension
        tableView.estimatedRowHeight = 48
        view.accessibilityIdentifier = "fei.\(namespace).controls"
        update(request)
    }

    private func update(_ next: Request) {
        request = next
        waiting = false
        if let section, !next.supportsPanelPage(section) { self.section = nil }
        navigationController?.setToolbarHidden(true, animated: false)
        navigationController?.setNavigationBarHidden(isEditingPanel, animated: false)
        if isEditingPanel {
            renderReviewPanel()
        } else {
            title = next.title
            navigationItem.prompt = next.context.isEmpty ? nil : next.context
            navigationItem.rightBarButtonItem = UIBarButtonItem(title: next.done, style: .done, target: self, action: #selector(done))
            navigationItem.rightBarButtonItem?.accessibilityIdentifier = "fei.\(namespace).done"
            tableView.reloadData()
        }
    }

    private var alignedHost: UIHostingController<AnyView>?

    private let connection=PanelConnection()
    func updateUndoAvailability() {
        let value = EditorHost.active?.panelCanUndo == true
        if connection.canUndo != value { connection.canUndo = value }
    }
    private func renderReviewPanel() {
        let serial=request.serial
        let route:PanelRoute
        switch namespace {
        case "format": route = .paragraph
        case "insert": route = .insert
        case "objects": route = .index
        case "attachments": route = .attachments
        case "layout": route = section == "emoji" ? .emoji : request.rootSections.flatMap(\.actions).contains(where:{$0.key=="column-first"}) ? .columns:.callout
        case "block": route = section=="types" ? .paragraph : request.rootSections.contains(where:{$0.key=="range"}) ? .range:.blocks
        default: route = section=="structure" ? .structure : section=="cell-style" ? .cellStyle : section=="styles" ? .paragraph:.table
        }
        connection.preview={ [weak self] in self?.perform($0,serial:serial,preview:true) }
        connection.perform={ [weak self] in self?.perform($0,serial:serial) }
        connection.chooseEmoji = { [weak self] id in
            guard let self, request.serial == serial, section == "emoji", !waiting else { return }
            let direct = request.initial == "emoji"
            if !direct {
                view.endEditing(true)
                setPage(nil)
            }
            send(key: "emoji:" + id, serial: serial, dismiss: direct, restore: direct)
        }
        connection.widthChanged={ [weak self] value,commit in
            guard let self,self.request.serial==serial,!waiting else{return}
                    let command: [String:Any] = ["action":"table-action","selection_serial":serial,
                        "value":(commit ? "width-set:" : "width-live:")+String(value)]
                    if let data = try? JSONSerialization.data(withJSONObject:command),let json = String(data:data,encoding:.utf8) {
                        json.withCString { fei_ios_command($0) }
                    }
        }
        let restoredPalette=section.flatMap {PanelConnection.paletteTitles[$0]}
        let resolvedRoute:PanelRoute = namespace=="table" && restoredPalette != nil ? (section=="text-highlights" ? .paragraph:.cellStyle) : route
        connection.refreshMenu(request,route:resolvedRoute)
        if let restoredPalette {
            palettePage=section
            section=namespace=="table" ? (resolvedRoute == .paragraph ? "styles":"cell-style"):nil
            connection.palette=restoredPalette
        }
        connection.canUndo=EditorHost.active?.panelCanUndo==true
        connection.previousPage=section != nil && request.initial != "emoji"
        connection.height={ [weak self] h in self?.recordHeight(h) }
        connection.back={ [weak self] in self?.setPage(nil) }
        connection.close={ [weak self] in self?.done() }
        connection.resume={ [weak self] in
            guard let self else{return}
            if namespace=="table" {connection.run("edit-cell")} else {resumeTyping()}
        }
        connection.undo={ [weak self] in
            if self?.namespace=="format" {EditorHost.active?.navigationCoordinator?.undoFromFormatPanel()}
            else if self?.isCalloutPanel == true {EditorHost.active?.navigationCoordinator?.undoFromCalloutPanel()}
            else {EditorHost.active?.navigationCoordinator?.undoPanelEdit()}
        }
        connection.paletteChanged={ [weak self] in self?.palettePage=$0 }
        connection.go={ [weak self] page in
            guard let self else{return}
            switch page {
            case .link:connection.run("link")
            case .emoji:setPage("emoji")
            case .cellStyle:setPage("cell-style")
            case .structure:setPage("structure")
            case .paragraph:setPage(namespace=="block" ? "types":"styles")
            case .range:connection.run("range")
            case .insert:connection.run("add-below")
            default:break
            }
        }
        connection.viewportHeight=EditorHost.active?.availablePanelViewportHeight ?? navigationController?.parent?.view.bounds.height ?? view.window?.bounds.height ?? 600
        let content=AnyView(ApprovedPanel(connection:connection))
        if let host = alignedHost {
            host.rootView = content
        } else {
            let host = UIHostingController(rootView: content)
            addChild(host)
            host.safeAreaRegions = []
            host.view.backgroundColor = .clear
            tableView.tableHeaderView = host.view
            host.didMove(toParent:self)
            alignedHost = host
        }
        tableView.contentInsetAdjustmentBehavior = .never
        tableView.backgroundColor = .systemBackground
        tableView.insetsContentViewsToSafeArea = false
        tableView.isScrollEnabled = false
        sizeAlignedHeader()
        if isCalloutPanel { EditorHost.active?.refreshEditingPanelHeight() }
    }

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        navigationController?.setNavigationBarHidden(isEditingPanel,animated:false)
    }

    private func sizeAlignedHeader() {
        guard let host=alignedHost,tableView.bounds.width > 0 else { return }
        let size = CGSize(width:tableView.bounds.width,height:max(0,tableView.bounds.height-tableView.safeAreaInsets.bottom))
        guard host.view.frame.size != size else { return }
        host.view.frame = CGRect(origin:.zero,size:size)
        tableView.tableHeaderView=host.view
    }

    private func setPage(_ next: String?) {
        if section == "emoji" { view.endEditing(true) }
        connection.query = ""
        section = next
        palettePage = nil
        connection.palette=nil
        renderReviewPanel()
        tableView.setContentOffset(.zero, animated: false)
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        if alignedHost != nil { sizeAlignedHeader() }
        if let h = EditorHost.active?.availablePanelViewportHeight, h > 0 {
            EditorHost.active?.fitSearchResults(self, compact: section == "emoji", available: h)
            if section == "emoji", abs(connection.viewportHeight - h) > 1 {
                let changedSizeClass = (connection.viewportHeight < 300) != (h < 300)
                connection.viewportHeight = h
                connection.objectWillChange.send()
                if changedSizeClass { EditorHost.active?.refreshEditingPanelHeight() }
            }
        }
    }

    private func closeControls(completion: @escaping () -> Void) {
        if let nav = navigationController,EditorHost.active?.editingPanel === nav {
            EditorHost.active?.dismissEditingPanel(nav,completion:completion)
        } else { dismiss(animated: true,completion: completion) }
    }
    @objc private func resumeTyping() {
        let resume = restoreEditorInput ?? EditorHost.active?.navigationCoordinator?.captureEditorInputReturn(force: true)
        Self.generation &+= 1
        Self.active = nil
        closeControls { self.notifyClose(); resume?() }
    }

    @objc private func done() {
        Self.generation &+= 1
        Self.active = nil
        closeControls { self.notifyClose(); self.restoreInput() }
    }

    private func restoreInput(requested: Bool = false) {
        let restore = restoreEditorInput
        restoreEditorInput = nil
        if requested || request.restore_input_on_close != false { restore?() }
    }
    private func notifyClose() {
        guard let command = request.close_command,let data = try? JSONSerialization.data(withJSONObject: ["action":command,"selection_serial":request.serial]),let json = String(data: data,encoding: .utf8) else { return }
        json.withCString { fei_ios_command($0) }
    }
    func presentationControllerDidDismiss(_ presentationController: UIPresentationController) {
        Self.generation &+= 1; Self.active = nil
        notifyClose(); restoreInput()
    }

    private static func configureDetents(_ navigation: UINavigationController, compact: Bool, animated: Bool) {
        guard let sheet = navigation.sheetPresentationController else { return }
        let update = {
            sheet.detents = compact ? [.medium(),.large()] : [.large()]
            sheet.selectedDetentIdentifier = compact ? .medium : .large
        }
        if animated { sheet.animateChanges(update) } else { update() }
    }

    static func enqueue(_ request: Request) {
        let returnInput = EditorHost.handoffPanelReturn
        let initial = (EditorHost.handoffPanelPage ?? request.initial).flatMap { key in
            request.supportsPanelPage(key) ? key : nil
        }
        generation &+= 1
        let current = generation
        DispatchQueue.main.async {
            guard generation == current else { return }
            if let active,active.namespace == (request.namespace ?? "table"),let navigation = active.navigationController,navigation.presentingViewController != nil || navigation === EditorHost.active?.editingPanel {
                if (active.request.compact == true) != (request.compact == true) {
                    configureDetents(navigation,compact: request.compact == true,animated: true)
                }
                if active.section == "emoji" && initial == nil {
                    active.view.endEditing(true)
                    active.section = nil
                    active.connection.query = ""
                }
                if let initial { active.section = initial }
                active.update(request)
                return
            }
            guard let host = EditorHost.active?.navigationController?.topViewController else { return }
            let prior = EditorHost.active?.editingPanel?.topViewController as? FeiEditorControls
            let restore = (request.initial == "emoji" || ["format","insert","block","table"].contains(request.namespace ?? "table"))
                ? EditorHost.active?.navigationCoordinator?.captureEditorInputReturn(force: returnInput || prior?.returnsInput == true) : nil
            host.view.endEditing(true)
            let present = {
                guard generation == current else { return }
                let controller = FeiEditorControls(request,section: initial,restoreInput: restore)
                active = controller
                controller.connection.attachmentsOnly = request.index_attachments ?? false
                controller.connection.query = request.index_query ?? ""
                let navigation = UINavigationController(rootViewController: controller)
                navigation.overrideUserInterfaceStyle = EditorHost.active?.navigationCoordinator?.interfaceAppearance ?? .unspecified
                navigation.navigationBar.accessibilityIdentifier = "fei.\(request.namespace ?? "table").navigation"
                if controller.isEditingPanel {
                    if EditorHost.active?.attachEditingPanel(navigation) != true {
                        active = nil
                        controller.notifyClose()
                        controller.restoreInput()
                    }
                    return
                }
                configureDetents(navigation,compact: request.compact == true,animated: false)
                navigation.sheetPresentationController?.prefersGrabberVisible = true
                navigation.presentationController?.delegate = controller
                host.present(navigation,animated: true) { navigation.presentationController?.delegate = controller }
            }
            if let previous = host.presentedViewController { previous.dismiss(animated: true,completion: present) }
            else { present() }
        }
    }

    static func invalidate() {
        generation &+= 1
        if let nav = active?.navigationController, nav === EditorHost.active?.editingPanel {
            EditorHost.active?.removeEditingPanel(nav)
        } else { active?.closeControls {} }
        active = nil
    }

    override func numberOfSections(in tableView: UITableView) -> Int { isEditingPanel ? 0 : sections.count }
    override func tableView(_ tableView: UITableView,numberOfRowsInSection section: Int) -> Int { sections[section].actions.count }
    override func tableView(_ tableView: UITableView,titleForHeaderInSection section: Int) -> String? { sections[section].title }
    override func tableView(_ tableView: UITableView,cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let action = sections[indexPath.section].actions[indexPath.row]
        let cell = UITableViewCell(style: .default,reuseIdentifier: nil)
        var content = cell.defaultContentConfiguration()
        content.text = action.title
        content.secondaryText = action.detail
        content.textProperties.font = .preferredFont(forTextStyle: .body)
        content.textProperties.adjustsFontForContentSizeCategory = true
        content.textProperties.numberOfLines = 0
        content.directionalLayoutMargins.leading += CGFloat(min(8,max(0,action.depth ?? 0))) * 14
        content.textProperties.color = !action.enabled || waiting ? .tertiaryLabel : action.destructive ? .systemRed : .label
        if let color = action.swatch,color.count == 4 {
            content.image = UIImage(systemName: "circle.fill")
            content.imageProperties.tintColor = UIColor(red: color[0],green: color[1],blue: color[2],alpha: color[3])
        }
        cell.contentConfiguration = content
        cell.accessoryType = action.submenu != nil ? .disclosureIndicator : action.checked ? .checkmark : .none
        if action.checked { cell.accessibilityTraits.insert(.selected) }
        cell.accessibilityIdentifier = "fei.\(namespace).\(action.key)"
        cell.isUserInteractionEnabled = action.enabled && !waiting
        if !cell.isUserInteractionEnabled { cell.accessibilityTraits.insert(.notEnabled) }
        return cell
    }
    override func tableView(_ tableView: UITableView,didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath,animated: true)
        let action = sections[indexPath.section].actions[indexPath.row]
        perform(action, serial: request.serial)
    }
    private func perform(_ action: Request.Section.Action, serial: UInt64, preview: Bool = false) {
        guard request.serial == serial, action.enabled, !waiting else { return }
        if let section = action.submenu {
            guard request.panelSection(section) != nil else { return }
            setPage(section)
            return
        }
        send(key: preview ? "preview|" + action.key : action.key, serial: serial,
             dismiss: action.dismiss == true, restore: action.restore_input == true)
    }

    private func send(key: String, serial: UInt64, dismiss: Bool, restore: Bool) {
        waiting = true
        let command: [String: Any] = ["action":request.command ?? "table-action","value":key,"selection_serial":serial]
        guard let data = try? JSONSerialization.data(withJSONObject: command),let json = String(data: data,encoding: .utf8) else { return }
        let perform = { json.withCString { fei_ios_command($0) } }
        let takesOverPanel = (key == "link" && ["format","insert"].contains(namespace))
            || (namespace == "block" && ["table","add-below"].contains(key))

        if takesOverPanel, EditorHost.active?.editingPanel === navigationController {
            // Preserve the original input return until the destination takes over the dock.
            perform()
        } else if dismiss || (namespace == "block" && key == "comment-block") {
            // Block comments hand off to their composer without a follow-up block request.
            Self.generation &+= 1
            Self.active = nil
            closeControls {
                perform()
                if restore { self.restoreInput(requested: true) }
            }
        } else { perform() }
    }
}

@_cdecl("fei_ios_document_navigation")
@MainActor func feiIOSDocumentNavigation(_ bytes: UnsafeMutablePointer<UInt8>, _ capacity: Int) -> Int {
    guard let snapshot = FeiEditorControls.navigationSnapshot(),
          let data = try? JSONSerialization.data(withJSONObject: snapshot), data.count <= capacity else { return 0 }
    data.copyBytes(to: bytes,count: data.count)
    return data.count
}

@_cdecl("fei_ios_present_table_controls")
@MainActor
func feiIOSPresentTableControls(_ json: UnsafePointer<CChar>) {
    guard let request = try? JSONDecoder().decode(FeiEditorControls.Request.self,from: Data(String(cString: json).utf8)) else { return }
    FeiEditorControls.enqueue(request)
}

@_cdecl("fei_ios_dismiss_table_controls")
@MainActor
func feiIOSDismissTableControls() { FeiEditorControls.invalidate() }

@_cdecl("fei_ios_present_format_controls")
@MainActor
func feiIOSPresentFormatControls(_ json: UnsafePointer<CChar>) {
    guard let request = try? JSONDecoder().decode(FeiEditorControls.Request.self,from: Data(String(cString: json).utf8)) else { return }
    FeiEditorControls.enqueue(request)
}
