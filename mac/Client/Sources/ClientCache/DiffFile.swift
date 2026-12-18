import GitDashBinding

/// One file's diff, with the engine's patch ready to be laid out and measured.
public struct DiffFile: Identifiable, Sendable, Equatable {
    public let key: String
    public let staged: Bool
    public let file: String
    public let text: String
    /// How many lines `text` has, which is how tall a view of it is.
    public let lines: Int
    /// The most columns a line can take: a tab takes up to `tabColumns`, and a character beyond the
    /// Latin, Greek and Cyrillic ones up to two, as Chinese does.
    public let widest: Int
    public static let tabColumns = 8
    public let words: DiffWords

    public var id: String { key }

    init(_ entry: FileDiffEntry) {
        self.init(key: entry.key, staged: entry.staged, file: entry.file, patch: entry.text, words: entry.words)
    }

    /// A file of a row's preview, which names a move by where it came from.
    public init(_ file: PreviewedFile) {
        self.init(
            key: "\(file.staged):\(file.title)", staged: file.staged, file: file.title, patch: file.text,
            words: file.words
        )
    }

    private init(key: String, staged: Bool, file: String, patch: String, words: DiffWords) {
        self.key = key
        self.staged = staged
        self.file = file
        text = Self.laidOut(patch)
        self.words = words
        var count = 0
        var widest = 0
        var run = 0
        for byte in text.utf8 {
            if byte == 0x0A {
                count += 1
                widest = max(widest, run)
                run = 0
            } else if byte == 0x09 {
                run += Self.tabColumns
            } else if byte & 0xC0 != 0x80 {
                run += byte >= 0xE0 ? 2 : 1
            }
        }
        lines = text.isEmpty ? 0 : count + 1
        self.widest = max(widest, run)
    }

    /// The patch without the newline it ends with, and with a visible sign for every character other
    /// than a newline that text layout breaks a line at. A patch breaks only at newlines, and a view
    /// with more lines than `lines` says would hide the last of them.
    private static func laidOut(_ patch: String) -> String {
        var bytes = patch.utf8[...]
        if bytes.last == 0x0A { bytes = bytes.dropLast() }
        if bytes.last == 0x0D { bytes = bytes.dropLast() }
        guard let body = String(bytes) else { return patch }
        let breaks = body.utf8.contains { (0x0B...0x0D).contains($0) || $0 == 0xC2 || $0 == 0xE2 }
        guard breaks else { return body }
        let scalars = body.unicodeScalars
        var shown = String.UnicodeScalarView()
        for index in scalars.indices {
            let scalar = scalars[index]
            let sign: Unicode.Scalar = switch scalar {
            case "\u{0B}": "\u{240B}"
            case "\u{0C}": "\u{240C}"
            case "\r":
                scalars.index(after: index) < scalars.endIndex && scalars[scalars.index(after: index)] == "\n"
                    ? scalar : "\u{240D}"
            case "\u{85}", "\u{2028}", "\u{2029}": "\u{2424}"
            default: scalar
            }
            shown.append(sign)
        }
        return String(shown)
    }
}
