#if os(iOS)
    import ActivityKit

    /// The heart rate on the lock screen and in the Dynamic Island.
    struct PulseActivity: ActivityAttributes {
        struct ContentState: Codable, Hashable {
            var bpm: Int?
            /// The computer shows it too.
            var shown: Bool
        }
    }
#endif
