import SwiftUI

private struct FeiPanelPartHeights: PreferenceKey {
    static let defaultValue: [String: CGFloat] = [:]
    static func reduce(value: inout [String: CGFloat], nextValue: () -> [String: CGFloat]) {
        value.merge(nextValue(), uniquingKeysWith: { _, new in new })
    }
}

struct FeiLowPanelPage<Header: View, Controls: View>: View {
    let footer: AnyView?
    let header: Header
    let controls: Controls
    let measured: (CGFloat) -> Void

    init(footer: AnyView? = nil, measured: @escaping (CGFloat) -> Void, @ViewBuilder header: () -> Header, @ViewBuilder controls: () -> Controls) {
        self.footer = footer
        self.measured = measured
        self.header = header()
        self.controls = controls()
    }

    private func measure(_ key: String) -> some View {
        GeometryReader { bounds in
            Color.clear.preference(key: FeiPanelPartHeights.self, value: [key: bounds.size.height])
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            header.fixedSize(horizontal:false, vertical:true).background(measure("header"))
            ScrollView(.vertical) {
                controls.frame(maxWidth:.infinity,alignment:.topLeading)
                    .fixedSize(horizontal:false,vertical:true).background(measure("controls"))
            }.scrollBounceBehavior(.basedOnSize,axes:.vertical)
            if let footer { footer.fixedSize(horizontal:false,vertical:true).background(measure("footer")) }
        }
        .buttonStyle(.plain)
        .padding(.horizontal,16).padding(.vertical,8)
        .frame(maxWidth:FeiLowPanelGeometry.column,alignment:.topLeading)
        .frame(maxWidth:.infinity)
        .background(Color(uiColor:.systemBackground))
        .overlay(alignment:.top) { Divider() }
        .onPreferenceChange(FeiPanelPartHeights.self) { sizes in
            if let h=sizes["header"], let c=sizes["controls"] { measured(ceil(h+c+22+(sizes["footer"].map { $0+6 } ?? 0))) }
        }
    }
}

struct AlignedReviewPanel: View {
    typealias Request = FeiEditorControls.Request
    typealias Action = Request.Section.Action
    let request: Request
    let back: (() -> Void)?
    let perform: (Action) -> Void
    let undo: () -> Void
    let resume: () -> Void
    let close: () -> Void
    let paletteChanged: (String?) -> Void
    let measured: (CGFloat) -> Void
    @State private var formatWidth: CGFloat = 400
    @State private var openPalette: String?
    private var isFormat: Bool { request.namespace == "format" || request.panelNamespace == "table" }
    private var english: Bool { request.done == "Done" }
    private func label(_ zh: String, _ en: String) -> String { english ? en : zh }
    private func group(_ key: String) -> [Action] { request.panelSection(key)?.actions ?? [] }
    private var offeredSections: [Request.Section] {
        let accessible = request.reachablePages
        return request.sections.filter { $0.hidden != true || accessible.contains($0.key ?? "") }
    }
    private func find(_ key: String) -> Action? {
        offeredSections.lazy.flatMap(\.actions).first { $0.key == key || (request.panelNamespace == "table" && $0.key == "format:"+key) }
    }
    private func id(_ key: String) -> String { "fei." + (request.namespace ?? "format") + ".quick." + key }

    var body: some View {
        FeiLowPanelPage(measured:measured) {
            HStack(spacing: 6) {
                if let back { Button(action:back) { headerIcon(label("返回","Back"),"chevron.backward") }.accessibilityIdentifier("fei.table.back") }
                VStack(alignment: .leading, spacing: 2) {
                    if isFormat,let writing = request.panelSection("writing") {
                        Menu {
                            ForEach(writing.actions,id:\.key) { action in menuOption(action) }
                        } label: { ElementHeading(label("格式","Format")) }
                            .menuIndicator(.hidden)
                            .accessibilityLabel(writing.title)
                            .accessibilityIdentifier("fei.format.writing-menu")
                    } else {
                        ElementHeading(isFormat ? label("格式","Format") : label("插入","Insert"))
                            .accessibilityAddTraits(.isHeader).accessibilityIdentifier("fei.panel.title")
                    }
                    if !request.context.isEmpty && request.context != "—" { SecondaryCaption(request.context).lineLimit(1) }
                }
                Spacer(minLength: 0)
                if isFormat {
                    Button(action: undo) { headerIcon(label("撤销","Undo"),"arrow.uturn.backward") }
                        .disabled(EditorHost.active?.panelCanUndo != true).accessibilityIdentifier("fei.format.undo")
                    Button(action: resume) { headerIcon(label("返回键盘","Return to keyboard"),"keyboard") }
                        .accessibilityLabel(label("返回键盘","Return to keyboard"))
                        .accessibilityIdentifier("fei.format.keyboard")
                }
                Button(action: close) { headerIcon(label("关闭","Close"),"xmark") }
                    .accessibilityIdentifier("fei." + (request.namespace ?? "format") + ".done")
            }
        } controls: {
            if isFormat { formatControls } else { insertControls }
        }
        .onChange(of:openPalette) { _, key in paletteChanged(key) }
    }
    private func headerIcon(_ label: String, _ icon: String) -> some View {
        Label(label, systemImage: icon)
            .labelStyle(.iconOnly)
            .font(.system(size: 16, weight: .medium))
            .frame(width: 34, height: 34)
            .background(Color(uiColor: .tertiarySystemFill), in: Circle())
            .frame(minWidth: 44, minHeight: 44)
            .contentShape(Rectangle())
    }

    private func strip<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        HStack(spacing:0,content:content).background { GroupFill() }
    }

    private func cell<Content: View>(active: Bool = false, @ViewBuilder _ content: () -> Content) -> some View {
        content()
            .foregroundStyle(active ? selectedInk : Color.primary)
            .padding(.horizontal, 6).frame(minWidth:30,minHeight:30)
            .background {
                if active {
                    RoundedRectangle(cornerRadius: 10).fill(Color.accentColor.opacity(0.12))
                }
            }
            .frame(maxWidth:.infinity,minHeight:44)
            .contentShape(Rectangle())
    }

    private func stripIcon(_ title: String, _ symbol: String, active: Bool = false) -> some View {
        cell(active: active) {
            Label(title, systemImage: symbol)
                .labelStyle(.iconOnly)
                .font(.system(size: 17, weight: .regular))
        }
    }

    @ViewBuilder private func control(_ key: String, _ symbol: String? = nil) -> some View {
        if let action = find(key) {
            Group {
                if let symbol, isFormat, !["link","indent","outdent"].contains(key) {
                    MarkButton(action.title,symbol:symbol,value:Binding(get:{ action.mixed == true ? .mixed : action.checked ? .on : .off },set:{ _ in perform(action) }))
                } else {
                    ElementAction(action.title,symbol.map(ElementAction.Content.icon) ?? .text) { perform(action) }
                }
            }.disabled(!action.enabled).accessibilityIdentifier(id(key))
        }
    }

    private let groupGap: CGFloat = 4
    private var slotWidth: CGFloat { max(44,(formatWidth - 2 * groupGap) / 9) }
    private var listWidth: CGFloat {
        max(3 * slotWidth, min(4 * slotWidth, formatWidth - 5 * slotWidth - 2 * groupGap))
    }
    private var selectedInk: Color {
        let accent = EditorHost.active?.navigationCoordinator?.theme.accentColor ?? UIColor.tintColor
        return Color(uiColor:UIColor { accent.feiPanelSelectedInk(in:$0) })
    }
    private var trailingGroupWidth: CGFloat { slotWidth * 3 }

    private var formatControls: some View {
        VStack(alignment:.leading,spacing:5) {
            HStack(spacing:8) {
                headings
                strip { control("quote","text.quote"); control("callout","lightbulb"); control("code","chevron.left.forwardslash.chevron.right") }.frame(width:trailingGroupWidth)
            }
            HStack(spacing:5) {
                ViewThatFits(in:.horizontal) {
                    inlineMarks.frame(minWidth:264)
                    ScrollView(.horizontal) { inlineMarks.frame(width:264) }.scrollIndicators(.hidden)
                }
                if find("text-colors") != nil {
                    strip { palette("text-colors",ink:true); palette("text-highlights",ink:false) }
                        .frame(width:max(88,min(trailingGroupWidth,formatWidth - 269)))
                }
            }
            ScrollView(.horizontal) {
                HStack(spacing:groupGap) {
                    listGroup.frame(width:listWidth)
                    indentGroup.frame(width:slotWidth * 2)
                    if find("align-left") != nil { alignmentGroup.frame(width:trailingGroupWidth) }
                }.scrollTargetLayout()
            }
            .scrollIndicators(.hidden)
            .scrollBounceBehavior(.basedOnSize,axes:.horizontal)
            .scrollTargetBehavior(.viewAligned)
        }.onGeometryChange(for:CGFloat.self) { $0.size.width } action: { formatWidth = $0 }
    }
    private var inlineMarks: some View {
        HStack(spacing:0) {
            control("bold","bold"); control("italic","italic"); control("underline","underline")
            control("strike","strikethrough"); control("link","link"); control("inline-code","chevron.left.forwardslash.chevron.right")
        }
    }
    private var listGroup: some View {
        let items = [("bullet","list.bullet"),("ordered","list.number"),("todo","checklist"),("dash","list.dash")]
        return ScrollViewReader { proxy in
            ScrollView(.horizontal) {
                HStack(spacing:0) {
                    ForEach(items,id:\.0) { key,symbol in
                        control(key,symbol).frame(width:slotWidth).id(key)
                    }
                }.scrollTargetLayout()
            }.scrollTargetBehavior(.viewAligned).scrollIndicators(.hidden)
                .scrollBounceBehavior(.basedOnSize,axes:.horizontal)
                .background(Color(uiColor:.tertiarySystemFill),in:RoundedRectangle(cornerRadius:14))
                .clipShape(RoundedRectangle(cornerRadius:14))
                .onAppear { if let active = items.first(where:{find($0.0)?.checked == true}) { proxy.scrollTo(active.0) } }
        }
    }
    private var indentGroup: some View {
        strip { control("outdent","decrease.indent"); control("indent","increase.indent") }
    }
    @ViewBuilder private var alignmentGroup: some View {
        if find("align-left") != nil {
            strip {
                control("align-left","text.alignleft"); control("align-center","text.aligncenter"); control("align-right","text.alignright")
            }
        }
    }

    private var headings: some View {
        let keys = ["text"] + (1...9).map { "heading" + String($0) }
        let choices = keys.compactMap(find)
        return ScrollViewReader { proxy in
            OverflowRail {
                HStack(spacing:4) {
                    ForEach(choices,id:\.key) { a in
                        let key = a.key.hasPrefix("format:") ? String(a.key.dropFirst(7)) : a.key
                        let label = key == "text" ? a.title : self.label("标题 ","Heading ") + key.dropFirst("heading".count)
                        PresetButton(label,selected:a.checked,font:paragraphStyleFont(key == "text" ? "正文" : "标题 " + key.dropFirst(7))) { perform(a) }
                            .disabled(!a.enabled).id(a.key).accessibilityIdentifier(id(a.key))
                    }
                }.scrollTargetLayout()
            }.scrollTargetBehavior(.viewAligned).onAppear {
                if let selected = choices.first(where:{ $0.checked }) { proxy.scrollTo(selected.key,anchor:.center) }
            }
        }
    }

    private func menuOption(_ action: Action) -> some View {
        Button { perform(action) } label: {
            if action.checked { Label(action.title,systemImage:"checkmark") } else { Text(action.title) }
        }.disabled(!action.enabled).accessibilityIdentifier(id(action.key))
    }

    private func swatch(_ a: Action) -> Color? {
        guard let c=a.swatch,c.count >= 3 else { return nil }
        return Color(red:c[0],green:c[1],blue:c[2]).opacity(c.count > 3 ? c[3] : 1)
    }

    private func highlightInk(_ choice: Action?) -> Color {
        guard let c = choice?.swatch, c.count >= 3, c.count < 4 || c[3] > 0.6 else { return .primary }
        func linear(_ x: CGFloat) -> CGFloat { x <= 0.04045 ? x / 12.92 : pow((x + 0.055) / 1.055,2.4) }
        let luminance = 0.2126 * linear(c[0]) + 0.7152 * linear(c[1]) + 0.0722 * linear(c[2])
        return luminance > 0.179 ? .black : .white
    }

    private func palette(_ key: String, ink: Bool) -> some View {
        let name = ink ? label("字色","Ink") : label("背景色","Highlight")
        let selected = group(key).first { $0.checked }
        return Button { openPalette=key } label: {
            cell {
                if ink {
                    VStack(spacing:1) {
                        Image(systemName:"pencil.tip").font(.system(size:16,weight:.medium))
                        Capsule().fill(selected.flatMap(swatch) ?? .primary).frame(width:19,height:2)
                    }
                } else {
                    Text("A").font(.system(size:15,weight:.semibold))
                        .foregroundStyle(highlightInk(selected))
                        .padding(.horizontal,6).padding(.vertical,2)
                        .background(selected.flatMap(swatch) ?? Color(uiColor:.quaternarySystemFill),in:RoundedRectangle(cornerRadius:5))
                        .overlay { if selected == nil { RoundedRectangle(cornerRadius:5).strokeBorder(style:StrokeStyle(lineWidth:1,dash:[2])) } }
                }
            }
        }.disabled(find(key)?.enabled != true).accessibilityLabel(name).accessibilityIdentifier(id(key)).accessibilityValue(selected?.title ?? label("混合","Mixed"))
            .popover(isPresented:Binding(get:{openPalette == key},set:{ if !$0 && openPalette == key { openPalette=nil } }),arrowEdge:.bottom) {
                VStack(alignment:.leading,spacing:8) {
                    Text(name).font(.headline)
                    LazyVGrid(columns:Array(repeating:GridItem(.fixed(50),spacing:0),count:4),spacing:1) {
                        ForEach(group(key),id:\.key) { a in
                            PigmentSwatch(a.title,pigment:swatch(a).map(Pigment.color) ?? .none,chosen:a.checked) {
                                openPalette=nil
                                perform(a)
                            }.disabled(!a.enabled).accessibilityIdentifier(id(a.key))
                        }
                    }
                    if let last=find("last-color") {
                        Divider()
                        Button(last.title,systemImage:"arrow.uturn.backward.circle") { openPalette=nil; perform(last) }
                            .font(.subheadline).frame(minHeight:44).disabled(!last.enabled).accessibilityIdentifier(id(last.key))
                    }
                }.padding(14).buttonStyle(.plain).presentationCompactAdaptation(.popover)
            }
    }

    private var insertControls: some View {
        let categories = request.rootSections.first { $0.key == "categories" }?.actions ?? []
        let common = group("insert-group-1")
        let utilities = (group("insert-group-2") + group("insert-group-3")).filter { $0.submenu == nil }
        let available = group("insert-group-0") + common + utilities
        let pinned = ["photos","image","file","table","link","divider"]
        let counts = UserDefaults.standard.dictionary(forKey:"editor.insert.counts") as? [String:Int] ?? [:]
        let objects = available.filter { $0.submenu == nil && !pinned.contains($0.key) }.reduce(into:[Action]()) { result,next in
            if !result.contains(where:{ $0.title == next.title }) { result.append(next) }
        }
        let ranked = objects.enumerated().sorted { lhs,rhs in
            let a=counts[lhs.element.key,default:0], b=counts[rhs.element.key,default:0]
            return a == b ? lhs.offset < rhs.offset : a > b
        }.map(\.element)
        return VStack(alignment:.leading,spacing:6) {
            strip {
                control("photos","photo.on.rectangle"); control("image","photo")
                control("file","paperclip"); control("table","tablecells"); control("link","link"); control("divider","minus")
            }
            LazyVGrid(columns:[GridItem(.adaptive(minimum:78),spacing:3)],alignment:.leading,spacing:2) {
                ForEach(ranked,id:\.key) { action in
                    Button {
                        var usage=counts
                        usage[action.key,default:0] += 1
                        UserDefaults.standard.set(usage,forKey:"editor.insert.counts")
                        perform(action)
                    } label: {
                        HStack(spacing:4) {
                            if let symbol=FeiEditorToolbar.slashSymbol(for:action.title) { Image(systemName:symbol).font(.subheadline) }
                            Text(action.title).font(.subheadline).lineLimit(1)
                        }.frame(maxWidth:.infinity,minHeight:44)
                            .contentShape(Rectangle())
                    }.disabled(!action.enabled).accessibilityIdentifier(id(action.key))
                }
            }
            if !categories.isEmpty {
                HStack(spacing:5) {
                    ForEach(categories.filter { category in
                        group(category.submenu ?? "").contains { a in !pinned.contains(a.key) && !objects.contains(where:{$0.title == a.title}) }
                    },id:\.key) { category in
                        Menu {
                            ForEach(group(category.submenu ?? "").filter { a in !pinned.contains(a.key) && !objects.contains(where:{$0.title == a.title}) },id:\.key) { menuOption($0) }
                        } label: {
                            HStack(spacing:4) { Text(category.title); Image(systemName:"chevron.down").font(.caption2) }
                                .font(.subheadline.weight(.medium)).padding(.horizontal,9).frame(minHeight:44)
                                .contentShape(Rectangle())
                        }.accessibilityIdentifier(id(category.key))
                    }
                }
            }
        }
    }
}
