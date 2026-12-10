import XCTest
@testable import BloopWifiAware

final class FakeRadio: AwareRadio {
    var isSupported = true
    var published: [String] = []
    var subscribed: [String] = []
    var stops = 0
    var failure: Error?
    func publish(service: String) async throws {
        if let failure { throw failure }
        published.append(service)
    }
    func subscribe(service: String) async throws -> String {
        if let failure { throw failure }
        subscribed.append(service)
        return "fe80::1"
    }
    func stop() { stops += 1 }
}

final class ServiceNameTests: XCTestCase {
    func testSameSecretSameName() {
        let s = Data([1, 2, 3, 4])
        XCTAssertEqual(ServiceName.make(secret: s), ServiceName.make(secret: s))
    }
    func testDifferentSecretDifferentName() {
        XCTAssertNotEqual(ServiceName.make(secret: Data([1])), ServiceName.make(secret: Data([2])))
    }
    func testShapeAndNoSecretInside() {
        let name = ServiceName.make(secret: Data("hunter2-secret".utf8))
        XCTAssertTrue(ServiceName.isBloop(name))
        XCTAssertEqual(name.count, ServiceName.prefix.count + 16)
        XCTAssertFalse(name.contains("hunter2"))
    }
    func testForeignNamesRefused() {
        XCTAssertFalse(ServiceName.isBloop("other-0123456789abcdef"))
        XCTAssertFalse(ServiceName.isBloop("bloop-XYZ"))
        XCTAssertFalse(ServiceName.isBloop("bloop-0123456789ABCDEF"))
    }
}

final class SessionTests: XCTestCase {
    let secret = Data([9, 9, 9])

    func testHostThenStop() async throws {
        let radio = FakeRadio(); let s = AwareSession(radio: radio)
        let name = try await s.host(secret: secret)
        XCTAssertEqual(radio.published, [name])
        XCTAssertEqual(s.state, .hosting(service: name))
        s.stop()
        XCTAssertEqual(s.state, .idle)
        XCTAssertEqual(radio.stops, 1)
    }
    func testJoinFindsSameServiceAsHost() async throws {
        let h = FakeRadio(), j = FakeRadio()
        let name = try await AwareSession(radio: h).host(secret: secret)
        let addr = try await AwareSession(radio: j).join(secret: secret)
        XCTAssertEqual(j.subscribed, [name])
        XCTAssertEqual(addr, "fe80::1")
    }
    func testUnsupportedPhoneIsRefusedWithoutTouchingRadio() async {
        let radio = FakeRadio(); radio.isSupported = false
        do { _ = try await AwareSession(radio: radio).host(secret: secret); XCTFail("should refuse") }
        catch { XCTAssertEqual(error as? AwareError, .unsupported) }
        XCTAssertTrue(radio.published.isEmpty)
    }
    func testSecondStartWhileRunningRefused() async throws {
        let s = AwareSession(radio: FakeRadio())
        _ = try await s.host(secret: secret)
        do { _ = try await s.join(secret: secret); XCTFail("should refuse") }
        catch { XCTAssertEqual(error as? AwareError, .alreadyRunning) }
    }
    func testFailureStopsRadioAndStaysIdle() async {
        let radio = FakeRadio(); radio.failure = AwareError.failed("no peer")
        let s = AwareSession(radio: radio)
        do { _ = try await s.join(secret: secret); XCTFail("should fail") }
        catch { XCTAssertEqual(error as? AwareError, .failed("no peer")) }
        XCTAssertEqual(s.state, .idle)
        XCTAssertEqual(radio.stops, 1)
    }
    func testRestartAfterStopUsesNewSecretName() async throws {
        let s = AwareSession(radio: FakeRadio())
        let a = try await s.host(secret: Data([1])); s.stop()
        let b = try await s.host(secret: Data([2]))
        XCTAssertNotEqual(a, b)
    }
}
