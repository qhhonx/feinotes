import SwiftUI

extension ApprovedPanel {
  var blockControls: some View {
    VStack(alignment: .leading, spacing: 5) {
      if route == .callout {
        HStack(spacing: 0) {
          let glyph = connection.action("callout-emoji")?.title ?? v.emoji
          ActionTarget(action: { go(.emoji) }) {
            HStack(spacing: 3) {
              Text(glyph)
              FieldCaption(PanelStrings.text("表情"))
            }
          }.accessibilityLabel(PanelStrings.text("更换表情")).accessibilityValue(glyph)
            .accessibilityIdentifier(ax("callout-emoji")).frame(maxWidth: .infinity)
          paletteButton("底色", \.fill, caption: "底色").frame(maxWidth: .infinity)
          paletteButton("边框", \.border, caption: "边框").frame(maxWidth: .infinity)
          paletteButton("字色", \.ink, caption: "文字").frame(maxWidth: .infinity)
        }
        groupSurface {
          peerCommand("随机配色", symbol: "shuffle") { run("random") }
          peerCommand("恢复默认配色", symbol: "arrow.counterclockwise") { run("reset") }
        }
      } else if route == .columns {
        groupSurface {
          peerCommand("左侧加栏", symbol: "arrow.left.to.line") { addColumn(after: false) }.disabled(!can("column-first"))
          peerCommand("右侧加栏", symbol: "arrow.right.to.line") { addColumn(after: true) }.disabled(!can("column-last"))
          peerCommand("均分栏宽", symbol: "rectangle.split.2x1") { run("equalize") }
        }
      } else if route == .range {
        HStack(spacing: 4) {
          compact {
            icon("向上扩选", "arrow.up.to.line") { run("select-previous") }.disabled(
              !can("select-previous"))
            icon("向下扩选", "arrow.down.to.line") { run("select-next") }.disabled(
              !can("select-next"))
          }
          Spacer(minLength: 0)
          compact { moveButtons }
          Spacer(minLength: 0)
          icon("收回到单块", "square") {
            run("collapse")
          }
        }
      } else {
        HStack(spacing: 0) {
          icon("插入", "plus") { go(.insert) }.frame(maxWidth: .infinity)
          ElementAction(PanelStrings.text("转换"), .format) { go(.paragraph) }.frame(maxWidth: .infinity)
          icon("选择块", "square.dashed") {
            selectBlock()
          }.frame(maxWidth: .infinity)
          icon("扩选块", "square.stack") { go(.range) }.frame(maxWidth: .infinity)
        }
        ViewThatFits(in: .horizontal) {
          HStack(spacing: 4) {
            compact { moveButtons }
            Spacer(minLength: 0)
            indentButtons
            Spacer(minLength: 0)
            align()
          }
          strip {
            compact { moveButtons }
            indentButtons
            align()
          }
        }
        HStack(spacing: 0) {
          paletteButton("底色", \.fill).frame(maxWidth: .infinity)
          icon("剪切", "scissors") { removeSelection(cut: true) }.accessibilityIdentifier(ax("cut"))
            .frame(maxWidth: .infinity)
          icon("复制", "doc.on.doc") {
            run("copy")
          }
          .accessibilityIdentifier(ax("copy"))
          .contextMenu {
            if can("paste-after") {
              ElementAction(PanelStrings.text("粘贴"), .label("doc.on.clipboard")) {
                run("paste-after")
              }
            }
          }
          .frame(maxWidth: .infinity)
          ElementAction(PanelStrings.text("删除"), .icon("trash"), role: .destructive) {
            removeSelection(cut: false)
          }.accessibilityIdentifier(ax("delete"))
            .frame(maxWidth: .infinity)
        }
      }
    }
  }
  var indentButtons: some View {
    compact {
      icon("减少缩进", "decrease.indent") { change { $0.indent -= 1 } }.disabled(!can("outdent"))
      icon("增加缩进", "increase.indent") { change { $0.indent += 1 } }.disabled(!can("indent"))
    }
  }

  @ViewBuilder var moveButtons: some View {
    icon("上移", "arrow.up") { moveBlocks(-1) }.disabled(!can("up"))
    icon("下移", "arrow.down") { moveBlocks(1) }.disabled(!can("down"))
  }
}

private struct CalloutEmojiItem: Identifiable {
  let id: String, glyph: String, name: String

  static func load(_ query: String, category: Int) -> [Self] {
    var data = Data(count: 4096)
    func read(_ data: inout Data) -> Int {
      data.withUnsafeMutableBytes { bytes in
        fei_ios_emoji_choices(query, category, bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count)
      }
    }
    var count = read(&data)
    if count > data.count {
      data = Data(count: count)
      count = read(&data)
    }
    guard count > 0, count <= data.count,
          let rows = try? JSONDecoder().decode([[String]].self, from: data.prefix(count)) else { return [] }
    return rows.compactMap { $0.count == 3 ? Self(id: $0[0], glyph: $0[1], name: $0[2]) : nil }
  }
}

struct CalloutEmojiGrid: View {
  @ObservedObject var connection: PanelConnection
  private let categories = ["最近使用", "表情符号", "动物", "食物", "活动", "地点", "物件", "符号"]
  @State private var category = "最近使用"
  @State private var choices: [CalloutEmojiItem] = []

  private var categoryRail: some View {
    ViewThatFits(in: .horizontal) {
      HStack(spacing: 0) {
        ForEach(categories, id: \.self) { name in
          if name != categories.first { Spacer(minLength: 4) }
          PresetButton(PanelStrings.text(name), selected: category == name,
                       font: paragraphStyleFont(name)) { category = name }
        }
      }
      StyleRail(categories, selection: $category)
    }
  }

  @ViewBuilder private var grid: some View {
    if choices.isEmpty {
      StatusLabel(PanelStrings.text("没有匹配的表情"))
    } else {
      LazyVGrid(columns: [GridItem(.adaptive(minimum: 44), spacing: 2)], spacing: 2) {
        ForEach(choices) { item in
          let selected = connection.action("callout-emoji")?.title == item.glyph
          ActionTarget(action: { connection.chooseEmoji(item.id) }) {
            Text(item.glyph).font(.title3)
          }.background(selected ? Color.accentColor.opacity(0.14) : .clear,
                       in: RoundedRectangle(cornerRadius: 8))
            .accessibilityAddTraits(selected ? .isSelected : [])
            .accessibilityLabel(item.name)
            .accessibilityIdentifier("fei.layout.emoji." + item.id)
        }
      }
    }
  }

  var body: some View {
    GeometryReader { bounds in
      let pinCategories = connection.query.isEmpty && bounds.size.height >= 96
      VStack(alignment: .leading, spacing: 4) {
        if pinCategories { categoryRail }
        ScrollView {
          VStack(alignment: .leading, spacing: 4) {
            if connection.query.isEmpty && !pinCategories { categoryRail }
            grid
          }.frame(maxWidth: .infinity, alignment: .leading)
        }.scrollBounceBehavior(.basedOnSize)
          .accessibilityIdentifier("fei.layout.emoji-results")
          .id([category, connection.query])
      }.frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)

    }.onChange(of: [category, connection.query], initial: true) { _, _ in
      choices = CalloutEmojiItem.load(connection.query, category: categories.firstIndex(of: category) ?? 0)
    }
  }
}
