import ClientCache
import Testing

@Test func earlyFolderCallbacksDrainExactlyOnce() {
    var queue = OpenFolders()
    #expect(queue.receive(["/a"], ready: false).isEmpty)
    #expect(queue.receive(["/b", "/c"], ready: false).isEmpty)
    #expect(queue.receive([], ready: true) == ["/a", "/b", "/c"])
    #expect(queue.receive([], ready: true).isEmpty)
    #expect(queue.receive(["/d"], ready: true) == ["/d"])
}
