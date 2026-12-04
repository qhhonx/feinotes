import SwiftUI

enum Part { case ink, borderInk, highlight }

struct RoundCommand: View {
  let title: String, symbol: String
  let action: () -> Void
  var body: some View {
    Button(action: action) {
      Image(systemName: symbol).font(.system(size: 16, weight: .medium)).frame(
        width: 34, height: 34
      )
      .background(Color(uiColor: .tertiarySystemFill), in: Circle()).frame(width: 44, height: 44)
      .contentShape(Rectangle())
    }.buttonStyle(.plain).accessibilityLabel(title)
  }
}

struct ResizePoint: View {
  var body: some View {
    Circle().fill(.white).overlay { Circle().strokeBorder(.tint, lineWidth: 1) }.frame(
      width: 10, height: 10
    ).shadow(color: .black.opacity(0.2), radius: 2, y: 1)
  }
}

struct InkGlyph: View {
  let kind: Part
  let color: Color
  var body: some View {
    Group {
      switch kind {
      case .ink:
        VStack(spacing: 1) {
          Image(systemName: "pencil.tip")
          Capsule().fill(color).frame(width: 19, height: 3)
        }
      case .highlight:
        Text("A").bold().padding(.horizontal, 4).background(
          color.opacity(0.35), in: RoundedRectangle(cornerRadius: 3))
      default:
        RoundedRectangle(cornerRadius: 4).strokeBorder(color, lineWidth: 2).frame(
          width: 21, height: 18)
      }
    }
  }
}

struct InkAction: View {
  let kind: Part, color: Color
  let action: () -> Void
  var body: some View {
    Button(action: action) {
      InkGlyph(kind: kind, color: color).frame(width: 44, height: 44).contentShape(Rectangle())
    }.buttonStyle(.plain)
  }
}

struct SelectionFill: View {
  var body: some View { Rectangle().fill(.tint.opacity(0.12)) }
}
struct SelectionBorder: View {
  var body: some View { Rectangle().strokeBorder(.tint, lineWidth: 1) }
}

struct DateToken: View {
  let title: String
  @Binding var selection: Date
  let components: DatePickerComponents
  @ScaledMetric(relativeTo: .body) private var dateWidth = 138.0
  @ScaledMetric(relativeTo: .body) private var timeWidth = 76.0
  init(title: String, selection: Binding<Date>, components: DatePickerComponents) {
    self.title = title
    self._selection = selection
    self.components = components
  }
  var body: some View {
    CompactDateInput(title: title, selection: $selection, mode: components == .date ? .date : .time)
      .frame(width: components == .date ? dateWidth : timeWidth, height: 44)
  }
}

private struct CompactDateInput: UIViewRepresentable {
  let title: String
  @Binding var selection: Date
  let mode: UIDatePicker.Mode
  @Environment(\.locale) var locale

  func makeCoordinator() -> Coordinator { Coordinator(selection: $selection) }
  func makeUIView(context: Context) -> UIDatePicker {
    let picker = UIDatePicker()
    picker.datePickerMode = mode
    picker.preferredDatePickerStyle = .compact
    picker.locale = locale
    picker.setDate(selection, animated: false)
    picker.addTarget(
      context.coordinator, action: #selector(Coordinator.changed(_:)), for: .valueChanged)
    return picker
  }
  func updateUIView(_ picker: UIDatePicker, context: Context) {
    context.coordinator.selection = $selection
    picker.accessibilityLabel = title
    if picker.locale != locale { picker.locale = locale }
    if abs(picker.date.timeIntervalSince(selection)) >= 1 {
      picker.setDate(selection, animated: false)
    }
  }
  final class Coordinator: NSObject {
    var selection: Binding<Date>
    init(selection: Binding<Date>) { self.selection = selection }
    @objc func changed(_ picker: UIDatePicker) { selection.wrappedValue = picker.date }
  }
}
struct ColorWell: View {
  let title: String
  @Binding var selection: Color
  var body: some View {
    ColorPicker(title, selection: $selection, supportsOpacity: false).labelsHidden()
      .accessibilityLabel(title)
  }
}
struct ElementSlider: View {
  let title: String
  @Binding var value: Double
  var bounds: ClosedRange<Double> = 0...1
  var step: Double? = nil
  var editingChanged: (Bool) -> Void = { _ in }
  var body: some View {
    Group {
      if let step {
        Slider(value: $value, in: bounds, step: step, onEditingChanged: editingChanged)
      } else {
        Slider(value: $value, in: bounds, onEditingChanged: editingChanged)
      }
    }.accessibilityLabel(title)
  }
}
