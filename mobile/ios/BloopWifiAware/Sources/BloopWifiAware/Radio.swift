import Foundation

/// What the Wi-Fi Aware radio does, so the session logic can be tested without hardware.
public protocol AwareRadio: AnyObject {
    /// Whether this iPhone and system support Wi-Fi Aware (iPhone 12 and later, iOS 26 and later).
    var isSupported: Bool { get }
    /// Starts offering the service. Returns once it is being advertised.
    func publish(service: String) async throws
    /// Looks for the service and connects to the first device offering it; returns that device's IPv6 link-local address.
    func subscribe(service: String) async throws -> String
    /// Stops everything. Stopping when nothing runs is fine.
    func stop()
}

public enum AwareError: Error, Equatable {
    case unsupported
    case alreadyRunning
    case failed(String)
}
