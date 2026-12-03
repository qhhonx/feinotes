import SwiftUI
import UIKit

public struct LabeledInput: View {
  let title: String, isURL: Bool
  @Binding var value: String
  @FocusState private var focus: Bool
  public init(_ title: String, text: Binding<String>, isURL: Bool = false) {
    self.title = title
    _value = text
    self.isURL = isURL
  }
  public var body: some View {
    LabeledContent {
      HStack(spacing: 0) {
        EntryField(title, text: $value, kind: isURL ? .url : .text)
          .focused($focus).submitLabel(.done)
        if !value.isEmpty {
          ElementAction("清空" + title, .icon("xmark.circle.fill")) {
            value = ""
            focus = true
          }
          .foregroundStyle(.secondary)
        }
      }.frame(minHeight: 44)
    } label: {
      FieldCaption(title).onTapGesture { focus = true }
    }
  }
}

public struct MultilineInput: View {
  let title: String
  @Binding var value: String
  public init(_ title: String, text: Binding<String>) {
    self.title = title
    _value = text
  }
  public var body: some View {
    TextField(title, text: $value, axis: .vertical)
      .lineLimit(2...5).font(.system(.body, design: .monospaced))
      .autocorrectionDisabled().textInputAutocapitalization(.never)
      .padding(8).background(.quaternary, in: RoundedRectangle(cornerRadius: 8)).accessibilityLabel(
        title)
  }
}

/// UISearchTextField supplies the native search glyph, clear button and keyboard semantics.
public struct ElementSearchField: UIViewRepresentable {
  let title: String
  @Binding var value: String
  public init(_ title: String, text: Binding<String>) {
    self.title = title
    _value = text
  }
  public func makeCoordinator() -> Coordinator { Coordinator(self) }
  public func makeUIView(context: Context) -> UISearchTextField {
    let field = UISearchTextField()
    field.clearButtonMode = .whileEditing
    field.autocorrectionType = .no
    field.autocapitalizationType = .none
    field.font = .preferredFont(forTextStyle: .body)
    field.adjustsFontForContentSizeCategory = true
    field.addTarget(
      context.coordinator, action: #selector(Coordinator.changed(_:)), for: .editingChanged)
    field.delegate = context.coordinator
    field.returnKeyType = .search
    return field
  }
  public func updateUIView(_ field: UISearchTextField, context: Context) {
    context.coordinator.owner = self
    field.placeholder = title
    field.accessibilityLabel = title
    if field.markedTextRange == nil && field.text != value { field.text = value }
  }
  public final class Coordinator: NSObject, UITextFieldDelegate {
    var owner: ElementSearchField
    init(_ owner: ElementSearchField) { self.owner = owner }
    @objc func changed(_ field: UITextField) { owner.value = field.text ?? "" }
    public func textFieldShouldReturn(_ textField: UITextField) -> Bool {
      textField.resignFirstResponder()
      return true
    }
  }
}

public struct InlineIssue: View {
  let text: String, error: Bool
  public init(_ text: String, error: Bool) {
    self.text = text
    self.error = error
  }
  public var body: some View {
    Label(text, systemImage: error ? "exclamationmark.circle" : "magnifyingglass")
      .font(.footnote).foregroundStyle(error ? Color.red : .secondary)
      .onAppear { if error { UIAccessibility.post(notification: .announcement, argument: text) } }
  }
}

public struct NumberUnitField: View {
  let title: String, unit: String, bounds: ClosedRange<Int>
  @Binding var value: Int
  @State private var draft: String
  @FocusState private var focused: Bool
  @State private var error = false
  public init(_ title: String, unit: String, value: Binding<Int>, bounds: ClosedRange<Int>) {
    self.title = title
    self.unit = unit
    _value = value
    self.bounds = bounds
    _draft = State(initialValue: String(value.wrappedValue))
  }
  func submit() {
    if let number = Int(draft), bounds.contains(number) {
      value = number
      error = false
    } else {
      error = true
    }
  }
  public var body: some View {
    VStack(alignment: .leading, spacing: 4) {
      HStack {
        FieldCaption(title).onTapGesture { focused = true }
        Spacer()
        EntryField(title, text: $draft, kind: .number).focused($focused)
          .submitLabel(.done).onSubmit {
            submit()
            focused = false
          }
          .multilineTextAlignment(.trailing).monospacedDigit()
          .frame(maxWidth: 92).accessibilityLabel(title)
          .onChange(of: draft) { _, _ in if focused { error = false } }
        SecondaryCaption(unit)
      }.frame(minHeight: 44)
      if error { InlineIssue("请输入 \(bounds.lowerBound)–\(bounds.upperBound) \(unit)", error: true) }
    }
    .onChange(of: focused) { old, new in if old && !new { submit() } }
    .onChange(of: value) { _, next in
      if !focused {
        draft = String(next)
        error = false
      }
    }
  }
}

public struct PrecisionSlider: View {
  let title: String, unit: String, range: ClosedRange<Int>
  @Binding var value: Int
  let committed: (Int, Int) -> Void
  let editingEnded: () -> Void
  @State private var origin: Int?
  public init(
    _ title: String, unit: String, value: Binding<Int>, range: ClosedRange<Int>,
    editingEnded: @escaping () -> Void = {},
    committed: @escaping (Int, Int) -> Void = { _, _ in }
  ) {
    self.title = title
    self.unit = unit
    _value = value
    self.range = range
    self.editingEnded = editingEnded
    self.committed = committed
  }
  public var body: some View {
    VStack(spacing: 2) {
      NumberUnitField(
        title, unit: unit,
        value: Binding(
          get: { value },
          set: { next in
            let old = value
            value = next
            if old != next { committed(old, next) }
          }), bounds: range)
      Slider(
        value: Binding(
          get: { Double(value) },
          set: { next in
            let old = value
            value = Int(next.rounded())
            if origin == nil && old != value { committed(old, value) }
          }), in: Double(range.lowerBound)...Double(range.upperBound), step: 1
      ) { changing in
        if changing {
          origin = value
        } else if let start = origin {
          origin = nil
          if value != start { committed(start, value) }
          editingEnded()
        }
      }.accessibilityLabel(title + "滑块").accessibilityValue("\(value) \(unit)").frame(minHeight: 44)
    }
  }
}

public struct DateTimeChoice: View {
  @Binding var date: Date
  @Binding var allDay: Bool
  public init(date: Binding<Date>, allDay: Binding<Bool>) {
    _date = date
    _allDay = allDay
  }
  public var body: some View {
    VStack(spacing: 2) {
      PropertySwitch("全天", isOn: $allDay)
      DatePicker(
        "日期", selection: $date, displayedComponents: allDay ? .date : [.date, .hourAndMinute]
      )
      .datePickerStyle(.compact).frame(minHeight: 44)
    }
  }
}

/// Preserve an incomplete edit locally. A valid number updates the binding immediately.
public struct IntegerEntry: View {
  let title: String
  @Binding var value: Int
  let bounds: ClosedRange<Int>
  @State private var draft: String
  @FocusState private var focused: Bool
  public init(title: String, value: Binding<Int>, bounds: ClosedRange<Int>) {
    self.title = title
    _value = value
    self.bounds = bounds
    _draft = State(initialValue: String(value.wrappedValue))
  }
  public var body: some View {
    EntryField(title, text: $draft, kind: .number)
      .focused($focused).multilineTextAlignment(.center)
      .onChange(of: draft) { _, next in
        if focused, let n = Int(next), bounds.contains(n) { value = n }
      }
      .onChange(of: value) { _, next in
        if Int(draft) != next { draft = String(next) }
      }
      .onChange(of: focused) { _, next in
        if !next { draft = String(value) }
      }
  }
}
