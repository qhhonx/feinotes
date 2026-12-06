import SwiftUI

struct ApprovedPanel: View {
  static let previewSymbol = "arrow.up.right.square"
  @ObservedObject var connection: PanelConnection
  @State var measured: CGFloat = 44
  var palette: String? {
    get { connection.palette }
    nonmutating set { connection.palette = newValue }
  }
  @State var draftWidth: Int?
  @FocusState var focus: Bool
  @ScaledMetric(relativeTo: .subheadline) var labelColumn: CGFloat = 64
  @Environment(\.dynamicTypeSize) var typeSize
  var route: PanelRoute { connection.route }
  var currentContent: PanelRoute { route }
  var v: PanelValues { connection.v }
  var query: String { connection.query }
  var valid: Bool {
    func validAddress(_ text: String) -> Bool {
      guard let url = URLComponents(string: text), url.host?.isEmpty == false else { return false }
      return ["http", "https"].contains(url.scheme?.lowercased() ?? "")
    }
    guard connection.canSave else { return false }
    switch route {
    case .timer: return v.mode == "时长" ? v.time > 0 : v.date > Date.now
    case .button:
      return !v.name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        && (!hasURL || validAddress(v.url))
    case .link: return v.url.isEmpty ? connection.allowRemoveLink : validAddress(v.url)
    default: return true
    }
  }
  var hasURL: Bool { field("url") != nil }
  var photo: UIImage? { connection.photo }
  var columnWidth: Int { draftWidth ?? Int((connection.menu?.column_width ?? 86).rounded()) }
  var widthRange: ClosedRange<Int> { min(52, columnWidth)...max(220, columnWidth) }
  var rowCount: Int { connection.menu?.row_count ?? 0 }
  var columnCount: Int { connection.menu?.column_count ?? 0 }
  var canResetSize: Bool { field("reset") != nil || (field("width") != nil && route == .image) }
  var orderedInsertItems: [String] {
    let counts =
      UserDefaults.standard.dictionary(forKey: "editor.insertCounts") as? [String: Int] ?? [:]
    return insertItems.enumerated().sorted { a, b in
      let left = counts[a.element, default: 0]
      let right = counts[b.element, default: 0]
      return left == right ? a.offset < b.offset : left > right
    }.map(\.element)
  }
  func field(_ key: String) -> PanelConnection.Field? { connection.field(key) }
  func options(_ key: String) -> [PanelConnection.Field.Option] { field(key)?.options ?? [] }
  func formEdit(_ key: String, _ value: String) { connection.edit(key, value) }
  func formAction(_ key: String) { connection.objectAction(key, "") }
  func go(_ route: PanelRoute) { connection.go(route) }
  func can(_ key: String) -> Bool { connection.action(key)?.enabled == true }
  func checked(_ key: String) -> Bool { connection.action(key)?.checked == true }
  func mixed(_ key: String) -> Bool { connection.action(key)?.mixed == true }
  func run(_ key: String) { connection.run(key) }
  func toggleFont(_ s: String) { if let k = PanelConnection.markerKeys[s] { run(k) } }
  func insertAxis(_ row: Bool, after: Bool) {
    run((row ? "row-" : "column-") + (after ? "after" : "before"))
  }
  func deleteAxis(_ row: Bool) { run(row ? "delete-row" : "delete-column") }
  func moveAxis(_ row: Bool, _ d: Int) {
    run(row ? (d < 0 ? "row-up" : "row-down") : (d < 0 ? "column-left" : "column-right"))
  }
  func setWidth(_ n: Int, _ commit: Bool) {
    draftWidth = commit ? nil : n
    connection.widthChanged(n, commit)
  }
  func addColumn(after: Bool) { run(after ? "column-last" : "column-first") }
  func selectBlock() { run("direct") }
  func removeSelection(cut: Bool) { run(cut ? "cut" : "delete") }
  func moveBlocks(_ d: Int) { run(d < 0 ? "up" : "down") }
  func openAsset(share: Bool = false) { formAction(share ? "export" : "open") }
  func resetDimensions() {
    if field("reset") != nil && route != .image {
      formAction("reset")
    } else {
      formAction("reset-size")
    }
  }
  func dimensionBounds(_ key: WritableKeyPath<PanelValues, Double>, _ fallback: ClosedRange<Double>)
    -> ClosedRange<Double>
  {
    let f = field(key == \.width ? "width" : "height")
    return Double(
      f?.minimum ?? Float(fallback.lowerBound))...Double(f?.maximum ?? Float(fallback.upperBound))
  }
  func formDimension(_ key: WritableKeyPath<PanelValues, Double>, _ n: Double, _ commit: Bool) {
    formEdit(key == \.width ? "width" : "height", String(n))
    if commit { formAction("resize-end") }
  }
  func timerOption(_ name: String) -> PanelConnection.Field.Option? {
    let names = ["红", "橙", "黄", "绿", "蓝", "紫", "灰"]
    guard let i = names.firstIndex(of: name), options("color").indices.contains(i) else {
      return nil
    }
    return options("color")[i]
  }
  func timerColorValue(_ name: String) -> Color {
    timerOption(name).flatMap(connection.swatch) ?? SwatchList.color(name)
  }
  func chooseTimerColor(_ name: String) {
    if let option = timerOption(name) { formEdit("color", option.value) }
  }
  func bind<T>(_ key: WritableKeyPath<PanelValues, T>) -> Binding<T> {
    Binding(get: { v[keyPath: key] }, set: { value in change { $0[keyPath: key] = value } })
  }
  func change(_ body: (inout PanelValues) -> Void) {
    let before = v
    var n = before
    body(&n)
    if connection.menu == nil {
      connection.v = n
    } else {
      connection.v.lastInk = n.lastInk
      connection.v.lastFill = n.lastFill
    }
    if n.scope != before.scope {
      run(
        ["格": "select-cell", "行": "select-row", "列": "select-column", "整表": "select-table"][n.scope]
          ?? "")
    }
    if n.heading != before.heading, let key = PanelConnection.headingKeys[n.heading] { run(key) }
    if n.list != before.list { run(PanelConnection.listKeys[n.list] ?? "text") }
    if n.indent != before.indent { run(n.indent > before.indent ? "indent" : "outdent") }
    if n.alignment != before.alignment, let a = PanelConnection.alignKeys[n.alignment] {
      if connection.object != nil { formEdit("alignment", a) } else { run("align-" + a) }
    }
    for key in [\PanelValues.ink, \.fill, \.border] where n[keyPath: key] != before[keyPath: key] {
      run(connection.colorKey(key, n[keyPath: key]))
    }
    if n.name != before.name { formEdit(route == .code ? "caption" : "text", n.name) }
    if n.url != before.url { formEdit("url", n.url) }
    if n.description != before.description { formEdit("caption", n.description) }
    if n.source != before.source { formEdit("source", n.source) }
    if n.mode != before.mode { formEdit("mode", n.mode == "日期" ? "date" : "duration") }
    if n.notify != before.notify { formEdit("notify", String(n.notify)) }
    if n.allDay != before.allDay { formEdit("whole", String(n.allDay)) }
    if n.date != before.date {
      formEdit(route == .timer ? "end" : "when", String(Int64(n.date.timeIntervalSince1970 * 1000)))
    }
    if n.time != before.time {
      for (key, divisor, limit) in [
        ("days", 86400, 1000), ("hours", 3600, 24), ("minutes", 60, 60), ("seconds", 1, 60),
      ] {
        let value = n.time / divisor % limit
        if value != before.time / divisor % limit { formEdit(key, String(value)) }
      }
    }
    if n.lead != before.lead, let o = options("advance").first(where: { $0.title == n.lead }) {
      formEdit("advance", o.value)
    }
    if n.action != before.action, let o = options("action").first(where: { $0.title == n.action }) {
      formEdit("action", o.value)
    }
    if n.wrap != before.wrap { formEdit("wrap", String(n.wrap)) }
    if n.fold != before.fold { formEdit("folded", String(n.fold)) }
    if n.view != before.view {
      formEdit("view", ["文本": "text", "卡片": "card", "预览": "preview"][n.view] ?? "")
    }
    if n.width != before.width { formDimension(\.width, n.width, true) }
    if n.height != before.height { formDimension(\.height, n.height, true) }
    if n.crop != before.crop,
      let data = try? JSONEncoder().encode([n.crop.minX, n.crop.minY, n.crop.maxX, n.crop.maxY])
    {
      connection.objectAction("crop-rect", String(decoding: data, as: UTF8.self))
    }
    if n.color != before.color {
      let ui = UIColor(n.color)
      var red: CGFloat = 0
      var green: CGFloat = 0
      var blue: CGFloat = 0
      var alpha: CGFloat = 0
      guard ui.getRed(&red, green: &green, blue: &blue, alpha: &alpha) else { return }
      let bytes = [red, green, blue].map { Int((min(1, max(0, $0)) * 255).rounded()) }
      formEdit("color", String(format: "#%02x%02x%02x", bytes[0], bytes[1], bytes[2]))
    }
  }

  var body: some View {
    GeometryReader { proxy in
      let panelWidth: CGFloat = 548
      let compactSearch = [.language, .emoji].contains(route) && connection.viewportHeight < 300
      VStack(alignment: .leading, spacing: 6) {
        if !compactSearch {
          HStack(spacing: 6) {
            if connection.previousPage { round("返回", "chevron.backward") { connection.back() } }
            VStack(alignment: .leading, spacing: 2) {
              ElementHeading(PanelStrings.text(panelTitle))
              if let subtitle {
                SecondaryCaption(subtitle).lineLimit(1)
              }
            }
            Spacer(minLength: 0)
            if route.draft {
              round("取消", "xmark") { connection.close() }.accessibilityIdentifier(ax("cancel"))
              round("完成", "checkmark") { connection.save() }.accessibilityIdentifier(ax("save"))
                .disabled(!valid)
            } else {
              if route != .index { round("撤销", "arrow.uturn.backward") { connection.undo() }.accessibilityIdentifier(
                ax("undo")
              ).disabled(!connection.canUndo) }
              if [.paragraph, .selection, .table].contains(route) {
                round("返回输入", "keyboard") {
                  connection.resume()
                }.accessibilityIdentifier(
                  ax(connection.menu?.panelNamespace == "table" ? "quick.edit-cell" : "keyboard"))
              }
              round("关闭", "xmark") {
                connection.close()
              }.accessibilityIdentifier(ax(connection.object == nil ? "done" : "save"))
            }
          }
        }
        // Leave the edited object visible, while giving long collections room to scroll.
        let limit = max(
          88, min(typeSize.isAccessibilitySize ? 330 : 240, connection.viewportHeight * 0.52 - 44))
        let filterHeight: CGFloat = [.language, .emoji, .index, .attachments].contains(route) ? 38 : 0
        if route == .index {
          Picker("", selection: $connection.attachmentsOnly) {
            Text(PanelStrings.text("全部")).tag(false)
            Text(PanelStrings.text("附件")).tag(true)
          }.pickerStyle(.segmented).accessibilityIdentifier(ax("scope"))
        }
        if filterHeight > 0 {
          HStack(spacing: 6) {
            if compactSearch && connection.previousPage {
              round("返回", "chevron.backward") { connection.back() }
            }
            ElementSearchField(
              PanelStrings.text(route == .emoji ? "搜索表情" : route == .language ? "搜索语言" : "搜索名称或类型"), text: $connection.query
            ).accessibilityIdentifier(ax(route == .emoji ? "emoji-search" : route == .language ? "language-search" : "search"))
            if route == .emoji {
              icon("随机表情", "shuffle") { connection.chooseEmoji("@random") }
                .accessibilityIdentifier(ax("emoji-random"))
            }
            if compactSearch {
              round("关闭", "xmark") { connection.close() }.accessibilityIdentifier(ax("save"))
            }
          }.frame(height: filterHeight)
        }
        if route == .emoji {
          CalloutEmojiGrid(connection: connection)
        } else {
          ScrollView {
            VStack(alignment: .leading, spacing: 5) {
              controls(width: max(1, min(panelWidth, proxy.size.width) - 32))
              if let error = connection.error, !error.isEmpty { InlineIssue(error, error: true) }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .fixedSize(horizontal: false, vertical: true)
            .onGeometryChange(for: CGFloat.self) {
              $0.size.height
            } action: { h in
              if h > 0 { measured = h }
            }
          }.scrollBounceBehavior(.basedOnSize).frame(
            height: min(max(44, measured), max(44, compactSearch ? connection.viewportHeight - filterHeight - 22 : limit - filterHeight)))
        }
        if route == .structure { structureDeletion }
      }.padding(.horizontal, 16).padding(.vertical, 8).frame(maxWidth: panelWidth)
        .frame(maxWidth: .infinity)
        .background(Color(uiColor: .systemBackground)).overlay(alignment: .top) { Divider() }
        .fixedSize(horizontal: false, vertical: route != .emoji)
        .onGeometryChange(for: CGFloat.self) {
          $0.size.height
        } action: {
          if route != .emoji { connection.height($0) }
        }
    }.onChange(of: connection.query) { _, text in
      if route == .language, let key = field("language")?.search_key { formEdit(key, text) }
    }.onChange(of: palette) { _, next in
      connection.paletteChanged(next.flatMap { connection.paletteKey($0) })
    }
  }
  func ax(_ suffix: String) -> String {
    "fei." + (connection.menu?.panelNamespace ?? (route == .link ? "link" : "object")) + "."
      + suffix
  }
  var subtitle: String? {
    switch route {
    case .blocks:
      return EditorHost.active?.navigationCoordinator?.localized("已选 1 块", "1 block selected")
    case .paragraph, .selection, .table, .range: return connection.subtitle
    default: return nil
    }
  }
  var panelTitle: String {
    switch route {
    case .index: "文内索引"
    case .paragraph, .selection: "格式"
    case .timer: "倒计时设置"
    case .image: "图片设置"
    case .code: "代码块工具"
    case .table: "表格操作"
    case .video: "视频"
    case .audio: "音频"
    case .pdf: "PDF"
    case .range: "整块选择"
    case .quote, .divider, .subpages, .board, .database: "块操作"
    default: route.rawValue
    }
  }

  @ViewBuilder func controls(width: CGFloat) -> some View {
    switch route {
    case .paragraph, .selection: formatControls(width)
    case .insert: insertControls
    case .timer, .reminder, .link, .button, .code, .language, .equation: formControls
    case .image, .crop, .video, .audio, .pdf, .file: mediaControls
    case .table, .structure, .cellStyle: tableControls
    case .index, .attachments: indexControls
    case .blocks, .range, .columns, .callout, .quote, .subpages, .divider, .board, .database:
      blockControls
    default: EmptyView()
    }
  }
  var insertMapping: [String: String] {
    [
      "照片": "photos", "图片": "image", "文件": "file", "表格": "table", "链接": "link", "分隔线": "divider",
      "引用": "quote", "高亮块": "callout", "代码块": "code", "公式": "equation", "日期提醒": "reminder",
      "倒计时": "countdown", "文内按钮": "button", "分栏": "columns", "画板": "board", "数据表": "database",
      "子页面列表": "subpages", "项目列表": "bullet", "编号列表": "ordered", "待办列表": "todo", "标题": "heading1",
    ]
  }
  func insert(_ name: String) {
    guard let key = insertMapping[name], can(key) else { return }
    run(key)
    if insertItems.contains(name) {
      var counts =
        UserDefaults.standard.dictionary(forKey: "editor.insertCounts") as? [String: Int] ?? [:]
      counts[name, default: 0] += 1
      UserDefaults.standard.set(counts, forKey: "editor.insertCounts")
    }
  }
  func isMediaResult(_ action: PanelConnection.Action) -> Bool {
    action.key.hasPrefix("image:") || action.key.hasPrefix("file-preview:")
  }
  var indexControls: some View {
    let items = (connection.menu?.rootSections.flatMap(\.actions) ?? []).filter {
      (!connection.attachmentsOnly || isMediaResult($0)) &&
        (query.isEmpty || ($0.title + ($0.detail ?? "")).localizedStandardContains(query))
    }
    return VStack(alignment: .leading, spacing: 5) {
      if items.isEmpty { StatusLabel(PanelStrings.text("没有匹配的对象")) }
      ForEach(items, id: \.key) { item in
        HStack {
        ActionTarget(action: { connection.perform(item) }) {
          HStack(spacing: 10) {
            CommandSymbol(
              connection.indexRoute(item)?.indexSymbol
                ?? (route == .attachments ? "paperclip" : "doc.text")
            ).frame(width: 26)
            VStack(alignment: .leading, spacing: 1) {
              Text(item.title).lineLimit(1)
              if let detail = item.detail { SecondaryCaption(detail) }
            }
            Spacer()
            DisclosureMark()
          }.padding(.horizontal, 6)
        }.disabled(!item.enabled)
        if route == .index && isMediaResult(item) {
          icon("预览", Self.previewSymbol) { connection.preview(item) }
            .accessibilityLabel(PanelStrings.text("预览") + " " + item.title)
        }
        }
        if item.key != items.last?.key { Divider().padding(.leading, 42) }
      }
    }
  }
}
