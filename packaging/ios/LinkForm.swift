import UIKit

@MainActor
final class FeiLinkForm: FeiObjectEditingPanel, UIAdaptivePresentationControllerDelegate {
    struct Request: Decodable {
        let serial: UInt64
        let title: String
        let save: String
        let cancel: String
        let text_label: String
        let url_label: String
        let text: String
        let url: String
        let text_editable: Bool
        let remove: String?
    }
    private static weak var active: FeiLinkForm?
    private static var generation: UInt64 = 0
    private let request: Request
    private var restoreEditorInput:(()->Void)?
    private var waiting=false
    init(_ request: Request) {self.request=request;super.init(nibName:nil,bundle:nil)}
    required init?(coder:NSCoder){fatalError("init(coder:) has not been implemented")}
    override func viewDidLoad(){
        super.viewDidLoad();connection.route = .link
        connection.v.name=request.text;connection.v.url=request.url
        connection.allowRemoveLink=request.remove != nil
        connection.editableLinkText=request.text_editable
        connection.close={ [weak self] in self?.send("link-cancel") }
        connection.save={ [weak self] in self?.save() }
        connection.edit={ [weak self] _,_ in self?.changed() }
        changed()
    }
    private func changed(){connection.canSave = !waiting && (request.remove != nil || !connection.v.url.trimmingCharacters(in:.whitespacesAndNewlines).isEmpty);connection.objectWillChange.send()}
    private func save() {
        guard connection.canSave else{return}
        let v=connection.v
        if request.remove != nil && v.url.trimmingCharacters(in:.whitespacesAndNewlines).isEmpty {send("link-remove");return}
        guard let data=try? JSONSerialization.data(withJSONObject:["text":v.name,"url":v.url]) else{return}
        send("link-submit",value:String(decoding:data,as:UTF8.self))
    }
    private func send(_ action: String, value: String? = nil) {
        guard !waiting else { return }
        waiting = true
        changed()
        var command: [String: Any] = ["action":action,"selection_serial":request.serial]
        if let value { command["value"] = value }
        guard let data = try? JSONSerialization.data(withJSONObject: command),let json = String(data: data,encoding: .utf8) else { return }
        json.withCString { fei_ios_command($0) }
    }
    static func enqueue(_ request: Request) {
        generation &+= 1
        let current = generation
        DispatchQueue.main.async {
            guard generation == current,let host = EditorHost.active?.navigationController?.topViewController else { return }
            let editor = EditorHost.active
            let panel = editor?.editingPanel
            let controls = panel?.topViewController as? FeiEditorControls
            let restore = active?.restoreEditorInput ?? editor?.navigationCoordinator?.captureEditorInputReturn(force: controls?.returnsInput == true || EditorHost.handoffPanelReturn)
            if let panel, controls != nil { editor?.removeEditingPanel(panel) }
            let present = {
                guard generation == current else { return }
                let controller = FeiLinkForm(request)
                controller.restoreEditorInput = restore
                active = controller
                let navigation = UINavigationController(rootViewController: controller)
                navigation.setNavigationBarHidden(true,animated:false)
                navigation.overrideUserInterfaceStyle = editor?.navigationCoordinator?.interfaceAppearance ?? .unspecified
                navigation.view.tintColor = host.view.tintColor
                host.view.endEditing(true)
                if editor?.attachEditingPanel(navigation) == true {
                    controller.loadViewIfNeeded()
                } else { controller.send("link-cancel") }
            }
            if let previous = host.presentedViewController { previous.dismiss(animated: true,completion: present) } else { present() }
        }
    }
    static func dismissCurrent() {
        generation &+= 1
        guard let controller = active else { return }
        active = nil
        let restore = controller.waiting ? controller.restoreEditorInput : nil
        if let nav = controller.navigationController, nav === EditorHost.active?.editingPanel {
            if controller.waiting { EditorHost.active?.dismissEditingPanel(nav) { restore?() } }
            else { EditorHost.active?.removeEditingPanel(nav) }
        }
    }
    func presentationControllerDidDismiss(_ presentationController: UIPresentationController) { send("link-cancel") }
    static func fail(_ serial: UInt64, message: String) {
        guard let active,active.request.serial == serial else { return }
        active.waiting = false
        active.changed()
        active.connection.error=message
    }
}

@_cdecl("fei_ios_present_link_form")
@MainActor
func feiIOSPresentLinkForm(_ json: UnsafePointer<CChar>) {
    guard let request = try? JSONDecoder().decode(FeiLinkForm.Request.self,from: Data(String(cString: json).utf8)) else { return }
    FeiLinkForm.enqueue(request)
}
@_cdecl("fei_ios_dismiss_link_form")
@MainActor
func feiIOSDismissLinkForm() { FeiLinkForm.dismissCurrent() }
@_cdecl("fei_ios_link_error")
@MainActor
func feiIOSLinkError(_ serial: UInt64,_ message: UnsafePointer<CChar>) { FeiLinkForm.fail(serial,message: String(cString: message)) }
