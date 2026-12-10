import Foundation

/// One Nearby session over Wi-Fi Aware: host (publish) or join (subscribe), then stop.
/// A stopped session forgets its service name, so a restart never reuses it.
public final class AwareSession {
    public enum State: Equatable {
        case idle
        case hosting(service: String)
        case joined(service: String, address: String)
    }

    public private(set) var state: State = .idle
    private let radio: AwareRadio

    public init(radio: AwareRadio) { self.radio = radio }

    /// Hosts: advertises the service made from the join code's one-time secret.
    public func host(secret: Data) async throws -> String {
        try ready()
        let name = ServiceName.make(secret: secret)
        do { try await radio.publish(service: name) } catch { radio.stop(); throw wrap(error) }
        state = .hosting(service: name)
        return name
    }

    /// Joins: finds the host's service and returns its address, for the `net/` Nearby link to dial.
    public func join(secret: Data) async throws -> String {
        try ready()
        let name = ServiceName.make(secret: secret)
        do {
            let address = try await radio.subscribe(service: name)
            state = .joined(service: name, address: address)
            return address
        } catch { radio.stop(); throw wrap(error) }
    }

    public func stop() {
        radio.stop()
        state = .idle
    }

    private func ready() throws {
        guard radio.isSupported else { throw AwareError.unsupported }
        guard state == .idle else { throw AwareError.alreadyRunning }
    }

    private func wrap(_ error: Error) -> AwareError {
        (error as? AwareError) ?? .failed(String(describing: error))
    }
}
