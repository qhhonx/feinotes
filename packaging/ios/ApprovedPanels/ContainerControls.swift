import SwiftUI

extension ApprovedPanel {
  var blockControls: some View {
    VStack(alignment: .leading, spacing: 5) {
      if route == .callout {
        HStack(spacing: 0) {
          paletteButton("底色", \.fill, caption: "底色").frame(maxWidth: .infinity)
          paletteButton("边框", \.border, caption: "边框").frame(maxWidth: .infinity)
          paletteButton("字色", \.ink, caption: "文字").frame(maxWidth: .infinity)
        }
        if pickingEmoji {
          strip {
            ForEach(["💡", "🎵", "📌", "⚠️", "🌱", "🎻"], id: \.self) { e in
              word(e) {
                change { $0.emoji = e }
                pickingEmoji = false
              }
            }
          }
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
