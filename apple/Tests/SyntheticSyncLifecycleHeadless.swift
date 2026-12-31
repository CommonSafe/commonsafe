// Compiled with SyntheticSyncHeadless.swift by the headless fixture script.
extension SyntheticSyncHeadless {
    #if COMMONSAFE_SYNC_LIFECYCLE_FIXTURE
    private struct ExpectedSyncProbe {
        let state: Int32
        let metadata: UInt32
        let media: UInt32
        let peers: UInt32

        init(state: Int32, metadata: UInt32, media: UInt32, peers: UInt32 = 0) {
            self.state = state
            self.metadata = metadata
            self.media = media
            self.peers = peers
        }
    }

    @MainActor
    private static func checkLifecycleSequence(
        _ check: (FixtureSyncTrigger, UInt32, UInt64, UInt64, ExpectedSyncProbe) -> Void
    ) {
        check(.open, 0, 0, 1, .init(state: 4, metadata: 2, media: 1))
        check(.resume, 0, 1, 1, .init(state: 2, metadata: 1, media: 0))
        check(.activeTick, 0, 2, 1, .init(state: 1, metadata: 0, media: 0))
        check(.activeTick, 0, 46, 1, .init(state: 2, metadata: 1, media: 0))
        check(.reconnect, 3, 47, 2, .init(state: 13, metadata: 2, media: 1))
        check(.reconnect, 12, 48, 2, .init(state: 14, metadata: 1, media: 1))
        check(.reconnect, 9, 49, 2, .init(state: 15, metadata: 2, media: 1))
        check(.reconnect, 6, 54, 2, .init(state: 3, metadata: 1, media: 0))
        check(.reconnect, 0, 55, 1, .init(state: 1, metadata: 0, media: 0))
        check(.reconnect, 5, 64, 2, .init(state: 8, metadata: 1, media: 0))
        check(.activeTick, 0, 105, 1, .init(state: 1, metadata: 0, media: 0))
        check(.resume, 7, 106, 2, .init(state: 9, metadata: 1, media: 0))
        check(.reconnect, 8, 107, 2, .init(state: 10, metadata: 1, media: 0))
        check(.reconnect, 13, 108, 2, .init(state: 12, metadata: 1, media: 0))
        check(.reconnect, 14, 109, 2, .init(state: 12, metadata: 0, media: 0))
        check(.reconnect, 15, 110, 2, .init(state: 8, metadata: 0, media: 0))
        check(.reconnect, 11, 111, 2, .init(state: 11, metadata: 1, media: 1))
        check(.reconnect, 2, 112, 2, .init(state: 6, metadata: 2, media: 1, peers: 1))
        check(.activeTick, 2, 157, 2, .init(state: 2, metadata: 1, media: 0, peers: 1))
        check(.reconnect, 1, 158, 3, .init(state: 6, metadata: 2, media: 1, peers: 1))
        // Same version with a different digest must stop before media.
        check(.reconnect, 12, 159, 3, .init(state: 15, metadata: 1, media: 0, peers: 1))
        check(.reconnect, 16, 164, 4, .init(state: 14, metadata: 1, media: 0, peers: 1))
        check(.reconnect, 17, 165, 4, .init(state: 14, metadata: 1, media: 0, peers: 1))
        check(.reconnect, 18, 166, 4, .init(state: 14, metadata: 1, media: 0, peers: 1))
        check(.reconnect, 19, 167, 4, .init(state: 14, metadata: 1, media: 0, peers: 1))
        check(.reconnect, 20, 168, 4, .init(state: 8, metadata: 1, media: 0, peers: 1))
        check(.reconnect, 21, 169, 4, .init(state: 15, metadata: 2, media: 1, peers: 1))
        check(.reconnect, 22, 179, 4, .init(state: 11, metadata: 2, media: 1, peers: 1))
        // A changed version with the same bytes must be checked again.
        check(.reconnect, 1, 180, 4, .init(state: 6, metadata: 2, media: 1, peers: 1))
        check(.resume, 1, 181, 4, .init(state: 2, metadata: 1, media: 0, peers: 1))
    }

    @MainActor
    private static func checkOfflineFirstLifecycle(_ fixture: Data) throws {
        let model = SyntheticEditorModel()
        let local = try saveBranch(model, password: "fixture pending local")
        let peer = try prepare("fixture independently verified sibling", fixture)
        precondition(commonsafe_synthetic_sync_stage(local.editor) == 1)
        let candidate = try Data(contentsOf: local.artifact(0)!)
        let sibling = try Data(contentsOf: peer.artifact(0)!)
        model.password = "commonsafe-test"
        model.unlock()
        precondition(model.session != nil)
        func check(
            _ event: FixtureSyncTrigger, _ mode: UInt32, _ now: UInt64, _ version: UInt64,
            _ expected: ExpectedSyncProbe
        ) {
            let result = model.fixtureSync(event, mode: mode, now: now, version: version, peer: peer)!
            precondition(result.state == expected.state && result.metadata_reads == expected.metadata &&
                         result.media_reads == expected.media && result.retained_peers == expected.peers)
        }
        checkLifecycleSequence(check)

        model.lockOnDeactivate()
        check(.activeTick, 0, 200, 1, .init(state: 11, metadata: 0, media: 0))
        model.password = "commonsafe-test"
        model.unlock()
        check(.open, 4, 201, 4, .init(state: 7, metadata: 1, media: 0, peers: 1))
        let reopened = model.session!
        let entry = model.groups.values.joined().first!
        precondition(commonsafe_can_edit(reopened.handle) == 0)
        precondition(reopened.password(for: entry.id) == "fixture pending local")
        model.lock()

        precondition(commonsafe_synthetic_sync_state(local.editor) == 2)
        let retained = try [local.artifact(0)!, local.artifact(1)!, peer.artifact(0)!].map { try Data(contentsOf: $0) }
        precondition(retained == [candidate, fixture, sibling])
        print("PASS native exact-file JSON metadata, lifecycle, conflict and offline encrypted reopen")
    }
    #endif
}
