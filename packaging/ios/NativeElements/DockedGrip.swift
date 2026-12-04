import SwiftUI
import UIKit

public struct DockedGrip: View {
  @State private var useKeyboard = false
  public init() {}
  public var body: some View {
    VStack(alignment: .leading, spacing: 10) {
      GripSurface().frame(height: 224)
      Button("试用键盘跟随") { useKeyboard = true }
        .fullScreenCover(isPresented: $useKeyboard) { KeyboardGripTrial() }
    }
  }
}

private struct KeyboardGripTrial: View {
  @Environment(\.dismiss) private var dismiss
  @FocusState private var typing: Bool
  @State private var draft = ""
  var body: some View {
    NavigationStack {
      VStack(spacing: 10) {
        TextField("点此调出键盘", text: $draft).textFieldStyle(.roundedBorder)
          .focused($typing).submitLabel(.done).onSubmit { typing = false }
        GripSurface()
      }.padding(.horizontal, 12)
        .navigationTitle("键盘跟随").navigationBarTitleDisplayMode(.inline)
        .toolbar { Button("完成") { dismiss() } }
    }
  }
}

private final class GripPan: UIPanGestureRecognizer {
  private var initialTouch: CGPoint?
  override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
    if initialTouch == nil { initialTouch = touches.first?.location(in: view?.window) }
    super.touchesBegan(touches, with: event)
  }
  override func reset() {
    super.reset()
    initialTouch = nil
  }
  func movement(in area: UIView) -> CGPoint {
    guard let initialTouch, let window = area.window else { return translation(in: area) }
    let origin = area.convert(initialTouch, from: window)
    let now = location(in: area)
    return CGPoint(x: now.x - origin.x, y: now.y - origin.y)
  }
}

public struct BareDockedGrip: View {
  public init() {}
  public var body: some View { GripSurface(bare: true) }
}

public struct SixDotMark: View {
  public init() {}
  public var body: some View { Image(uiImage: Self.image).foregroundStyle(.secondary) }
  static let image: UIImage = {
    let image = UIGraphicsImageRenderer(size: CGSize(width: 12, height: 18)).image { _ in
      UIColor.black.setFill()
      for x in [1, 7] {
        for y in [2, 8, 14] { UIBezierPath(ovalIn: CGRect(x: x, y: y, width: 3, height: 3)).fill() }
      }
    }
    return image.withRenderingMode(.alwaysTemplate)
  }()
}

/// Stores the resting position in fractions of the current document column.
public final class DockPosition {
  fileprivate weak var stage: GripStage?
  @MainActor func commandHit(_ point: CGPoint, from view: UIView, event: UIEvent?) -> UIView? {
    guard let stage else { return nil }
    return stage.hitTest(stage.convert(point, from: view), with: event)
  }
  fileprivate var edge: CGFloat?
  fileprivate var preferred: CGPoint?
  fileprivate var folded = false
  private let preferenceKey: String?
  private struct Placement: Codable {
    let edge: CGFloat?
    let point: CGPoint?
    let folded: Bool
  }
  public init(preferenceKey: String? = nil) {
    self.preferenceKey = preferenceKey
    guard let preferenceKey, let data = UserDefaults.standard.data(forKey: preferenceKey),
          let value = try? JSONDecoder().decode(Placement.self, from: data) else { return }
    edge = value.edge
    preferred = value.point
    folded = value.folded
  }
  fileprivate func save(edge: CGFloat?, point: CGPoint?, folded: Bool) {
    self.edge = edge
    self.preferred = point
    self.folded = folded
    guard let preferenceKey else { return }
    if edge == nil && point == nil {
      UserDefaults.standard.removeObject(forKey: preferenceKey)
    } else if let data = try? JSONEncoder().encode(Placement(edge: edge, point: point, folded: folded)) {
      UserDefaults.standard.set(data, forKey: preferenceKey)
    }
  }
}
public struct CommandDock<Content: View>: View {
  let width: CGFloat
  let position: DockPosition
  let content: Content
  public init(width: CGFloat, position: DockPosition, @ViewBuilder content: () -> Content) {
    self.width = width
    self.position = position
    self.content = content()
  }
  public var body: some View {
    GripSurface(commands: AnyView(content), commandWidth: width, position: position)
  }
}
private struct GripSurface: UIViewRepresentable {
  var bare = false
  var commands: AnyView?
  var commandWidth: CGFloat = 0
  var position: DockPosition?
  func makeUIView(context: Context) -> GripStage {
    let stage = GripStage()
    position?.stage = stage
    stage.position = position
    if let position {
      stage.edge = position.edge
      stage.preferred = position.preferred
      stage.folded = position.folded
    }
    if bare {
      stage.clip.isHidden = true
      stage.backgroundColor = .clear
      stage.edge = 1
      stage.folded = true
      stage.preferred = CGPoint(x: 1, y: 0.5)
    }
    return stage
  }
  func updateUIView(_ view: GripStage, context: Context) {
    guard let commands else { return }
    if let host = view.host {
      host.rootView = commands
    } else {
      let host = UIHostingController(rootView: commands)
      host.safeAreaRegions = []
      host.view.backgroundColor = .clear
      view.backgroundColor = .clear
      view.preview.isHidden = true
      view.host = host
      view.clip.addSubview(host.view)
    }
    view.commandWidth = commandWidth
    view.place()
  }
}

private final class GripStage: UIView {
  weak var position: DockPosition?
  var host: UIHostingController<AnyView>?
  var commandWidth: CGFloat = 0
  let glass = UIVisualEffectView()
  let grip = UIButton(type: .system)
  let clip = UIView()
  let preview = UIStackView()
  var animator: UIViewPropertyAnimator?
  var edge: CGFloat?
  var folded = false
  var preferred: CGPoint?
  var dragStart: CGPoint?
  var dragPoint: CGPoint?
  var heldWidth: CGFloat?
  var lastBounds = CGRect.zero
  private var pan: UIPanGestureRecognizer!
  override init(frame: CGRect) {
    super.init(frame: frame)
    backgroundColor = .tertiarySystemFill
    layer.cornerRadius = 12
    if #available(iOS 26, *) {
      let effect = UIGlassEffect()
      effect.isInteractive = true
      glass.effect = effect
      glass.cornerConfiguration = .capsule()
    } else {
      glass.effect = UIBlurEffect(style: .systemChromeMaterial)
      glass.clipsToBounds = true
    }
    grip.setImage(SixDotMark.image, for: .normal)
    grip.tintColor = .secondaryLabel
    grip.accessibilityLabel = "停靠入口"
    grip.addTarget(self, action: #selector(tap), for: .touchUpInside)
    pan = GripPan(target: self, action: #selector(drag(_:)))
    grip.addGestureRecognizer(pan)
    clip.clipsToBounds = true
    preview.axis = .horizontal
    preview.alignment = .center
    preview.distribution = .fillEqually
    let aa = UILabel()
    aa.text = "Aa"
    aa.textAlignment = .center
    aa.font = .preferredFont(forTextStyle: .headline)
    preview.addArrangedSubview(aa)
    for symbol in [
      "bold", "italic", "underline", "strikethrough", "link", "arrow.uturn.backward", "keyboard",
    ] {
      let image = UIImageView(
        image: UIImage(
          systemName: symbol,
          withConfiguration: UIImage.SymbolConfiguration(pointSize: 16, weight: .regular)))
      image.tintColor = .label
      image.contentMode = .center
      preview.addArrangedSubview(image)
    }
    preview.accessibilityElementsHidden = true
    clip.addSubview(preview)
    glass.contentView.addSubview(clip)
    glass.contentView.addSubview(grip)
    addSubview(glass)
    grip.accessibilityCustomActions = [
      UIAccessibilityCustomAction(name: "停靠左侧") { [weak self] _ in
        self?.dock(0)
        return true
      },
      UIAccessibilityCustomAction(name: "停靠右侧") { [weak self] _ in
        self?.dock(1)
        return true
      },
    ]
  }
  required init?(coder: NSCoder) { fatalError() }
  override func didMoveToWindow() {
    super.didMoveToWindow()
    var ancestor = superview
    while let v = ancestor {
      if let scroll = v as? UIScrollView {
        scroll.panGestureRecognizer.require(toFail: pan)
        break
      }
      ancestor = v.superview
    }
  }
  override func layoutSubviews() {
    super.layoutSubviews()
    if bounds != lastBounds {
      lastBounds = bounds
      interrupt()
      place()
    }
  }
  func geometry() -> CGRect {
    let margin: CGFloat = host != nil && bounds.width >= 414 ? 20 : 12
    let full = min(host == nil ? 260 : commandWidth + 30, max(48, bounds.width - 2 * margin))
    let w = heldWidth ?? (folded ? 36 : full)
    let h = 36 + 12 * min(1, max(0, (w - 36) / (full - 36)))
    let minX = w / 2 + 4
    let maxX = max(minX, bounds.width - w / 2 - 4)
    let p = dragPoint ?? preferred.map { CGPoint(x: $0.x * bounds.width, y: $0.y * bounds.height) }
    let x =
      dragPoint == nil
      ? edge.map { $0 == 0 ? minX : maxX } ?? p?.x
        ?? (host != nil && bounds.width > bounds.height
          && traitCollection.verticalSizeClass == .compact ? maxX : bounds.midX) : p!.x
    let y = min(bounds.height - 26, max(26, p?.y ?? bounds.height - 26))
    return CGRect(x: min(maxX, max(minX, x)) - w / 2, y: y - h / 2, width: w, height: h)
  }
  func place() {
    let f = geometry()
    glass.frame = f
    if #unavailable(iOS 26) { glass.layer.cornerRadius = f.height / 2 }
    let fraction = min(1, max(0, (48 - f.height) / 12))
    let inset = 19 + 17 * fraction
    clip.frame = CGRect(
      x: inset, y: (f.height - 48) / 2, width: max(0, f.width - inset), height: 48)
    preview.frame = CGRect(x: 0, y: 0, width: min(260, max(48, bounds.width - 24)) - 19, height: 48)
    host?.view.frame = clip.bounds.inset(by: .init(top: 0, left: 5, bottom: 0, right: 5))
    host?.view.accessibilityElementsHidden = folded
    let w = 24 + 20 * fraction
    grip.frame = CGRect(x: 14 + 4 * fraction - w / 2, y: (f.height - 44) / 2, width: w, height: 44)
    grip.accessibilityIdentifier = folded ? "fei.edit.expand-toolbar" : "fei.edit.move-toolbar"
    grip.accessibilityValue =
      (edge.map { $0 == 0 ? "左侧" : "右侧" } ?? (preferred == nil ? "底部" : "自由"))
      + (folded ? "收起" : "展开")
  }
  override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
    let layer = animator == nil ? grip.layer : grip.layer.presentation() ?? grip.layer
    let local =
      animator == nil
      ? grip.convert(point, from: self)
      : layer.convert(point, from: self.layer.presentation() ?? self.layer)
    if layer.bounds.inset(
      by: .init(top: 0, left: -max(0, 44 - layer.bounds.width), bottom: 0, right: 0)
    ).contains(local) {
      return grip
    }
    if host != nil && !glass.frame.contains(point) { return nil }
    return super.hitTest(point, with: event)
  }
  func interrupt() {
    animator?.stopAnimation(false)
    animator?.finishAnimation(at: .current)
    animator = nil
  }
  func settle(_ velocity: CGPoint = .zero) {
    position?.save(edge: edge, point: preferred, folded: folded)
    interrupt()
    let target = geometry()
    let source = glass.frame
    func normalized(_ v: CGFloat, _ d: CGFloat) -> CGFloat {
      abs(d) > 1 ? min(4, max(-4, v / d)) : 0
    }
    guard !UIAccessibility.isReduceMotionEnabled, window != nil else {
      place()
      return
    }
    let timing = UISpringTimingParameters(
      mass: 1, stiffness: 460, damping: 2 * sqrt(460),
      initialVelocity: .init(
        dx: normalized(velocity.x, target.midX - source.midX),
        dy: normalized(velocity.y, target.midY - source.midY)))
    let a = UIViewPropertyAnimator(duration: 0, timingParameters: timing)
    a.addAnimations { self.place() }
    a.addCompletion { [weak self, weak a] _ in if self?.animator === a { self?.animator = nil } }
    animator = a
    a.startAnimation()
  }
  func dock(_ side: CGFloat) {
    edge = side
    folded = true
    settle()
  }
  @objc func tap() {
    if folded {
      folded = false
    } else {
      preferred = nil
      edge = nil
    }
    settle()
  }
  @objc private func drag(_ g: GripPan) {
    switch g.state {
    case .began:
      if animator != nil {
        interrupt()
        heldWidth = glass.bounds.width
      }
      dragStart = glass.center
      dragPoint = dragStart
      fallthrough
    case .changed, .ended:
      guard let start = dragStart, bounds.width > 0 else { return }
      let d = g.movement(in: self)
      let p = CGPoint(x: start.x + d.x, y: start.y + d.y)
      dragPoint = p
      if g.state == .ended {
        preferred = CGPoint(
          x: min(1, max(0, p.x / bounds.width)), y: min(1, max(0, p.y / bounds.height)))
        if folded {
          edge = p.x < bounds.midX ? 0 : 1
        } else if d.x >= 16 && p.x + glass.bounds.width / 2 >= bounds.maxX - 18 {
          edge = 1
        } else if d.x <= -16 && p.x - glass.bounds.width / 2 <= 18 {
          edge = 0
        } else {
          edge = nil
        }
        folded = edge != nil
        dragStart = nil
        dragPoint = nil
        heldWidth = nil
        settle(g.velocity(in: self))
      } else {
        place()
      }
    case .cancelled, .failed:
      dragStart = nil
      dragPoint = nil
      heldWidth = nil
      settle()
    default: break
    }
  }
}
