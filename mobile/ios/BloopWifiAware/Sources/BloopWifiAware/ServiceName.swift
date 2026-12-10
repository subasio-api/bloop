import Foundation

/// The Wi-Fi Aware service name for one Nearby session.
///
/// The name is public over the air, so it holds only a hash of the one-time secret from the join
/// code: `bloop-` and 16 lowercase hex characters. A new secret gives an unrelated name.
public enum ServiceName {
    public static let prefix = "bloop-"

    /// FNV-1a 64 is not a security boundary: the link is still paired and encrypted by `net/`.
    /// The name only has to be stable, short, unrelated between sessions, and equal on both devices.
    public static func make(secret: Data) -> String {
        let hash = secret.reduce(UInt64(0xcbf29ce484222325)) { ($0 ^ UInt64($1)) &* 0x100000001b3 }
        return prefix + String(format: "%016llx", hash)
    }

    public static func isBloop(_ name: String) -> Bool {
        guard name.hasPrefix(prefix) else { return false }
        let rest = name.dropFirst(prefix.count)
        return rest.count == 16 && rest.allSatisfy { $0.isHexDigit && !$0.isUppercase }
    }
}
