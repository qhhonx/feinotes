import SwiftUI

extension ApprovedPanel {
  var tableControls: some View {
    VStack(alignment: .leading, spacing: 2) {
      if route == .table { choiceRow("操作范围", ["格", "行", "列", "整表"], bind(\.scope), expand: true) }
      if route == .cellStyle {
        labeledActions("颜色") {
          paletteButton("字色", \.ink)
          paletteButton("底色", \.fill)
        }
        labeledActions("水平") { align() }
        labeledActions("垂直") {
          compact {
            ForEach(
              [
                ("靠上", "align.vertical.top"), ("垂直居中", "align.vertical.center"),
                ("靠下", "align.vertical.bottom"),
              ], id: \.0
            ) { position, symbol in
              let key = ["靠上": "vertical-top", "垂直居中": "vertical-middle", "靠下": "vertical-bottom"][
                position]!
              mark(position, symbol, checked(key), mixed: mixed(key)) { run(key) }
                .accessibilityIdentifier(ax(key))
            }
          }
        }
      } else if route == .structure {
        labeledActions("插入") {
          icon("上方插行", "arrow.up.to.line") { insertAxis(true, after: false) }
          icon("下方插行", "arrow.down.to.line") { insertAxis(true, after: true) }
          icon("左侧插列", "arrow.left.to.line") { insertAxis(false, after: false) }
          icon("右侧插列", "arrow.right.to.line") { insertAxis(false, after: true) }
        }
        labeledActions("移动") {
          axisCommands(true)
          axisCommands(false)
        }
        labeledActions("样式") { headerCommands }
        labeledActions("合并") { mergeButtons }
        HStack(spacing: 8) {
          FieldCaption(PanelStrings.text("列宽")).frame(width: 48, alignment: .leading)
          IntegerEntry(
            title: "列宽", value: Binding(get: { columnWidth }, set: { n in setWidth(n, true) }),
            bounds: widthRange
          ).frame(width: 56)
          SecondaryCaption("pt")
          ElementSlider(
            title: "列宽滑块",
            value: Binding(get: { Double(columnWidth) }, set: { setWidth(Int($0), false) }),
            bounds: Double(widthRange.lowerBound)...Double(widthRange.upperBound), step: 1
          ) { dragging in
            if !dragging { setWidth(columnWidth, true) }
          }
        }.frame(minHeight: 44)
      } else {
        HStack(spacing: 0) {
          Group {
            switch v.scope {
            case "行":
              icon("上方插行", "arrow.up.to.line") { insertAxis(true, after: false) }
              icon("下方插行", "plus.rectangle") { insertAxis(true, after: true) }
                .accessibilityIdentifier(ax("quick.row-after"))
              axisCommands(true)
              deleteButton(true)
            case "列":
              icon("左侧插列", "arrow.left.to.line") { insertAxis(false, after: false) }
              icon("右侧插列", "rectangle.portrait.badge.plus") { insertAxis(false, after: true) }
              axisCommands(false)
              deleteButton(false)
            case "整表":
              headerCommands
              ElementAction(PanelStrings.text("删除表格"), .icon("trash"), role: .destructive) {
                run("delete-table")
              }
            default:
              icon("下方插行", "plus.rectangle") { insertAxis(true, after: true) }
                .accessibilityIdentifier(ax("quick.row-after"))
              icon("右侧插列", "rectangle.portrait.badge.plus") { insertAxis(false, after: true) }
              icon("向右扩选", "arrow.right.to.line") { run("extend-right") }.disabled(
                !can("extend-right"))
              icon("向下扩选", "arrow.down.to.line") { run("extend-down") }.disabled(
                !can("extend-down"))
              if can("merge") || can("split") {
                mergeButtons
              }
            }
          }.frame(maxWidth: .infinity)
        }
        groupSurface {
          peerCommand("格式", disclosure: true) { go(.paragraph) }
          peerCommand("单元格样式", disclosure: true) { go(.cellStyle) }.accessibilityIdentifier(
            ax("cell-style"))
          peerCommand("结构", disclosure: true) { go(.structure) }
        }
      }
    }
  }

  var structureDeletion: some View {
    labeledActions("删除") {
      ElementAction(PanelStrings.text("删除行"), .icon("rectangle.split.1x2"), role: .destructive) { deleteAxis(true) }
        .disabled(rowCount <= 1)
      ElementAction(PanelStrings.text("删除列"), .icon("rectangle.split.2x1"), role: .destructive) { deleteAxis(false) }
        .disabled(columnCount <= 1)
    }
  }

  @ViewBuilder func deleteButton(_ row: Bool) -> some View {
    ElementAction(PanelStrings.text(row ? "删除行" : "删除列"), .icon("trash"), role: .destructive) {
      deleteAxis(row)
    }
    .disabled((row ? rowCount : columnCount) <= 1)
  }
  @ViewBuilder func axisCommands(_ row: Bool) -> some View {
    icon(row ? "上移行" : "左移列", row ? "arrow.up" : "arrow.left") { moveAxis(row, -1) }.disabled(
      !can(row ? "row-up" : "column-left"))
    icon(row ? "下移行" : "右移列", row ? "arrow.down" : "arrow.right") { moveAxis(row, 1) }.disabled(
      !can(row ? "row-down" : "column-right"))
  }
  @ViewBuilder var headerCommands: some View {
    mark("标题行", "tablecells.badge.ellipsis", checked("header-row")) { run("header-row") }
    mark("标题列", "rectangle.split.3x1", checked("header-column")) { run("header-column") }
    icon("均分列宽", "rectangle.3.group") { run("distribute") }
  }
  @ViewBuilder var mergeButtons: some View {
    icon("合并单元格", "arrow.down.right.and.arrow.up.left") { run("merge") }
      .disabled(!can("merge"))
    icon("拆分单元格", "arrow.up.left.and.arrow.down.right") { run("split") }.disabled(!can("split"))
  }
}
