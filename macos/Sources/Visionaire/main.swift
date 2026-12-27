import AppKit

let app = NSApplication.shared
app.delegate = App.shared
if ProcessInfo.processInfo.environment["VISIONAIRE_REPORT"] != nil { app.setActivationPolicy(.accessory) } else { app.setActivationPolicy(.regular) }
app.run()
