// Uses `hello` as a person would, in the simulator: taps its button, leaves the
// app and comes back. The pictures go in the folder PICTURES names.
import XCTest

final class Taps: XCTestCase {
    func testButtonCountsAndTheAppComesBack() throws {
        let app = XCUIApplication(bundleIdentifier: "io.github.Mars7x.Skaera.hello")
        app.launch()
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 30))
        let opened = try picture("1-opened")

        // The button is just under the middle, below the count.
        let button = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
            .withOffset(CGVector(dx: 0, dy: 16))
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

    /// What's on the screen once it has settled.
    func picture(_ name: String) throws -> Data {
        sleep(4)
        let picture = XCUIScreen.main.screenshot().pngRepresentation
        let folder = try XCTUnwrap(ProcessInfo.processInfo.environment["PICTURES"])
        try picture.write(to: URL(fileURLWithPath: folder).appendingPathComponent("\(name).png"))
        return picture
    }
}
