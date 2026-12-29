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

        // The button under the fields says what was typed.
        place(322, 518, app).tap()
        _ = try picture("13-submitted")
        XCTAssertEqual(app.state, .runningForeground)
    }

    /// A finger held on the space bar takes the caret with it, from row to row.
    /// Named to come after the others, which leave the app as it's expected.
    func testZSpaceBarCarriesTheCaret() throws {
        let app = XCUIApplication(bundleIdentifier: "io.github.Mars7x.Skaera.text-input")
        app.activate()
        // The field of several lines.
        place(200, 430, app).tap()
        let keyboard = app.keyboards.firstMatch
        XCTAssertTrue(keyboard.waitForExistence(timeout: 10), "no keyboard for the notes")
        // English again, whose keys are the only ones named in it.
        let english = keyboard.buttons.matching(NSPredicate(format: "label == 'return'")).firstMatch
        for _ in 0..<3 where !english.exists {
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
        let name = place(70, 200, app)
        name.doubleTap()
        _ = try picture("18-double-tap", after: 2)
        // In one line too, a finger that wanders off it carries the caret.
        place(270, 200, app).tap()
        try carry(keyboard, by: CGVector(dx: -45, dy: -25), "19-one-line")
        _ = try picture("20-put-down", after: 2)

        // More than fits fades at the edge. Then to the password and back.
        type("the quick brown fox jumps over it", on: keyboard)
        _ = try picture("21-long", after: 1)
        place(150, 303, app).tap()
        _ = try picture("22-password", after: 2)
        place(150, 200, app).tap()
        _ = try picture("23-back-in-name", after: 2)

        // Return leaves no highlight round the field.
        keyboard.buttons["Return"].firstMatch.tap()
        _ = try picture("24-after-return", after: 1)
        // Emoji in Notes, which is emptied by holding delete.
        place(200, 430, app).tap()
        let delete = keyboard.keys["delete"].firstMatch
        delete.press(forDuration: 5)
        _ = try picture("25-held-delete", after: 1)
        let emojis = app.descendants(matching: .any)
            .matching(NSPredicate(format: "label ==[c] 'emoji' OR identifier ==[c] 'emoji'")).firstMatch
        if emojis.exists { emojis.tap() }
        let emoji = app.keyboards.keys["😂"].firstMatch
        XCTAssertTrue(emoji.waitForExistence(timeout: 5), "no emoji to tap")
        for _ in 0..<12 where emoji.exists {
            emoji.tap()
        }
        _ = try picture("26-emoji", after: 1)
        place(110, 408, app).doubleTap()
        _ = try picture("27-emoji-selected", after: 2)
        // They stay so, however often: iOS put the caret back now and then.
        for again in 1...3 {
            place(300, 415, app).tap()
            sleep(1)
            place(110, 408, app).doubleTap()
            _ = try picture("28-selected-again-\(again)", after: 1)
        }
        // Copy leaves the keyboard up and the emoji selected.
        place(130, 368, app).tap()
        _ = try picture("29-copied", after: 1)
        XCTAssertTrue(keyboard.exists, "Copy put the keyboard away")
    }

    /// The notes go to a file and come back from it, by iOS's own picker. Last of all.
    func testZZFiles() throws {
        continueAfterFailure = true
        let app = XCUIApplication(bundleIdentifier: "io.github.Mars7x.Skaera.text-input")
        app.activate()
        XCUIDevice.shared.orientation = .portrait
        // Beside the fields, for the keyboard to go.
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.12)).tap()
        var last = try picture("50-before-files", after: 2)
        // The picker is another program's, whose parts are found by name but not listed.
        func parts(_ name: String) throws {
            // One that's gone by the time it's read is passed over, and fails nothing.
            let said = [app.buttons, app.cells].flatMap { query in
                (0..<query.count).compactMap { at -> String? in
                    guard let part = try? query.element(boundBy: at).snapshot() else { return nil }
                    return "\(part.elementType.rawValue) \(part.label) \(part.isEnabled) \(part.frame)"
                }
            }
            try note(said.joined(separator: "\n"), name)
        }
        // On the phone itself, wherever it opens.
        func onThePhone() {
            let browse = app.buttons["Browse"].firstMatch
            if browse.waitForExistence(timeout: 5) { browse.tap() }
            sleep(2)
            let phone = NSPredicate(format: "label BEGINSWITH 'On My iPhone'")
            let here = app.cells.matching(phone).firstMatch
            if here.exists { here.tap() }
            sleep(2)
        }
        place(322, 578, app).tap()
        // The first time, its list takes a while.
        sleep(10)
        _ = try picture("51-save", after: 1)
        try parts("picker-save")
        onThePhone()
        _ = try picture("51-save-here", after: 1)
        try parts("picker-save-here")
        let save = app.buttons.matching(NSPredicate(format: "label IN {'Save', 'Move'}")).firstMatch
        XCTAssertTrue(save.waitForExistence(timeout: 10), "no way to save")
        if save.exists { save.tap() }
        let saved = try picture("52-saved", after: 3)
        XCTAssertNotEqual(last, saved, "nothing says it's saved")
        last = saved
        place(322, 638, app).tap()
        sleep(4)
        onThePhone()
        _ = try picture("53-files", after: 1)
        try parts("picker-files")
        let file = app.cells.matching(NSPredicate(format: "label BEGINSWITH 'Notes'")).firstMatch
        XCTAssertTrue(file.waitForExistence(timeout: 10), "what was saved isn't there")
        if file.exists { file.tap() }
        let open = app.buttons["Open"].firstMatch
        if open.exists, open.isEnabled { open.tap() }
        XCTAssertNotEqual(last, try picture("54-opened", after: 3), "nothing says it's opened")
        XCTAssertEqual(app.state, .runningForeground)
    }

    /// A whole app: its pages, a swipe, a sheet, a menu and a new event.
    func testCalendar() throws {
        continueAfterFailure = true
        let app = XCUIApplication(bundleIdentifier: "io.github.Mars7x.Skaera.calendar")
        app.launch()
        XCUIDevice.shared.orientation = .portrait
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 30))
        var last = try picture("30-days", after: 2)
        func changed(_ name: String, _ what: String) throws {
            let now = try picture(name, after: 2)
            XCTAssertNotEqual(last, now, what)
            last = now
        }
        // The hours up, then two days on.
        place(250, 600, app).press(forDuration: 0.05, thenDragTo: place(250, 300, app))
        try changed("31-scrolled", "the hours didn't scroll")
        place(350, 500, app).press(forDuration: 0.05, thenDragTo: place(60, 500, app))
        try changed("32-swiped", "a swipe didn't turn the days")
        // The tabs in the pill, from the end back.
        place(337, 815, app).tap()
        try changed("33-agenda", "Agenda didn't show")
        place(200, 700, app).press(forDuration: 0.05, thenDragTo: place(200, 200, app))
        try changed("34-agenda-scrolled", "the agenda didn't scroll")
        place(200, 400, app).tap()
        try changed("35-event", "an event didn't open")
        app.terminate()
        app.launch()
        _ = try picture("36-again", after: 2)
        place(170, 815, app).tap()
        try changed("37-month", "Month didn't show")
        place(30, 90, app).tap()
        try changed("38-calendars", "the calendars didn't open")
        // The sheet goes with a swipe down from its top.
        place(200, 500, app).press(forDuration: 0.05, thenDragTo: place(200, 820, app))
        try changed("39-sheet-gone", "the sheet didn't close")
        // The same button opens the search and closes it.
        let keyboard = app.keyboards.firstMatch
        place(376, 90, app).tap()
        XCTAssertTrue(keyboard.waitForExistence(timeout: 10), "no keyboard for the search")
        try changed("40-search", "the search didn't open")
        place(376, 90, app).tap()
        try changed("41-search-closed", "the search didn't close")
        XCTAssertFalse(keyboard.exists, "the keyboard stayed")
        // A tap on the heading under the field puts the keyboard away, and with nothing to find the search.
        place(376, 90, app).tap()
        XCTAssertTrue(keyboard.waitForExistence(timeout: 10), "no keyboard for the search")
        place(200, 188, app).tap()
        _ = try picture("42-search-left", after: 2)
        XCTAssertFalse(keyboard.exists, "the keyboard stayed there")
        // Lying on its side, with the sidebar out.
        XCUIDevice.shared.orientation = .landscapeLeft
        _ = try picture("43-on-its-side", after: 3)
        place(82, 30, app).tap()
        _ = try picture("44-sidebar", after: 2)
        XCUIDevice.shared.orientation = .portrait
        _ = try picture("45-upright", after: 3)
        XCTAssertEqual(app.state, .runningForeground)
    }

    /// A place on the page, in points from the screen's corner, as it would be if Skaera's
    /// points were iOS's. It draws all of it larger, out from the side that's nearer and from
    /// under the camera, or up from the home bar at the bottom. What it draws has no
    /// elements for a test to find until it speaks to VoiceOver.
    func place(_ x: Double, _ y: Double, _ app: XCUIApplication) -> XCUICoordinate {
        let screen = app.frame.size
        let (camera, home) = (62.0, screen.height - 34)
        let from = (x: x < screen.width / 2 ? 0 : screen.width, y: y < 750 ? camera : home)
        return app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(
            dx: from.x + (x - from.x) * larger(app), dy: from.y + (y - from.y) * larger(app)))
    }

    /// As `larger_in` in crates/skaera-ios/src/window.rs.
    func larger(_ app: XCUIApplication) -> Double {
        min(max(min(app.frame.width / 360, app.frame.height / 480), 1), 1.15)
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
            if letter == " " {
                keyboard.keys["space"].tap()
                continue
            }
            // Its keys are capitals at a sentence's start. As it goes from one to the other
            // it can be asked at a moment when it has neither.
            let small = keyboard.keys[String(letter)]
            let large = keyboard.keys[letter.uppercased()]
            var tries = 0
            while !small.exists && !large.exists && tries < 10 {
                usleep(300_000)
                tries += 1
            }
            let key = small.exists ? small : large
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
