import SwiftUI
import Capacitor

/// Hosts the bridge in the SwiftUI scene. MainViewController, not the plain CAPBridgeViewController:
/// it registers the plugins written in the app itself (Discogs sign-in, streaming apps).
public struct CapacitorView: UIViewControllerRepresentable {
    public func makeUIViewController(context: Context) -> CAPBridgeViewController {
        MainViewController()
    }

    public func updateUIViewController(_ vc: CAPBridgeViewController, context: Context) {}
}
