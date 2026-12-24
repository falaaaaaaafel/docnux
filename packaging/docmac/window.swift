// Is the window of DocMac on the screen? Prints its number, position and size, or fails. For the automatic tests.
import CoreGraphics
import Foundation
let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
let found = all.first { w in
    let b = w[kCGWindowBounds as String] as? [String: Double] ?? [:]
    return (w[kCGWindowOwnerName as String] as? String)?.lowercased() == "docmac"
        && w[kCGWindowLayer as String] as? Int == 0 && w[kCGWindowAlpha as String] as? Double ?? 0 > 0.9
        && b["Width"] ?? 0 > 600 && b["Height"] ?? 0 > 400
}
guard let w = found, let b = w[kCGWindowBounds as String] as? [String: Double] else { print("DocMac shows no window"); exit(1) }
print(w[kCGWindowNumber as String]!, Int(b["X"]!), Int(b["Y"]!), Int(b["Width"]!), Int(b["Height"]!))
