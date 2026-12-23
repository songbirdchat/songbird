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

    private static let clockF = formatter("HH:mm")
    private static let weekdayF: DateFormatter = { let f = DateFormatter(); f.locale = Locale(identifier: "en_GB"); f.dateFormat = "EEEE"; return f }()
    private static let dayMonthF: DateFormatter = { let f = DateFormatter(); f.locale = Locale(identifier: "en_GB"); f.dateFormat = "d MMM"; return f }()
    private static let dayMonthYearF: DateFormatter = { let f = DateFormatter(); f.locale = Locale(identifier: "en_GB"); f.dateFormat = "d MMM yyyy"; return f }()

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

    /// Another client can set finer intervals. Keep the actual expiry visible.
    static func timer(_ secs: UInt64) -> String {
        switch secs {
        case 0: return "Off"
        case 604_800: return "1 week"
        case 2_419_200: return "4 weeks"
        default:
            var parts: [String] = []
            func part(_ n: UInt64, _ unit: String) {
                if n > 0 { parts.append(n == 1 ? "1 \(unit)" : "\(n) \(unit)s") }
            }
            part(secs / 86_400, "day")
            part(secs / 3600 % 24, "hour")
            part(secs / 60 % 60, "minute")
            part(secs % 60, "second")
            return parts.joined(separator: " ")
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

/// A disappearing timer set here must be an exact Core.set_timer preset.
enum DisappearingTimer {
    static let choices: [UInt32] = [0, 86_400, 604_800, 2_419_200]
}
