// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.
import UIKit

@MainActor
final class FeiCommentsController: UITableViewController, UIPopoverPresentationControllerDelegate {
    struct State: Decodable {
        struct Thread: Decodable {
            struct Message: Decodable {
                let id: String
                let text: String
                let time: UInt64
                let mine: Bool
                let unread: Bool
                let new_reply: Bool
                let edited: Bool
                let author: String
            }
            let id: String
            let quote: String
            let resolved: Bool
            let locatable: Bool
            let messages: [Message]
        }
        struct Compose: Decodable { let quote: String; let title: String; let thread: String? }
        let serial: UInt64
        let current: String?
        let writable: Bool
        let new_quote: String?
        let threads: [Thread]
        let compose: Compose?
        let labels: [String: String]
        let contextual: Bool
        let source: [Double]?
        let resolved: Bool
    }

    private static weak var active: FeiCommentsController?
    static var requestedMessage: String?
    static func displays(_ id: String) -> Bool {
        guard UIApplication.shared.applicationState == .active,let active,active.appeared,active.viewIfLoaded?.window != nil else { return false }
        return (active.tableView.indexPathsForVisibleRows ?? []).contains { path in
            guard let row = active.row(at:path) else { return false }
            return row.thread.id == id && active.isExpanded(row.thread)
        }
    }
    private func revealRequestedReply() {
        guard let requested = Self.requestedMessage else { return }
        for (section,thread) in visibleThreads.enumerated() where isExpanded(thread) {
            if let row = thread.messages.firstIndex(where:{ $0.id == requested }) {
                tableView.scrollToRow(at:IndexPath(row:row,section:section),at:.middle,animated:false)
                Self.requestedMessage = nil
                return
            }
        }
    }
    private var state: State
    private lazy var filter = UISegmentedControl(items: [label("active"), label("resolved")])
    private var visibleThreads: [State.Thread] { state.threads.filter { $0.resolved == (state.contextual ? false : state.resolved) } }
    private func isExpanded(_ thread: State.Thread) -> Bool { !state.contextual || thread.id == state.current }
    private var readCheckScheduled = false
    private var appeared = false
    private var offeredInitial = false
    private var replacingPresentation = false

    init(_ state: State) { self.state = state; super.init(style: .insetGrouped) }
    required init?(coder: NSCoder) { fatalError("init(coder:) is unsupported") }

    override func viewDidLoad() {
        super.viewDidLoad()
        title = label("title")
        tableView.accessibilityIdentifier = "fei.comments.list"
        tableView.register(UITableViewCell.self, forCellReuseIdentifier: "comment")
        tableView.rowHeight = UITableView.automaticDimension
        tableView.estimatedRowHeight = 64
        filter.selectedSegmentIndex = 0
        filter.accessibilityIdentifier = "fei.comments.filter"
        filter.addTarget(self, action: #selector(filterChanged), for: .valueChanged)
        NotificationCenter.default.addObserver(self, selector: #selector(scheduleReadCheck), name: UIScene.didActivateNotification, object: nil)
        apply(state)
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        appeared = true
        if let current = state.current, let section = visibleThreads.firstIndex(where: { $0.id == current }) {
            tableView.scrollToRow(at: IndexPath(row: 0, section: section), at: .top, animated: false)
        }
        revealRequestedReply()
        if !offeredInitial, let compose = state.compose {
            offeredInitial = true
            presentComposer(title: compose.title, quote: compose.quote, action: compose.thread == nil ? "new" : "reply", thread: compose.thread)
        }
        acknowledgeVisibleReplies()
    }

    override func viewWillDisappear(_ animated: Bool) {
        appeared = false
        super.viewWillDisappear(animated)
    }

    private func acknowledgeVisibleReplies() {
        guard appeared, view.window?.windowScene?.activationState == .foregroundActive,
              presentedViewController == nil, navigationController?.presentedViewController == nil else { return }
        for id in visibleUnreadReplies { send("read-reply", message: id) }
    }

    var visibleUnreadReplies: [String] {
        (tableView.indexPathsForVisibleRows ?? []).compactMap { path in
            guard let row = row(at: path), isExpanded(row.thread),
                  let message = row.message, message.unread else { return nil }
            return message.id
        }
    }

    @objc private func scheduleReadCheck() {
        guard !readCheckScheduled else { return }
        readCheckScheduled = true
        DispatchQueue.main.async { [weak self] in
            self?.readCheckScheduled = false
            self?.acknowledgeVisibleReplies()
        }
    }

    override func tableView(_ tableView: UITableView, willDisplay cell: UITableViewCell, forRowAt indexPath: IndexPath) {
        guard row(at: indexPath)?.message?.unread == true else { return }
        scheduleReadCheck()
    }

    private func label(_ key: String) -> String { state.labels[key] ?? key }

    private func apply(_ state: State) {
        self.state = state
        guard isViewLoaded else { return }
        filter.selectedSegmentIndex = state.resolved ? 1 : 0
        navigationItem.titleView = state.contextual ? nil : filter
        let close = UIBarButtonItem(image: UIImage(systemName: "xmark"), style: .plain, target: self, action: #selector(done))
        close.accessibilityLabel = label("close")
        close.accessibilityIdentifier = "fei.comments.close"
        navigationItem.leftBarButtonItem = close
        if state.contextual {
            let all = UIBarButtonItem(image: UIImage(systemName: "list.bullet"), primaryAction: UIAction { [weak self] _ in self?.send("all") })
            all.accessibilityLabel = label("all")
            all.accessibilityIdentifier = "fei.comments.all"
            navigationItem.rightBarButtonItem = all
        } else if state.writable {
            let add = UIBarButtonItem(systemItem: .add, primaryAction: UIAction(title: label("new")) { [weak self] _ in
                guard let self else { return }
                self.presentComposer(title: self.label("new"), quote: self.state.new_quote, action: "new")
            })
            add.accessibilityLabel = label("new")
            add.accessibilityIdentifier = "fei.comments.new"
            navigationItem.rightBarButtonItem = add
        } else { navigationItem.rightBarButtonItem = nil }
        updateList()
    }

    @objc private func filterChanged() { send("filter", text: filter.selectedSegmentIndex == 1 ? "resolved" : "open") }

    private func updateList() {
        if visibleThreads.isEmpty {
            let message = UILabel()
            message.textAlignment = .center
            message.textColor = .secondaryLabel
            message.font = .preferredFont(forTextStyle: .subheadline)
            message.text = label(state.resolved ? "none_resolved" : "none")
            tableView.backgroundView = message
        } else { tableView.backgroundView = nil }
        tableView.reloadData()
        if appeared { revealRequestedReply() }
    }

    func presentationController(_ controller: UIPresentationController, prepare adaptivePresentationController: UIPresentationController) {
        if let sheet = adaptivePresentationController as? UISheetPresentationController {
            sheet.detents = [.medium(), .large()]
            sheet.prefersGrabberVisible = true
        }
    }

    @objc private func done() {
        send("close")
        dismiss(animated: true)
    }

    private func notifyDismissed() {
        if !replacingPresentation { send("close") }
    }

    func presentationControllerDidDismiss(_ presentationController: UIPresentationController) { notifyDismissed() }
    func popoverPresentationControllerDidDismissPopover(_ popoverPresentationController: UIPopoverPresentationController) { notifyDismissed() }

    private func send(_ action: String, thread: String? = nil, message: String? = nil, text: String? = nil) {
        var fields = ["action": action]
        fields["thread"] = thread
        fields["message"] = message
        fields["text"] = text
        guard let data = try? JSONEncoder().encode(fields), let value = String(data: data, encoding: .utf8),
              let payload = try? JSONSerialization.data(withJSONObject: ["action": "comment-action", "selection_serial": state.serial, "value": value]),
              let json = String(data: payload, encoding: .utf8) else { return }
        json.withCString { fei_ios_command($0) }
    }

    private struct Row {
        let thread: State.Thread
        let message: State.Thread.Message?
        let first: Bool
    }

    private enum RowAction: String {
        case reply, jump, resolve, reopen, edit, delete

        var symbol: String {
            switch self {
            case .reply: return "arrowshape.turn.up.left"
            case .jump: return "arrow.up.left"
            case .resolve: return "archivebox"
            case .reopen: return "arrow.uturn.backward"
            case .edit: return "pencil"
            case .delete: return "trash"
            }
        }

        func color(accent: UIColor) -> UIColor {
            switch self {
            case .resolve: return .systemGreen
            case .delete: return .systemRed
            case .jump: return .systemGray
            case .reply, .edit, .reopen: return accent
            }
        }
    }

    private func row(at indexPath: IndexPath) -> Row? {
        let threads = visibleThreads
        guard threads.indices.contains(indexPath.section) else { return nil }
        let thread = threads[indexPath.section]
        let message = thread.messages.indices.contains(indexPath.row) ? thread.messages[indexPath.row] : nil
        return Row(thread: thread, message: message, first: indexPath.row == 0)
    }

    override func numberOfSections(in tableView: UITableView) -> Int { visibleThreads.count }
    override func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        let thread = visibleThreads[section]
        return isExpanded(thread) ? max(1, thread.messages.count) : 1
    }
    override func tableView(_ tableView: UITableView, titleForHeaderInSection section: Int) -> String? { visibleThreads[section].quote }

    override func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        guard let row = row(at: indexPath), !isExpanded(row.thread) || !state.contextual else { return }
        send("select", thread: row.thread.id)
    }

    override func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: "comment", for: indexPath)
        guard let row = row(at: indexPath) else { return cell }
        let expanded = isExpanded(row.thread)
        var content = UIListContentConfiguration.subtitleCell()
        content.text = row.message?.text ?? row.thread.quote
        content.textProperties.numberOfLines = expanded ? 0 : 2
        if expanded, let message = row.message {
            var author = message.author + "  ·  " + Date(timeIntervalSince1970: TimeInterval(message.time)).formatted(date: .abbreviated, time: .shortened)
            if message.edited { author += "  ·  " + label("edited") }
            content.secondaryText = message.new_reply ? label("new_reply") + "  ·  " + author : author
            content.secondaryTextProperties.numberOfLines = 0
        }
        cell.contentConfiguration = content
        cell.accessoryType = expanded ? .none : .disclosureIndicator
        cell.selectionStyle = expanded && state.contextual ? .none : .default
        cell.accessibilityIdentifier = expanded ? "fei.comments.message" : "fei.comments.preview"
        cell.accessibilityCustomActions = menuActions(for: row).map { command in
            UIAccessibilityCustomAction(name: label(command.rawValue)) { [weak self] _ in
                self?.perform(command, on: row) ?? false
            }
        }
        return cell
    }

    private func messageActions(for row: Row) -> [RowAction] {
        state.writable && !row.thread.resolved && row.message?.mine == true ? [.edit, .delete] : []
    }

    private func menuActions(for row: Row) -> [RowAction] {
        var actions: [RowAction] = []
        if state.writable && !row.thread.resolved { actions.append(.reply) }
        if row.thread.locatable { actions.append(.jump) }
        if state.writable { actions.append(row.thread.resolved ? .reopen : .resolve) }
        return actions + messageActions(for: row)
    }

    override func tableView(_ tableView: UITableView, leadingSwipeActionsConfigurationForRowAt indexPath: IndexPath) -> UISwipeActionsConfiguration? {
        guard let row = row(at: indexPath) else { return nil }
        let actions = menuActions(for: row)
        let leading = actions.filter { $0 == .reply || $0 == .jump }
        return leading.isEmpty ? nil : swipe(leading, on: row)
    }

    override func tableView(_ tableView: UITableView, trailingSwipeActionsConfigurationForRowAt indexPath: IndexPath) -> UISwipeActionsConfiguration? {
        guard let row = row(at: indexPath) else { return nil }
        var actions = messageActions(for: row)
        if row.first && state.writable { actions.insert(row.thread.resolved ? .reopen : .resolve, at: 0) }
        return actions.isEmpty ? nil : swipe(actions, on: row)
    }

    private func swipe(_ commands: [RowAction], on row: Row) -> UISwipeActionsConfiguration {
        let actions = commands.map { command in
            let action = UIContextualAction(style: command == .delete ? .destructive : .normal, title: label(command.rawValue)) { [weak self] _, _, finish in
                finish(self?.perform(command, on: row) ?? false)
            }
            action.image = UIImage(systemName: command.symbol)
            action.backgroundColor = command.color(accent: view.tintColor)
            return action
        }
        let configuration = UISwipeActionsConfiguration(actions: actions)
        configuration.performsFirstActionWithFullSwipe = false
        return configuration
    }

    override func tableView(_ tableView: UITableView, contextMenuConfigurationForRowAt indexPath: IndexPath, point: CGPoint) -> UIContextMenuConfiguration? {
        guard let row = row(at: indexPath), !menuActions(for: row).isEmpty else { return nil }
        let id = (row.message?.id ?? row.thread.id) as NSString
        return UIContextMenuConfiguration(identifier: id, previewProvider: nil) { [weak self] _ in
            guard let self else { return nil }
            let own = self.messageActions(for: row)
            let commands = self.menuActions(for: row)
            var groups: [UIMenuElement] = commands.filter { !own.contains($0) }.map { self.menuAction($0, on: row) }
            if !own.isEmpty {
                groups.append(UIMenu(options: .displayInline, children: own.map { self.menuAction($0, on: row) }))
            }
            return UIMenu(children: groups)
        }
    }

    private func menuAction(_ command: RowAction, on row: Row) -> UIAction {
        UIAction(title: label(command.rawValue), image: UIImage(systemName: command.symbol),
                 attributes: command == .delete ? .destructive : []) { [weak self] _ in
            self?.perform(command, on: row)
        }
    }

    @discardableResult
    private func perform(_ command: RowAction, on original: Row) -> Bool {
        guard let thread = visibleThreads.first(where: { $0.id == original.thread.id }) else { return false }
        let message = thread.messages.first { $0.id == original.message?.id }
        let row = Row(thread: thread, message: message, first: original.first)
        guard menuActions(for: row).contains(command), presentedViewController == nil else { return false }
        switch command {
        case .reply:
            presentComposer(title: label("reply_title"), quote: thread.quote, action: "reply", thread: thread.id)
        case .jump:
            replacingPresentation = true
            navigationController?.dismiss(animated: true) { self.send("jump", thread: thread.id) }
        case .resolve, .reopen:
            send("resolve", thread: thread.id)
        case .edit:
            guard let message else { return false }
            presentComposer(title: label(row.first ? "edit_title" : "edit_reply"), quote: thread.quote, initial: message.text, action: "edit", thread: thread.id, message: message.id)
        case .delete:
            guard let message else { return false }
            let prompt = UIAlertController(title: label("delete"), message: message.text, preferredStyle: .alert)
            prompt.addAction(UIAlertAction(title: label("cancel"), style: .cancel))
            prompt.addAction(UIAlertAction(title: label("delete"), style: .destructive) { [weak self] _ in
                self?.send("delete", thread: thread.id, message: message.id)
            })
            present(prompt, animated: true)
        }
        return true
    }

    private func composer(title: String, action: String, quote: String?, initial: String) -> FeiCommentComposer {
        let submit = label(action == "new" ? "add" : action == "edit" ? "save" : "reply")
        return FeiCommentComposer(title: title, submit: submit, quote: quote,
            placeholder: label(action == "reply" ? "reply_input" : "input"), initial: initial, cancel: label("cancel"))
    }

    private func presentComposer(title: String, quote: String? = nil, initial: String = "", action: String, thread: String? = nil, message: String? = nil) {
        let form = composer(title: title, action: action, quote: quote, initial: initial)
        form.result = { [weak self] text in
            guard let self else { return }
            if let text { self.send(action, thread: thread, message: message, text: text) }
            else if action == "new" { self.send("cancel") }
        }
        let navigation = UINavigationController(rootViewController: form)
        navigation.modalPresentationStyle = .formSheet
        navigation.isModalInPresentation = true
        present(navigation, animated: true)
    }

    static func present(_ state: State) {
        DispatchQueue.main.async {
            if let visible = active, visible.navigationController?.presentingViewController != nil {
                visible.apply(state)
                return
            }
            guard let editor = EditorHost.active,
                  let host = editor.navigationController?.topViewController, host.presentedViewController == nil else { return }
            host.view.endEditing(true)
            let body = FeiCommentsController(state)
            if let compose = state.compose, state.contextual {
                let form = body.composer(title: compose.title, action: compose.thread == nil ? "new" : "reply", quote: compose.quote, initial: "")
                form.result = { text in
                    if let text { body.send(compose.thread == nil ? "new" : "reply", thread: compose.thread, text: text) }
                    else { body.send("cancel") }
                }
                let navigation = UINavigationController(rootViewController: form)
                navigation.modalPresentationStyle = .formSheet
                navigation.isModalInPresentation = true
                navigation.overrideUserInterfaceStyle = editor.navigationCoordinator?.interfaceAppearance ?? .unspecified
                host.present(navigation, animated: true)
                return
            }
            active = body
            let navigation = UINavigationController(rootViewController: body)
            navigation.overrideUserInterfaceStyle = editor.navigationCoordinator?.interfaceAppearance ?? .unspecified
            if state.contextual, host.traitCollection.horizontalSizeClass == .regular, host.view.bounds.width >= 600,
               let source = state.source, source.count == 2,
               let target = editor.commentSourceRect(CGPoint(x: source[0], y: source[1]), in: host.view) {
                navigation.modalPresentationStyle = .popover
                navigation.preferredContentSize = CGSize(width: 340, height: 325)
                if let popover = navigation.popoverPresentationController {
                    popover.sourceView = host.view
                    popover.sourceRect = target
                    popover.permittedArrowDirections = [.right, .left, .up, .down]
                    popover.delegate = body
                }
            } else if host.traitCollection.horizontalSizeClass == .regular {
                navigation.modalPresentationStyle = .formSheet
                navigation.preferredContentSize = CGSize(width: 520, height: 600)
            } else {
                navigation.modalPresentationStyle = .pageSheet
                if let sheet = navigation.sheetPresentationController {
                    sheet.detents = [.medium(), .large()]
                    sheet.prefersGrabberVisible = true
                }
            }
            navigation.presentationController?.delegate = body
            host.present(navigation, animated: true)
        }
    }

    static func update(_ state: State) {
        DispatchQueue.main.async {
            guard let active, active.state.serial == state.serial else { return }
            if active.state.contextual && !state.contextual && active.navigationController?.modalPresentationStyle == .popover {
                active.replacingPresentation = true
                active.dismiss(animated: true) {
                    if Self.active === active { Self.active = nil }
                    Self.present(state)
                }
            } else {
                active.apply(state)
            }
        }
    }

    static func dismiss(serial: UInt64) {
        DispatchQueue.main.async {
            guard let active, active.state.serial == serial else { return }
            active.replacingPresentation = true
            Self.active = nil
            active.dismiss(animated: true)
        }
    }
}

@MainActor
private final class FeiCommentComposer: UIViewController, UITextViewDelegate {
    var result: ((String?) -> Void)?
    private let quote: String?
    private let submit: String
    private let placeholder: String
    private let initial: String
    private let cancel: String
    private let text = UITextView()
    private let send = UIBarButtonItem()

    init(title: String, submit: String, quote: String?, placeholder: String, initial: String, cancel: String) {
        self.submit = submit
        self.quote = quote
        self.placeholder = placeholder
        self.initial = initial
        self.cancel = cancel
        super.init(nibName: nil, bundle: nil)
        self.title = title
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is unsupported") }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemGroupedBackground
        text.font = .preferredFont(forTextStyle: .body)
        text.adjustsFontForContentSizeCategory = true
        text.backgroundColor = .secondarySystemGroupedBackground
        text.text = initial
        text.delegate = self
        text.layer.cornerRadius = 10
        text.accessibilityLabel = placeholder
        text.accessibilityIdentifier = "fei.comments.input"
        let field = UIStackView()
        field.axis = .vertical
        field.spacing = 12
        field.translatesAutoresizingMaskIntoConstraints = false
        if let quote {
            let preview = UILabel()
            preview.font = .preferredFont(forTextStyle: .subheadline)
            preview.textColor = .secondaryLabel
            preview.numberOfLines = 3
            preview.text = quote
            field.addArrangedSubview(preview)
        }
        field.addArrangedSubview(text)
        view.addSubview(field)
        NSLayoutConstraint.activate([
            field.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 16),
            field.leadingAnchor.constraint(equalTo: view.layoutMarginsGuide.leadingAnchor),
            field.trailingAnchor.constraint(equalTo: view.layoutMarginsGuide.trailingAnchor),
            field.bottomAnchor.constraint(lessThanOrEqualTo: view.keyboardLayoutGuide.topAnchor, constant: -12),
            text.heightAnchor.constraint(equalToConstant: 120),
        ])
        navigationItem.leftBarButtonItem = UIBarButtonItem(title: cancel, style: .plain, target: self, action: #selector(dismissForm))
        send.title = submit
        send.style = .done
        send.target = self
        send.action = #selector(sendForm)
        send.accessibilityIdentifier = "fei.comments.send"
        navigationItem.rightBarButtonItem = send
        textViewDidChange(text)
    }

    override func viewDidAppear(_ animated: Bool) { super.viewDidAppear(animated); text.becomeFirstResponder() }

    func textViewDidChange(_ textView: UITextView) {
        let value = textView.text.trimmingCharacters(in: .whitespacesAndNewlines)
        send.isEnabled = !value.isEmpty && value.unicodeScalars.count <= 8_000
    }

    @objc private func dismissForm() { dismiss(animated: true) { self.result?(nil) } }
    @objc private func sendForm() { if send.isEnabled { dismiss(animated: true) { self.result?(self.text.text) } } }
}

@_cdecl("fei_ios_dismiss_comments")
@MainActor
func feiIOSDismissComments(_ serial: UInt64) { FeiCommentsController.dismiss(serial: serial) }

@_cdecl("fei_ios_present_comments")
@MainActor
func feiIOSPresentComments(_ json: UnsafePointer<CChar>) {
    guard let state = try? JSONDecoder().decode(FeiCommentsController.State.self, from: Data(String(cString: json).utf8)) else { return }
    FeiCommentsController.present(state)
}

@_cdecl("fei_ios_update_comments")
@MainActor
func feiIOSUpdateComments(_ json: UnsafePointer<CChar>) {
    guard let state = try? JSONDecoder().decode(FeiCommentsController.State.self, from: Data(String(cString: json).utf8)) else { return }
    FeiCommentsController.update(state)
}
