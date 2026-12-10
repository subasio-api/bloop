import Foundation

#if canImport(WiFiAware)
import WiFiAware

/// The real radio, on Apple's WiFiAware framework (iOS 26).
/// NOT BUILT OR RUN YET: this run had no Mac. The framework calls must be written and checked
/// against the iOS 26 SDK on a Mac (needs the `com.apple.developer.wifi-aware` entitlement and the
/// `WiFiAwarePublishedServices` / `WiFiAwareSubscribedServices` Info.plist entries for the service name).
/// Everything else in this package is plain Swift and is tested by `swift test`.
public final class SystemRadio: AwareRadio {
    public init() {}
    public var isSupported: Bool { true }
    public func publish(service: String) async throws { throw AwareError.failed("not connected to WiFiAware yet (needs a Mac)") }
    public func subscribe(service: String) async throws -> String { throw AwareError.failed("not connected to WiFiAware yet (needs a Mac)") }
    public func stop() {}
}
#else
/// Where the framework is missing (older SDKs, Linux): Wi-Fi Aware is reported as unsupported.
public final class SystemRadio: AwareRadio {
    public init() {}
    public var isSupported: Bool { false }
    public func publish(service: String) async throws { throw AwareError.unsupported }
    public func subscribe(service: String) async throws -> String { throw AwareError.unsupported }
    public func stop() {}
}
#endif
