#!/bin/bash
# SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
# Copyright 2026 Fei Notes contributors. See LICENSES.md.
set -euo pipefail
cd "$(dirname "$0")/../.."
work=$(mktemp -d /private/tmp/fei-web-shared-download.XXXXXX)
trap 'rm -rf "$work"' EXIT

# Compile the private classifier from the same bridge used by Mac and iOS.
cat packaging/macos/CloudSync.swift - > "$work/CloudSyncVerification.swift" <<'SWIFT'

func verifyWebSharedDocumentDownload() {
    let note = UUID().uuidString.lowercased()
    let owner = ShareScope(note: note, owner: nil)
    let guest = ShareScope(note: note, owner: "synthetic-owner")
    let folder = ShareScope(note: note, owner: nil, folder: true)
    let zone = CKRecordZone.ID(zoneName: "Synthetic")

    func record(_ scope: String, type: String = "QuietNoteEdit", id: String = UUID().uuidString) -> CKRecord {
        let record = CKRecord(recordType: type, recordID: CKRecord.ID(recordName: id, zoneID: zone))
        record["note"] = scope
        return record
    }

    // The Web creation path seeds the room with these two independent records.
    let catalogue = record(catalogueScope)
    let body = record(note)
    for room in [owner, guest] {
        let fetched = [catalogue, body].filter { !isSharedAuxiliaryRecord($0, room: room) }
        guard fetched.map(\.recordID) == [body.recordID] else {
            print("Web-origin standalone catalogue was incorrectly included with the body")
            exit(1)
        }
    }
    precondition(!isSharedAuxiliaryRecord(catalogue, room: folder), "A shared folder needs its catalogue")
    precondition(!isSharedAuxiliaryRecord(catalogue, room: nil), "A personal library needs its catalogue")
    precondition(!isSharedAuxiliaryRecord(record(sharedAssetScope), room: owner), "Attachments must still be fetched")
    precondition(!isSharedAuxiliaryRecord(record(UUID().uuidString), room: owner), "Unrelated edits must still be rejected by validation")
    precondition(!isSharedAuxiliaryRecord(record(catalogueScope, type: "UnexpectedType"), room: owner))
    precondition(!isSharedAuxiliaryRecord(record(catalogueScope, id: "invalid"), room: owner))
    precondition(isSharedAuxiliaryRecord(record(note, type: "QuietPresence"), room: owner))
    precondition(isSharedAuxiliaryRecord(CKShare(recordZoneID: zone), room: owner))
}

SWIFT
cat > "$work/main.swift" <<'SWIFT'
verifyWebSharedDocumentDownload()
print("Web-origin standalone shared document download checks passed")
SWIFT
cat > "$work/FeiCloudConfig.swift" <<'SWIFT'
let containerID = "iCloud.app.quietmd.cloudlab"
let cloudEnvironment = "Development"
SWIFT
xcrun swiftc -swift-version 6 -module-cache-path "$work/cache" \
    packaging/macos/{CloudRestore,CloudShare,CloudSubscription,CloudSubscriptionSheet,CloudTrial,TestFlightInstall,DocumentHandoff}.swift \
    "$work/FeiCloudConfig.swift" "$work/CloudSyncVerification.swift" "$work/main.swift" -o "$work/check"
"$work/check"
