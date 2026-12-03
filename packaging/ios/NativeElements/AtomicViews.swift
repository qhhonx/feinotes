import SwiftUI

public struct CommandSymbol: View {
  let name: String, weight: Font.Weight
  @Environment(\.commandPointSize) private var size
  public init(_ name: String, weight: Font.Weight = .regular) {
    self.name = name
    self.weight = weight
  }
  public var body: some View {
    if name == "character.cursor.ibeam",
      let image = UIImage(
        systemName: name,
        withConfiguration: (size.map {
          UIImage.SymbolConfiguration(pointSize: $0, weight: .regular)
        }
          ?? UIImage.SymbolConfiguration(textStyle: .body)).applying(
            .init(locale: Locale(identifier: "en"))))
    {
      Image(uiImage: image).renderingMode(.template)
    } else {
      Image(systemName: name).font((size.map { Font.system(size: $0) } ?? .body).weight(weight))
    }
  }
}
private enum CommandSizeKey: EnvironmentKey { static let defaultValue: CGFloat? = nil }
extension EnvironmentValues {
  public var commandPointSize: CGFloat? {
    get { self[CommandSizeKey.self] }
    set { self[CommandSizeKey.self] = newValue }
  }
}
public struct FormatLetter: View {
  public init() {}
  public var body: some View { Text("Aa").font(.system(size: 20)).frame(width: 26, height: 24) }
}
public struct GroupFill: View {
  public init() {}
  public var body: some View {
    RoundedRectangle(cornerRadius: 12).fill(Color(uiColor: .secondarySystemFill))
  }
}
public struct MarkFill: View {
  public init() {}
  public var body: some View { RoundedRectangle(cornerRadius: 9).fill(.tint.opacity(0.14)) }
}
public struct FieldCaption: View {
  let title: String
  public init(_ title: String) { self.title = title }
  public var body: some View { Text(title).font(.subheadline) }
}
public struct SecondaryCaption: View {
  let title: String
  public init(_ title: String) { self.title = title }
  public var body: some View { Text(title).font(.footnote).foregroundStyle(.secondary) }
}
public struct DisclosureMark: View {
  public init() {}
  public var body: some View {
    Image(systemName: "chevron.forward").font(.caption.weight(.medium)).foregroundStyle(.tertiary)
  }
}
public struct EntryField: View {
  public enum Kind { case text, url, number }
  let title: String, kind: Kind
  @Binding var text: String
  public init(_ title: String, text: Binding<String>, kind: Kind = .text) {
    self.title = title
    _text = text
    self.kind = kind
  }
  public var body: some View {
    if kind == .url {
      URLInput(title: title, text: $text)
    } else {
    TextField(title, text: $text)
      .textFieldStyle(.roundedBorder)
      .keyboardType(kind == .number ? .numberPad : kind == .url ? .URL : .default)
      .textInputAutocapitalization(kind == .url ? .never : .sentences)
      .autocorrectionDisabled(kind != .text)
      .accessibilityLabel(title)
    }
  }
}

private struct URLInput: UIViewRepresentable {
  let title: String
  @Binding var text: String

  func makeCoordinator() -> Coordinator { Coordinator(text: $text) }
  func makeUIView(context: Context) -> UITextField {
    let field = UITextField()
    field.borderStyle = .roundedRect
    field.keyboardType = .URL
    field.autocapitalizationType = .none
    field.autocorrectionType = .no
    field.clearButtonMode = .whileEditing
    field.font = .preferredFont(forTextStyle: .body)
    field.adjustsFontForContentSizeCategory = true
    field.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
    field.addTarget(context.coordinator, action: #selector(Coordinator.changed(_:)), for: .editingChanged)
    return field
  }
  func sizeThatFits(_ proposal: ProposedViewSize, uiView: UITextField, context: Context) -> CGSize? {
    guard let width = proposal.width else { return nil }
    return CGSize(width: width, height: uiView.intrinsicContentSize.height)
  }

  func updateUIView(_ field: UITextField, context: Context) {
    context.coordinator.text = $text
    field.placeholder = title
    field.accessibilityLabel = title
    if field.text != text && field.markedTextRange == nil { field.text = text }
  }
  final class Coordinator: NSObject {
    var text: Binding<String>
    init(text: Binding<String>) { self.text = text }
    @objc func changed(_ field: UITextField) { text.wrappedValue = field.text ?? "" }
  }
}
