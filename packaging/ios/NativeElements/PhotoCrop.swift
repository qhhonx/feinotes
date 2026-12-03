import SwiftUI

public struct CropGrip: View {
  public enum Position: Int {
    case topLeft, topRight, bottomLeft, bottomRight, left, right, top, bottom
    static let edges: [Self] = [.left, .right, .top, .bottom]
    static let corners: [Self] = [.topLeft, .topRight, .bottomLeft, .bottomRight]
  }
  public static let scrim = Color.black.opacity(0.58)
  let position: Position
  public init(_ position: Position) { self.position = position }
  public var body: some View {
    Group {
      switch position {
      case .left, .right: Capsule().fill(.white).frame(width: 4, height: 14)
      case .top, .bottom: Capsule().fill(.white).frame(width: 14, height: 4)
      default:
        Path { path in
          let right = position == .topRight || position == .bottomRight
          let bottom = position == .bottomLeft || position == .bottomRight
          path.move(to: CGPoint(x: right ? 2 : 12, y: 7))
          path.addLine(to: CGPoint(x: 7, y: 7))
          path.addLine(to: CGPoint(x: 7, y: bottom ? 2 : 12))
        }.stroke(.white, style: StrokeStyle(lineWidth: 4, lineCap: .round))
          .frame(width: 14, height: 14)
      }
    }.shadow(color: .black.opacity(0.65), radius: 1.5)
  }
}
