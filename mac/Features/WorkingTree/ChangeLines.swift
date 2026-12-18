import GitDashBinding

/// The change list laid flat, so that a table draws only the rows that are on screen. Rust made
/// the list: its sections, folders, rows and the exact paths each act names. This only puts them
/// in the order they are drawn.
struct ChangeLine: Identifiable {
    enum Content {
        case section(title: String, count: UInt32, action: UInt32, note: String?, kind: SectionKind)
        case folder(ChangeFolder)
        case file(ChangeRow)
    }

    let id: String
    let depth: Int
    /// The section's own account: rows show the index side, and an act on them unstages.
    let staged: Bool
    let discardable: Bool
    let verb: String
    let content: Content

    var key: String? {
        if case .file(let row) = content { return row.key }
        return nil
    }

    static func flatten(_ list: ChangeList) -> [ChangeLine] {
        var lines: [ChangeLine] = []
        for section in list.sections {
            lines.append(ChangeLine(
                id: "section:\(section.kind)", depth: 0, staged: section.staged,
                discardable: section.discardable, verb: section.verb,
                content: .section(
                    title: section.title, count: section.count, action: section.action,
                    note: section.note, kind: section.kind
                )
            ))
            append(section.folders, section.files, depth: 0, of: section, into: &lines)
        }
        return lines
    }

    private static func append(
        _ folders: [ChangeFolder], _ files: [ChangeRow], depth: Int, of section: ChangeSection,
        into lines: inout [ChangeLine]
    ) {
        for folder in folders {
            lines.append(ChangeLine(
                id: "folder:\(section.kind):\(folder.path)", depth: depth, staged: section.staged,
                discardable: section.discardable, verb: section.verb, content: .folder(folder)
            ))
            append(folder.folders, folder.files, depth: depth + 1, of: section, into: &lines)
        }
        for row in files {
            lines.append(ChangeLine(
                id: row.key, depth: depth, staged: section.staged, discardable: section.discardable,
                verb: section.verb, content: .file(row)
            ))
        }
    }
}

extension SectionKind {
    /// The ledger's name for a section.
    var surface: String {
        switch self {
        case .conflicts: "changes.section-conflicts"
        case .staged: "changes.section-staged"
        case .changes: "changes.section-unstaged"
        }
    }

    var symbol: String {
        switch self {
        case .conflicts: "exclamationmark.triangle"
        case .staged: "minus.circle"
        case .changes: "plus.circle"
        }
    }
}
