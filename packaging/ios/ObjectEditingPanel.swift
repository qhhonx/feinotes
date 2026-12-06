import SwiftUI
import UIKit

/// Shared shell for native document-object properties and atomic drafts.
/// The route owns the space above the keyboard. Only the controls scroll.
@MainActor
class FeiObjectEditingPanel: UIViewController {
    let connection = PanelConnection()
    private var height:CGFloat = 220
    var editingHeight:CGFloat {height + (viewIfLoaded?.safeAreaInsets.bottom ?? 0)}
    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        let host = UIHostingController(rootView: ApprovedPanel(connection:connection))
        addChild(host)
        host.safeAreaRegions = []
        host.view.translatesAutoresizingMaskIntoConstraints=false
        view.addSubview(host.view)
        NSLayoutConstraint.activate([host.view.leadingAnchor.constraint(equalTo:view.leadingAnchor),host.view.trailingAnchor.constraint(equalTo:view.trailingAnchor),host.view.topAnchor.constraint(equalTo:view.topAnchor),host.view.bottomAnchor.constraint(equalTo:view.safeAreaLayoutGuide.bottomAnchor)])
        host.didMove(toParent:self)
        connection.height = { [weak self] h in
            guard let self,h.isFinite,h > 0,abs(height-h)>0.5 else{return}
            height=h
            EditorHost.active?.updateObjectPanelHeight(self,height:editingHeight)
        }
        connection.undo = { EditorHost.active?.navigationCoordinator?.undoPanelEdit() }
    }
    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        if let h = EditorHost.active?.availablePanelViewportHeight ?? navigationController?.parent?.view.bounds.height,
           h > 0 {
            EditorHost.active?.fitSearchResults(self, compact: connection.route == .language, available: h)
            if abs(connection.viewportHeight - h) > 1 {
                connection.viewportHeight = h
                connection.objectWillChange.send()
            }
        }
    }
}
