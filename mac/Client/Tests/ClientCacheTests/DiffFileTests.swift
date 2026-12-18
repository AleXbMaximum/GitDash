import GitDashBinding
import Testing

@testable import ClientCache

struct DiffFileTests {
    private func entry(_ patch: String) -> FileDiffEntry {
        FileDiffEntry(
            key: "work:a/é.txt", staged: false, file: "a/é.txt", text: patch,
            words: DiffWords(note: nil, churn: "+1", cut: nil, stagedHelp: nil)
        )
    }

    @Test func aPatchIsMeasured() {
        let file = DiffFile(entry("@@ -1 +1,2 @@\n a\n+ééé\n"))
        #expect(file.key == "work:a/é.txt")
        #expect(file.file == "a/é.txt")
        #expect(file.lines == 3, "the last newline ends a line and does not start one")
        #expect(file.widest == 13, "the longest line, counted in characters and not bytes")
        #expect(file.words.churn == "+1")
    }

    @Test func aLineOfThePatchIsOneLineOfTheView() {
        let cases: [(patch: String, shown: String, lines: Int)] = [
            (" a\r\n+b\r\n", " a\r\n+b", 2),
            ("+50%\r100%\n", "+50%\u{240D}100%", 1),
            ("+a\u{0C}b\u{0B}c\n", "+a\u{240C}b\u{240B}c", 1),
            ("+a\u{2028}b\u{2029}c\u{85}d", "+a\u{2424}b\u{2424}c\u{2424}d", 1),
            ("+é — 中\n", "+é — 中", 1),
        ]
        for (patch, shown, lines) in cases {
            let file = DiffFile(entry(patch))
            #expect(file.text == shown)
            #expect(file.lines == lines, "\(shown)")
        }
    }

    @Test func tabsAndWideCharactersTakeMoreColumns() {
        #expect(DiffFile(entry("+\tx\n")).widest == 10)
        #expect(DiffFile(entry("+中文")).widest == 5)
    }

    @Test func aDiffWithNoTextHasNoLines() {
        #expect(DiffFile(entry("")).lines == 0)
    }
}
