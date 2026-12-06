import UIKit
import SwiftUI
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

    static let preferredHeight: CGFloat = 52
    private weak var coordinator: FeiNavigationCoordinator?
    private var state: FeiNavigationState?
    private var mode: String?
    private var topTools = false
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
    private let dockPosition = DockPosition(preferenceKey: "fei.editor.commandDock.position")
    private var dockHost: UIHostingController<ApprovedQuickBar>?
    private var dockItems: [UIBarButtonItem] = []
    private let symbols = NSMapTable<UIBarButtonItem, NSString>.weakToStrongObjects()
    private var phoneEditingCommands: EditingCommands?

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
        symbols.setObject(symbol as NSString, forKey:item)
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
        if let state,needsComponentRow(state) != hasComponentRow { update(state,coordinator: coordinator,typing: typing,presentation: presentation) }
    }
    func update(_ next: FeiNavigationState,coordinator: FeiNavigationCoordinator?,typing: Bool,presentation: FeiEditorToolsPresentation) {
        let slashChanged = state?.slash_row != next.slash_row
        let scopeChanged = state?.editor_scope != next.editor_scope || state?.busy != next.busy
        let selectedTextChanged = state?.inline_format?.mode != next.inline_format?.mode
        let targetChanged = state?.callout_emoji != next.callout_emoji || state?.enclosing_container != next.enclosing_container || state?.existing_link != next.existing_link || state?.image_target != next.image_target || state?.image_croppable != next.image_croppable || state?.context_object != next.context_object || state?.object_shortcut_state != next.object_shortcut_state || state?.table_active != next.table_active
        let rangeChanged = state?.block_range != next.block_range || state?.busy != next.busy
        state = next; self.coordinator = coordinator
        self.typing = typing
        let presentationChanged = self.presentation != presentation
        self.presentation = presentation
        if targetChanged || inlineFormatScope != next.editor_scope || next.kind != "note" || !next.can_edit || next.block_range != nil || next.find_active || next.board_open || next.conflict_review || next.inline_format == nil && !next.composing_text {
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
        if scopeChanged || slashChanged || selectedTextChanged || targetChanged || inlineToolsChanged || presentationChanged || mode != nextMode || labelsChanged || hasComponentRow != stacked || editingAllowed != next.can_edit || showsBlockActions != blockTools ||
            self.topTools != topTools || next.block_range != nil && rangeChanged {
            self.topTools = topTools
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
                if nextMode == "idle" { navigationItems += [objectIndexButton(),findButton()] }
                if blockTools { navigationItems.append(button("square.stack","block-actions","block-actions",#selector(blockActions))) }
                if topTools && typing { navigationItems.append(keyboardButton) }
            }
            if let slash = next.slash_row, next.can_edit && !next.busy {
                let showSymbols = slash.scope.split(separator:":",maxSplits:2,omittingEmptySubsequences:false).last?.isEmpty == true
                let actions = slash.items.map { option in
                    let item = slashItem(option.title,key:String(option.index),scope:slash.scope,selected:option.selected && !showSymbols)
                    if showSymbols, let symbol = Self.slashSymbol(for:option.title) {
                        symbols.setObject(symbol as NSString,forKey:item)
                        item.image = UIImage(systemName:symbol)
                        item.title = nil
                    }
                    return item
                }
                let back = slashItem(labels["back"] ?? "返回",key:"cancel",scope:slash.scope,selected:false)
                symbols.setObject("chevron.backward",forKey:back)
                back.image = UIImage(systemName:"chevron.backward")
                back.title = nil
                let items = [back] + actions + [undoItem(),keyboardButton]
                setItems(nil,animated:false)
                setPhoneEditingItems(items)
                if topTools {
                    navigationItems = [navigationCandidateStrip([back] + actions),keyboardButton]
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
                            shortcuts.append(("curlybraces","code-language",false))
                            if let source = values?.code_source {
                                shortcuts.append((source ? "flowchart" : "chevron.left.forwardslash.chevron.right","code-view",false))
                            }
                            shortcuts.append(("doc.on.doc","copy-code",false))
                            if let wrap = values?.code_wrap { shortcuts.append(("arrow.turn.down.left","wrap-code",wrap)) }
                        case "board":
                            shortcuts.append(("arrow.up.left.and.arrow.down.right","edit-board",false))
                        default: break
                        }
                        for (icon,key,selected) in shortcuts {
                            let item = UIBarButtonItem(image:UIImage(systemName:icon),primaryAction:UIAction { [weak self] _ in
                                self?.objectAction("object-shortcut",key+"|"+target)
                            })
                            symbols.setObject(icon as NSString, forKey:item)
                            item.accessibilityIdentifier = "fei.edit."+key
                            item.isSelected = selected
                            item.accessibilityLabel = labels[key == "code-view" ? (values?.code_source == true ? "show-diagram":"show-source") : key]
                            row.append(item)
                        }
                        if target.hasPrefix("board:") {
                            let more = UIBarButtonItem(image: UIImage(systemName:"ellipsis"), primaryAction: UIAction { [weak self] _ in
                                self?.objectAction("object-shortcut","block-actions|"+target)
                            })
                            symbols.setObject("ellipsis",forKey:more)
                            more.accessibilityLabel = labels["block-actions"]
                            more.accessibilityIdentifier = "fei.edit.block-range-more"
                            row.append(more)
                        }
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
                            symbols.setObject(symbol as NSString, forKey:item)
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
                            let symbols = ["columns":"rectangle.split.2x1","callout":"ellipsis","quote":"text.quote","database":"tablecells","subpages":"list.bullet.rectangle","divider":"minus"]
                            let item = UIBarButtonItem(image:UIImage(systemName:symbols[key] ?? "square.dashed"),primaryAction:UIAction { [weak self] _ in self?.objectAction("context-object",target) })
                            item.accessibilityLabel=coordinator?.localized("容器设置","Container settings")
                            self.symbols.setObject((symbols[key] ?? "square.dashed") as NSString,forKey:item)
                            item.accessibilityIdentifier="fei.edit.container"
                            if key == "callout", let glyph = next.callout_emoji {
                                let emoji = UIBarButtonItem(title:glyph,primaryAction:UIAction { [weak self] _ in
                                    self?.objectAction("object-shortcut","callout-emoji|"+target)
                                })
                                emoji.accessibilityIdentifier = "fei.edit.callout-emoji"
                                emoji.accessibilityLabel = coordinator?.localized("更换表情","Change emoji")
                                actions.insert(emoji,at:1)
                                actions.append(item)
                            } else { actions.insert(item,at:1) }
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
                if nextMode == "read-only" || nextMode == "locked" && next.current != nil && !next.busy && !next.conflict_review {
                    let browsing = [objectIndexButton(),findButton()]
                    commandButtons = browsing
                    if compact { setItems(nil,animated:false); setPhoneEditingItems(browsing) }
                    else { items = browsing }
                } else if nextMode == "idle" {
                    let checklist = button("checklist","todo","quick-checklist",#selector(quickChecklist))
                    let insert = button("plus","insert","insert",#selector(insertCommand))
                    let commands = [checklist,insert,objectIndexButton(),findButton(),undoItem(),keyboardButton]
                    commandButtons = commands
                    if compact {
                        setItems(nil,animated:false)
                        setPhoneEditingItems(commands)
                    } else { items = commands }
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
                    items = message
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
        if dockHost != nil {
            updatePhoneEditingStrip(visible: compact && next.callout_emoji_picker_open != true && (nextMode == "read-only" || nextMode == "locked" && next.current != nil && !next.busy && !next.conflict_review || nextMode == "editing" || nextMode == "idle" || nextMode == "block-range" || insertScope != nil || inlineFormatMode != nil || next.slash_row != nil || next.can_edit && !next.busy && (next.context_object != nil || next.image_target != nil || next.table_active)))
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

    private func setPhoneEditingItems(_ items: [UIBarButtonItem]) {
        dockItems = items
        refreshDock()
    }

    private func refreshDock() {
        let fixed = ["full-format","all-inserts","table-tools","object-tools","image-adjust","block-range-more","undo","keyboard","block-range-done"]
        let leading = inlineFormatMode != nil ? "styles" : insertScope != nil ? "insert-back" : state?.slash_row != nil ? "slash.cancel" : nil
        var row: (leading:[QuickCommand], middle:[QuickCommand], trailing:[QuickCommand]) = ([],[],[])
        for item in dockItems {
            guard let id=item.accessibilityIdentifier else { continue }
            let key=String(id.dropFirst("fei.edit.".count))
            var symbol=symbols.object(forKey:item) as String?
            if key == "undo" { symbol="arrow.uturn.backward" }
            if key == "keyboard" { symbol=keyboardVisible ? "keyboard.chevron.compact.down":"keyboard" }
            let aa=key=="styles" && inlineFormatMode==nil
            if aa { symbol=nil }
            let status=(item.customView as? UILabel)?.text
            let title=aa ? "Aa" : item.title ?? status ?? item.accessibilityLabel ?? key
            let markKey=key.split(separator:".").last.map(String.init) ?? key
            let toggle=key.hasPrefix("paragraph.") || key.hasPrefix("text-style.") || key.hasPrefix("quick.") || key.hasPrefix("timer-") || ["wrap-code","fold-code"].contains(key)
            let command=QuickCommand(id,title,symbol,enabled:item.isEnabled && status == nil && (key != "undo" || state?.can_undo == true),
                selected:toggle ? item.isSelected:nil,mixed:toggle && state?.inline_format?.mixed?.contains(markKey)==true,
                redo:key=="undo" ? { [weak self] in self?.send("redo") }:nil) {
                guard item.isEnabled else { return }
                if let action=item.primaryAction {
                    let control=UIControl()
                    control.addAction(action,for:.primaryActionTriggered)
                    control.sendActions(for:.primaryActionTriggered)
                } else if let selector=item.action {
                    UIApplication.shared.sendAction(selector,to:item.target,from:item,for:nil)
                }
            }
            if key==leading {row.leading.append(command)}
            else if fixed.contains(key) {row.trailing.append(command)}
            else {row.middle.append(command)}
        }
        let content=ApprovedQuickBar(row:row,dockPosition:dockPosition,libraryAccent:Color(uiColor:(state?.theme ?? .system).accentColor))
        if let dockHost { dockHost.rootView=content }
        else {
            let host=UIHostingController(rootView:content)
            host.safeAreaRegions=[]
            host.view.backgroundColor = .clear
            host.view.isHidden=true
            addSubview(host.view)
            dockHost=host
        }
        placeFloatingBar()
    }

    var showsCommandDock: Bool { dockHost?.view.isHidden == false }

    func placeFloatingBar() {
        guard let host=dockHost,let area=superview?.superview, bounds.width>0 else {return}
        let top=convert(area.safeAreaLayoutGuide.layoutFrame,from:area).minY
        host.view.frame=CGRect(x:0,y:top,width:bounds.width,height:max(52,bounds.maxY-top))
        bringSubviewToFront(host.view)
    }

    private func updatePhoneEditingStrip(visible:Bool) {
        dockHost?.view.isHidden = !visible
        if visible {refreshDock()}
    }

    override func hitTest(_ point:CGPoint,with event:UIEvent?) -> UIView? {
        if showsCommandDock {return dockPosition.commandHit(point,from:self,event:event)}
        return super.hitTest(point,with:event)
    }

    func acceptsDockTouch(_ point:CGPoint,from container:UIView)->Bool {
        dockPosition.commandHit(point,from:container,event:nil) != nil
    }

    func refreshContentSize() {
        if let state { update(state,coordinator: coordinator,typing: typing,presentation: presentation) }
        if showsCommandDock { refreshDock() }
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
        if showsCommandDock { refreshDock() }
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
        symbols.setObject(symbol as NSString,forKey:item)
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
    private func findButton() -> UIBarButtonItem {
        button("magnifyingglass","find","find",#selector(findDocument))
    }
    @objc private func findDocument() { coordinator?.openDocumentNavigation("find") }
    private func objectIndexButton() -> UIBarButtonItem {
        button("scope","objects-index","objects-index",#selector(openObjectIndex))
    }
    @objc private func openObjectIndex() { send("objects-index") }
    @objc private func rangePanel() { send("block-actions") }
    @objc private func slashCommand() { send("slash") }
    @objc private func listCommand() { send("todo") }
    @objc private func tableCommand() { send(state?.table_active == true ? "table-tools" : "table") }
    @objc private func quickChecklist() { send("quick-checklist") }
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
        let item = sender as? UIBarButtonItem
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
        EditorHost.active?.setKeyboardHiddenWhileEditing(keyboardVisible)
        send(keyboardVisible ? "hide-keyboard" : "keyboard")
    }
}
