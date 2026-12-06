import Foundation

/// How times read across the app (the NSH app's `store::when_label` and friends), 24-hour.
enum Times {
    static func date(_ ms: UInt64) -> Date { Date(timeIntervalSince1970: TimeInterval(ms) / 1000) }
    static var nowMs: UInt64 { UInt64(Date().timeIntervalSince1970 * 1000) }

    private static func formatter(_ pattern: String) -> DateFormatter {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_GB")
        f.setLocalizedDateFormatFromTemplate(pattern)
        return f
    }

    nonisolated(unsafe) private static let clockF = formatter("HH:mm")
    nonisolated(unsafe) private static let weekdayF: DateFormatter = { let f = DateFormatter(); f.locale = Locale(identifier: "en_GB"); f.dateFormat = "EEEE"; return f }()
    nonisolated(unsafe) private static let dayMonthF: DateFormatter = { let f = DateFormatter(); f.locale = Locale(identifier: "en_GB"); f.dateFormat = "d MMM"; return f }()
    nonisolated(unsafe) private static let dayMonthYearF: DateFormatter = { let f = DateFormatter(); f.locale = Locale(identifier: "en_GB"); f.dateFormat = "d MMM yyyy"; return f }()

    /// "09:24".
    static func clock(_ ms: UInt64) -> String { clockF.string(from: date(ms)) }

    /// The day `ms` falls on relative to today (0 today, -1 yesterday).
    static func dayOf(_ ms: UInt64) -> Int {
        let cal = Calendar.current
        return cal.dateComponents([.day], from: cal.startOfDay(for: Date()), to: cal.startOfDay(for: date(ms))).day ?? 0
    }

    /// The chat list's time: today's clock, "Yesterday", a weekday, a date.
    static func when(_ ms: UInt64) -> String {
        guard ms > 0 else { return "" }
        let d = dayOf(ms)
        switch d {
        case 0: return clock(ms)
        case -1: return "Yesterday"
        case -6 ... -2: return weekdayF.string(from: date(ms))
        default:
            let same = Calendar.current.component(.year, from: date(ms)) == Calendar.current.component(.year, from: Date())
            return (same ? dayMonthF : dayMonthYearF).string(from: date(ms))
        }
    }

    /// A date separator's label.
    static func day(_ ms: UInt64) -> String {
        switch dayOf(ms) {
        case 0: "Today"
        case -1: "Yesterday"
        default: when(ms)
        }
    }

    /// "Today, 09:24".
    static func sentAt(_ ms: UInt64) -> String { "\(day(ms)), \(clock(ms))" }

    /// A call's or a voice note's length: "0:42", "1:02:03".
    static func duration(_ secs: UInt64) -> String {
        let h = secs / 3600, m = (secs % 3600) / 60, s = secs % 60
        return h > 0 ? String(format: "%d:%02d:%02d", h, m, s) : String(format: "%d:%02d", m, s)
    }

    /// A disappearing-messages timer in words ("1 day", "Off").
    static func timer(_ secs: UInt64) -> String {
        switch secs {
        case 0: "Off"
        case ..<3600: "\(secs / 60) minutes"
        case 3600: "1 hour"
        case ..<86400: "\(secs / 3600) hours"
        case 86400: "1 day"
        case 604_800: "1 week"
        case 2_419_200: "4 weeks"
        case 7_776_000: "90 days"
        default: secs % 86400 == 0 ? "\(secs / 86400) days" : "\(secs / 3600) hours"
        }
    }

    /// A file's size: "2.4 MB"; nothing is "0 KB" (the formatter's own word is "Zero KB").
    static func size(_ bytes: UInt64) -> String {
        let f = ByteCountFormatter()
        f.countStyle = .file
        f.allowsNonnumericFormatting = false
        return f.string(fromByteCount: Int64(clamping: bytes))
    }
}
