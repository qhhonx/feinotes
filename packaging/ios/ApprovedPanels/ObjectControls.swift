import SwiftUI

extension ApprovedPanel {
  @ViewBuilder var formControls: some View {
    switch route {
    case .timer:
      PropertyLine {
        choiceRow("计时方式", ["时长", "日期"], bind(\.mode))
      } right: {
        notificationButton
      }
      if v.mode == "时长" {
        ViewThatFits(in: .horizontal) {
          HStack(alignment: .numericCenter, spacing: 8) {
            MinuteUnits(seconds: bind(\.time))
            Spacer(minLength: 0)
            minutePresets
          }
          VStack(alignment: .leading, spacing: 2) {
            MinuteUnits(seconds: bind(\.time))
            minutePresets
          }
        }
      } else {
        PropertyLine {
          FieldCaption(PanelStrings.text("截止时间"))
        } right: {
          dateAndTime(showTime: true)
        }.padding(.horizontal, 10).frame(minHeight: 55)
      }
      timerColor
    case .reminder:
      PropertyLine {
        PresetButton(PanelStrings.text("全天"), selected: v.allDay) { change { $0.allDay.toggle() } }
      } right: {
        dateAndTime(showTime: !v.allDay)
      }
      PropertyLine {
        notificationButton
      } right: {
        HStack(spacing: 4) {
          if v.notify {
            ChoiceMenu(
              v.lead, options: options("advance").map(\.title),
              selection: bind(\.lead))
          }
          FeiDatePermissionAction { formAction("permission") }
        }
      }
    case .link:
      VStack(spacing: 0) {
        fieldRow("文字", "显示文字", \.name).disabled(!connection.editableLinkText)
        fieldRow("地址", "目标地址", \.url, url: true)
      }
      if !valid { InlineIssue(PanelStrings.text("请输入完整网址"), error: true) }
    case .button:
      fieldRow("按钮文字", "按钮文字", \.name)
      PropertyLine {
        HStack(spacing: 7) {
          propertyLabel("动作")
          choiceRow("动作", options("action").map(\.title), bind(\.action))
        }
      } right: {
        ColorWell(title: PanelStrings.text("按钮颜色"), selection: bind(\.color))
      }
      if hasURL { fieldRow("地址", "目标地址", \.url, url: true) }
    case .code:
      PropertyLine {
        flatField("名称", \.name).disabled(field("caption")?.enabled == false)
      } right: {
        ElementAction(v.language, .label("chevron.up.chevron.down")) { go(.language) }
          .accessibilityIdentifier(ax("language")).disabled(field("language")?.enabled == false)
      }
      HStack(spacing: 4) {
        if let view = field("code-view") {
          Picker(PanelStrings.text("视图"), selection: Binding(get: { view.value }, set: { formEdit("code-view", $0) })) {
            ForEach(options("code-view"), id: \.value) { option in Text(option.title).tag(option.value) }
          }.pickerStyle(.segmented).disabled(view.enabled == false)
        }
        compact {
          mark("自动换行", "arrow.turn.down.left", v.wrap) { change { $0.wrap.toggle() } }
            .disabled(field("wrap")?.enabled == false).frame(maxWidth: .infinity)
          mark("折叠代码", "chevron.up.chevron.down", v.fold) { change { $0.fold.toggle() } }
            .frame(maxWidth: .infinity)
          icon("复制代码", "doc.on.doc") { formAction("copy") }.frame(maxWidth: .infinity)
        }
      }
    case .language:
      let languages = options("language").map(\.title).filter {
        query.isEmpty || $0.localizedStandardContains(query)
      }
      if languages.isEmpty { StatusLabel(PanelStrings.text("没有匹配的语言")) }
      ForEach(languages, id: \.self) { lang in
        CheckChoice(lang, checked: v.language == lang) {
          formEdit(
            "language", options("language").first(where: { $0.title == lang })?.value ?? lang)
          go(.code)
        }.padding(.horizontal, 10).accessibilityIdentifier(ax("option." + lang))
      }
    case .equation:
      MultilineInput("LaTeX", text: bind(\.source)).focused($focus).onAppear { focus = true }
    default: EmptyView()
    }
  }
  var notificationButton: some View {
    HStack(spacing: 1) {
      SecondaryCaption(PanelStrings.text(route == .timer ? "到期提醒" : "提醒"))
      mark("提醒", v.notify ? "bell.fill" : "bell", v.notify) { change { $0.notify.toggle() } }
    }
  }
  var minutePresets: some View {
    HStack(spacing: 4) {
      ForEach([5, 15, 30], id: \.self) { minutes in
        PresetButton(PanelStrings.text("\(minutes) 分"), selected: v.time == minutes * 60) {
          change { $0.time = minutes * 60 }
        }.accessibilityIdentifier(ax("duration." + String(minutes)))
      }
    }.fixedSize(horizontal: true, vertical: false)
  }
  func dateAndTime(showTime: Bool) -> some View {
    HStack(spacing: 6) {
      DateToken(title: PanelStrings.text("日期"), selection: bind(\.date), components: .date)
        .accessibilityIdentifier(ax(route == .timer ? "end" : "when"))
      if showTime {
        DateToken(
          title: PanelStrings.text("时间"), selection: bind(\.date), components: .hourAndMinute)
      }
    }.frame(minHeight: 44)
  }
  var timerColor: some View {
    ViewThatFits(in: .horizontal) {
      HStack(spacing: 0) { timerSwatches }
      strip { timerSwatches }
    }
  }
  @ViewBuilder var timerSwatches: some View {
    ForEach(["红", "橙", "黄", "绿", "蓝", "紫", "灰"], id: \.self) { t in
      let color = timerColorValue(t)
      PigmentSwatch(PanelStrings.text(t), pigment: .color(color), chosen: v.color == color) {
        chooseTimerColor(t)
      }.frame(maxWidth: .infinity)
    }
  }
  var mediaKind: PanelRoute { currentContent == .crop ? .image : currentContent }
  @ViewBuilder var mediaControls: some View {
    if route == .crop {
      if let image = photo {
        PhotoCropControl(photo: image, selection: bind(\.crop), liveDraft: true)
          .frame(maxWidth: 320).frame(maxWidth: .infinity)
      }
    } else {
      PropertyLine {
        if route == .image {
          flatField("图片描述", \.description)
        } else {
          choiceRow("显示方式", route == .file ? ["文本", "卡片"] : ["文本", "卡片", "预览"], bind(\.view))
        }
      } right: {
        align().disabled(field("alignment") == nil)
      }
      if route == .image {
        HStack(spacing: 4) {
          dimension("宽", \.width, 80...500)
          resetSize.disabled(!canResetSize)
          icon("裁剪", "crop") { go(.crop) }.accessibilityIdentifier(ax("crop")).disabled(
            field("crop") == nil)
          if field("reset") != nil {
            icon("还原原图", "arrow.uturn.backward") {
              formAction("reset")
            }
          }
        }
      } else if v.view == "预览" {
        ViewThatFits(in: .horizontal) {
          HStack(spacing: 10) { previewDimensions }
          VStack(alignment: .leading, spacing: 2) { previewDimensions }
        }
      }
      if route != .image {
        HStack(spacing: 8) {
          ElementAction(PanelStrings.text("预览"), .label(Self.previewSymbol)) { openAsset() }
            .accessibilityIdentifier(ax("preview-original"))
            .frame(
              maxWidth: .infinity)
          ElementAction(PanelStrings.text("分享"), .label("square.and.arrow.up")) {
            openAsset(share: true)
          }.frame(
            maxWidth: .infinity)
        }
      }
    }
  }
  @ViewBuilder var previewDimensions: some View {
    dimension("宽", \.width, 80...500)
    if [.video, .pdf].contains(route) { dimension("高", \.height, 64...420) }
    resetSize.disabled(!canResetSize)
  }
  func dimension(
    _ label: String, _ key: WritableKeyPath<PanelValues, Double>, _ bounds: ClosedRange<Double>
  ) -> some View {
    HStack(spacing: 4) {
      axisValue(label, key, dimensionBounds(key, bounds))
      axisSlider(label, key, dimensionBounds(key, bounds))
    }.frame(maxWidth: .infinity)
  }
  var resetSize: some View {
    icon("恢复尺寸", "arrow.counterclockwise") {
      resetDimensions()
    }
  }

}

private struct FeiDatePermissionAction: View {
  @ObservedObject private var service = FeiReminderNotifications.shared
  let action: () -> Void
  var body: some View {
    let title = service.snapshot.authorization == .denied
      ? service.text("系统通知已关闭", "Notifications off")
      : PanelStrings.text("通知设置")
    ElementAction(title, .label("arrow.up.right")) { action() }
  }
}
