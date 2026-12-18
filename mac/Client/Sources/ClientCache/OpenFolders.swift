/// AppKit can hand the app folders before its window and client are ready.
public struct OpenFolders {
    private var pending: [String] = []

    public init() {}

    public mutating func receive(_ paths: [String], ready: Bool) -> [String] {
        pending.append(contentsOf: paths)
        guard ready else { return [] }
        defer { pending.removeAll() }
        return pending
    }
}
