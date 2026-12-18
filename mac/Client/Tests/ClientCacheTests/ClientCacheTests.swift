import GitDashBinding
import Foundation
import Testing

@testable import ClientCache

/// Patches a real client sent, written by `mac/bridge/tests/fixtures.rs`, and what the list shows
/// once they are applied.
struct Recorded {
    struct Expected: Decodable {
        struct Group: Decodable, Equatable {
            let title: String
            let paths: [String]
        }

        let revision: UInt64
        let groups: [Group]
        let search: String
        let selected: [String]
        let selection: String
    }

    let patches: [Patch]
    let expected: Expected

    init(_ name: String) throws {
        let folder = try #require(Bundle.module.url(forResource: "Fixtures", withExtension: nil))
        let data = try Data(contentsOf: folder.appending(path: "\(name).patches"))
        let count = data.prefix(4).reduce(0) { $0 << 8 | Int($1) }
        var buffer = (data: data, offset: data.startIndex + 4)
        patches = try (0..<count).map { _ in try FfiConverterTypePatch.read(from: &buffer) }
        #expect(buffer.offset == data.endIndex, "every byte belongs to a patch")
        let json = try Data(contentsOf: folder.appending(path: "\(name).json"))
        expected = try JSONDecoder().decode(Expected.self, from: json)
    }
}

@MainActor
func shown(_ cache: ClientCache) -> [Recorded.Expected.Group] {
    (cache.listing?.groups ?? []).map { group in
        Recorded.Expected.Group(title: group.title, paths: group.paths)
    }
}

@MainActor
func check(_ cache: ClientCache, against expected: Recorded.Expected) {
    #expect(cache.revision == expected.revision)
    #expect(shown(cache) == expected.groups)
    #expect(cache.listing?.search == expected.search)
    #expect(cache.listing?.targets.selected == expected.selected)
    #expect(cache.listing?.batch.selection == expected.selection)
    for path in expected.groups.flatMap(\.paths) {
        let model = cache.repositories[path]
        #expect(model?.row?.path == path, "\(path) has its row")
        #expect(model?.place?.path == path, "\(path) has its place")
    }
}

@MainActor
@Suite struct ClientCacheTests {
    @Test func appliesARecordedSessionPatchByPatch() throws {
        let recorded = try Recorded("scan-search-select")
        let cache = ClientCache()
        for patch in recorded.patches { cache.apply([patch]) }
        check(cache, against: recorded.expected)
    }

    @Test func aBurstAppliedAtOnceEndsWhereOnePatchAtATimeDoes() throws {
        let recorded = try Recorded("scan-search-select")
        let cache = ClientCache()
        cache.apply(recorded.patches)
        check(cache, against: recorded.expected)
        #expect(cache.structure == 1, "one burst lays the list out once")
    }

    @Test func aRowPatchChangesItsRowWithoutLayingOutTheList() throws {
        let recorded = try Recorded("scan-search-select")
        let cache = ClientCache()
        cache.apply(recorded.patches)
        let path = try #require(recorded.expected.groups.first?.paths.first)
        let model = try #require(cache.repositories[path])
        var row = try #require(model.row)
        row.title = "renamed"
        let structure = cache.structure
        let change = Change.repositories(changed: [row], removed: [])
        cache.apply([Patch(revision: cache.revision + 1, complete: false, changes: [change])])
        #expect(cache.repositories[path] === model, "the same object, so only its row redraws")
        #expect(model.row?.title == "renamed")
        #expect(cache.structure == structure)
    }

    @Test func theOpenRepositorysChangesComeAndGoWithTheClientsPatches() {
        let facts = CommitFacts(
            blocked: nil, messageFirst: "", readyHelp: "", readyNote: "", moreHelp: "", allHelp: "",
            amendHelp: "", signoffHelp: "", undoHelp: "", amend: nil, undo: nil)
        let read = ChangeList(sections: [], keys: [], conflicted: 0, conflictHelp: "", commit: facts)
        let cache = ClientCache()
        cache.apply([Patch(revision: 1, complete: true, changes: [.openChanges(list: read)])])
        #expect(cache.openChanges == read)
        cache.apply([Patch(revision: 2, complete: false, changes: [.openChanges(list: nil)])])
        #expect(cache.openChanges == nil, "stepping to another repository empties it until that one is read")
        cache.apply([Patch(revision: 3, complete: false, changes: [.openChanges(list: read)])])
        cache.apply([Patch(revision: 9, complete: true, changes: [])])
        #expect(cache.openChanges == nil, "a complete patch forgets it")
    }

    @Test func attachingLateStartsFromACompletePatch() throws {
        let recorded = try Recorded("scan-search-select")
        let cache = ClientCache()
        cache.apply(recorded.patches)
        let before = cache.structure
        let stale = try #require(cache.repositories[recorded.expected.groups[0].paths[0]])

        // A complete patch at a much later revision holds everything there is, and nothing else.
        let late = Patch(revision: cache.revision + 40, complete: true, changes: [])
        cache.apply([late])
        #expect(cache.revision == late.revision)
        #expect(cache.listing == nil)
        #expect(cache.repositories.isEmpty)
        #expect(stale.row == nil, "a row drawn before is emptied, not left showing old values")
        #expect(cache.structure == before + 1)

        // Replaying the session after it, renumbered, rebuilds the same list.
        var revision = late.revision
        let replay = recorded.patches.map { patch in
            revision += 1
            return Patch(revision: revision, complete: false, changes: patch.changes)
        }
        cache.apply(replay)
        #expect(shown(cache) == recorded.expected.groups)
    }
}

/// Delivery from the bridge's thread.
@Suite struct ClientInboxTests {
    @Test func patchesFromAnotherThreadArriveInOrderAndInBursts() async throws {
        let recorded = try Recorded("scan-search-select")
        let cache = await ClientCache()
        let inbox = ClientInbox(cache: cache) { _ in }
        let patches = recorded.patches
        // The main actor is busy for this whole loop, so everything lands in one drain.
        await MainActor.run {
            DispatchQueue.global().sync {
                for patch in patches { inbox.patch(patch: patch) }
            }
        }
        await settle()
        await MainActor.run {
            check(cache, against: recorded.expected)
            #expect(cache.structure == 1, "all of them in one drain")
        }
    }

    @Test func anEffectWaitsForThePatchesBeforeIt() async throws {
        let recorded = try Recorded("scan-search-select")
        let cache = await ClientCache()
        let seen = SeenRevisions()
        let inbox = ClientInbox(cache: cache) { _ in seen.add(cache.revision) }
        let patches = recorded.patches
        DispatchQueue.global().sync {
            inbox.patch(patch: patches[0])
            inbox.effect(effect: .reveal(path: "/code/anchor"))
            for patch in patches.dropFirst() { inbox.patch(patch: patch) }
            inbox.effect(effect: .notice(message: "done"))
        }
        await settle()
        #expect(await seen.revisions == [patches[0].revision, recorded.expected.revision])
    }
}

@MainActor
final class SeenRevisions {
    private(set) var revisions: [UInt64] = []
    func add(_ revision: UInt64) { revisions.append(revision) }
}

/// Let the main queue run what was queued on it.
func settle() async {
    await withCheckedContinuation { done in
        DispatchQueue.main.async { done.resume() }
    }
}
