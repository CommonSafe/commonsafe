import SwiftUI

func ordinaryVaultIdleTimeout() -> Duration {
    #if DEBUG
    if ProcessInfo.processInfo.arguments.contains("--short-idle-timeout") { return .seconds(8) }
    #endif
    return .seconds(120)
}

#if os(macOS)
import AppKit
import Combine

// Own an opaque native resource independently of an actor-isolated UI object.
// Explicit teardown and ARC both use the same idempotent release path.
final class NativeResource<Value> {
    private(set) var value: Value?
    private let release: (Value) -> Void

    init(_ value: Value, release: @escaping (Value) -> Void) {
        self.value = value
        self.release = release
    }

    func close() {
        guard let value else { return }
        self.value = nil
        release(value)
    }

    deinit { close() }
}

func vaultMacSessionLockEvents() -> AnyPublisher<Notification, Never> {
    let notifications = NSWorkspace.shared.notificationCenter
    return notifications.publisher(for: NSWorkspace.sessionDidResignActiveNotification)
        .merge(with: notifications.publisher(for: NSWorkspace.screensDidSleepNotification))
        .merge(with: notifications.publisher(for: NSWorkspace.willSleepNotification))
        .receive(on: DispatchQueue.main)
        .eraseToAnyPublisher()
}

struct VaultMacActivity: NSViewRepresentable {
    let onActivity: () -> Void

    func makeNSView(context: Context) -> ActivityView { ActivityView() }

    func updateNSView(_ view: ActivityView, context: Context) {
        view.onActivity = onActivity
    }

    final class ActivityView: NSView {
        var onActivity: (() -> Void)?
        private var monitor: NativeResource<Any>?

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            monitor?.close()
            monitor = nil
            guard window != nil else { return }
            let token = NSEvent.addLocalMonitorForEvents(
                matching: [.keyDown, .leftMouseDown, .rightMouseDown, .otherMouseDown, .scrollWheel]
            ) { [weak self] event in
                if let self, let window = self.window, event.window === window {
                    self.onActivity?()
                }
                return event
            }
            if let token {
                monitor = NativeResource(token, release: NSEvent.removeMonitor)
            }
        }
    }
}
#else
import UIKit

struct VaultPrivacyCover: UIViewRepresentable {
    let onLock: () -> Void
    let onActivity: () -> Void

    func makeUIView(context: Context) -> PrivacyView { PrivacyView() }

    func updateUIView(_ view: PrivacyView, context: Context) {
        view.onLock = onLock
        view.onActivity = onActivity
    }

    final class PrivacyView: UIView {
        var onLock: (() -> Void)?
        var onActivity: (() -> Void)?
        private weak var observedScene: UIScene?
        private let cover = UIView()
        private let touchObserver = TouchObserver(target: nil, action: nil)

        override func didMoveToWindow() {
            super.didMoveToWindow()
            detachNotifications()
            cover.removeFromSuperview()
            touchObserver.view?.removeGestureRecognizer(touchObserver)
            guard let window, let scene = window.windowScene else { return }

            touchObserver.onTouch = { [weak self] in self?.onActivity?() }
            touchObserver.cancelsTouchesInView = false
            touchObserver.delaysTouchesEnded = false
            window.addGestureRecognizer(touchObserver)

            observedScene = scene
            let notifications = NotificationCenter.default
            for name in [UIScene.willDeactivateNotification, UIScene.didEnterBackgroundNotification] {
                notifications.addObserver(self, selector: #selector(protect(_:)), name: name, object: scene)
            }
            notifications.addObserver(self, selector: #selector(uncover(_:)),
                                      name: UIScene.didActivateNotification, object: scene)
            notifications.addObserver(self, selector: #selector(protect(_:)),
                                      name: UIApplication.protectedDataWillBecomeUnavailableNotification, object: nil)
            if scene.activationState != .foregroundActive { showCover() }
        }

        private func detachNotifications() {
            let notifications = NotificationCenter.default
            if let scene = observedScene {
                for name in [UIScene.willDeactivateNotification, UIScene.didEnterBackgroundNotification,
                             UIScene.didActivateNotification] {
                    notifications.removeObserver(self, name: name, object: scene)
                }
            }
            notifications.removeObserver(self,
                                         name: UIApplication.protectedDataWillBecomeUnavailableNotification,
                                         object: nil)
            observedScene = nil
        }

        @objc private func protect(_ notification: Notification) {
            showCover()
            onLock?()
        }

        private func showCover() {
            guard let window else { return }
            // Install synchronously so the scene snapshot sees an opaque window.
            cover.backgroundColor = .systemBackground
            cover.frame = window.bounds
            cover.autoresizingMask = [.flexibleWidth, .flexibleHeight]
            cover.accessibilityViewIsModal = true
            window.addSubview(cover)
        }

        @objc private func uncover(_ notification: Notification) {
            cover.removeFromSuperview()
        }
    }

    private final class TouchObserver: UIGestureRecognizer {
        var onTouch: (() -> Void)?

        override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
            onTouch?()
            state = .failed
        }
    }
}
#endif
