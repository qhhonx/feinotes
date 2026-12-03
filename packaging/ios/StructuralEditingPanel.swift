import SwiftUI

extension FeiEditorControls.Request {
    typealias Action = Section.Action
    var panelNamespace: String { namespace ?? "table" }
    var rootSections: [Section] { sections.filter { $0.hidden != true } }

    // Hidden sections are command payloads. Only a currently offered submenu can expose them.
    var reachablePages: Set<String> {
        var seen = Set<String>()
        var pending = (rootSections.flatMap(\.actions) + (toolbar ?? [])).filter(\.enabled).compactMap(\.submenu)
        while let page = pending.popLast() {
            guard seen.insert(page).inserted, let group = sections.first(where: { $0.key == page }) else { continue }
            pending += group.actions.filter(\.enabled).compactMap(\.submenu)
        }
        return seen
    }

    func panelSection(_ page: String) -> Section? {
        guard reachablePages.contains(page) else { return nil }
        return sections.first { $0.key == page && !$0.actions.isEmpty }
    }

    func supportsPanelPage(_ page: String) -> Bool {
        if ["structure","cell-style"].contains(page) { return panelNamespace == "table" && !rootSections.isEmpty }
        return panelSection(page) != nil
    }

    func parentPage(of page: String) -> String? {
        sections.first { $0.hidden == true && $0.actions.contains { $0.submenu == page } && reachablePages.contains($0.key ?? "") }?.key
    }
}

// Same strips, labels, and table scope order as the reviewed native demo.
// All option values, permissions, labels, and dispatch IDs come from the engine request.
struct StructuralEditingPanel: View {
    typealias Request = FeiEditorControls.Request
    typealias Action = Request.Action
    let request: Request
    let page: String?
    let perform: (Action) -> Void
    let back: () -> Void
    let close: () -> Void
    let paletteChanged: (String?) -> Void
    let measured: (CGFloat) -> Void
    let widthChanged: (Int,Bool) -> Void
    let showPage: (String) -> Void
    @State private var widthDraft: Double?
    private var otherStructure: Bool { page == "structure" }
    @State private var openPalette: String?
    @State private var objectQuery = ""
    @FocusState private var searchingObjects: Bool

    private var isIndex: Bool { ["objects","attachments"].contains(request.panelNamespace) }
    private var isTable: Bool { request.panelNamespace == "table" }
    private var english: Bool { request.done == "Done" }
    private func title(_ zh: String, _ en: String) -> String { english ? en : zh }
    private func id(_ key: String) -> String { "fei." + request.panelNamespace + "." + key }
    private var rootActions: [Action] { request.rootSections.flatMap(\.actions) + (request.toolbar ?? []) }
    private func find(_ key: String) -> Action? { rootActions.first { $0.key == key } ?? request.sections.filter { $0.key.map(request.reachablePages.contains) == true }.lazy.flatMap(\.actions).first { $0.key == key } }
    private var section: Request.Section? { page.flatMap(request.panelSection) }
    private func strip<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        HStack(spacing: 0, content: content).background { GroupFill() }
    }

    private func icon(_ title: String, _ symbol: String) -> some View {
        Label(title, systemImage: symbol).labelStyle(.iconOnly).font(.system(size: 16, weight: .medium))
            .frame(width: 34, height: 34).background(Color(uiColor: .tertiarySystemFill), in: Circle())
            .frame(width: 44, height: 44).contentShape(Rectangle())
    }

    var body: some View {
        FeiLowPanelPage(footer: otherStructure && find("delete-row") != nil ? AnyView(deletionFooter) : nil, measured: { height in
            measured(isIndex ? min(height, 304) : height)
        }) {
            VStack(alignment:.leading,spacing:3) {
            HStack(spacing: 6) {
                if page != nil {
                    Button(action:back) { icon(title("返回","Back"),"chevron.backward") }.accessibilityIdentifier(id("back"))
                }
                VStack(alignment: .leading, spacing: 2) {
                    ElementHeading(section?.title ?? (otherStructure ? title("表格结构","Table structure") : page == "cell-style" ? title("单元格样式","Cell style") : request.title))
                        .accessibilityAddTraits(.isHeader).accessibilityIdentifier("fei.panel.title")
                    if !request.context.isEmpty { SecondaryCaption(request.context).lineLimit(1) }
                }
                Spacer(minLength: 0)
                if !isIndex {
                    Button { EditorHost.active?.navigationCoordinator?.undoPanelEdit() } label: { icon(title("撤销","Undo"),"arrow.uturn.backward") }
                        .disabled(EditorHost.active?.panelCanUndo != true).accessibilityIdentifier(id("undo"))
                }
                if isTable, let edit = find("edit-cell") {
                    Button { perform(edit) } label: { icon(edit.title,"keyboard") }
                        .disabled(!edit.enabled).accessibilityIdentifier(id("quick.edit-cell"))
                }
                Button(action: close) { icon(title("关闭","Close"),"xmark") }.accessibilityIdentifier(id("done"))
            }
            if isIndex && rootActions.contains(where: { $0.key != "empty" }) {
                objectSearch
            }
            }
        } controls: {
            VStack(alignment:.leading, spacing:8) {
            if let section { detail(section) }
            else if isTable && otherStructure { tableDetails }
            else if isTable && page == "cell-style" { cellStyle }
            else if isTable { table }
            else if isIndex {
                objectIndex
            } else if request.panelNamespace == "layout" {
                if find("column-first") != nil {
                    strip {
                        ForEach(["column-first","column-last","equalize"],id:\.self) { key in
                            if let a = find(key) { item(key,"",a.title) }
                        }
                    }
                } else {
                    HStack(spacing:0) {
                        ForEach(["background","border","text-color"],id:\.self) { key in
                            if let a = find(key),let page = a.submenu { peer(a.title,key) { showPage(page) } }
                        }
                    }
                    if let a = find("whole") { item(a.key,"",a.title) }
                }
            } else { blocks }
            }
        }
        .onChange(of: openPalette) { _, page in paletteChanged(page) }
    }

    private var objectSearch: some View {
        HStack(spacing:8) {
            Image(systemName:"magnifyingglass").foregroundStyle(.secondary)
            TextField(title("按名称或类型查找","Find by name or type"),text:$objectQuery)
                .font(.subheadline).textInputAutocapitalization(.never).autocorrectionDisabled()
                .submitLabel(.search).focused($searchingObjects)
                .onSubmit { searchingObjects = false }
                .accessibilityIdentifier(id("search"))
            if !objectQuery.isEmpty {
                Button { objectQuery = "" } label: {
                    Image(systemName:"xmark.circle.fill").foregroundStyle(.secondary)
                        .frame(width:32,height:38).contentShape(Rectangle())
                }.accessibilityLabel(title("清除搜索","Clear search")).accessibilityIdentifier(id("clear-search"))
            }
        }.padding(.horizontal,10).frame(minHeight:40)
            .background(Color(uiColor:.tertiarySystemFill),in:RoundedRectangle(cornerRadius:11))
    }

    private func objectKind(_ a: Action) -> (name:String, symbol:String) {
        let type: Substring? = request.panelNamespace == "attachments" ? "file-preview" : a.key.split(separator:":").first
        switch type {
        case "file-preview":
            switch (a.title as NSString).pathExtension.lowercased() {
            case "pdf": return ("PDF","doc.richtext")
            case "png","jpg","jpeg","gif","heic","heif","webp","tiff","svg": return (title("图片","Image"),"photo")
            case "mov","mp4","m4v","webm": return (title("视频","Video"),"film")
            case "wav","m4a","mp3","aac","flac","aiff": return (title("音频","Audio"),"waveform")
            default: return (title("附件","Attachment"),"paperclip")
            }
        case "database": return (title("多维表格","Database"),"tablecells")
        case "columns": return (title("分栏","Columns"),"rectangle.split.2x1")
        case "callout": return (title("高亮块","Callout"),"lightbulb")
        case "quote": return (title("引用","Quote"),"text.quote")
        case "divider": return (title("分隔线","Divider"),"minus")
        case "subpages": return (title("子页面列表","Subpage list"),"list.bullet.rectangle")
        case "equation": return (title("公式","Equation"),"function")
        case "image": return (title("图片","Image"),"photo")
        case "code": return (title("代码块","Code"),"chevron.left.forwardslash.chevron.right")
        case "reminder": return (title("日期提醒","Reminder"),"bell")
        case "countdown": return (title("倒计时","Countdown"),"timer")
        case "button": return (title("按钮","Button"),"rectangle.and.hand.point.up.left")
        case "board": return (title("画板","Board"),"scribble.variable")
        default: return ("","doc")
        }
    }

    private var objectIndex: some View {
        let query = objectQuery.trimmingCharacters(in:.whitespacesAndNewlines)
        let visible = rootActions.filter { a in
            guard a.key != "empty" else { return false }
            return query.isEmpty || a.title.localizedStandardContains(query) || objectKind(a).name.localizedStandardContains(query)
        }
        return VStack(alignment:.leading,spacing:0) {
            if visible.isEmpty {
                Text(query.isEmpty ? (rootActions.first?.title ?? title("暂无可设置内容","No configurable content"))
                       : title("没有匹配的内容","No matching content"))
                    .font(.subheadline).foregroundStyle(.secondary).padding(.horizontal,8).frame(minHeight:48)
                    .accessibilityIdentifier(id("empty"))
            } else {
                ForEach(visible,id:\.key) { action in
                    Button {
                        searchingObjects = false
                        perform(action)
                    } label: {
                        HStack(spacing:10) {
                            Image(systemName:objectKind(action).symbol).font(.body).frame(width:26)
                            VStack(alignment:.leading,spacing:1) {
                                Text(action.title).font(.body).lineLimit(1).truncationMode(.middle)
                                if let detail = action.detail { Text(detail).font(.caption).foregroundStyle(.secondary) }
                            }
                            Spacer(minLength:4)
                            Image(systemName:"chevron.forward").font(.caption2.weight(.medium)).foregroundStyle(.tertiary)
                        }.padding(.horizontal,6).frame(minHeight:46).contentShape(Rectangle())
                    }.disabled(!action.enabled).accessibilityLabel(action.title).accessibilityHint(action.detail ?? "").accessibilityIdentifier(id(action.key))
                    if visible.last?.key != action.key { Divider().padding(.leading,42) }
                }
            }
        }
    }

    private func option(_ action: Action) -> some View {
        Button(role: action.destructive ? .destructive : nil) { perform(action) } label: {
            if action.checked { Label(action.title,systemImage:"checkmark") }
            else { Text(action.title) }
        }.disabled(!action.enabled).accessibilityIdentifier(id(action.key))
    }

    @ViewBuilder private func item(_ key: String, _ symbol: String, _ caption: String? = nil, quick: Bool = false) -> some View {
        if let action = find(key) {
            Button(role:action.destructive ? .destructive : nil) { perform(action) } label: {
                Group {
                    if let caption { Text(caption).font(.subheadline.weight(.medium)).lineLimit(1) }
                    else { Image(systemName: symbol).font(.system(size: 17)) }
                }
                .foregroundStyle(action.destructive ? Color.red : action.checked ? Color.accentColor : Color.primary)
                .padding(.horizontal,5).frame(minWidth:30,minHeight:30)
                .background { if action.checked { RoundedRectangle(cornerRadius: 10).fill(Color.accentColor.opacity(0.12)) } }
                .frame(maxWidth:.infinity,minHeight:44).contentShape(Rectangle())
            }.disabled(!action.enabled).accessibilityLabel(action.title)
                .accessibilityAddTraits(action.checked ? .isSelected : [])
                .accessibilityIdentifier(id((quick ? "quick." : "") + key))
        }
    }

    private func menu(_ name: String, _ symbol: String, _ identifier: String, _ groups: [(String,[Action])]) -> some View {
        let visible = groups.filter { !$0.1.isEmpty }
        return Group {
            if !visible.isEmpty {
                Menu {
                    ForEach(Array(visible.enumerated()), id: \.offset) { _, group in
                        Section(group.0) { ForEach(group.1, id: \.key) { option($0) } }
                    }
                } label: {
                    Label(name,systemImage:symbol).labelStyle(.iconOnly).font(.system(size:17))
                        .frame(maxWidth:.infinity,minHeight:44).contentShape(Rectangle())
                }.accessibilityIdentifier(id(identifier))
            }
        }
    }

    private func remaining(_ covered: Set<String>) -> [(String,[Action])] {
        let groups = request.rootSections.map { ($0.title, $0.actions.filter { !covered.contains($0.key) }) }
        return groups + [("",(request.toolbar ?? []).filter { !covered.contains($0.key) })]
    }

    private static let scope = ["select-cell","select-row","select-column","select-table"]
    private var structureKeys: [String] {
        if find("select-row")?.checked == true {
            return ["row-before","row-after","row-up","row-down","delete-row"]
        }
        if find("select-column")?.checked == true {
            return ["column-before","column-after","column-left","column-right","delete-column"]
        }
        if find("select-table")?.checked == true { return ["header-row","header-column","distribute","delete-table"] }
        return ["row-after","column-after","extend-right","extend-down"] + ["merge","split"].filter { find($0)?.enabled == true }
    }

    private func structureSymbol(_ key: String) -> String {
        switch key {
        case "row-before": "arrow.up.to.line"
        case "row-after": "plus.rectangle"
        case "column-before": "arrow.left.to.line"
        case "column-after": "rectangle.portrait.badge.plus"
        case "row-up": "arrow.up"
        case "row-down": "arrow.down"
        case "column-left": "arrow.left"
        case "column-right": "arrow.right"
        case "extend-right": "arrow.right.to.line"
        case "extend-down": "arrow.down.to.line"
        case "header-row": "tablecells.badge.ellipsis"
        case "header-column": "rectangle.split.3x1"
        case "distribute": "rectangle.3.group"
        case "merge": "arrow.down.right.and.arrow.up.left"
        case "split": "arrow.up.left.and.arrow.down.right"
        default: "trash"
        }
    }
    private func peer(_ label: String, _ identifier: String, action: @escaping () -> Void) -> some View {
        ActionTarget(action: action) {
            HStack(spacing:4) { FieldCaption(label); DisclosureMark() }.frame(maxWidth:.infinity)
        }.accessibilityLabel(label).accessibilityIdentifier(id(identifier))
    }

    private var table: some View {
        let labels = [title("格","Cell"),title("行","Row"),title("列","Column"),title("整表","Table")]
        let selected = Self.scope.firstIndex { find($0)?.checked == true } ?? 0
        return VStack(alignment:.leading,spacing:2) {
            SegmentedChoice(title("操作范围","Scope"), items:labels, value:Binding(get:{ labels[selected] },set:{ label in
                if let i = labels.firstIndex(of:label),let action = find(Self.scope[i]),action.enabled { perform(action) }
            }))
            HStack(spacing:0) {
                ForEach(structureKeys,id:\.self) { key in item(key,structureSymbol(key),quick:["row-after","column-after"].contains(key)) }
            }
            strip {
                if let action = find("cell-text") { peer(title("格式","Format"),"cell-text") { perform(action) } }
                peer(title("单元格样式","Cell style"),"cell-style") { showPage("cell-style") }
                peer(title("结构","Structure"),"structure") { showPage("structure") }
            }
        }
    }

    private func cellRow<V:View>(_ label:String,@ViewBuilder content:()->V) -> some View {
        HStack(spacing:8) {
            FieldCaption(label).frame(width:54,alignment:.leading)
            strip { content() }
        }
    }

    @ViewBuilder private func cellMark(_ key:String,_ symbol:String) -> some View {
        if let a = find(key) {
            MarkButton(a.title,symbol:symbol,value:Binding(get:{ a.mixed == true ? .mixed : a.checked ? .on : .off },set:{ _ in perform(a) }))
                .disabled(!a.enabled).accessibilityIdentifier(id(key))
        }
    }

    private var cellStyle: some View {
        VStack(alignment:.leading,spacing:2) {
            cellRow(title("颜色","Color")) {
                item("text-colors","textformat")
                item("background-palette","paintpalette")
            }
            cellRow(title("水平","Horizontal")) {
                cellMark("format:align-left","text.alignleft")
                cellMark("format:align-center","text.aligncenter")
                cellMark("format:align-right","text.alignright")
            }
            cellRow(title("垂直","Vertical")) {
                cellMark("vertical-top","align.vertical.top")
                cellMark("vertical-middle","align.vertical.center")
                cellMark("vertical-bottom","align.vertical.bottom")
            }
        }
    }
    private var deletionFooter: some View {
        HStack(spacing:8) {
            FieldCaption(title("删除","Delete")).frame(width:48,alignment:.leading)
            ForEach(["delete-row","delete-column"],id:\.self) { key in
                if let action = find(key) {
                    let row = key == "delete-row"
                    let count = (row ? request.row_count : request.column_count) ?? 0
                    ElementAction(row ? title("删除行","Delete row") : title("删除列","Delete column"),.text,role:.destructive) { perform(action) }
                        .disabled(!action.enabled || count <= 1).accessibilityIdentifier(id(key))
                }
            }
        }
    }
    private var tableDetails: some View {
        VStack(alignment:.leading,spacing:2) {
            structureRow(title("插入","Insert"),["row-before","row-after","column-before","column-after"])
            structureRow(title("移动","Move"),["row-up","row-down","column-left","column-right"])
            structureRow(title("样式","Style"),["header-row","header-column","distribute"])
            structureRow(title("合并","Merge"),["merge","split"])
            if let width = request.column_width {
                let bounds = 50...max(220,Int(width.rounded()))
                HStack(spacing:8) {
                    FieldCaption(title("列宽","Width")).frame(width:48,alignment:.leading)
                    IntegerEntry(title:title("列宽","Width"),value:Binding(get:{ Int((widthDraft ?? width).rounded()) },set:{ widthChanged($0,true) }),bounds:bounds).frame(width:56)
                    SecondaryCaption("pt")
                    Slider(value:Binding(get:{ widthDraft ?? width },set:{ value in
                        widthDraft = value
                        widthChanged(Int(value.rounded()),false)
                    }),in:Double(bounds.lowerBound)...Double(bounds.upperBound),step:1) { dragging in
                        if !dragging,let value = widthDraft {
                            widthDraft = nil
                            widthChanged(Int(value.rounded()),true)
                        }
                    }.accessibilityLabel(title("列宽滑块","Column width"))
                }.frame(minHeight:44)
            }
        }
    }

    private func structureRow(_ label:String,_ keys:[String]) -> some View {
        HStack(spacing:8) {
            FieldCaption(label).frame(width:48,alignment:.leading)
            OverflowRail {
                HStack(spacing:3) {
                    ForEach(keys,id:\.self) { key in
                        if let a = find(key) {
                            ElementAction(a.title,.text) { perform(a) }
                                .disabled(!a.enabled).accessibilityAddTraits(a.checked ? .isSelected : [])
                                .accessibilityIdentifier(id(key))
                        }
                    }
                }
            }
        }
    }

    private var blocks: some View {
        let range = find("select-next") != nil
        let primary = ["add-below","convert","table","range","direct","select-previous","select-next","deselect"]
        let movement = ["up","down","outdent","indent"]
        let clipboard = ["cut","copy","paste-after","delete"]
        let appearance = ["align","colors","comment-block"]
        let extra = remaining(Set(primary + movement + clipboard + appearance))
        return VStack(alignment:.leading,spacing:5) {
            if range {
                HStack {
                    strip { item("select-previous","arrow.up.to.line"); item("select-next","arrow.down.to.line") }
                    item("up","arrow.up"); item("down","arrow.down"); item("deselect","xmark.square")
                }
            } else {
                HStack(spacing:4) {
                    item("add-below","",title("插入","Insert"))
                    item("convert","",title("转换","Convert"))
                    item("table","tablecells"); item("direct","",title("选择块","Select block"))
                    item("range","",title("扩选块","Range"))
                    menu(title("其他块操作","Block actions"),"ellipsis","more",extra)
                }
            }
            HStack(spacing:6) {
                if !range { strip { item("up","arrow.up"); item("down","arrow.down") } }
                if find("indent") != nil { strip { item("outdent","decrease.indent"); item("indent","increase.indent") } }
                if find("align") != nil { strip { cellMark("left","text.alignleft"); cellMark("center","text.aligncenter"); cellMark("right","text.alignright") } }
            }
            if clipboard.contains(where:{find($0) != nil}) {
                HStack(spacing:0) {
                    blockSlot("colors","paintpalette",title("底色","Fill"))
                    blockSlot("cut","scissors",title("剪切","Cut"))
                    blockSlot("copy","doc.on.doc",title("复制","Copy"))
                        .contextMenu {
                            if let paste = find("paste-after"),paste.enabled {
                                ElementAction(paste.title,.label("doc.on.clipboard")) { perform(paste) }
                            }
                        }
                    blockSlot("delete","trash",title("删除","Delete"))
                }
            }
        }
    }

    private func blockSlot(_ key:String,_ symbol:String,_ label:String) -> some View {
        let action = find(key)
        return ElementAction(label,.icon(symbol),role:key == "delete" ? .destructive : nil) {
            if let action { perform(action) }
        }.disabled(action?.enabled != true).frame(maxWidth:.infinity).accessibilityIdentifier(id(key))
    }

    private func detail(_ section: Request.Section) -> some View {
        let palette = section.actions.contains { $0.swatch != nil }
        return LazyVGrid(columns: [GridItem(.adaptive(minimum: palette ? 54 : 86),spacing: 4)],spacing: 4) {
            ForEach(section.actions,id:\.key) { action in
                if let childPage = action.submenu, let child = request.panelSection(childPage) {
                    if child.actions.contains(where: { $0.swatch != nil }) {
                        Button { openPalette = childPage } label: { tile(action,palette:false) }
                            .disabled(!action.enabled).accessibilityIdentifier(id(action.key))
                            .popover(isPresented: Binding(get: { openPalette == childPage }, set: { if !$0 { openPalette = nil } }),arrowEdge:.bottom) {
                                VStack(alignment:.leading, spacing:8) {
                                    Text(child.title).font(.headline)
                                    LazyVGrid(columns: Array(repeating:GridItem(.fixed(50),spacing:0),count:4),spacing:2) {
                                        ForEach(child.actions,id:\.key) { color in
                                            Button { openPalette = nil; perform(color) } label: { tile(color,palette:true) }
                                                .disabled(!color.enabled).accessibilityLabel(color.title)
                                                .accessibilityAddTraits(color.checked ? .isSelected : []).accessibilityIdentifier(id(color.key))
                                        }
                                    }
                                }.padding(12).buttonStyle(.plain).presentationCompactAdaptation(.popover)
                            }
                    } else {
                        Menu {
                            ForEach(child.actions,id:\.key) { option($0) }
                        } label: { tile(action,palette:false) }
                            .disabled(!action.enabled).accessibilityIdentifier(id(action.key))
                    }
                } else {
                    Button { perform(action) } label: { tile(action,palette:palette) }
                        .disabled(!action.enabled).accessibilityLabel(action.title)
                        .accessibilityAddTraits(action.checked ? .isSelected : []).accessibilityIdentifier(id(action.key))
                }
            }
        }
    }
    private func tile(_ action: Action, palette: Bool) -> some View {
        VStack(spacing: 3) {
            if palette {
                if let c = action.swatch, c.count >= 3 {
                    Circle().fill(Color(red:c[0],green:c[1],blue:c[2],opacity:c.count > 3 ? c[3] : 1))
                        .overlay { Circle().strokeBorder(action.checked ? Color.primary : Color.secondary.opacity(0.4),lineWidth:action.checked ? 2 : 1) }
                        .frame(width:25,height:25)
                } else { Image(systemName:action.checked ? "checkmark.circle" : "circle.slash").frame(width:25,height:25) }
            }
            Text(action.title).font(palette ? .caption2 : .subheadline).multilineTextAlignment(.center)
        }.padding(.horizontal,5).padding(.vertical,3)
            .foregroundStyle(action.checked ? Color.accentColor : Color.primary)
            .background(action.checked ? Color.accentColor.opacity(0.12) : Color.clear,in:RoundedRectangle(cornerRadius:9))
            .frame(maxWidth:.infinity,minHeight:44).contentShape(Rectangle())
    }

}
