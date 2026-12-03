import UIKit
import UIKit.UIGestureRecognizerSubclass

enum FeiEditorToolsPresentation {
    case compact, docked, navigation
}

@MainActor
final class FeiEditorToolbar: UIToolbar, UIScrollViewDelegate {
    /// A fixed Latin Aa avoids the localized CJK textformat symbol variants.
    static var formatIcon: UIImage { formatIcon(scale: 1) }

    static func menuFormatIcon(compatibleWith traits: UITraitCollection?) -> UIImage {
        let size = min(24,UIFontMetrics(forTextStyle: .body).scaledValue(for: 20,compatibleWith: traits))
        return formatIcon(scale: size / 20,width: .condensed)
    }

    private static func formatIcon(scale: CGFloat,width: UIFont.Width = .standard) -> UIImage {
        let size = CGSize(width: 26 * scale,height: 24 * scale)
        let font = UIFont.systemFont(ofSize: 20 * scale,weight: .regular,width: width)
        return UIGraphicsImageRenderer(size: size).image { _ in
            let text = "Aa" as NSString
            let bounds = text.size(withAttributes: [.font:font])
            text.draw(at: CGPoint(x:(size.width-bounds.width)/2,y:(size.height-bounds.height)/2),withAttributes: [.font:font,.foregroundColor:UIColor.label])
        }.withRenderingMode(.alwaysTemplate)
    }

    private static let gripIcon: UIImage = {
        let size = CGSize(width: 12, height: 18)
        return UIGraphicsImageRenderer(size: size).image { _ in
            UIColor.black.setFill()
            for x in [1, 7] {
                for y in [2, 8, 14] {
                    UIBezierPath(ovalIn: CGRect(x: x, y: y, width: 3, height: 3)).fill()
                }
            }
        }.withRenderingMode(.alwaysTemplate)
    }()

    static let preferredHeight: CGFloat = 52
    private weak var coordinator: FeiNavigationCoordinator?
    private var state: FeiNavigationState?
    private var mode: String?
    private var topTools = false
    private var showingCompose = false
    let componentBar = UIToolbar()
    private(set) var hasComponentRow = false
    var onComponentRowChanged: (() -> Void)?
    private var slashButton: UIBarButtonItem?
    private var editingAllowed = false
    private var labels: [String:String] = [:]
    private var keyboardVisible = false
    private let keyboardButton = UIBarButtonItem()
    private var tableButton: UIBarButtonItem?
    private var blockButton: UIBarButtonItem?
    private var commandButtons: [UIBarButtonItem] = []
    private var typing = false
    private var showsBlockActions = false
    private var insertScope: String?
    private var inlineFormatScope: String?
    private(set) var inlineFormatMode: FeiNavigationState.InlineFormat.Mode?
    private var inlineFormatItems: [UIBarButtonItem] = []
    private(set) var navigationItems: [UIBarButtonItem] = []
    private let phoneEditingGlass = UIVisualEffectView()
    private let phoneEditingScroll = EditingScrollView()
    private let phoneEditingStack = UIStackView()
    private let moveGrip = UIButton(type:.system)
    private let commandClip = UIView()
    private let commandRow = UIView()
    private var dockAnimator: UIViewPropertyAnimator?
    private var interruptedWidth: CGFloat?
    private var naturalStripWidth: CGFloat = 260
    private let gripWidth: CGFloat = 24
    private let commandInset: CGFloat = 19
    private let foldedSize: CGFloat = 36
    private var dragOrigin: CGPoint?
    private var dragCenter: CGPoint?
    private var preferredCenter: CGPoint? = {
        guard let xy = UserDefaults.standard.array(forKey:"editor.toolbar.center") as? [Double],xy.count == 2 else { return nil }
        return CGPoint(x:xy[0],y:xy[1])
    }()
    private var dockEdge = UserDefaults.standard.string(forKey:"editor.toolbar.side")
    private var isFolded = UserDefaults.standard.bool(forKey:"editor.toolbar.folded")
    private let fixedLeading = UIStackView()
    private let fixedTrailing = UIStackView()
    private var phoneEditingCommands: EditingCommands?
    private var phoneEditingButtons: [(item: UIBarButtonItem, button: UIButton)] = []
    private var phoneFormatIcon: (pointSize: CGFloat, image: UIImage)?

    private struct EditingCommands {
        let checklist, table, slash, block, styles, insert, undo, keyboard: UIBarButtonItem
        var components: [UIBarButtonItem] { [checklist,table,slash,block] }
        var all: [UIBarButtonItem] { [styles,checklist,insert,block,undo,keyboard] }
    }

    /// The visible selection follows the glyph. The whole 44 pt button remains tappable.
    private final class EditingButton: UIButton {
        private let selectionPlate = CALayer()
        override init(frame: CGRect) {
            super.init(frame: frame)
            selectionPlate.cornerRadius = 10
            selectionPlate.cornerCurve = .continuous
            layer.insertSublayer(selectionPlate, at: 0)
        }
        required init?(coder: NSCoder) { fatalError("init(coder:) is unsupported") }
        func updatePlate(_ color: UIColor?) {
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            selectionPlate.backgroundColor = color?.resolvedColor(with: traitCollection).cgColor
            CATransaction.commit()
            setNeedsLayout()
        }
        override func layoutSubviews() {
            super.layoutSubviews()
            let content = title(for: .normal) == nil ? imageView?.bounds.width : titleLabel?.intrinsicContentSize.width
            let w = min(bounds.width - 6, max(30, (content ?? 18) + 12))
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            selectionPlate.frame = CGRect(x:(bounds.width-w)/2,y:(bounds.height-30)/2,width:w,height:30)
            CATransaction.commit()
        }
    }

    // UIPanGestureRecognizer can consume the first few samples before it begins,
    // especially at the split-view boundary. Keep the original finger position.
    private final class ToolbarPan: UIPanGestureRecognizer {
        private var startInWindow: CGPoint?
        override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
            if startInWindow == nil { startInWindow = touches.first?.location(in: view?.window) }
            super.touchesBegan(touches, with: event)
        }
        override func reset() {
            super.reset()
            startInWindow = nil
        }
        func movement(in area: UIView) -> CGPoint {
            guard let startInWindow, let window = area.window else { return translation(in: area) }
            let start = area.convert(startInWindow, from: window)
            let current = location(in: area)
            return CGPoint(x: current.x - start.x, y: current.y - start.y)
        }
    }

    private final class EditingScrollView: UIScrollView {
        override func touchesShouldCancel(in view: UIView) -> Bool {
            if view is UIButton { return true }
            return super.touchesShouldCancel(in: view)
        }
    }

    init() {
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        accessibilityIdentifier = "fei.editor.toolbar"
        keyboardButton.target = self
        keyboardButton.action = #selector(keyboardCommand)
        keyboardButton.accessibilityIdentifier = "fei.edit.keyboard"
        keyboardButton.image = UIImage(systemName:"keyboard")
        componentBar.translatesAutoresizingMaskIntoConstraints = false
        componentBar.accessibilityIdentifier = "fei.editor.components"
        componentBar.isHidden = true
    }
    required init?(coder: NSCoder) { fatalError("init(coder:) is unsupported") }
    private func spacer() -> UIBarButtonItem { UIBarButtonItem(barButtonSystemItem: .flexibleSpace,target: nil,action: nil) }
    private func button(_ symbol:String,_ key:String,_ id:String,_ selector:Selector) -> UIBarButtonItem {
        let item = UIBarButtonItem(image: symbol == "textformat.size" ? Self.formatIcon : UIImage(systemName: symbol),style: .plain,target: self,action: selector)
        item.accessibilityLabel = labels[key] ?? key
        item.accessibilityIdentifier = "fei.edit."+id
        return item
    }
    private func undoItem() -> UIBarButtonItem {
        let undo = UIAction { [weak self] _ in self?.send("undo") }
        let redo = UIAction(title: labels["redo"] ?? "Redo",image: UIImage(systemName: "arrow.uturn.forward")) { [weak self] _ in self?.send("redo") }
        let item = UIBarButtonItem(image: UIImage(systemName: "arrow.uturn.backward"),primaryAction: undo,menu: UIMenu(children: [redo]))
        item.accessibilityIdentifier = "fei.edit.undo"
        item.accessibilityLabel = labels["undo"]
        return item
    }
    private func editingCommands(block: UIBarButtonItem) -> EditingCommands {
        return EditingCommands(
            checklist: button("checklist","todo","list",#selector(listCommand)),
            table: button("tablecells","table","table",#selector(tableCommand)),
            slash: button("slash.circle","slash","slash",#selector(slashCommand)),
            block: block,
            styles: button("textformat.size","format-text","styles",#selector(stylesCommand)),
            insert: button("plus","insert","insert",#selector(insertCommand)),
            undo: undoItem(), keyboard: keyboardButton
        )
    }
    private func makeInlineFormatItems(_ mode: FeiNavigationState.InlineFormat.Mode, includeUndo: Bool) -> [UIBarButtonItem] {
        let back = button("chevron.backward","back","styles",#selector(stylesCommand))
        let options: [UIBarButtonItem]
        switch mode {
        case .paragraph:
            let styles = [("text",labels["text"] ?? "Text")] + (1...3).map { ("heading\($0)","H\($0)") }
            options = styles.map { key,title in
                let item = UIBarButtonItem(title: title,style: .plain,target: self,action: #selector(inlineFormatCommand(_:)))
                item.accessibilityIdentifier = "fei.edit.paragraph." + key
                item.accessibilityLabel = labels[key]
                return item
            }
        case .text:
            options = [("bold","bold"),("italic","italic"),("underline","underline"),("strike","strikethrough")].map { key,symbol in
                button(symbol,key,"text-style." + key,#selector(inlineFormatCommand(_:)))
            }
        }
        let more = button("ellipsis","format-more","full-format",#selector(fullFormatCommand))
        let existingLink = state?.existing_link == true ? existingLinkActions() : []
        let addLink = mode == .text && existingLink.isEmpty ? [quickAction("link","link","insert-link")] : []
        return [back] + existingLink + options + addLink + [more] + (includeUndo ? [undoItem(),keyboardButton] : [])
    }

    static func inlineFormatMode(for identifier: String) -> FeiNavigationState.InlineFormat.Mode? {
        if identifier.hasPrefix("fei.edit.paragraph.") { return .paragraph }
        if identifier.hasPrefix("fei.edit.text-style.") { return .text }
        return nil
    }

    private var presentation: FeiEditorToolsPresentation = .compact

    private func needsComponentRow(_ state: FeiNavigationState) -> Bool { false }
    override func layoutSubviews() {
        super.layoutSubviews()
        placeFloatingBar()
        updateScrollCue()
        if let state,needsComponentRow(state) != hasComponentRow { update(state,coordinator: coordinator,typing: typing,presentation: presentation) }
    }
    func update(_ next: FeiNavigationState,coordinator: FeiNavigationCoordinator?,typing: Bool,presentation: FeiEditorToolsPresentation) {
        let slashChanged = state?.slash_row != next.slash_row
        let scopeChanged = state?.editor_scope != next.editor_scope || state?.busy != next.busy
        let selectedTextChanged = state?.inline_format?.mode != next.inline_format?.mode
        let targetChanged = state?.enclosing_container != next.enclosing_container || state?.existing_link != next.existing_link || state?.image_target != next.image_target || state?.image_croppable != next.image_croppable || state?.context_object != next.context_object || state?.object_shortcut_state != next.object_shortcut_state || state?.table_active != next.table_active
        let rangeChanged = state?.block_range != next.block_range || state?.busy != next.busy
        state = next; self.coordinator = coordinator
        self.typing = typing
        let presentationChanged = self.presentation != presentation
        self.presentation = presentation
        if state?.context_object != next.context_object || state?.table_active != next.table_active || state?.image_target != next.image_target || inlineFormatScope != next.editor_scope || next.kind != "note" || !next.can_edit || next.block_range != nil || next.find_active || next.board_open || next.conflict_review || next.inline_format == nil && !next.composing_text {
            inlineFormatScope = nil
        }
        if insertScope != next.editor_scope || !next.can_edit || next.kind != "note" || next.block_range != nil || next.find_active || next.board_open {
            if insertScope != nil { mode = nil }
            insertScope = nil
        }
        let nextInlineMode = inlineFormatScope == nil ? nil : next.composing_text ? inlineFormatMode : next.inline_format?.mode
        let inlineToolsChanged = inlineFormatMode != nextInlineMode
        inlineFormatMode = nextInlineMode
        let compact = presentation == .compact
        let topTools = presentation == .navigation
        if compact && phoneEditingGlass.superview == nil { installPhoneEditingStrip() }
        let palette = next.theme ?? .system
        tintColor = .label
        let appearance = UIToolbarAppearance()
        appearance.configureWithTransparentBackground()
        if #unavailable(iOS 26.0), !(compact && next.kind == "note") {
            appearance.backgroundEffect = UIBlurEffect(style: .systemChromeMaterial)
            if let color = palette.chromeColor { appearance.backgroundColor = color.withAlphaComponent(0.65) }
        }
        for bar in [self,componentBar] {
            bar.tintColor = .label
            bar.standardAppearance = appearance; bar.scrollEdgeAppearance = appearance; bar.compactAppearance = appearance; bar.compactScrollEdgeAppearance = appearance
        }
        let nextMode: String
        if next.kind == "history-preview" { nextMode = "preview" }
        else if next.reading && next.write_allowed { nextMode = "read-only" }
        else if next.block_range != nil { nextMode = "block-range" }
        else if next.can_edit { nextMode = typing ? "editing" : "idle" }
        else { nextMode = "locked" }
        let stacked = needsComponentRow(next)
        let blockTools = next.can_edit && (!compact || nextMode == "editing" || next.block_selected)
        let labelsChanged = labels != next.labels
        if labelsChanged { phoneEditingCommands = nil }
        let showCompose = compact && next.kind == "note" && next.current != nil && next.can_create && !typing
        if scopeChanged || slashChanged || selectedTextChanged || targetChanged || inlineToolsChanged || presentationChanged || mode != nextMode || labelsChanged || hasComponentRow != stacked || editingAllowed != next.can_edit || showsBlockActions != blockTools ||
            self.topTools != topTools || showingCompose != showCompose || next.block_range != nil && rangeChanged {
            self.topTools = topTools
            showingCompose = showCompose
            let rowChanged = hasComponentRow != stacked
            hasComponentRow = stacked
            editingAllowed = next.can_edit
            showsBlockActions = blockTools
            mode = nextMode; labels = next.labels; commandButtons = []; tableButton = nil; slashButton = nil
            componentBar.items = nil
            let block = button("square.stack","block-actions","block-actions",#selector(blockActions))
            blockButton = block
            if compact && phoneEditingCommands == nil {
                let commands = editingCommands(block: button("square.stack","block-actions","block-actions",#selector(blockActions)))
                phoneEditingCommands = commands
                // Have the controls laid out while reading, before the keyboard starts moving the bar.
                UIView.performWithoutAnimation {
                    updateKeyboardImage()
                    setPhoneEditingItems(commands.all)
                    if bounds.width > 0 { layoutIfNeeded() }
                }
            }
            if compact && inlineFormatMode == nil && (inlineToolsChanged || presentationChanged),let commands = phoneEditingCommands {
                setPhoneEditingItems(commands.all)
            }
            inlineFormatItems = []
            navigationItems = []
            if inlineFormatMode == nil && !compact && next.can_edit && next.block_range == nil {
                navigationItems = [button("checklist","todo","list",#selector(listCommand)),button("tablecells","table","table",#selector(tableCommand))]
                navigationItems.append(button("slash.circle","slash","slash",#selector(slashCommand)))
                navigationItems += [button("textformat.size","format-text","styles",#selector(stylesCommand)),button("plus","insert","insert",#selector(insertCommand))]
                if next.existing_link == true { navigationItems.insert(contentsOf:existingLinkActions(),at:0) }
                if blockTools { navigationItems.append(button("square.stack","block-actions","block-actions",#selector(blockActions))) }
                if topTools && typing { navigationItems.append(keyboardButton) }
            }
            let compose = showCompose ? makeComposeItem() : nil
            if let slash = next.slash_row, next.can_edit && !next.busy {
                let showSymbols = slash.scope.split(separator:":",maxSplits:2,omittingEmptySubsequences:false).last?.isEmpty == true
                let actions = slash.items.map { option in
                    let item = slashItem(option.title,key:String(option.index),scope:slash.scope,selected:option.selected && !showSymbols)
                    if showSymbols, let symbol = Self.slashSymbol(for:option.title) {
                        item.image = UIImage(systemName:symbol)
                        item.title = nil
                    }
                    return item
                }
                let back = slashItem(labels["back"] ?? "返回",key:"cancel",scope:slash.scope,selected:false)
                back.image = UIImage(systemName:"chevron.backward")
                back.title = nil
                let items = [back] + actions + [undoItem(),keyboardButton]
                setItems(nil,animated:false)
                setPhoneEditingItems(items)
                if topTools {
                    navigationItems = [navigationCandidateStrip([back] + actions),keyboardButton]
                }
                if slashChanged, let active = slash.items.first(where: \.selected),
                   let button = phoneEditingButtons.first(where:{ $0.item.accessibilityIdentifier == "fei.edit.slash."+String(active.index) })?.button {
                    phoneEditingStack.layoutIfNeeded()
                    phoneEditingScroll.scrollRectToVisible(button.convert(button.bounds,to: phoneEditingScroll),animated:false)
                }
            } else if insertScope != nil {
                let back = button("chevron.backward","back","insert-back",#selector(insertCommand))
                let table = button("tablecells","table","insert-table",#selector(insertTableHere))
                let more = button("ellipsis","insert","all-inserts",#selector(openInsertCatalogue))
                let shortcuts = [("checklist","todo","insert-checklist"),("photo","photo","insert-photo"),
                    ("paperclip","attachment","insert-file"),("link","link","insert-link"),("chevron.left.forwardslash.chevron.right","code","insert-code")]
                    .map { quickAction($0.0,$0.1,$0.2) }
                let row = [back,table] + shortcuts + [more,undoItem(),keyboardButton]
                commandButtons = row
                if topTools { navigationItems = [navigationCandidateStrip([back,table] + shortcuts),more,keyboardButton]; setItems(nil,animated:false) }
                else if compact { setItems(nil,animated:false);setPhoneEditingItems(row) }
                else { setItems(row,animated:false) }
            } else if let inlineFormatMode {
                inlineFormatItems = makeInlineFormatItems(inlineFormatMode,includeUndo: compact)
                commandButtons = inlineFormatItems
                if topTools { navigationItems = inlineFormatItems + [keyboardButton]; setItems(nil,animated: false) }
                else if compact {
                    setItems(nil,animated: false)
                    setPhoneEditingItems(inlineFormatItems)
                } else { setItems([spacer()] + inlineFormatItems + [spacer()],animated: false) }
            } else if next.can_edit && !next.busy && next.block_range == nil && (next.image_target != nil || next.context_object != nil || next.table_active) {
                var row: [UIBarButtonItem] = []
                if next.table_active {
                    row += [quickAction("rectangle.split.1x2","append-row","insert-table-row"),
                            quickAction("rectangle.split.2x1","append-column","insert-table-column"),
                            button("textformat.size","format-text","styles",#selector(stylesCommand)),
                            button("ellipsis","table-controls","table-tools",#selector(tableCommand))]
                } else if next.image_target != nil {
                    if next.image_croppable { row.append(button("crop","image-crop","image-crop",#selector(cropImage))) }
                    row.append(button("ellipsis","image-adjust","image-adjust",#selector(adjustImage)))
                } else {
                    if let target = next.context_object, target.hasPrefix("countdown:") {
                        for minutes in [5,15,30] {
                            let title = String(format: labels["timer-minutes"] ?? "%d min",minutes)
                            let item = UIBarButtonItem(title:title,primaryAction:UIAction { [weak self] _ in
                                self?.objectAction("countdown-preset","\(minutes)|"+target)
                            })
                            item.isSelected = next.object_shortcut_state?.duration_minutes == minutes
                            item.accessibilityIdentifier = "fei.edit.timer-\(minutes)"
                            row.append(item)
                        }
                    }
                    if let target = next.context_object {
                        var shortcuts: [(String,String,Bool)] = []
                        let values = next.object_shortcut_state
                        switch target.split(separator:":").first {
                        case "code":
                            shortcuts.append(("doc.on.doc","copy-code",false))
                            if let wrap = values?.code_wrap { shortcuts.append(("arrow.turn.down.left","wrap-code",wrap)) }
                            if let folded = values?.code_folded { shortcuts.append(("chevron.up.chevron.down","fold-code",folded)) }
                        case "board":
                            shortcuts.append(("arrow.up.left.and.arrow.down.right","edit-board",false))
                        default: break
                        }
                        for (icon,key,selected) in shortcuts {
                            let item = UIBarButtonItem(image:UIImage(systemName:icon),primaryAction:UIAction { [weak self] _ in
                                self?.objectAction("object-shortcut",key+"|"+target)
                            })
                            item.accessibilityIdentifier = "fei.edit."+key
                            item.isSelected = selected
                            item.accessibilityLabel = labels[key == "fold-code" && selected ? "expand-code" : key]
                            row.append(item)
                        }
                        if target.hasPrefix("board:") { row.append(button("ellipsis","block-actions","block-range-more",#selector(rangePanel))) }
                        else { row.append(button("ellipsis","object-tools","object-tools",#selector(adjustObject))) }
                    }
                }
                let properties = row.popLast()
                row.append(button("square.dashed","select-current-block","select-current-block",#selector(selectCurrent)))
                if let properties { row.append(properties) }
                row += [undoItem(),keyboardButton]
                commandButtons=row
                if topTools {navigationItems=row.filter { $0.accessibilityIdentifier != "fei.edit.undo" };setItems(nil,animated:false)}
                else if compact {setItems(nil,animated:false);setPhoneEditingItems(row)}
                else {setItems(row,animated:false)}
            } else if let range = next.block_range, nextMode == "block-range" {
                let controls = rangeItems(range,busy: next.busy,topTools: topTools)
                if topTools { navigationItems = controls; setItems(nil,animated: false) }
                else if compact { setItems(nil,animated:false); setPhoneEditingItems(controls) }
                else { setItems(controls,animated: false) }
            } else if nextMode == "preview" {
                let marks = button("highlighter","history-marks","history-marks",#selector(historyMarks))
                let restore = button("arrow.counterclockwise","history-restore","history-restore",#selector(historyRestore))
                var list = [marks,spacer()]
                commandButtons = [marks]
                if next.local_history?.can_copy == true {
                    let copy = button("doc.on.doc","history-copy","history-copy",#selector(historyCopy)); list += [copy,spacer()]; commandButtons.append(copy)
                }
                if next.local_history?.can_restore == true {
                    list.append(restore)
                    commandButtons.append(restore)
                }
                items = list
            } else if nextMode == "editing" {
                let editing = (compact ? phoneEditingCommands : nil) ?? editingCommands(block: block)
                tableButton = editing.table; slashButton = editing.slash; blockButton = editing.block
                commandButtons = editing.all
                if compact {
                    setItems(nil,animated: false)
                    if next.inline_format?.mode == .text {
                        let marks = ["bold","italic","underline","strike"].map { key in
                            let symbol = key == "strike" ? "strikethrough" : key
                            let item = UIBarButtonItem(image:UIImage(systemName:symbol),primaryAction:UIAction { [weak self] _ in
                                guard let self,let current=state,current.editor_scope == next.editor_scope,current.can_edit,!current.busy,
                                      current.inline_format?.mode == .text && !current.composing_text else { return }
                                coordinator?.send("inline-format-action",value:key,id:current.current,scope:current.editor_scope)
                            })
                            item.accessibilityIdentifier="fei.edit.quick."+key
                            item.accessibilityLabel=labels[key]
                            return item
                        }
                        let existingLink = next.existing_link == true ? existingLinkActions() : []
                        let newLink = existingLink.isEmpty ? [quickAction("link","link","insert-link")] : []
                        let actions = [editing.styles] + existingLink + marks + newLink + [editing.insert,editing.block,editing.undo,editing.keyboard]
                        commandButtons=actions
                        setPhoneEditingItems(actions)
                    } else {
                        var actions = [editing.styles,quickAction("character.cursor.ibeam","select-word","select-word"),editing.block,editing.insert,editing.undo,editing.keyboard]
                        if #available(iOS 17, *) {
                            let latin = UIImage.SymbolConfiguration(locale: Locale(identifier: "en"))
                            actions[1].image = UIImage(systemName: "character.cursor.ibeam", withConfiguration: latin)
                        }
                        actions[1].accessibilityLabel = coordinator?.localized("选择文字","Select text")
                        if let target = next.enclosing_container {
                            let key = String(target.prefix(while: { $0 != ":" }))
                            let symbols = ["columns":"rectangle.split.2x1","callout":"lightbulb","quote":"text.quote","database":"tablecells","subpages":"list.bullet.rectangle","divider":"minus"]
                            let item = UIBarButtonItem(image:UIImage(systemName:symbols[key] ?? "square.dashed"),primaryAction:UIAction { [weak self] _ in self?.objectAction("context-object",target) })
                            item.accessibilityLabel=coordinator?.localized("容器设置","Container settings")
                            item.accessibilityIdentifier="fei.edit.container"
                            actions.insert(item,at:1)
                        }
                        if next.existing_link == true { actions.insert(contentsOf:existingLinkActions(),at:0) }
                        setPhoneEditingItems(actions)
                    }
                } else {
                    let commands = [editing.styles,editing.insert,spacer(),editing.undo,editing.keyboard]
                    componentBar.items = stacked ? [spacer()] + editing.components + [spacer()] : nil
                    items = stacked ? commands : editing.components + commands
                }
                updateKeyboardImage()
            } else if topTools {
                setItems(nil,animated: false)
            } else {
                if nextMode == "read-only" {
                    items = compose.map { [$0,spacer()] }
                    if let compose { commandButtons = [compose] }
                } else if nextMode == "idle" {
                    let checklist = button("checklist","todo","quick-checklist",#selector(quickChecklist))
                    let insert = button("plus","insert","quick-insert",#selector(quickInsert))
                    var list: [UIBarButtonItem] = []
                    if let compose { list += [compose,spacer()] }
                    list += [checklist,insert]
                    if blockTools { list.append(block) }
                    list.append(spacer())
                    commandButtons = [checklist,insert]
                    if compact && next.can_edit {
                        let undo = undoItem()
                        list.append(undo); commandButtons.append(undo)
                    }
                    if next.can_edit {
                        let keyboard = button("keyboard","keyboard","mode",#selector(keyboardCommand))
                        list.append(keyboard); commandButtons.append(keyboard)
                    }
                    if let compose { commandButtons.append(compose) }
                    items = list
                } else {
                    let status = UILabel()
                    status.font = .preferredFont(forTextStyle: .subheadline)
                    status.textColor = .secondaryLabel
                    status.adjustsFontForContentSizeCategory = true
                    status.adjustsFontSizeToFitWidth = true
                    status.minimumScaleFactor = 0.65
                    status.textAlignment = .center
                    status.text = labels["not-editable"]
                    status.accessibilityIdentifier = "fei.editor.read-only"
                    let message = [spacer(),UIBarButtonItem(customView: status),spacer()]
                    if let compose {
                        let balance = UIBarButtonItem(barButtonSystemItem: .fixedSpace,target: nil,action: nil)
                        balance.width = compose.width
                        items = [compose] + message + [balance]
                        commandButtons = [compose]
                    } else { items = message }
                }
            }
            if rowChanged { onComponentRowChanged?() }
        }
        if next.block_range == nil {
            navigationItems.forEach {
                $0.isEnabled = next.can_edit && !next.busy && ($0.accessibilityIdentifier != "fei.edit.slash" || next.slash_available)
            }
        }
        tableButton?.accessibilityLabel = next.labels[next.table_active ? "table-controls" : "table"]
        commandButtons.forEach { $0.isEnabled = !next.busy && ($0.accessibilityIdentifier != "fei.edit.history-restore" || next.local_history?.can_restore == true) }
        slashButton?.isEnabled = next.slash_available && !next.busy
        for item in inlineFormatItems {
            guard let id = item.accessibilityIdentifier,let mode = Self.inlineFormatMode(for: id),
                  let key = id.split(separator: ".").last else { continue }
            item.isEnabled = !next.composing_text && !next.busy && mode == next.inline_format?.mode
            item.isSelected = next.inline_format?.active.contains(String(key)) == true
        }
        for item in commandButtons where item.accessibilityIdentifier?.hasPrefix("fei.edit.quick.") == true {
            let key=item.accessibilityIdentifier?.split(separator:".").last.map(String.init) ?? ""
            item.isSelected=next.inline_format?.active.contains(key) == true
            item.isEnabled = !next.busy && !next.composing_text
        }
        blockButton?.isEnabled = next.block_actions && next.can_edit && !next.busy &&
            (compact || typing || next.block_selected)
        if nextMode == "preview" { commandButtons.first?.tintColor = next.local_history?.marks == true ? palette.accentColor : .secondaryLabel }
        if topTools {
            updateKeyboardImage()
            for item in navigationItems {
                item.tintColor = item.isSelected ? palette.accentColor : .label
            }
        }
        if phoneEditingGlass.superview != nil {
            updatePhoneEditingStrip(visible: compact && (nextMode == "editing" || nextMode == "block-range" || insertScope != nil || inlineFormatMode != nil || next.slash_row != nil || next.can_edit && !next.busy && (next.context_object != nil || next.image_target != nil || next.table_active)))
            if inlineToolsChanged || targetChanged || scopeChanged { phoneEditingScroll.setContentOffset(.zero,animated: false) }
        }
    }
    private func rangeItems(_ range: FeiNavigationState.BlockRange,busy: Bool,topTools: Bool) -> [UIBarButtonItem] {
        let status = UILabel()
        status.font = .preferredFont(forTextStyle: .subheadline)
        status.adjustsFontForContentSizeCategory = true
        status.textColor = .secondaryLabel
        status.accessibilityIdentifier = "fei.edit.block-range-status"
        status.isAccessibilityElement = true
        switch range.count {
        case 0: status.text = labels["block-first"]
        case 1: status.text = labels["block-last"]
        default: status.text = String(format: labels["block-count"] ?? "%d blocks selected",range.count)
        }
        let up = button("arrow.up","block-move-up","block-range-up",#selector(moveRangeUp))
        let down = button("arrow.down","block-move-down","block-range-down",#selector(moveRangeDown))
        up.isEnabled = range.up && !busy
        down.isEnabled = range.down && !busy
        let done = UIBarButtonItem(title: labels["done"],style: .done,target: self,action: #selector(finishRange))
        done.accessibilityIdentifier = "fei.edit.block-range-done"
        let hint = UIBarButtonItem(customView:status)
        hint.accessibilityIdentifier = "fei.edit.block-range-status"
        let more = button("ellipsis","block-actions","block-range-more",#selector(rangePanel))
        more.isEnabled = range.count > 0 && !busy
        return [hint,up,down,more] + (topTools ? [] : [undoItem()]) + [done]
    }

    private func makeComposeItem() -> UIBarButtonItem {
        let action = UIAction(title: labels["new"] ?? "") { [weak self] _ in
            self?.coordinator?.composeFromEditor()
        }
        let item = UIBarButtonItem(systemItem: .compose,primaryAction: action)
        item.width = 44
        item.accessibilityLabel = action.title
        item.accessibilityIdentifier = "fei.new.editor"
        return item
    }

    private func installPhoneEditingStrip() {
        let glass = phoneEditingGlass
        let scroll = phoneEditingScroll
        let stack = phoneEditingStack
        if #available(iOS 26.0,*) {
            let effect = UIGlassEffect()
            effect.isInteractive = true
            glass.effect = effect
            glass.cornerConfiguration = .capsule()
            glass.contentView.tintColor = .label
        } else {
            glass.effect = UIBlurEffect(style: .systemChromeMaterial)
            glass.clipsToBounds = true
            glass.layer.cornerRadius = 24
            glass.layer.cornerCurve = .continuous
        }
        glass.isHidden = true
        scroll.contentInsetAdjustmentBehavior = .never
        scroll.delaysContentTouches = false
        scroll.isDirectionalLockEnabled = true
        scroll.delegate = self
        scroll.decelerationRate = .fast
        scroll.showsVerticalScrollIndicator = false
        scroll.accessibilityIdentifier = "fei.editor.editing-actions"
        scroll.showsHorizontalScrollIndicator = false
        stack.distribution = .fill
        for view in [scroll,stack,fixedLeading,fixedTrailing] { view.translatesAutoresizingMaskIntoConstraints = false }
        addSubview(glass)
        moveGrip.setImage(Self.gripIcon,for:.normal)
        moveGrip.tintColor = .secondaryLabel
        moveGrip.addAction(UIAction { [weak self] _ in
            guard let self else { return }
            if self.isFolded {
                self.isFolded = false
                self.saveDock()
                self.settleDock()
            } else {
                self.restoreBottomDock()
            }
        }, for: .touchUpInside)
        moveGrip.addGestureRecognizer(ToolbarPan(target: self, action: #selector(moveToolbar(_:))))
        commandClip.clipsToBounds = true
        glass.contentView.addSubview(commandClip)
        commandClip.addSubview(commandRow)
        [scroll, fixedLeading, fixedTrailing].forEach { commandRow.addSubview($0) }
        glass.contentView.addSubview(moveGrip)
        scroll.addSubview(stack)

        // Empty pinned groups must collapse instead of taking the scrolling viewport.
        for group in [fixedLeading, fixedTrailing] {
            let emptyWidth = group.widthAnchor.constraint(equalToConstant:0)
            emptyWidth.priority = .defaultLow
            emptyWidth.isActive = true
        }
        NSLayoutConstraint.activate([
            fixedLeading.leadingAnchor.constraint(equalTo: commandRow.leadingAnchor),
            fixedLeading.centerYAnchor.constraint(equalTo: commandRow.centerYAnchor),
            fixedTrailing.trailingAnchor.constraint(equalTo: commandRow.trailingAnchor, constant: -4),
            fixedTrailing.centerYAnchor.constraint(equalTo: commandRow.centerYAnchor),
            scroll.leadingAnchor.constraint(equalTo: fixedLeading.trailingAnchor),
            scroll.trailingAnchor.constraint(equalTo: fixedTrailing.leadingAnchor),
            scroll.topAnchor.constraint(equalTo: commandRow.topAnchor),
            scroll.bottomAnchor.constraint(equalTo: commandRow.bottomAnchor),
            stack.leadingAnchor.constraint(equalTo: scroll.contentLayoutGuide.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: scroll.contentLayoutGuide.trailingAnchor,constant: -6),
            stack.topAnchor.constraint(equalTo: scroll.contentLayoutGuide.topAnchor),
            stack.bottomAnchor.constraint(equalTo: scroll.contentLayoutGuide.bottomAnchor),
            stack.heightAnchor.constraint(equalTo: scroll.frameLayoutGuide.heightAnchor)
        ])
    }
    private func saveDock() {
        let defaults = UserDefaults.standard
        if let p = preferredCenter { defaults.set([Double(p.x),Double(p.y)],forKey:"editor.toolbar.center") }
        else { defaults.removeObject(forKey:"editor.toolbar.center") }
        defaults.set(dockEdge,forKey:"editor.toolbar.side")
        defaults.set(isFolded,forKey:"editor.toolbar.folded")
    }
    private func restoreBottomDock() {
        preferredCenter = nil; dockEdge = nil; isFolded = false
        saveDock(); settleDock()
    }

    private func settleDock(velocity: CGPoint = .zero) {
        dockAnimator?.stopAnimation(false)
        dockAnimator?.finishAnimation(at: .current)
        dockAnimator = nil
        guard !UIAccessibility.isReduceMotionEnabled, window != nil,
              let geometry = dockGeometry() else {
            UIView.performWithoutAnimation { placeFloatingBar() }
            return
        }
        let delta = CGVector(dx: geometry.frame.midX - phoneEditingGlass.frame.midX,
                             dy: geometry.offsetY - (superview?.transform.ty ?? 0))
        func normalized(_ speed: CGFloat, _ distance: CGFloat) -> CGFloat {
            guard abs(distance) > 1 else { return 0 }
            return min(4, max(-4, speed / distance))
        }
        let initial = CGVector(dx: normalized(velocity.x, delta.dx), dy: normalized(velocity.y, delta.dy))
        let timing = UISpringTimingParameters(mass: 1, stiffness: 460, damping: 2 * sqrt(460),
                                              initialVelocity: initial)
        let animator = UIViewPropertyAnimator(duration: 0, timingParameters: timing)
        animator.addAnimations { self.placeFloatingBar() }
        animator.addCompletion { [weak self, weak animator] _ in
            if self?.dockAnimator === animator { self?.dockAnimator = nil }
        }
        dockAnimator = animator
        animator.startAnimation()
    }

    @objc private func moveToolbar(_ gesture: ToolbarPan) {
        guard let area = superview?.superview else { return }
        let frame = area.safeAreaLayoutGuide.layoutFrame
        guard frame.width > 0,frame.height > 0 else { return }
        switch gesture.state {
        case .began:
            if let animator = dockAnimator {
                animator.stopAnimation(false)
                animator.finishAnimation(at: .current)
                interruptedWidth = phoneEditingGlass.bounds.width
            }
            dragOrigin = phoneEditingGlass.convert(CGPoint(x: phoneEditingGlass.bounds.midX,
                                                          y: phoneEditingGlass.bounds.midY), to: area)
            dragCenter = dragOrigin
        case .changed, .ended:
            guard let origin = dragOrigin else { return }
            let delta = gesture.movement(in: area)
            let p = CGPoint(x:origin.x+delta.x,y:origin.y+delta.y)
            dragCenter = p
            if gesture.state == .ended {
                preferredCenter = CGPoint(x:min(1,max(0,(p.x-frame.minX)/frame.width)),y:min(1,max(0,(p.y-frame.minY)/frame.height)))
                // The grip is on the leading side. Magnetize the moving bar's edge
                // before clamping its center, and only on an outward drag.
                let halfWidth = phoneEditingGlass.bounds.width / 2
                if isFolded {
                    dockEdge = p.x < frame.midX ? "left" : "right"
                } else if delta.x >= 16 && p.x + halfWidth >= frame.maxX - 18 {
                    dockEdge = "right"
                } else if delta.x <= -16 && p.x - halfWidth <= frame.minX + 18 {
                    dockEdge = "left"
                } else {
                    dockEdge = nil
                }
                isFolded = dockEdge != nil
                dragOrigin = nil
                dragCenter = nil
                interruptedWidth = nil
                saveDock()
                settleDock(velocity: gesture.velocity(in: area))
                return
            }
        case .cancelled, .failed:
            interruptedWidth = nil
            dragOrigin = nil
            dragCenter = nil
            settleDock()
            return
        default: break
        }
        placeFloatingBar()
    }
    private func dockGeometry() -> (frame: CGRect, offsetY: CGFloat, expandedWidth: CGFloat)? {
        guard let container = superview, let area = container.superview, bounds.width > 0 else { return nil }
        let safe = area.safeAreaLayoutGuide.layoutFrame
        let column = convert(bounds, to: area).intersection(CGRect(x: safe.minX, y: -100000,
                                                                   width: safe.width, height: 200000))
        let margin: CGFloat = bounds.width >= 414 ? 20 : 12
        let expanded = min(naturalStripWidth, column.width - 2 * margin)
        guard expanded > foldedSize else { return nil }
        let width = interruptedWidth ?? (isFolded ? foldedSize : expanded)
        let progress = max(0, min(1, (width - foldedSize) / (expanded - foldedSize)))
        let height = foldedSize + progress * (48 - foldedSize)
        let half = width / 2
        let preferred = preferredCenter.map { CGPoint(x: safe.minX + $0.x * safe.width,
                                                       y: safe.minY + $0.y * safe.height) }
        let position = dragCenter ?? preferred
        let baseY = convert(CGPoint(x: bounds.midX, y: bounds.midY), to: area).y - container.transform.ty
        let keyboard = area.keyboardLayoutGuide.layoutFrame
        let top = safe.minY + 26
        let bottom = max(top, min(safe.maxY, keyboard.isEmpty ? safe.maxY : keyboard.minY) - 26)
        let y = position.map { min(bottom, max(top, $0.y)) } ?? baseY
        let left = column.minX + half + 4
        let right = max(left, column.maxX - half - 4)
        var x = position?.x ?? (column.width < 520 ? column.midX : column.maxX - half - margin)
        if dragCenter == nil, let dockEdge { x = dockEdge == "left" ? left : right }
        x = min(right, max(left, x))
        let localX = convert(CGPoint(x: x, y: y), from: area).x
        return (CGRect(x: localX - half, y: bounds.midY - height / 2, width: width, height: height),
                y - baseY, expanded)
    }

    func placeFloatingBar() {
        guard let container = superview else { return }
        guard !phoneEditingGlass.isHidden, !container.isHidden, state?.kind == "note" else {
            container.transform = .identity
            return
        }
        guard let geometry = dockGeometry() else { return }
        let frame = geometry.frame
        container.transform = CGAffineTransform(translationX: 0, y: geometry.offsetY)
        phoneEditingGlass.frame = frame
        if #unavailable(iOS 26.0) { phoneEditingGlass.layer.cornerRadius = frame.height / 2 }
        // One capsule reveals or clips a full-size command row. Its handle and
        // its material stay in the view hierarchy throughout the gesture.
        let inset = isFolded ? foldedSize : commandInset
        commandClip.frame = CGRect(x: inset, y: (frame.height - 48) / 2,
                                   width: max(0, frame.width - inset), height: 48)
        commandRow.frame = CGRect(x: 0, y: 0, width: geometry.expandedWidth - commandInset, height: 48)
        commandClip.accessibilityElementsHidden = isFolded
        commandClip.isUserInteractionEnabled = !isFolded
        let gripCenter = isFolded ? foldedSize / 2 : 14
        let width = isFolded ? 44 : gripWidth
        moveGrip.frame = CGRect(x: gripCenter - width / 2, y: frame.height / 2 - 22, width: width, height: 44)
        moveGrip.accessibilityIdentifier = isFolded ? "fei.edit.expand-toolbar" : "fei.edit.move-toolbar"
        moveGrip.accessibilityLabel = isFolded ? coordinator?.localized("展开工具栏", "Expand toolbar")
                                               : coordinator?.localized("移动工具栏", "Move toolbar")
        moveGrip.accessibilityHint = isFolded ? coordinator?.localized("轻点展开，拖动可移动或换边", "Tap to expand, drag to reposition or switch sides")
                                              : coordinator?.localized("拖动以移动，轻点恢复底部跟随", "Drag to move, tap to dock above the keyboard")
    }

    private func isGripTouch(_ point: CGPoint, from view: UIView) -> Bool {
        // Test the on-screen handle even when the spring is still settling.
        let source = view.layer.presentation() ?? view.layer
        let grip = moveGrip.layer.presentation() ?? moveGrip.layer
        let hit = grip.bounds.inset(by: UIEdgeInsets(top: 0, left: -max(0, 44 - grip.bounds.width), bottom: 0, right: 0))
        return hit.contains(grip.convert(point, from: source))
    }

    override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
        if !isHidden, !phoneEditingGlass.isHidden, isGripTouch(point, from: self) { return moveGrip }
        return super.hitTest(point, with: event)
    }

    func acceptsDockTouch(_ point: CGPoint, from container: UIView) -> Bool {
        if phoneEditingGlass.isHidden || isGripTouch(point, from: container) { return true }
        return phoneEditingGlass.bounds.contains(phoneEditingGlass.convert(point, from: container))
    }
    private let overflowMask = CAGradientLayer()
    private func updateScrollCue() {
        let scroll = phoneEditingScroll
        let overflow = scroll.contentSize.width-scroll.bounds.width
        guard overflow > 2,scroll.bounds.width > 0 else { scroll.layer.mask = nil; return }
        let transparent = UIColor.clear.cgColor, opaque = UIColor.black.cgColor
        CATransaction.begin(); CATransaction.setDisableActions(true)
        overflowMask.frame = scroll.bounds
        overflowMask.startPoint = CGPoint(x:0,y:0.5); overflowMask.endPoint = CGPoint(x:1,y:0.5)
        let ratio = min(0.12,12/scroll.bounds.width)
        overflowMask.locations = [0,NSNumber(value:Double(ratio)),NSNumber(value:Double(1-ratio)),1]
        overflowMask.colors = [scroll.contentOffset.x > 1 ? transparent : opaque,opaque,opaque,scroll.contentOffset.x < overflow-1 ? transparent : opaque]
        scroll.layer.mask = overflowMask
        CATransaction.commit()
    }
    func scrollViewDidScroll(_ scrollView:UIScrollView) {
        if scrollView === phoneEditingScroll { updateScrollCue() }
    }
    func scrollViewWillEndDragging(_ scrollView: UIScrollView, withVelocity velocity: CGPoint,
                                   targetContentOffset: UnsafeMutablePointer<CGPoint>) {
        guard scrollView === phoneEditingScroll else { return }
        let last = max(0,scrollView.contentSize.width - scrollView.bounds.width)
        let desired = min(last,max(0,targetContentOffset.pointee.x))
        let stops = phoneEditingStack.arrangedSubviews.map { min(last,max(0,$0.frame.minX)) } + [last]
        targetContentOffset.pointee.x = stops.min { abs($0-desired) < abs($1-desired) } ?? 0
    }

    private func updatePhoneEditingStrip(visible: Bool) {
        guard phoneEditingGlass.isHidden == visible else {
            if visible { refreshPhoneEditingItems() }
            return
        }
        // The keyboard guide animates the toolbar itself. Commit local geometry without
        // interpolating the glass, scroll offset or button layout inside that animation.
        UIView.performWithoutAnimation {
            if visible {
                refreshPhoneEditingItems()
                if bounds.width > 0 { layoutIfNeeded() }
                phoneEditingScroll.setContentOffset(.zero,animated: false)
            }
            phoneEditingGlass.isHidden = !visible
            placeFloatingBar()
        }
    }
    private func setPhoneEditingItems(_ items: [UIBarButtonItem]) {
        phoneEditingScroll.setContentOffset(.zero,animated:false)
        [phoneEditingStack,fixedLeading,fixedTrailing].forEach { $0.arrangedSubviews.forEach { $0.removeFromSuperview() } }
        let fixedIDs = ["fei.edit.full-format","fei.edit.all-inserts","fei.edit.table-tools","fei.edit.object-tools","fei.edit.image-adjust",
                        "fei.edit.block-range-more","fei.edit.undo","fei.edit.keyboard","fei.edit.block-range-done"]
        let scrolling = items.filter { !fixedIDs.contains($0.accessibilityIdentifier ?? "") }
        let leadingID: String?
        if inlineFormatMode != nil { leadingID = "fei.edit.styles" }
        else if insertScope != nil { leadingID = "fei.edit.insert-back" }
        else if state?.slash_row != nil { leadingID = "fei.edit.slash.cancel" }
        else { leadingID = nil }
        let fixed = fixedIDs.compactMap { key in items.first { $0.accessibilityIdentifier == key } }
        phoneEditingButtons = (scrolling + fixed).map { item in
            let control = EditingButton(frame:.zero)
            control.setTitleColor(.label,for:.normal)
            control.setTitleColor(.tertiaryLabel,for:.disabled)
            control.tintAdjustmentMode = .automatic
            control.accessibilityIdentifier = item.accessibilityIdentifier
            control.menu = item.menu
            control.setImage(item.image,for: .normal)
            if let title = item.title {
                control.setTitle(title,for: .normal)
                control.titleLabel?.font = .preferredFont(forTextStyle: .body)
                control.titleLabel?.adjustsFontForContentSizeCategory = true
                control.titleLabel?.adjustsFontSizeToFitWidth = true
            }
            if let action = item.primaryAction { control.addAction(action,for: .primaryActionTriggered) }
            else if let action = item.action { control.addTarget(item.target,action: action,for: .primaryActionTriggered) }
            let id = item.accessibilityIdentifier
            if let label = item.customView as? UILabel {
                control.setTitle(label.text,for:.normal)
                control.titleLabel?.font = .preferredFont(forTextStyle:.footnote)
                control.isUserInteractionEnabled = false
                item.accessibilityLabel = label.text
            }
            let slot = id != nil && id == leadingID ? fixedLeading : fixedIDs.contains(id ?? "") ? fixedTrailing : phoneEditingStack
            slot.addArrangedSubview(control)
            control.setContentCompressionResistancePriority(.required,for:.horizontal)
            if slot === phoneEditingStack {
                control.widthAnchor.constraint(equalToConstant: max(44, ceil(control.intrinsicContentSize.width) + 12)).isActive = true
            } else {
                NSLayoutConstraint.activate([control.widthAnchor.constraint(equalToConstant:44),control.heightAnchor.constraint(equalToConstant:44)])
            }
            return (item,control)
        }
        updatePhoneEditingSize()
    }
    private func updatePhoneEditingSize() {
        guard !phoneEditingButtons.isEmpty else { return }
        let metrics = UIFontMetrics(forTextStyle: .body)

        let pointSize = min(28,max(21,metrics.scaledValue(for: 21,compatibleWith: traitCollection)))
        let scrollingButtons = phoneEditingButtons.filter { $0.button.superview === phoneEditingStack }
        // Leading grip, trailing scroll inset and trailing glass margin.
        // Only long rows hit the available editor-column width and scroll.
        let natural = scrollingButtons.reduce(commandInset + 6 + 4) { $0 + max(44,ceil($1.button.intrinsicContentSize.width) + 12) }
        naturalStripWidth = natural + CGFloat(phoneEditingButtons.count-scrollingButtons.count)*44
        setNeedsLayout()
        let symbols = UIImage.SymbolConfiguration(pointSize: pointSize,weight: .regular)
        if phoneFormatIcon?.pointSize != pointSize {
            phoneFormatIcon = (pointSize, Self.formatIcon(scale: pointSize / 21))
        }
        phoneEditingButtons.forEach { $0.button.setPreferredSymbolConfiguration(symbols,forImageIn: .normal) }
        refreshPhoneEditingItems()
    }
    private func refreshPhoneEditingItems() {
        for (item,control) in phoneEditingButtons {
            control.accessibilityLabel = item.accessibilityLabel
            control.isEnabled = item.isEnabled
            control.tintColor = item.isEnabled ? (item.isSelected ? (state?.theme ?? .system).accentColor : .label) : .tertiaryLabel
            control.setTitleColor(control.tintColor,for:.normal)
            let parts = (item.accessibilityIdentifier ?? "").split(separator:".")
            let mark = parts.count >= 4 && ["quick","text-style"].contains(String(parts[2])) ? String(parts[3]) : nil
            let mixed = mark.map { state?.inline_format?.mixed?.contains($0) == true } == true
            control.accessibilityValue = mixed ? coordinator?.localized("混合","Mixed") : nil
            (control as? EditingButton)?.updatePlate(item.isSelected ? control.tintColor.withAlphaComponent(0.14) : mixed ? .secondarySystemFill : nil)
            if item.isSelected { control.accessibilityTraits.insert(.selected) }
            else { control.accessibilityTraits.remove(.selected) }
            let image = item.accessibilityIdentifier == "fei.edit.styles" && inlineFormatMode == nil ? phoneFormatIcon?.image ?? item.image : item.image
            if control.image(for: .normal) != image { control.setImage(image,for: .normal) }
        }
    }
    func refreshContentSize() {
        if let state { update(state,coordinator: coordinator,typing: typing,presentation: presentation) }
        updatePhoneEditingSize()
    }
    func updateKeyboardVisibility() {
        guard let parent = superview?.superview else { return }
        let guide = parent.keyboardLayoutGuide.layoutFrame
        let visible = guide.intersects(parent.bounds) && guide.minY < parent.safeAreaLayoutGuide.layoutFrame.maxY-1
        if keyboardVisible != visible { keyboardVisible = visible; updateKeyboardImage() }
    }
    private func updateKeyboardImage() {
        keyboardButton.image = UIImage(systemName: keyboardVisible ? "keyboard.chevron.compact.down" : "keyboard")
        keyboardButton.accessibilityLabel = labels[keyboardVisible ? "hide-keyboard" : "keyboard"]
        if !phoneEditingGlass.isHidden { refreshPhoneEditingItems() }
    }
    private func send(_ command:String) {
        guard let state,state.kind == "note",!state.busy else { return }
        coordinator?.send("toolbar-command",value: command,id: state.current,scope: state.editor_scope)
    }
    @objc private func historyMarks() { if let h = state?.local_history { coordinator?.sendHistory("marks",history: h) } }
    @objc private func historyCopy() { if let h = state?.local_history { coordinator?.sendHistory("copy",name: h.selected,history: h) } }
    @objc private func historyRestore() { if let h = state?.local_history,h.can_restore { coordinator?.confirmHistory("restore",history: h) } }
    private func slashItem(_ title:String,key:String,scope:String,selected:Bool) -> UIBarButtonItem {
        let item = UIBarButtonItem(title:title,primaryAction:UIAction { [weak self] _ in
            guard let self,let state,state.slash_row?.scope == scope,!state.composing_text else { return }
            coordinator?.send("mobile-choose-slash",value:key+"|"+scope,id:state.current,scope:state.editor_scope)
        })
        item.accessibilityIdentifier="fei.edit.slash."+key
        item.accessibilityLabel=title
        item.isSelected=selected
        return item
    }
    static func slashSymbol(for title: String) -> String? {
        // The engine supplies the ranked, localized candidates and their action indices.
        // Recognizable commands can use a symbol before a query; matches keep their full name.
        switch title.lowercased() {
        case "表格","table": return "tablecells"
        case "任务","任务列表","待办列表","to-do","to-do list","task","checklist": return "checklist"
        case "图片","照片","image","photo": return "photo"
        case "链接","link": return "link"
        case "附件","文件","视频或文件","attachment","file","video or file": return "paperclip"
        case "代码块","code block": return "chevron.left.forwardslash.chevron.right"
        case "倒计时","countdown": return "timer"
        case "引用","quote": return "text.quote"
        case "分隔线","divider": return "minus"
        case "画板","board","whiteboard": return "scribble"
        case "公式","equation": return "function"
        case "高亮块","callout": return "lightbulb"
        case "分栏","columns": return "rectangle.split.2x1"
        case "日期提醒","日期","reminder": return "calendar"
        case "按钮","button": return "rectangle.and.hand.point.up.left"
        case "正文","文本","text": return "paragraphsign"
        case "无序列表","bulleted list","bullet list": return "list.bullet"
        case "有序列表","numbered list": return "list.number"
        default: return nil
        }
    }

    private func existingLinkActions() -> [UIBarButtonItem] {
        [quickAction("link","edit-link","edit-link"),quickAction("arrow.up.right","open-linked-page","open-linked-page")]
    }
    private func quickAction(_ symbol:String,_ label:String,_ key:String) -> UIBarButtonItem {
        let scope = state?.editor_scope
        let item = UIBarButtonItem(image:UIImage(systemName:symbol),primaryAction:UIAction { [weak self] _ in
            guard let self,let state,state.can_edit,!state.busy,state.editor_scope == scope,!state.composing_text else { return }
            insertScope = nil
            mode = nil
            send(key)
        })
        item.accessibilityIdentifier = "fei.edit."+key
        item.accessibilityLabel = labels[label] ?? (label == "link" ? (labels["undo"] == "撤销" ? "添加链接" : "Add link") : label)
        return item
    }
    private func navigationCandidateStrip(_ items:[UIBarButtonItem]) -> UIBarButtonItem {
        let scroll = UIScrollView()
        scroll.showsHorizontalScrollIndicator = false
        let stack = UIStackView()
        stack.translatesAutoresizingMaskIntoConstraints = false
        scroll.addSubview(stack)
        for item in items {
            let control = EditingButton(frame:.zero)
            control.tintColor = item.isSelected ? (state?.theme ?? .system).accentColor : .label
            control.setTitleColor(control.tintColor,for:.normal)
            control.updatePlate(item.isSelected ? control.tintColor.withAlphaComponent(0.13) : nil)
            control.setTitle(item.title,for:.normal)
            control.setImage(item.image,for:.normal)
            control.accessibilityLabel = item.accessibilityLabel
            control.accessibilityIdentifier = item.accessibilityIdentifier
            if let action = item.primaryAction { control.addAction(action,for:.primaryActionTriggered) }
            else if let action = item.action { control.addTarget(item.target,action:action,for:.primaryActionTriggered) }
            if item.isSelected { control.accessibilityTraits.insert(.selected) }
            stack.addArrangedSubview(control)
            control.widthAnchor.constraint(greaterThanOrEqualToConstant:max(44,control.intrinsicContentSize.width+10)).isActive=true
        }
        let contentWidth = stack.arrangedSubviews.reduce(CGFloat.zero) { $0 + max(44, $1.intrinsicContentSize.width + 10) }
        let editorWidth = superview?.bounds.width ?? bounds.width
        let availableWidth = max(140, editorWidth * 0.4)
        NSLayoutConstraint.activate([scroll.widthAnchor.constraint(equalToConstant:min(contentWidth,availableWidth)),scroll.heightAnchor.constraint(equalToConstant:44),
            stack.leadingAnchor.constraint(equalTo:scroll.contentLayoutGuide.leadingAnchor),stack.trailingAnchor.constraint(equalTo:scroll.contentLayoutGuide.trailingAnchor),
            stack.topAnchor.constraint(equalTo:scroll.contentLayoutGuide.topAnchor),stack.bottomAnchor.constraint(equalTo:scroll.contentLayoutGuide.bottomAnchor),
            stack.heightAnchor.constraint(equalTo:scroll.frameLayoutGuide.heightAnchor)])
        let item = UIBarButtonItem(customView:scroll)
        item.accessibilityIdentifier = "fei.edit.nav-candidates."+items.map { $0.accessibilityIdentifier ?? "" }.joined(separator:"-")
        return item
    }
    @objc private func rangePanel() { send("block-actions") }
    @objc private func slashCommand() { send("slash") }
    @objc private func listCommand() { send("todo") }
    @objc private func tableCommand() { send(state?.table_active == true ? "table-tools" : "table") }
    @objc private func quickChecklist() { send("quick-checklist") }
    @objc private func quickInsert() { insertCommand() }
    private func setInlineFormatScope(_ scope: String?) {
        guard let state else { return }
        inlineFormatScope = scope
        update(state,coordinator: coordinator,typing: typing,presentation: presentation)
        coordinator?.refreshInputControls()
    }
    func resumeFormatShortcuts() {
        guard let state,state.can_edit,state.inline_format != nil else { return }
        setInlineFormatScope(state.editor_scope)
    }
    @objc private func stylesCommand() {
        guard let state,state.kind == "note",state.can_edit,!state.busy else { return }
        if inlineFormatMode != nil { setInlineFormatScope(nil); return }
        guard coordinator?.editorHasMarkedText != true else { return }
        if state.inline_format != nil {
            FeiTextActions.shared.dismiss()
            setInlineFormatScope(state.editor_scope)
        } else { send("styles") }
    }
    @objc private func inlineFormatCommand(_ sender: Any) {
        let item = (sender as? UIBarButtonItem) ?? phoneEditingButtons.first { $0.button === (sender as? UIButton) }?.item
        guard let state,state.can_edit,!state.busy,inlineFormatScope == state.editor_scope,
              let id = item?.accessibilityIdentifier,let key = id.split(separator: ".").last else { return }
        coordinator?.send("inline-format-action",value: String(key),id: state.current,scope: state.editor_scope)
    }
    @objc private func fullFormatCommand() {
        guard coordinator?.editorHasMarkedText != true else { return }
        send("styles")
    }
    @objc private func selectCurrent() { send("select-current-block") }
    @objc private func cropImage() { objectAction("image-crop",state?.image_target) }
    @objc private func adjustImage() { objectAction("image-menu",state?.image_target) }
    @objc private func adjustObject() { objectAction("context-object",state?.context_object) }
    private func objectAction(_ action:String,_ value:String?) {
        guard let state,let value,state.can_edit,!state.busy else{return}
        coordinator?.send(action,value:value,id:state.current,scope:state.editor_scope)
    }
    @objc private func blockActions() { send("select-current-block") }
    @objc private func moveRangeUp() { send("block-range-up") }
    @objc private func moveRangeDown() { send("block-range-down") }
    @objc private func finishRange() { send("finish-block-range") }
    @objc private func insertCommand() {
        guard let state, state.can_edit, !state.busy, coordinator?.editorHasMarkedText != true else { return }
        insertScope = insertScope == nil ? state.editor_scope : nil
        mode = nil
        setInlineFormatScope(nil)
    }
    @objc private func insertTableHere() {
        guard let state,state.can_edit,!state.busy,insertScope == state.editor_scope else { return }
        insertScope = nil;mode = nil
        send("table")
        setInlineFormatScope(nil)
    }
    @objc private func openInsertCatalogue() {
        send("insert")
    }
    @objc private func keyboardCommand() {
        updateKeyboardVisibility()
        send(keyboardVisible ? "done" : "keyboard")
    }
}
