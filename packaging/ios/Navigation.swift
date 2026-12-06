import UIKit

struct FeiNavigationState: Decodable, Equatable, Sendable {
    struct Listing: Decodable, Equatable, Sendable {
        let shared_origin: Int?
        let favorite_count: Int?
        struct Row: Decodable, Equatable, Sendable { let id:String; let title:String; let summary:String; let folder:Bool; let pinned:Bool; let reorderable:Bool; let shared_badge:Bool; let shared_folder:Bool; let clipper_destination:Bool?; let unread_update:Bool }
        struct Selection: Decodable,Equatable,Sendable { let serial:UInt64; let ids:[String]; let selected:[String]; let limit:Int; let can_move:Bool; let moving:Bool }
        let kind:String; let can_select:Bool; let can_sort:Bool; let can_reorder:Bool; let shared_create:Bool; let sort_rule:String; let folders_first:Bool?; let shared_count:Int; let selection:Selection?; let notice_kind:String?
        let interface_size:String; let notice:String?; let scope:String; let query:String; let tab:Int; let tabs:Bool; let shared_available:Bool; let header_detail:String?; let empty:String; let rows:[Row]
    }
    struct Browser: Decodable,Equatable,Sendable { let folder:String?; let favorites:Bool; let shared:Bool; let personal:Bool; let can_create:Bool; let title:String; let path:[Route]; let listing:Listing }
    struct QA: Decodable,Equatable,Sendable {
        struct Pos: Decodable,Equatable,Sendable { let block:UInt64; let offset:Int }
        struct Selection: Decodable,Equatable,Sendable { let anchor:Pos; let head:Pos }
        let draft:Bool; let generation:UInt64; let title:String; let body:String; let selection:Selection; let scroll:String; let board:String?
    }
    let qa: QA?
    let browser: Browser?
    let settings: FeiSettingsState?
    let restore_shared_sync: Bool
    let local_history: LocalHistory?
    struct SharedOpening: Decodable, Equatable, Sendable { let message: String; let loading: Bool; let retry: String?; let back: String }
    let sharing_title: String?
    struct SharingToast: Decodable, Equatable, Sendable {
        let id: UUID
        let kind: String
        let message: String
    }
    let sharing_toast: SharingToast?
    struct Notice: Decodable, Equatable, Sendable { let kind: String; let message: String }
    let editor_notice: Notice?
    struct HandoffNotice: Decodable, Equatable, Sendable { let message: String; let retry: String? }
    let handoff_notice: HandoffNotice?
    let folder_access: Bool
    let document_needs_attention: Bool
    let conflict_review: Bool

    // Conflict controls precede the scroll view that normally insets the editor content.
    var editorOverlapsChrome: Bool {
        (board_open || (["note","history-preview"].contains(kind) && !objectWorkspaceOpen)) && !find_active && !document_needs_attention
    }
    let shared_opening: SharedOpening?
    struct SharedSync: Decodable, Equatable, Sendable {
        let title: String; let scope: String; let detail: String; let rows: [[String]]
        let attention: Bool; let action: String?
    }
    let shared_sync: SharedSync?
    let slash_available: Bool
    struct SlashRow: Decodable, Equatable, Sendable {
        struct Item: Decodable, Equatable, Sendable { let index: Int; let title: String; let selected: Bool }
        let scope: String
        let items: [Item]
    }
    let can_undo: Bool?
    let slash_row: SlashRow?
    let slash_open: Bool
    struct InlineFormat: Decodable, Equatable, Sendable {
        enum Mode: String, Decodable, Sendable { case paragraph, text }
        let mode: Mode
        let active: [String]
        let mixed: [String]?
    }
    let inline_format: InlineFormat?
    let composing_text: Bool
    let listing: Listing?
    let editor_scope:String
    let reading:Bool
    let write_allowed:Bool
    let block_actions:Bool
    let block_selected:Bool
    struct BlockRange: Decodable, Equatable, Sendable { let count: Int; let up: Bool; let down: Bool }
    let block_range: BlockRange?
    let find_active:Bool
    let database: FeiDatabase?
    let comments_unread:Bool
    let comments_available:Bool
    let embedded_table_source:String?
    var canShareOpenObject: Bool { database == nil || shared_session || items.first(where: { $0.id == current })?.menu_shareable == true }
    var databaseActionsAvailable: Bool { kind == "note" && !document_needs_attention && !busy && !conflict_review && (embedded_table_open || database?.views.isEmpty == false) }
    let embedded_table_open:Bool
    let board_open:Bool
    var objectWorkspaceOpen: Bool { board_open || embedded_table_open || database != nil }
    let standalone_board_open:Bool
    struct Route: Decodable, Equatable, Sendable {
        let key: String
        let title: String
    }
    struct Item: Decodable, Equatable, Sendable {
        let id: String
        let title: String
        let parent: String?
        let folder: Bool
        let board: Bool
        let pinned: Bool
        let starred: Bool
        let trashed: Bool
        let shared: Bool
        let owned: Bool
        let offline_recovery: Bool
        let personal: Bool
        let inherited_share: Bool
        let share_end: String?
        let menu_root: String?
        let menu_writable: Bool
        let menu_shareable: Bool
        let menu_copyable: Bool
    }
    struct Confirmation: Decodable, Equatable, Sendable {
        struct Version: Decodable, Equatable, Sendable { let sequence: Int64; let time: String; let preview: String }
        let versions: [Version]?
        let selected_version: Int64?
        let serial: UInt64
        let title: String
        let message: String
        let action: String
        let danger: Bool
        let choice: String?
        let choice_on: Bool
        let save_failed: Bool
        let enable_cloud: Bool
        let above_document_sheet: Bool
    }
    struct Reorder: Decodable, Equatable, Sendable {
        struct Item: Decodable, Equatable, Sendable { let id:String; let title:String; let folder:Bool; let pinned:Bool }
        let serial:UInt64; let response:UInt64; let title:String; let prompt:String; let done:String; let saving:Bool; let items:[Item]
    }
    struct Information: Decodable, Equatable, Sendable { let serial:UInt64; let note:String; let title:String; let message:String; let done:String }
    let information: Information?
    let can_reorder: Bool
    let reorder: Reorder?
    let revision: UInt64
    let confirmation: Confirmation?
    let routes: [Route]
    let items: [Item]
    let current: String?
    let busy: Bool
    let cloud_history: Bool
    let cloud_start_pending: Bool
    let cloud_active: Bool
    let shared_session: Bool
    let document_shared: Bool
    let editing_collaborators: [String]
    let document_theme: String?
    let document_theme_choices: [[String]]
    let author_highlights: Bool?
    let comment_markers: Bool?
    let can_create: Bool
    let can_edit: Bool
    let table_active: Bool
    let image_target: String?
    let image_croppable: Bool
    let existing_link: Bool?
    let enclosing_container: String?
    let callout_emoji: String?
    let callout_emoji_picker_open: Bool?
    let context_object: String?
    struct ObjectShortcutState: Decodable, Equatable, Sendable {
        let duration_minutes: Int?
        let code_source: Bool?
        let code_wrap: Bool?
        let code_folded: Bool?
        let can_export: Bool?
    }
    let object_shortcut_state: ObjectShortcutState?
    let has_code: Bool
    let appearance: String
    let theme: FeiMobileTheme?
    let creation_ack: UInt64?
    let kind: String
    let title: String
    let labels: [String: String]
}

// UIKit lays out and draws the bar items. Only their status marks use the item's frame.
final class FeiMarkedBarItem: UIBarButtonItem {
    var markTint: UIColor?
    weak var hostingBar: UINavigationBar?
    override var isEnabled: Bool {
        didSet { if oldValue != isEnabled,mark != nil { hostingBar?.setNeedsLayout() } }
    }
    var mark: FeiBarMark.Kind? {
        didSet { if oldValue != mark { hostingBar?.setNeedsLayout() } }
    }
}

final class FeiBarMark: UIView {
    enum Kind { case online, unread, warning }
    let kind: Kind

    init(_ kind: Kind) {
        self.kind = kind
        let size: CGFloat = kind == .warning ? 10 : 4
        super.init(frame: CGRect(x: 0,y: 0,width: size,height: size))
        isUserInteractionEnabled = false
        isAccessibilityElement = false
        if kind != .warning {
            layer.cornerRadius = size / 2
            backgroundColor = tintColor
        } else {
            let glyph = UIImageView(image: UIImage(systemName: "exclamationmark.circle.fill"))
            glyph.frame = bounds
            glyph.contentMode = .scaleAspectFit
            addSubview(glyph)
        }
    }
    required init?(coder: NSCoder) { fatalError("init(coder:) is unsupported") }
    override func tintColorDidChange() {
        super.tintColorDidChange()
        if kind != .warning { backgroundColor = tintColor }
    }
}

final class FeiDocumentNavigationBar: UINavigationBar {
    static func navigationController(root: UIViewController) -> UINavigationController {
        let navigation = UINavigationController(navigationBarClass: FeiDocumentNavigationBar.self,toolbarClass: nil)
        navigation.setViewControllers([root],animated: false)
        return navigation
    }

    private let online = FeiBarMark(.online)
    private let unread = FeiBarMark(.unread)
    private let warning = FeiBarMark(.warning)

    override func layoutSubviews() {
        super.layoutSubviews()
        var visible: [FeiBarMark] = []
        for case let item as FeiMarkedBarItem in topItem?.rightBarButtonItems ?? [] {
            item.hostingBar = self
            guard let kind = item.mark,!item.isHidden else { continue }
            guard let frame = item.frame(in: self),!frame.isEmpty,frame.intersects(bounds) else { continue }
            let mark: FeiBarMark
            switch kind { case .online: mark = online; case .unread: mark = unread; case .warning: mark = warning }
            let trailing: CGFloat = effectiveUserInterfaceLayoutDirection == .rightToLeft ? -1 : 1
            let offset = min(frame.width / 2 - mark.bounds.width / 2,kind == .warning ? 13 : 16)
            let scale = traitCollection.displayScale
            let x = frame.midX + trailing * offset - mark.bounds.midX
            let y = frame.midY - 9 - mark.bounds.midY
            mark.frame.origin = CGPoint(x: (x * scale).rounded() / scale,y: (y * scale).rounded() / scale)
            mark.tintColor = item.markTint ?? item.tintColor
            mark.alpha = item.isEnabled ? 1 : 0.35
            if mark.superview !== self { addSubview(mark) }
            visible.append(mark)
        }
        for mark in [online,unread,warning] where mark.superview === self && !visible.contains(mark) { mark.removeFromSuperview() }
    }
}

class FeiRouteController: UIViewController {
    override var canBecomeFirstResponder: Bool { routeKey.hasPrefix("note:") }
    override var keyCommands: [UIKeyCommand]? {
        guard canBecomeFirstResponder, navigationController?.topViewController === self,
              EditorHost.active?.navigationCoordinator?.canNavigateDocument == true else { return super.keyCommands }
        let find = UIKeyCommand(input: "f", modifierFlags: .command, action: #selector(find(_:)))
        find.wantsPriorityOverSystemBehavior = true
        return (super.keyCommands ?? []) + [find]
    }
    override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
        if action == #selector(find(_:)) {
            return canBecomeFirstResponder && navigationController?.topViewController === self
                && presentedViewController == nil && EditorHost.active?.navigationCoordinator?.canNavigateDocument == true
        }
        return super.canPerformAction(action, withSender: sender)
    }
    override func find(_ sender: Any?) {
        guard presentedViewController == nil, EditorHost.active?.editorHasMarkedText == false else { return }
        EditorHost.active?.navigationCoordinator?.openDocumentNavigation("find")
    }
    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        if canBecomeFirstResponder, presentedViewController == nil,
           let window = view.window, !containsFocusedView(window) { becomeFirstResponder() }
    }
    private func containsFocusedView(_ view: UIView) -> Bool {
        view.isFirstResponder || view.subviews.contains(where: containsFocusedView)
    }
    var isWorkspaceBrowser = false
    var routeKey = "notes"
    var frozenContent: UIView?
    var databaseController: FeiDatabaseController?
    var notesList: FeiNotesListController?
    var settingsList: FeiSettingsController?
    struct BarIdentity: Equatable { let kind:String; let scope:String; let shared:Bool; let editing:Bool; let reading:Bool; let writeAllowed:Bool; let typing:Bool; let blockSelected:Bool; let blockRange:FeiNavigationState.BlockRange?; let expanded:Bool; let compactTools:Bool; let topTools:Bool; let toolIDs:[String]; let inlineFormat:FeiNavigationState.InlineFormat.Mode?; let composing:Bool; let comments:Bool; let unreadReplies:Bool; let board:Bool; let embeddedTable:Bool; let embeddedSource:String?; let canShare:Bool; let databaseScope:String?; let databaseModeAllowed:Bool; let databaseActionsAvailable:Bool; let collaborators:[String]; let appearance:String; let theme:FeiMobileTheme?; let labels:[String:String] }
    var barIdentity: BarIdentity?
    var overlapsChrome = false
    var clearBoardNavigation = false
    var chromeTheme: FeiMobileTheme?
    private var sharedOpening: UIStackView?
    private let openingSpinner = UIActivityIndicatorView(style: .medium)
    private let openingMessage = UILabel()
    private let openingRetry = UIButton(type: .system)
    private let openingBack = UIButton(type: .system)
    var hasNativeContent: Bool { databaseController != nil || settingsList?.view.isHidden == false || notesList?.view.isHidden == false || sharedOpening?.isHidden == false }

    @discardableResult
    func configureNavigationTitleMode() -> Bool {
        let large = isWorkspaceBrowser || ["notes","shared","favorites","shared-library"].contains(routeKey) || routeKey.hasPrefix("folder:")
        let mode: UINavigationItem.LargeTitleDisplayMode = large ? .always : .never
        if navigationItem.largeTitleDisplayMode != mode { navigationItem.largeTitleDisplayMode = mode }
        return large
    }

    func updateSharedOpening(_ state: FeiNavigationState, coordinator: FeiNavigationCoordinator) {
        guard let opening = state.shared_opening else {
            sharedOpening?.isHidden = true
            openingSpinner.stopAnimating()
            return
        }
        if sharedOpening == nil {
            openingMessage.font = .preferredFont(forTextStyle: .body)
            openingMessage.adjustsFontForContentSizeCategory = true
            openingMessage.textColor = .secondaryLabel
            openingMessage.textAlignment = .center
            openingMessage.numberOfLines = 0
            openingMessage.accessibilityIdentifier = "fei.shared-opening"
            openingRetry.accessibilityIdentifier = "fei.shared-opening.retry"
            openingBack.accessibilityIdentifier = "fei.shared-opening.back"
            openingBack.addAction(UIAction { [weak coordinator] _ in coordinator?.send("back") }, for: .touchUpInside)
            let stack = UIStackView(arrangedSubviews: [openingSpinner, openingMessage, openingRetry, openingBack])
            stack.axis = .vertical
            stack.alignment = .center
            stack.spacing = 12
            stack.translatesAutoresizingMaskIntoConstraints = false
            view.addSubview(stack)
            let guide = view.safeAreaLayoutGuide
            NSLayoutConstraint.activate([
                stack.centerXAnchor.constraint(equalTo: guide.centerXAnchor),
                stack.centerYAnchor.constraint(equalTo: guide.centerYAnchor),
                stack.leadingAnchor.constraint(greaterThanOrEqualTo: guide.leadingAnchor, constant: 24),
                stack.trailingAnchor.constraint(lessThanOrEqualTo: guide.trailingAnchor, constant: -24),
            ])
            sharedOpening = stack
        }
        sharedOpening?.isHidden = false
        openingMessage.text = opening.message
        if opening.loading { openingSpinner.startAnimating() } else { openingSpinner.stopAnimating() }
        openingRetry.isHidden = opening.retry == nil
        openingRetry.setTitle(opening.retry, for: .normal)
        openingRetry.addAction(UIAction(identifier: UIAction.Identifier("shared-open-retry")) { [weak coordinator, scope = state.editor_scope] _ in
            coordinator?.send("shared-open-retry", scope: scope)
        }, for: .touchUpInside)
        openingBack.setTitle(opening.back, for: .normal)
    }

    func updateListing(_ listing: FeiNavigationState.Listing?,labels: [String:String],busy: Bool,coordinator: FeiNavigationCoordinator,selectedNote: String? = nil) {
        guard let listing else {
            if let notesList,!notesList.view.isHidden {
                notesList.deactivate()
                if settingsList?.view.isHidden != false { setContentScrollView(nil,for: .all) }
            }
            return
        }
        if isWorkspaceBrowser { view.backgroundColor = coordinator.theme.workspaceListColor }
        configureNavigationTitleMode()
        if notesList == nil {
            let list = FeiNotesListController(coordinator: coordinator,theme: coordinator.theme)
            list.browsesWorkspace = isWorkspaceBrowser
            let usesSafeWidth = isWorkspaceBrowser || listing.kind == "trash"
            addChild(list); list.view.translatesAutoresizingMaskIntoConstraints = false; view.addSubview(list.view)
            NSLayoutConstraint.activate([list.view.topAnchor.constraint(equalTo: view.topAnchor),list.view.bottomAnchor.constraint(equalTo: view.bottomAnchor),list.view.leadingAnchor.constraint(equalTo: usesSafeWidth ? view.safeAreaLayoutGuide.leadingAnchor : view.leadingAnchor),list.view.trailingAnchor.constraint(equalTo: usesSafeWidth ? view.safeAreaLayoutGuide.trailingAnchor : view.trailingAnchor)])
            list.didMove(toParent: self); notesList = list
            setContentScrollView(list.visibleScrollView,for: .all)
        }
        guard let notesList else { return }
        if notesList.view.isHidden { setContentScrollView(notesList.visibleScrollView,for: .all) }
        notesList.view.isHidden = false
        notesList.update(listing,labels: labels,busy: busy,canCompose: coordinator.showsComposeShortcut,theme: coordinator.theme,selectedNote: selectedNote)
    }

    func updateSettings(_ settings:FeiSettingsState?,busy:Bool,coordinator:FeiNavigationCoordinator) {
        guard let settings else {
            if let settingsList,!settingsList.view.isHidden {
                settingsList.deactivate()
                if notesList?.view.isHidden != false { setContentScrollView(nil,for: .all) }
            }
            return
        }
        configureNavigationTitleMode()
        if settingsList == nil {
            let list = FeiSettingsController(coordinator: coordinator)
            addChild(list); list.view.translatesAutoresizingMaskIntoConstraints = false; view.addSubview(list.view)
            NSLayoutConstraint.activate([list.view.topAnchor.constraint(equalTo: view.topAnchor),list.view.bottomAnchor.constraint(equalTo: view.bottomAnchor),list.view.leadingAnchor.constraint(equalTo: view.leadingAnchor),list.view.trailingAnchor.constraint(equalTo: view.trailingAnchor)])
            list.didMove(toParent: self); settingsList = list
            setContentScrollView(list.tableView,for: .all)
        }
        guard let settingsList else { return }
        if settingsList.view.isHidden { setContentScrollView(settingsList.tableView,for: .all) }
        settingsList.view.isHidden = false
        settingsList.update(settings,busy: busy,theme: coordinator.theme)
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        registerForTraitChanges([UITraitHorizontalSizeClass.self,UITraitPreferredContentSizeCategory.self]) { (controller: FeiRouteController,_) in
            controller.configureNavigationTitleMode()
        }
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        EditorHost.active?.refreshEditorToolbarKeyboard()
        EditorHost.active?.refreshEditorLayout()
        EditorHost.active?.navigationCoordinator?.refreshLayoutControls()
    }

    override func viewWillTransition(to size: CGSize, with coordinator: UIViewControllerTransitionCoordinator) {
        super.viewWillTransition(to: size,with: coordinator)
        coordinator.animate(alongsideTransition: { _ in EditorHost.active?.findCoordinator?.updateNavigation(for: size) })
    }

    func applyTheme(_ theme: FeiMobileTheme) {
        view.tintColor = theme.accentColor
        view.backgroundColor = isWorkspaceBrowser ? theme.workspaceListColor : hasNativeContent ? theme.listColor : theme.paperColor
        notesList?.applyTheme(theme)
        settingsList?.applyTheme(theme)
    }

    func freezeContent() {
        frozenContent?.removeFromSuperview()
        guard let image = view.snapshotView(afterScreenUpdates: false) else { return }
        image.frame = view.bounds
        image.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        image.isUserInteractionEnabled = false
        frozenContent = image
        view.addSubview(image)
    }

    func thawContent() {
        frozenContent?.removeFromSuperview()
        frozenContent = nil
    }
}

@MainActor
private final class FeiShareOverviewController: UIViewController {
    private let stack = UIStackView()
    private let scroll = UIScrollView()
    private var names: [String]
    private var showsPeople = false
    private let labels: [String:String]
    private let manage: () -> Void

    init(names: [String], labels: [String:String], manage: @escaping () -> Void) {
        self.names = names
        self.labels = labels
        self.manage = manage
        super.init(nibName: nil,bundle: nil)
    }
    required init?(coder: NSCoder) { nil }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        view.accessibilityIdentifier = "fei.share.overview"
        view.accessibilityViewIsModal = true
        scroll.translatesAutoresizingMaskIntoConstraints = false
        stack.translatesAutoresizingMaskIntoConstraints = false
        stack.axis = .vertical
        stack.spacing = 4
        view.addSubview(scroll)
        scroll.addSubview(stack)
        NSLayoutConstraint.activate([
            scroll.topAnchor.constraint(equalTo: view.topAnchor),
            scroll.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            scroll.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            stack.topAnchor.constraint(equalTo: scroll.contentLayoutGuide.topAnchor,constant: 10),
            stack.bottomAnchor.constraint(equalTo: scroll.contentLayoutGuide.bottomAnchor,constant: -10),
            stack.leadingAnchor.constraint(equalTo: scroll.contentLayoutGuide.leadingAnchor,constant: 12),
            stack.trailingAnchor.constraint(equalTo: scroll.contentLayoutGuide.trailingAnchor,constant: -12),
            stack.widthAnchor.constraint(equalTo: scroll.frameLayoutGuide.widthAnchor,constant: -24)
        ])
        render()
    }

    func updateNames(_ names: [String]) {
        guard self.names != names else { return }
        self.names = names
        if isViewLoaded { render() }
    }

    private func text(_ string: String, style: UIFont.TextStyle) -> UILabel {
        let label = UILabel()
        label.text = string
        label.font = .preferredFont(forTextStyle: style)
        label.adjustsFontForContentSizeCategory = true
        label.numberOfLines = 0
        return label
    }

    private func row(_ key: String, id: String, action: @escaping () -> Void) -> UIButton {
        var configuration = UIButton.Configuration.plain()
        configuration.title = labels[key]
        configuration.baseForegroundColor = .label
        configuration.titleLineBreakMode = .byWordWrapping
        configuration.contentInsets = NSDirectionalEdgeInsets(top: 6,leading: 8,bottom: 6,trailing: 8)
        let button = UIButton(configuration: configuration,primaryAction: UIAction { _ in action() })
        button.accessibilityIdentifier = id
        button.contentHorizontalAlignment = .leading
        button.heightAnchor.constraint(greaterThanOrEqualToConstant: 44).isActive = true
        return button
    }

    private func showPeople(_ show: Bool) {
        showsPeople = show
        render()
        scroll.setContentOffset(.zero,animated: false)
        let header = stack.arrangedSubviews.first as? UIStackView
        UIAccessibility.post(notification: .screenChanged,argument: header?.arrangedSubviews.first { $0 is UILabel })
    }

    private func makeHeader() -> UIView {
        let title = text(labels[showsPeople ? "online-collaborators" : "already-shared"] ?? "",style: .headline)
        title.accessibilityTraits.insert(.header)
        let header = UIStackView()
        header.alignment = .center
        header.spacing = 4
        if showsPeople {
            header.addArrangedSubview(headerButton("chevron.backward",label: "back",id: "fei.share.online.back") { [weak self] in
                self?.showPeople(false)
            })
        }
        header.addArrangedSubview(title)
        header.addArrangedSubview(headerButton("xmark",label: "close-share-overview",id: "fei.share.overview.close") { [weak self] in
            self?.dismiss(animated: true)
        })
        return header
    }

    private func headerButton(_ symbol: String,label: String,id: String,action: @escaping () -> Void) -> UIButton {
        var configuration = UIButton.Configuration.plain()
        configuration.image = UIImage(systemName: symbol,withConfiguration: UIImage.SymbolConfiguration(pointSize: 13,weight: .semibold))
        configuration.baseForegroundColor = .secondaryLabel
        let button = UIButton(configuration: configuration,primaryAction: UIAction { _ in action() })
        button.accessibilityLabel = labels[label]
        button.accessibilityIdentifier = id
        NSLayoutConstraint.activate([button.widthAnchor.constraint(equalToConstant: 44),button.heightAnchor.constraint(equalToConstant: 44)])
        return button
    }

    private func avatar(_ name: String,index: Int,size: CGFloat) -> UIView {
        let colors: [UIColor] = [.systemBlue,.systemPurple,.systemTeal,.systemOrange]
        let badge = UIView()
        badge.backgroundColor = colors[index % colors.count].withAlphaComponent(0.22)
        badge.layer.cornerRadius = size / 2
        badge.accessibilityElementsHidden = true
        let initial = text(String(name.prefix(1)),style: .caption1)
        initial.textColor = .label
        initial.numberOfLines = 1
        initial.textAlignment = .center
        initial.adjustsFontSizeToFitWidth = true
        initial.minimumScaleFactor = 0.65
        initial.translatesAutoresizingMaskIntoConstraints = false
        badge.addSubview(initial)
        NSLayoutConstraint.activate([
            badge.widthAnchor.constraint(equalToConstant: size),
            badge.heightAnchor.constraint(equalToConstant: size),
            initial.leadingAnchor.constraint(equalTo: badge.leadingAnchor,constant: 2),
            initial.trailingAnchor.constraint(equalTo: badge.trailingAnchor,constant: -2),
            initial.centerYAnchor.constraint(equalTo: badge.centerYAnchor)
        ])
        return badge
    }

    private func personRow(_ name: String,index: Int) -> UIView {
        let label = text(name,style: .subheadline)
        let status = text(labels["online-status"] ?? "",style: .caption1)
        label.accessibilityIdentifier = "fei.share.online.member"
        status.textColor = .secondaryLabel
        status.setContentHuggingPriority(.required,for: .horizontal)
        status.setContentCompressionResistancePriority(.required,for: .horizontal)
        let content = UIStackView(arrangedSubviews: [avatar(name,index: index,size: 26),label,status])
        content.alignment = .center
        content.spacing = 8
        content.isLayoutMarginsRelativeArrangement = true
        content.directionalLayoutMargins = NSDirectionalEdgeInsets(top: 4,leading: 2,bottom: 4,trailing: 2)
        content.heightAnchor.constraint(greaterThanOrEqualToConstant: 40).isActive = true
        let divider = UIView()
        divider.backgroundColor = .separator
        divider.heightAnchor.constraint(equalToConstant: 0.5).isActive = true
        let row = UIStackView(arrangedSubviews: [divider,content])
        row.axis = .vertical
        return row
    }

    private func disclosure() -> UIImageView {
        let image = UIImageView(image: UIImage(systemName: "chevron.forward",withConfiguration: UIImage.SymbolConfiguration(pointSize: 12,weight: .semibold)))
        image.tintColor = .tertiaryLabel
        return image
    }

    private func attachTrailing(_ view: UIView,to button: UIButton) {
        view.translatesAutoresizingMaskIntoConstraints = false
        view.isUserInteractionEnabled = false
        button.addSubview(view)
        NSLayoutConstraint.activate([
            view.trailingAnchor.constraint(equalTo: button.trailingAnchor,constant: -8),
            view.centerYAnchor.constraint(equalTo: button.centerYAnchor)
        ])
        let fitting = view.systemLayoutSizeFitting(UIView.layoutFittingCompressedSize)
        var configuration = button.configuration
        configuration?.contentInsets.trailing = ceil(fitting.width) + 16
        button.configuration = configuration
    }

    private func render() {
        for view in stack.arrangedSubviews { stack.removeArrangedSubview(view); view.removeFromSuperview() }
        stack.addArrangedSubview(makeHeader())
        if showsPeople {
            if names.isEmpty {
                let empty = text(labels["no-online-collaborators"] ?? "",style: .subheadline)
                empty.textColor = .secondaryLabel
                stack.addArrangedSubview(empty)
            } else {
                let summary = text(String(format: labels["online-context"] ?? "%d",names.count),style: .footnote)
                summary.textColor = .secondaryLabel
                stack.addArrangedSubview(summary)
                for (index,name) in names.enumerated() {
                    stack.addArrangedSubview(personRow(name,index: index))
                }
            }
        } else {
            if !names.isEmpty {
                let online = row("online-collaborators",id: "fei.share.online") { [weak self] in self?.showPeople(true) }
                online.accessibilityValue = String(names.count)
                let avatars = UIStackView()
                avatars.alignment = .center
                avatars.spacing = 3
                avatars.accessibilityElementsHidden = true
                for (index,name) in names.prefix(3).enumerated() {
                    avatars.addArrangedSubview(avatar(name,index: index,size: 22))
                }
                if names.count > 3 {
                    let remaining = text("+\(names.count - 3)",style: .caption1)
                    remaining.textColor = .secondaryLabel
                    avatars.addArrangedSubview(remaining)
                }
                avatars.addArrangedSubview(disclosure())
                attachTrailing(avatars,to: online)
                stack.addArrangedSubview(online)
            }
            let permissions = row("share-access-action",id: "fei.share.permissions",action: manage)
            attachTrailing(disclosure(),to: permissions)
            stack.addArrangedSubview(permissions)
        }
        let width = min(304,max(228,(presentingViewController?.view.bounds.width ?? 336) - 32))
        let height = stack.systemLayoutSizeFitting(CGSize(width: width - 24,height: 0),
            withHorizontalFittingPriority: .required,verticalFittingPriority: .fittingSizeLevel).height + 20
        preferredContentSize = CGSize(width: width,height: min(340,ceil(height)))
    }
}

@MainActor
private final class FeiSharedSyncController: UITableViewController {
    private var snapshot: FeiNavigationState.SharedSync?
    private var labels: [String:String] = [:]
    private var warningColor = UIColor.systemOrange
    private var action: ((String)->Void)?

    init() { super.init(style: .insetGrouped) }
    required init?(coder: NSCoder) { fatalError() }

    override func viewDidLoad() {
        super.viewDidLoad()
        tableView.accessibilityIdentifier = "fei.shared-sync"
        tableView.backgroundColor = .systemGroupedBackground
    }

    func update(_ status: FeiNavigationState.SharedSync,labels: [String:String],warning: UIColor,action: @escaping (String)->Void) {
        self.action = action
        guard status != snapshot || labels != self.labels || warning != warningColor else { return }
        snapshot = status
        self.labels = labels
        warningColor = warning
        title = labels["shared-sync-status"]
        tableView.reloadData()
    }

    override func numberOfSections(in tableView: UITableView) -> Int {
        return snapshot == nil ? 0 : 2
    }

    override func tableView(_ tableView: UITableView,numberOfRowsInSection section: Int) -> Int {
        section == 0 ? 1 + (snapshot?.rows.filter { $0.count == 2 }.count ?? 0) : (snapshot?.action == nil ? 1 : 2)
    }

    override func tableView(_ tableView: UITableView,titleForHeaderInSection section: Int) -> String? {
        section == 0 ? snapshot?.scope : nil
    }

    override func tableView(_ tableView: UITableView,cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = UITableViewCell()
        guard let snapshot else { return cell }
        if indexPath.section == 1 {
            var content = cell.defaultContentConfiguration()
            let diagnostics = snapshot.action == nil || indexPath.row == 1
            content.text = labels[diagnostics ? "sync-diagnostics" : (snapshot.action == "retry" ? "sync-retry" : "sync-settings")]
            content.textProperties.color = view.tintColor
            cell.contentConfiguration = content
            cell.accessibilityIdentifier = diagnostics ? "fei.shared-sync.diagnostics" : "fei.shared-sync.action"
            cell.accessibilityTraits = .button
        } else if indexPath.row == 0 {
            var content = cell.defaultContentConfiguration()
            content.text = snapshot.title
            content.textProperties.font = .preferredFont(forTextStyle: .headline)
            content.textProperties.color = snapshot.attention ? warningColor : .label
            content.secondaryText = snapshot.detail.isEmpty ? nil : snapshot.detail
            cell.contentConfiguration = content
            cell.selectionStyle = .none
            cell.accessibilityIdentifier = "fei.shared-sync.status"
        } else {
            let row = snapshot.rows.filter { $0.count == 2 }[indexPath.row - 1]
            var content = UIListContentConfiguration.valueCell()
            content.text = row[0]
            content.secondaryText = row[1]
            cell.contentConfiguration = content
            cell.selectionStyle = .none
        }
        return cell
    }

    override func tableView(_ tableView: UITableView,didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath,animated: true)
        if indexPath.section == 1 { action?(indexPath.row == 0 ? (snapshot?.action ?? "diagnostics") : "diagnostics") }
    }
}

@MainActor
final class FeiNavigationCoordinator: NSObject, UINavigationControllerDelegate, UIPopoverPresentationControllerDelegate {
    weak var host: EditorHost?
    private var state: FeiNavigationState?
    var cloudStartPending: Bool { state?.cloud_start_pending == true }
    var readyForCloudResume: Bool {
        state?.kind == "notes" && state?.listing?.kind != "shared" && !applying && pendingCreation == nil
            && (host?.navigationController?.topViewController as? FeiRouteController)?.notesList?.allowsCloudResume != false
            && host?.padWorkspace?.allowsCloudResume != false
            && host?.navigationController?.topViewController?.presentedViewController == nil
    }
    var readyForInvitation: Bool { state?.cloud_start_pending == false && state?.busy == false && !applying }
    private enum DocumentSheet: Equatable {
        case sharing(String)
        case collaboration(String)
        case invitation(String)
        case history(UInt64)
    }
    private weak var shareOverview: FeiShareOverviewController?
    private var shareOverviewScope: String?
    private var documentSheet: UINavigationController?
    private var documentSheetKey: DocumentSheet?
    private var documentSheetChanging = false
    private static let sharingFormSize = CGSize(width: 520,height: 500)
    private let sharingToast = FeiToastView(id: "fei.share.toast")
    private var announcedSharingToast: UUID?
    private var announcedEditorNotice: FeiNavigationState.Notice?
    private var pendingDrainScheduled = false
    private var pending: FeiNavigationState?
    private var applying = false
    private var nativePopTarget: String?
    private var postPopRevision: UInt64 = 0
    private weak var buttonsController: UIViewController?
    private var buttonsKind: String?
    private var buttonsShared = false
    private var buttonsEditing = false
    private var buttonsTyping = false
    private var buttonsExpanded = false
    private var buttonsLabels: [String: String] = [:]
    var theme: FeiMobileTheme { state?.theme ?? .system }
    var hasPadWorkspace: Bool { host?.padWorkspace != nil }
    var browserTitle: String { state?.browser?.title ?? "" }
    func captureEditorInputReturn(force: Bool = false) -> (() -> Void)? {
        guard let state,state.kind == "note",state.can_edit,state.write_allowed,!state.busy,(force || host?.editorHasKeyboardFocus == true) else { return nil }
        let id = state.current,scope = state.editor_scope
        return { [weak self] in
            guard let self,let next = self.state,next.kind == "note",next.current == id,next.editor_scope == scope,next.can_edit,next.write_allowed,!next.busy,
                  self.host?.editingPanel == nil, self.host?.navigationController?.topViewController?.presentedViewController == nil else { return }
            self.send("toolbar-command",value: "keyboard",id: id,scope: scope)
        }
    }
    private var createSerial: UInt64 = 0
    private var pendingCreation: UInt64?
    private var visibleListing: FeiNavigationState.Listing? { hasPadWorkspace ? state?.browser?.listing : state?.listing }
    private var isVirtualListing: Bool { isVirtualListing(inBrowser: hasPadWorkspace) }
    private func isVirtualListing(inBrowser: Bool) -> Bool {
        guard let listing = inBrowser ? state?.browser?.listing : state?.listing else { return false }
        let personal = inBrowser ? state?.browser?.personal == true : state?.shared_session == false
        return listing.kind == "shared" || personal && listing.tab == 1
    }
    var showsComposeShortcut: Bool { showsComposeShortcut(inBrowser: hasPadWorkspace) }
    func showsComposeShortcut(inBrowser: Bool) -> Bool {
        guard let state,let listing = inBrowser ? state.browser?.listing : state.listing,
              ["notes","shared"].contains(listing.kind),!isVirtualListing(inBrowser: inBrowser) else { return false }
        return inBrowser ? state.browser?.can_create == true : state.can_create
    }
    func configureListCompose(_ item: UIBarButtonItem,inBrowser: Bool? = nil) {
        let browser = inBrowser ?? hasPadWorkspace
        let title = label("new")
        item.isEnabled = allowsCompose(inBrowser: browser)
        guard item.accessibilityLabel != title || item.primaryAction == nil else { return }
        item.accessibilityLabel = title
        item.menu = nil
        item.primaryAction = UIAction(title: title,image: UIImage(systemName: "square.and.pencil")) { [weak self] _ in self?.composeNote(inBrowser: browser) }
    }
    var allowsCompose: Bool { allowsCompose(inBrowser: hasPadWorkspace) }
    private func allowsCompose(inBrowser: Bool) -> Bool {
        guard let state,!state.busy,state.confirmation == nil,pendingCreation == nil else { return false }
        return showsComposeShortcut(inBrowser: inBrowser)
    }
    func composeNote(board: Bool = false,database: Bool = false,inBrowser: Bool? = nil) {
        let browser = inBrowser ?? hasPadWorkspace
        guard allowsCompose(inBrowser: browser),!applying,host?.navigationController?.transitionCoordinator == nil,let state else { return }
        requestComposition(browser ? "browse-compose" : "compose",state: state,
            scope: browser ? state.browser?.listing.scope : state.listing?.scope,board: board,database: database)
    }
    func composeFromEditor() {
        guard let state,state.kind == "note",state.current != nil,state.can_create,!state.busy,!state.conflict_review,
              state.confirmation == nil,pendingCreation == nil,!applying,host?.navigationController?.transitionCoordinator == nil else { return }
        requestComposition("editor-compose",state: state,scope: state.editor_scope)
    }
    private func requestComposition(_ action: String,state: FeiNavigationState,scope: String?,board: Bool = false,database: Bool = false) {
        guard let scope else { return }
        createSerial = max(createSerial,state.revision)+1
        pendingCreation = createSerial
        send(action,value: database ? "database" : board ? "board" : nil,id: state.current,serial: createSerial,scope: scope)
    }
    private weak var sharedSync: FeiSharedSyncController?
    private var sharedSyncScope: String?
    private var sharedSyncRestoreScope: String?
    private weak var browserMore: UIBarButtonItem?
    private var moreBadgeRevision: (Bool, FeiMobileTheme)?
    private weak var confirmationAlert: UIAlertController?
    private weak var cloudSwitchSheet: UIViewController?
    private var informationGeneration: UInt64 = 0
    private var informationSerial: UInt64?
    private weak var informationAlert: UIAlertController?
    private var reorderGeneration: UInt64 = 0
    private weak var reorderController: FeiReorderController?
    private weak var versionHistory: FeiVersionHistoryController?
    private var confirmationGeneration: UInt64 = 0
    private var presentationGeneration: UInt64 = 0
    private var focusAfterTransition = false
    #if FEI_MOBILE_QA
    private var replacedSharedAncestorForQA = false
    private var replayedAuthorHandoffForQA = false
    #endif

    init(host: EditorHost) {
        self.host = host
        super.init()
        host.navigationController?.delegate = self
    }


    func receive(_ next: FeiNavigationState) {
        if state == nil { UIView.performWithoutAnimation { applyNavigation(next) } }
        else { applyNavigation(next) }
    }

    private func applyNavigation(_ next: FeiNavigationState) {
        guard next.revision >= postPopRevision,
              next.revision > (state?.revision ?? 0), next.revision > (pending?.revision ?? 0),
              let host, let navigation = host.navigationController else { return }
        if navigation.transitionCoordinator != nil {
            pending = next
            drainPendingAfterTransition()
            return
        }
        let routes = host.padWorkspace?.detailRoutes(next) ?? next.routes
        let listing = host.padWorkspace == nil || next.kind == "trash" ? next.listing : nil
        let settings = next.sharing_title == nil ? next.settings : nil
        #if FEI_MOBILE_QA
        if !replacedSharedAncestorForQA, ProcessInfo.processInfo.environment["FEI_QA_REBUILD_SHARED_ANCESTOR"] == "1",
           host.padWorkspace == nil, next.kind == "note", next.shared_session, next.current == state?.current,
           next.qa?.body.contains("Remote fixture paragraph") == true, navigation.viewControllers.count > 2,
           let editor = navigation.topViewController {
            replacedSharedAncestorForQA = true
            // Exercise route reconciliation when only the editor's ancestor changes.
            navigation.setViewControllers([host, editor], animated: false)
        }
        #endif
        let oldKeys = navigation.viewControllers.compactMap { ($0 as? FeiRouteController)?.routeKey }
        let newKeys = routes.map(\.key)
        if nativePopTarget != nil { nativePopTarget = nil }
        let oldState = state
        if let pendingCreation,let ack = next.creation_ack,ack >= pendingCreation {
            self.pendingCreation = nil
            if next.current == oldState?.current && next.kind != "note" && next.confirmation == nil { focusAfterTransition = false }
        }
        if oldState?.confirmation != nil && next.confirmation == nil && next.current == oldState?.current { focusAfterTransition = false }
        state = next
        if next.restore_shared_sync && oldState?.restore_shared_sync != true { sharedSyncRestoreScope = next.editor_scope }
        else if !next.restore_shared_sync || sharedSyncRestoreScope != next.editor_scope { sharedSyncRestoreScope = nil }
        let appearance = interfaceAppearance
        if let window = navigation.viewIfLoaded?.window,window.overrideUserInterfaceStyle != appearance {
            window.overrideUserInterfaceStyle = appearance
        }
        if navigation.overrideUserInterfaceStyle != appearance { navigation.overrideUserInterfaceStyle = appearance }
        let palette = next.theme ?? .system
        if oldState?.theme != next.theme {
            navigation.view.tintColor = palette.accentColor
            navigation.view.window?.tintColor = palette.accentColor
            navigation.navigationBar.tintColor = palette.toolbarColor
            let barAppearance = UINavigationBarAppearance()
            barAppearance.configureWithDefaultBackground()
            if let color = palette.chromeColor { barAppearance.backgroundColor = color }
            navigation.navigationBar.standardAppearance = barAppearance
            navigation.navigationBar.scrollEdgeAppearance = barAppearance
            navigation.navigationBar.compactAppearance = barAppearance
        }
        for controller in navigation.viewControllers.compactMap({ $0 as? FeiRouteController }) {
            if oldState?.theme != next.theme { controller.thawContent() }
            controller.applyTheme(palette)
        }
        host.columnWorkspace?.update(next,coordinator: self)
        if next.kind != "note" || (oldState != nil && next.current != oldState?.current) { host.findCoordinator?.dismiss() }
        if oldKeys != newKeys {
            presentationGeneration &+= 1
            let existing = Dictionary(uniqueKeysWithValues: navigation.viewControllers.compactMap { controller -> (String, FeiRouteController)? in
                guard let controller = controller as? FeiRouteController else { return nil }
                return (controller.routeKey, controller)
            })
            let controllers = routes.enumerated().map { index, route -> FeiRouteController in
                let materialized = oldKeys.last == "note:draft" && route.key.hasPrefix("note:") ? navigation.topViewController as? FeiRouteController : nil
                let controller = index == 0 ? host : existing[route.key] ?? materialized ?? FeiRouteController()
                controller.routeKey = route.key
                controller.applyTheme(palette)
                if controller.title != route.title { controller.title = route.title }
                controller.configureNavigationTitleMode()
                controller.navigationItem.backButtonTitle = next.labels["back"]
                controller.navigationItem.backButtonDisplayMode = .minimal
                if index == routes.count-1 {
                    controller.updateSettings(settings,busy: next.busy,coordinator: self)
                    controller.updateListing(listing,labels: next.labels,busy: next.busy,coordinator: self)
                    if host.padWorkspace == nil {
                        controller.notesList?.configureSearch(in: controller,expanded: false,preparing: true)
                    }
                    controller.updateSharedOpening(next, coordinator: self)
                }
                return controller
            }
            if host.padWorkspace == nil,let outgoing = navigation.topViewController as? FeiRouteController,
                outgoing.routeKey.hasPrefix("note:") || outgoing.routeKey.hasPrefix("history-preview") { outgoing.freezeContent() }
            if let target = controllers.last { host.attachEditor(to: target) }
            let replacesControllers = navigation.viewControllers.map(ObjectIdentifier.init) != controllers.map(ObjectIdentifier.init)
            if replacesControllers {
                // UIKit does not send didShow when only an ancestor is replaced.
                let changesTop = navigation.topViewController !== controllers.last
                let animated = changesTop && oldState != nil && (host.padWorkspace == nil || next.kind == "settings" || oldState?.kind == "settings") && !UIAccessibility.isReduceMotionEnabled
                applying = true
                navigation.setViewControllers(controllers,animated: animated)
                if !animated { applying = false }
            } else {
                // A draft acquired its persistent ID but retained the same native
                // controllers. UIKit will not send didShow for an unchanged stack.
                applying = false
            }
            if host.padWorkspace != nil && focusAfterTransition && next.kind == "note" {
                focusAfterTransition = false
                DispatchQueue.main.async { [weak host] in host?.prepareEditorInput() }
            }
        }
        for (controller, route) in zip(navigation.viewControllers, routes) {
            if controller.title != route.title { controller.title = route.title }
            if controller.navigationItem.backButtonTitle != next.labels["back"] { controller.navigationItem.backButtonTitle = next.labels["back"] }
        }
        if let top = navigation.viewControllers.compactMap({ $0 as? FeiRouteController }).last {
            top.updateSettings(settings,busy: next.busy,coordinator: self)
            top.updateListing(listing,labels: next.labels,busy: next.busy,coordinator: self)
            top.updateSharedOpening(next, coordinator: self)
            top.updateDatabase(next, coordinator: self)
            top.applyTheme(palette)
            host.attachEditor(to: top)
        }
        host.updateEditorToolbar(next)
        updateButtons()
        syncDocumentSheet()
        updateSharedSync(next)
        restoreSharedSyncIfNeeded()
        if let choice = navigation.topViewController as? FeiSettingsChoiceController,let settings = next.settings { choice.update(settings,busy: next.busy) }
        if next.information != oldState?.information { showInformation(next.information) }
        if next.reorder != oldState?.reorder { showReorder(next.reorder) }
        if next.confirmation != oldState?.confirmation || (next.confirmation?.versions != nil && (next.busy != oldState?.busy || next.cloud_history != oldState?.cloud_history)) { showConfirmation(next.confirmation) }
        host.deliverPendingInvitation()
        #if FEI_MOBILE_QA
        let qaEnvironment = ProcessInfo.processInfo.environment
        if next.kind == "note", next.title == qaEnvironment["FEI_QA_ANNOTATION_NOTE"],
           oldState?.editor_scope != next.editor_scope, let step = qaEnvironment["FEI_QA_ANNOTATION_VIEW"],
           ["reply", "all"].contains(step) {
            DispatchQueue.main.asyncAfter(deadline: .now() + 1) { [weak self] in
                guard self?.state?.editor_scope == next.editor_scope else { return }
                self?.send(step == "reply" ? "qa-annotation-reply" : "comments", scope: next.editor_scope)
            }
        }
        if !replayedAuthorHandoffForQA, next.author_highlights == true, next.title == "周末市集 · 协作准备",
           ProcessInfo.processInfo.environment["FEI_QA_AUTHOR_HANDOFF"] == "1" {
            replayedAuthorHandoffForQA = true
            send("qa-author-handoff",scope: next.editor_scope)
        }
        if next.kind == "note",next.title == "FEI_SHARED_WRITABLE",next.shared_session,
           oldState?.editor_scope != next.editor_scope,ProcessInfo.processInfo.environment["FEI_QA_SHARED_HANDOFF_EDITING"] == "1" {
            send("qa-shared-handoff-editing",scope: next.editor_scope)
        }
        if next.kind == "note",next.title == "QA standalone collaboration",next.shared_session,
           oldState?.editor_scope != next.editor_scope,ProcessInfo.processInfo.environment["FEI_QA_SHARED_BROWSER_REFRESH"] == "1" {
            DispatchQueue.main.asyncAfter(deadline: .now() + 5) { [weak self] in
                guard self?.state?.editor_scope == next.editor_scope else { return }
                self?.send("qa-shared-browser-refresh",scope: next.editor_scope)
            }
        }
        if next.kind == "note",next.shared_session,oldState?.editor_scope != next.editor_scope,
           ProcessInfo.processInfo.environment["FEI_QA_SYNC_BADGE"] == "1" {
            let states = ProcessInfo.processInfo.environment["FEI_QA_SHARED_SYNC_SETTINGS"] == "1"
                ? [(0.0,"signed-out")] : [(0.0,"ready"),(5.0,"uploading"),(11.0,"stalled"),(27.0,"ready")]
            for (delay,value) in states {
                DispatchQueue.main.asyncAfter(deadline: .now() + delay) { [weak self] in
                    guard self?.state?.editor_scope == next.editor_scope else { return }
                    self?.send("qa-sync-state",value: value,scope: next.editor_scope)
                }
            }
        }
        #endif
    }

    private func desiredDocumentSheet(_ state: FeiNavigationState) -> DocumentSheet? {
        if state.sharing_title != nil,let settings = state.settings {
            if settings.sections.contains(where: { $0.rows.contains(where: { $0.kind == "invitation-link" }) }) {
                return .invitation(state.editor_scope)
            }
            if settings.sections.contains(where: { $0.rows.contains(where: { $0.id == "share-create-form" || $0.id == "share-result" || $0.id == "share-access-panel" }) }) {
                return .collaboration(state.editor_scope)
            }
            return .sharing(state.editor_scope)
        }
        if let history = state.local_history, !history.previewing { return .history(history.token) }
        return nil
    }

    private func syncSharingToast() {
        let toast = state?.sharing_toast
        let handoff = state?.handoff_notice
        let notice = handoff.map { FeiNavigationState.Notice(kind: "info", message: $0.message) } ?? state?.editor_notice
        guard let state,let kind = toast?.kind ?? notice?.kind,let message = toast?.message ?? notice?.message else {
            sharingToast.update(nil,kind: nil,accent: .tintColor)
            sharingToast.removeFromSuperview()
            announcedSharingToast = nil
            announcedEditorNotice = nil
            return
        }
        let presenter = documentSheet?.topViewController ?? host?.navigationController?.topViewController
        guard let container = presenter?.viewIfLoaded,container.window != nil else { return }
        let bar = presenter?.navigationController?.navigationBar
        let chrome = bar.flatMap { bar in
            bar.isHidden || bar.window == nil ? nil : bar.convert(bar.bounds,to: container).maxY
        } ?? container.safeAreaInsets.top
        let topInset = max(0,chrome - container.safeAreaInsets.top) + 8
        sharingToast.attach(to: container,bottomInset: documentSheet == nil ? nil : 68,topInset: topInset)
        sharingToast.update(message,kind: kind,accent: (state.theme ?? .system).accentColor,retry: toast == nil ? handoff?.retry : nil) { [weak self] in
            self?.send("retry-handoff")
        }
        if let toast {
            if announcedSharingToast != toast.id { UIAccessibility.post(notification: .announcement,argument: message) }
            announcedSharingToast = toast.id
            announcedEditorNotice = nil
        } else {
            if announcedEditorNotice != notice { UIAccessibility.post(notification: .announcement,argument: message) }
            announcedEditorNotice = notice
            announcedSharingToast = nil
        }
    }

    private func syncDocumentSheet() {
        defer { syncSharingToast() }
        guard let state, !documentSheetChanging else { return }
        let desired = desiredDocumentSheet(state)
        if let sheet = documentSheet, documentSheetKey != desired {
            documentSheetChanging = true
            sheet.dismiss(animated: true) { [weak self] in
                guard let self else { return }
                self.documentSheet = nil
                self.documentSheetKey = nil
                self.documentSheetChanging = false
                self.syncDocumentSheet()
            }
            return
        }
        guard let desired, let presenter = host?.navigationController?.topViewController else { return }
        let sheet: UINavigationController
        let needsPresentation = documentSheet == nil
        if let existing = documentSheet { sheet = existing }
        else {
            guard presenter.viewIfLoaded?.window != nil, presenter.presentedViewController == nil else { return }
            if let transition = presenter.transitionCoordinator {
                transition.animate(alongsideTransition: nil) { [weak self] _ in
                    DispatchQueue.main.async { self?.syncDocumentSheet() }
                }
                return
            }
            let content: UIViewController
            switch desired {
            case .sharing: content = FeiSettingsController(coordinator: self)
            case .collaboration: content = FeiSharingPanelController(coordinator: self)
            case .invitation: content = FeiShareAcceptController(coordinator: self)
            case .history: content = FeiLocalHistoryController(coordinator: self)
            }
            sheet = UINavigationController(rootViewController: content)
            if case .history = desired { sheet.setToolbarHidden(false,animated: false) }
            let isInvitation: Bool
            if case .invitation = desired { isInvitation = true } else { isInvitation = false }
            if isInvitation || content is FeiSharingPanelController {
                sheet.view.backgroundColor = .systemGroupedBackground
            }
            if (content is FeiSettingsController || content is FeiSharingPanelController || isInvitation) && presenter.traitCollection.horizontalSizeClass == .regular {
                sheet.modalPresentationStyle = .formSheet
                sheet.preferredContentSize = content is FeiSharingPanelController
                    ? Self.sharingFormSize : CGSize(width: 520,height: isInvitation ? 320 : 600)
            } else {
                sheet.modalPresentationStyle = .pageSheet
                let startsMedium = isInvitation && !presenter.traitCollection.preferredContentSizeCategory.isAccessibilityCategory
                if let presentation = sheet.sheetPresentationController {
                    presentation.detents = startsMedium ? [.medium(),.large()] : [.large()]
                    presentation.selectedDetentIdentifier = startsMedium ? .medium : .large
                    presentation.prefersGrabberVisible = true
                }
            }
            sheet.presentationController?.delegate = self
            documentSheet = sheet
            documentSheetKey = desired
        }
        guard let content = sheet.viewControllers.first else { return }
        sheet.overrideUserInterfaceStyle = interfaceAppearance
        sheet.view.tintColor = theme.accentColor
        sheet.isModalInPresentation = state.busy
        let done = UIBarButtonItem(title: state.labels["done"],style: .done,target: self,action: #selector(closeDocumentSheet))
        done.isEnabled = !state.busy
        switch desired {
        case .sharing:
            content.title = state.sharing_title
            done.accessibilityIdentifier = "fei.share.done"
            if let settings = state.settings {
                let ids = Set(settings.sections.flatMap(\.rows).map(\.id))
                if !ids.isDisjoint(with: ["share-invite","share-submit","share-new-name"]) {
                    done.style = .plain
                    done.title = state.labels["cancel"]
                }
                (content as? FeiSettingsController)?.update(settings,busy: state.busy,theme: theme)
            }
        case .collaboration:
            content.title = state.sharing_title
            done.accessibilityIdentifier = "fei.share.done"
            done.style = .plain
            if let settings = state.settings {
                let rows = settings.sections.flatMap(\.rows)
                let cancelling = rows.contains { $0.id == "share-create-form" || $0.kind == "destructive-confirm" }
                if cancelling { done.title = state.labels["cancel"] }
                if sheet.modalPresentationStyle == .formSheet {
                    let viewing = rows.contains { $0.id == "share-source" }
                    var size = Self.sharingFormSize
                    if viewing { size.height = 240 }
                    if size != sheet.preferredContentSize { sheet.preferredContentSize = size }
                }
                (content as? FeiSharingPanelController)?.update(settings,busy: state.busy,theme: theme)
            }
        case .invitation:
            content.title = state.sharing_title
            done.style = .plain
            done.title = state.labels["cancel"]
            done.accessibilityIdentifier = "fei.share.done"
            if let accept = content as? FeiShareAcceptController {
                accept.navigationItem.leftBarButtonItem = done
                if let settings = state.settings { accept.update(settings,busy: state.busy) }
            }
        case .history:
            content.title = state.labels["history"]
            done.accessibilityIdentifier = "fei.history.close"
            if let history = state.local_history { (content as? FeiLocalHistoryController)?.update(history,labels: state.labels,busy: state.busy) }
        }
        if let panel = content as? FeiSharingPanelController,let create = panel.invitationSubmitItem {
            if panel.navigationItem.leftBarButtonItem == nil {
                done.title = state.labels["cancel"]
                panel.navigationItem.leftBarButtonItem = done
            }
            panel.navigationItem.rightBarButtonItem = create
        } else if !(content is FeiShareAcceptController) {
            content.navigationItem.rightBarButtonItem = done
        }
        if needsPresentation {
            presenter.view.endEditing(true)
            documentSheetChanging = true
            presenter.present(sheet,animated: true) { [weak self] in
                self?.documentSheetChanging = false
                self?.syncDocumentSheet()
                #if FEI_MOBILE_QA
                if case .collaboration(let scope) = desired,
                   ProcessInfo.processInfo.environment["FEI_QA_REVOKE_OPEN_SHARE"] == "1" {
                    DispatchQueue.main.asyncAfter(deadline: .now() + 3) { [weak self,weak sheet] in
                        guard let self,let sheet,self.documentSheet === sheet,self.documentSheetKey == desired else { return }
                        self.send("qa-revoke-open-share",scope: scope)
                    }
                }
                #endif
            }
        }
    }

    @objc private func closeDocumentSheet() {
        guard let state, !state.busy, let key = documentSheetKey, desiredDocumentSheet(state) == key else { return }
        switch key {
        case .sharing(let scope), .collaboration(let scope), .invitation(let scope): send("close-document-sharing",scope: scope)
        case .history: sendHistory("close")
        }
    }

    func presentationControllerDidDismiss(_ presentationController: UIPresentationController) {
        guard presentationController.presentedViewController === documentSheet else { return }
        closeDocumentSheet()
        documentSheet = nil
        documentSheetKey = nil
        syncSharingToast()
    }

    private func showInformation(_ information: FeiNavigationState.Information?) {
        informationGeneration &+= 1
        let generation = informationGeneration
        guard let information else { informationAlert?.dismiss(animated: true); informationAlert = nil; informationSerial = nil; return }
        if let informationAlert,informationSerial == information.serial { informationAlert.title = information.title; informationAlert.message = information.message; return }
        guard let controller = host?.navigationController?.topViewController else { return }
        let alert = UIAlertController(title: information.title,message: information.message,preferredStyle: .alert)
        alert.view.accessibilityIdentifier = "fei.doc-info"
        let done = UIAlertAction(title: information.done,style: .default) { [weak self] _ in self?.send("doc-info-close",id: information.note,serial: information.serial) }
        done.accessibilityIdentifier = "fei.doc-info.done"; alert.addAction(done)
        let present = { [weak self] in
            guard let self,self.informationGeneration == generation,self.state?.information?.serial == information.serial else { return }
            self.informationAlert = alert; self.informationSerial = information.serial
            controller.present(alert,animated: true)
        }
        controller.view.endEditing(true)
        if let previous = controller.presentedViewController { previous.dismiss(animated: true,completion: present) } else { present() }
    }

    private func showReorder(_ request: FeiNavigationState.Reorder?) {
        reorderGeneration &+= 1
        let generation = reorderGeneration
        guard let request else { reorderController?.dismissForReplacement(); reorderController = nil; return }
        if let reorderController { reorderController.update(request); return }
        guard let controller = host?.navigationController?.topViewController else { return }
        let reorder = FeiReorderController(request,accent: (state?.theme ?? .system).accentColor) { [weak self] action,id,before,serial in self?.send(action,value: before,id: id,serial: serial) }
        let present = { [weak self] in
            guard let self,self.reorderGeneration == generation,self.state?.reorder?.serial == request.serial else { return }
            self.reorderController = reorder
            let navigation = UINavigationController(rootViewController: reorder)
            navigation.overrideUserInterfaceStyle = self.interfaceAppearance
            navigation.sheetPresentationController?.detents = [.large()]
            navigation.sheetPresentationController?.prefersGrabberVisible = true
            navigation.presentationController?.delegate = reorder
            controller.present(navigation,animated: true)
        }
        controller.view.endEditing(true)
        if let previous = controller.presentedViewController { previous.dismiss(animated: true,completion: present) } else { present() }
    }

    private func showConfirmation(_ confirmation: FeiNavigationState.Confirmation?) {
        confirmationGeneration &+= 1
        let generation = confirmationGeneration
        guard let confirmation else {
            confirmationAlert?.dismiss(animated: true); confirmationAlert = nil
            cloudSwitchSheet?.dismiss(animated: true); cloudSwitchSheet = nil
            versionHistory?.dismissForReplacement(); versionHistory = nil
            return
        }
        guard let controller = host?.navigationController?.topViewController else { return }
        if confirmation.versions != nil {
            if let versionHistory { versionHistory.update(confirmation,enabled: state?.cloud_history == true && state?.busy == false); return }
            let history = FeiVersionHistoryController(confirmation,cancel: label("cancel"),enabled: state?.cloud_history == true && state?.busy == false) { [weak self] action,value,serial in
                self?.send(action,value: value,serial: serial)
            }
            let present = { [weak self] in
                guard let self,self.confirmationGeneration == generation,self.state?.confirmation == confirmation else { return }
                self.versionHistory = history
                let navigation = UINavigationController(rootViewController: history)
                navigation.sheetPresentationController?.detents = [.large()]
                navigation.sheetPresentationController?.prefersGrabberVisible = true
                navigation.presentationController?.delegate = history
                controller.present(navigation,animated: true)
            }
            controller.view.endEditing(true)
            if let previous = controller.presentedViewController { previous.dismiss(animated: true,completion: present) } else { present() }
            return
        }
        versionHistory?.dismissForReplacement(); versionHistory = nil
        if confirmation.enable_cloud,let choice = confirmation.choice {
            let form = UIViewController()
            form.view.backgroundColor = .systemGroupedBackground
            form.title = confirmation.title
            let body = UILabel()
            body.text = confirmation.message; body.numberOfLines = 0
            body.font = .preferredFont(forTextStyle: .body); body.adjustsFontForContentSizeCategory = true
            let caption = UILabel()
            caption.text = choice; caption.numberOfLines = 0
            caption.font = .preferredFont(forTextStyle: .body); caption.adjustsFontForContentSizeCategory = true
            let toggle = UISwitch()
            toggle.isOn = confirmation.choice_on
            toggle.onTintColor = (state?.theme ?? .system).accentColor
            toggle.accessibilityLabel = choice; toggle.accessibilityIdentifier = "fei.confirm.choice"
            let row = UIStackView(arrangedSubviews: [caption,toggle]); row.alignment = .center; row.spacing = 10
            let stack = UIStackView(arrangedSubviews: [body,row]); stack.axis = .vertical; stack.spacing = 18
            stack.translatesAutoresizingMaskIntoConstraints = false
            form.view.addSubview(stack)
            NSLayoutConstraint.activate([
                stack.leadingAnchor.constraint(equalTo: form.view.layoutMarginsGuide.leadingAnchor),
                stack.trailingAnchor.constraint(equalTo: form.view.layoutMarginsGuide.trailingAnchor),
                stack.topAnchor.constraint(equalTo: form.view.safeAreaLayoutGuide.topAnchor,constant: 15)
            ])
            let navigation = UINavigationController(rootViewController: form)
            navigation.view.accessibilityIdentifier = "fei.cloud-enable-confirm"
            navigation.overrideUserInterfaceStyle = interfaceAppearance
            navigation.isModalInPresentation = true
            let regular = controller.traitCollection.horizontalSizeClass == .regular
            navigation.modalPresentationStyle = regular ? .formSheet : .pageSheet
            if regular { navigation.preferredContentSize = CGSize(width: 460,height: 270) }
            else {
                navigation.sheetPresentationController?.detents = [.medium(),.large()]
                navigation.sheetPresentationController?.prefersGrabberVisible = true
            }
            form.navigationItem.leftBarButtonItem = UIBarButtonItem(title: label("cancel"),image: nil,
                primaryAction: UIAction { [weak self] _ in self?.send("cancel-confirm",serial: confirmation.serial) })
            let confirm = UIBarButtonItem(title: confirmation.action,image: nil,primaryAction: UIAction { [weak self,weak toggle] _ in
                self?.send("confirm-enable-cloud",value: toggle?.isOn == true ? "true" : "false",serial: confirmation.serial)
            })
            confirm.style = .done
            confirm.accessibilityIdentifier = "fei.confirm.ok"
            form.navigationItem.rightBarButtonItem = confirm
            let present = { [weak self] in
                guard let self,self.confirmationGeneration == generation,self.state?.confirmation == confirmation else { return }
                self.cloudSwitchSheet = navigation
                controller.present(navigation,animated: true)
            }
            if let previous = controller.presentedViewController { previous.dismiss(animated: true,completion: present) } else { present() }
            return
        }
        let alert = UIAlertController(title: confirmation.title, message: confirmation.message, preferredStyle: .alert)
        alert.view.accessibilityIdentifier = "fei.confirm"
        func action(_ title: String, _ command: String, _ style: UIAlertAction.Style = .default, _ identifier: String) {
            let item = UIAlertAction(title: title,style: style) { [weak self] _ in self?.send(command,serial: confirmation.serial) }
            item.accessibilityIdentifier = identifier
            alert.addAction(item)
        }
        action(label("cancel"),"cancel-confirm",.cancel,"fei.confirm.cancel")
        if let choice = confirmation.choice { action((confirmation.choice_on ? "✓ " : "")+choice,"confirm-option",.default,"fei.confirm.choice") }
        if confirmation.save_failed {
            action(localized("另存副本","Save a copy"),"confirm-save-copy",.default,"fei.confirm.save-copy")
            action(localized("重新载入","Reload"),"confirm-reload",.destructive,"fei.confirm.reload")
        }
        action(confirmation.action,"confirm-action",confirmation.danger ? .destructive : .default,"fei.confirm.ok")
        fei_ipad_flush()
        let presenter = confirmation.above_document_sheet ? documentSheet?.topViewController ?? controller : controller
        presenter.view.endEditing(true)
        let present = { [weak self] in
            guard let self,self.confirmationGeneration == generation,self.state?.confirmation == confirmation else { return }
            self.confirmationAlert = alert
            presenter.present(alert,animated: true)
        }
        if let previous = presenter.presentedViewController { previous.dismiss(animated: true,completion: present) } else { present() }
    }

    func refreshPadButtons() { (host?.navigationController?.topViewController as? FeiRouteController)?.barIdentity = nil; buttonsKind = nil; updateButtons() }
    func refreshInputControls() {
        guard !applying,host?.navigationController?.transitionCoordinator == nil else { return }
        updateButtons()
    }

    private func usesExpandedListControls(in controller: UIViewController) -> Bool {
        host?.columnWorkspace?.allowsWideEditorTools == true && controller.view.safeAreaLayoutGuide.layoutFrame.width >= 600
    }

    func refreshLayoutControls() {
        guard state?.database == nil, let controller = host?.navigationController?.topViewController as? FeiRouteController else { return }
        let expanded = usesExpandedListControls(in: controller)
        let topTools = host?.navigationEditorTools.isEmpty == false
        let compactTools = host?.editorToolsPresentation == .compact
        if expanded != buttonsExpanded || controller.barIdentity?.topTools != topTools || controller.barIdentity?.compactTools != compactTools {
            updateButtons()
        }
    }

    private func modeButton(_ state: FeiNavigationState,id: String) -> UIBarButtonItem {
        let editIcon = UIImage(systemName: "highlighter") ?? UIImage(systemName: "pencil")
        let readIcon = UIImage(systemName: "book")
        let nextMode = state.reading ? "editing" : "reading"
        let scope = state.editor_scope
        let mode = UIBarButtonItem(image: state.reading ? readIcon : editIcon,primaryAction: UIAction { [weak self] _ in
            self?.send(nextMode,id: id,scope: scope)
        })
        mode.accessibilityLabel = label(state.reading ? "reading" : "editing")
        mode.accessibilityHint = localized("切换阅读和编辑模式", "Switch between reading and editing")
        mode.accessibilityIdentifier = "fei.note-mode"
        if #available(iOS 26.0,*) { mode.sharesBackground = false }
        return mode
    }

    private func updateButtons() {
        guard let state, let controller = host?.navigationController?.topViewController else { return }
        guard let route = controller as? FeiRouteController,
              (host?.padWorkspace?.detailRoutes(state) ?? state.routes).last?.key == route.routeKey else { return }
        defer {
            #if FEI_MOBILE_QA
            host?.navigationController?.navigationBar.accessibilityValue="fei-nav kind=\(state.kind) top=\(route.routeKey) pop=\(nativePopTarget ?? "none")"
            #endif
            controller.navigationItem.leftBarButtonItems?.forEach { $0.isEnabled = !state.busy }
            let editorActionsEnabled = !state.busy && !state.conflict_review
            controller.navigationItem.rightBarButtonItems?.forEach { item in
                let identifier = item.accessibilityIdentifier ?? ""
                let available = switch identifier {
                case "fei.edit.block-range-up": state.block_range?.up == true
                case "fei.edit.block-range-down": state.block_range?.down == true
                case let key where FeiEditorToolbar.inlineFormatMode(for: key) != nil:
                    !state.composing_text && FeiEditorToolbar.inlineFormatMode(for: key) == state.inline_format?.mode
                default: true
                }
                item.isEnabled = editorActionsEnabled && available && (!identifier.hasPrefix("fei.edit.") || state.can_edit)
            }
            controller.navigationItem.rightBarButtonItems?.filter { $0.accessibilityIdentifier == "fei.edit.block-actions" }.forEach {
                $0.isEnabled = editorActionsEnabled && state.can_edit && state.block_actions &&
                    (host?.editorHasKeyboardFocus == true || state.block_selected)
            }
            if state.kind == "note",state.current == nil { controller.navigationItem.rightBarButtonItems?.filter { ["fei.more","fei.share"].contains($0.accessibilityIdentifier ?? "") }.forEach { $0.isEnabled = false } }
            if state.kind == "trash" { controller.navigationItem.rightBarButtonItem?.isEnabled = !state.busy && state.items.contains(where: { $0.trashed }) }
            let embeddedContent = state.embedded_table_open || state.board_open && !state.standalone_board_open
            let hidesBack = state.busy || embeddedContent || hasPadWorkspace && state.standalone_board_open || state.kind == "history-preview"
            if controller.navigationItem.hidesBackButton != hidesBack { controller.navigationItem.hidesBackButton = hidesBack }
            let allowsBackGesture = !hidesBack && state.listing?.selection == nil
            host?.navigationController?.interactivePopGestureRecognizer?.isEnabled = allowsBackGesture
            if #available(iOS 26.0,*) {
                host?.navigationController?.interactiveContentPopGestureRecognizer?.isEnabled = allowsBackGesture
            }
            if embeddedContent { controller.navigationItem.leftBarButtonItems = nil }
            else if let workspace = host?.padWorkspace { workspace.configureDetailButtons(controller,state: state) }
            else if state.standalone_board_open,controller.navigationController?.viewControllers.first === controller {
                controller.navigationItem.leftBarButtonItems = [boardBackButton()]
            } else if controller.navigationItem.leftBarButtonItem === standaloneBoardBackItem {
                controller.navigationItem.leftBarButtonItems = nil
            }
            if let workspace = host?.columnWorkspace,workspace.usesPhoneNavigation {
                workspace.configurePhoneSidebarButton(controller,state: state)
            }
        }
        let overlapsChrome = state.editorOverlapsChrome
        if route.overlapsChrome != overlapsChrome || route.chromeTheme != theme || route.clearBoardNavigation != state.board_open {
            route.clearBoardNavigation = state.board_open
            route.overlapsChrome = overlapsChrome
            route.chromeTheme = theme
            let appearance = overlapsChrome ? UINavigationBarAppearance() : nil
            appearance?.configureWithTransparentBackground()
            if #unavailable(iOS 26.0), !state.board_open, let appearance {
                appearance.backgroundEffect = UIBlurEffect(style: .systemChromeMaterial)
                appearance.backgroundColor = theme.chromeColor?.withAlphaComponent(0.65)
            }
            controller.navigationItem.standardAppearance = appearance
            controller.navigationItem.scrollEdgeAppearance = appearance
            controller.navigationItem.compactAppearance = appearance
        }
        let navigationTitle = state.database != nil ? state.title : state.kind == "note" || hasPadWorkspace && ["notes","folder"].contains(state.kind) ? "" : state.routes.last?.title ?? state.title
        if controller.navigationItem.title != navigationTitle { controller.navigationItem.title = navigationTitle }
        host?.navigationController?.navigationBar.accessibilityIdentifier = state.kind == "note" ? state.title : state.routes.last?.title
        let expanded = usesExpandedListControls(in: controller)
        if let route = controller as? FeiRouteController,let list = route.notesList,!list.view.isHidden {
            list.configureSearch(in: controller,expanded: expanded)
        } else { host?.navigationController?.setToolbarHidden(true,animated: false) }
        // Keep bar items stable when only note state changes.
        let typing = host?.editorHasKeyboardFocus == true
        let shared = state.kind == "note" ? state.document_shared : state.shared_session
        let identity = FeiRouteController.BarIdentity(kind: state.kind,scope: state.editor_scope,shared: shared,editing: state.kind == "note" && state.can_edit,reading: state.reading,writeAllowed: state.write_allowed,typing: state.kind == "note" && typing,blockSelected: state.block_selected,blockRange: state.block_range,expanded: expanded,compactTools: host?.editorToolsPresentation == .compact,topTools: host?.navigationEditorTools.isEmpty == false,toolIDs: host?.navigationEditorTools.map { ($0.accessibilityIdentifier ?? "") + String(describing:ObjectIdentifier($0)) } ?? [],inlineFormat: host?.inlineNavigationFormatMode,composing: state.can_create,comments: state.comments_available,unreadReplies: state.comments_unread,board: state.board_open,embeddedTable: state.embedded_table_open,embeddedSource: state.embedded_table_source,canShare: state.canShareOpenObject,databaseScope: state.database == nil ? nil : state.editor_scope,databaseModeAllowed: state.database?.modeAllowed == true,databaseActionsAvailable: state.databaseActionsAvailable,collaborators: state.editing_collaborators,appearance: state.appearance,theme: state.theme,labels: state.labels)
        if let overview = shareOverview {
            if shareOverviewScope == state.editor_scope && state.kind == "note" && (!state.board_open || state.standalone_board_open) {
                overview.updateNames(state.editing_collaborators)
            } else {
                overview.dismiss(animated: false)
                shareOverview = nil
                shareOverviewScope = nil
            }
        }
        let expectsDisplayButton = !hasPadWorkspace && (state.kind == "notes" || state.kind == "folder")
            && state.listing?.selection == nil && route.notesList?.tableView.isEditing == false
        let needsDisplayButton = expectsDisplayButton && route.notesList.map { list in
            controller.navigationItem.rightBarButtonItems?.contains(where: { $0 === list.displayButton }) != true
        } == true
        if route.barIdentity == identity && !needsDisplayButton {
            controller.navigationItem.rightBarButtonItems?.first { $0.accessibilityIdentifier == "fei.share" || $0.accessibilityIdentifier == "fei.folder.share" }?.isEnabled = !state.busy
            let presentation = (state.shared_sync?.attention == true, state.theme ?? .system)
            if moreBadgeRevision?.0 != presentation.0 || moreBadgeRevision?.1 != presentation.1 {
                moreBadgeRevision = presentation
                updateSharedSyncButton(controller.navigationItem.rightBarButtonItems?.first(where: {
                    $0.accessibilityIdentifier == "fei.more" || $0.accessibilityIdentifier == "fei.library-actions"
                }),state: state,folder: state.kind == "folder")
                if state.browser?.personal == false { updateSharedSyncButton(browserMore,state: state,folder: true) }
            }
            return
        }
        route.barIdentity = identity
        defer { controller.navigationController?.navigationBar.setNeedsLayout() }
        moreBadgeRevision = (state.shared_sync?.attention == true,state.theme ?? .system)
        buttonsController = controller
        buttonsKind = state.kind
        buttonsShared = state.shared_session
        buttonsEditing = state.can_edit
        buttonsTyping = typing
        buttonsExpanded = expanded
        buttonsLabels = state.labels
        controller.navigationItem.rightBarButtonItems = nil
        controller.navigationItem.titleView = nil
        if state.embedded_table_open || state.board_open && !state.standalone_board_open {
            let table = state.embedded_table_open
            let done = UIBarButtonItem(title: label("done"),style: .done,target: nil,action: nil)
            done.primaryAction = UIAction(title: label("done")) { [weak self] _ in
                if table { self?.send("embedded-table-close",id: state.current,scope: state.editor_scope) }
                else { self?.send("toolbar-command",value: "board-close",id: state.current,scope: state.editor_scope) }
            }
            done.tintColor = theme.accentColor
            done.accessibilityIdentifier = table ? "fei.database.done" : "fei.board.done"
            let comments = state.comments_available ? commentsItem(id: table ? "fei.database.comments" : "fei.board.comments",state: state) : nil
            var items = [done] + (comments.map { [$0] } ?? [])
            if table, state.databaseActionsAvailable, let source = state.embedded_table_source {
                let title = localized("打开来源表","Open source database")
                let open = UIBarButtonItem(image: UIImage(systemName: "arrow.up.right.square"),primaryAction: UIAction(title: title) { [weak self] _ in
                    self?.send("embedded-table-source",value: source,id: state.current,scope: state.editor_scope)
                })
                open.accessibilityLabel = title
                open.accessibilityIdentifier = "fei.database.source"
                items.append(open)
            }
            controller.navigationItem.rightBarButtonItems = items
        } else if state.kind == "note" {
            let more = FeiMarkedBarItem(image: UIImage(systemName: "ellipsis"),primaryAction: nil,menu: deferredActions(note: true))
            more.accessibilityLabel = state.labels["note-more"]
            more.accessibilityIdentifier = "fei.more"
            updateSharedSyncButton(more,state: state,folder: false)
            let activity = state.editing_collaborators.count
            let share = FeiMarkedBarItem(image: UIImage(systemName: shared ? "person.2" : "person.badge.plus"),style: .plain,target: self,action: #selector(shareNote))
            share.markTint = theme.accentColor
            share.mark = shared && activity > 0 ? .online : nil
            share.accessibilityLabel = state.labels[shared ? "already-shared" : "share-object"]
            share.accessibilityIdentifier = "fei.share"
            share.isEnabled = !state.busy
            if !state.editing_collaborators.isEmpty {
                share.accessibilityValue = "\(state.editing_collaborators.count) \(label("online-collaborators"))"
            }
            shareOverview?.popoverPresentationController?.sourceItem = share
            var items: [UIBarButtonItem] = [more]
            if state.canShareOpenObject { items.append(share) }
            if state.comments_available { items.append(commentsItem(id: "fei.note.comments",state: state)) }
            let documentActionCount = items.count
            if !state.board_open && state.database == nil { items += host?.navigationEditorTools.reversed() ?? [].reversed() }
            if state.write_allowed, state.database == nil || state.database?.modeAllowed == true && !state.document_needs_attention, let id = state.current {
                items.insert(modeButton(state,id: id),at: documentActionCount)
            }
            if state.database == nil && !state.board_open && state.can_edit && typing {
                let theme = state.theme ?? .system
                let check = UIImage(systemName: "checkmark")
                let done: UIBarButtonItem
                if #available(iOS 26.0,*) {
                    let image = check?.withTintColor(.white,renderingMode: .alwaysOriginal)
                    done = UIBarButtonItem(image: image,style: .prominent,target: self,action: #selector(endTyping))
                    done.sharesBackground = false
                } else {
                    done = UIBarButtonItem(image: check,style: .done,target: self,action: #selector(endTyping))
                }
                done.tintColor = theme.accentColor
                done.accessibilityLabel = state.labels["end-typing"]
                done.accessibilityIdentifier = "fei.edit.done"; items.insert(done,at: 0)
            }
            if !state.objectWorkspaceOpen && state.can_edit && host?.editorToolsPresentation != .compact {
                let undo = UIBarButtonItem(image: UIImage(systemName: "arrow.uturn.backward"),style: .plain,target: self,action: #selector(undoNote))
                undo.accessibilityIdentifier = "fei.edit.undo"; undo.accessibilityLabel = state.labels["undo"]
                if #available(iOS 26.0,*) { undo.sharesBackground = false }
                undo.menu = UIMenu(children: [UIAction(title: label("redo"),image: UIImage(systemName: "arrow.uturn.forward")) { [weak self] _ in self?.dispatchUndoNote(redo: true) }])
                items.append(undo)
            }
            controller.navigationItem.rightBarButtonItems = items
        } else if state.kind == "history-preview" {
            let close = UIBarButtonItem(image: UIImage(systemName: "xmark"),style: .plain,target: self,action: #selector(returnToHistoryList))
            close.accessibilityLabel = state.labels["history-return"]; close.accessibilityIdentifier = "fei.history.close"
            controller.navigationItem.rightBarButtonItem = close
        } else if state.kind == "trash" {
            let empty = UIBarButtonItem(title: state.labels["empty-trash"],style: .plain,target: self,action: #selector(emptyTrash))
            empty.accessibilityIdentifier = "fei.empty-trash"
            empty.tintColor = .systemRed
            controller.navigationItem.rightBarButtonItem = empty
        } else if (state.kind == "notes" || state.kind == "folder") && !hasPadWorkspace {
            let more = FeiMarkedBarItem(image: UIImage(systemName: "ellipsis"),primaryAction: nil,menu: deferredActions(note: false))
            more.accessibilityLabel = state.labels["folder-more"]
            more.accessibilityIdentifier = "fei.library-actions"
            updateSharedSyncButton(more,state: state,folder: true)
            let share = state.kind == "folder" ? folderShareItem(state,browser: false) : nil
            controller.navigationItem.rightBarButtonItems = [more] + (route.notesList.map { [$0.displayButton] } ?? []) + (share.map { [$0] } ?? [])
            if state.kind == "notes" && state.routes.count == 1 {
                let settings = UIBarButtonItem(image: UIImage(systemName: "gearshape"), style: .plain,
                    target: self, action: #selector(openSettings))
                settings.accessibilityLabel = state.labels["settings"]
                settings.accessibilityIdentifier = "fei.settings"
                controller.navigationItem.leftBarButtonItem = settings
            } else { controller.navigationItem.leftBarButtonItem = nil }
        }
    }

    func navigationController(_ navigationController: UINavigationController,willShow viewController: UIViewController,animated: Bool) {
        let list = (viewController as? FeiRouteController)?.notesList
        if let route = viewController as? FeiRouteController {
            if route.configureNavigationTitleMode() { route.navigationItem.title=route.title }
            else if route.routeKey.hasPrefix("note:") { route.navigationItem.title = "" }
        }
        if let route = viewController as? FeiRouteController { host?.prepareEditorTransition(to: route) }
        let compactList = list?.requiresListToolbar == true && host?.padWorkspace == nil
        if navigationController.isToolbarHidden == compactList {
            navigationController.setToolbarHidden(!compactList,animated: animated)
        }
    }

    func navigationController(_ navigationController: UINavigationController,
                              didShow viewController: UIViewController, animated: Bool) {
        guard let shown = viewController as? FeiRouteController, let host else {
            applying = false
            drainPendingAfterTransition()
            return
        }
        host.attachEditor(to: shown)
        if !applying, let state, nativePopTarget == nil {
            let expected = (host.padWorkspace?.detailRoutes(state) ?? state.routes).map(\.key)
            let actual = navigationController.viewControllers.compactMap { ($0 as? FeiRouteController)?.routeKey }
            if actual.count < expected.count && expected.starts(with: actual) {
                nativePopTarget = shown.routeKey
                for _ in actual.count..<expected.count { send("back") }
                postPopRevision = fei_ios_publish_navigation_after_pop()
                if let pending, pending.revision < postPopRevision { self.pending = nil }
            }
        }
        applying = false
        if focusAfterTransition,state?.kind == "note",state?.can_edit == true {
            focusAfterTransition = false
            DispatchQueue.main.async { [weak host] in host?.prepareEditorInput() }
        }
        updateButtons()
        syncDocumentSheet()
        drainPendingAfterTransition()
        host.deliverPendingInvitation()
        DispatchQueue.main.async { [weak self] in self?.restoreSharedSyncIfNeeded() }
    }

    func searchPresentationDidEnd() { drainPendingAfterTransition() }

    private func drainPendingAfterTransition() {
        guard pending != nil,!pendingDrainScheduled else { return }
        pendingDrainScheduled = true
        // UIKit can still report a coordinator inside didShow. Apply only after it releases the transition.
        DispatchQueue.main.asyncAfter(deadline: .now()+0.02) { [weak self] in
            guard let self else { return }
            self.pendingDrainScheduled = false
            guard let next = self.pending else { return }
            if self.host?.navigationController?.transitionCoordinator != nil { self.drainPendingAfterTransition(); return }
            self.pending = nil
            self.receive(next)
        }
    }

    var editorHasMarkedText: Bool { state?.composing_text == true || host?.editorHasMarkedText == true }

    func send(_ action: String, value: String? = nil, id: String? = nil, serial: UInt64? = nil, scope: String? = nil) {
        #if FEI_MOBILE_QA
        if let directory=FileManager.default.urls(for:.cachesDirectory,in:.userDomainMask).first {
            let url=directory.appendingPathComponent("qa49-native-commands.log")
            let line="\(action) state=\(state?.kind ?? "nil") top=\((host?.navigationController?.topViewController as? FeiRouteController)?.routeKey ?? "nil")\n"
            if let file=try? FileHandle(forWritingTo:url) { file.seekToEndOfFile(); file.write(Data(line.utf8)); try? file.close() }
            else { try? Data(line.utf8).write(to:url) }
        }
        #endif
        if action == "toolbar-command",value == "done" { host?.setKeyboardHiddenWhileEditing(false) }
        if action == "inline-format-action",editorHasMarkedText { return }
        if action == "toolbar-command",["done","hide-keyboard","styles","insert","quick-insert","slash","block-actions","select-blocks","select-current-block","table-tools","undo","redo"].contains(value ?? ""),let state,state.kind == "note",state.current == id,state.editor_scope == scope,state.can_edit,state.write_allowed,!state.busy {
            #if FEI_MOBILE_QA
            if value == "table-tools" { host?.injectTableCompositionForReplay() }
            #endif
            host?.settleEditorComposition()
        }
        if state?.kind == "note",action == "table-menu" {
            #if FEI_MOBILE_QA
            host?.injectTableCompositionForReplay()
            #endif
            host?.settleEditorComposition()
        }
        if state?.kind == "note",["share-note","shared-folder-access","settings","shared-library-settings","browse-open","browse-scope","back","history-open","reading"].contains(action) {
            host?.settleEditorComposition()
            host?.navigationController?.topViewController?.view.endEditing(true)
        }
        if ["list-open","compose","browse-compose","new","new-document","new-markdown","settings","shared-folder-access","trash","back"].contains(action),let sender = host?.navigationController?.topViewController as? FeiRouteController {
            sender.freezeContent()
            DispatchQueue.main.asyncAfter(deadline: .now()+0.2) { [weak self,weak sender] in
                guard let sender,self?.host?.navigationController?.topViewController === sender,self?.host?.navigationController?.transitionCoordinator == nil else { return }
                sender.thawContent()
            }
        }
        if ["compose","browse-compose","editor-compose","new","new-document","new-markdown"].contains(action) {
            focusAfterTransition = value != "board" && value != "database"
        }
        var command: [String: Any] = ["action": action]
        if let scope { command["scope"] = scope }
        if let serial { command["selection_serial"] = serial }
        if let value { command["value"] = value }
        if let id { command["id"] = id }
        guard let bytes = try? JSONSerialization.data(withJSONObject: command),
              let json = String(data: bytes, encoding: .utf8) else { return }
        let perform = { json.withCString { fei_ios_command($0) } }
        let exportingFile = ["export","pdf"].contains(action) || value?.hasPrefix("export:") == true || value == "pdf"
        if exportingFile {
            host?.settleEditorComposition()
            host?.navigationController?.topViewController?.view.endEditing(true)
        }
        if !exportingFile,let presented = host?.navigationController?.topViewController?.presentedViewController,
           presented is UIAlertController || ["import","restore-backup","print","format","table-menu","format-menu","insert-menu","attachments-menu"].contains(action) {
            presented.dismiss(animated: true, completion: perform)
        } else { perform() }
    }

    func sendHistory(_ op:String,name:String? = nil,text:String? = nil,history: FeiNavigationState.LocalHistory? = nil) {
        guard let h = history ?? state?.local_history else { return }
        var payload:[String:String] = ["op":op]
        if let name { payload["name"] = name }; if let text { payload["text"] = text }
        guard let data = try? JSONSerialization.data(withJSONObject: payload),let json = String(data: data,encoding: .utf8) else { return }
        send("history-command",value: json,id: h.note,serial: h.token,scope: h.scope)
    }
    @objc private func returnToHistoryList() { sendHistory("back-to-list") }
    func renameHistory(_ row:FeiNavigationState.LocalHistory.Version,history:FeiNavigationState.LocalHistory) {
        let alert = UIAlertController(title: label("history-name"),message: nil,preferredStyle: .alert)
        alert.addTextField { field in field.text = row.named ? row.title : ""; field.accessibilityIdentifier = "fei.history.rename" }
        alert.addAction(UIAlertAction(title: label("cancel"),style: .cancel))
        let save = UIAlertAction(title: label("save"),style: .default) { [weak self,weak alert] _ in self?.sendHistory("rename",name: row.name,text: alert?.textFields?.first?.text ?? "",history: history) }
        save.accessibilityIdentifier = "fei.history.rename.save"; alert.addAction(save); present(alert,from: documentSheet?.topViewController)
    }
    func confirmHistory(_ op:String,name:String? = nil,history:FeiNavigationState.LocalHistory? = nil) {
        guard let h = history ?? state?.local_history,let version = name ?? h.selected else { return }
        let alert = UIAlertController(title: label(op == "restore" ? "history-restore-confirm" : "history-delete-confirm"),message: nil,preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: label("cancel"),style: .cancel))
        let action = UIAlertAction(title: label(op == "restore" ? "history-restore" : "history-delete"),style: .destructive) { [weak self] _ in self?.sendHistory(op,name: version,history: h) }
        action.accessibilityIdentifier = "fei.history.confirm"; alert.addAction(action); present(alert,from: documentSheet?.topViewController)
    }

    private lazy var standaloneBoardBackItem = UIBarButtonItem(
        image: UIImage(systemName: "chevron.backward"),style: .plain,target: self,action: #selector(closeBoard))

    func boardBackButton() -> UIBarButtonItem {
        standaloneBoardBackItem.accessibilityIdentifier = "fei.board.back"
        standaloneBoardBackItem.accessibilityLabel = localized("返回","Back")
        standaloneBoardBackItem.isEnabled = state?.busy == false
        return standaloneBoardBackItem
    }

    @objc private func closeBoard() {
        guard let state,state.board_open else { return }
        send("toolbar-command",value: "board-close",id: state.current,scope: state.editor_scope)
    }
    @objc private func endTyping() {
        guard let state,state.kind == "note" else { return }
        send("toolbar-command",value: "done",id: state.current,scope: state.editor_scope)
    }
    func undoPanelEdit() { dispatchUndoNote(redo:false) }
    func undoFromCalloutPanel() {
        guard let state, state.kind == "note", state.can_edit, !state.busy,
              let target = state.enclosing_container, target.hasPrefix("callout:") else { return }
        dispatchUndoNote(redo: false)
        send("context-object", value:target, id:state.current, scope:state.editor_scope)
    }
    func undoFromFormatPanel() {
        guard let state, state.kind == "note", state.can_edit, !state.busy else { return }
        dispatchUndoNote(redo:false)
        send("toolbar-command",value:"styles",id:state.current,scope:state.editor_scope)
    }
    @objc private func undoNote() { dispatchUndoNote(redo: false) }
    func dispatchUndoNote(redo: Bool) {
        guard let state,state.kind == "note",state.can_edit,!state.busy else { return }
        send("toolbar-command",value: redo ? "redo" : "undo",id: state.current,scope: state.editor_scope)
    }
    private func hasSharedFolderShortcut(_ state: FeiNavigationState,browser: Bool) -> Bool {
        state.folder_access && (browser ? state.browser?.personal == false && state.browser?.folder != nil : state.kind == "folder")
    }

    func folderShareItem(_ state: FeiNavigationState,browser: Bool) -> UIBarButtonItem? {
        let shared = hasSharedFolderShortcut(state,browser: browser)
        let candidate = browser ? state.browser?.folder : state.routes.last?.key.replacingOccurrences(of: "folder:",with: "")
        let folder = state.items.first { $0.id == candidate && $0.folder && !$0.id.hasPrefix("collection-") }
        guard shared || folder != nil else { return nil }
        let item = UIBarButtonItem(image: UIImage(systemName: shared ? "person.2" : "person.badge.plus"),primaryAction: UIAction { [weak self] _ in
            guard let self,let current = self.state,!current.busy else { return }
            if shared {
                guard current.folder_access else { return }
                self.send("shared-folder-access",id: current.current,scope: current.editor_scope)
            } else if let folder {
                self.send("share-folder",id: folder.id,scope: browser ? current.browser?.listing.scope : current.listing?.scope)
            }
        })
        item.accessibilityIdentifier = "fei.folder.share"
        item.accessibilityLabel = state.labels[shared ? "shared-folder-access" : "share-object"]
        item.isEnabled = !state.busy
        return item
    }

    @objc private func shareNote(_ sender: UIBarButtonItem) {
        guard let state,let id = state.current,!state.busy else { return }
        let scope = state.editor_scope
        if !state.shared_session || state.editing_collaborators.isEmpty {
            send("share-note",id: id,scope: scope)
            return
        }
        guard let controller = host?.navigationController?.topViewController,controller.presentedViewController == nil else { return }
        let overview = FeiShareOverviewController(names: state.editing_collaborators,labels: state.labels) { [weak self] in
            guard let self,let overview = self.shareOverview else { return }
            overview.dismiss(animated: true) { [weak self] in
                guard let self,let next = self.state,next.current == id,next.editor_scope == scope,!next.busy else { return }
                self.send("share-note",id: id,scope: scope)
            }
        }
        overview.modalPresentationStyle = .popover
        overview.popoverPresentationController?.sourceItem = sender
        overview.popoverPresentationController?.delegate = self
        overview.loadViewIfNeeded()
        shareOverview = overview
        shareOverviewScope = scope
        controller.present(overview,animated: true)
    }

    func adaptivePresentationStyle(for controller: UIPresentationController,traitCollection: UITraitCollection) -> UIModalPresentationStyle {
        if controller.presentedViewController is FeiShareOverviewController { return .none }
        if let navigation = controller.presentedViewController as? UINavigationController,
           navigation.viewControllers.first is FeiSharedSyncController {
            return traitCollection.horizontalSizeClass == .compact ? .pageSheet : .none
        }
        return .automatic
    }

    private func newFolder(parentID: String? = nil) {
        guard let state, !state.busy, state.can_create, !isVirtualListing, let listing = state.listing, listing.kind == "notes" else { return }
        presentNewFolder(action: "new-folder", parentID: parentID, scope: listing.scope)
    }
    @objc private func openSettings() { send("settings") }
    @objc private func emptyTrash() { send("empty-trash") }

    private func label(_ key: String) -> String { state?.labels[key] ?? key }

    func localized(_ zh: String, _ en: String) -> String { state?.labels["cancel"] == "Cancel" ? en : zh }

    private func actionButton(in controller: UIViewController?) -> UIBarButtonItem? {
        controller?.navigationItem.rightBarButtonItems?.first { ["fei.more","fei.library-actions"].contains($0.accessibilityIdentifier ?? "") }
    }

    var interfaceAppearance: UIUserInterfaceStyle {
        switch state?.appearance {
        case "dark": return .dark
        case "light": return .light
        default: return .unspecified
        }
    }

    private func present(_ view: UIViewController,from source: UIViewController? = nil) {
        guard let controller = source ?? host?.navigationController?.topViewController else { return }
        presentationGeneration &+= 1
        let generation = presentationGeneration
        let show = { [weak self,weak controller] in
            guard let self,let controller,self.presentationGeneration == generation,
                self.host?.navigationController?.topViewController === controller || self.host?.columnWorkspace?.visibleBrowserController === controller || self.documentSheet?.topViewController === controller else { return }
            view.overrideUserInterfaceStyle = self.interfaceAppearance
            controller.present(view,animated: true)
        }
        if let presented = controller.presentedViewController { presented.dismiss(animated: true,completion: show) } else { show() }
    }

    private func deferredActions(note: Bool,browser: Bool = false) -> UIMenu {
        UIMenu(children: [UIDeferredMenuElement.uncached { [weak self] finish in
            guard let self else { finish([]); return }
            finish((note ? self.noteActionsMenu() : self.listActionsMenu(browser: browser)).children)
        }])
    }
    private func menuAction(_ key: String,_ symbol: String,destructive: Bool = false,enabled: Bool = true,perform: @escaping () -> Void) -> UIAction {
        let current = state?.current,scope = state?.editor_scope,listingScope = state?.listing?.scope,browserScope = state?.browser?.listing.scope
        return UIAction(title: label(key),image: symbol == "textformat.size" ? FeiEditorToolbar.menuFormatIcon(compatibleWith: host?.traitCollection) : UIImage(systemName: symbol),attributes: !enabled ? .disabled : destructive ? .destructive : []) { [weak self] _ in
            guard let self,self.state?.busy == false,self.state?.current == current,self.state?.editor_scope == scope,self.state?.listing?.scope == listingScope,self.state?.browser?.listing.scope == browserScope else { return }
            self.host?.settleEditorComposition(); perform()
        }
    }
    private func menuSection(_ items: [UIMenuElement]) -> UIMenu {
        UIMenu(options: .displayInline,children: items)
    }
    private func collaborationSection(_ access: UIAction?,state: FeiNavigationState,browser: Bool = false) -> UIMenu? {
        var items = access.map { [$0] } ?? []
        if state.shared_sync != nil { items.append(sharedSyncAction(state,browser: browser)) }
        return items.isEmpty ? nil : menuSection(items)
    }
    private func listActionsMenu(browser: Bool) -> UIMenu {
        guard let state else { return UIMenu() }
        let isVirtualListing = isVirtualListing(inBrowser: browser)
        let listing = browser ? state.browser?.listing : state.listing
        if state.shared_session && !(browser && state.browser?.personal == true) {
            var groups: [UIMenuElement] = []
            if browser ? state.browser?.can_create == true : state.can_create {
                let create = [
                    menuAction("new","square.and.pencil") { [weak self] in self?.composeNote(inBrowser: browser) },
                    menuAction("new-board","scribble.variable") { [weak self] in self?.composeNote(board: true,inBrowser: browser) },
                    menuAction("new-folder","folder.badge.plus") { [weak self] in
                        if browser { self?.createSidebarFolder() } else { self?.newFolder() }
                    }
                ]
                groups.append(UIMenu(title: label("new-in-folder"),image: UIImage(systemName: "plus"),children: create))
            }
            if let listing,listing.can_reorder {
                groups.append(menuSection([menuAction("reorder","arrow.up.arrow.down") { [weak self] in
                    self?.beginListReorder(browser: browser)
                }]))
            }
            let access = hasSharedFolderShortcut(state,browser: browser) ? nil : menuAction("shared-folder-access","person.2") { [weak self] in
                self?.send("shared-folder-access",id: state.current,scope: state.editor_scope)
            }
            if let collaboration = collaborationSection(access,state: state,browser: browser) { groups.append(collaboration) }
            return UIMenu(children: groups)
        }
        let shared = listing?.kind == "shared"
        let sortRules = ["manual","visited","modified","created","title"].map { key in
            UIAction(title: label(key),state: listing?.sort_rule == key ? .on : .off) { [weak self] _ in
                guard let self,let listing,self.state?.busy == false,
                      (browser ? self.state?.browser?.listing.scope : self.state?.listing?.scope) == listing.scope else { return }
                self.send("sort",value: key,scope: listing.scope)
                if key == "manual" && listing.can_reorder { self.beginListReorder(browser: browser) }
            }
        }
        var sortEntries: [UIMenuElement] = sortRules
        if let listing,let foldersFirst = listing.folders_first {
            let folders = UIAction(title: label("folders-first"),attributes: listing.sort_rule == "manual" ? .disabled : [],
                                   state: foldersFirst && listing.sort_rule != "manual" ? .on : .off) { [weak self] _ in
                self?.send("sort",value: "folders-first",scope: listing.scope)
            }
            sortEntries.append(menuSection([folders]))
        }
        let sort = UIMenu(title: label("sort"),image: UIImage(systemName: "arrow.up.arrow.down"),children: sortEntries)
        var organize: [UIMenuElement] = []
        if (!browser && !state.shared_session) || listing?.can_select == true {
            organize.append(menuAction("batch","checkmark.circle") { [weak self] in self?.beginListSelection(browser: browser) })
        }
        if listing?.can_sort == true { organize.append(sort) }
        var menus: [UIMenuElement] = []
        if let listing,listing.shared_create {
            menus.append(menuSection([
                menuAction("new-shared-document","square.and.pencil") { [weak self] in self?.send("new-shared-document",scope: listing.scope) },
                menuAction("new-shared-board","scribble.variable") { [weak self] in self?.send("new-shared-board",scope: listing.scope) },
                menuAction("new-shared-folder","folder.badge.plus") { [weak self] in self?.send("new-shared-folder",scope: listing.scope) }
            ]))
        } else if !isVirtualListing {
            var create = [
                menuAction("new","square.and.pencil") { [weak self] in self?.composeNote(inBrowser: browser) },
            ]
            if browser ? state.browser?.can_create == true : state.can_create {
                create.append(menuAction("new-board","scribble.variable") { [weak self] in self?.composeNote(board: true,inBrowser: browser) })
                if !state.shared_session && !isInsideSharedFolder(browser: browser) {
                    create.append(menuAction("new-database","tablecells") { [weak self] in self?.composeNote(database: true,inBrowser: browser) })
                }
            }
            create.append(menuAction("new-folder","folder.badge.plus") { [weak self] in
                if browser { self?.createSidebarFolder() } else { self?.newFolder() }
            })
            menus.append(menuSection(create))
        }
        if !organize.isEmpty { menus.append(menuSection(organize)) }
        if shared {
            menus.append(menuSection([menuAction("accept-invitation","envelope.open") { [weak self] in self?.send("accept-invitation") }]))
        } else if let id = browser ? state.browser?.folder : state.routes.last?.key.replacingOccurrences(of: "folder:",with: ""),
                  let item = state.items.first(where: { $0.id == id && $0.folder }) {
            let share = menuAction("share-folder","person.badge.plus") { [weak self] in self?.send("share-folder",id: id,scope: listing?.scope) }
            menus.append(menuSection([menuAction("rename","pencil") { [weak self] in self?.rename(id: id,title: item.title,browserScope: browser ? listing?.scope : nil) }]))
            menus.append(menuSection([share]))
        }
        if !isVirtualListing {
            menus.append(menuSection([menuAction("import","square.and.arrow.down") { [weak self] in self?.send(browser ? "browse-import" : "import",scope: browser ? listing?.scope : nil) }]))
        }
        return UIMenu(children: menus)
    }
    private func beginListReorder(browser: Bool) {
        if browser { host?.columnWorkspace?.beginBrowserReorder() }
        else { (host?.navigationController?.topViewController as? FeiRouteController)?.notesList?.beginReordering() }
    }

    private func beginListSelection(browser: Bool) {
        host?.settleEditorComposition(); host?.view.endEditing(true)
        if browser { host?.columnWorkspace?.beginBrowserSelection() }
        else { (host?.navigationController?.topViewController as? FeiRouteController)?.notesList?.beginSelection() }
    }
    private func commentsItem(id: String, state: FeiNavigationState) -> UIBarButtonItem {
        let item = FeiMarkedBarItem(image: UIImage(systemName: "text.bubble"), primaryAction: UIAction { [weak self] _ in
            self?.send("comments",id: state.current,scope: state.editor_scope)
        })
        item.accessibilityIdentifier = id
        item.mark = state.comments_unread ? .unread : nil
        item.markTint = (state.theme ?? .system).accentColor
        item.accessibilityValue = state.comments_unread ? localized("有未读回复","Unread replies") : nil
        item.accessibilityLabel = label("comments")
        return item
    }

    var canNavigateDocument: Bool {
        guard let state else { return false }
        return state.kind == "note" && state.current != nil && !state.busy && !state.conflict_review && !state.objectWorkspaceOpen && !state.find_active
    }

    func openDocumentNavigation(_ action: String) {
        guard canNavigateDocument, let state else { return }
        host?.settleEditorComposition()
        send(action, id: state.current, scope: state.editor_scope)
    }

    private func noteActionsMenu() -> UIMenu {
        guard let state,let id = state.current else { return UIMenu() }
        let standaloneShare = state.shared_session && !state.folder_access
        let item = state.items.first(where: { $0.id == id })
        let canOrganize = state.database.map { $0.writable && !state.shared_session && !state.document_needs_attention } ?? state.can_edit
        var organization: [UIMenuElement] = []
        if standaloneShare || state.write_allowed && (state.database == nil || state.database?.modeAllowed == true && !state.shared_session) {
            organization.append(menuAction(standaloneShare ? "copy-shared-to-personal" : "duplicate","doc.on.doc") { [weak self] in
                self?.send(standaloneShare ? "shared-copy" : "duplicate",id: id,scope: standaloneShare ? state.editor_scope : nil)
            })
        }
        if !standaloneShare && canOrganize {
            organization.append(menuAction("move","folder") { [weak self] in self?.showMove(id) })
        }
        if let item {
            let scope: String? = standaloneShare ? state.editor_scope : nil
            organization += [
                menuAction(item.pinned ? "unpin" : "pin","pin") { [weak self] in self?.send(standaloneShare ? "shared-pin" : "pin",id: id,scope: scope) },
                menuAction(item.starred ? "unstar" : "star","star") { [weak self] in self?.send(standaloneShare ? "shared-star" : "star",id: id,scope: scope) }
            ]
        }
        if canOrganize {
            organization.append(menuAction("rename","pencil") { [weak self] in self?.rename(id: id,title: self?.state?.title ?? "") })
        }
        let information = menuAction("doc-info","info.circle") { [weak self] in self?.send("doc-info",id: id) }
        information.accessibilityIdentifier = "fei.menu.document-info"
        let detailActions = [information,menuAction("history","clock.arrow.circlepath") { [weak self] in self?.send("history-open",id: id,scope: state.editor_scope) }]
        let info = UIMenu(title: label("doc-info"),image: UIImage(systemName: "info.circle"),children: detailActions)
        let export: [UIMenuElement] = [markdownExportMenu { [weak self] mode in
            guard let self,self.state?.current == id,self.state?.editor_scope == state.editor_scope,self.state?.busy == false else { return }
            self.send("export",value: mode,id: id,scope: state.editor_scope)
        },menuAction("pdf","doc.richtext") { [weak self] in self?.send("pdf",id: id) }]
        var groups: [UIMenuElement] = []
        if state.database == nil,let current = state.document_theme {
            let choices = state.document_theme_choices.compactMap { pair -> UIAction? in
                guard pair.count == 2 else { return nil }
                let value = pair[0]
                return UIAction(title: pair[1], state: current == value ? .on : .off) { [weak self] _ in
                    self?.send("document-theme",value: value,id: id,scope: state.editor_scope)
                }
            }
            groups.append(UIMenu(title: label("document-theme"),image: UIImage(systemName: "paintpalette"),children: choices))
        }
        if !organization.isEmpty { groups.append(UIMenu(title: label("options"),image: UIImage(systemName: "folder"),children: organization)) }
        var collaboration: [UIMenuElement] = []
        if !state.shared_session && state.canShareOpenObject {
            collaboration.append(menuAction(state.standalone_board_open ? "share-board" : "share-document","person.badge.plus") { [weak self] in
                self?.send("share-note",id: id,scope: state.editor_scope)
            })
        }
        if state.labels["copy-object-link"] != nil {
            collaboration.append(menuAction("copy-object-link","link") { [weak self] in
                self?.send("copy-object-link",id: id,scope: state.editor_scope)
            })
        }
        if state.database == nil,let visible = state.author_highlights {
            collaboration.append(menuAction(visible ? "hide-author-highlights" : "author-highlights","person.text.rectangle") { [weak self] in
                self?.send("author-highlights",id: id,scope: state.editor_scope)
            })
        }
        if state.database == nil,let visible = state.comment_markers {
            collaboration.append(menuAction(visible ? "hide-comment-markers" : "show-comment-markers","text.bubble") { [weak self] in
                self?.send("comment-markers",id: id,scope: state.editor_scope)
            })
        }
        if state.shared_session,state.shared_sync != nil { collaboration.append(sharedSyncAction(state)) }
        if !collaboration.isEmpty { groups.append(menuSection(collaboration)) }
        groups.append(info)
        if state.database != nil {
            if state.databaseActionsAvailable {
                let formats = [("csv",localized("导出为 CSV","Export as CSV")),
                               ("md",localized("导出为 Markdown","Export as Markdown"))]
                groups.append(UIMenu(title: localized("导出数据表","Export database"),image: UIImage(systemName: "square.and.arrow.up"),
                    children: formats.map { key,title in UIAction(title: title) { [weak self] _ in
                        self?.send("database-tool",value: key,id: id,scope: state.editor_scope)
                    }}))
            }
        } else { groups.append(UIMenu(title: label(state.standalone_board_open ? "export-board" : "export-document"),image: UIImage(systemName: "square.and.arrow.up"),children: export)) }
        if standaloneShare {
            if let end = item?.share_end {
                groups.append(menuSection([menuAction(end,"trash",destructive: true) { [weak self] in self?.send("shared-end",id: id,scope: state.editor_scope) }]))
            }
        } else if canOrganize {
            groups.append(menuSection([menuAction("delete","trash",destructive: true) { [weak self] in self?.send("delete",id: id) }]))
        }
        return UIMenu(children: groups)
    }

    private func sharedSyncAction(_ state: FeiNavigationState,browser: Bool = false) -> UIAction {
        menuAction("shared-sync-status",state.shared_sync?.attention == true ? "exclamationmark.circle" : "arrow.triangle.2.circlepath") { [weak self] in
            self?.showSharedSync(scope: state.editor_scope,browser: browser)
        }
    }

    private func updateSharedSyncButton(_ item: UIBarButtonItem?,state: FeiNavigationState,folder: Bool) {
        guard let item else { return }
        item.accessibilityLabel = folder ? state.labels["folder-more"] : state.labels["note-more"]
        let attention = state.shared_sync?.attention == true
        item.accessibilityValue = attention ? state.labels["sync-needs-attention"] : nil
        let theme = state.theme ?? .system
        let shared = state.shared_session
        if #available(iOS 26.0,*) {
            var badge = UIBarButtonItem.Badge.string("!")
            badge.backgroundColor = theme.syncWarningColor
            badge.foregroundColor = theme.syncWarningInk
            badge.font = .systemFont(ofSize: 8,weight: .bold)
            item.badge = shared && attention ? badge : nil
        } else if let item = item as? FeiMarkedBarItem {
            item.mark = shared && attention ? .warning : nil
        }
    }

    private func restoreSharedSyncIfNeeded() {
        guard let scope = sharedSyncRestoreScope,let state,state.editor_scope == scope,
              state.shared_sync != nil,!state.busy,!applying,
              let navigation = host?.navigationController,navigation.transitionCoordinator == nil else { return }
        sharedSyncRestoreScope = nil
        showSharedSync(scope: scope,browser: state.kind == "folder" && host?.padWorkspace?.visibleBrowserController != nil)
    }

    private func showSharedSync(scope: String,browser: Bool) {
        guard let state,state.editor_scope == scope,state.shared_sync != nil,!state.busy,
              let host,let presenter = browser ? host.columnWorkspace?.visibleBrowserController : host.navigationController?.topViewController else { return }
        let card = FeiSharedSyncController()
        let navigation = UINavigationController(rootViewController: card)
        let anchor = actionButton(in: presenter)
        if presenter.traitCollection.horizontalSizeClass == .regular,let anchor {
            navigation.modalPresentationStyle = .popover
            navigation.popoverPresentationController?.sourceItem = anchor
            navigation.popoverPresentationController?.delegate = self
            navigation.preferredContentSize = CGSize(width: 340,height: 320)
        } else {
            navigation.modalPresentationStyle = .pageSheet
            navigation.sheetPresentationController?.detents = [.medium(),.large()]
            navigation.sheetPresentationController?.prefersGrabberVisible = true
        }
        let done = UIBarButtonItem(title: state.labels["done"],image: nil,
            primaryAction: UIAction { [weak navigation] _ in navigation?.dismiss(animated: true) })
        done.style = .plain
        done.tintColor = .label
        done.accessibilityIdentifier = "fei.shared-sync.done"
        card.navigationItem.rightBarButtonItem = done
        navigation.overrideUserInterfaceStyle = interfaceAppearance
        navigation.view.tintColor = (state.theme ?? .system).accentColor
        sharedSync = card
        sharedSyncScope = scope
        updateSharedSync(state)
        present(navigation,from: presenter)
    }

    private func updateSharedSync(_ state: FeiNavigationState) {
        guard let card = sharedSync else { return }
        guard state.editor_scope == sharedSyncScope,let status = state.shared_sync else {
            card.navigationController?.dismiss(animated: false)
            sharedSync = nil; sharedSyncScope = nil
            return
        }
        let scope = state.editor_scope
        let id = state.current
        card.update(status,labels: state.labels,warning: (state.theme ?? .system).syncWarningColor) { [weak self,weak card] operation in
            guard let self,let next = self.state,next.editor_scope == scope,next.current == id,let sync = next.shared_sync,
                  operation == "diagnostics" || sync.action == operation,!next.busy else { return }
            if operation == "diagnostics" { self.send("shared-sync-diagnostics",id: id,scope: scope) }
            else if operation == "retry" { self.send("shared-sync-retry",id: id,scope: scope) }
            else {
                card?.navigationController?.dismiss(animated: true) { [weak self] in
                    self?.send("shared-sync-settings",id: id,scope: scope)
                }
            }
        }
    }

    func itemMenu(_ id: String,scope: String,browsingWorkspace: Bool) -> UIMenu {
        let fromBrowser = browsingWorkspace
        guard let listing = fromBrowser ? state?.browser?.listing : state?.listing,
              listing.scope == scope,let item = rowItem(id,in: listing) else { return UIMenu() }
        func action(_ key: String,_ symbol: String,_ command: String? = nil,danger: Bool = false,
                    standard: Bool = false,perform: (() -> Void)? = nil) -> UIAction {
            UIAction(title: label(key),image: UIImage(systemName: symbol),attributes: danger ? .destructive : []) { [weak self] _ in
                guard let self,self.state?.busy == false,(fromBrowser ? self.state?.browser?.listing.scope : self.state?.listing?.scope) == scope else { return }
                if let perform { perform() }
                else if standard { self.send(command ?? key,id: id,scope: scope) }
                else { self.send("item-menu",value: command ?? key,id: id,scope: scope) }
            }
        }
        func group(_ items: [UIMenuElement]) -> UIMenu { UIMenu(options: .displayInline,children: items) }
        if item.offline_recovery { return UIMenu(children: [group([action("keep-recovery","doc.on.doc",standard: true)]),group([action("discard-recovery","trash",danger: true,standard: true)])]) }
        if item.trashed {
            let restore = action(item.folder ? "restore-folder" : "restore","arrow.uturn.backward","restore",standard: true)
            let purge = action(item.folder ? "purge-folder" : "purge","trash","purge",danger: true,standard: true)
            return UIMenu(children: [group([restore]),group([purge])])
        }
        if item.id.hasPrefix("collection-") {
            return UIMenu(children: [
                action("rename","pencil","collection-rename",standard: true),
                action("organize-shared-entry","folder",perform: { [weak self] in self?.showMove(id) }),
                action("remove-personal-folder","folder.badge.minus","collection-remove",standard: true)])
        }
        let root = item.menu_root
        let inherited = root.map { $0 != id } ?? item.inherited_share
        let shared = root != nil || inherited
        let writable = shared ? item.menu_writable : true
        let move = action("move","folder",perform: { [weak self] in
            self?.showMove([id],serial: nil,personalBrowser: !shared,itemScope: scope,sharedParent: root)
        })
        let rename = action("rename","pencil",perform: { [weak self] in
            self?.rename(id: id,title: item.title,itemScope: scope)
        })
        let duplicate = action("duplicate","doc.on.doc")
        let accessKey = item.folder || inherited ? "shared-folder-access" : item.owned ? "members-and-access" : "view-share-access"
        var sharing: [UIMenuElement] = []
        if shared { sharing.append(action(accessKey,"person.2","access")) }
        else if item.menu_shareable {
            let title = item.folder ? "share-folder" : item.board ? "share-board" : "share-document"
            sharing.append(action(title,"person.badge.plus","share"))
        }
        if state?.labels["copy-object-link"] != nil { sharing.append(action("copy-object-link","link","link")) }
        var groups: [UIMenuElement] = []
        if item.folder {
            if writable {
                var folderActions: [UIMenuElement] = [
                    action("new","square.and.pencil","new-document"),
                    action("new-board","scribble.variable"),
                    action("new-folder","folder.badge.plus",perform: { [weak self] in self?.presentNewFolder(action: "item-menu",parentID: id,scope: scope) }),
                    rename,
                ]
                if !shared || inherited { folderActions.append(move) }
                if !shared && item.menu_copyable { folderActions.append(duplicate) }
                groups.append(group(folderActions))
            }
        } else {
            var organization: [UIMenuElement] = []
            if shared && !inherited { organization.append(action("copy-shared-to-personal","doc.on.doc","copy")) }
            else if writable {
                organization.append(duplicate)
                organization.append(move)
            }
            organization += [action(item.pinned ? "unpin" : "pin","pin","pin"),action(item.starred ? "unstar" : "star","star","star")]
            groups.append(group(organization))
            let export = UIMenu(title: label(item.board ? "export-board" : "export-document"),image: UIImage(systemName: "square.and.arrow.up"),children: [
                markdownExportMenu { [weak self] mode in
                    guard let self,self.state?.busy == false,
                          (fromBrowser ? self.state?.browser?.listing.scope : self.state?.listing?.scope) == scope else { return }
                    self.send("item-menu",value: "export:" + mode,id: id,scope: scope)
                },
                action("pdf","doc.richtext"),
            ])
            groups.append(group(writable ? [export,rename] : [export]))
        }
        if !sharing.isEmpty { groups.append(group(sharing)) }
        var removal: [UIMenuElement] = []
        if let end = item.share_end, shared && !inherited {
            if item.folder && writable && end == "stop-sharing" {
                removal.append(action("delete-folder","trash","delete",danger: true))
            }
            removal.append(action(end,"trash","end",danger: true))
        } else if writable && (!shared || inherited) {
            let label = item.folder ? (shared ? "delete-child-folder" : "delete-folder") : "delete"
            removal.append(action(label,"trash","delete",danger: true))
        }
        if !removal.isEmpty { groups.append(group(removal)) }
        return UIMenu(children: groups)
    }

    private func isInsideSharedFolder(browser: Bool) -> Bool {
        state?.folder_access == true && (!browser || state?.browser?.personal == false)
    }
    func canModifyFolderContents(browser: Bool) -> Bool {
        !isInsideSharedFolder(browser: browser) || (browser ? state?.browser?.can_create : state?.can_create) == true
    }
    func rowItem(_ id: String,in listing: FeiNavigationState.Listing) -> FeiNavigationState.Item? {
        let inTrash = listing.kind == "trash"
        return state?.items.first { $0.id == id && ($0.trashed || $0.offline_recovery) == inTrash }
    }
    func rowAction(_ key: String,id: String,scope: String,browser: Bool) {
        guard state?.busy == false,let listing = browser ? state?.browser?.listing : state?.listing,
              listing.scope == scope,let item = rowItem(id,in: listing) else { return }
        if item.offline_recovery || item.trashed { send(key,id: id,scope: scope); return }
        if item.id.hasPrefix("collection-") { return }
        let root = item.menu_root
        let inherited = root.map { $0 != id } ?? item.inherited_share
        if key == "delete", root == id {
            send("item-menu",value: "end",id: id,scope: scope)
            return
        }
        if ["delete","move"].contains(key) && inherited && !item.menu_writable { return }
        if key == "move" {
            guard root != id else { return }
            showMove([id],serial: nil,personalBrowser: root == nil,itemScope: scope,sharedParent: root)
            return
        }
        send("item-menu",value: key,id: id,scope: scope)
    }

    func browserActionsItem() -> UIBarButtonItem {
        let item = FeiMarkedBarItem(image: UIImage(systemName: "ellipsis"),primaryAction: nil,menu: deferredActions(note: false,browser: true))
        item.accessibilityIdentifier = "fei.library-actions"
        item.accessibilityLabel = label("more")
        item.isEnabled = state?.busy == false
        browserMore = item
        if let state,state.browser?.personal == false { updateSharedSyncButton(item,state: state,folder: true) }
        return item
    }

    func createSidebarFolder(parentID: String? = nil) {
        guard let state, let browser = state.browser, browser.can_create, !state.busy else { return }
        presentNewFolder(action: "browse-new-folder", parentID: parentID, scope: browser.listing.scope)
    }

    private func presentNewFolder(action: String, parentID: String?, scope: String) {
        let form = FeiRenameController(title: label("new-folder"),placeholder: localized("文件夹名称","Folder name"),
            value: "",save: localized("创建","Create"),cancel: label("cancel")) { [weak self] name in
            self?.send(action,value: action == "item-menu" ? "new-folder:" + name : name,id: parentID,scope: scope)
        }
        let navigation = UINavigationController(rootViewController: form)
        navigation.sheetPresentationController?.detents = [.medium(),.large()]
        present(navigation)
    }

    private func showMove(_ id: String) { showMove([id],serial: nil) }

    func showMove(_ ids: [String], serial: UInt64?, personalBrowser: Bool = false,
                  itemScope: String? = nil, sharedParent: String? = nil) {
        guard let state else { return }
        let browser = hasPadWorkspace || !["notes","folder"].contains(state.kind) && host?.columnWorkspace?.visibleBrowserController != nil
        if serial != nil && (state.shared_session || !["notes","folder"].contains(state.kind) && !browser) { return }
        let selected = Set(ids)
        let shortcuts = itemScope == nil && ids.allSatisfy { id in state.items.contains { $0.id == id && ($0.shared || $0.id.hasPrefix("collection-")) } }
        let rootRoute = browser ? state.browser?.path.first : state.routes.first { $0.key.hasPrefix("folder:") }
        let sharedRoot = itemScope != nil ? sharedParent
            : !shortcuts && isInsideSharedFolder(browser: browser) ? rootRoute?.key.replacingOccurrences(of: "folder:",with: "") : nil
        let folders = state.items.filter { item in
            guard state.database == nil || item.personal && item.menu_root == nil && !item.inherited_share && item.share_end == nil else { return false }
            guard item.folder,!item.trashed,item.id != sharedRoot,item.id.hasPrefix("collection-") == shortcuts, !personalBrowser || item.personal else { return false }
            var parent: String? = item.id
            var seen = Set<String>()
            while let current = parent {
                if selected.contains(current) || !seen.insert(current).inserted { return false }
                if current == sharedRoot { return true }
                parent = state.items.first(where: { $0.id == current })?.parent
            }
            return sharedRoot == nil
        }
        let scope = visibleListing?.scope
        let root = shortcuts ? label("sharing") : sharedRoot.flatMap { root in state.items.first { $0.id == root }?.title } ?? label("root")
        let picker = FeiFolderPicker(title: label(shortcuts ? "organize-shared-entry" : "move"), cancel: label("cancel"), root: root, folders: folders,cancelled: { [weak self] in if let serial { self?.send("batch-move-cancel",serial: serial) } }) { [weak self] folder in
            if let serial { self?.send("batch-move",value: folder ?? "",serial: serial) }
            else if let id = ids.first {
                if let itemScope { self?.send("item-menu",value: "move:" + (folder ?? sharedRoot ?? ""),id: id,scope: itemScope) }
                else if personalBrowser { self?.send("personal-row-action",value: "move:" + (folder ?? ""),id: id,scope: scope) }
                else { self?.send(shortcuts ? "organize-shared-entry" : "move",value: folder ?? sharedRoot ?? "",id: id,scope: scope) }
            }
        }
        present(UINavigationController(rootViewController: picker))
    }

    private func markdownExportMenu(perform: @escaping (String) -> Void) -> UIMenu {
        UIMenu(title: label("export"),image: UIImage(systemName: "doc.text"),children: [
            UIAction(title: label("text-only")) { _ in perform("text") },
            UIAction(title: label("all-content")) { _ in perform("all") },
        ])
    }

    private func rename(id: String?, title: String,browserScope: String? = nil,itemScope: String? = nil) {
        let form = FeiRenameController(title: label("rename"),placeholder: localized("名称","Name"),
            value: title, save: label("save"), cancel: label("cancel")) { [weak self] value in
            if let itemScope { self?.send("item-menu",value: "rename:" + value,id: id,scope: itemScope) }
            else { self?.send("rename",value: value,id: id,scope: browserScope) }
        }
        let navigation = UINavigationController(rootViewController: form)
        navigation.sheetPresentationController?.detents = [.medium(), .large()]
        present(navigation)
    }

}

@_cdecl("fei_ios_navigation_changed")
func feiIOSNavigationChanged(_ json: UnsafePointer<CChar>) {
    let data = Data(String(cString: json).utf8)
    let state:FeiNavigationState
    do { state = try JSONDecoder().decode(FeiNavigationState.self,from: data) }
    catch { return }
    Task { @MainActor in EditorHost.active?.navigationCoordinator?.receive(state) }
}


@MainActor
private final class FeiFolderPicker: UITableViewController, UIAdaptivePresentationControllerDelegate {
    let folders: [FeiNavigationState.Item]
    let rootTitle: String
    let selected: (String?) -> Void
    let cancelled: (() -> Void)?
    private var completed = false

    init(title: String, cancel: String, root: String, folders: [FeiNavigationState.Item], cancelled: (() -> Void)? = nil, selected: @escaping (String?) -> Void) {
        self.folders = folders.sorted { $0.title.localizedStandardCompare($1.title) == .orderedAscending }
        self.rootTitle = root
        self.selected = selected; self.cancelled=cancelled
        super.init(style: .insetGrouped)
        self.title = title
        navigationItem.leftBarButtonItem = UIBarButtonItem(title: cancel, style: .plain, target: self, action: #selector(close))
    }
    required init?(coder: NSCoder) { fatalError("init(coder:) is unsupported") }
    override func viewDidAppear(_ animated: Bool) { super.viewDidAppear(animated); navigationController?.presentationController?.delegate=self }
    private func cancelOnce() { if !completed { completed=true; cancelled?() } }
    func presentationControllerDidDismiss(_ presentationController: UIPresentationController) { cancelOnce() }
    @objc private func close() { cancelOnce(); dismiss(animated: true) }
    override func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int { folders.count + 1 }
    override func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = UITableViewCell(style: .subtitle, reuseIdentifier: nil)
        var content = cell.defaultContentConfiguration()
        content.text = indexPath.row == 0 ? rootTitle : folders[indexPath.row - 1].title
        if indexPath.row > 0, let parent = folders[indexPath.row - 1].parent {
            content.secondaryText = folders.first(where: { $0.id == parent })?.title
        }
        content.image = UIImage(systemName: "folder")
        cell.contentConfiguration = content
        return cell
    }
    override func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        let folder = indexPath.row == 0 ? nil : folders[indexPath.row - 1].id
        completed = true
        dismiss(animated: true) { self.selected(folder) }
    }
}

@MainActor
private final class FeiRenameController: UITableViewController, UITextFieldDelegate {
    private let field = UITextField()
    private let selected: (String) -> Void

    init(title: String, placeholder: String, value: String, save: String, cancel: String, selected: @escaping (String) -> Void) {
        self.selected = selected
        super.init(style: .insetGrouped)
        self.title = title
        field.text = value
        field.placeholder = placeholder
        field.accessibilityLabel = placeholder
        field.accessibilityIdentifier = "fei.rename.title"
        navigationItem.leftBarButtonItem = UIBarButtonItem(title: cancel, style: .plain, target: self, action: #selector(close))
        navigationItem.rightBarButtonItem = UIBarButtonItem(title: save, style: .done, target: self, action: #selector(saveTitle))
        navigationItem.rightBarButtonItem?.accessibilityIdentifier = "fei.rename.save"
        updateSave()
    }
    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }
    override func viewDidLoad() {
        super.viewDidLoad()
        tableView.backgroundColor = .systemGroupedBackground
        tableView.keyboardDismissMode = .interactive
        field.font = .preferredFont(forTextStyle: .body)
        field.adjustsFontForContentSizeCategory = true
        field.returnKeyType = .done
        field.clearButtonMode = .whileEditing
        field.delegate = self
        field.addTarget(self,action: #selector(updateSave),for: .editingChanged)
    }
    override func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int { 1 }
    override func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = UITableViewCell()
        cell.installFormRow(field)
        return cell
    }
    @objc private func updateSave() {
        navigationItem.rightBarButtonItem?.isEnabled = field.text?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty == false
    }
    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        field.becomeFirstResponder()
        field.selectAll(nil)
    }
    @objc private func close() { view.endEditing(true); dismiss(animated: true) }
    @objc private func saveTitle() {
        guard let value = field.text?.trimmingCharacters(in: .whitespacesAndNewlines), !value.isEmpty else { return }
        view.endEditing(true)
        dismiss(animated: true) { self.selected(value) }
    }
    func textFieldShouldReturn(_ textField: UITextField) -> Bool { saveTitle(); return true }
}


@_cdecl("fei_ios_compact_catalogue")
@MainActor func feiIOSCompactCatalogue() -> Bool {
    guard !feiIOSIsPhone(), let host = EditorHost.active,
          let window = host.navigationController?.viewIfLoaded?.window else { return true }
    return window.bounds.width <= window.bounds.height || host.padWorkspace?.visibleBrowserController != nil
}

@_cdecl("fei_ios_is_phone")
func feiIOSIsPhone() -> Bool {
    #if FEI_MOBILE_QA
    if ProcessInfo.processInfo.environment["FEI_QA_PHONE_WINDOW"] == "1" { return true }
    #endif
    return UIDevice.current.userInterfaceIdiom == .phone
}

@_cdecl("fei_ios_supports_workspace_browser")
@MainActor
func feiIOSSupportsWorkspaceBrowser() -> Bool {
    EditorHost.active?.columnWorkspace?.allowsWideEditorTools ?? !feiIOSIsPhone()
}


@_cdecl("fei_ios_present_batch_move")
@MainActor
func feiIOSPresentBatchMove(_ json: UnsafePointer<CChar>) {
    struct Request: Decodable, Sendable { let serial: UInt64; let ids: [String] }
    guard let request = try? JSONDecoder().decode(Request.self,from: Data(String(cString: json).utf8)) else { return }
    DispatchQueue.main.async { EditorHost.active?.navigationCoordinator?.showMove(request.ids,serial: request.serial) }
}
