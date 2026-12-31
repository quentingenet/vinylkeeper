import UIKit

/// Named by AppDelegate as the scene delegate. Empty on purpose: App.swift owns the window, and its
/// onOpenURL and onContinueUserActivity pass the links to Capacitor. Implementing the URL methods here
/// would take them away from SwiftUI.
class SceneDelegate: UIResponder, UIWindowSceneDelegate {}
