import UIKit
import UniformTypeIdentifiers

@MainActor
final class FeiObjectForm: FeiObjectEditingPanel {
    struct Request: Decodable {
        struct Field: Decodable, Equatable {
            struct Option: Decodable, Equatable { let value: String; let title: String; let swatch: [CGFloat]? }
            let key: String; let title: String; let kind: String; let value: String
            let swatch: [CGFloat]?
            let options: [Option]?
            let value_title: String?
            let max_length: Int?
            let offset: Int?
            let date_mode: String?
            let enabled: Bool?
            let minimum: Float?; let maximum: Float?
            let path: String?; let rect: [CGFloat]?
            let search_key: String?; let search_text: String?; let search_placeholder: String?
        }
        let serial: UInt64; let kind: String; let title: String
        let live: Bool; let save: String; let cancel: String; let done: String
        let fields: [Field]
        let file_name: String?
        let error: String?
        let initial: String?
    }
    private static weak var active: FeiObjectForm?
    private static var generation: UInt64 = 0
    private var request: Request
    var inputReturn:(()->Void)?
    private var waiting=false
    private var language=false
    init(_ request:Request) {self.request=request;super.init(nibName:nil,bundle:nil)}
    required init?(coder:NSCoder){fatalError("init(coder:) has not been implemented")}
    override func viewDidLoad(){
        super.viewDidLoad()
        language=request.initial=="language"
        connection.edit={ [weak self] key,value in self?.send("object-edit",key:key,value:value) }
        connection.objectAction={ [weak self] key,value in self?.send("object-action",key:key,value:value) }
        connection.go={ [weak self] route in
            guard let self else{return}
            if route == .crop {send("object-action",key:"crop",value:"");return}
            language = route == .language;connection.query="";update(request)
        }
        connection.back={ [weak self] in guard let self else{return};language=false;connection.query="";update(request) }
        connection.save={ [weak self] in self?.finish("object-submit") }
        connection.close={ [weak self] in guard let self else{return};finish(request.live ? "object-submit":"object-close") }
        update(request)
    }
    private func update(_ next:Request) {
        request=next
        if next.error?.isEmpty == false {waiting=false}
        connection.refreshObject(next,language:language)
        connection.canSave = !waiting && (connection.route != .crop || connection.photo != nil)
        updateUndoAvailability()
    }
    func updateUndoAvailability(){let value=EditorHost.active?.panelCanUndo==true;if connection.canUndo != value {connection.canUndo=value}}
    private func finish(_ action:String){guard !waiting else{return};waiting=true;view.endEditing(true);send(action)}
    private func send(_ action: String, key: String? = nil, value: String? = nil) {
        var command: [String: Any] = ["action":action,"selection_serial":request.serial]
        if let key,let value,let data = try? JSONSerialization.data(withJSONObject: ["key":key,"value":value]) { command["value"] = String(data: data,encoding: .utf8) }
        guard let data = try? JSONSerialization.data(withJSONObject: command),let json = String(data: data,encoding: .utf8) else { return }
        DispatchQueue.main.async { json.withCString { fei_ios_command($0) } }
    }
    var handoffPage:String? {language ? "language" : request.kind=="image-crop" ? "crop":nil}
    static func enqueue(_ request: Request) {
        let resumeLanguage = EditorHost.handoffPanelPage == "language"
        let returnInput = EditorHost.handoffPanelReturn
        generation &+= 1
        let current = generation
        DispatchQueue.main.async {
            guard generation == current else { return }
            if let active,active.request.serial == request.serial,
               let nav = active.navigationController,
               active.request.kind == request.kind && active.request.live == request.live && (nav.presentingViewController != nil || nav === EditorHost.active?.editingPanel) {
                active.update(request); return
            }
            let previousControls = EditorHost.active?.editingPanel?.topViewController as? FeiEditorControls
            let restore = active?.inputReturn ?? EditorHost.active?.navigationCoordinator?.captureEditorInputReturn(force:returnInput || previousControls?.returnsInput == true)
            if let nav = active?.navigationController,nav === EditorHost.active?.editingPanel { EditorHost.active?.removeEditingPanel(nav) }
            guard let host = EditorHost.active?.navigationController?.topViewController else { return }
            host.view.endEditing(true)
            let present = {
                guard generation == current else { return }
                let controller = FeiObjectForm(request)
                if resumeLanguage,request.fields.contains(where:{ $0.key == "language" }) {
                    controller.loadViewIfNeeded()
                    controller.language=true;controller.update(request)
                }
                controller.inputReturn = restore
                active = controller
                let navigation = UINavigationController(rootViewController: controller)
                navigation.overrideUserInterfaceStyle = EditorHost.active?.navigationCoordinator?.interfaceAppearance ?? .unspecified
                navigation.view.tintColor = host.view.tintColor
                navigation.setNavigationBarHidden(true,animated:false)
                if EditorHost.active?.attachEditingPanel(navigation) == true {
                    return
                }
                // A stale route must not apply edits to another note.
                controller.send("object-close")
            }
            if let previous = host.presentedViewController { previous.dismiss(animated: true,completion: present) } else { present() }
        }
    }
    static func dismissCurrent() {
        generation &+= 1
        let current = generation
        DispatchQueue.main.async {
            guard generation == current else { return }
            let restore = active?.waiting == true ? active?.inputReturn : nil
            if let nav = active?.navigationController,nav === EditorHost.active?.editingPanel {
                if active?.waiting == true { EditorHost.active?.dismissEditingPanel(nav) { restore?() } }
                else { EditorHost.active?.removeEditingPanel(nav) }
            }
            else { active?.dismiss(animated: true) { restore?() } }
            active = nil
        }
    }
}

@_cdecl("fei_ios_present_object_form")
@MainActor
func feiIOSPresentObjectForm(_ json: UnsafePointer<CChar>) {
    guard let request = try? JSONDecoder().decode(FeiObjectForm.Request.self,from: Data(String(cString: json).utf8)) else { return }
    FeiObjectForm.enqueue(request)
}
@_cdecl("fei_ios_dismiss_object_form")
@MainActor
func feiIOSDismissObjectForm() { FeiObjectForm.dismissCurrent() }
