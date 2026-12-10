import AppKit
import ApplicationServices
import CoreGraphics

private let whisperaPasteAXTimeout: Float = 0.30

private struct WhisperaPasteDestination {
    let application: NSRunningApplication
    let applicationElement: AXUIElement
    let window: AXUIElement
    let field: AXUIElement?
    let editable: Bool
    let capturedAt: TimeInterval
}

private let whisperaPasteRegistryLock = NSLock()
private let whisperaPasteOperationLock = NSLock()
private var whisperaPasteRecent: WhisperaPasteDestination?
private var whisperaPasteTargets: [UInt64: WhisperaPasteDestination] = [:]
private var whisperaPasteTokens: [UInt64] = []
private var whisperaPasteNextToken: UInt64 = 0
private var whisperaPasteTimer: DispatchSourceTimer?
private let whisperaPasteTrackerQueue = DispatchQueue(label: "whispera.paste.tracker", qos: .utility)

private func whisperaPasteCopyAttribute(_ element: AXUIElement, _ name: String) -> (CFTypeRef?, AXError) {
    var value: CFTypeRef?
    let error = AXUIElementCopyAttributeValue(element, name as CFString, &value)
    return (error == .success ? value : nil, error)
}

private func whisperaPasteAttribute(_ element: AXUIElement, _ name: String) -> CFTypeRef? {
    whisperaPasteCopyAttribute(element, name).0
}

private func whisperaPasteElementWithError(_ element: AXUIElement, _ name: String) -> (AXUIElement?, AXError) {
    let (value, error) = whisperaPasteCopyAttribute(element, name)
    guard let value, CFGetTypeID(value) == AXUIElementGetTypeID() else { return (nil, error) }
    let result = value as! AXUIElement
    AXUIElementSetMessagingTimeout(result, whisperaPasteAXTimeout)
    return (result, .success)
}

private func whisperaPasteElement(_ element: AXUIElement, _ name: String) -> AXUIElement? {
    whisperaPasteElementWithError(element, name).0
}

private func whisperaPasteSettable(_ element: AXUIElement, _ name: String) -> Bool {
    var settable = DarwinBoolean(false)
    return AXUIElementIsAttributeSettable(element, name as CFString, &settable) == .success && settable.boolValue
}

private func whisperaPasteIsEditable(_ field: AXUIElement, _ role: String) -> Bool {
    if [kAXTextFieldRole, kAXTextAreaRole, kAXComboBoxRole,
        "AXWebArea", "AXGroup", "AXGenericElement", "AXScrollArea", "AXUnknown"].contains(role) {
        return true
    }
    // Some contenteditable or custom fields expose a generic role but implement text selection/value.
    return whisperaPasteSettable(field, kAXSelectedTextAttribute)
        || whisperaPasteSettable(field, kAXValueAttribute)
}

private func whisperaPasteProtected(_ field: AXUIElement) -> Bool {
    let subrole = whisperaPasteAttribute(field, kAXSubroleAttribute) as? String
    return subrole == kAXSecureTextFieldSubrole
}

private func whisperaPasteSnapshot(_ application: NSRunningApplication) -> (WhisperaPasteDestination?, Int32, Bool) {
    guard AXIsProcessTrusted() else { return (nil, 1, false) }
    guard application.processIdentifier != ProcessInfo.processInfo.processIdentifier, !application.isTerminated else {
        return (nil, 2, false)
    }
    let appElement = AXUIElementCreateApplication(application.processIdentifier)
    AXUIElementSetMessagingTimeout(appElement, whisperaPasteAXTimeout)
    let (focusedWindow, windowError) = whisperaPasteElementWithError(appElement, kAXFocusedWindowAttribute)
    let mainWindow = focusedWindow == nil ? whisperaPasteElement(appElement, kAXMainWindowAttribute) : nil
    let (rawField, fieldError) = whisperaPasteElementWithError(appElement, kAXFocusedUIElementAttribute)
    let resolvedWindow = focusedWindow
        ?? mainWindow
        ?? rawField.flatMap { whisperaPasteElement($0, kAXWindowAttribute) }
    guard let window = resolvedWindow else {
        let transient = windowError == .cannotComplete || fieldError == .cannotComplete
        return (nil, 5, transient)
    }
    var field: AXUIElement? = nil
    var editable = true
    if let candidate = rawField {
        guard !whisperaPasteProtected(candidate),
              (whisperaPasteAttribute(candidate, kAXEnabledAttribute) as? Bool) != false else {
            return (nil, 8, false)
        }
        // Chromium, Electron, and terminal apps often omit kAXWindowAttribute on the focused
        // element. Keep the field when kAXWindowAttribute is missing/unsupported, and fall back
        // to window-only if the element explicitly belongs to a different window.
        let fieldWindow = whisperaPasteElement(candidate, kAXWindowAttribute)
        if fieldWindow.map({ CFEqual(window, $0) }) ?? true {
            field = candidate
            if let role = whisperaPasteAttribute(candidate, kAXRoleAttribute) as? String {
                editable = whisperaPasteIsEditable(candidate, role)
            }
        }
    }
    guard NSWorkspace.shared.frontmostApplication?.processIdentifier == application.processIdentifier else {
        return (nil, 5, false)
    }
    return (WhisperaPasteDestination(application: application, applicationElement: appElement,
                                     window: window, field: field, editable: editable,
                                     capturedAt: ProcessInfo.processInfo.systemUptime), 0, false)
}

private func whisperaPasteRemember() {
    autoreleasepool {
        guard let application = NSWorkspace.shared.frontmostApplication,
              application.processIdentifier != ProcessInfo.processInfo.processIdentifier else { return }
        let (destination, status, transient) = whisperaPasteSnapshot(application)
        whisperaPasteRegistryLock.lock()
        defer { whisperaPasteRegistryLock.unlock() }
        if let destination {
            whisperaPasteRecent = destination
        } else if transient,
                  let existing = whisperaPasteRecent,
                  !existing.application.isTerminated,
                  existing.application.processIdentifier == application.processIdentifier {
            // Preserve the last known destination across transient AX timeouts.
            return
        } else if status == 1 || status == 2 || status == 8 {
            // Forget an old field when the user moved to an inaccessible/protected destination.
            whisperaPasteRecent = nil
        } else if let existing = whisperaPasteRecent,
                  existing.application.isTerminated
                    || existing.application.processIdentifier != application.processIdentifier {
            whisperaPasteRecent = nil
        }
    }
}

@_cdecl("whispera_paste_tracker_start")
func whisperaPasteTrackerStart() {
    whisperaPasteRegistryLock.lock()
    defer { whisperaPasteRegistryLock.unlock() }
    guard whisperaPasteTimer == nil else { return }
    let timer = DispatchSource.makeTimerSource(queue: whisperaPasteTrackerQueue)
    timer.schedule(deadline: .now(), repeating: .milliseconds(250), leeway: .milliseconds(40))
    timer.setEventHandler { whisperaPasteRemember() }
    whisperaPasteTimer = timer
    timer.resume()
}

private func whisperaPasteCapture(_ requiredPID: UInt32?, _ token: UnsafeMutablePointer<UInt64>?) -> Int32 {
    guard let token else { return 10 }
    token.pointee = 0
    guard AXIsProcessTrusted() else { return 1 }
    guard let application = NSWorkspace.shared.frontmostApplication else { return 2 }
    var destination: WhisperaPasteDestination?
    if application.processIdentifier == ProcessInfo.processInfo.processIdentifier {
        whisperaPasteRegistryLock.lock()
        destination = whisperaPasteRecent
        whisperaPasteRegistryLock.unlock()
        // A recorder click may focus Whispera before its command reaches Rust.
        guard let recent = destination, ProcessInfo.processInfo.systemUptime - recent.capturedAt <= 30 else { return 2 }
    } else {
        let (snapshot, status, transient) = whisperaPasteSnapshot(application)
        if status == 0 {
            destination = snapshot
        } else if transient {
            whisperaPasteRegistryLock.lock()
            let recent = whisperaPasteRecent
            whisperaPasteRegistryLock.unlock()
            if let recent,
               !recent.application.isTerminated,
               recent.application.processIdentifier == application.processIdentifier,
               ProcessInfo.processInfo.systemUptime - recent.capturedAt <= 30 {
                destination = recent
            } else {
                return status
            }
        } else {
            return status
        }
    }
    guard let destination, !destination.application.isTerminated else { return 3 }
    if let requiredPID, requiredPID != UInt32(destination.application.processIdentifier) { return 2 }
    whisperaPasteRegistryLock.lock()
    defer { whisperaPasteRegistryLock.unlock() }
    whisperaPasteNextToken &+= 1
    if whisperaPasteNextToken == 0 { whisperaPasteNextToken = 1 }
    let next = whisperaPasteNextToken
    whisperaPasteTargets[next] = destination
    whisperaPasteTokens.append(next)
    while whisperaPasteTokens.count > 16 { whisperaPasteTargets.removeValue(forKey: whisperaPasteTokens.removeFirst()) }
    token.pointee = next
    return 0
}

@_cdecl("whispera_paste_capture")
func whisperaPasteCaptureCurrent(_ token: UnsafeMutablePointer<UInt64>?) -> Int32 {
    autoreleasepool { whisperaPasteCapture(nil, token) }
}

@_cdecl("whispera_paste_capture_for_pid")
func whisperaPasteCaptureForPID(_ pid: UInt32, _ token: UnsafeMutablePointer<UInt64>?) -> Int32 {
    autoreleasepool { whisperaPasteCapture(pid, token) }
}

private func whisperaPasteLookup(_ token: UInt64) -> WhisperaPasteDestination? {
    whisperaPasteRegistryLock.lock()
    defer { whisperaPasteRegistryLock.unlock() }
    return whisperaPasteTargets[token]
}

private func whisperaPasteStillValid(_ destination: WhisperaPasteDestination, windowOnly: Bool = false) -> Bool {
    guard !destination.application.isTerminated,
          let running = NSRunningApplication(processIdentifier: destination.application.processIdentifier),
          running.launchDate == destination.application.launchDate else { return false }
    let (windowRole, windowRoleErr) = whisperaPasteCopyAttribute(destination.window, kAXRoleAttribute)
    if windowRoleErr == .invalidUIElement { return false }
    if windowRoleErr == .success, let role = windowRole as? String, role != kAXWindowRole { return false }
    if !windowOnly, let field = destination.field {
        if whisperaPasteProtected(field) { return false }
        if (whisperaPasteAttribute(field, kAXEnabledAttribute) as? Bool) == false { return false }
        if let window = whisperaPasteElement(field, kAXWindowAttribute), !CFEqual(window, destination.window) {
            return false
        }
        let (_, fieldRoleErr) = whisperaPasteCopyAttribute(field, kAXRoleAttribute)
        if fieldRoleErr == .invalidUIElement { return false }
    }
    return true
}

private func whisperaPasteFocused(_ destination: WhisperaPasteDestination, requireField: Bool) -> Bool {
    guard NSWorkspace.shared.frontmostApplication?.processIdentifier == destination.application.processIdentifier else {
        return false
    }
    let focusedWindow = whisperaPasteElement(destination.applicationElement, kAXFocusedWindowAttribute)
        ?? whisperaPasteElement(destination.applicationElement, kAXMainWindowAttribute)
    if let focusedWindow {
        guard CFEqual(focusedWindow, destination.window) else { return false }
    } else if requireField {
        return false
    }
    if let currentField = whisperaPasteElement(destination.applicationElement, kAXFocusedUIElementAttribute) {
        if whisperaPasteProtected(currentField) { return false }
        if requireField, let targetField = destination.field {
            guard CFEqual(currentField, targetField) else { return false }
        }
    } else if requireField && destination.field != nil {
        return false
    }
    return NSWorkspace.shared.frontmostApplication?.processIdentifier == destination.application.processIdentifier
}

private func whisperaPasteActivate(_ destination: WhisperaPasteDestination) {
    if (whisperaPasteAttribute(destination.window, kAXMinimizedAttribute) as? Bool) == true {
        AXUIElementSetAttributeValue(destination.window, kAXMinimizedAttribute as CFString, kCFBooleanFalse)
    }
    if #available(macOS 14.0, *) {
        let app = destination.application
        if Thread.isMainThread {
            NSApplication.shared.yieldActivation(to: app)
        } else {
            DispatchQueue.main.sync {
                NSApplication.shared.yieldActivation(to: app)
            }
        }
        app.activate()
    } else {
        destination.application.activate(options: [.activateIgnoringOtherApps])
    }
    AXUIElementPerformAction(destination.window, kAXRaiseAction as CFString)
    AXUIElementSetAttributeValue(destination.applicationElement, kAXFocusedWindowAttribute as CFString, destination.window)
    AXUIElementSetAttributeValue(destination.window, kAXMainAttribute as CFString, kCFBooleanTrue)
    if let field = destination.field {
        AXUIElementSetAttributeValue(field, kAXFocusedAttribute as CFString, kCFBooleanTrue)
    }
}

@_cdecl("whispera_paste_focus")
func whisperaPasteFocus(_ token: UInt64, _ restore: Int32) -> Int32 {
    guard !Thread.isMainThread else { return 11 }
    guard whisperaPasteOperationLock.try() else { return 9 }
    defer { whisperaPasteOperationLock.unlock() }
    return autoreleasepool {
        guard AXIsProcessTrusted() else { return 1 }
        guard let destination = whisperaPasteLookup(token), whisperaPasteStillValid(destination) else { return 3 }
        if restore != 0 { whisperaPasteActivate(destination) }
        return whisperaPasteFocused(destination, requireField: destination.field != nil) ? 0 : 5
    }
}

private func whisperaPasteModifiersDown() -> Bool {
    let flags = CGEventSource.flagsState(.combinedSessionState)
    return !flags.intersection([.maskCommand, .maskControl, .maskAlternate, .maskShift]).isEmpty
}

private func whisperaPasteWaitModifiers(_ deadline: TimeInterval) -> Bool {
    while whisperaPasteModifiersDown() {
        if ProcessInfo.processInfo.systemUptime >= deadline { return false }
        Thread.sleep(forTimeInterval: 0.02)
    }
    return true
}

@_cdecl("whispera_paste_restore")
func whisperaPasteRestore(_ token: UInt64, _ expected: UnsafePointer<UInt8>?, _ length: Int, _ checkText: Int32) -> Int32 {
    guard !Thread.isMainThread else { return 11 }
    guard whisperaPasteOperationLock.try() else { return 9 }
    defer { whisperaPasteOperationLock.unlock() }
    return autoreleasepool {
        guard AXIsProcessTrusted() else { return 1 }
        guard CGPreflightPostEventAccess() else { return 7 }
        guard length >= 0, length <= 16 * 1024 * 1024, checkText == 0 || expected != nil else { return 10 }
        let text: String? = checkText != 0 ? String(bytes: UnsafeBufferPointer(start: expected, count: length), encoding: .utf8) : nil
        if checkText != 0 && text == nil { return 10 }
        // Pin files/images too: clipboard ownership may change while modifiers or focus settle.
        let board = NSPasteboard.general
        let revision = board.changeCount
        if let text, board.string(forType: .string) != text { return 6 }
        guard board.changeCount == revision else { return 6 }
        guard let destination = whisperaPasteLookup(token), whisperaPasteStillValid(destination, windowOnly: true) else { return 3 }
        if checkText != 0 && !destination.editable { return 8 }
        let releasedBy = ProcessInfo.processInfo.systemUptime + 2
        guard whisperaPasteWaitModifiers(releasedBy) else { return 4 }
        // Skip activation and the 60 ms settle sleep when the target app is already frontmost.
        let alreadyFrontmost = NSWorkspace.shared.frontmostApplication?.processIdentifier == destination.application.processIdentifier
            && (whisperaPasteAttribute(destination.window, kAXMinimizedAttribute) as? Bool) != true
        if !alreadyFrontmost {
            whisperaPasteActivate(destination)
        }
        let readyBy = ProcessInfo.processInfo.systemUptime + 1.5
        for attempt in 0..<8 {
            if ProcessInfo.processInfo.systemUptime >= readyBy { break }
            if !(alreadyFrontmost && attempt == 0) {
                Thread.sleep(forTimeInterval: 0.06)
            }
            // Always abort immediately if the target app or window itself disappeared.
            if !whisperaPasteStillValid(destination, windowOnly: true) { return 3 }
            // Attempts 0..3 require exact field match; attempts 4..7 fall back to window-level
            // verification so re-rendered web editors or terminals still accept the paste.
            let requireField = attempt < 4 && destination.field != nil
            guard whisperaPasteWaitModifiers(releasedBy) else { return 4 }
            let ready = (!requireField || whisperaPasteStillValid(destination, windowOnly: false))
                && whisperaPasteFocused(destination, requireField: requireField)
            if ready {
                guard board.changeCount == revision else { return 6 }
                guard let source = CGEventSource(stateID: .privateState),
                      let down = CGEvent(keyboardEventSource: source, virtualKey: 9, keyDown: true),
                      let up = CGEvent(keyboardEventSource: source, virtualKey: 9, keyDown: false) else { return 7 }
                // Explicit event flags avoid synthesizing releases of physical modifiers.
                down.flags = .maskCommand
                up.flags = .maskCommand
                guard AXIsProcessTrusted(), CGPreflightPostEventAccess() else { return 7 }
                guard whisperaPasteFocused(destination, requireField: requireField), !whisperaPasteModifiersDown() else { continue }
                guard board.changeCount == revision else { return 6 }
                // Target the captured PID, not the global event stream. Submit exactly once;
                // CGEvent has no acknowledgement of insertion, so never retry the paste.
                down.postToPid(destination.application.processIdentifier)
                up.postToPid(destination.application.processIdentifier)
                return 0
            }
            if attempt == 3 || (alreadyFrontmost && attempt == 0) {
                whisperaPasteActivate(destination)
            }
        }
        return 5
    }
}
