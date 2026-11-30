// SPDX-License-Identifier: MIT
// Copyright 2026 Fei Notes contributors. See LICENSES.md.
import UIKit

private struct SyncDiagnosticsRequest: Decodable, Sendable {
    let title: String
    let description: String
    let name: String
    let text: String
    let done: String
    let share: String
    let failure: String
}

@_cdecl("fei_ios_diagnostics_system_version")
func feiIOSDiagnosticsSystemVersion() -> UnsafeMutablePointer<CChar>? {
    let version = ProcessInfo.processInfo.operatingSystemVersion
    return strdup("\(version.majorVersion).\(version.minorVersion).\(version.patchVersion)")
}

@_cdecl("fei_ios_sync_diagnostics_preview")
func feiIOSSyncDiagnosticsPreview(_ json: UnsafePointer<CChar>) {
    guard let request = try? JSONDecoder().decode(SyncDiagnosticsRequest.self,from: Data(String(cString: json).utf8)) else { return }
    Task { @MainActor in
        guard let host = EditorHost.active,
              let window = host.navigationController?.topViewController?.viewIfLoaded?.window
                ?? host.navigationController?.viewIfLoaded?.window ?? host.viewIfLoaded?.window,
              let root = window.rootViewController else { return }
        var presenter = root
        while let next = presenter.presentedViewController { presenter = next }
        guard !(presenter is UIAlertController),
              !((presenter as? UINavigationController)?.topViewController is SyncDiagnosticsPreview),
              !presenter.isBeingDismissed else { return }
        host.view.endEditing(true)

        let preview = SyncDiagnosticsPreview(request)
        let navigation = UINavigationController(rootViewController: preview)
        navigation.overrideUserInterfaceStyle = host.navigationCoordinator?.interfaceAppearance ?? .unspecified
        navigation.modalPresentationStyle = presenter.traitCollection.horizontalSizeClass == .regular ? .formSheet : .pageSheet
        navigation.sheetPresentationController?.detents = [.large()]
        navigation.sheetPresentationController?.prefersGrabberVisible = true
        presenter.present(navigation,animated: true)
    }
}

@MainActor
private final class SyncDiagnosticsPreview: UIViewController {
    private let request: SyncDiagnosticsRequest

    init(_ request: SyncDiagnosticsRequest) {
        self.request = request
        super.init(nibName: nil,bundle: nil)
    }
    required init?(coder: NSCoder) { fatalError() }

    override func viewDidLoad() {
        super.viewDidLoad()
        title = request.title
        view.backgroundColor = .systemBackground
        navigationItem.leftBarButtonItem = UIBarButtonItem(title: request.done,image: nil,
            primaryAction: UIAction { [weak self] _ in self?.dismiss(animated: true) })
        navigationItem.leftBarButtonItem?.accessibilityIdentifier = "fei.sync-diagnostics.done"
        let share = UIBarButtonItem(systemItem: .action,primaryAction: UIAction { [weak self] _ in self?.share() })
        share.accessibilityLabel = request.share
        share.accessibilityIdentifier = "fei.sync-diagnostics.share"
        navigationItem.rightBarButtonItem = share

        let intro = UILabel()
        intro.text = request.description
        intro.font = .preferredFont(forTextStyle: .subheadline)
        intro.adjustsFontForContentSizeCategory = true
        intro.textColor = .secondaryLabel
        intro.numberOfLines = 0
        intro.accessibilityIdentifier = "fei.sync-diagnostics.description"

        let text = UITextView()
        text.text = request.text
        text.font = UIFontMetrics(forTextStyle: .footnote).scaledFont(for: .monospacedSystemFont(ofSize: 13,weight: .regular))
        text.adjustsFontForContentSizeCategory = true
        text.backgroundColor = .secondarySystemGroupedBackground
        text.textColor = .label
        text.isEditable = false
        text.accessibilityIdentifier = "fei.sync-diagnostics.text"

        let stack = UIStackView(arrangedSubviews: [intro,text])
        stack.axis = .vertical
        stack.spacing = 12
        stack.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(stack)
        let safe = view.safeAreaLayoutGuide
        let margin = view.layoutMarginsGuide
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: safe.topAnchor,constant: 12),
            stack.bottomAnchor.constraint(equalTo: safe.bottomAnchor,constant: -12),
            stack.leadingAnchor.constraint(equalTo: margin.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: margin.trailingAnchor),
        ])
        intro.setContentCompressionResistancePriority(.required,for: .vertical)
    }

    private func share() {
        guard presentedViewController == nil else { return }
        let manager = FileManager.default
        let folder = manager.temporaryDirectory.appending(path: "FeiNotesExports",directoryHint: .isDirectory)
            .appending(path: UUID().uuidString,directoryHint: .isDirectory)
        let url = folder.appending(path: request.name,directoryHint: .notDirectory)
        do {
            try manager.createDirectory(at: folder,withIntermediateDirectories: true)
            try Data(request.text.utf8).write(to: url,options: .atomic)
            FeiFileExporter.shared.shareFromPreview(url,from: self) { [weak self] in self?.showFailure() }
        } catch {
            try? manager.removeItem(at: folder)
            showFailure()
        }
    }

    private func showFailure() {
        guard presentedViewController == nil,viewIfLoaded?.window != nil else { return }
        let alert = UIAlertController(title: request.failure,message: nil,preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: request.done,style: .default))
        present(alert,animated: true)
    }
}
