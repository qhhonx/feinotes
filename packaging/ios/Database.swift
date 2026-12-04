// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.
import SwiftUI
import UIKit

struct FeiDatabase: Decodable, Equatable, Sendable {
    struct Choice: Decodable, Equatable, Identifiable, Sendable { let id: UInt64, name: String }
    struct Field: Decodable, Equatable, Identifiable, Sendable {
        let id: UInt64, name: String, type: String, editable: Bool, single: Bool, options: [Choice]
    }
    struct Cell: Decodable, Equatable, Sendable {
        let field: UInt64, display: String, input: String, token: String
    }
    struct Row: Decodable, Equatable, Identifiable, Sendable {
        let id: UInt64, title: String, cells: [Cell]
    }
    struct Grid: Decodable, Equatable, Identifiable, Sendable {
        let id: UInt64, table: UInt64, name: String, tableName: String, kind: String, fields: [Field], rows: [Row]
    }
    let modeAllowed: Bool?, writable: Bool, views: [Grid]
}

private struct DatabaseEdit: Identifiable {
    var id: UInt64 { field.id }
    let table: UInt64, row: UInt64, field: FeiDatabase.Field, cell: FeiDatabase.Cell
}

private final class DatabaseTextView: UITextView {
    var advance: ((Int) -> Void)?
    var confirmEdit: (() -> Void)?
    override var keyCommands: [UIKeyCommand]? {
        let commands = ["s", "\r"].map { key in
            let item = UIKeyCommand(input: key,modifierFlags: .command,action: #selector(confirmValue))
            item.wantsPriorityOverSystemBehavior = true
            return item
        }
        let traversal: [UIKeyCommand] = advance == nil ? [] : [UIKeyModifierFlags(), .shift].map { flags in
            let key = UIKeyCommand(input: "\t", modifierFlags: flags, action: #selector(traverse(_:)))
            key.wantsPriorityOverSystemBehavior = true
            return key
        }
        let all = UIKeyCommand(input: "a",modifierFlags: .command,action: #selector(selectContents))
        all.wantsPriorityOverSystemBehavior = true
        return [all] + traversal + commands + (super.keyCommands ?? [])
    }
    override func pressesBegan(_ presses: Set<UIPress>,with event: UIPressesEvent?) {
        if let advance, markedTextRange == nil, let key = presses.compactMap(\.key).first(where: { $0.keyCode == .keyboardTab }),
           key.modifierFlags.intersection([.command,.control,.alternate]).isEmpty {
            advance(key.modifierFlags.contains(.shift) ? -1 : 1)
            return
        }
        if markedTextRange == nil, presses.contains(where: {
            $0.key?.keyCode == .keyboardA && $0.key?.modifierFlags.intersection([.command,.shift,.control,.alternate]) == .command
        }) {
            selectContents()
            return
        }
        let confirm = presses.contains { press in
            guard let key = press.key, key.modifierFlags.contains(.command) else { return false }
            return key.keyCode == .keyboardS || key.keyCode == .keyboardReturnOrEnter || key.keyCode == .keypadEnter
        }
        if confirm && markedTextRange == nil { confirmValue() }
        else { super.pressesBegan(presses,with: event) }
    }
    @objc private func selectContents() {
        if markedTextRange == nil { selectAll(nil) }
    }
    @objc private func traverse(_ key: UIKeyCommand) {
        if markedTextRange == nil { advance?(key.modifierFlags.contains(.shift) ? -1 : 1) }
    }
    @objc private func confirmValue() {
        if markedTextRange == nil { confirmEdit?() }
    }
}

private struct DatabaseTextInput: UIViewRepresentable {
    @Binding var value: String
    let name: String
    let numeric: Bool
    var advance: ((Int) -> Void)? = nil
    let confirm: () -> Void

    final class Coordinator: NSObject, UITextViewDelegate {
        var value: Binding<String>
        init(_ value: Binding<String>) { self.value = value }
        func textViewDidChange(_ textView: UITextView) { value.wrappedValue = textView.text }
    }
    func makeCoordinator() -> Coordinator { Coordinator($value) }
    func makeUIView(context: Context) -> DatabaseTextView {
        let view = DatabaseTextView()
        view.text = value
        view.font = .preferredFont(forTextStyle: .body)
        view.adjustsFontForContentSizeCategory = true
        view.backgroundColor = .clear
        view.isScrollEnabled = false
        view.textContainer.lineFragmentPadding = 0
        view.accessibilityIdentifier = "fei.database.input"
        view.delegate = context.coordinator
        DispatchQueue.main.async { [weak view] in view?.becomeFirstResponder() }
        return view
    }
    func updateUIView(_ view: DatabaseTextView,context: Context) {
        context.coordinator.value = $value
        // UIKit owns the insertion point and marked text throughout a live edit.
        if !view.isFirstResponder && view.text != value { view.text = value }
        view.accessibilityLabel = name
        view.keyboardType = numeric ? .numbersAndPunctuation : .default
        view.advance = advance
        view.confirmEdit = confirm
    }
    func sizeThatFits(_ proposal: ProposedViewSize,uiView: DatabaseTextView,context: Context) -> CGSize? {
        guard let width = proposal.width else { return nil }
        let size = uiView.sizeThatFits(CGSize(width: width,height: .greatestFiniteMagnitude))
        return CGSize(width: width,height: max(44,size.height))
    }
}

private struct DatabaseForm: View {
    let edit: DatabaseEdit, english: Bool
    let save: (String,String) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var input: String
    @State private var pending: String?
    @State private var rejected = false

    private func submit() {
        guard pending == nil, input != edit.cell.input else { return }
        let request = UUID().uuidString
        pending = request
        rejected = false
        save(input,request)
    }

    init(_ edit: DatabaseEdit, english: Bool, save: @escaping (String,String) -> Void) {
        self.edit = edit
        self.english = english
        self.save = save
        _input = State(initialValue: edit.cell.input)
    }
    var body: some View {
        NavigationStack {
            Form {
                switch edit.field.type {
                case "checkbox":
                    Toggle(edit.field.name,isOn: Binding(get: { input == "true" },set: { input = $0 ? "true" : "false" }))
                case "single_select", "multi_select", "person", "link":
                    ForEach(edit.field.options) { option in
                        let id = String(option.id)
                        let selected = input.split(separator: ",").map(String.init)
                        Button {
                            let next = selected.contains(id) ? selected.filter { $0 != id } : (edit.field.single ? [id] : selected + [id])
                            input = next.joined(separator: ",")
                        } label: {
                            HStack {
                                Text(option.name).foregroundStyle(.primary)
                                Spacer()
                                if selected.contains(id) { Image(systemName: "checkmark") }
                            }
                        }.accessibilityAddTraits(selected.contains(id) ? .isSelected : [])
                    }
                default:
                    DatabaseTextInput(value: $input,name: edit.field.type == "date" ? "YYYY-MM-DD" : edit.field.name,
                                      numeric: ["currency","progress","number","rating"].contains(edit.field.type)) {
                        submit()
                    }
                }
                if rejected { Text(english ? "Review the value or reopen this field." : "请检查输入的值，或重新打开该字段。") }
            }.disabled(pending != nil).navigationTitle(edit.field.name).navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) { Button(english ? "Cancel" : "取消") { dismiss() }.disabled(pending != nil) }
                    ToolbarItem(placement: .confirmationAction) {
                        Button(english ? "Save" : "保存") { submit() }
                            .disabled(pending != nil || input == edit.cell.input)
                    }
                }
        }.interactiveDismissDisabled(pending != nil)
            .onReceive(NotificationCenter.default.publisher(for: databaseResult)) { note in
                guard let request = note.object as? String, request == pending else { return }
                pending = nil
                if note.userInfo?["accepted"] as? Bool == true { dismiss() }
                else { rejected = true }
            }.presentationDetents([.medium,.large])
    }
}

private struct CellAddress: Equatable, Hashable {
    let row: UInt64, field: UInt64
}

private let databaseResult = Notification.Name("FeiDatabaseWriteResult")

@_cdecl("fei_ios_database_result")
func feiDatabaseResult(_ pointer: UnsafePointer<CChar>, _ accepted: Bool) {
    let request = String(cString: pointer)
    DispatchQueue.main.async {
        NotificationCenter.default.post(name: databaseResult, object: request, userInfo: ["accepted": accepted])
    }
}

private struct DatabaseGrid: View {
    let grid: FeiDatabase.Grid, writable: Bool, english: Bool, visible: Bool
    @Binding var focus: CellAddress?
    @Binding var editing: Bool
    let openDetail: (UInt64) -> Void
    let save: (DatabaseEdit,String,String) -> Void
    @State private var draft: DatabaseEdit?
    @State private var input = ""
    @State private var chooser: DatabaseEdit?
    @State private var request: String?
    @State private var afterSave: CellAddress?
    @State private var rejected = false
    @ScaledMetric private var columnWidth: CGFloat = 158

    private func address(_ item: DatabaseEdit) -> CellAddress {
        CellAddress(row: item.row,field: item.field.id)
    }
    private func item(at target: CellAddress) -> DatabaseEdit? {
        guard let field = grid.fields.first(where: { $0.id == target.field }),
              let row = grid.rows.first(where: { $0.id == target.row }),
              let cell = row.cells.first(where: { $0.field == field.id }) else { return nil }
        return DatabaseEdit(table: grid.table,row: row.id,field: field,cell: cell)
    }
    private func begin(_ item: DatabaseEdit) {
        focus = address(item)
        guard writable && item.field.editable else { return }
        switch item.field.type {
        case "single_select","multi_select","person","link","checkbox":
            chooser = item
        default:
            input = item.cell.input
            draft = item
            rejected = false
            editing = true
        }
    }
    private func finish(_ next: CellAddress?) {
        draft = nil
        editing = false
        request = nil
        rejected = false
        if let next, let item = item(at: next) { begin(item) }
    }
    private func commit(next: CellAddress? = nil) {
        guard let draft, request == nil, writable else { return }
        if input == draft.cell.input { finish(next); return }
        let id = UUID().uuidString
        request = id
        afterSave = next
        save(draft,input,id)
    }
    private func adjacent(_ step: Int) -> CellAddress? {
        guard let focus,
              let ri = grid.rows.firstIndex(where: { $0.id == focus.row }),
              let fi = grid.fields.firstIndex(where: { $0.id == focus.field }) else { return nil }
        let count = grid.fields.count
        var index = ri * count + fi + step
        while (0..<grid.rows.count * count).contains(index) {
            let field = grid.fields[index % count]
            if field.editable { return CellAddress(row: grid.rows[index / count].id,field: field.id) }
            index += step
        }
        return nil
    }
    private func tap(_ item: DatabaseEdit) {
        guard request == nil else { return }
        if draft != nil { commit(next: address(item)) }
        else { begin(item) }
    }
    var body: some View {
        VStack(spacing: 0) {
            if let focus {
                HStack {
                    if let field = grid.fields.first(where: { $0.id == focus.field }) {
                        Text(field.name).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    }
                    if draft != nil {
                        Button { finish(nil) } label: { Image(systemName: "xmark") }
                            .accessibilityLabel(english ? "Cancel" : "取消")
                        Button { commit(next: adjacent(1)) } label: { Image(systemName: "arrow.right.to.line") }
                            .accessibilityLabel(english ? "Next field" : "下一字段")
                        Button { commit() } label: { Image(systemName: "checkmark") }
                            .accessibilityLabel(english ? "Save" : "保存").accessibilityIdentifier("fei.database.grid.save")
                    }
                    if rejected { Text(english ? "Review value or reopen field" : "请检查值或重新打开字段").font(.caption) }
                    Spacer()
                    Button {
                        finish(nil)
                        openDetail(focus.row)
                    } label: { Label(english ? "Details" : "记录详情",systemImage: "list.bullet.rectangle") }
                        .disabled(draft != nil && input != draft?.cell.input)
                        .accessibilityIdentifier("fei.database.grid.detail")
                }.buttonStyle(.borderless).controlSize(.regular).padding(.horizontal).frame(minHeight: 44).disabled(request != nil)
            }
            GeometryReader { geometry in
                ScrollViewReader { reader in
                    ScrollView([.horizontal,.vertical]) {
                        LazyVStack(alignment: .leading,spacing: 0) {
                            Section {
                                ForEach(grid.rows) { row in
                                    HStack(spacing: 0) {
                                        ForEach(grid.fields) { field in
                                            if let cell = row.cells.first(where: { $0.field == field.id }) {
                                                let item = DatabaseEdit(table: grid.table,row: row.id,field: field,cell: cell)
                                                gridCell(item).id(address(item))
                                            }
                                        }
                                    }
                                    Divider()
                                }
                            } header: {
                                HStack(spacing: 0) {
                                    ForEach(grid.fields) { f in
                                        Text(f.name).font(.subheadline.bold()).lineLimit(1).padding(.horizontal,8)
                                            .frame(width: columnWidth, height: 44, alignment: .leading)
                                    }
                                }.background(Color(uiColor: .secondarySystemBackground))
                            }
                        }
                    }.accessibilityIdentifier("fei.database.grid")
                        .onChange(of: focus) { _, value in if let value { reader.scrollTo(value,anchor: .center) } }
                        .onChange(of: geometry.size) { _, _ in if let focus { reader.scrollTo(focus,anchor: .center) } }
                        .onChange(of: visible) { _, shown in if shown, let focus { reader.scrollTo(focus,anchor: .center) } }
                        .onAppear { if let focus { reader.scrollTo(focus,anchor: .center) } }
                }
            }
        }.sheet(item: $chooser) { item in DatabaseForm(item,english: english) { save(item,$0,$1) } }
            .onReceive(NotificationCenter.default.publisher(for: databaseResult)) { note in
                guard let id = note.object as? String, request == id else { return }
                request = nil
                if note.userInfo?["accepted"] as? Bool == true { finish(afterSave) }
                else { rejected = true }
                afterSave = nil
            }
            .onChange(of: writable) { _, allowed in
                if !allowed { chooser = nil; finish(nil) }
            }
    }

    @ViewBuilder private func gridCell(_ item: DatabaseEdit) -> some View {
        let key = address(item)
        let selected = focus == key
        Group {
            if let draft, address(draft) == key {
                DatabaseTextInput(value: $input,name: item.field.name,numeric: ["currency","progress","number","rating"].contains(item.field.type),
                                  advance: { commit(next: adjacent($0)) },confirm: { commit() })
                    .disabled(request != nil).padding(.horizontal,8)
            } else {
                Button { tap(item) } label: {
                    Text(item.cell.display.isEmpty ? "—" : item.cell.display).foregroundStyle(.primary).lineLimit(2)
                        .padding(.horizontal,8).frame(maxWidth: .infinity,minHeight: 44,alignment: .leading).contentShape(Rectangle())
                }.buttonStyle(.plain)
                    .accessibilityLabel(item.field.name + ", " + item.cell.display)
                    .accessibilityAddTraits(selected ? .isSelected : [])
                    .accessibilityIdentifier("fei.database.cell.\(item.row).\(item.field.id)")
            }
        }.frame(width: columnWidth,alignment: .leading)
            .overlay(alignment: .trailing) { Divider() }
            .overlay { if selected { Rectangle().strokeBorder(Color.accentColor,lineWidth: 2).allowsHitTesting(false) } }
    }
}

extension FeiNavigationState {
    var sharedDatabaseGrid: FeiDatabase.Grid? {
        #if targetEnvironment(simulator)
        if ProcessInfo.processInfo.arguments.contains("-FeiCompareNativeDatabaseGrid") { return nil }
        #endif
        guard let database, !document_needs_attention, !busy,
              database.views.count == 1, let grid = database.views.first, grid.kind == "grid"
        else { return nil }
        return grid
    }

}

private struct DatabaseScreen: View {
    let database: FeiDatabase, english: Bool
    let add: (UInt64,UInt64) -> Void
    let save: (DatabaseEdit,String,String) -> Void
    @State private var selectedView: UInt64?
    var body: some View {
        if let view = database.views.first(where: { $0.id == selectedView }) ?? database.views.first {
            DatabasePresentation(database: database, grid: view, english: english,
                                 selectView: { selectedView = $0 }, add: add, save: save)
                .id(view.id)
        } else {
            ContentUnavailableView(english ? "No view" : "暂无视图",systemImage: "tablecells")
        }
    }
}

private struct DatabasePresentation: View {
    let database: FeiDatabase, grid: FeiDatabase.Grid, english: Bool
    let selectView: (UInt64) -> Void
    let add: (UInt64,UInt64) -> Void
    let save: (DatabaseEdit,String,String) -> Void
    @State private var focus: CellAddress?
    @State private var editing = false
    @State private var showingDetail = false
    @State private var selection: UInt64?
    @State private var edit: DatabaseEdit?
    private var canEditGrid: Bool { database.writable && grid.kind == "grid" }
    var body: some View {
        VStack(spacing: 0) {
            HStack {
                if database.views.count > 1 {
                    Menu {
                        ForEach(database.views) { v in
                            Button(v.tableName + " · " + v.name) { selectView(v.id) }
                        }
                    } label: { Label(grid.name,systemImage: "tablecells") }
                        .disabled(editing).accessibilityIdentifier("fei.database.views")
                } else { Text(grid.name) }
                Spacer()
                Text(english ? "\(grid.rows.count) records" : "\(grid.rows.count) 条记录").foregroundStyle(.secondary)
                if canEditGrid {
                    Button { add(grid.table,grid.id) } label: {
                        Image(systemName: "plus").frame(minWidth: 44,minHeight: 44).contentShape(Rectangle())
                    }
                        .accessibilityLabel(english ? "Add record" : "添加记录").accessibilityIdentifier("fei.database.add")
                }
            }.font(.subheadline).padding(.horizontal).padding(.vertical,10)
            Divider()
            if grid.kind != "grid" {
                Text(english ? "Read-only grid preview" : "当前视图仅提供只读网格预览").font(.footnote).foregroundStyle(.secondary)
            }
            ZStack {
                DatabaseGrid(grid: grid,writable: canEditGrid,english: english,visible: !showingDetail,focus: $focus,editing: $editing,
                             openDetail: { selection = $0; showingDetail = true },save: save)
                    .id(grid.id).opacity(showingDetail ? 0 : 1).accessibilityHidden(showingDetail)
                    .allowsHitTesting(!showingDetail)
                if showingDetail {
                    VStack(alignment: .leading,spacing: 0) {
                        Button { showingDetail = false } label: {
                            Label(english ? "Back to grid" : "返回网格",systemImage: "chevron.backward")
                        }.padding(.horizontal).frame(minHeight: 44).accessibilityIdentifier("fei.database.grid.back")
                        if let row = grid.rows.first(where: { $0.id == selection }) { detail(grid,row) }
                    }.frame(maxWidth: .infinity,maxHeight: .infinity,alignment: .topLeading)
                }
            }
        }.background(Color(uiColor: .systemBackground))
            .sheet(item: $edit) { e in DatabaseForm(e,english: english) { save(e,$0,$1) } }
            .onChange(of: database.writable) { _, writable in if !writable { edit = nil } }
    }
    private func detail(_ grid: FeiDatabase.Grid, _ row: FeiDatabase.Row) -> some View {
        List {
            Section {
                ForEach(grid.fields) { f in
                    if let c = row.cells.first(where: { $0.field == f.id }) {
                        let editable = canEditGrid && f.editable
                        let content = HStack(alignment: .firstTextBaseline) {
                                Text(f.name).foregroundStyle(.secondary)
                                Spacer(minLength: 18)
                                Text(c.display.isEmpty ? "—" : c.display).multilineTextAlignment(.trailing).foregroundStyle(.primary)
                                if editable { Image(systemName: "chevron.forward").font(.caption2).foregroundStyle(.tertiary) }
                            }.contentShape(Rectangle())
                        if editable {
                            Button { edit = DatabaseEdit(table: grid.table,row: row.id,field: f,cell: c) } label: { content }
                                .buttonStyle(.plain).accessibilityIdentifier("fei.database.field.\(f.id)")
                        } else {
                            content.accessibilityElement(children: .combine).accessibilityIdentifier("fei.database.field.\(f.id)")
                        }
                    }
                }
            } header: { Text(row.title).font(.title3.bold()).foregroundStyle(.primary).textCase(nil) }
        }.listStyle(.insetGrouped)
    }
}

@MainActor
final class FeiDatabaseController: UIViewController {
    private var host: UIHostingController<AnyView>?
    private var last: FeiDatabase?
    private var scope: String?
    func update(_ data: FeiDatabase,state: FeiNavigationState,coordinator: FeiNavigationCoordinator) {
        guard data != last || scope != state.editor_scope else { return }
        last = data
        scope = state.editor_scope
        let content = DatabaseScreen(database: data,english: state.labels["cancel"] == "Cancel", add: { [weak coordinator] table,view in
            coordinator?.send("database-row-add",value: "[\(table),\(view)]",id: state.current,scope: state.editor_scope)
        }) { [weak coordinator] edit,input,request in
            let args: [String:Any] = ["table":edit.table,"row":edit.row,"field":edit.field.id,"token":edit.cell.token,"input":input,"request":request]
            guard let bytes = try? JSONSerialization.data(withJSONObject: args),let json = String(data: bytes,encoding: .utf8) else { return }
            coordinator?.send("database-cell",value: json,id: state.current,scope: state.editor_scope)
        }
        let screen = AnyView(content.id(state.editor_scope))
        if let host { host.rootView = screen; return }
        let controller = UIHostingController(rootView: screen)
        addChild(controller)
        controller.view.frame = view.bounds
        controller.view.autoresizingMask = [.flexibleWidth,.flexibleHeight]
        view.addSubview(controller.view)
        controller.didMove(toParent: self)
        host = controller
    }
}

extension FeiRouteController {
    func updateDatabase(_ state: FeiNavigationState,coordinator: FeiNavigationCoordinator) {
        #if targetEnvironment(simulator)
        let compareNative = ProcessInfo.processInfo.arguments.contains("-FeiCompareNativeDatabaseGrid")
        #else
        let compareNative = false
        #endif
        guard compareNative, let data = state.database, !state.shared_session, !state.document_needs_attention else {
            if let controller = databaseController {
                controller.willMove(toParent: nil)
                controller.view.removeFromSuperview()
                controller.removeFromParent()
                databaseController = nil
            }
            return
        }
        let controller = databaseController ?? FeiDatabaseController()
        if databaseController == nil {
            addChild(controller)
            view.addSubview(controller.view)
            controller.view.translatesAutoresizingMaskIntoConstraints = false
            NSLayoutConstraint.activate([
                controller.view.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor),
                controller.view.leadingAnchor.constraint(equalTo: view.safeAreaLayoutGuide.leadingAnchor),
                controller.view.trailingAnchor.constraint(equalTo: view.safeAreaLayoutGuide.trailingAnchor),
                controller.view.bottomAnchor.constraint(equalTo: view.bottomAnchor)
            ])
            controller.didMove(toParent: self)
            databaseController = controller
        }
        let writable = data.writable && state.write_allowed && !state.reading && !state.shared_session && !state.busy && !state.document_needs_attention && !state.conflict_review
        let permitted = FeiDatabase(modeAllowed: data.modeAllowed,writable: writable,views: data.views)
        controller.update(permitted,state: state,coordinator: coordinator)
    }
}
