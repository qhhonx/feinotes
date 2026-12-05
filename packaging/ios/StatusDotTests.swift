import XCTest
import UIKit
@testable import FeiNotes

@MainActor
final class StatusDotTests: XCTestCase {
    private func display(_ controller: UIViewController) throws -> UIWindow {
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let original = scene.keyWindow
        let window = UIWindow(windowScene: scene)
        window.rootViewController = controller
        window.makeKeyAndVisible()
        window.layoutIfNeeded()
        addTeardownBlock { @MainActor in
            window.isHidden = true
            original?.makeKey()
        }
        return window
    }

    func testOnlineAndReplyMarksUseTheirOwnTopTrailingAnchor() throws {
        let root = UIViewController()
        let navigation = FeiDocumentNavigationBar.navigationController(root: root)
        let online = FeiMarkedBarItem(image: UIImage(systemName: "person.2"), style: .plain, target: nil, action: nil)
        let replies = FeiMarkedBarItem(image: UIImage(systemName: "text.bubble"), style: .plain, target: nil, action: nil)
        online.mark = .online
        replies.mark = .unread
        for item in [online, replies] { item.markTint = .systemOrange }
        root.navigationItem.rightBarButtonItems = [online, replies]
        let window = try display(navigation)
        let bar = navigation.navigationBar
        bar.setNeedsLayout()
        window.layoutIfNeeded()
        let marks = bar.subviews.compactMap { $0 as? FeiBarMark }
        XCTAssertEqual(marks.count, 2)
        for (item, kind) in [(online, FeiBarMark.Kind.online), (replies, .unread)] {
            let mark = try XCTUnwrap(marks.first { $0.kind == kind })
            let bounds = try XCTUnwrap(item.frame(in: bar))
            XCTAssertEqual(mark.bounds.size, CGSize(width: 4, height: 4))
            XCTAssertEqual(mark.frame.midY, bounds.midY - 9, accuracy: 0.5)
            XCTAssertGreaterThan(mark.frame.midX, bounds.midX)
            XCTAssertEqual(mark.backgroundColor, UIColor.systemOrange)
        }
        replies.mark = nil
        bar.layoutIfNeeded()
        XCTAssertEqual(bar.subviews.compactMap { ($0 as? FeiBarMark)?.kind }, [.online])
    }

    func testOnlyVisibleRepliesInExpandedThreadsAreAcknowledged() throws {
        typealias State = FeiCommentsController.State
        let messages = (0..<40).map { i in
            State.Thread.Message(id: String(i), text: "Message \(i)", time: 1, mine: false,
                                 unread: i > 0, new_reply: i > 0, edited: false, author: "Reviewer")
        }
        let thread = State.Thread(id: "thread", quote: "Review", resolved: false, locatable: true, messages: messages)
        func controller(contextual: Bool) -> FeiCommentsController {
            FeiCommentsController(State(serial: 1, current: nil, writable: false, new_quote: nil, threads: [thread],
                compose: nil, labels: [:], contextual: contextual, source: nil, resolved: false))
        }
        let list = controller(contextual: false)
        let window = try display(UINavigationController(rootViewController: list))
        let first = list.visibleUnreadReplies
        XCTAssertTrue(first.contains("1"))
        XCTAssertFalse(first.contains("0"))
        XCTAssertFalse(first.contains("39"))
        list.tableView.scrollToRow(at: IndexPath(row: 39, section: 0), at: .bottom, animated: false)
        list.tableView.layoutIfNeeded()
        XCTAssertTrue(list.visibleUnreadReplies.contains("39"))
        XCTAssertFalse(list.visibleUnreadReplies.contains("1"))
        let collapsed = controller(contextual: true)
        window.rootViewController = UINavigationController(rootViewController: collapsed)
        window.layoutIfNeeded()
        XCTAssertTrue(collapsed.visibleUnreadReplies.isEmpty)
    }
}
