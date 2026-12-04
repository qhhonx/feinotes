import SwiftUI

extension ApprovedPanel {
  func round(_ title: String, _ symbol: String, _ action: @escaping () -> Void) -> some View {
    RoundCommand(title: PanelStrings.text(title), symbol: symbol, action: action)
  }
  func word(_ title: String, _ action: @escaping () -> Void) -> some View {
    ElementAction(PanelStrings.text(title), .text, action: action)
  }
  func icon(_ title: String, _ symbol: String, _ action: @escaping () -> Void) -> some View {
    ElementAction(PanelStrings.text(title), .icon(symbol), action: action)
  }
  func mark(
    _ title: String, _ symbol: String, _ on: Bool, mixed: Bool = false,
    _ action: @escaping () -> Void
  ) -> some View {
    MarkButton(
      PanelStrings.text(title), symbol: symbol,
      value: Binding(get: { mixed ? .mixed : on ? .on : .off }, set: { _ in action() }))
  }
  func strip<C: View>(@ViewBuilder _ content: () -> C) -> some View {
    OverflowRail { HStack(spacing: 4) { content() }.scrollTargetLayout() }
      .scrollTargetBehavior(.viewAligned).scrollBounceBehavior(.basedOnSize)
  }
  func compact<C: View>(@ViewBuilder _ content: () -> C) -> some View { groupSurface { content() } }
  func segment(_ label: String, _ items: [String], _ key: WritableKeyPath<PanelValues, String>)
    -> some View
  {
    SegmentedChoice(label, items: items, value: bind(key))
  }
  func align(slot: CGFloat = 44) -> some View {
    compact {
      ForEach(
        [("左", "text.alignleft"), ("中", "text.aligncenter"), ("右", "text.alignright")], id: \.0
      ) { t, s in
        mark(t + "对齐", s, v.alignment == t) { change { $0.alignment = t } }.accessibilityIdentifier(
          ax(
            (connection.menu?.panelNamespace == "table" ? "format:" : "") + "align-"
              + (PanelConnection.alignKeys[t] ?? t))).frame(width: slot)
      }
    }
  }
  func fontButton(_ label: String, _ s: String) -> some View {
    mark(label, s, v.marks.contains(s), mixed: v.marks.contains("mixed:" + s)) {
      toggleFont(s)
    }.disabled(PanelConnection.markerKeys[s].map { !can($0) } ?? true)
  }
  func paletteButton(
    _ title: String, _ key: WritableKeyPath<PanelValues, String>, caption: String? = nil
  ) -> some View {
    let part: Part = title == "字色" ? .ink : title == "边框" ? .borderInk : .highlight
    return Group {
      if let caption {
        ActionTarget(action: { palette = title }) {
          HStack(spacing: 3) {
            InkGlyph(kind: part, color: SwatchList.color(v[keyPath: key]))
            FieldCaption(PanelStrings.text(caption))
          }
        }
      } else {
        InkAction(kind: part, color: SwatchList.color(v[keyPath: key])) { palette = title }
      }
    }.accessibilityLabel(PanelStrings.text(title)).accessibilityValue(v[keyPath: key])
      .accessibilityIdentifier(
        ax(
          route == .blocks
            ? "colors" : title == "字色" ? "quick.text-colors" : "quick.text-highlights")
      )
      .popover(
        isPresented: Binding(
          get: { palette == title }, set: { if !$0 && palette == title { palette = nil } })
      ) {
        VStack(alignment: .leading, spacing: 3) {
          ElementHeading(PanelStrings.text(title))
          LazyVGrid(
            columns: Array(repeating: GridItem(.fixed(44), spacing: 2), count: 4), spacing: 0
          ) {
            ForEach(
              title == "字色" || title == "边框"
                ? ["默认", "灰", "红", "橙", "黄", "绿", "蓝", "紫"]
                : [
                  "无色", "浅灰", "浅红", "浅橙", "浅黄", "浅绿", "浅蓝", "浅紫", "中灰", "灰", "红", "橙", "黄", "绿",
                  "蓝",
                  "紫",
                ], id: \.self
            ) { name in
              PigmentSwatch(
                PanelStrings.text(name),
                pigment: name == "无色" || name == "默认" ? .none : .color(SwatchList.color(name)),
                chosen: v[keyPath: key] == name
              ) {
                change { d in
                  if title == "字色" { d.lastInk = d.ink } else { d.lastFill = d[keyPath: key] }
                  d[keyPath: key] = name
                }
                palette = nil
              }
            }
          }
          if title != "边框" {
            let recent = title == "字色" ? v.lastInk : v.lastFill
            ElementAction(PanelStrings.text("上次用色"), .label("arrow.uturn.backward.circle")) {
              change { $0[keyPath: key] = recent }
              palette = nil
            }.disabled(recent.isEmpty)
          }
        }.padding(10).presentationCompactAdaptation(.popover)
      }
  }
  @ViewBuilder func formatControls(_ formatWidth: CGFloat) -> some View {
    let slot = max(44, (formatWidth - 8) / 9)
    let trailingWidth = slot * 3
    let leadingWidth = max(0, formatWidth - trailingWidth - 8)
    let indentSlot = max(44, (leadingWidth - 4) / 6)
    let listWidth = max(44, leadingWidth - indentSlot * 2 - 4)
    VStack(alignment: .leading, spacing: 5) {
      HStack(spacing: 8) {
        StyleRail(
          ["正文"] + (1...9).map { "标题 \($0)" }, selection: bind(\.heading),
          allowed: { PanelConnection.headingKeys[$0].map(can) ?? false })

        compact {
          ForEach(
            [
              ("引用", "text.quote"), ("高亮块", "lightbulb"),
              ("代码块", "chevron.left.forwardslash.chevron.right"),
            ], id: \.0
          ) { t, s in
            mark(t, s, v.heading == t) { change { $0.heading = t } }.disabled(
              PanelConnection.headingKeys[t].map { !can($0) } ?? true
            ).frame(width: slot)
          }
        }
      }
      HStack(spacing: formatWidth >= 404 ? 8 : 5) {
        OverflowRail {
          HStack(spacing: 0) {
            ForEach(
              [
                ("粗体", "bold"), ("斜体", "italic"), ("下划线", "underline"), ("删除线", "strikethrough"),
                ("链接", "link"), ("行内代码", "chevron.left.forwardslash.chevron.right"),
              ], id: \.0
            ) { t, s in
              Group {
                if s == "link" {
                  icon(t, s) { go(.link) }.accessibilityIdentifier(ax("quick.link")).disabled(
                    !can("link"))
                } else {
                  fontButton(t, s)
                }
              }.frame(width: max(44, leadingWidth / 6))
            }
          }
        }
        compact {
          paletteButton("字色", \.ink).frame(maxWidth: .infinity)
          paletteButton("底色", \.fill).frame(maxWidth: .infinity)
        }
        .frame(width: formatWidth >= 404 ? trailingWidth : max(88, formatWidth - 269))
      }
      if formatWidth >= 360 {
        HStack(spacing: 8) {
          HStack(spacing: 4) {
            listChoices(slot: max(44, listWidth / 4)).frame(width: listWidth)
            indentation(slot: indentSlot)
          }
          align(slot: slot)
        }
      } else {
        strip {
          listChoices().frame(width: 132)
          indentation()
          align()
        }
      }
    }
  }
  func listChoices(slot: CGFloat = 44) -> some View {
    ScrollViewReader { reader in
      OverflowRail {
        HStack(spacing: 0) {
          ForEach(
            [
              ("无序", "list.bullet"), ("编号", "list.number"), ("待办", "checklist"),
              ("短横线", "list.dash"),
            ], id: \.0
          ) { title, symbol in
            mark(title, symbol, v.list == title) {
              change { $0.list = $0.list == title ? "" : title }
            }.disabled(PanelConnection.listKeys[title].map { !can($0) } ?? true).frame(width: slot).id(title)
          }
        }.scrollTargetLayout()
      }.scrollTargetBehavior(.viewAligned)
        .background { GroupFill() }
        .onAppear { if !v.list.isEmpty { reader.scrollTo(v.list, anchor: .center) } }
    }
  }
  func indentation(slot: CGFloat = 44) -> some View {
    compact {
      icon("减少缩进", "decrease.indent") { change { $0.indent -= 1 } }.disabled(!can("outdent")).frame(width: slot)
      icon("增加缩进", "increase.indent") { change { $0.indent += 1 } }.disabled(!can("indent")).frame(width: slot)
    }
  }

  var slashCandidates: [(String, String?)] {
    [
      ("表格", "tablecells"), ("待办列表", "checklist"), ("图片", "photo"), ("链接", "link"),
      ("文件", "paperclip"), ("代码块", "chevron.left.forwardslash.chevron.right"), ("倒计时", "timer"),
      ("正文", "paragraphsign"),
    ] + (1...5).map { ("标题 \($0)", nil) } + [
      ("编号列表", "list.number"), ("项目列表", "list.bullet"), ("引用", "text.quote"), ("高亮块", "lightbulb"),
      ("分隔线", "minus"), ("短横线列表", "list.dash"), ("分栏", "rectangle.split.2x1"), ("公式", "function"),
      ("多维表格", "tablecells"), ("画板", "scribble"), ("文内按钮", "rectangle.and.hand.point.up.left"),
      ("日期提醒", "calendar"),
    ]
  }
  var insertItems: [String] {
    [
      "引用", "高亮块", "代码块", "公式", "日期提醒", "倒计时", "文内按钮", "分栏", "画板", "多维表格", "子页面列表", "项目列表", "编号列表",
      "待办列表", "标题",
    ]
  }
  @ViewBuilder var pinnedInsertActions: some View {
    ForEach(
      [
        ("照片", "photo.on.rectangle"), ("图片", "photo"), ("文件", "paperclip"),
        ("表格", "tablecells"), ("链接", "link"), ("分隔线", "minus"),
      ], id: \.0
    ) { title, symbol in
      icon(title, symbol) { insert(title) }.accessibilityIdentifier(
        ax("quick." + (insertMapping[title] ?? title))
      ).disabled(!can(insertMapping[title] ?? title)).frame(maxWidth: .infinity)
    }
  }
  @ViewBuilder var insertControls: some View {
    ViewThatFits(in: .horizontal) {
      compact { pinnedInsertActions }
      strip { pinnedInsertActions }
    }
    LazyVGrid(
      columns: [
        GridItem(.adaptive(minimum: typeSize.isAccessibilitySize ? 120 : 66), spacing: 4)
      ], spacing: 4
    ) {
      ForEach(
        orderedInsertItems.isEmpty ? insertItems : orderedInsertItems, id: \.self
      ) { title in
        let symbol =
          slashCandidates.first { $0.0 == title }?.1
          ?? (title == "标题" ? "textformat" : "list.bullet.rectangle")
        ActionTarget(action: { insert(title) }) {
          VStack(spacing: 3) {
            if title == "标题" { FormatLetter() } else { CommandSymbol(symbol) }
            SecondaryCaption(PanelStrings.text(title))
          }.frame(maxWidth: .infinity)
        }.accessibilityLabel(PanelStrings.text(title)).disabled(!can(insertMapping[title] ?? title))
      }
    }
  }
}
