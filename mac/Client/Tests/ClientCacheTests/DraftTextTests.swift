import Testing

@testable import ClientCache

struct DraftTextTests {
    @Test func aTokenIsHandedOverOnceAndTheFieldIsEmptyAfter() {
        var entry = TokenEntry()
        let nothing = entry.take()
        #expect(nothing == nil, "an empty field sends nothing")
        entry.text = "  \n "
        let blank = entry.take()
        #expect(blank == nil, "blank text sends nothing")
        #expect(entry.text == "  \n ", "and is left for the user to edit")

        entry.text = "example-token"
        #expect(entry.canSend)
        let sent = entry.take()
        #expect(sent == "example-token")
        #expect(entry.text.isEmpty, "the field is empty whether or not the token is accepted")
        let second = entry.take()
        #expect(second == nil, "a second press sends nothing")
        #expect(!"\(entry)".contains("example"), "a token never reaches a description")
    }

    @Test func aTypedLineIsKeptUntilTheClientEchoesIt() {
        var line = EchoedText("")
        var sent: [String] = []
        for typed in ["a", "ab", "abc"] where line.typed(typed) { sent.append(typed) }
        #expect(sent == ["a", "ab", "abc"])
        let again = line.typed("abc")
        #expect(!again, "an unchanged value is not sent again")

        // The echo of an earlier keystroke arrives after a later one was typed.
        line.arrived("ab")
        #expect(line.text == "abc", "a slow echo does not undo the newer keystroke")
        line.arrived("abc")
        #expect(line.text == "abc")

        // A value nobody typed here, such as the owner a check of the account found.
        line.arrived("octo")
        #expect(line.text == "octo")
    }
}
