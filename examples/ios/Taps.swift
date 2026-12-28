// Uses the examples as a person would, in the simulator: taps `hello`'s button,
// leaves the app and comes back, and types in `text_input`. The pictures go in
// the folder PICTURES names.
import XCTest

final class Taps: XCTestCase {
    /// Adds a Japanese keyboard, as a person would.
    func testAddJapaneseKeyboard() throws {
        let settings = XCUIApplication(bundleIdentifier: "com.apple.Preferences")
        settings.launch()
        for name in ["General", "Keyboard", "Keyboards", "Add New Keyboard", "Japanese", "Romaji", "Done"] {
            // A row or a button, and not the page's title.
            let kinds = [XCUIElement.ElementType.cell.rawValue, XCUIElement.ElementType.button.rawValue]
            let row = settings.descendants(matching: .any)
                .matching(NSPredicate(
                    format: "elementType IN %@ AND (label == %@ OR label BEGINSWITH %@)",
                    kinds, name, name + ","))
                .firstMatch
            for _ in 0..<6 where !(row.exists && row.isHittable) {
                settings.swipeUp()
                sleep(1)
            }
            guard row.exists, row.isHittable else {
                try note(settings.debugDescription, "settings-\(name)")
                _ = try picture("settings", after: 1)
                return XCTFail("no \(name) in Settings")
            }
            row.tap()
            sleep(1)
        }
        _ = try picture("settings", after: 2)
    }

    func testButtonCountsAndTheAppComesBack() throws {
        let app = XCUIApplication(bundleIdentifier: "io.github.Mars7x.Skaera.hello")
        app.launch()
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 30))
        let opened = try picture("1-opened")

        // The button is just under the middle of what's clear of the camera and
        // the home bar, below the count.
        let button = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
            .withOffset(CGVector(dx: 0, dy: 30))
        for _ in 0..<3 {
            button.tap()
            sleep(1)
        }
        XCTAssertNotEqual(opened, try picture("2-tapped"), "three taps changed nothing")

        XCUIDevice.shared.press(.home)
        XCTAssertTrue(app.wait(for: .runningBackground, timeout: 10) || app.state == .runningBackgroundSuspended)
        sleep(5)
        app.activate()
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 10))
        let back = try picture("3-back")
        button.tap()
        XCTAssertNotEqual(back, try picture("4-tapped-again"), "a tap changed nothing once back")

        XCUIDevice.shared.orientation = .landscapeLeft
        _ = try picture("5-sideways")
        XCTAssertEqual(app.state, .runningForeground)
    }

    func testTypingWithCorrectionsAndOtherLanguages() throws {
        continueAfterFailure = true
        let app = XCUIApplication(bundleIdentifier: "io.github.Mars7x.Skaera.text-input")
        // Running already, for what it says to be kept.
        app.activate()
        XCUIDevice.shared.orientation = .portrait
        let keyboard = app.keyboards.firstMatch
        XCTAssertTrue(keyboard.waitForExistence(timeout: 30), "no keyboard for the field")
        _ = try picture("6-keyboard")
        try note(app.debugDescription, "keyboard-english")

        // Corrected to "The" as the space is typed.
        for letter in ["t", "e", "h"] {
            type(letter, on: keyboard)
            _ = try picture("6-\(letter)", after: 1)
        }
        keyboard.keys["space"].tap()
        let corrected = try picture("7-corrected")
        type("cat", on: keyboard)
        keyboard.keys["delete"].tap()
        XCTAssertNotEqual(corrected, try picture("8-deleted"), "typing changed nothing")

        // Japanese by its sounds, then the word in kanji.
        nextKeyboard(app)
        try note(app.debugDescription, "keyboard-japanese")
        type("nihongo", on: keyboard)
        _ = try picture("9-composing")
        try note(app.debugDescription, "keyboard-composing")
        let word = app.descendants(matching: .any)["日本語"].firstMatch
        XCTAssertTrue(word.waitForExistence(timeout: 5), "日本語 isn't offered")
        if word.exists { word.tap() }
        _ = try picture("10-japanese")

        // Emoji have a key of their own.
        let emojis = app.descendants(matching: .any)
            .matching(NSPredicate(format: "label ==[c] 'emoji' OR identifier ==[c] 'emoji'")).firstMatch
        if !emojis.exists { nextKeyboard(app) }
        try note(app.debugDescription, "keyboard-emoji")
        XCTAssertTrue(emojis.exists, "no key for emoji")
        if emojis.exists { emojis.tap() }
        let emoji = app.keyboards.keys["😂"].firstMatch
        XCTAssertTrue(emoji.waitForExistence(timeout: 5), "no emoji to tap")
        if emoji.exists { emoji.tap() }
        _ = try picture("11-emoji")

        // Beside the fields, a tap puts the keyboard away.
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.12)).tap()
        _ = try picture("12-put-away")
        XCTAssertFalse(keyboard.exists, "the keyboard stayed")

        // The button is under the fields, a little below the middle of what's
        // clear, and says what was typed.
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
            .withOffset(CGVector(dx: 0, dy: 116)).tap()
        _ = try picture("13-submitted")
        XCTAssertEqual(app.state, .runningForeground)
    }

    /// A finger held on the space bar takes the caret with it, from row to row.
    /// Named to come after the others, which leave the app as it's expected.
    func testZSpaceBarCarriesTheCaret() throws {
        let app = XCUIApplication(bundleIdentifier: "io.github.Mars7x.Skaera.text-input")
        app.activate()
        // The field of several lines, just below the middle.
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
            .withOffset(CGVector(dx: 0, dy: 41)).tap()
        let keyboard = app.keyboards.firstMatch
        XCTAssertTrue(keyboard.waitForExistence(timeout: 10), "no keyboard for the notes")
        // English again, whose keys are the only ones named in it.
        for _ in 0..<3 where !(keyboard.keys["delete"].exists || keyboard.buttons["delete"].exists) {
            nextKeyboard(app)
        }
        type("bread", on: keyboard)
        keyboard.buttons["Return"].firstMatch.tap()
        type("apples", on: keyboard)
        _ = try picture("14-notes")
        try carry(keyboard, by: CGVector(dx: -21, dy: -20), "15-carried")
        _ = try picture("16-put-down", after: 2)
        keyboard.keys["x"].firstMatch.tap()
        _ = try picture("17-typed-there", after: 1)

        // Two taps select a word in the first field, with one menu over it.
        let name = app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: 70, dy: 170))
        name.doubleTap()
        _ = try picture("18-double-tap", after: 2)
        // In one line too, a finger that wanders off it carries the caret.
        name.withOffset(CGVector(dx: 200, dy: 0)).tap()
        try carry(keyboard, by: CGVector(dx: -45, dy: -25), "19-one-line")
        _ = try picture("20-put-down", after: 2)
    }

    /// Holds the space bar and drags, with a picture while the finger's down.
    func carry(_ keyboard: XCUIElement, by: CGVector, _ name: String) throws {
        let folder = try XCTUnwrap(ProcessInfo.processInfo.environment["PICTURES"])
        let place = URL(fileURLWithPath: folder).appendingPathComponent("\(name).png")
        DispatchQueue.global().asyncAfter(deadline: .now() + 4) {
            try? XCUIScreen.main.screenshot().pngRepresentation.write(to: place)
        }
        let space = keyboard.keys["space"].coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        space.press(
            forDuration: 1, thenDragTo: space.withOffset(by),
            withVelocity: 60, thenHoldForDuration: 4)
    }

    func nextKeyboard(_ app: XCUIApplication) {
        // With only two, it's called what it goes to.
        let next = app.buttons["Next keyboard"].firstMatch
        let key = next.exists ? next : app.buttons["Emoji"].firstMatch
        XCTAssertTrue(key.exists, "no key for the next keyboard")
        if key.exists { key.tap() }
        sleep(2)
    }

    func type(_ word: String, on keyboard: XCUIElement) {
        for letter in word {
            // Its keys are capitals at a sentence's start.
            let small = keyboard.keys[String(letter)]
            let key = small.exists ? small : keyboard.keys[letter.uppercased()]
            XCTAssertTrue(key.exists, "no key for \(letter)")
            if key.exists { key.tap() }
        }
    }

    func note(_ words: String, _ name: String) throws {
        let folder = try XCTUnwrap(ProcessInfo.processInfo.environment["PICTURES"])
        let place = URL(fileURLWithPath: folder).appendingPathComponent("\(name).txt")
        try words.write(to: place, atomically: true, encoding: .utf8)
    }

    /// What's on the screen once it has settled.
    func picture(_ name: String, after seconds: UInt32 = 4) throws -> Data {
        sleep(seconds)
        let picture = XCUIScreen.main.screenshot().pngRepresentation
        let folder = try XCTUnwrap(ProcessInfo.processInfo.environment["PICTURES"])
        try picture.write(to: URL(fileURLWithPath: folder).appendingPathComponent("\(name).png"))
        return picture
    }
}
