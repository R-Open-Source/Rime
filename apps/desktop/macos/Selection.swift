import AppKit
import SwiftUI
#if canImport(Translation)
import Translation
import Combine

private final class PresentationState: ObservableObject {
    @Published var visible = false
}

@available(macOS 14.4, *)
private struct TranslationAnchor: View {
    let text: String
    let dismiss: () -> Void
    @StateObject private var presentation = PresentationState()

    var body: some View {
        Color.clear.frame(width: 2, height: 2)
            .translationPresentation(isPresented: $presentation.visible, text: text)
            .onAppear { presentation.visible = true }
            .onChange(of: presentation.visible) { wasOpen, open in
                if wasOpen && !open { DispatchQueue.main.async { dismiss() } }
            }
    }
}
#endif

// NSHostingView must live in the reader's window for the system translation
// popover to stay attached as the user chooses a target language.
@MainActor private var translationHost: NSView?
@MainActor private var picker: NSSharingServicePicker?

@MainActor @_cdecl("rime_present_text")
public func presentText(_ kind: Int32, _ bytes: UnsafePointer<UInt8>, _ length: Int,
                        _ x: Double, _ y: Double) -> Int32 {
    guard let view = NSApp.keyWindow?.contentView, length > 0 else { return 0 }
    let value = String(decoding: UnsafeBufferPointer(start: bytes, count: length), as: UTF8.self)
    let origin = NSPoint(x: x, y: view.isFlipped ? y : view.bounds.height - y)
    let rect = NSRect(origin: origin, size: NSSize(width: 2, height: 2))
    switch kind {
    case 1:
        DispatchQueue.main.async {
            view.showDefinition(for: NSAttributedString(string: value), at: origin)
        }
    case 2:
        #if canImport(Translation)
        if #available(macOS 14.4, *) {
            DispatchQueue.main.async {
                translationHost?.removeFromSuperview()
                let owner = NSView(frame: rect)
                let anchor = NSHostingView(rootView: TranslationAnchor(text: value) { [weak owner] in
                    owner?.removeFromSuperview()
                    if translationHost === owner { translationHost = nil }
                })
                anchor.frame = owner.bounds
                owner.addSubview(anchor)
                translationHost = owner
                view.addSubview(owner)
            }
        } else { return 0 }
        #else
        return 0
        #endif
    case 3:
        DispatchQueue.main.async {
            let share = NSSharingServicePicker(items: [value])
            picker = share
            share.show(relativeTo: rect, of: view, preferredEdge: .minY)
        }
    default: return 0
    }
    return 1
}
